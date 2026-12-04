//! Cue state that is not a pose: `lines` code focus, `series` chart reveal,
//! and `follow` path travel, evaluated at a motion query.
//!
//! Matches the HTML presenter: the latest `lines` cue at or before the active
//! step sets a code node's focused lines, cross-fading from the previous focus
//! over the cue's eased duration. A `series` cue fades its series in over its
//! eased duration; before its step the series is hidden. A `follow` cue moves
//! its node along the path over the cue's eased duration and stays at the
//! path end.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use crate::eval::MotionQuery;
use crate::timeline::{CompiledCue, MotionPlan};

/// One node's travel along a `follow` path.
#[derive(Debug, Clone, PartialEq)]
pub struct FollowState {
    pub path_id: String,
    pub auto_orient: bool,
    /// Eased progress along the path, `0..=1`.
    pub progress: f64,
}

/// A code node's `lines` focus, moving from the previous focus to `spec`.
#[derive(Debug, Clone, PartialEq)]
pub struct LineFocus {
    /// Focused line spec (`"2-4,7"`).
    pub spec: String,
    /// The focus before this cue. `None` means every line at full strength.
    pub from: Option<String>,
    /// Eased progress from `from` to `spec`, `0..=1`.
    pub progress: f64,
}

/// One `series` spec of a chart that is not fully shown yet.
#[derive(Debug, Clone, PartialEq)]
pub struct SeriesReveal {
    /// `"all"`, a series index, or a series label.
    pub spec: String,
    /// Series opacity, `0..1`. `0` before the cue's step.
    pub alpha: f64,
}

/// Non-pose cue state at one query.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CueExtras {
    /// `lines` focus by code node id.
    pub lines: BTreeMap<String, LineFocus>,
    /// Path travel by node id.
    pub follow: BTreeMap<String, FollowState>,
    /// `series` specs not fully shown, by chart node id. A series absent here
    /// is fully shown.
    pub series: BTreeMap<String, Vec<SeriesReveal>>,
}

/// Evaluate `lines`, `series`, and `follow` cues of `plan` at `query`.
#[must_use]
pub fn evaluate_extras(plan: &MotionPlan, query: MotionQuery) -> CueExtras {
    let (active, t_ms) = match query {
        MotionQuery::Static => return CueExtras::default(),
        MotionQuery::Step(step) => (step, None),
        MotionQuery::StepProgress { step, t_ms } => (step, Some(t_ms.max(0.0))),
    };
    let mut out = CueExtras::default();
    for (&step, cues) in &plan.steps {
        if step > active {
            for cue in cues {
                if let Some(spec) = &cue.series {
                    out.series
                        .entry(cue.node_id.clone())
                        .or_default()
                        .push(SeriesReveal {
                            spec: spec.clone(),
                            alpha: 0.0,
                        });
                }
            }
            continue;
        }
        for cue in cues {
            let progress = cue_progress(cue, step == active, t_ms);
            if let Some(spec) = &cue.lines {
                let from = out.lines.get(&cue.node_id).map(|f| f.spec.clone());
                out.lines.insert(
                    cue.node_id.clone(),
                    LineFocus {
                        spec: spec.clone(),
                        from,
                        progress,
                    },
                );
            }
            if let Some(spec) = &cue.series
                && progress < 1.0
            {
                out.series
                    .entry(cue.node_id.clone())
                    .or_default()
                    .push(SeriesReveal {
                        spec: spec.clone(),
                        alpha: progress,
                    });
            }
            if let Some(path_id) = &cue.follow {
                out.follow.insert(
                    cue.node_id.clone(),
                    FollowState {
                        path_id: path_id.clone(),
                        auto_orient: cue.auto_orient,
                        progress,
                    },
                );
            }
        }
    }
    out
}

/// Eased progress of `cue`, clamped to `0..=1`. A cue of an earlier step, or
/// of the active step under a settled `Step` query, has finished.
fn cue_progress(cue: &CompiledCue, in_active_step: bool, t_ms: Option<f64>) -> f64 {
    let Some(t) = t_ms.filter(|_| in_active_step) else {
        return 1.0;
    };
    let local = t - cue.delay_ms;
    if local <= 0.0 {
        0.0
    } else if cue.duration_ms <= 0.0 || local >= cue.duration_ms {
        1.0
    } else {
        cue.easing
            .eval(local / cue.duration_ms, cue.duration_ms)
            .clamp(0.0, 1.0)
    }
}

/// The 1-based line numbers of a `lines` spec such as `"2-4,7"`. Parts that
/// do not parse are skipped, as the HTML presenter does.
#[must_use]
pub fn parse_line_set(spec: &str) -> BTreeSet<u32> {
    let mut out = BTreeSet::new();
    for part in spec.split(',') {
        let part = part.trim();
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (a.trim().parse::<u32>(), b.trim().parse::<u32>()),
            None => (part.parse::<u32>(), part.parse::<u32>()),
        };
        if let (Ok(a), Ok(b)) = (a, b) {
            out.extend(a.min(b)..=a.max(b));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::compile_page_motion;
    use zenith_core::parse::{KdlAdapter, KdlSource};
    use zenith_core::resolve_tokens;

    #[test]
    fn line_sets_parse_like_the_presenter() {
        let set: Vec<u32> = parse_line_set("2-4, 7,x,9-8").into_iter().collect();
        assert_eq!(set, vec![2, 3, 4, 7, 8, 9]);
    }

    #[test]
    fn lines_switch_at_their_step_and_follow_eases() {
        let src = r##"zenith version=1 {
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" {
    page id="p" w=(px)400 h=(px)400 {
      code id="c" x=(px)0 y=(px)0 w=(px)200 h=(px)100 language="kdl" {
        content "a\nb\nc"
        motion {
          cue step=1 lines="1"
          cue step=2 lines="2-3"
        }
      }
      rect id="dot" x=(px)0 y=(px)200 w=(px)10 h=(px)10 {
        motion { cue step=2 follow="track" duration=(ms)400 easing="linear" }
      }
      path id="track" {
        anchor x=(px)0 y=(px)300
        anchor x=(px)300 y=(px)300
      }
    }
  }
}
"##;
        let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
        let page = doc.body.pages.first().expect("page");
        let plan = compile_page_motion(page, &resolve_tokens(&doc.tokens).resolved);
        let s1 = evaluate_extras(&plan, MotionQuery::Step(1));
        assert_eq!(s1.lines.get("c").map(|f| f.spec.as_str()), Some("1"));
        assert!(s1.follow.is_empty());
        let mid = evaluate_extras(
            &plan,
            MotionQuery::StepProgress {
                step: 2,
                t_ms: 100.0,
            },
        );
        let focus = mid.lines.get("c").expect("lines");
        assert_eq!(focus.spec, "2-3");
        assert_eq!(focus.from.as_deref(), Some("1"));
        assert!(focus.progress > 0.0 && focus.progress < 1.0);
        let f = mid.follow.get("dot").expect("follow");
        assert!((f.progress - 0.25).abs() < 1e-9 && f.path_id == "track");
        assert!(mid.series.is_empty());
    }

    #[test]
    fn series_stay_hidden_until_their_step_then_fade_in() {
        let src = r##"zenith version=1 {
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" {
    page id="p" w=(px)400 h=(px)400 {
      chart id="ch" kind="bar" x=(px)0 y=(px)0 w=(px)300 h=(px)200 {
        series label="a" 1.0 2.0
        motion {
          cue step=1 series="0"
          cue step=2 series="all" duration=(ms)400 easing="linear"
        }
      }
    }
  }
}
"##;
        let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
        let page = doc.body.pages.first().expect("page");
        let plan = compile_page_motion(page, &resolve_tokens(&doc.tokens).resolved);
        let specs = |x: &CueExtras| -> Vec<(String, f64)> {
            x.series
                .get("ch")
                .map(|v| v.iter().map(|r| (r.spec.clone(), r.alpha)).collect())
                .unwrap_or_default()
        };
        let s0 = evaluate_extras(&plan, MotionQuery::Step(0));
        assert_eq!(
            specs(&s0),
            vec![("0".to_owned(), 0.0), ("all".to_owned(), 0.0)]
        );
        let s1 = evaluate_extras(&plan, MotionQuery::Step(1));
        assert_eq!(specs(&s1), vec![("all".to_owned(), 0.0)]);
        let mid = evaluate_extras(
            &plan,
            MotionQuery::StepProgress {
                step: 2,
                t_ms: 100.0,
            },
        );
        let fading = specs(&mid);
        assert_eq!(fading.len(), 1);
        assert!((fading[0].1 - 0.25).abs() < 1e-9);
        let s2 = evaluate_extras(&plan, MotionQuery::Step(2));
        assert!(s2.series.is_empty());
    }
}
