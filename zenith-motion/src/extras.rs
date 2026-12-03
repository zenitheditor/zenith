//! Cue state that is not a pose: `lines` code focus and `follow` path travel,
//! evaluated at a motion query.
//!
//! Matches the HTML presenter: the latest `lines` cue at or before the active
//! step sets a code node's focused lines; a `follow` cue moves its node along
//! the path over the cue's eased duration and stays at the path end.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use crate::eval::MotionQuery;
use crate::timeline::MotionPlan;

/// One node's travel along a `follow` path.
#[derive(Debug, Clone, PartialEq)]
pub struct FollowState {
    pub path_id: String,
    pub auto_orient: bool,
    /// Eased progress along the path, `0..=1`.
    pub progress: f64,
}

/// Non-pose cue state at one query.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CueExtras {
    /// Focused line spec (`"2-4,7"`) by code node id.
    pub lines: BTreeMap<String, String>,
    /// Path travel by node id.
    pub follow: BTreeMap<String, FollowState>,
    /// `series` specs not yet revealed, by chart node id. A series cue reveals
    /// its series at its step; before then the series is hidden.
    pub series_hidden: BTreeMap<String, Vec<String>>,
}

/// Evaluate `lines` and `follow` cues of `plan` at `query`.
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
                    out.series_hidden
                        .entry(cue.node_id.clone())
                        .or_default()
                        .push(spec.clone());
                }
            }
            continue;
        }
        for cue in cues {
            if let Some(spec) = &cue.lines {
                out.lines.insert(cue.node_id.clone(), spec.clone());
            }
            if let Some(path_id) = &cue.follow {
                let progress = match t_ms {
                    Some(t) if step == active => {
                        let local = t - cue.delay_ms;
                        if local <= 0.0 {
                            0.0
                        } else if cue.duration_ms <= 0.0 || local >= cue.duration_ms {
                            1.0
                        } else {
                            cue.easing.eval(local / cue.duration_ms, cue.duration_ms)
                        }
                    }
                    Some(_) | None => 1.0,
                };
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
        assert_eq!(s1.lines.get("c").map(String::as_str), Some("1"));
        assert!(s1.follow.is_empty());
        let mid = evaluate_extras(
            &plan,
            MotionQuery::StepProgress {
                step: 2,
                t_ms: 100.0,
            },
        );
        assert_eq!(mid.lines.get("c").map(String::as_str), Some("2-3"));
        let f = mid.follow.get("dot").expect("follow");
        assert!((f.progress - 0.25).abs() < 1e-9 && f.path_id == "track");
        assert!(mid.series_hidden.is_empty());
    }

    #[test]
    fn series_stay_hidden_until_their_step() {
        let src = r##"zenith version=1 {
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" {
    page id="p" w=(px)400 h=(px)400 {
      chart id="ch" kind="bar" x=(px)0 y=(px)0 w=(px)300 h=(px)200 {
        series label="a" 1.0 2.0
        motion {
          cue step=1 series="0"
          cue step=2 series="all"
        }
      }
    }
  }
}
"##;
        let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
        let page = doc.body.pages.first().expect("page");
        let plan = compile_page_motion(page, &resolve_tokens(&doc.tokens).resolved);
        let s0 = evaluate_extras(&plan, MotionQuery::Step(0));
        assert_eq!(
            s0.series_hidden.get("ch"),
            Some(&vec!["0".to_owned(), "all".to_owned()])
        );
        let s1 = evaluate_extras(&plan, MotionQuery::Step(1));
        assert_eq!(s1.series_hidden.get("ch"), Some(&vec!["all".to_owned()]));
    }
}
