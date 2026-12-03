//! Per-frame motion inputs the page compile resolves from page geometry.

use std::collections::BTreeMap;

use zenith_motion::BoxBounds;

/// Resolve each `follow` to the offset from its node's static center to its
/// point on the page-space path, plus the path angle when `auto-orient`.
pub(super) fn follow_offsets(
    page: &zenith_core::Page,
    follow: &BTreeMap<String, zenith_motion::FollowState>,
    boxes: &BTreeMap<String, BoxBounds>,
) -> BTreeMap<String, (f64, f64, f64)> {
    if follow.is_empty() {
        return BTreeMap::new();
    }
    let paths = zenith_motion::collect_page_paths(&page.children);
    follow
        .iter()
        .filter_map(|(node_id, f)| {
            let path = paths.get(f.path_id.as_str())?;
            let geometry = zenith_motion::page_path_geometry(path, Some(boxes))?;
            let contour = geometry.contours().first()?;
            let sample = zenith_geometry::sample_motion_path(contour, f.progress).ok()??;
            let b = boxes.get(node_id)?;
            let angle = if f.auto_orient { sample.angle_deg } else { 0.0 };
            Some((
                node_id.clone(),
                (
                    sample.point.x - (b.x + 0.5 * b.w),
                    sample.point.y - (b.y + 0.5 * b.h),
                    angle,
                ),
            ))
        })
        .collect()
}
