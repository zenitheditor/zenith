//! `rustybuzz`-backed shaping engine for Zenith.
//!
//! This is the ONLY module in the crate that shapes with `rustybuzz`. No
//! third-party type escapes to a public signature.

mod face_cache;
mod fallback;
mod run;
mod shape_cache;
mod shaper;

pub use face_cache::FontFaceStore;
pub use shape_cache::{
    SHAPE_CACHE_BASE_CAP_BYTES, SHAPE_CACHE_OVERLAY_CAP_BYTES, ShapeCache, ShapeCacheStats,
    effective_shape_cache_cap,
};
pub use shaper::RustybuzzEngine;
