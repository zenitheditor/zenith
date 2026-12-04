//! Page camera: resolve `camera` keyframes to pan and zoom targets, and
//! evaluate the camera at any motion query.
//!
//! The camera maps a page point `p` to `c + zoom * (p + (tx, ty) - c)`, where
//! `c` is the page center: CSS `scale(zoom) translate(tx, ty)` about the
//! center, the transform the HTML presenter applies. Frames, MP4, and HTML
//! read the same targets, so they agree.

use std::collections::BTreeMap;

use crate::eval::MotionQuery;
use crate::morph::BoxBounds;
use crate::timeline::{CompiledCameraKeyframe, MotionPlan, ResolvedEasing};

/// The camera pose: pan in page px, then zoom about the page center.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraPose {
    pub tx: f64,
    pub ty: f64,
    pub zoom: f64,
}

impl CameraPose {
    /// No pan, no zoom.
    pub const IDENTITY: Self = Self {
        tx: 0.0,
        ty: 0.0,
        zoom: 1.0,
    };

    #[must_use]
    pub fn is_identity(self) -> bool {
        self.tx.abs() < 1e-9 && self.ty.abs() < 1e-9 && (self.zoom - 1.0).abs() < 1e-9
    }

    /// The affine `(a, b, c, d, e, f)` of this pose on a `page_w` x `page_h`
    /// page whose origin sits at `origin` in render space.
    #[must_use]
    pub fn matrix(self, page_w: f64, page_h: f64, origin: (f64, f64)) -> [f64; 6] {
        let cx = origin.0 + 0.5 * page_w;
        let cy = origin.1 + 0.5 * page_h;
        let z = self.zoom;
        [
            z,
            0.0,
            0.0,
            z,
            cx + z * (self.tx - cx),
            cy + z * (self.ty - cy),
        ]
    }
}

/// One camera keyframe resolved to a pose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraTarget {
    pub step: u32,
    pub pose: CameraPose,
    pub duration_ms: f64,
    pub easing: ResolvedEasing,
}

/// Resolve each keyframe of `plan` to a pose. A `focus` keyframe centers the
/// focused node's box (from `boxes`, page px). Its zoom is the keyframe zoom
/// when set, else 75% of the fit, clamped to `1..=4`. Its pan is clamped so
/// the view never leaves the page. A focus without a box falls back to the
/// keyframe pan.
#[must_use]
pub fn resolve_camera_targets(
    plan: &MotionPlan,
    page_w: f64,
    page_h: f64,
    boxes: Option<&BTreeMap<String, BoxBounds>>,
) -> Vec<CameraTarget> {
    plan.cameras
        .iter()
        .map(|cam| CameraTarget {
            step: cam.step,
            pose: keyframe_pose(cam, page_w, page_h, boxes),
            duration_ms: cam.duration_ms,
            easing: cam.easing,
        })
        .collect()
}

fn keyframe_pose(
    cam: &CompiledCameraKeyframe,
    page_w: f64,
    page_h: f64,
    boxes: Option<&BTreeMap<String, BoxBounds>>,
) -> CameraPose {
    if let Some(focus) = &cam.focus
        && let Some(b) = boxes.and_then(|map| map.get(focus))
        && b.w > 1.0
        && b.h > 1.0
    {
        let zoom = if (cam.zoom - 1.0).abs() > 1.0e-6 {
            cam.zoom
        } else {
            (0.75 * (page_w / b.w).min(page_h / b.h)).clamp(1.0, 4.0)
        };
        // Keep the view inside the page: at zoom `z` the view edge stays on
        // the page while `|pan| <= half * (1 - 1/z)`. Below zoom 1 the page
        // cannot fill the view, so it stays centered.
        let limit = |half: f64| {
            if zoom > 1.0 {
                half * (1.0 - 1.0 / zoom)
            } else {
                0.0
            }
        };
        let (lim_x, lim_y) = (limit(0.5 * page_w), limit(0.5 * page_h));
        return CameraPose {
            tx: (0.5 * page_w - (b.x + 0.5 * b.w)).clamp(-lim_x, lim_x),
            ty: (0.5 * page_h - (b.y + 0.5 * b.h)).clamp(-lim_y, lim_y),
            zoom,
        };
    }
    CameraPose {
        tx: cam.pan_x,
        ty: cam.pan_y,
        zoom: cam.zoom,
    }
}

/// The camera pose at `query`. Keyframes of earlier steps are settled; a
/// keyframe of the active step eases from the pose before it over its
/// duration (`StepProgress`) or is settled (`Step`).
#[must_use]
pub fn evaluate_camera(targets: &[CameraTarget], query: MotionQuery) -> CameraPose {
    let (active, t_ms) = match query {
        MotionQuery::Static => return CameraPose::IDENTITY,
        MotionQuery::Step(step) => (step, None),
        MotionQuery::StepProgress { step, t_ms } => (step, Some(t_ms.max(0.0))),
    };
    let mut ordered: Vec<&CameraTarget> = targets.iter().collect();
    ordered.sort_by_key(|t| t.step);
    let mut pose = CameraPose::IDENTITY;
    for target in ordered {
        if target.step > active {
            break;
        }
        pose = match t_ms {
            Some(t) if target.step == active && target.duration_ms > 0.0 => {
                let u = (t / target.duration_ms).clamp(0.0, 1.0);
                let e = if u >= 1.0 {
                    1.0
                } else {
                    target.easing.eval(u, target.duration_ms)
                };
                lerp(pose, target.pose, e)
            }
            Some(_) | None => target.pose,
        };
    }
    pose
}

fn lerp(a: CameraPose, b: CameraPose, t: f64) -> CameraPose {
    CameraPose {
        tx: a.tx + (b.tx - a.tx) * t,
        ty: a.ty + (b.ty - a.ty) * t,
        zoom: (a.zoom + (b.zoom - a.zoom) * t).max(0.05),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(step: u32, tx: f64, zoom: f64) -> CameraTarget {
        CameraTarget {
            step,
            pose: CameraPose { tx, ty: 0.0, zoom },
            duration_ms: 400.0,
            easing: ResolvedEasing::Linear,
        }
    }

    #[test]
    fn camera_is_identity_before_its_step_and_eases_in_it() {
        let targets = [target(2, 100.0, 2.0)];
        assert_eq!(
            evaluate_camera(&targets, MotionQuery::Step(1)),
            CameraPose::IDENTITY
        );
        let mid = evaluate_camera(
            &targets,
            MotionQuery::StepProgress {
                step: 2,
                t_ms: 200.0,
            },
        );
        assert!((mid.tx - 50.0).abs() < 1e-9 && (mid.zoom - 1.5).abs() < 1e-9);
        let done = evaluate_camera(&targets, MotionQuery::Step(3));
        assert_eq!(done, targets[0].pose);
    }

    #[test]
    fn later_keyframe_eases_from_the_earlier_pose() {
        let targets = [target(1, 100.0, 2.0), target(2, 0.0, 1.0)];
        let mid = evaluate_camera(
            &targets,
            MotionQuery::StepProgress {
                step: 2,
                t_ms: 100.0,
            },
        );
        assert!((mid.tx - 75.0).abs() < 1e-9 && (mid.zoom - 1.75).abs() < 1e-9);
    }

    #[test]
    fn matrix_zooms_about_the_page_center() {
        let m = CameraPose {
            tx: 0.0,
            ty: 0.0,
            zoom: 2.0,
        }
        .matrix(100.0, 50.0, (0.0, 0.0));
        // The center (50, 25) is fixed.
        assert!((m[0] * 50.0 + m[4] - 50.0).abs() < 1e-9);
        assert!((m[3] * 25.0 + m[5] - 25.0).abs() < 1e-9);
        // A pan of +10 moves the center by +20 at zoom 2.
        let p = CameraPose {
            tx: 10.0,
            ty: 0.0,
            zoom: 2.0,
        }
        .matrix(100.0, 50.0, (0.0, 0.0));
        assert!((p[0] * 50.0 + p[4] - 70.0).abs() < 1e-9);
    }

    #[test]
    fn focus_near_an_edge_keeps_the_view_inside_the_page() {
        let cam = CompiledCameraKeyframe {
            step: 1,
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 2.0,
            focus: Some("edge".to_owned()),
            duration_ms: 0.0,
            easing: ResolvedEasing::Linear,
        };
        let boxes = BTreeMap::from([(
            "edge".to_owned(),
            BoxBounds {
                x: 180.0,
                y: 40.0,
                w: 20.0,
                h: 20.0,
            },
        )]);
        let pose = keyframe_pose(&cam, 200.0, 100.0, Some(&boxes));
        // Unclamped the pan is -90 (box center at 190). At zoom 2 the view
        // reaches the right page edge at a pan of -50.
        assert!((pose.tx + 50.0).abs() < 1e-9, "{pose:?}");
        // The box is centered vertically, so the pan stays 0.
        assert!(pose.ty.abs() < 1e-9, "{pose:?}");
        let m = pose.matrix(200.0, 100.0, (0.0, 0.0));
        // Page x=200 lands on the view's right edge.
        assert!((m[0] * 200.0 + m[4] - 200.0).abs() < 1e-9);
    }
}
