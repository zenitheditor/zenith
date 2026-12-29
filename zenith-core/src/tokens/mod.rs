//! Token resolution for `zenith-token-v1`.
//!
//! This module owns the public resolution API. All logic lives in
//! `resolve`; this file is declarations and re-exports only.

#[cfg(feature = "syntax-highlight")]
mod highlight;
mod overrides;
mod resolve;
#[cfg(feature = "syntax-highlight")]
mod syntax;

#[cfg(feature = "syntax-highlight")]
pub use highlight::{is_supported, scan, supported_languages};
pub use overrides::apply_token_overrides;
#[cfg(feature = "syntax-highlight")]
pub use oxidoc_highlight::token::Token as HighlightToken;
pub use resolve::{
    ResolvedFilter, ResolvedFilterOp, ResolvedGradient, ResolvedMask, ResolvedShadow,
    ResolvedShadowLayer, ResolvedToken, ResolvedValue, TokenResolution, resolve_tokens,
};
#[cfg(feature = "syntax-highlight")]
pub use syntax::{SyntaxTheme, TokenKind, builtin_color, token_id_for_kind};
