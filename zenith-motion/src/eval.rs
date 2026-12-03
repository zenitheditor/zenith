//! Deterministic reverse-step and sub-step evaluation of a [`MotionPlan`].

use std::collections::BTreeMap;

use crate::timeline::{CompiledCue, MotionPlan};

/// What point in a page's motion timeline to evaluate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MotionQuery {
    /// No animation applied (default static document state).
    Static,
    /// Settled state at click step `k` (`0` = initial state before step 1).
    /// Stepping forward or backward to `k` always yields the exact same state.
    Step(u32),
    /// Intermediate frame `t_ms` into click step `step`.
    StepProgress { step: u32, t_ms: f64 },
}

/// Evaluated transform and visibility state for one node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NodeMotionState {
    pub tx: f64,
    pub ty: f64,
    pub scale: f64,
    pub rotate_deg: f64,
    /// Clamped strictly to `[0.0, 1.0]` even under spring overshoot.
    pub opacity: f64,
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
                states
                    .entry(cue.node_id.clone())
                    .or_insert(NodeMotionState {
                        tx: cue.from.tx,
                        ty: cue.from.ty,
                        scale: cue.from.scale,
                        rotate_deg: cue.from.rotate_deg,
                        opacity: cue.from.opacity.clamp(0.0, 1.0),
                        visible: cue.from.opacity > 0.0,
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
    let opacity = cue.to.opacity.clamp(0.0, 1.0);
    states.insert(
        cue.node_id.clone(),
        NodeMotionState {
            tx: cue.to.tx,
            ty: cue.to.ty,
            scale: cue.to.scale,
            rotate_deg: cue.to.rotate_deg,
            opacity,
            visible: !(cue.is_exit && opacity <= 0.0),
        },
    );
}

fn apply_interpolated_cue(
    cue: &CompiledCue,
    t_ms: f64,
    states: &mut BTreeMap<String, NodeMotionState>,
) {
    let local_ms = t_ms - cue.delay_ms;
    let eased = if local_ms <= 0.0 {
        0.0
    } else if cue.duration_ms <= 0.0 || local_ms >= cue.duration_ms {
        1.0
    } else {
        cue.easing.eval(local_ms / cue.duration_ms, cue.duration_ms)
    };

    let lerp = |a: f64, b: f64| a + (b - a) * eased;
    // Domain clamping: opacity stays in [0, 1] even if an underdamped spring overshoots > 1.
    let opacity = lerp(cue.from.opacity, cue.to.opacity).clamp(0.0, 1.0);
    let visible = opacity > 1e-4;
    states.insert(
        cue.node_id.clone(),
        NodeMotionState {
            tx: lerp(cue.from.tx, cue.to.tx),
            ty: lerp(cue.from.ty, cue.to.ty),
            scale: lerp(cue.from.scale, cue.to.scale).max(0.01),
            rotate_deg: lerp(cue.from.rotate_deg, cue.to.rotate_deg),
            opacity,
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
        let doc = KdlAdapter.parse(src.as_bytes()).unwrap();
        let res = resolve_tokens(&doc.tokens);
        let plan = compile_page_motion(&doc.body.pages[0], &res.resolved);

        let s0 = evaluate_plan(&plan, MotionQuery::Step(0));
        assert!(!s0["r1"].visible);
        assert_eq!(s0["r1"].opacity, 0.0);
        assert_eq!(s0["r1"].ty, 28.0);

        let s1 = evaluate_plan(&plan, MotionQuery::Step(1));
        assert!(s1["r1"].visible);
        assert_eq!(s1["r1"].opacity, 1.0);
        assert_eq!(s1["r1"].ty, 0.0);

        let s2 = evaluate_plan(&plan, MotionQuery::Step(2));
        assert!(!s2["r1"].visible);
        assert_eq!(s2["r1"].opacity, 0.0);

        // Stepping back to 1 yields the exact same state as stepping forward to 1.
        assert_eq!(evaluate_plan(&plan, MotionQuery::Step(1)), s1);
    }
}
