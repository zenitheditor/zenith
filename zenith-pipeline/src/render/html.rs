//! Single-file offline HTML presenter export with baked motion IR and
//! `CompiledBox` viewBox FLIP `TransformMorph`.

use std::collections::BTreeMap;
use std::path::Path;

use zenith_core::{BytesAssetProvider, Diagnostic};
use zenith_motion::{BoxBounds, build_slide_export_ir, compile_page_motion, plan_transform_morph};
use zenith_render::{
    HtmlDeckOptions, HtmlSlide, SvgOptions, render_html_deck, render_svg_with_prefix_and_budget,
};
use zenith_scene::{CompileOptions, CompiledBox, DocumentPrep, PageCompiler};

use super::compile::compile_local_for_render_with_options;
use super::html_motion::{
    GeometryBoxes, plan_page_geometry_morphs, populate_follow_samples, resolve_camera_keyframes,
};
use super::options::RenderOptions;
use super::pacing::page_auto_advance_ms;
use super::scale::check_vector_raster_scale;
use super::svg::rasterization_diagnostics;
use crate::assets::{
    build_asset_provider_with_imports, build_font_provider_with_imports,
    disk_diagnostics_with_imports, image_sizes, resolve_text_sources,
};
use crate::error::PipelineError;
use crate::host::Host;
use crate::imports::ImportFiles;
use crate::io::map_slice;
use crate::prepare::{
    ResolvedParts, govern_compile_diagnostics, resolve_page_index, resolve_parts,
};

/// A self-contained single-file HTML presentation deck.
#[derive(Debug)]
pub struct HtmlArtifact {
    /// Complete UTF-8 HTML document bytes.
    pub html: Vec<u8>,
    /// Number of slides included in the deck.
    pub pages: usize,
    /// Every diagnostic of the export.
    pub diagnostics: Vec<Diagnostic>,
    /// Files of the composition imports, for locating diagnostic spans.
    pub import_files: ImportFiles,
}

/// Export all pages (or 1-based `page` when `Some`) of `src` as a
/// zero-dependency single-file HTML presenter deck.
///
/// Each page's inline SVG uses a unique `<defs>` ID prefix (`p{index}_`) and
/// wraps each authored node in `<g data-zen-id="…">`. Motion timelines, baked
/// CSS `linear(...)` spring curves, and `CompiledBox` viewBox FLIP Morph deltas
/// are serialized into embedded JSON.
///
/// # Errors
///
/// An invalid `opts.raster_scale`, a config or parse error, validation errors,
/// an out-of-range page, a locked asset failure, any Error diagnostic from
/// compile or export (exit 2), or an HTML/SVG export error.
pub fn render_html(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    page: Option<usize>,
    opts: RenderOptions<'_>,
) -> Result<HtmlArtifact, PipelineError> {
    let watch = super::guard::LimitWatch::start(host, opts.limits)?;
    let stop = || watch.is_expired();
    let budget = watch.make_budget(&stop);
    check_vector_raster_scale(opts.raster_scale)?;
    let ResolvedParts {
        mut doc,
        policy,
        imports,
        mut diagnostics,
        import_diagnostics,
        import_files,
        has_text_sources,
    } = resolve_parts(
        host,
        src,
        opts.parsed,
        project_dir,
        opts.flags,
        opts.prepared,
    )?;
    let import_files = import_files.into_owned();

    if has_text_sources {
        resolve_text_sources(host.fs, doc.to_mut(), project_dir, &mut diagnostics);
    }
    diagnostics.extend(import_diagnostics.iter().cloned());
    let fonts = build_font_provider_with_imports(host, &doc, project_dir, &imports, opts.locked)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let assets = match project_dir {
        Some(dir) => build_asset_provider_with_imports(host.fs, &doc, dir, &imports, opts.locked)
            .map_err(|e| e.with_import_files(import_files.clone()))?,
        None => BytesAssetProvider::new(),
    };
    diagnostics.extend(disk_diagnostics_with_imports(
        host.fs,
        &doc,
        project_dir,
        &imports,
    ));

    let img_sizes = image_sizes(&doc, Some(&imports), &assets);
    watch
        .charge_image_sizes(&budget, &img_sizes)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let scene_imports = imports.to_scene_graph();
    let prep = DocumentPrep::new_with_budget(
        &doc,
        opts.data,
        Some(&scene_imports),
        opts.token_overrides,
        opts.data_mode,
        opts.link_policy,
        &budget,
    )
    .with_image_sizes(img_sizes);
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let compiler = PageCompiler::new(&prep, &fonts);
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let indices: Vec<usize> = match page {
        Some(page) => vec![
            resolve_page_index(compiler.document(), page)
                .map_err(|e| e.with_import_files(import_files.clone()))?,
        ],
        None => {
            let page_count = compiler.page_count();
            if page_count == 0 {
                return Err(PipelineError::new(
                    "render.no_pages",
                    "document has no pages to export; add a page node",
                    2,
                )
                .with_import_files(import_files));
            }
            (0..page_count).collect()
        }
    };
    diagnostics.extend(govern_compile_diagnostics(
        compiler.document_diagnostics(),
        &policy,
    ));

    watch
        .check_pages(indices.len())
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let compile_opts = CompileOptions {
        emit_node_groups: true,
        motion_query: None,
    };
    let compiled = map_slice(host.runner, &indices, |&index| {
        if !budget.proceed() {
            return None;
        }
        let res = compile_local_for_render_with_options(
            compiler.document(),
            &compiler,
            index,
            opts,
            compile_opts,
        );
        if !budget.charge(res.scene.estimated_bytes()) {
            return None;
        }
        Some(res)
    });
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let mut scenes = Vec::with_capacity(compiled.len());
    for maybe_result in compiled {
        let Some(mut result) = maybe_result else {
            return Err(watch
                .limit_error(budget.tripped().unwrap_or(zenith_core::BudgetTrip::Time))
                .with_import_files(import_files));
        };
        diagnostics.extend(govern_compile_diagnostics(
            std::mem::take(&mut result.diagnostics),
            &policy,
        ));
        scenes.push(result);
    }
    if Diagnostic::has_errors(&diagnostics) {
        return Err(PipelineError::blocked(diagnostics, 2).with_import_files(import_files));
    }

    // Compile motion plans for all selected pages and compute CompiledBox viewBox
    // FLIP deltas for any page whose transition is `morph`.
    let plans: Vec<_> = indices
        .iter()
        .filter_map(|&idx| compiler.document().body.pages.get(idx))
        .map(|p| compile_page_motion(p, prep.resolved()))
        .collect();

    let mut page_boxes: BTreeMap<usize, BTreeMap<String, BoxBounds>> = BTreeMap::new();
    for (slot, plan) in plans.iter().enumerate() {
        let is_morph = plan
            .transition
            .as_ref()
            .is_some_and(|tr| tr.kind == "morph");
        let has_camera_focus = plan.cameras.iter().any(|c| c.focus.is_some());
        let has_follow = plan
            .steps
            .values()
            .any(|cues| cues.iter().any(|c| c.follow.is_some()));
        if (is_morph && slot > 0) || has_camera_focus || has_follow {
            if is_morph
                && slot > 0
                && let Some(&prev_idx) = indices.get(slot - 1)
            {
                page_boxes
                    .entry(prev_idx)
                    .or_insert_with(|| to_box_bounds(&compiler.compiled_boxes(prev_idx)));
            }
            if let Some(&curr_idx) = indices.get(slot) {
                page_boxes
                    .entry(curr_idx)
                    .or_insert_with(|| to_box_bounds(&compiler.compiled_boxes(curr_idx)));
            }
        }
    }

    struct OwnedSlide {
        page_id: String,
        width: f64,
        height: f64,
        svg: String,
        notes: Option<String>,
        motion_json: Option<String>,
        auto_advance_ms: Option<u64>,
    }

    let mut owned_slides = Vec::with_capacity(indices.len());
    for ((slot, result), &index) in scenes.into_iter().enumerate().zip(&indices) {
        let page_num = index + 1;
        let prefix = format!("p{index}_");
        let output = render_svg_with_prefix_and_budget(
            &result.scene,
            &fonts,
            &assets,
            SvgOptions {
                raster_scale: opts.raster_scale,
            },
            &prefix,
            &budget,
        )
        .map_err(|e| {
            if e.is_budget_exceeded() || budget.tripped().is_some() {
                return watch
                    .limit_error(budget.tripped().unwrap_or(zenith_core::BudgetTrip::Time))
                    .with_import_files(import_files.clone());
            }
            let mut all = std::mem::take(&mut diagnostics);
            all.push(Diagnostic::error(
                "render.html_failed",
                format!(
                    "HTML export failed on page {page_num}: {e}; check page resources and scene commands"
                ),
                None,
                None,
            ));
            PipelineError::blocked(all, 2).with_import_files(import_files.clone())
        })?;
        watch
            .check_budget(&budget)
            .map_err(|e| e.with_import_files(import_files.clone()))?;
        diagnostics.extend(govern_compile_diagnostics(
            rasterization_diagnostics(&output.rasterized_regions, page_num),
            &policy,
        ));
        let svg = String::from_utf8(output.bytes).map_err(|e| {
            PipelineError::new(
                "render.html_failed",
                format!("HTML export produced non-UTF-8 SVG on page {page_num}: {e}"),
                2,
            )
            .with_import_files(import_files.clone())
        })?;
        let page_ref = compiler.document().body.pages.get(index);
        let page_id = page_ref.map_or_else(|| format!("page.{page_num}"), |p| p.id.clone());
        let notes = page_ref.and_then(|p| p.motion.notes.clone());

        let motion_json = if let Some(plan) = plans.get(slot) {
            let has_motion =
                plan.max_step > 0 || plan.transition.is_some() || !plan.cameras.is_empty();
            if has_motion {
                let is_morph = slot > 0
                    && plan
                        .transition
                        .as_ref()
                        .is_some_and(|tr| tr.kind == "morph");
                let morphs = if is_morph {
                    match (
                        plans.get(slot - 1),
                        indices.get(slot - 1).and_then(|i| page_boxes.get(i)),
                        page_boxes.get(&index),
                    ) {
                        (Some(prev_plan), Some(from_boxes), Some(to_boxes)) => {
                            plan_transform_morph(prev_plan, plan, from_boxes, to_boxes)
                        }
                        _ => Vec::new(),
                    }
                } else {
                    Vec::new()
                };
                let geometry_morphs = if is_morph {
                    match (
                        indices
                            .get(slot - 1)
                            .and_then(|&i| compiler.document().body.pages.get(i)),
                        page_ref,
                        plans.get(slot - 1),
                    ) {
                        (Some(prev_page), Some(curr_page), Some(prev_plan)) => {
                            plan_page_geometry_morphs(
                                prev_page,
                                curr_page,
                                prev_plan,
                                plan,
                                GeometryBoxes {
                                    prev: indices.get(slot - 1).and_then(|i| page_boxes.get(i)),
                                    curr: page_boxes.get(&index),
                                },
                            )
                        }
                        _ => Vec::new(),
                    }
                } else {
                    Vec::new()
                };
                let cameras = resolve_camera_keyframes(
                    plan,
                    result.scene.width,
                    result.scene.height,
                    page_boxes.get(&index),
                );
                let mut ir = build_slide_export_ir(plan, morphs)
                    .with_geometry_morphs(geometry_morphs)
                    .with_cameras(cameras);
                if let Some(curr_page) = page_ref {
                    populate_follow_samples(curr_page, plan, page_boxes.get(&index), &mut ir);
                }
                let encoded = serde_json::to_string(&ir).map_err(|e| {
                    PipelineError::new(
                        "render.html_failed",
                        format!("HTML motion serialization failed on page {page_num}: {e}"),
                        2,
                    )
                    .with_import_files(import_files.clone())
                })?;
                Some(encoded)
            } else {
                None
            }
        } else {
            None
        };

        owned_slides.push(OwnedSlide {
            page_id,
            width: result.scene.width,
            height: result.scene.height,
            svg,
            notes,
            motion_json,
            auto_advance_ms: page_auto_advance_ms(compiler.document(), index)
                .map(|ms| ms.round() as u64),
        });
    }

    let diagnostics = Diagnostic::dedup(diagnostics);
    if Diagnostic::has_errors(&diagnostics) {
        return Err(PipelineError::blocked(diagnostics, 2).with_import_files(import_files));
    }

    let slides: Vec<HtmlSlide<'_>> = owned_slides
        .iter()
        .map(|s| HtmlSlide {
            page_id: &s.page_id,
            width: s.width,
            height: s.height,
            svg: &s.svg,
            notes: s.notes.as_deref(),
            motion_json: s.motion_json.as_deref(),
            auto_advance_ms: s.auto_advance_ms,
        })
        .collect();

    let loop_deck = doc
        .body
        .pages
        .first()
        .and_then(|p| p.motion.loop_deck)
        .unwrap_or(false);

    let title = doc
        .project
        .as_ref()
        .map(|p| p.name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or("Zenith Presentation")
        .to_owned();
    let html = render_html_deck(&slides, &HtmlDeckOptions { title, loop_deck }).map_err(|e| {
        PipelineError::new("render.html_failed", format!("HTML export failed: {e}"), 2)
            .with_import_files(import_files.clone())
    })?;
    watch
        .charge_output(&budget, html.len())
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    Ok(HtmlArtifact {
        html,
        pages: slides.len(),
        diagnostics,
        import_files,
    })
}

fn to_box_bounds(boxes: &BTreeMap<String, CompiledBox>) -> BTreeMap<String, BoxBounds> {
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
