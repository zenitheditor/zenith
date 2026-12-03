//! Zero-dependency single-file HTML presenter export.
//!
//! Wiring-only root. Consumes pre-rendered per-page SVGs and optional
//! pre-serialized motion JSON (`serde`-free) to emit a self-contained offline
//! `deck.html` with keyboard navigation, fullscreen, overview grid, speaker
//! notes, and `prefers-reduced-motion` support.

mod document;
mod runtime;

pub use document::{HtmlDeckOptions, HtmlSlide, render_html_deck};
pub use runtime::PRESENTER_JS as PRESENTER_SCRIPT;
