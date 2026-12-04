//! Cue pose resolution: turn each cue's preset and explicit pose fields into
//! absolute `from` / `to` poses, in step order.
//!
//! A pose is relative to the node's authored place: `tx = 0`, `ty = 0`,
//! `scale = 1`, `rotate = 0`, `opacity = 1` is the node as written. A cue's
//! `tx`, `ty`, `scale`, `rotate`, and `opacity` set end values. A field the cue
//! leaves out keeps the value from the node's earlier cues. Every export reads
//! the resolved absolute poses, so frames, MP4, and HTML agree.

use std::collections::BTreeMap;

use zenith_core::MotionCue;

use crate::timeline::CuePose;

/// The preset a cue without `preset` uses: a plain `move` when it sets a pose
/// field, `follow`, `lines`, or `series`; else `motion-defaults enter`, else
/// `fade`.
#[must_use]
pub(crate) fn effective_preset(cue: &MotionCue, defaults_enter: Option<&str>) -> String {
    if let Some(preset) = cue.preset.as_deref() {
        return preset.to_owned();
    }
    let sets_pose = cue.tx.is_some()
        || cue.ty.is_some()
        || cue.scale.is_some()
        || cue.rotate.is_some()
        || cue.opacity.is_some()
        || cue.follow.is_some()
        || cue.lines.is_some()
        || cue.series.is_some();
    if sets_pose {
        return "move".to_owned();
    }
    defaults_enter.unwrap_or("fade").to_owned()
}

/// How a preset moves a node relative to the cue's target pose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PresetKind {
    /// Hidden before the cue. Enters from the target pose shifted by
    /// `(dx, dy)`, scaled by `scale`, at opacity 0 (or 1 for a stroke reveal).
    Entrance {
        dx: f64,
        dy: f64,
        scale: f64,
        stroke_reveal: bool,
    },
    /// Leaves from the current pose to opacity 0, scaled by `scale`.
    Exit { scale: f64 },
    /// Bumps scale and returns to the current pose.
    Pulse,
    /// Animates from the current pose to the target pose.
    Move,
}

impl PresetKind {
    /// Classify a preset name. Unknown names are a `Move`; validation warns
    /// about them (`motion.unknown_keyword`).
    #[must_use]
    pub(crate) fn of(preset: &str) -> Self {
        let entrance = |dx: f64, dy: f64, scale: f64| Self::Entrance {
            dx,
            dy,
            scale,
            stroke_reveal: false,
        };
        match preset {
            "fade" => entrance(0.0, 0.0, 1.0),
            "fade-up" => entrance(0.0, 28.0, 1.0),
            "fade-down" => entrance(0.0, -28.0, 1.0),
            "fade-left" => entrance(36.0, 0.0, 1.0),
            "fade-right" => entrance(-36.0, 0.0, 1.0),
            "scale-in" => entrance(0.0, 0.0, 0.88),
            "pop" => entrance(0.0, 0.0, 0.72),
            "draw" | "write" => Self::Entrance {
                dx: 0.0,
                dy: 0.0,
                scale: 1.0,
                stroke_reveal: true,
            },
            "fade-out" => Self::Exit { scale: 1.0 },
            "scale-out" => Self::Exit { scale: 0.88 },
            "pulse" => Self::Pulse,
            _ => Self::Move,
        }
    }

    #[must_use]
    pub(crate) fn is_entrance(self) -> bool {
        matches!(self, Self::Entrance { .. })
    }

    #[must_use]
    pub(crate) fn is_exit(self) -> bool {
        matches!(self, Self::Exit { .. })
    }
}

/// The explicit pose fields of one cue.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct PoseOverrides {
    pub tx: Option<f64>,
    pub ty: Option<f64>,
    pub scale: Option<f64>,
    pub rotate: Option<f64>,
    pub opacity: Option<f64>,
}

impl PoseOverrides {
    #[must_use]
    pub(crate) fn of(cue: &MotionCue) -> Self {
        Self {
            tx: cue.tx,
            ty: cue.ty,
            scale: cue.scale,
            rotate: cue.rotate,
            opacity: cue.opacity,
        }
    }

    /// `base` with every set field replaced.
    fn apply(self, base: CuePose) -> CuePose {
        CuePose {
            tx: self.tx.unwrap_or(base.tx),
            ty: self.ty.unwrap_or(base.ty),
            scale: self.scale.unwrap_or(base.scale).max(0.01),
            rotate_deg: self.rotate.unwrap_or(base.rotate_deg),
            opacity: self.opacity.unwrap_or(base.opacity).clamp(0.0, 1.0),
        }
    }
}

/// Resolve the `(from, to)` poses of one cue on a node whose pose before the
/// cue is `current`.
#[must_use]
pub(crate) fn resolve(
    kind: PresetKind,
    overrides: PoseOverrides,
    current: CuePose,
) -> (CuePose, CuePose) {
    match kind {
        PresetKind::Entrance {
            dx,
            dy,
            scale,
            stroke_reveal,
        } => {
            let to = overrides.apply(current);
            let from = CuePose {
                tx: to.tx + dx,
                ty: to.ty + dy,
                scale: (to.scale * scale).max(0.01),
                rotate_deg: to.rotate_deg,
                opacity: if stroke_reveal { to.opacity } else { 0.0 },
            };
            (from, to)
        }
        PresetKind::Exit { scale } => {
            let held = overrides.apply(current);
            let to = CuePose {
                scale: (held.scale * scale).max(0.01),
                opacity: 0.0,
                ..held
            };
            (current, to)
        }
        PresetKind::Pulse => (current, current),
        PresetKind::Move => (current, overrides.apply(current)),
    }
}

/// Track each node's pose across cues in step order.
#[derive(Debug, Default)]
pub(crate) struct PoseTracker {
    poses: BTreeMap<String, CuePose>,
}

impl PoseTracker {
    /// Resolve one cue on `node_id` and remember its end pose.
    pub(crate) fn next(
        &mut self,
        node_id: &str,
        kind: PresetKind,
        overrides: PoseOverrides,
    ) -> (CuePose, CuePose) {
        let current = self.poses.get(node_id).copied().unwrap_or_default();
        let (from, to) = resolve(kind, overrides, current);
        self.poses.insert(node_id.to_owned(), to);
        (from, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(tx: Option<f64>, ty: Option<f64>) -> PoseOverrides {
        PoseOverrides {
            tx,
            ty,
            ..PoseOverrides::default()
        }
    }

    #[test]
    fn later_move_keeps_axes_it_does_not_set() {
        let mut t = PoseTracker::default();
        let (_, a) = t.next("n", PresetKind::Move, moved(Some(300.0), None));
        assert_eq!((a.tx, a.ty), (300.0, 0.0));
        let (from, to) = t.next("n", PresetKind::Move, moved(None, Some(100.0)));
        assert_eq!((from.tx, from.ty), (300.0, 0.0));
        assert_eq!((to.tx, to.ty), (300.0, 100.0));
    }

    #[test]
    fn move_and_pulse_start_visible() {
        let (from, to) = resolve(
            PresetKind::Move,
            moved(Some(40.0), None),
            CuePose::default(),
        );
        assert_eq!(from, CuePose::default());
        assert_eq!(to.tx, 40.0);
        assert_eq!(to.opacity, 1.0);
        let (pf, pt) = resolve(PresetKind::Pulse, PoseOverrides::default(), to);
        assert_eq!((pf, pt), (to, to));
    }

    #[test]
    fn entrance_lands_on_target_and_exit_leaves_from_current() {
        let (from, to) = resolve(
            PresetKind::of("fade-up"),
            moved(Some(10.0), None),
            CuePose::default(),
        );
        assert_eq!((from.tx, from.ty, from.opacity), (10.0, 28.0, 0.0));
        assert_eq!((to.tx, to.ty, to.opacity), (10.0, 0.0, 1.0));
        let (xf, xt) = resolve(PresetKind::of("scale-out"), PoseOverrides::default(), to);
        assert_eq!(xf, to);
        assert!((xt.scale - 0.88).abs() < 1e-12);
        assert_eq!((xt.tx, xt.opacity), (10.0, 0.0));
    }

    #[test]
    fn every_documented_preset_except_move_has_its_own_kind() {
        for preset in zenith_core::ast::CUE_PRESETS {
            if *preset == "move" {
                continue;
            }
            assert_ne!(
                PresetKind::of(preset),
                PresetKind::Move,
                "preset '{preset}' falls through to Move"
            );
        }
    }

    #[test]
    fn preset_defaults_to_move_when_a_pose_field_is_set() {
        let mut cue = MotionCue {
            step: 1,
            trigger: None,
            preset: None,
            delay: None,
            duration: None,
            easing: None,
            tx: None,
            ty: None,
            scale: None,
            rotate: None,
            opacity: None,
            follow: None,
            auto_orient: None,
            lines: None,
            series: None,
            stray_entries: Vec::new(),
            source_span: None,
        };
        assert_eq!(effective_preset(&cue, Some("pop")), "pop");
        assert_eq!(effective_preset(&cue, None), "fade");
        cue.lines = Some("2-3".to_owned());
        assert_eq!(effective_preset(&cue, Some("pop")), "move");
        cue.lines = None;
        cue.scale = Some(1.2);
        assert_eq!(effective_preset(&cue, None), "move");
        cue.preset = Some("pulse".to_owned());
        assert_eq!(effective_preset(&cue, None), "pulse");
    }
}
