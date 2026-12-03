//! Document-level semantic validation checks.
//!
//! This module is split into cohesive submodules; `validate/mod.rs` re-exports
//! only the public surface (`validate`, `ValidationReport`).
//!
//! Checks performed (in one document walk):
//!
//! 1. **Global ID uniqueness** — every id across tokens, styles, body, pages,
//!    and nodes must be unique. Duplicates → `id.duplicate` (Error).
//! 2. **Required geometry** — `page` requires non-`Unit::Unknown` `width`/
//!    `height`; `rect`/`text` require all four of `x`, `y`, `w`, `h` present
//!    and with known units. Missing → `node.missing_geometry` (Error);
//!    unknown unit → `node.invalid_geometry` (Error).
//! 3. **Token-reference integrity + type compatibility** — visual `TokenRef`
//!    properties that point at an unknown or wrong-type token →
//!    `token.unknown_reference` / `token.incompatible_property` (Error).
//! 4. **Raw visual literal** — a recognized visual property (fill, stroke,
//!    stroke-width, font-family, font-size, radius) whose value is a
//!    `Literal(...)` → `token.raw_visual_literal` (Error).
//! 5. **Unknown node kind** → `node.unknown_kind` (Warning).
//!    **Unknown property name** → `node.unknown_property` (Error).
//!    **Invalid enum value** on a known property → `node.invalid_value` (Error).
//! 6. **Unused token** — a token defined but never referenced by any node
//!    visual property or style → `token.unused` (Advisory).
//!
//! Submodules:
//! - [`visual`] — visual-property token type/existence/raw-literal checks.
//! - [`nodes`] — the recursive node walk and geometry helpers.
//! - [`contrast`] — the APCA Lc / WCAG 3 draft contrast advisory.
//! - [`safezone`] — safe-zone exclusion/required overlap advisories.
//! - [`fold`] — fold-line content-crossing advisories.
//! - [`construction`] — non-printing construction guide metadata advisories.
//! - [`geometry`] — the geometry checks of auto-layout pages, run by the
//!   scene engine on lowered geometry.
//! - [`margin`] — book live-area (mirrored-margin) violation advisories.
//! - [`variants`] — `variants` block checks (unknown source pages, invalid
//!   dimensions, override-node resolution).
//! - [`recipes`] — `recipes` block checks (duplicate ids, unknown/non-color
//!   palette tokens, unknown expanded-node ids, unknown bounds ids).
//! - [`defaults`] — document- and page-scope `defaults` block checks.
//! - [`driver`] — the `validate` entry point and its document walk.
//! - [`passes`] — the orchestration helpers the driver calls (id collection,
//!   footnote-ref resolution, per-declaration and styles-block checks).
//! - [`report`] — the [`ValidationReport`] outcome type.

mod brand;
mod construction;
mod contrast;
mod defaults;
mod driver;
mod fold;
mod geometry;
mod margin;
mod motion;
mod nodes;
mod passes;
mod placeholder;
mod policy;
mod recipes;
mod report;
mod safezone;
mod unsupported;
mod variant_overrides;
mod variants;
mod visual;

// ── Public surface ────────────────────────────────────────────────────────────
// `validate` and `ValidationReport` are the crate's public validate API,
// re-exported up through `validate/mod.rs` → `lib.rs`. `register_id` lives in
// `passes` but is called by the node submodules via
// `crate::validate::check::register_id`, so it is re-exported here to keep that
// path resolving.
pub use contrast::{
    ChartTextInk, ContentScope, ContentScopes, ContrastInks, GlyphInk, InkLine, LabelInk, ScopeFit,
    ScopeTokens, page_contrast_checks,
};
pub use driver::{validate, validate_with_policy};
pub use geometry::layout_geometry_checks;
pub(in crate::validate::check) use passes::register_id;
// `apply_policy` is re-exported up to the crate root so the CLI render path can
// govern compile-stage diagnostics (emitted by `zenith-scene`) with the same
// merged policy that validation uses. Self-validation stays internal.
pub use policy::apply_policy;
pub use report::ValidationReport;
