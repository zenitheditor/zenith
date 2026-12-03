//! Cross-page `CompiledBox` FLIP `TransformMorph` planning in SVG viewBox coordinates.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::timeline::MotionPlan;

/// Axis-aligned page-space bounding box of a compiled node (from `CompiledBox`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct BoxBounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Pre-computed viewBox-space FLIP delta from `from_id` on page `N-1` to `to_id` on page `N`.
///
/// Computed in Rust from `CompiledBox` bounds so rotated, auto-laid-out, and
/// anchored nodes morph cleanly without DOM `getBoundingClientRect()` distortion.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TransformMorphDelta {
    pub from_id: String,
    pub to_id: String,
    pub morph_key: String,
    /// Inverse delta translation `from_cx - to_cx` applied at morph `t = 0`.
    pub dx: f64,
    /// Inverse delta translation `from_cy - to_cy` applied at morph `t = 0`.
    pub dy: f64,
    /// Inverse delta X scale `from_w / to_w` applied at morph `t = 0`.
    pub sx: f64,
    /// Inverse delta Y scale `from_h / to_h` applied at morph `t = 0`.
    pub sy: f64,
    /// Target box center X in SVG viewBox pixels (explicit pivot).
    pub cx: f64,
    /// Target box center Y in SVG viewBox pixels (explicit pivot).
    pub cy: f64,
}

/// Match nodes across adjacent pages by explicit `morph_key` (priority) or shared node `id`,
/// and compute viewBox-space FLIP deltas from their compiled boxes.
#[must_use]
pub fn plan_transform_morph(
    from_plan: &MotionPlan,
    to_plan: &MotionPlan,
    from_boxes: &BTreeMap<String, BoxBounds>,
    to_boxes: &BTreeMap<String, BoxBounds>,
) -> Vec<TransformMorphDelta> {
    // Map `effective_key -> node_id` for both pages.
    let mut from_by_key: BTreeMap<String, String> = BTreeMap::new();
    for id in from_boxes.keys() {
        let key = from_plan
            .morph_keys
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.clone());
        from_by_key.entry(key).or_insert_with(|| id.clone());
    }

    let mut deltas = Vec::new();
    for (to_id, to_box) in to_boxes {
        let key = to_plan
            .morph_keys
            .get(to_id)
            .cloned()
            .unwrap_or_else(|| to_id.clone());
        let Some(from_id) = from_by_key.get(&key) else {
            continue;
        };
        let Some(from_box) = from_boxes.get(from_id) else {
            continue;
        };
        if to_box.w <= 1e-6 || to_box.h <= 1e-6 || from_box.w <= 1e-6 || from_box.h <= 1e-6 {
            continue;
        }
        let from_cx = from_box.x + from_box.w * 0.5;
        let from_cy = from_box.y + from_box.h * 0.5;
        let to_cx = to_box.x + to_box.w * 0.5;
        let to_cy = to_box.y + to_box.h * 0.5;
        let dx = from_cx - to_cx;
        let dy = from_cy - to_cy;
        let sx = (from_box.w / to_box.w).clamp(0.05, 20.0);
        let sy = (from_box.h / to_box.h).clamp(0.05, 20.0);

        // Skip stationary matches with identical bounds.
        if dx.abs() < 0.25 && dy.abs() < 0.25 && (sx - 1.0).abs() < 1e-3 && (sy - 1.0).abs() < 1e-3
        {
            continue;
        }

        deltas.push(TransformMorphDelta {
            from_id: from_id.clone(),
            to_id: to_id.clone(),
            morph_key: key,
            dx,
            dy,
            sx,
            sy,
            cx: to_cx,
            cy: to_cy,
        });
    }

    deltas
}
