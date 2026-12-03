//! Deterministic motion timing primitives (analytical springs, cubic-bezier
//! easing, and CSS `linear(...)` curve baking).
//!
//! All transcendental calls route through [`crate::math`] (`libm`) for
//! bit-identical results across Linux, macOS, Windows, and WebAssembly.

mod easing;

pub use easing::{
    CubicBezierEasing, MotionError, SpringParams, SpringState, bake_css_linear, eval_spring,
    eval_spring_state, format_css_linear, spring_settling_time,
};
