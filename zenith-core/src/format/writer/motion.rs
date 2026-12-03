//! Canonical `.zen` formatter for motion tokens, page motion metadata, and
//! inline per-node `motion { cue ... }` blocks.

use std::fmt::Write as _;

use crate::ast::motion::{
    CameraKeyframe, EasingLiteral, MotionCue, MotionDefaults, MotionDurationRef, MotionEasingRef,
    NodeMotion, PageMotion, PageTransition,
};

use super::primitives::{escape_kdl_string, fmt_f64, indent};

/// Format a `MotionDurationRef` property value (`(ms)220` or `(token)"..."`).
fn write_duration_ref(out: &mut String, key: &str, dur: &MotionDurationRef) {
    out.push(' ');
    out.push_str(key);
    out.push('=');
    match dur {
        MotionDurationRef::Literal(d) => out.push_str(&d.to_kdl_string()),
        MotionDurationRef::Token(id) => {
            out.push_str("(token)\"");
            out.push_str(id);
            out.push('"');
        }
    }
}

/// Format a `MotionEasingRef` property value (`"ease-out"` or `(token)"..."`).
fn write_easing_ref(out: &mut String, key: &str, easing: &MotionEasingRef) {
    out.push(' ');
    out.push_str(key);
    out.push('=');
    match easing {
        MotionEasingRef::Token(id) => {
            out.push_str("(token)\"");
            out.push_str(id);
            out.push('"');
        }
        MotionEasingRef::Literal(lit) => match lit {
            EasingLiteral::Linear => out.push_str("\"linear\""),
            EasingLiteral::Named(name) => {
                out.push('"');
                out.push_str(&escape_kdl_string(name));
                out.push('"');
            }
            EasingLiteral::CubicBezier { .. }
            | EasingLiteral::Spring { .. }
            | EasingLiteral::Steps { .. } => {
                // Complex inline easings are authored via easing tokens.
                out.push_str("\"ease\"");
            }
        },
    }
}

/// Format an `EasingLiteral` token body (`value="..."` or `{ spring ... }`).
pub(super) fn write_easing_token_body(easing: &EasingLiteral, out: &mut String, depth: usize) {
    match easing {
        EasingLiteral::Linear => {
            out.push_str(" value=\"linear\"\n");
        }
        EasingLiteral::Named(name) => {
            out.push_str(" value=\"");
            out.push_str(&escape_kdl_string(name));
            out.push_str("\"\n");
        }
        EasingLiteral::CubicBezier { x1, y1, x2, y2 } => {
            out.push_str(" {\n");
            indent(out, depth + 1);
            out.push_str("cubic-bezier ");
            out.push_str(&fmt_f64(*x1));
            out.push(' ');
            out.push_str(&fmt_f64(*y1));
            out.push(' ');
            out.push_str(&fmt_f64(*x2));
            out.push(' ');
            out.push_str(&fmt_f64(*y2));
            out.push('\n');
            indent(out, depth);
            out.push_str("}\n");
        }
        EasingLiteral::Spring {
            stiffness,
            damping,
            mass,
            velocity,
        } => {
            out.push_str(" {\n");
            indent(out, depth + 1);
            out.push_str("spring stiffness=");
            out.push_str(&fmt_f64(*stiffness));
            out.push_str(" damping=");
            out.push_str(&fmt_f64(*damping));
            out.push_str(" mass=");
            out.push_str(&fmt_f64(*mass));
            if *velocity != 0.0 {
                out.push_str(" velocity=");
                out.push_str(&fmt_f64(*velocity));
            }
            out.push('\n');
            indent(out, depth);
            out.push_str("}\n");
        }
        EasingLiteral::Steps { count, position } => {
            out.push_str(" {\n");
            indent(out, depth + 1);
            let _ = write!(out, "steps {count}");
            if let Some(pos) = position {
                out.push_str(" position=\"");
                out.push_str(&escape_kdl_string(pos));
                out.push('"');
            }
            out.push('\n');
            indent(out, depth);
            out.push_str("}\n");
        }
    }
}

/// Format page-level attributes (`auto-advance`, `loop`, `fps`) onto the `page` header line.
pub(super) fn write_page_motion_attrs(motion: &PageMotion, out: &mut String) {
    if let Some(dur) = &motion.auto_advance {
        out.push_str(" auto-advance=");
        out.push_str(&dur.to_kdl_string());
    }
    if let Some(loop_deck) = motion.loop_deck {
        out.push_str(if loop_deck {
            " loop=#true"
        } else {
            " loop=#false"
        });
    }
    if let Some(fps) = motion.fps {
        let _ = write!(out, " fps={fps}");
    }
}

/// Format page-level child blocks (`transition`, `notes`, `motion-defaults`).
pub(super) fn write_page_motion_children(motion: &PageMotion, out: &mut String, depth: usize) {
    if let Some(tr) = &motion.transition {
        write_page_transition(tr, out, depth);
    }
    if let Some(notes) = &motion.notes {
        indent(out, depth);
        out.push_str("notes \"");
        out.push_str(&escape_kdl_string(notes));
        out.push_str("\"\n");
    }
    if let Some(defaults) = &motion.defaults
        && !defaults.is_empty()
    {
        write_motion_defaults(defaults, out, depth);
    }
    for cam in &motion.camera {
        write_camera_keyframe(cam, out, depth);
    }
    for hold in &motion.holds {
        indent(out, depth);
        let _ = write!(out, "hold step={}", hold.step);
        if let Some(dur) = &hold.duration {
            out.push_str(" duration=");
            out.push_str(&dur.to_kdl_string());
        }
        out.push('\n');
    }
}

fn write_camera_keyframe(cam: &CameraKeyframe, out: &mut String, depth: usize) {
    indent(out, depth);
    let _ = write!(out, "camera step={}", cam.step);
    if let Some(focus) = &cam.focus {
        out.push_str(" focus=\"");
        out.push_str(&escape_kdl_string(focus));
        out.push('"');
    }
    if let Some(px) = cam.pan_x {
        out.push_str(" pan-x=");
        out.push_str(&fmt_f64(px));
    }
    if let Some(py) = cam.pan_y {
        out.push_str(" pan-y=");
        out.push_str(&fmt_f64(py));
    }
    if let Some(z) = cam.zoom {
        out.push_str(" zoom=");
        out.push_str(&fmt_f64(z));
    }
    if let Some(dur) = &cam.duration {
        write_duration_ref(out, "duration", dur);
    }
    if let Some(easing) = &cam.easing {
        write_easing_ref(out, "easing", easing);
    }
    out.push('\n');
}

fn write_page_transition(tr: &PageTransition, out: &mut String, depth: usize) {
    indent(out, depth);
    out.push_str("transition kind=\"");
    out.push_str(&escape_kdl_string(&tr.kind));
    out.push('"');
    if let Some(dur) = &tr.duration {
        write_duration_ref(out, "duration", dur);
    }
    if let Some(easing) = &tr.easing {
        write_easing_ref(out, "easing", easing);
    }
    out.push('\n');
}

fn write_motion_defaults(defaults: &MotionDefaults, out: &mut String, depth: usize) {
    indent(out, depth);
    out.push_str("motion-defaults");
    if let Some(enter) = &defaults.enter {
        out.push_str(" enter=\"");
        out.push_str(&escape_kdl_string(enter));
        out.push('"');
    }
    if let Some(dur) = &defaults.duration {
        write_duration_ref(out, "duration", dur);
    }
    if let Some(easing) = &defaults.easing {
        write_easing_ref(out, "easing", easing);
    }
    out.push('\n');
}

/// Format an inline `motion { ... }` child block inside a renderable node.
pub(super) fn write_node_motion_block(motion: &NodeMotion, out: &mut String, depth: usize) {
    if motion.is_empty() {
        return;
    }
    indent(out, depth);
    out.push_str("motion");
    if let Some(key) = &motion.morph_key {
        out.push_str(" morph-key=\"");
        out.push_str(&escape_kdl_string(key));
        out.push('"');
    }
    if let Some(stagger) = &motion.stagger {
        write_duration_ref(out, "stagger", stagger);
    }
    if motion.cues.is_empty() {
        out.push('\n');
        return;
    }
    out.push_str(" {\n");
    for cue in &motion.cues {
        write_motion_cue(cue, out, depth + 1);
    }
    indent(out, depth);
    out.push_str("}\n");
}

fn write_motion_cue(cue: &MotionCue, out: &mut String, depth: usize) {
    indent(out, depth);
    let _ = write!(out, "cue step={}", cue.step);
    if let Some(trigger) = &cue.trigger {
        out.push_str(" trigger=\"");
        out.push_str(&escape_kdl_string(trigger));
        out.push('"');
    }
    if let Some(preset) = &cue.preset {
        out.push_str(" preset=\"");
        out.push_str(&escape_kdl_string(preset));
        out.push('"');
    }
    if let Some(delay) = &cue.delay {
        write_duration_ref(out, "delay", delay);
    }
    if let Some(dur) = &cue.duration {
        write_duration_ref(out, "duration", dur);
    }
    if let Some(easing) = &cue.easing {
        write_easing_ref(out, "easing", easing);
    }
    if let Some(v) = cue.tx {
        out.push_str(" tx=");
        out.push_str(&fmt_f64(v));
    }
    if let Some(v) = cue.ty {
        out.push_str(" ty=");
        out.push_str(&fmt_f64(v));
    }
    if let Some(v) = cue.scale {
        out.push_str(" scale=");
        out.push_str(&fmt_f64(v));
    }
    if let Some(v) = cue.rotate {
        out.push_str(" rotate=");
        out.push_str(&fmt_f64(v));
    }
    if let Some(v) = cue.opacity {
        out.push_str(" opacity=");
        out.push_str(&fmt_f64(v));
    }
    if let Some(follow) = &cue.follow {
        out.push_str(" follow=\"");
        out.push_str(&escape_kdl_string(follow));
        out.push('"');
    }
    if let Some(ao) = cue.auto_orient {
        out.push_str(if ao {
            " auto-orient=#true"
        } else {
            " auto-orient=#false"
        });
    }
    if let Some(lines) = &cue.lines {
        out.push_str(" lines=\"");
        out.push_str(&escape_kdl_string(lines));
        out.push('"');
    }
    if let Some(series) = &cue.series {
        out.push_str(" series=\"");
        out.push_str(&escape_kdl_string(series));
        out.push('"');
    }
    out.push('\n');
}
