//! Per-cue motion events in the frames manifest.
//!
//! Each event says when a cue moves which node and where, in clip seconds and
//! page px, so a video tool can place a sound on the motion without measuring
//! pixels.

use std::collections::BTreeMap;

use serde::Serialize;
use zenith_motion::MotionPlan;
use zenith_scene::CompiledBox;

/// One cue on one node, in clip time.
#[derive(Debug, Serialize)]
pub(super) struct CueEvent {
    /// 1-based page number.
    pub page: usize,
    pub page_id: String,
    pub node: String,
    pub step: u32,
    pub preset: String,
    /// When the motion starts (step start plus delay).
    pub start_sec: f64,
    /// When the motion settles. A spring cue settles at its settle time.
    pub end_sec: f64,
    /// The node's box `[x, y, w, h]` in page px, before motion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#box: Option<[f64; 4]>,
    /// Pose before and after: `[tx, ty, scale, rotate_deg, opacity]`.
    pub from: [f64; 5],
    pub to: [f64; 5],
}

/// The events of one page whose step `k` starts at `step_starts[k]` seconds.
pub(super) fn page_events(
    page_index: usize,
    page_id: &str,
    plan: &MotionPlan,
    step_starts: &BTreeMap<u32, f64>,
    boxes: &BTreeMap<String, CompiledBox>,
) -> Vec<CueEvent> {
    let mut out = Vec::new();
    for (step, cues) in &plan.steps {
        let Some(&base) = step_starts.get(step) else {
            continue;
        };
        for cue in cues {
            let start_sec = base + cue.delay_ms / 1000.0;
            let pose = |p: zenith_motion::CuePose| [p.tx, p.ty, p.scale, p.rotate_deg, p.opacity];
            out.push(CueEvent {
                page: page_index + 1,
                page_id: page_id.to_owned(),
                node: cue.node_id.clone(),
                step: *step,
                preset: cue.preset.clone(),
                start_sec,
                end_sec: start_sec + cue.duration_ms / 1000.0,
                r#box: boxes
                    .get(&cue.node_id)
                    .map(|b| [b.rect.x, b.rect.y, b.rect.w, b.rect.h]),
                from: pose(cue.from),
                to: pose(cue.to),
            });
        }
    }
    out
}
