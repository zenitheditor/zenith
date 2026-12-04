//! KDL transform helpers for motion tokens, page motion metadata, and inline
//! per-node `motion { cue ... }` blocks.

use std::collections::{BTreeMap, BTreeSet};

use kdl::{KdlEntry, KdlNode, KdlValue};

use crate::ast::motion::{
    CameraKeyframe, Duration, DurationUnit, EasingLiteral, MotionCue, MotionDefaults,
    MotionDurationRef, MotionEasingRef, NodeMotion, PageTransition, StepHold,
};
use crate::ast::token::{TokenLiteral, TokenValue};
use crate::error::{ParseError, ParseErrorCode};

use super::helpers::{
    entry_annotation, node_span, optional_bool_prop, optional_f64_prop, optional_i64_prop,
    optional_string_prop,
};

/// Parse a `Duration` from a KDL entry such as `(ms)220` or `(s)0.4`.
pub(super) fn entry_to_duration(entry: &KdlEntry) -> Option<Duration> {
    let value = match entry.value() {
        KdlValue::Integer(i) => *i as f64,
        KdlValue::Float(f) => *f,
        _ => return None,
    };
    let unit = entry_annotation(entry).map(DurationUnit::from_annotation)?;
    Some(Duration { value, unit })
}

/// Parse an optional `Duration` property by name.
pub(super) fn optional_duration_prop(node: &KdlNode, name: &str) -> Option<Duration> {
    node.entry(name).and_then(entry_to_duration)
}

/// Parse a duration reference: `(token)"motion.fast"` or `(ms)220` / `(s)0.4`.
pub(super) fn entry_to_duration_ref(entry: &KdlEntry) -> Option<MotionDurationRef> {
    if entry_annotation(entry) == Some("token") {
        return entry
            .value()
            .as_string()
            .map(|id| MotionDurationRef::Token(id.to_owned()));
    }
    entry_to_duration(entry).map(MotionDurationRef::Literal)
}

/// Parse an optional duration reference property by name.
pub(super) fn optional_duration_ref_prop(node: &KdlNode, name: &str) -> Option<MotionDurationRef> {
    node.entry(name).and_then(entry_to_duration_ref)
}

/// Parse an easing reference: `(token)"motion.spring"` or named string `"ease-out"`.
pub(super) fn entry_to_easing_ref(entry: &KdlEntry) -> Option<MotionEasingRef> {
    let s = entry.value().as_string()?;
    if entry_annotation(entry) == Some("token") {
        return Some(MotionEasingRef::Token(s.to_owned()));
    }
    if s == "linear" {
        Some(MotionEasingRef::Literal(EasingLiteral::Linear))
    } else {
        Some(MotionEasingRef::Literal(EasingLiteral::Named(s.to_owned())))
    }
}

/// Parse an optional easing reference property by name.
pub(super) fn optional_easing_ref_prop(node: &KdlNode, name: &str) -> Option<MotionEasingRef> {
    node.entry(name).and_then(entry_to_easing_ref)
}

/// Parse a `type="duration"` token value (`value=(ms)220` or `value=(token)"..."`).
pub(super) fn transform_duration_token(node: &KdlNode) -> Result<TokenValue, ParseError> {
    let entry = node.entry("value").ok_or_else(|| {
        ParseError::at(
            node_span(node),
            ParseErrorCode::InvalidPropertyValue,
            "duration token is missing required `value` property",
        )
    })?;
    if entry_annotation(entry) == Some("token")
        && let Some(id) = entry.value().as_string()
    {
        return Ok(TokenValue::Reference {
            token_id: id.to_owned(),
        });
    }
    if let Some(dur) = entry_to_duration(entry) {
        return Ok(TokenValue::Literal(TokenLiteral::Duration(dur)));
    }
    Err(ParseError::at(
        node_span(node),
        ParseErrorCode::InvalidPropertyValue,
        "duration token `value` must be a `(ms)` or `(s)` duration or `(token)` reference",
    ))
}

/// Parse a `type="easing"` token value from either `value="..."` / `value=(token)"..."`
/// or a child block (`linear`, `cubic-bezier x1 y1 x2 y2`, `spring stiffness=...`, `steps N`).
pub(super) fn transform_easing_token(node: &KdlNode) -> Result<TokenValue, ParseError> {
    if let Some(entry) = node.entry("value") {
        if entry_annotation(entry) == Some("token")
            && let Some(id) = entry.value().as_string()
        {
            return Ok(TokenValue::Reference {
                token_id: id.to_owned(),
            });
        }
        if let Some(s) = entry.value().as_string() {
            let lit = if s == "linear" {
                EasingLiteral::Linear
            } else {
                EasingLiteral::Named(s.to_owned())
            };
            return Ok(TokenValue::Literal(TokenLiteral::Easing(lit)));
        }
    }

    if let Some(children) = node.children() {
        for child in children.nodes() {
            if let Some(lit) = parse_easing_child(child) {
                return Ok(TokenValue::Literal(TokenLiteral::Easing(lit)));
            }
        }
    }

    Err(ParseError::at(
        node_span(node),
        ParseErrorCode::InvalidPropertyValue,
        "easing token requires a `value` string/token or a child `linear`, `cubic-bezier`, `spring`, or `steps` node",
    ))
}

fn parse_easing_child(child: &KdlNode) -> Option<EasingLiteral> {
    match child.name().value() {
        "linear" => Some(EasingLiteral::Linear),
        "cubic-bezier" => {
            let nums: Vec<f64> = child
                .entries()
                .iter()
                .filter(|e| e.name().is_none())
                .filter_map(|e| match e.value() {
                    KdlValue::Integer(i) => Some(*i as f64),
                    KdlValue::Float(f) => Some(*f),
                    _ => None,
                })
                .collect();
            let [x1, y1, x2, y2] = nums.as_slice() else {
                return None;
            };
            Some(EasingLiteral::CubicBezier {
                x1: *x1,
                y1: *y1,
                x2: *x2,
                y2: *y2,
            })
        }
        "spring" => {
            let stiffness = optional_f64_prop(child, "stiffness").unwrap_or(260.0);
            let damping = optional_f64_prop(child, "damping").unwrap_or(24.0);
            let mass = optional_f64_prop(child, "mass").unwrap_or(1.0);
            let velocity = optional_f64_prop(child, "velocity").unwrap_or(0.0);
            Some(EasingLiteral::Spring {
                stiffness,
                damping,
                mass,
                velocity,
            })
        }
        "steps" => {
            let count = child
                .entries()
                .iter()
                .find(|e| e.name().is_none())
                .and_then(|e| e.value().as_integer())
                .and_then(|n| u32::try_from(n).ok())
                .or_else(|| {
                    optional_i64_prop(child, "count").and_then(|n| u32::try_from(n).ok())
                })?;
            let position = optional_string_prop(child, "position").map(str::to_owned);
            Some(EasingLiteral::Steps { count, position })
        }
        _ => None,
    }
}

/// Parse a `transition kind="morph" duration=... easing=...` child of `page`.
pub(super) fn transform_page_transition(node: &KdlNode) -> PageTransition {
    let kind = optional_string_prop(node, "kind")
        .or_else(|| {
            node.entries()
                .iter()
                .find(|e| e.name().is_none())
                .and_then(|e| e.value().as_string())
        })
        .unwrap_or("fade")
        .to_owned();
    let duration = optional_duration_ref_prop(node, "duration");
    let easing = optional_easing_ref_prop(node, "easing");
    PageTransition {
        kind,
        duration,
        easing,
        source_span: node_span(node),
    }
}

/// Parse a `notes "..."` child of `page`.
pub(super) fn transform_page_notes(node: &KdlNode) -> Option<String> {
    node.entries()
        .iter()
        .find(|e| e.name().is_none())
        .and_then(|e| e.value().as_string())
        .or_else(|| optional_string_prop(node, "text"))
        .map(str::to_owned)
}

/// Parse a `motion-defaults` child of `page`.
pub(super) fn transform_motion_defaults(node: &KdlNode) -> MotionDefaults {
    MotionDefaults {
        enter: optional_string_prop(node, "enter").map(str::to_owned),
        duration: optional_duration_ref_prop(node, "duration"),
        easing: optional_easing_ref_prop(node, "easing"),
        source_span: node_span(node),
    }
}

/// Parse a `hold step=N duration=(s)X` child of `page`.
pub(super) fn transform_step_hold(node: &KdlNode) -> StepHold {
    StepHold {
        step: optional_i64_prop(node, "step")
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0),
        duration: optional_duration_prop(node, "duration"),
        source_span: node_span(node),
    }
}

/// Parse a `camera step=... pan-x=... pan-y=... zoom=... focus="..."` child of `page`.
pub(super) fn transform_camera_keyframe(node: &KdlNode) -> CameraKeyframe {
    let step = optional_i64_prop(node, "step")
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(1);
    CameraKeyframe {
        step,
        pan_x: optional_f64_prop(node, "pan-x").or_else(|| optional_f64_prop(node, "x")),
        pan_y: optional_f64_prop(node, "pan-y").or_else(|| optional_f64_prop(node, "y")),
        zoom: optional_f64_prop(node, "zoom"),
        focus: optional_string_prop(node, "focus").map(str::to_owned),
        duration: optional_duration_ref_prop(node, "duration"),
        easing: optional_easing_ref_prop(node, "easing"),
        source_span: node_span(node),
    }
}

/// Parse an inline `motion { cue ... }` child block of a renderable node.
pub(super) fn transform_node_motion(node: &KdlNode) -> NodeMotion {
    let morph_key = optional_string_prop(node, "morph-key")
        .or_else(|| optional_string_prop(node, "morph_key"))
        .map(str::to_owned);
    let stagger = optional_duration_ref_prop(node, "stagger");
    let mut cues = Vec::new();
    if let Some(children) = node.children() {
        for child in children.nodes() {
            if child.name().value() == "cue" {
                let step = optional_i64_prop(child, "step")
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(1);
                let trigger = optional_string_prop(child, "trigger").map(str::to_owned);
                let preset = optional_string_prop(child, "preset").map(str::to_owned);
                let delay = optional_duration_ref_prop(child, "delay");
                let duration = optional_duration_ref_prop(child, "duration");
                let easing = optional_easing_ref_prop(child, "easing");
                let tx = optional_f64_prop(child, "tx");
                let ty = optional_f64_prop(child, "ty");
                let scale = optional_f64_prop(child, "scale");
                let rotate = optional_f64_prop(child, "rotate");
                let opacity = optional_f64_prop(child, "opacity");
                let follow = optional_string_prop(child, "follow").map(str::to_owned);
                let auto_orient = optional_bool_prop(child, "auto-orient");
                let lines = optional_string_prop(child, "lines").map(str::to_owned);
                let series = optional_string_prop(child, "series").map(str::to_owned);
                let stray_entries = cue_stray_entries(child);
                cues.push(MotionCue {
                    step,
                    trigger,
                    preset,
                    delay,
                    duration,
                    easing,
                    tx,
                    ty,
                    scale,
                    rotate,
                    opacity,
                    follow,
                    auto_orient,
                    lines,
                    series,
                    stray_entries,
                    source_span: node_span(child),
                });
            }
        }
    }
    NodeMotion {
        morph_key,
        stagger,
        cues,
        source_span: node_span(node),
    }
}

/// Property names a `cue` takes.
const CUE_PROPS: &[&str] = &[
    "step",
    "trigger",
    "preset",
    "delay",
    "duration",
    "easing",
    "tx",
    "ty",
    "scale",
    "rotate",
    "opacity",
    "follow",
    "auto-orient",
    "lines",
    "series",
];

/// Describe each entry of a `cue` node that a cue does not take: positional
/// values, unknown property names, and repeats of a property.
fn cue_stray_entries(node: &KdlNode) -> Vec<String> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut out = Vec::new();
    for entry in node.entries() {
        match entry.name() {
            None => out.push(format!("extra value `{}`", entry.value())),
            Some(name) => {
                let key = name.value();
                if !CUE_PROPS.contains(&key) {
                    out.push(format!("unknown property `{key}`"));
                } else if !seen.insert(key) {
                    out.push(format!("repeated property `{key}`"));
                }
            }
        }
    }
    out
}

/// Recursively scan a renderable KDL node subtree and extract any inline
/// `motion { ... }` child blocks into `out`, keyed by node `id`.
pub(super) fn collect_inline_node_motions(node: &KdlNode, out: &mut BTreeMap<String, NodeMotion>) {
    let Some(children) = node.children() else {
        return;
    };
    let node_id = optional_string_prop(node, "id");
    for child in children.nodes() {
        if child.name().value() == "motion" {
            if let Some(id) = node_id
                && !id.is_empty()
            {
                let motion = transform_node_motion(child);
                if !motion.is_empty() {
                    out.insert(id.to_owned(), motion);
                }
            }
        } else {
            collect_inline_node_motions(child, out);
        }
    }
}
