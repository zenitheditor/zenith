//! Build-step pacing shared by `--frames`, `--video`, `motion.preview_at`,
//! and the HTML presenter.
//!
//! A page's `auto-advance` is the time from the start of each build step to the
//! next step or page. A page without its own value inherits the document's first
//! page value. Without either, frame export holds each settled step for
//! [`DEFAULT_HOLD_MS`] and the HTML presenter steps manually.

use zenith_core::Document;
use zenith_motion::MotionPlan;

/// Settled hold after a step's motion ends when no `auto-advance` applies.
pub const DEFAULT_HOLD_MS: f64 = 600.0;

/// Settled time after motion that outlasts `auto-advance`: one 60 fps frame.
/// A fixed time, not one frame at the export rate, so the clip length does
/// not depend on `fps`.
pub const SETTLE_MS: f64 = 1000.0 / 60.0;

/// The `auto-advance` in milliseconds that applies to `page_index`: the page's
/// own value, else the document's first page value. `None` when neither is a
/// positive finite duration.
#[must_use]
pub fn page_auto_advance_ms(doc: &Document, page_index: usize) -> Option<f64> {
    let positive = |idx: usize| {
        doc.body
            .pages
            .get(idx)
            .and_then(|p| p.motion.auto_advance.as_ref())
            .and_then(zenith_core::Duration::to_ms)
            .filter(|ms| *ms > 0.0)
    };
    positive(page_index).or_else(|| positive(0))
}

/// Time in milliseconds the motion of `step` runs before it settles: its
/// longest cue or camera move.
#[must_use]
pub fn step_active_duration_ms(plan: &MotionPlan, step: u32) -> f64 {
    if step == 0 {
        return 0.0;
    }
    let cues = plan
        .steps
        .get(&step)
        .map(|cues| {
            cues.iter()
                .map(|c| c.delay_ms + c.duration_ms)
                .fold(0.0_f64, f64::max)
        })
        .unwrap_or(0.0);
    let camera = plan
        .cameras
        .iter()
        .filter(|cam| cam.step == step)
        .map(|cam| cam.duration_ms)
        .fold(0.0_f64, f64::max);
    cues.max(camera)
}

/// The `hold` of `step` on `page_index` in milliseconds, when the page sets one.
#[must_use]
pub fn step_hold_ms(doc: &Document, page_index: usize, step: u32) -> Option<f64> {
    doc.body
        .pages
        .get(page_index)?
        .motion
        .holds
        .iter()
        .rev()
        .find(|h| h.step == step)
        .and_then(|h| h.duration.as_ref())
        .and_then(zenith_core::Duration::to_ms)
        .filter(|ms| *ms >= 0.0)
}

/// Total time in milliseconds one step occupies on the timeline: its motion
/// plus the settled hold. A step `hold` wins. Else, with `auto-advance`, the
/// step lasts the larger of the `auto-advance` value and its motion plus
/// [`SETTLE_MS`], so motion never cuts.
#[must_use]
pub fn step_dwell_ms(
    active_ms: f64,
    hold_ms: Option<f64>,
    auto_advance_ms: Option<f64>,
    frame_ms: f64,
) -> f64 {
    if let Some(hold) = hold_ms {
        return active_ms + hold.max(frame_ms);
    }
    match auto_advance_ms {
        Some(auto) => auto.max(active_ms + SETTLE_MS),
        None => active_ms + DEFAULT_HOLD_MS.max(frame_ms),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenith_core::parse::{KdlAdapter, KdlSource};

    fn doc(first: &str, second: &str) -> Document {
        let src = format!(
            r##"zenith version=1 {{
  tokens format="zenith-token-v1" {{}}
  styles {{}}
  document id="d" {{
    page id="p1" w=(px)100 h=(px)100 {first} {{}}
    page id="p2" w=(px)100 h=(px)100 {second} {{}}
  }}
}}"##
        );
        KdlAdapter.parse(src.as_bytes()).expect("parse")
    }

    #[test]
    fn page_value_wins_then_first_page_then_none() {
        let d = doc("auto-advance=(s)2", "auto-advance=(ms)900");
        assert_eq!(page_auto_advance_ms(&d, 1), Some(900.0));
        let d = doc("auto-advance=(s)2", "");
        assert_eq!(page_auto_advance_ms(&d, 1), Some(2000.0));
        let d = doc("", "");
        assert_eq!(page_auto_advance_ms(&d, 1), None);
        let d = doc("auto-advance=(ms)0", "");
        assert_eq!(page_auto_advance_ms(&d, 1), None);
    }

    #[test]
    fn dwell_never_cuts_motion_and_defaults_to_hold() {
        let frame = 1000.0 / 30.0;
        assert_eq!(step_dwell_ms(400.0, None, None, frame), 1000.0);
        assert_eq!(step_dwell_ms(400.0, None, Some(2500.0), frame), 2500.0);
        assert_eq!(
            step_dwell_ms(900.0, None, Some(500.0), frame),
            900.0 + SETTLE_MS
        );
        assert_eq!(step_dwell_ms(0.0, None, None, 1000.0), 1000.0);
        assert_eq!(
            step_dwell_ms(400.0, Some(2000.0), Some(500.0), frame),
            2400.0
        );
    }
}
