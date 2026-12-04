//! Motion and presentation animation AST types.
//!
//! Covers dedicated [`Duration`] time units (`(ms)`, `(s)`), [`EasingLiteral`]
//! curves (linear, cubic-bezier, analytical spring, steps, named), page-level
//! [`PageMotion`] (`transition`, `notes`, `auto-advance`, `loop`, `fps`,
//! `motion-defaults`), and per-node [`NodeMotion`] (`motion { cue ... }`).

use std::collections::BTreeMap;

use crate::ast::Span;
use crate::ast::value::format_number;

/// Cue `preset` names the motion compiler recognizes, in documentation order.
///
/// Entrance: `fade` .. `write`. Exit: `fade-out`, `scale-out`. Emphasis: `pulse`.
/// `move` animates to the cue's pose fields. A cue without a preset is a `move`
/// when it sets a pose field, `follow`, `lines`, or `series`; else it falls back
/// to `motion-defaults enter`, then `fade`.
pub const CUE_PRESETS: &[&str] = &[
    "fade",
    "fade-up",
    "fade-down",
    "fade-left",
    "fade-right",
    "scale-in",
    "pop",
    "draw",
    "write",
    "fade-out",
    "scale-out",
    "pulse",
    "move",
];

/// Cue `trigger` values. `on-click` is the default.
pub const CUE_TRIGGERS: &[&str] = &["on-click", "with-prev", "after-prev"];

/// Page `transition kind` values. `fade` is the default.
pub const TRANSITION_KINDS: &[&str] = &["cut", "fade", "slide", "morph"];

/// Named easing strings accepted wherever an easing literal is allowed.
pub const NAMED_EASINGS: &[&str] = &[
    "linear",
    "ease",
    "ease-in",
    "ease-out",
    "ease-in-out",
    "snappy",
    "gentle",
    "bouncy",
];

/// Time unit for [`Duration`] values in `.zen` documents.
///
/// Kept separate from spatial [`crate::ast::Unit`] so spatial properties never
/// accept time units and `dim_to_px` stays purely geometric.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DurationUnit {
    /// Milliseconds — `(ms)`.
    Ms,
    /// Seconds — `(s)`.
    S,
    /// Unrecognized time annotation preserved verbatim for forward-compat.
    Unknown(String),
}

impl DurationUnit {
    /// Parse a KDL type annotation string (without parentheses).
    pub fn from_annotation(s: &str) -> Self {
        match s {
            "ms" => Self::Ms,
            "s" => Self::S,
            other => Self::Unknown(other.to_owned()),
        }
    }

    /// Canonical KDL annotation string (without parentheses).
    pub fn as_annotation(&self) -> &str {
        match self {
            Self::Ms => "ms",
            Self::S => "s",
            Self::Unknown(s) => s.as_str(),
        }
    }
}

/// A finite time duration with an explicit [`DurationUnit`].
#[derive(Debug, Clone, PartialEq)]
pub struct Duration {
    pub value: f64,
    pub unit: DurationUnit,
}

impl Duration {
    /// Construct a duration in milliseconds.
    #[must_use]
    pub const fn ms(value: f64) -> Self {
        Self {
            value,
            unit: DurationUnit::Ms,
        }
    }

    /// Construct a duration in seconds.
    #[must_use]
    pub const fn seconds(value: f64) -> Self {
        Self {
            value,
            unit: DurationUnit::S,
        }
    }

    /// Convert to milliseconds when the unit is known and the magnitude is finite.
    #[must_use]
    pub fn to_ms(&self) -> Option<f64> {
        if !self.value.is_finite() {
            return None;
        }
        match self.unit {
            DurationUnit::Ms => Some(self.value),
            DurationUnit::S => Some(self.value * 1000.0),
            DurationUnit::Unknown(_) => None,
        }
    }

    /// Convert to seconds when the unit is known and the magnitude is finite.
    #[must_use]
    pub fn to_sec(&self) -> Option<f64> {
        self.to_ms().map(|ms| ms / 1000.0)
    }

    /// Format as canonical KDL syntax, e.g. `(ms)220` or `(s)0.4`.
    #[must_use]
    pub fn to_kdl_string(&self) -> String {
        format!(
            "({}){}",
            self.unit.as_annotation(),
            format_number(self.value)
        )
    }
}

/// An easing curve literal declared in a token or inline motion cue.
#[derive(Debug, Clone, PartialEq)]
pub enum EasingLiteral {
    /// Constant-rate linear easing.
    Linear,
    /// CSS cubic-bezier `(x1, y1, x2, y2)` with `x1, x2 in [0, 1]`.
    CubicBezier { x1: f64, y1: f64, x2: f64, y2: f64 },
    /// Analytical damped harmonic oscillator parameters.
    Spring {
        stiffness: f64,
        damping: f64,
        mass: f64,
        velocity: f64,
    },
    /// Discrete step easing (`steps(count, position)`).
    Steps {
        count: u32,
        position: Option<String>,
    },
    /// Named easing preset (`"ease"`, `"ease-out"`, `"snappy"`, `"gentle"`, `"bouncy"`, …).
    Named(String),
}

/// A duration property value: either a literal [`Duration`] or a `(token)"..."` reference.
#[derive(Debug, Clone, PartialEq)]
pub enum MotionDurationRef {
    Literal(Duration),
    Token(String),
}

/// An easing property value: either a literal [`EasingLiteral`] or a `(token)"..."` reference.
#[derive(Debug, Clone, PartialEq)]
pub enum MotionEasingRef {
    Literal(EasingLiteral),
    Token(String),
}

/// Page-level transition between the previous page and this page.
#[derive(Debug, Clone, PartialEq)]
pub struct PageTransition {
    /// Transition kind: `"cut"`, `"fade"`, `"slide"`, `"morph"`, or unknown (forward-compat).
    pub kind: String,
    pub duration: Option<MotionDurationRef>,
    pub easing: Option<MotionEasingRef>,
    pub source_span: Option<Span>,
}

/// Page- or document-level defaults inherited by `motion { cue ... }` blocks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MotionDefaults {
    pub enter: Option<String>,
    pub duration: Option<MotionDurationRef>,
    pub easing: Option<MotionEasingRef>,
    pub source_span: Option<Span>,
}

impl MotionDefaults {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.enter.is_none() && self.duration.is_none() && self.easing.is_none()
    }
}

/// Page-level camera track keyframe (`pan`, `zoom`, `focus="node.id"`).
#[derive(Debug, Clone, PartialEq)]
pub struct CameraKeyframe {
    pub step: u32,
    pub pan_x: Option<f64>,
    pub pan_y: Option<f64>,
    pub zoom: Option<f64>,
    pub focus: Option<String>,
    pub duration: Option<MotionDurationRef>,
    pub easing: Option<MotionEasingRef>,
    pub source_span: Option<Span>,
}

/// Page-level `hold step=N duration=…`: how long step `N` holds after its
/// motion settles in frame and video export.
#[derive(Debug, Clone, PartialEq)]
pub struct StepHold {
    pub step: u32,
    /// `None` when the source has no parseable `duration` (validation errors).
    pub duration: Option<Duration>,
    pub source_span: Option<Span>,
}

/// Page-level presentation and motion metadata.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PageMotion {
    pub transition: Option<PageTransition>,
    pub notes: Option<String>,
    pub auto_advance: Option<Duration>,
    pub loop_deck: Option<bool>,
    pub fps: Option<u32>,
    pub defaults: Option<MotionDefaults>,
    /// Ordered page-level camera track keyframes (`camera step=...`).
    pub camera: Vec<CameraKeyframe>,
    /// Per-step settled holds (`hold step=...`), in source order.
    pub holds: Vec<StepHold>,
    /// Per-node `motion { ... }` blocks declared inline on nodes of this page,
    /// keyed by node `id` in deterministic `BTreeMap` order.
    pub nodes: BTreeMap<String, NodeMotion>,
}

impl PageMotion {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.transition.is_none()
            && self.notes.is_none()
            && self.auto_advance.is_none()
            && self.loop_deck.is_none()
            && self.fps.is_none()
            && self.defaults.as_ref().is_none_or(MotionDefaults::is_empty)
            && self.camera.is_empty()
            && self.holds.is_empty()
            && self.nodes.is_empty()
    }
}

/// One animated cue inside a node's canonical `motion { ... }` child block.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionCue {
    /// Click-step index (`>= 1`). Step `0` is the slide's initial settled state.
    pub step: u32,
    /// Cue trigger: `"on-click"` (default), `"with-prev"`, or `"after-prev"`.
    pub trigger: Option<String>,
    /// Named motion preset: `"fade"`, `"fade-up"`, `"fade-down"`, `"fade-left"`,
    /// `"fade-right"`, `"scale-in"`, `"pop"`, `"fade-out"`, `"scale-out"`, `"pulse"`.
    pub preset: Option<String>,
    pub delay: Option<MotionDurationRef>,
    pub duration: Option<MotionDurationRef>,
    pub easing: Option<MotionEasingRef>,
    /// Optional explicit transform / opacity target overrides.
    pub tx: Option<f64>,
    pub ty: Option<f64>,
    pub scale: Option<f64>,
    pub rotate: Option<f64>,
    pub opacity: Option<f64>,
    /// Optional `Follow` motion path node ID on this page.
    pub follow: Option<String>,
    /// Auto-orient rotation along the `follow` path tangent.
    pub auto_orient: Option<bool>,
    /// Optional `code` line-focus range (e.g. `"2-4,7"`), dimming non-focused lines.
    pub lines: Option<String>,
    /// Optional `chart` series/bar reveal selector (e.g. `"0"`, `"all"`, or series name).
    pub series: Option<String>,
    /// Entries a cue does not take, in source order: extra positional values,
    /// unknown property names, and repeated properties. Validation rejects a
    /// cue with any. Two cues written on one line parse as one cue with these.
    pub stray_entries: Vec<String>,
    pub source_span: Option<Span>,
}

/// Canonical `motion { ... }` child block attached to a renderable node.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NodeMotion {
    /// Explicit cross-page morph identifier (overrides node `id` when matching across pages).
    pub morph_key: Option<String>,
    /// Optional delay stagger between direct children (for `group` / `frame` containers).
    pub stagger: Option<MotionDurationRef>,
    /// Ordered animation cues on this node.
    pub cues: Vec<MotionCue>,
    pub source_span: Option<Span>,
}

impl NodeMotion {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.morph_key.is_none() && self.stagger.is_none() && self.cues.is_empty()
    }
}
