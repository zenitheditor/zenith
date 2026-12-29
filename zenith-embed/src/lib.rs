//! Embedded Web Component assets for `<zenith-editor>`.
//!
//! Pure `std` crate with zero runtime dependencies. Assets are compiled into
//! the binary with `include_str!` and served with strict CSP `'self'` compatibility
//! (no external CDN URLs, no `eval`, no `new Function`, no `innerHTML`).

/// Embeddable ES module defining the `<zenith-editor>` Web Component (joined
/// from `assets/src/{01-core,02-state,03-element}.js` by `build.rs`).
pub const EMBED_JS: &str = include_str!(concat!(env!("OUT_DIR"), "/zenith-embed.js"));

/// Theme-aware stylesheet for `<zenith-editor>`.
pub const EMBED_CSS: &str = include_str!("../assets/zenith-embed.css");

include!(concat!(env!("OUT_DIR"), "/asset_hash.rs"));

#[cfg(feature = "engine")]
pub use zenith_core_engine::{
    MAX_REQUEST_BYTES, PROTOCOL_VERSION, PermissionMode, check_edit,
    error_response as engine_error_response, handle_request as handle_engine_request,
};

/// Resolves an embedded asset by exact filename.
///
/// Returns `(content_type, bytes)` for known assets, or `None` for anything
/// else (including path traversal attempts).
#[must_use]
pub fn asset(name: &str) -> Option<(&'static str, &'static [u8])> {
    match name {
        "zenith-embed.js" => Some(("text/javascript; charset=utf-8", EMBED_JS.as_bytes())),
        "zenith-embed.css" => Some(("text/css; charset=utf-8", EMBED_CSS.as_bytes())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_are_non_empty_hashed_and_within_budget() {
        assert!(!EMBED_JS.is_empty());
        assert!(!EMBED_CSS.is_empty());
        assert!(
            ASSET_HASH.len() >= 16,
            "ASSET_HASH must be at least 16 hex chars, got {}",
            ASSET_HASH.len()
        );
        assert!(
            ASSET_HASH.bytes().all(|b| b.is_ascii_hexdigit()),
            "ASSET_HASH must be hex: {ASSET_HASH}"
        );
        let total = EMBED_JS.len() + EMBED_CSS.len();
        assert!(
            total <= 55_000,
            "combined asset size {total} bytes exceeds 55_000 byte budget"
        );

        let (js_mime, js_bytes) = asset("zenith-embed.js").expect("js asset missing");
        assert_eq!(js_mime, "text/javascript; charset=utf-8");
        assert_eq!(js_bytes, EMBED_JS.as_bytes());

        let (css_mime, css_bytes) = asset("zenith-embed.css").expect("css asset missing");
        assert_eq!(css_mime, "text/css; charset=utf-8");
        assert_eq!(css_bytes, EMBED_CSS.as_bytes());
    }

    #[test]
    fn js_and_css_are_csp_and_xss_safe() {
        assert!(
            EMBED_JS.contains(r#"customElements.define("zenith-editor""#),
            "must register <zenith-editor> custom element"
        );
        for forbidden in [
            "eval(",
            "new Function",
            "innerHTML",
            "outerHTML",
            "insertAdjacentHTML",
            "src=\"http",
            "href=\"http",
            "fetch(\"http",
            "url(\"http",
        ] {
            assert!(
                !EMBED_JS.contains(forbidden),
                "EMBED_JS must not contain {forbidden:?}"
            );
            assert!(
                !EMBED_CSS.contains(forbidden),
                "EMBED_CSS must not contain {forbidden:?}"
            );
        }
    }

    #[test]
    fn asset_rejects_path_traversal_and_unknown_names() {
        for bad in [
            "",
            "../Cargo.toml",
            "../../etc/passwd",
            "./zenith-embed.js",
            "assets/zenith-embed.js",
            "zenith-embed.js.map",
            "ZENITH-EMBED.JS",
        ] {
            assert!(asset(bad).is_none(), "expected None for {bad:?}");
        }
    }
}
