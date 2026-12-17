//! Token resolution for `zenith-token-v1`.
//!
//! This module owns the public resolution API. All logic lives in
//! `resolve`; this file is declarations and re-exports only.

mod highlight;
mod overrides;
mod resolve;
mod syntax;

pub use highlight::{is_supported, scan, supported_languages};
pub use overrides::apply_token_overrides;
pub use oxidoc_highlight::token::Token as HighlightToken;
pub use resolve::{
    ResolvedFilter, ResolvedFilterOp, ResolvedGradient, ResolvedMask, ResolvedShadow,
    ResolvedShadowLayer, ResolvedToken, ResolvedValue, TokenResolution, resolve_tokens,
};
pub use syntax::{SyntaxTheme, TokenKind, builtin_color, token_id_for_kind};
