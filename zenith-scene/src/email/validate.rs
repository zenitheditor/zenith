//! Email escaping, URL/CID sanitization, and Gmail clipping threshold checks.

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

/// Allow only `https://`, `mailto:`, and `cid:` URLs (case-insensitive scheme),
/// rejecting control characters and disallowed schemes (`javascript:`, `data:`,
/// `vbscript:`, `http:`, relative URLs, etc.).
#[must_use]
pub fn sanitize_url(url: &str) -> Option<&str> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let is_https = bytes
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"https://"))
        && trimmed.len() > 8;
    let is_mailto = bytes
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"mailto:"))
        && trimmed.len() > 7;
    let is_cid = bytes
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"cid:"))
        && trimmed.len() > 4;
    if is_https || is_mailto || is_cid {
        Some(trimmed)
    } else {
        None
    }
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
