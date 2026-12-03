//! Write one HTTP/1.1 response. Every response closes the connection.

use std::io::Write;
use std::sync::OnceLock;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::HttpError;

/// The Content-Security-Policy of HTML pages: same-origin scripts plus the
/// exact SHA-256 hash of Zenith's embedded presenter runtime (so the sandboxed
/// Present Mode `srcdoc` iframe executes without `'unsafe-inline'`), styles,
/// and requests. Images may also be `blob:` and `data:` URLs. The page served
/// by `zenith edit` starts no worker, so workers fall under `default-src 'self'`.
pub(crate) fn page_csp() -> &'static str {
    static CSP: OnceLock<String> = OnceLock::new();
    CSP.get_or_init(|| {
        let digest = Sha256::digest(zenith_render::PRESENTER_SCRIPT.as_bytes());
        let hash = encode_base64(&digest);
        format!(
            "default-src 'self'; script-src 'self' 'sha256-{hash}'; \
img-src 'self' blob: data:; style-src 'self' 'unsafe-inline'; connect-src 'self'; \
object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
        )
    })
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk.first().copied().unwrap_or(0));
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        let idx = |shift: u32| -> char {
            TABLE
                .get(((triple >> shift) & 0x3f) as usize)
                .copied()
                .map_or('=', char::from)
        };
        out.push(idx(18));
        out.push(idx(12));
        out.push(if chunk.len() > 1 { idx(6) } else { '=' });
        out.push(if chunk.len() > 2 { idx(0) } else { '=' });
    }
    out
}

/// One response: status, extra headers, body.
#[derive(Debug, Clone)]
pub(crate) struct Response {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(&'static str, String)>,
    pub(crate) body: Vec<u8>,
    /// Answer a `HEAD`: the headers of the full response, no body.
    pub(crate) head_only: bool,
}

impl Response {
    /// A response with `content_type` and `body`, not cacheable.
    pub(crate) fn new(status: u16, content_type: &str, body: Vec<u8>) -> Self {
        Self {
            status,
            headers: vec![
                ("Content-Type", content_type.to_owned()),
                ("Cache-Control", "no-store".to_owned()),
            ],
            body,
            head_only: false,
        }
    }

    /// This response as the answer to a `HEAD`: same headers, no body.
    pub(crate) fn for_head(mut self) -> Self {
        self.head_only = true;
        self
    }

    /// A JSON response.
    pub(crate) fn json(status: u16, value: &Value) -> Self {
        Self::new(
            status,
            "application/json; charset=utf-8",
            value.to_string().into_bytes(),
        )
    }

    /// The JSON error response of `error`: `{ok: false, error: {code,
    /// message}}`.
    pub(crate) fn error(error: &HttpError) -> Self {
        let mut r = Self::json(
            error.status,
            &json!({
                "ok": false,
                "error": { "code": error.code, "message": error.message },
            }),
        );
        if error.status == 405 {
            r.headers.push(("Allow", "GET, HEAD, POST".to_owned()));
        }
        r
    }

    /// Replace the value of header `name`, or add it.
    pub(crate) fn with_header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        let value = value.into();
        match self.headers.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => slot.1 = value,
            None => self.headers.push((name, value)),
        }
        self
    }

    /// Write the status line, the headers, and the body.
    ///
    /// # Errors
    ///
    /// The socket write error.
    pub(crate) fn write_to(&self, out: &mut impl Write) -> std::io::Result<()> {
        let mut head = format!(
            "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
            self.status,
            reason(self.status),
            self.body.len()
        );
        let extra = self.headers.iter().map(|(n, v)| (*n, v.as_str()));
        for (name, value) in extra.chain(SECURITY_HEADERS.iter().copied()) {
            head.push_str(name);
            head.push_str(": ");
            head.push_str(value);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        out.write_all(head.as_bytes())?;
        if !self.head_only {
            out.write_all(&self.body)?;
        }
        out.flush()
    }
}

/// Headers every response carries. No CORS header is ever sent.
const SECURITY_HEADERS: &[(&str, &str)] = &[
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("X-Frame-Options", "DENY"),
    ("Cross-Origin-Resource-Policy", "same-origin"),
];

/// The reason phrase of `status`.
pub(crate) fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        421 => "Misdirected Request",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "Status",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_responses_keep_the_length_and_drop_the_body() {
        let mut out = Vec::new();
        Response::new(200, "text/html", b"hello".to_vec())
            .for_head()
            .write_to(&mut out)
            .expect("write");
        let text = String::from_utf8(out).expect("utf8");
        assert!(text.contains("Content-Length: 5\r\n"), "{text}");
        assert!(text.ends_with("\r\n\r\n"), "no body: {text}");
    }

    #[test]
    fn the_page_policy_allows_no_blob_workers() {
        let csp = page_csp();
        assert!(!csp.contains("worker-src"));
        assert!(csp.contains("default-src 'self'"));
        assert!(csp.contains("script-src 'self' 'sha256-"));
    }
}
