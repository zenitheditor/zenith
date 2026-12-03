//! Timeline compilation from `.zen` `Page` + resolved tokens into a deterministic [`MotionPlan`].

use std::collections::BTreeMap;

use zenith_core::{
    EasingLiteral, MotionCue, MotionDefaults, MotionDurationRef, MotionEasingRef, Node, Page,
    ResolvedToken, ResolvedValue,
};
use zenith_geometry::{CubicBezierEasing, SpringParams, spring_settling_time};

const DEFAULT_DURATION_MS: f64 = 320.0;

/// Resolved deterministic easing curve for a cue or page transition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResolvedEasing {
    Linear,
    CubicBezier(CubicBezierEasing),
    Spring(SpringParams),
    Steps { count: u32, jump_end: bool },
}

impl ResolvedEasing {
    /// Evaluate easing progress at normalized time `t` in `[0.0, 1.0]` and total `duration_ms`.
    #[must_use]
    pub fn eval(self, t: f64, duration_ms: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            ResolvedEasing::Linear => t,
            ResolvedEasing::CubicBezier(cb) => cb.eval(t).unwrap_or(t),
            ResolvedEasing::Spring(params) => {
                let t_sec = (t * duration_ms.max(0.0)) / 1000.0;
                zenith_geometry::eval_spring(params, t_sec).unwrap_or(t)
            }
            ResolvedEasing::Steps { count, jump_end } => {
                let n = f64::from(count.max(1));
                if jump_end {
                    (t * n).floor() / n
                } else {
                    ((t * n).floor() + 1.0).min(n) / n
                }
            }
        }
    }
}

/// How a cue starts relative to the step or previous cue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CueTrigger {
    OnClick,
    WithPrev,
    AfterPrev,
}

impl CueTrigger {
    #[must_use]
    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s {
            Some("with-prev") => Self::WithPrev,
            Some("after-prev") => Self::AfterPrev,
            _ => Self::OnClick,
        }
    }
}

/// Resolved page-level transition.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledTransition {
    pub kind: String,
    pub duration_ms: f64,
    pub easing: ResolvedEasing,
}

/// Keyframe endpoint values for a single cue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CuePose {
    pub tx: f64,
    pub ty: f64,
    pub scale: f64,
    pub rotate_deg: f64,
    pub opacity: f64,
}

impl Default for CuePose {
    fn default() -> Self {
        Self {
            tx: 0.0,
            ty: 0.0,
            scale: 1.0,
            rotate_deg: 0.0,
            opacity: 1.0,
        }
    }
}

/// Resolved page-level camera track keyframe.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledCameraKeyframe {
    pub step: u32,
    pub pan_x: f64,
    pub pan_y: f64,
    pub zoom: f64,
    pub focus: Option<String>,
    pub duration_ms: f64,
    pub easing: ResolvedEasing,
}

/// One resolved, scheduled animation cue on a concrete node.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledCue {
    pub node_id: String,
    pub step: u32,
    pub trigger: CueTrigger,
    pub preset: String,
    pub delay_ms: f64,
    pub duration_ms: f64,
    pub easing: ResolvedEasing,
    pub from: CuePose,
    pub to: CuePose,
    pub is_entrance: bool,
    pub is_exit: bool,
    pub draw: bool,
    pub write: bool,
    pub follow: Option<String>,
    pub auto_orient: bool,
    pub lines: Option<String>,
    pub series: Option<String>,
}

/// Deterministic compiled motion plan for one page.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionPlan {
    pub page_id: String,
    pub max_step: u32,
    pub transition: Option<CompiledTransition>,
    /// Ordered page-level camera track keyframes.
    pub cameras: Vec<CompiledCameraKeyframe>,
    /// Cues grouped by 1-based click step in deterministic order.
    pub steps: BTreeMap<u32, Vec<CompiledCue>>,
    /// Explicit `node_id -> morph_key` overrides declared on this page.
    pub morph_keys: BTreeMap<String, String>,
}

/// Compile a page's motion metadata and inline node `motion {}` blocks into a [`MotionPlan`].
#[must_use]
pub fn compile_page_motion(page: &Page, resolved: &BTreeMap<String, ResolvedToken>) -> MotionPlan {
    let defaults = page.motion.defaults.as_ref();
    let transition = page.motion.transition.as_ref().map(|tr| {
        let easing = resolve_easing_ref(tr.easing.as_ref(), resolved, defaults);
        let duration_ms = resolve_duration_ms(tr.duration.as_ref(), easing, resolved, defaults);
        CompiledTransition {
            kind: tr.kind.clone(),
            duration_ms,
            easing,
        }
    });

    let mut steps: BTreeMap<u32, Vec<CompiledCue>> = BTreeMap::new();
    let mut morph_keys: BTreeMap<String, String> = BTreeMap::new();
    let mut max_step = 0u32;

    // Build a lookup from container node_id -> direct child node ids for `stagger`.
    let mut container_children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    collect_container_children(&page.children, &mut container_children);

    for (node_id, node_motion) in &page.motion.nodes {
        if let Some(key) = &node_motion.morph_key {
            morph_keys.insert(node_id.clone(), key.clone());
        }
        let stagger_ms = node_motion
            .stagger
            .as_ref()
            .and_then(|d| resolve_duration_ref_only(d, resolved))
            .unwrap_or(0.0)
            .max(0.0);

        let target_ids: Vec<String> = if stagger_ms > 0.0 {
            container_children
                .get(node_id)
                .filter(|kids| !kids.is_empty())
                .cloned()
                .unwrap_or_else(|| vec![node_id.clone()])
        } else {
            vec![node_id.clone()]
        };

        for cue in &node_motion.cues {
            if cue.step == 0 {
                continue;
            }
            max_step = max_step.max(cue.step);
            let base_delay = cue
                .delay
                .as_ref()
                .and_then(|d| resolve_duration_ref_only(d, resolved))
                .unwrap_or(0.0)
                .max(0.0);
            let easing = resolve_easing_ref(cue.easing.as_ref(), resolved, defaults);
            let duration_ms =
                resolve_duration_ms(cue.duration.as_ref(), easing, resolved, defaults);
            let preset = cue
                .preset
                .as_deref()
                .or_else(|| defaults.and_then(|d| d.enter.as_deref()))
                .unwrap_or("fade")
                .to_owned();
            let (from, to, is_entrance, is_exit) = pose_for_cue(&preset, cue);
            let trigger = CueTrigger::from_str_opt(cue.trigger.as_deref());
            let draw = preset == "draw";
            let write = preset == "write";

            for (child_idx, target_id) in target_ids.iter().enumerate() {
                let compiled = CompiledCue {
                    node_id: target_id.clone(),
                    step: cue.step,
                    trigger,
                    preset: preset.clone(),
                    delay_ms: base_delay + stagger_ms * child_idx as f64,
                    duration_ms,
                    easing,
                    from,
                    to,
                    is_entrance,
                    is_exit,
                    draw,
                    write,
                    follow: cue.follow.clone(),
                    auto_orient: cue.auto_orient.unwrap_or(false),
                    lines: cue.lines.clone(),
                    series: cue.series.clone(),
                };
                steps.entry(cue.step).or_default().push(compiled);
            }
        }
    }

    // Chain `AfterPrev` triggers sequentially within each step so both
    // continuous frame rendering and HTML WAAPI export agree on exact start delays.
    for step_cues in steps.values_mut() {
        let mut prev_end_ms = 0.0_f64;
        for cue in step_cues.iter_mut() {
            if cue.trigger == CueTrigger::AfterPrev {
                cue.delay_ms += prev_end_ms;
            }
            prev_end_ms = prev_end_ms.max(cue.delay_ms + cue.duration_ms);
        }
    }

    let mut cameras = Vec::with_capacity(page.motion.camera.len());
    for cam in &page.motion.camera {
        max_step = max_step.max(cam.step);
        let easing = resolve_easing_ref(cam.easing.as_ref(), resolved, defaults);
        let duration_ms = resolve_duration_ms(cam.duration.as_ref(), easing, resolved, defaults);
        cameras.push(CompiledCameraKeyframe {
            step: cam.step,
            pan_x: cam.pan_x.unwrap_or(0.0),
            pan_y: cam.pan_y.unwrap_or(0.0),
            zoom: cam.zoom.unwrap_or(1.0).max(0.05),
            focus: cam.focus.clone(),
            duration_ms,
            easing,
        });
    }
    cameras.sort_by_key(|c| c.step);

    MotionPlan {
        page_id: page.id.clone(),
        max_step,
        transition,
        cameras,
        steps,
        morph_keys,
    }
}

fn collect_container_children(nodes: &[Node], out: &mut BTreeMap<String, Vec<String>>) {
    for node in nodes {
        match node {
            Node::Group(g) => {
                let kids: Vec<String> = g
                    .children
                    .iter()
                    .filter_map(|c| c.id().map(str::to_owned))
                    .collect();
                out.insert(g.id.clone(), kids);
                collect_container_children(&g.children, out);
            }
            Node::Frame(f) => {
                let kids: Vec<String> = f
                    .children
                    .iter()
                    .filter_map(|c| c.id().map(str::to_owned))
                    .collect();
                out.insert(f.id.clone(), kids);
                collect_container_children(&f.children, out);
            }
            Node::Rect(_)
            | Node::Ellipse(_)
            | Node::Line(_)
            | Node::Path(_)
            | Node::Polygon(_)
            | Node::Polyline(_)
            | Node::Shape(_)
            | Node::Text(_)
            | Node::Code(_)
            | Node::Image(_)
            | Node::Chart(_)
            | Node::Table(_)
            | Node::Connector(_)
            | Node::Instance(_)
            | Node::Field(_)
            | Node::Footnote(_)
            | Node::Toc(_)
            | Node::Pattern(_)
            | Node::Mesh(_)
            | Node::Light(_)
            | Node::Unknown(_) => {}
        }
    }
}

fn pose_for_cue(preset: &str, cue: &MotionCue) -> (CuePose, CuePose, bool, bool) {
    let mut from = CuePose::default();
    let mut to = CuePose::default();
    let mut is_entrance = false;
    let mut is_exit = false;

    match preset {
        "fade" => {
            from.opacity = 0.0;
            is_entrance = true;
        }
        "fade-up" => {
            from.opacity = 0.0;
            from.ty = 28.0;
            is_entrance = true;
        }
        "fade-down" => {
            from.opacity = 0.0;
            from.ty = -28.0;
            is_entrance = true;
        }
        "fade-left" => {
            from.opacity = 0.0;
            from.tx = 36.0;
            is_entrance = true;
        }
        "fade-right" => {
            from.opacity = 0.0;
            from.tx = -36.0;
            is_entrance = true;
        }
        "scale-in" => {
            from.opacity = 0.0;
            from.scale = 0.88;
            is_entrance = true;
        }
        "pop" => {
            from.opacity = 0.0;
            from.scale = 0.72;
            is_entrance = true;
        }
        "draw" | "write" => {
            is_entrance = true;
        }
        "fade-out" => {
            to.opacity = 0.0;
            is_exit = true;
        }
        "scale-out" => {
            to.opacity = 0.0;
            to.scale = 0.88;
            is_exit = true;
        }
        "pulse" => {
            to.scale = 1.06;
        }
        _ => {
            // Custom transform/opacity cue when explicit targets are supplied.
        }
    }

    if let Some(v) = cue.tx {
        to.tx = v;
    }
    if let Some(v) = cue.ty {
        to.ty = v;
    }
    if let Some(v) = cue.scale {
        to.scale = v;
    }
    if let Some(v) = cue.rotate {
        to.rotate_deg = v;
    }
    if let Some(v) = cue.opacity {
        to.opacity = v.clamp(0.0, 1.0);
    }

    (from, to, is_entrance, is_exit)
}

fn resolve_duration_ref_only(
    dur: &MotionDurationRef,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> Option<f64> {
    match dur {
        MotionDurationRef::Literal(d) => d.to_ms(),
        MotionDurationRef::Token(id) => match resolved.get(id.as_str()).map(|t| &t.value) {
            Some(ResolvedValue::Duration(d)) => d.to_ms(),
            Some(
                ResolvedValue::Color(_)
                | ResolvedValue::CmykColor { .. }
                | ResolvedValue::Dimension(_)
                | ResolvedValue::Number(_)
                | ResolvedValue::FontFamily(_)
                | ResolvedValue::FontWeight(_)
                | ResolvedValue::Gradient(_)
                | ResolvedValue::Shadow(_)
                | ResolvedValue::Filter(_)
                | ResolvedValue::Mask(_)
                | ResolvedValue::Easing(_),
            )
            | None => None,
        },
    }
}

fn resolve_duration_ms(
    dur: Option<&MotionDurationRef>,
    easing: ResolvedEasing,
    resolved: &BTreeMap<String, ResolvedToken>,
    defaults: Option<&MotionDefaults>,
) -> f64 {
    if let Some(ms) = dur
        .or_else(|| defaults.and_then(|d| d.duration.as_ref()))
        .and_then(|d| resolve_duration_ref_only(d, resolved))
        && ms >= 0.0
    {
        return ms;
    }
    if let ResolvedEasing::Spring(params) = easing
        && let Ok(t_sec) = spring_settling_time(params, 1e-4)
    {
        return (t_sec * 1000.0).clamp(60.0, 5000.0);
    }
    DEFAULT_DURATION_MS
}

fn resolve_easing_ref(
    easing: Option<&MotionEasingRef>,
    resolved: &BTreeMap<String, ResolvedToken>,
    defaults: Option<&MotionDefaults>,
) -> ResolvedEasing {
    let target = easing.or_else(|| defaults.and_then(|d| d.easing.as_ref()));
    let Some(target) = target else {
        return default_ease_out();
    };
    let lit = match target {
        MotionEasingRef::Literal(lit) => Some(lit),
        MotionEasingRef::Token(id) => match resolved.get(id.as_str()).map(|t| &t.value) {
            Some(ResolvedValue::Easing(lit)) => Some(lit),
            Some(
                ResolvedValue::Color(_)
                | ResolvedValue::CmykColor { .. }
                | ResolvedValue::Dimension(_)
                | ResolvedValue::Number(_)
                | ResolvedValue::FontFamily(_)
                | ResolvedValue::FontWeight(_)
                | ResolvedValue::Gradient(_)
                | ResolvedValue::Shadow(_)
                | ResolvedValue::Filter(_)
                | ResolvedValue::Mask(_)
                | ResolvedValue::Duration(_),
            )
            | None => None,
        },
    };
    match lit {
        Some(EasingLiteral::Linear) => ResolvedEasing::Linear,
        Some(EasingLiteral::CubicBezier { x1, y1, x2, y2 }) => {
            CubicBezierEasing::new(*x1, *y1, *x2, *y2)
                .map_or_else(|_| default_ease_out(), ResolvedEasing::CubicBezier)
        }
        Some(EasingLiteral::Spring {
            stiffness,
            damping,
            mass,
            velocity,
        }) => {
            let params = SpringParams {
                stiffness: *stiffness,
                damping: *damping,
                mass: *mass,
                velocity: *velocity,
            };
            if params.validate().is_ok() {
                ResolvedEasing::Spring(params)
            } else {
                default_ease_out()
            }
        }
        Some(EasingLiteral::Steps { count, position }) => ResolvedEasing::Steps {
            count: (*count).max(1),
            jump_end: position.as_deref() != Some("start"),
        },
        Some(EasingLiteral::Named(name)) => resolve_named_easing(name),
        None => default_ease_out(),
    }
}

fn resolve_named_easing(name: &str) -> ResolvedEasing {
    match name {
        "linear" => ResolvedEasing::Linear,
        "ease" => bezier(0.25, 0.1, 0.25, 1.0),
        "ease-in" => bezier(0.42, 0.0, 1.0, 1.0),
        "ease-out" => default_ease_out(),
        "ease-in-out" => bezier(0.42, 0.0, 0.58, 1.0),
        "snappy" => ResolvedEasing::Spring(SpringParams::new(320.0, 28.0, 1.0)),
        "gentle" => ResolvedEasing::Spring(SpringParams::new(170.0, 24.0, 1.0)),
        "bouncy" => ResolvedEasing::Spring(SpringParams::new(300.0, 16.0, 1.0)),
        _ => default_ease_out(),
    }
}

fn default_ease_out() -> ResolvedEasing {
    bezier(0.22, 1.0, 0.36, 1.0)
}

fn bezier(x1: f64, y1: f64, x2: f64, y2: f64) -> ResolvedEasing {
    CubicBezierEasing::new(x1, y1, x2, y2)
        .map_or(ResolvedEasing::Linear, ResolvedEasing::CubicBezier)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenith_core::ast::{CUE_PRESETS, CUE_TRIGGERS, NAMED_EASINGS};

    fn bare_cue() -> MotionCue {
        MotionCue {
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
            source_span: None,
        }
    }

    #[test]
    fn every_documented_preset_has_a_pose() {
        let cue = bare_cue();
        let unknown = pose_for_cue("not-a-preset", &cue);
        for preset in CUE_PRESETS {
            assert_ne!(
                pose_for_cue(preset, &cue),
                unknown,
                "preset '{preset}' is listed in CUE_PRESETS but falls through to the custom arm"
            );
        }
    }

    #[test]
    fn every_documented_named_easing_resolves() {
        for name in NAMED_EASINGS {
            let resolved = resolve_named_easing(name);
            if *name != "ease-out" {
                assert_ne!(
                    resolved,
                    default_ease_out(),
                    "named easing '{name}' falls through to the default"
                );
            }
        }
    }

    #[test]
    fn every_documented_trigger_parses() {
        assert_eq!(
            CueTrigger::from_str_opt(Some("on-click")),
            CueTrigger::OnClick
        );
        for trigger in CUE_TRIGGERS {
            let parsed = CueTrigger::from_str_opt(Some(trigger));
            let expected = match *trigger {
                "with-prev" => CueTrigger::WithPrev,
                "after-prev" => CueTrigger::AfterPrev,
                _ => CueTrigger::OnClick,
            };
            assert_eq!(parsed, expected, "trigger '{trigger}'");
        }
    }
}
