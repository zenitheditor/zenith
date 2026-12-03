//! Phase 4 motion enrichment for single-file HTML decks:
//! - Resolves page `camera` `focus="node.id"` keyframes in viewBox coordinates.
//! - Plans cross-page `GeometryMorph` Procrustes buffers for matched `PathNode`s.
//! - Samples `Follow` motion path waypoints `[x, y, angle_deg]` for cues.

use std::collections::BTreeMap;

use zenith_core::{Node, Page, PathAnchor as AstPathAnchor, PathNode, dim_to_px};
use zenith_geometry::{
    CompoundFillRule, CompoundPathGeometry, PathAnchor as GeomPathAnchor, PathGeometry, Point2,
    morph_plan_to_buffers, plan_geometry_morph, sample_motion_path,
};
use zenith_motion::{
    BoxBounds, ExportCameraKeyframe, ExportGeometryMorph, ExportMorphContour, ExportSpring,
    MotionPlan, ResolvedEasing, SlideMotionExportIr, encode_camera_keyframe,
};

const FOLLOW_SAMPLE_COUNT: usize = 32;

/// Resolve camera `focus="node.id"` keyframes against `boxes` in viewBox space.
#[must_use]
pub(super) fn resolve_camera_keyframes(
    plan: &MotionPlan,
    page_w: f64,
    page_h: f64,
    boxes: Option<&BTreeMap<String, BoxBounds>>,
) -> Vec<ExportCameraKeyframe> {
    plan.cameras
        .iter()
        .map(|cam| {
            let (tx, ty, zoom) = if let Some(focus_id) = &cam.focus
                && let Some(b) = boxes.and_then(|map| map.get(focus_id))
                && b.w > 1.0
                && b.h > 1.0
            {
                let z = if (cam.zoom - 1.0).abs() > 1.0e-6 {
                    cam.zoom
                } else {
                    (0.75 * (page_w / b.w).min(page_h / b.h)).clamp(1.0, 4.0)
                };
                let cx = b.x + 0.5 * b.w;
                let cy = b.y + 0.5 * b.h;
                let tx = 0.5 * page_w - cx;
                let ty = 0.5 * page_h - cy;
                (tx, ty, z)
            } else {
                (cam.pan_x, cam.pan_y, cam.zoom)
            };
            encode_camera_keyframe(cam, tx, ty, zoom)
        })
        .collect()
}

/// Plan cross-page `GeometryMorph` buffers for matched `PathNode`s across
/// adjacent pages (`prev_page` -> `curr_page`).
#[must_use]
pub(super) fn plan_page_geometry_morphs(
    prev_page: &Page,
    curr_page: &Page,
    prev_plan: &MotionPlan,
    curr_plan: &MotionPlan,
) -> Vec<ExportGeometryMorph> {
    let from_paths = collect_page_paths(&prev_page.children);
    let to_paths = collect_page_paths(&curr_page.children);
    if from_paths.is_empty() || to_paths.is_empty() {
        return Vec::new();
    }

    let mut from_by_key: BTreeMap<String, (&str, &PathNode)> = BTreeMap::new();
    for (id, path_node) in &from_paths {
        let key = prev_plan
            .morph_keys
            .get(*id)
            .cloned()
            .unwrap_or_else(|| (*id).to_owned());
        from_by_key.insert(key, (*id, *path_node));
    }

    let duration_ms = curr_plan
        .transition
        .as_ref()
        .map_or(450.0, |tr| tr.duration_ms);
    let spring = curr_plan
        .transition
        .as_ref()
        .and_then(|tr| match tr.easing {
            ResolvedEasing::Spring(p) => Some(ExportSpring {
                stiffness: p.stiffness,
                damping: p.damping,
                mass: p.mass,
                velocity: p.velocity,
            }),
            ResolvedEasing::Linear
            | ResolvedEasing::CubicBezier(_)
            | ResolvedEasing::Steps { .. } => None,
        });

    let mut out = Vec::new();
    for (to_id, to_node) in &to_paths {
        let key = curr_plan
            .morph_keys
            .get(*to_id)
            .cloned()
            .unwrap_or_else(|| (*to_id).to_owned());
        let Some(&(from_id, from_node)) = from_by_key.get(&key) else {
            continue;
        };
        let Some(from_geom) = path_node_to_compound(from_node) else {
            continue;
        };
        let Some(to_geom) = path_node_to_compound(to_node) else {
            continue;
        };
        if let Ok(morph_plan) = plan_geometry_morph(&from_geom, &to_geom, CompoundFillRule::NonZero)
            && !morph_plan.pairs.is_empty()
        {
            let contours: Vec<ExportMorphContour> = morph_plan_to_buffers(&morph_plan)
                .into_iter()
                .map(ExportMorphContour::from)
                .collect();
            out.push(ExportGeometryMorph {
                morph_key: key,
                from_node_id: from_id.to_owned(),
                to_node_id: (*to_id).to_owned(),
                duration_ms,
                spring,
                contours,
            });
        }
    }
    out
}

/// Populate `follow_samples` on any cue in `ir` that references a `follow` path
/// on `page`, expressed as deltas relative to the animated node's compiled box
/// center so `<g data-zen-id>` never double-offsets or orbits `(0, 0)`.
pub(super) fn populate_follow_samples(
    page: &Page,
    plan: &MotionPlan,
    boxes: Option<&BTreeMap<String, BoxBounds>>,
    ir: &mut SlideMotionExportIr,
) {
    let paths = collect_page_paths(&page.children);
    if paths.is_empty() {
        return;
    }

    let mut follow_lookup: BTreeMap<(String, u32), (&str, bool)> = BTreeMap::new();
    for step_cues in plan.steps.values() {
        for cue in step_cues {
            if let Some(ref follow_id) = cue.follow {
                follow_lookup.insert(
                    (cue.node_id.clone(), cue.step),
                    (follow_id.as_str(), cue.auto_orient),
                );
            }
        }
    }
    if follow_lookup.is_empty() {
        return;
    }

    for export_cue in &mut ir.cues {
        let Some(&(follow_id, auto_orient)) =
            follow_lookup.get(&(export_cue.node_id.clone(), export_cue.step))
        else {
            continue;
        };
        let Some(&path_node) = paths.get(follow_id) else {
            continue;
        };
        let Some(compound) = path_node_to_compound(path_node) else {
            continue;
        };
        let Some(first_contour) = compound.contours().first() else {
            continue;
        };
        let (origin_x, origin_y) = boxes
            .and_then(|map| map.get(&export_cue.node_id))
            .map_or((0.0, 0.0), |b| (b.x + 0.5 * b.w, b.y + 0.5 * b.h));

        let mut samples = Vec::with_capacity(FOLLOW_SAMPLE_COUNT + 1);
        for i in 0..=FOLLOW_SAMPLE_COUNT {
            let s = (i as f64) / (FOLLOW_SAMPLE_COUNT as f64);
            if let Ok(Some(sample)) = sample_motion_path(first_contour, s) {
                let angle = if auto_orient { sample.angle_deg } else { 0.0 };
                samples.push([
                    (sample.point.x - origin_x) as f32,
                    (sample.point.y - origin_y) as f32,
                    angle as f32,
                ]);
            }
        }
        export_cue.follow_samples = samples;
    }
}

pub(super) fn collect_page_paths(nodes: &[Node]) -> BTreeMap<&str, &PathNode> {
    let mut out = BTreeMap::new();
    collect_paths_rec(nodes, &mut out);
    out
}

fn collect_paths_rec<'a>(nodes: &'a [Node], out: &mut BTreeMap<&'a str, &'a PathNode>) {
    for node in nodes {
        match node {
            Node::Path(p) => {
                out.insert(p.id.as_str(), p);
            }
            Node::Group(g) => collect_paths_rec(&g.children, out),
            Node::Frame(f) => collect_paths_rec(&f.children, out),
            Node::Rect(_)
            | Node::Ellipse(_)
            | Node::Line(_)
            | Node::Polygon(_)
            | Node::Polyline(_)
            | Node::Shape(_)
            | Node::Text(_)
            | Node::Code(_)
            | Node::Image(_)
            | Node::Chart(_)
            | Node::Table(_)
            | Node::Connector(_)
            | Node::Instance(_)
            | Node::Field(_)
            | Node::Footnote(_)
            | Node::Toc(_)
            | Node::Pattern(_)
            | Node::Mesh(_)
            | Node::Light(_)
            | Node::Unknown(_) => {}
        }
    }
}

pub(super) fn path_node_to_compound(path: &PathNode) -> Option<CompoundPathGeometry> {
    let mut contours = Vec::new();
    if !path.anchors.is_empty()
        && let Some(pg) = anchors_to_geom(&path.anchors, path.closed.unwrap_or(false))
    {
        contours.push(pg);
    }
    for sub in &path.subpaths {
        if let Some(pg) = anchors_to_geom(&sub.anchors, sub.closed.unwrap_or(false)) {
            contours.push(pg);
        }
    }
    if contours.is_empty() {
        None
    } else {
        Some(CompoundPathGeometry::new(contours))
    }
}

fn anchors_to_geom(anchors: &[AstPathAnchor], closed: bool) -> Option<PathGeometry> {
    let px = |d: &zenith_core::Dimension| dim_to_px(d.value, &d.unit);
    let mut out = Vec::with_capacity(anchors.len());
    for a in anchors {
        let pt = Point2::new(px(a.x.as_ref()?)?, px(a.y.as_ref()?)?).ok()?;
        let in_h = match (&a.in_x, &a.in_y) {
            (Some(ix), Some(iy)) => Point2::new(px(ix)?, px(iy)?).ok(),
            _ => None,
        };
        let out_h = match (&a.out_x, &a.out_y) {
            (Some(ox), Some(oy)) => Point2::new(px(ox)?, px(oy)?).ok(),
            _ => None,
        };
        out.push(GeomPathAnchor::new(pt, in_h, out_h).ok()?);
    }
    PathGeometry::new(out, closed).ok()
}
