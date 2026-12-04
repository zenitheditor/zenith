//! Motion events in the frames manifest.
//!
//! Each event says when something moves and where, in clip seconds and page
//! px, so a video tool can place a sound on the motion without measuring
//! pixels. Three kinds exist: a node `cue`, a page `camera` move, and a
//! page `transition` (fade, slide, or morph into the page).

use std::collections::BTreeMap;

use serde::Serialize;
use zenith_motion::{
    CameraTarget, CompiledCue, CompiledTransition, CuePose, MotionPlan, MotionQuery,
    evaluate_camera,
};
use zenith_scene::CompiledBox;

/// One motion event, in clip time.
#[derive(Debug, Serialize)]
pub(super) struct MotionEvent {
    /// `"cue"`, `"camera"`, or `"transition"`.
    pub kind: &'static str,
    /// 1-based page number.
    pub page: usize,
    pub page_id: String,
    /// The moving node: the cue's node, or the camera's `focus` node.
    /// Absent for a transition and a camera with no focus.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    /// Build step. A transition plays before step 0.
    pub step: u32,
    /// Cue preset, `"lines"` or `"series"` for a focus or reveal cue with no
    /// pose change, `"camera"`, or the transition kind.
    pub preset: String,
    /// When the motion starts (step start plus delay).
    pub start_sec: f64,
    /// When the motion settles. A spring cue settles at its settle time.
    pub end_sec: f64,
    /// When the motion first comes within 2% of its target: where a hit
    /// sound lands. A spring arrives well before it settles.
    pub arrive_sec: f64,
    /// The node's box `[x, y, w, h]` in page px, before motion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#box: Option<[f64; 4]>,
    /// Pose before and after: `[tx, ty, scale, rotate_deg, opacity]`. A
    /// camera's scale is its zoom. Absent for a transition.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<[f64; 5]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<[f64; 5]>,
}

/// The page context shared by every event of one page.
#[derive(Clone, Copy)]
pub(super) struct PageEvents<'a> {
    pub page_index: usize,
    pub page_id: &'a str,
    pub plan: &'a MotionPlan,
    /// Step `k` starts at `step_starts[k]` seconds.
    pub step_starts: &'a BTreeMap<u32, f64>,
    pub boxes: &'a BTreeMap<String, CompiledBox>,
    pub cameras: &'a [CameraTarget],
}

/// The transition into a page that plays from `start_sec` to `end_sec`.
pub(super) fn transition_event(
    page_index: usize,
    page_id: &str,
    transition: &CompiledTransition,
    start_sec: f64,
    end_sec: f64,
) -> MotionEvent {
    let arrive_sec = start_sec + transition.easing.arrive_ms(transition.duration_ms) / 1000.0;
    MotionEvent {
        kind: "transition",
        page: page_index + 1,
        page_id: page_id.to_owned(),
        node: None,
        step: 0,
        preset: transition.kind.clone(),
        start_sec,
        end_sec,
        arrive_sec: arrive_sec.min(end_sec),
        r#box: None,
        from: None,
        to: None,
    }
}

/// The cue and camera events of one page, cues first, each in step order.
pub(super) fn page_events(page: PageEvents<'_>) -> Vec<MotionEvent> {
    let mut out = Vec::new();
    for (step, cues) in &page.plan.steps {
        let Some(&base) = page.step_starts.get(step) else {
            continue;
        };
        for cue in cues {
            out.push(cue_event(page, *step, base, cue));
        }
    }
    // `resolve_camera_targets` maps the plan's keyframes one to one, in order.
    for (cam, target) in page.plan.cameras.iter().zip(page.cameras) {
        let Some(&start_sec) = page.step_starts.get(&target.step) else {
            continue;
        };
        let from = evaluate_camera(
            page.cameras,
            MotionQuery::StepProgress {
                step: target.step,
                t_ms: 0.0,
            },
        );
        let to = target.pose;
        out.push(MotionEvent {
            kind: "camera",
            page: page.page_index + 1,
            page_id: page.page_id.to_owned(),
            node: cam.focus.clone(),
            step: target.step,
            preset: "camera".to_owned(),
            start_sec,
            end_sec: start_sec + target.duration_ms.max(0.0) / 1000.0,
            arrive_sec: start_sec + target.easing.arrive_ms(target.duration_ms) / 1000.0,
            r#box: cam.focus.as_ref().and_then(|id| box_of(page.boxes, id)),
            from: Some([from.tx, from.ty, from.zoom, 0.0, 1.0]),
            to: Some([to.tx, to.ty, to.zoom, 0.0, 1.0]),
        });
    }
    out
}

fn cue_event(page: PageEvents<'_>, step: u32, base: f64, cue: &CompiledCue) -> MotionEvent {
    let start_sec = base + cue.delay_ms / 1000.0;
    let pose = |p: CuePose| [p.tx, p.ty, p.scale, p.rotate_deg, p.opacity];
    let (from, to) = (pose(cue.from), pose(cue.to));
    // A `lines` or `series` cue with no pose change fades the focus or the
    // series over its duration: name the event after what it changes.
    let reveal = if from == to && cue.follow.is_none() {
        if cue.lines.is_some() {
            Some("lines")
        } else if cue.series.is_some() {
            Some("series")
        } else {
            None
        }
    } else {
        None
    };
    let preset = reveal.map_or_else(|| cue.preset.clone(), str::to_owned);
    let end_sec = start_sec + cue.duration_ms / 1000.0;
    let arrive_sec = start_sec + cue.easing.arrive_ms(cue.duration_ms) / 1000.0;
    MotionEvent {
        kind: "cue",
        page: page.page_index + 1,
        page_id: page.page_id.to_owned(),
        node: Some(cue.node_id.clone()),
        step,
        preset,
        start_sec,
        end_sec,
        arrive_sec,
        r#box: box_of(page.boxes, &cue.node_id),
        from: Some(from),
        to: Some(to),
    }
}

fn box_of(boxes: &BTreeMap<String, CompiledBox>, id: &str) -> Option<[f64; 4]> {
    boxes
        .get(id)
        .map(|b| [b.rect.x, b.rect.y, b.rect.w, b.rect.h])
}
