//! Deterministic cross-page transition rasterization (`fade`, `slide`,
//! `TransformMorph`, `GeometryMorph`) for streaming `--frames` / `--video`.
//!
//! Precomputes endpoint scenes, unmatched cross-fade layers, and morph plans
//! once per adjacent page boundary so every intermediate transition frame
//! renders in parallel with exact bit-for-bit determinism.

use std::collections::{BTreeMap, BTreeSet};

use zenith_core::{
    BytesAssetProvider, BytesFontProvider, Diagnostic, DiagnosticPolicy, Document, Page,
};
use zenith_geometry::{
    CompoundFillRule, CompoundPathGeometry, MorphPlan, PathSegment as GeomPathSegment,
    eval_morph_path, plan_geometry_morph,
};
use zenith_motion::{
    BoxBounds, MotionPlan, MotionQuery, TransformMorphDelta, plan_transform_morph,
};
use zenith_render::{RasterImage, composite_over, render_image_with_budget};
use zenith_scene::ir::PathSegment as ScenePathSegment;
use zenith_scene::{CompileOptions, CompiledBox, PageCompiler, Scene, SceneCommand};

use super::compile::compile_local_for_render_with_options;
use super::html_motion::GeometryBoxes;
use super::options::RenderOptions;
use crate::error::PipelineError;
use crate::prepare::govern_compile_diagnostics;
use zenith_motion::{collect_page_paths, page_path_geometry};

/// Precomputed per-transition state shared across all frames of one page
/// boundary (`prev_page` -> `curr_page`).
pub(super) enum PreparedTransition {
    Fade {
        prev_image: RasterImage,
        curr_image: RasterImage,
    },
    Slide {
        prev_scene: Scene,
        curr_scene: Scene,
    },
    Morph {
        prev_unmatched: RasterImage,
        curr_unmatched: RasterImage,
        curr_scene: Scene,
        geometry_morphs: BTreeMap<String, MorphPlan>,
        transform_morphs: BTreeMap<String, TransformMorphDelta>,
        curr_boxes: BTreeMap<String, BoxBounds>,
    },
}

/// Context bundle for preparing and rasterizing cross-page transitions without
/// wide argument lists.
#[derive(Clone, Copy)]
pub(super) struct TransitionRenderCtx<'a> {
    pub doc: &'a Document,
    pub compiler: &'a PageCompiler<'a, BytesFontProvider>,
    pub fonts: &'a BytesFontProvider,
    pub assets: &'a BytesAssetProvider,
    pub policy: &'a DiagnosticPolicy,
    pub opts: RenderOptions<'a>,
}

/// Precompute endpoints and morph plans for `prev_page` (at `prev_step`) ->
/// `curr_page` (at step `0`).
pub(super) fn prepare_transition(
    ctx: TransitionRenderCtx<'_>,
    prev_page_idx: usize,
    prev_plan: &MotionPlan,
    curr_page_idx: usize,
    curr_plan: &MotionPlan,
    kind: &str,
    limits: (
        &super::guard::LimitWatch<'_>,
        &zenith_core::RenderBudget<'_>,
    ),
) -> Result<(PreparedTransition, Vec<Diagnostic>), PipelineError> {
    let mut diags = Vec::new();
    let emit_groups = kind == "morph";

    let prev_compiled = compile_local_for_render_with_options(
        ctx.doc,
        ctx.compiler,
        prev_page_idx,
        ctx.opts,
        CompileOptions {
            emit_node_groups: emit_groups,
            motion_query: Some(MotionQuery::Step(prev_plan.max_step)),
        },
    );
    diags.extend(govern_compile_diagnostics(
        prev_compiled.diagnostics,
        ctx.policy,
    ));

    let curr_compiled = compile_local_for_render_with_options(
        ctx.doc,
        ctx.compiler,
        curr_page_idx,
        ctx.opts,
        CompileOptions {
            emit_node_groups: emit_groups,
            motion_query: Some(MotionQuery::Step(0)),
        },
    );
    diags.extend(govern_compile_diagnostics(
        curr_compiled.diagnostics,
        ctx.policy,
    ));

    match kind {
        "slide" => {
            let (watch, budget) = limits;
            let _ = budget.charge(prev_compiled.scene.estimated_bytes())
                && budget.charge(curr_compiled.scene.estimated_bytes());
            watch.check_budget(budget)?;
            Ok((
                PreparedTransition::Slide {
                    prev_scene: prev_compiled.scene,
                    curr_scene: curr_compiled.scene,
                },
                diags,
            ))
        }
        "morph" => {
            let prev_boxes = boxes_to_bounds(&ctx.compiler.compiled_boxes(prev_page_idx));
            let curr_boxes = boxes_to_bounds(&ctx.compiler.compiled_boxes(curr_page_idx));

            let (geometry_morphs, geom_from_ids) = match (
                ctx.doc.body.pages.get(prev_page_idx),
                ctx.doc.body.pages.get(curr_page_idx),
            ) {
                (Some(prev_pg), Some(curr_pg)) => plan_geometry_morph_map(
                    prev_pg,
                    curr_pg,
                    prev_plan,
                    curr_plan,
                    GeometryBoxes {
                        prev: Some(&prev_boxes),
                        curr: Some(&curr_boxes),
                    },
                ),
                _ => (BTreeMap::new(), BTreeSet::new()),
            };

            let raw_deltas = plan_transform_morph(prev_plan, curr_plan, &prev_boxes, &curr_boxes);
            let mut transform_morphs: BTreeMap<String, TransformMorphDelta> = BTreeMap::new();
            let mut matched_from_ids = geom_from_ids;
            let mut matched_to_ids: BTreeSet<String> = geometry_morphs.keys().cloned().collect();
            for delta in raw_deltas {
                if geometry_morphs.contains_key(&delta.to_id) {
                    continue;
                }
                matched_from_ids.insert(delta.from_id.clone());
                matched_to_ids.insert(delta.to_id.clone());
                transform_morphs.insert(delta.to_id.clone(), delta);
            }

            if matched_to_ids.is_empty() {
                let prev_image =
                    rasterize_endpoint(&prev_compiled.scene, ctx, "transition prev", limits)?;
                let curr_image =
                    rasterize_endpoint(&curr_compiled.scene, ctx, "transition curr", limits)?;
                return Ok((
                    PreparedTransition::Fade {
                        prev_image,
                        curr_image,
                    },
                    diags,
                ));
            }

            let prev_unmatched_scene = strip_node_spans(&prev_compiled.scene, &matched_from_ids);
            let curr_unmatched_scene = strip_node_spans(&curr_compiled.scene, &matched_to_ids);
            let prev_unmatched =
                rasterize_endpoint(&prev_unmatched_scene, ctx, "morph prev base", limits)?;
            let curr_unmatched =
                rasterize_endpoint(&curr_unmatched_scene, ctx, "morph curr base", limits)?;

            Ok((
                PreparedTransition::Morph {
                    prev_unmatched,
                    curr_unmatched,
                    curr_scene: curr_compiled.scene,
                    geometry_morphs,
                    transform_morphs,
                    curr_boxes,
                },
                diags,
            ))
        }
        _ => {
            let prev_image =
                rasterize_endpoint(&prev_compiled.scene, ctx, "transition prev", limits)?;
            let curr_image =
                rasterize_endpoint(&curr_compiled.scene, ctx, "transition curr", limits)?;
            Ok((
                PreparedTransition::Fade {
                    prev_image,
                    curr_image,
                },
                diags,
            ))
        }
    }
}

/// Rasterize one intermediate transition frame at eased progress `eased_t`.
pub(super) fn rasterize_transition_frame(
    ctx: TransitionRenderCtx<'_>,
    prepared: &PreparedTransition,
    eased_t: f64,
    frame_index: usize,
    (watch, budget): (
        &super::guard::LimitWatch<'_>,
        &zenith_core::RenderBudget<'_>,
    ),
) -> Result<RasterImage, PipelineError> {
    watch.check_budget(budget)?;
    let image = match prepared {
        PreparedTransition::Fade {
            prev_image,
            curr_image,
        } => blend_images(prev_image, curr_image, eased_t.clamp(0.0, 1.0)),
        PreparedTransition::Slide {
            prev_scene,
            curr_scene,
        } => {
            let w = curr_scene.width;
            let mut commands =
                Vec::with_capacity(prev_scene.commands.len() + curr_scene.commands.len() + 4);
            commands.push(SceneCommand::PushTransformMatrix {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d: 1.0,
                e: -eased_t * w,
                f: 0.0,
            });
            commands.extend(prev_scene.commands.iter().cloned());
            commands.push(SceneCommand::PopTransform);
            commands.push(SceneCommand::PushTransformMatrix {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d: 1.0,
                e: (1.0 - eased_t) * w,
                f: 0.0,
            });
            commands.extend(curr_scene.commands.iter().cloned());
            commands.push(SceneCommand::PopTransform);

            let combined = Scene {
                schema: curr_scene.schema,
                width: curr_scene.width,
                height: curr_scene.height,
                commands,
                trim: curr_scene.trim,
            };
            rasterize_scene(&combined, ctx, "slide transition", (watch, budget))?
        }
        PreparedTransition::Morph {
            prev_unmatched,
            curr_unmatched,
            curr_scene,
            geometry_morphs,
            transform_morphs,
            curr_boxes,
        } => {
            let mut base = blend_images(prev_unmatched, curr_unmatched, eased_t.clamp(0.0, 1.0));
            let morph_scene = build_morphed_foreground_scene(
                curr_scene,
                geometry_morphs,
                transform_morphs,
                curr_boxes,
                eased_t,
            );
            let fg = rasterize_scene(&morph_scene, ctx, "morph foreground", (watch, budget))?;
            composite_over(&mut base, &fg, 0, 0).map_err(|e| {
                PipelineError::new(
                    "render.frame_failed",
                    format!("frame {frame_index} morph composite failed: {e}"),
                    2,
                )
            })?;
            base
        }
    };

    Ok(image)
}

/// Rasterize a transition endpoint. The image is kept until the last frame of
/// the transition is drawn, so it counts as retained memory.
fn rasterize_endpoint(
    scene: &Scene,
    ctx: TransitionRenderCtx<'_>,
    label: &str,
    (watch, budget): (
        &super::guard::LimitWatch<'_>,
        &zenith_core::RenderBudget<'_>,
    ),
) -> Result<RasterImage, PipelineError> {
    let image = rasterize_scene(scene, ctx, label, (watch, budget))?;
    let bytes = u64::try_from(image.rgba.len()).unwrap_or(u64::MAX);
    if !budget.charge(bytes) {
        watch.check_budget(budget)?;
    }
    Ok(image)
}

fn rasterize_scene(
    scene: &Scene,
    ctx: TransitionRenderCtx<'_>,
    label: &str,
    (watch, budget): (
        &super::guard::LimitWatch<'_>,
        &zenith_core::RenderBudget<'_>,
    ),
) -> Result<RasterImage, PipelineError> {
    render_image_with_budget(
        scene,
        ctx.opts.scale,
        ctx.fonts,
        ctx.assets,
        super::frames::FRAME_RASTER,
        budget,
    )
    .map_err(|e| {
        let context = format!("{label} rasterization failed: ");
        watch.map_render_error(budget, e, "render.frame_failed", &context)
    })
}

fn boxes_to_bounds(boxes: &BTreeMap<String, CompiledBox>) -> BTreeMap<String, BoxBounds> {
    boxes
        .iter()
        .map(|(id, b)| {
            (
                id.clone(),
                BoxBounds {
                    x: b.rect.x,
                    y: b.rect.y,
                    w: b.rect.w,
                    h: b.rect.h,
                },
            )
        })
        .collect()
}

fn plan_geometry_morph_map(
    prev_page: &Page,
    curr_page: &Page,
    prev_plan: &MotionPlan,
    curr_plan: &MotionPlan,
    boxes: GeometryBoxes<'_>,
) -> (BTreeMap<String, MorphPlan>, BTreeSet<String>) {
    let from_paths = collect_page_paths(&prev_page.children);
    let to_paths = collect_page_paths(&curr_page.children);
    let mut morphs = BTreeMap::new();
    let mut from_ids = BTreeSet::new();
    if from_paths.is_empty() || to_paths.is_empty() {
        return (morphs, from_ids);
    }

    let mut from_by_key: BTreeMap<String, (&str, &zenith_core::PathNode)> = BTreeMap::new();
    for (id, node) in &from_paths {
        let key = prev_plan
            .morph_keys
            .get(*id)
            .cloned()
            .unwrap_or_else(|| (*id).to_owned());
        from_by_key.insert(key, (*id, *node));
    }

    for (to_id, to_node) in &to_paths {
        let key = curr_plan
            .morph_keys
            .get(*to_id)
            .cloned()
            .unwrap_or_else(|| (*to_id).to_owned());
        let Some(&(from_id, from_node)) = from_by_key.get(&key) else {
            continue;
        };
        let Some(from_geom) = page_path_geometry(from_node, boxes.prev) else {
            continue;
        };
        let Some(to_geom) = page_path_geometry(to_node, boxes.curr) else {
            continue;
        };
        if let Ok(plan) = plan_geometry_morph(&from_geom, &to_geom, CompoundFillRule::NonZero)
            && !plan.pairs.is_empty()
        {
            morphs.insert((*to_id).to_owned(), plan);
            from_ids.insert(from_id.to_owned());
        }
    }
    (morphs, from_ids)
}

/// Remove every `BeginNode { id, .. } .. EndNode` span whose `id` is in `strip_ids`.
fn strip_node_spans(scene: &Scene, strip_ids: &BTreeSet<String>) -> Scene {
    let mut out = Vec::with_capacity(scene.commands.len());
    let mut skip_depth: usize = 0;
    for cmd in &scene.commands {
        if let SceneCommand::BeginNode { id, .. } = cmd {
            if skip_depth > 0 || strip_ids.contains(id) {
                skip_depth += 1;
            } else {
                out.push(cmd.clone());
            }
        } else if matches!(cmd, SceneCommand::EndNode) {
            if skip_depth > 0 {
                skip_depth -= 1;
            } else {
                out.push(cmd.clone());
            }
        } else if skip_depth == 0 {
            out.push(cmd.clone());
        }
    }
    Scene {
        schema: scene.schema,
        width: scene.width,
        height: scene.height,
        commands: out,
        trim: scene.trim,
    }
}

/// Build a transparent-background scene containing only matched `GeometryMorph`
/// and `TransformMorph` node spans from `curr_scene` evaluated at `eased_t`.
fn build_morphed_foreground_scene(
    curr_scene: &Scene,
    geometry_morphs: &BTreeMap<String, MorphPlan>,
    transform_morphs: &BTreeMap<String, TransformMorphDelta>,
    curr_boxes: &BTreeMap<String, BoxBounds>,
    eased_t: f64,
) -> Scene {
    let mut out: Vec<SceneCommand> = Vec::new();
    let mut idx = 0;
    while let Some(cmd) = curr_scene.commands.get(idx) {
        if let SceneCommand::BeginNode { id, .. } = cmd {
            let end_idx = find_matching_end_node(&curr_scene.commands, idx);
            if let Some(plan) = geometry_morphs.get(id) {
                let morphed_segs = eval_morph_path(plan, eased_t)
                    .ok()
                    .map(|g| compound_to_scene_segments(&g));
                if let Some(span) = curr_scene.commands.get(idx..=end_idx) {
                    for c in span {
                        match (c, &morphed_segs) {
                            (
                                SceneCommand::FillPath {
                                    paint, fill_rule, ..
                                },
                                Some(segs),
                            ) => {
                                out.push(SceneCommand::FillPath {
                                    segments: segs.clone(),
                                    paint: paint.clone(),
                                    fill_rule: *fill_rule,
                                });
                            }
                            (
                                SceneCommand::StrokePath {
                                    color,
                                    stroke_width,
                                    closed,
                                    align,
                                    clip_fill_rule,
                                    stroke_linejoin,
                                    stroke_linecap,
                                    stroke_miter_limit,
                                    ..
                                },
                                Some(segs),
                            ) => {
                                out.push(SceneCommand::StrokePath {
                                    segments: segs.clone(),
                                    color: *color,
                                    stroke_width: *stroke_width,
                                    closed: *closed,
                                    align: *align,
                                    clip_fill_rule: *clip_fill_rule,
                                    stroke_linejoin: *stroke_linejoin,
                                    stroke_linecap: *stroke_linecap,
                                    stroke_miter_limit: *stroke_miter_limit,
                                });
                            }
                            _ => out.push(c.clone()),
                        }
                    }
                }
                idx = end_idx + 1;
                continue;
            }
            if let Some(delta) = transform_morphs.get(id) {
                let (cx, cy) = curr_boxes
                    .get(id)
                    .map_or((0.0, 0.0), |b| (b.x + 0.5 * b.w, b.y + 0.5 * b.h));
                let rem = 1.0 - eased_t;
                let tx = delta.dx * rem;
                let ty = delta.dy * rem;
                let sx = delta.sx + (1.0 - delta.sx) * eased_t;
                let sy = delta.sy + (1.0 - delta.sy) * eased_t;
                out.push(SceneCommand::PushTransformMatrix {
                    a: sx,
                    b: 0.0,
                    c: 0.0,
                    d: sy,
                    e: tx + cx * (1.0 - sx),
                    f: ty + cy * (1.0 - sy),
                });
                if let Some(span) = curr_scene.commands.get(idx..=end_idx) {
                    out.extend(span.iter().cloned());
                }
                out.push(SceneCommand::PopTransform);
                idx = end_idx + 1;
                continue;
            }
        }
        idx += 1;
    }

    Scene {
        schema: curr_scene.schema,
        width: curr_scene.width,
        height: curr_scene.height,
        commands: out,
        trim: curr_scene.trim,
    }
}

fn find_matching_end_node(commands: &[SceneCommand], start: usize) -> usize {
    let mut depth: usize = 0;
    for (offset, cmd) in commands.iter().enumerate().skip(start) {
        if matches!(cmd, SceneCommand::BeginNode { .. }) {
            depth += 1;
        } else if matches!(cmd, SceneCommand::EndNode) {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return offset;
            }
        }
    }
    commands.len().saturating_sub(1)
}

fn compound_to_scene_segments(compound: &CompoundPathGeometry) -> Vec<ScenePathSegment> {
    let mut segs = Vec::new();
    for contour in compound.contours() {
        let Some(first) = contour.anchors().first() else {
            continue;
        };
        segs.push(ScenePathSegment::MoveTo {
            x: first.point.x,
            y: first.point.y,
        });
        let Ok(segments) = contour.segments() else {
            continue;
        };
        for seg in segments {
            match seg {
                GeomPathSegment::Line { end, .. } => {
                    segs.push(ScenePathSegment::LineTo { x: end.x, y: end.y })
                }
                GeomPathSegment::Cubic { curve } => segs.push(ScenePathSegment::CubicTo {
                    x1: curve.p1.x,
                    y1: curve.p1.y,
                    x2: curve.p2.x,
                    y2: curve.p2.y,
                    x: curve.p3.x,
                    y: curve.p3.y,
                }),
            }
        }
        if contour.closed() {
            segs.push(ScenePathSegment::Close);
        }
    }
    segs
}

/// Deterministic straight-alpha RGBA8 linear cross-fade between `prev` and `curr`
/// at weight `alpha` in `[0.0, 1.0]` using premultiplied linear interpolation.
fn blend_images(prev: &RasterImage, curr: &RasterImage, alpha: f64) -> RasterImage {
    let w = curr.width;
    let h = curr.height;
    let len = (w as usize).saturating_mul(h as usize).saturating_mul(4);
    let mut rgba = vec![0_u8; len];
    let t = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - t;

    let same_dims = prev.width == w && prev.height == h && prev.rgba.len() == len;
    if !same_dims {
        return RasterImage {
            width: w,
            height: h,
            rgba: curr.rgba.clone(),
        };
    }

    for ((dst, &[pr, pg, pb, pa]), &[cr, cg, cb, ca]) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(prev.rgba.as_chunks::<4>().0.iter())
        .zip(curr.rgba.as_chunks::<4>().0.iter())
    {
        let pa_f = f64::from(pa) / 255.0;
        let ca_f = f64::from(ca) / 255.0;
        let out_a = pa_f * inv + ca_f * t;
        if out_a <= 1.0e-6 {
            *dst = [0, 0, 0, 0];
            continue;
        }
        let r = (f64::from(pr) * pa_f * inv + f64::from(cr) * ca_f * t) / out_a;
        let g = (f64::from(pg) * pa_f * inv + f64::from(cg) * ca_f * t) / out_a;
        let b = (f64::from(pb) * pa_f * inv + f64::from(cb) * ca_f * t) / out_a;
        *dst = [
            r.round().clamp(0.0, 255.0) as u8,
            g.round().clamp(0.0, 255.0) as u8,
            b.round().clamp(0.0, 255.0) as u8,
            (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
        ];
    }

    RasterImage {
        width: w,
        height: h,
        rgba,
    }
}
