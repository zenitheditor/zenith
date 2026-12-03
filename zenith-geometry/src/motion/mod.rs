//! Deterministic motion timing primitives (analytical springs, cubic-bezier
//! easing, and CSS `linear(...)` curve baking).
//!
//! All transcendental calls route through [`crate::math`] (`libm`) for
//! bit-identical results across Linux, macOS, Windows, and WebAssembly.

mod easing;
mod morph;
mod trim;

pub use easing::{
    CubicBezierEasing, MotionError, SpringParams, SpringState, bake_css_linear, eval_spring,
    eval_spring_state, format_css_linear, spring_settling_time,
};
pub use morph::{
    MorphContourBuffer, MorphContourPair, MorphPlan, eval_morph_path, hungarian_min_cost,
    morph_plan_to_buffers, plan_geometry_morph,
};
pub use trim::{
    MotionPathSample, compound_path_arc_length, cubic_arc_length, path_arc_length,
    sample_motion_path, segment_arc_length, trim_path,
};
