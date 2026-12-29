//! Font sourcing layer: provider trait, data types, and the bundled default.

pub mod alternates;
mod bundled;
pub mod embedded;
#[cfg(feature = "local-fonts")]
mod license;
#[cfg(feature = "local-fonts")]
pub mod local;
mod miss_log;
mod provider;

pub use alternates::{FontAlternateFeature, FontAlternateParseError, parse_font_alternate_spec};
pub use bundled::{
    BundledFace, bundled_face_by_file, bundled_face_for, bundled_faces, default_provider,
};
#[cfg(feature = "local-fonts")]
pub use license::{FontEmbedding, font_embedding};
#[cfg(feature = "local-fonts")]
pub use local::{LocalFontEntry, filter_wanted_families, scan_font_dirs};
pub use miss_log::{FaceRequest, FallbackGlyph, FontMissLog};
pub use provider::{BytesFontProvider, FontData, FontProvider, FontSource, FontStyle};
