//! Phase 4 motion enrichment for single-file HTML decks:
//! - Resolves page `camera` `focus="node.id"` keyframes in viewBox coordinates.
//! - Plans cross-page `GeometryMorph` Procrustes buffers for matched `PathNode`s.
//! - Samples `Follow` motion path waypoints `[x, y, angle_deg]` for cues.

use std::collections::BTreeMap;

use zenith_core::{Page, PathNode};
use zenith_geometry::{
    CompoundFillRule, morph_plan_to_buffers, plan_geometry_morph, sample_motion_path,
};
use zenith_motion::{
    BoxBounds, ExportCameraKeyframe, ExportGeometryMorph, ExportMorphContour, ExportSpring,
    MotionPlan, ResolvedEasing, SlideMotionExportIr, collect_page_paths, encode_camera_keyframe,
    page_path_geometry, resolve_camera_targets,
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
        .zip(resolve_camera_targets(plan, page_w, page_h, boxes))
        .map(|(cam, target)| {
            encode_camera_keyframe(cam, target.pose.tx, target.pose.ty, target.pose.zoom)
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
    boxes: GeometryBoxes<'_>,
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
        let Some(from_geom) = page_path_geometry(from_node, boxes.prev) else {
            continue;
        };
        let Some(to_geom) = page_path_geometry(to_node, boxes.curr) else {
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
        let Some(compound) = page_path_geometry(path_node, boxes) else {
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

/// Compiled boxes of the two pages of a transition, for page-space paths.
#[derive(Debug, Clone, Copy)]
pub(super) struct GeometryBoxes<'a> {
    pub prev: Option<&'a BTreeMap<String, BoxBounds>>,
    pub curr: Option<&'a BTreeMap<String, BoxBounds>>,
}
