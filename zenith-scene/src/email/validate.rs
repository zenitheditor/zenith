//! Email escaping, URL/CID sanitization, and Gmail clipping threshold checks.

use std::collections::BTreeSet;

use zenith_core::{Diagnostic, Span};

/// Gmail clips HTML messages larger than 102 KiB (102,400 bytes).
pub const GMAIL_CLIP_BYTES: usize = 102_400;

/// Escape HTML special characters (`&`, `<`, `>`, `"`, `'`).
#[must_use]
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn sanitize_url_with_schemes<'a>(url: &'a str, schemes: &[&[u8]]) -> Option<&'a str> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let allowed = schemes.iter().any(|scheme| {
        bytes
            .get(..scheme.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(scheme))
            && bytes.len() > scheme.len()
    });
    if allowed { Some(trimmed) } else { None }
}

/// Allow only `https://`, `mailto:`, and `cid:` URLs (case-insensitive scheme),
/// rejecting control characters and disallowed schemes (`javascript:`, `data:`,
/// `vbscript:`, `http:`, relative URLs, etc.).
#[must_use]
pub fn sanitize_url(url: &str) -> Option<&str> {
    sanitize_url_with_schemes(url, &[b"https://", b"mailto:", b"cid:"])
}

/// Allow only `https://` and `cid:` URLs for `<img src>` (case-insensitive scheme),
/// rejecting `mailto:`, control characters, and empty payloads after the scheme.
#[must_use]
pub(super) fn sanitize_image_url(url: &str) -> Option<&str> {
    sanitize_url_with_schemes(url, &[b"https://", b"cid:"])
}

/// Sanitize an asset identifier into a safe ASCII Content-ID `[A-Za-z0-9._-]`.
#[must_use]
pub fn sanitize_cid(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "asset".to_owned()
    } else {
        out
    }
}

/// Assign a unique Content-ID for `asset_id` not present in `used`.
#[must_use]
pub(super) fn assign_unique_cid(asset_id: &str, used: &BTreeSet<String>) -> String {
    let base = sanitize_cid(asset_id);
    if !used.contains(&base) {
        return base;
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}_{n}");
        if !used.contains(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// Emit `email.gmail_clip_risk` when the compiled HTML exceeds [`GMAIL_CLIP_BYTES`].
pub(super) fn check_gmail_clip(
    html_len: usize,
    page_id: &str,
    span: Option<Span>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if html_len > GMAIL_CLIP_BYTES {
        diagnostics.push(Diagnostic::advisory(
            "email.gmail_clip_risk",
            format!(
                "compiled email HTML is {html_len} bytes, exceeding Gmail's {GMAIL_CLIP_BYTES} byte clipping threshold"
            ),
            span,
            Some(page_id.to_owned()),
        ));
    }
}
