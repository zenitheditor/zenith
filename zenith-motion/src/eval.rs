//! Deterministic reverse-step and continuous sub-step evaluation of a [`MotionPlan`].

use std::collections::BTreeMap;

use zenith_geometry::math;

use crate::timeline::{CompiledCue, MotionPlan};

/// What point in a page's motion timeline to evaluate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MotionQuery {
    /// No animation applied (default static document state).
    Static,
    /// Settled state at click step `k` (`0` = initial state before step 1).
    /// Stepping forward or backward to `k` always yields the exact same state.
    Step(u32),
    /// Continuous intermediate frame `t_ms` into click step `step`.
    StepProgress { step: u32, t_ms: f64 },
}

/// Evaluated transform, trim, and visibility state for one node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NodeMotionState {
    pub tx: f64,
    pub ty: f64,
    pub scale: f64,
    pub rotate_deg: f64,
    /// Clamped strictly to `[0.0, 1.0]` even under spring overshoot.
    pub opacity: f64,
    /// Normalized path draw/write progress in `[0.0, 1.0]`.
    pub trim_end: f64,
    pub visible: bool,
}

impl Default for NodeMotionState {
    fn default() -> Self {
        Self {
            tx: 0.0,
            ty: 0.0,
            scale: 1.0,
            rotate_deg: 0.0,
            opacity: 1.0,
            trim_end: 1.0,
            visible: true,
        }
    }
}

/// Evaluate every animated node's deterministic [`NodeMotionState`] at `query`.
#[must_use]
pub fn evaluate_plan(plan: &MotionPlan, query: MotionQuery) -> BTreeMap<String, NodeMotionState> {
    let mut states: BTreeMap<String, NodeMotionState> = BTreeMap::new();
    if matches!(query, MotionQuery::Static) || plan.steps.is_empty() {
        return states;
    }

    // Initialize every node that has an entrance cue to its initial hidden pose.
    for cues in plan.steps.values() {
        for cue in cues {
            if cue.is_entrance {
                let is_stroke_reveal = cue.draw || cue.write;
                states
                    .entry(cue.node_id.clone())
                    .or_insert(NodeMotionState {
                        tx: cue.from.tx,
                        ty: cue.from.ty,
                        scale: cue.from.scale,
                        rotate_deg: cue.from.rotate_deg,
                        opacity: cue.from.opacity.clamp(0.0, 1.0),
                        trim_end: if is_stroke_reveal { 0.0 } else { 1.0 },
                        visible: !is_stroke_reveal && cue.from.opacity > 0.0,
                    });
            }
        }
    }

    let (active_step, active_t_ms) = match query {
        MotionQuery::Static => return states,
        MotionQuery::Step(step) => (step, None),
        MotionQuery::StepProgress { step, t_ms } => (step, Some(t_ms.max(0.0))),
    };

    for (&step, cues) in &plan.steps {
        if step > active_step {
            break;
        }
        for cue in cues {
            if step < active_step || active_t_ms.is_none() {
                apply_settled_cue(cue, &mut states);
            } else if let Some(t_ms) = active_t_ms {
                apply_interpolated_cue(cue, t_ms, &mut states);
            }
        }
    }

    states
}

fn apply_settled_cue(cue: &CompiledCue, states: &mut BTreeMap<String, NodeMotionState>) {
    let prev = states.get(&cue.node_id).copied().unwrap_or_default();
    let is_pulse = cue.preset == "pulse";
    let is_stroke_reveal = cue.draw || cue.write;

    let (tx, ty, scale, rotate_deg, opacity) = if cue.is_entrance {
        (
            cue.to.tx,
            cue.to.ty,
            cue.to.scale,
            cue.to.rotate_deg,
            cue.to.opacity.clamp(0.0, 1.0),
        )
    } else if is_pulse {
        // Symmetric pulse returns cleanly to the node's prior scale after settling.
        (prev.tx, prev.ty, prev.scale, prev.rotate_deg, prev.opacity)
    } else {
        // Compose non-entrance cues (e.g. fade-out after a move) onto prior pose.
        (
            prev.tx + cue.to.tx,
            prev.ty + cue.to.ty,
            (prev.scale * cue.to.scale).max(0.01),
            prev.rotate_deg + cue.to.rotate_deg,
            (prev.opacity * cue.to.opacity).clamp(0.0, 1.0),
        )
    };

    states.insert(
        cue.node_id.clone(),
        NodeMotionState {
            tx,
            ty,
            scale,
            rotate_deg,
            opacity,
            trim_end: if is_stroke_reveal { 1.0 } else { prev.trim_end },
            visible: !(cue.is_exit && opacity <= 0.0),
        },
    );
}

fn apply_interpolated_cue(
    cue: &CompiledCue,
    t_ms: f64,
    states: &mut BTreeMap<String, NodeMotionState>,
) {
    let prev = states.get(&cue.node_id).copied().unwrap_or_default();
    let local_ms = t_ms - cue.delay_ms;
    let raw_t = if local_ms <= 0.0 {
        0.0
    } else if cue.duration_ms <= 0.0 || local_ms >= cue.duration_ms {
        1.0
    } else {
        local_ms / cue.duration_ms
    };
    let eased = if raw_t <= 0.0 {
        0.0
    } else if raw_t >= 1.0 {
        1.0
    } else {
        cue.easing.eval(raw_t, cue.duration_ms)
    };

    let lerp = |a: f64, b: f64| a + (b - a) * eased;
    let is_stroke_reveal = cue.draw || cue.write;

    if is_stroke_reveal {
        let trim_end = eased.clamp(0.0, 1.0);
        states.insert(
            cue.node_id.clone(),
            NodeMotionState {
                tx: prev.tx,
                ty: prev.ty,
                scale: prev.scale,
                rotate_deg: prev.rotate_deg,
                opacity: prev.opacity,
                trim_end,
                visible: trim_end > 1e-4,
            },
        );
        return;
    }

    if cue.preset == "pulse" {
        let bump = 0.06 * math::sin(std::f64::consts::PI * raw_t.clamp(0.0, 1.0));
        states.insert(
            cue.node_id.clone(),
            NodeMotionState {
                scale: (prev.scale * (1.0 + bump)).max(0.01),
                ..prev
            },
        );
        return;
    }

    let (from_tx, from_ty, from_scale, from_rot, from_op) = if cue.is_entrance {
        (
            cue.from.tx,
            cue.from.ty,
            cue.from.scale,
            cue.from.rotate_deg,
            cue.from.opacity,
        )
    } else {
        (prev.tx, prev.ty, prev.scale, prev.rotate_deg, prev.opacity)
    };
    let (to_tx, to_ty, to_scale, to_rot, to_op) = if cue.is_entrance {
        (
            cue.to.tx,
            cue.to.ty,
            cue.to.scale,
            cue.to.rotate_deg,
            cue.to.opacity,
        )
    } else {
        (
            prev.tx + cue.to.tx,
            prev.ty + cue.to.ty,
            prev.scale * cue.to.scale,
            prev.rotate_deg + cue.to.rotate_deg,
            prev.opacity * cue.to.opacity,
        )
    };

    // Domain clamping: opacity stays in [0, 1] even if an underdamped spring overshoots > 1.
    let opacity = lerp(from_op, to_op).clamp(0.0, 1.0);
    let visible = opacity > 1e-4;
    states.insert(
        cue.node_id.clone(),
        NodeMotionState {
            tx: lerp(from_tx, to_tx),
            ty: lerp(from_ty, to_ty),
            scale: lerp(from_scale, to_scale).max(0.01),
            rotate_deg: lerp(from_rot, to_rot),
            opacity,
            trim_end: prev.trim_end,
            visible,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::compile_page_motion;
    use zenith_core::parse::{KdlAdapter, KdlSource};
    use zenith_core::resolve_tokens;

    #[test]
    fn reverse_step_is_exact_and_deterministic() {
        let src = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="color.fg" type="color" value="#ffffff"
  }
  styles {}
  document id="d" {
    page id="p1" w=(px)1280 h=(px)720 {
      rect id="r1" x=(px)10 y=(px)10 w=(px)100 h=(px)100 fill=(token)"color.fg" {
        motion {
          cue step=1 preset="fade-up" duration=(ms)200
          cue step=2 preset="fade-out" duration=(ms)200
        }
      }
    }
  }
}"##;
        let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
        let resolved = resolve_tokens(&doc.tokens).resolved;
        let plan = compile_page_motion(&doc.body.pages[0], &resolved);

        let s0 = evaluate_plan(&plan, MotionQuery::Step(0));
        assert!(!s0["r1"].visible);
        let s1 = evaluate_plan(&plan, MotionQuery::Step(1));
        assert!(s1["r1"].visible);
        assert!((s1["r1"].opacity - 1.0).abs() < 1e-9);
        let s2 = evaluate_plan(&plan, MotionQuery::Step(2));
        assert!(!s2["r1"].visible);
        // Stepping back to 1 yields the exact same state.
        assert_eq!(evaluate_plan(&plan, MotionQuery::Step(1)), s1);
    }

    #[test]
    fn draw_hidden_at_step_0_and_pulse_returns_to_unit_scale() {
        let src = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="color.fg" type="color" value="#ffffff"
  }
  styles {}
  document id="d" {
    page id="p1" w=(px)1280 h=(px)720 {
      rect id="r1" x=(px)10 y=(px)10 w=(px)100 h=(px)100 fill=(token)"color.fg" {
        motion {
          cue step=1 preset="draw" duration=(ms)200
          cue step=2 preset="pulse" duration=(ms)200
        }
      }
    }
  }
}"##;
        let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
        let resolved = resolve_tokens(&doc.tokens).resolved;
        let plan = compile_page_motion(&doc.body.pages[0], &resolved);

        let s0 = evaluate_plan(&plan, MotionQuery::Step(0));
        assert!(!s0["r1"].visible);
        assert!((s0["r1"].trim_end - 0.0).abs() < 1e-9);

        let mid_draw = evaluate_plan(
            &plan,
            MotionQuery::StepProgress {
                step: 1,
                t_ms: 100.0,
            },
        );
        assert!(mid_draw["r1"].visible);
        assert!(mid_draw["r1"].trim_end > 0.1 && mid_draw["r1"].trim_end < 0.99);

        let mid_pulse = evaluate_plan(
            &plan,
            MotionQuery::StepProgress {
                step: 2,
                t_ms: 100.0,
            },
        );
        assert!(mid_pulse["r1"].scale > 1.04);

        let after_pulse = evaluate_plan(&plan, MotionQuery::Step(2));
        assert!((after_pulse["r1"].scale - 1.0).abs() < 1e-9);
    }
}
