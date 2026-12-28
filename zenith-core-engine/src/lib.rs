//! Shared core-only `.zen` engine protocol used identically by both
//! `zenith-core-wasm` (browser WASI module) and `zenith-embed` (Rust host
//! handler).

mod outline;
mod verify;

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zenith_core::{KdlAdapter, KdlSource, patch_source, validate};
use zenith_tx::{Op, Permissions, Transaction, TxStatus, run_transaction};

pub use self::outline::{OutlineNode, SpanOut, TokenOut};
pub use self::verify::check_edit;

/// Hard input request size cap enforced before JSON parsing (2 MiB).
pub const MAX_REQUEST_BYTES: usize = 2 * 1024 * 1024;

/// Protocol version returned by `ping`.
pub const PROTOCOL_VERSION: u32 = 1;

/// Request envelope matching the JSON contract.
#[derive(Debug, Deserialize)]
struct Request {
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Deserialize)]
struct SourceParams {
    source: String,
}

#[derive(Debug, Deserialize)]
struct ApplyParams {
    source: String,
    ops: Vec<Op>,
    #[serde(default)]
    permission: PermissionMode,
    #[serde(default)]
    allow_reformat: bool,
    #[serde(default)]
    locked_brand_tokens: Vec<String>,
}

/// Editing permission mode. The browser UI uses this for convenience; hosts
/// MUST enforce it server-side via [`check_edit`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    Readonly,
    ContentOnly,
    #[default]
    Full,
}

#[derive(Debug, Serialize)]
struct DiagOut {
    code: String,
    severity: String,
    message: String,
    line: Option<usize>,
    column: Option<usize>,
    node_id: Option<String>,
}

/// Answer one JSON request with one JSON response. Never panics.
#[must_use]
pub fn handle_request(input: &[u8]) -> String {
    if input.len() > MAX_REQUEST_BYTES {
        return error_response(
            "protocol.request_too_large",
            &format!("request exceeds {MAX_REQUEST_BYTES} bytes limit"),
        );
    }
    let req: Request = match serde_json::from_slice(input) {
        Ok(r) => r,
        Err(e) => return error_response("protocol.invalid_json", &e.to_string()),
    };
    let id = req.id.clone();
    let result = match req.method.as_str() {
        "ping" => Ok(json!({
            "engine": "zenith-core-engine",
            "protocol": PROTOCOL_VERSION,
            "version": env!("CARGO_PKG_VERSION"),
        })),
        "parse" => handle_parse(req.params),
        "validate" => handle_validate(req.params),
        "apply" => handle_apply(req.params),
        other => Err((
            "protocol.unknown_method",
            format!("unknown method: {other}"),
        )),
    };
    let body = match result {
        Ok(data) => json!({ "ok": true, "id": id, "result": data }),
        Err((code, msg)) => json!({
            "ok": false,
            "id": id,
            "error": { "code": code, "message": msg }
        }),
    };
    serde_json::to_string(&body).unwrap_or_else(|_| {
        r#"{"ok":false,"error":{"code":"protocol.encode_failed","message":"encode failed"}}"#
            .to_owned()
    })
}

/// Encode a standalone error envelope.
#[must_use]
pub fn error_response(code: &str, message: &str) -> String {
    serde_json::to_string(&json!({
        "ok": false,
        "error": { "code": code, "message": message }
    }))
    .unwrap_or_else(|_| {
        r#"{"ok":false,"error":{"code":"protocol.encode_failed","message":"encode failed"}}"#
            .to_owned()
    })
}

fn handle_parse(params: Value) -> Result<Value, (&'static str, String)> {
    let p: SourceParams =
        serde_json::from_value(params).map_err(|e| ("protocol.invalid_params", e.to_string()))?;
    let doc = KdlAdapter
        .parse(p.source.as_bytes())
        .map_err(|e| ("parse.error", e.message))?;
    let outline = outline::build_outline(&doc, &p.source);
    let report = validate(&doc);
    Ok(json!({
        "pages": doc.body.pages.len(),
        "title": doc.body.title,
        "tokens": outline::serialize_tokens(&doc.tokens.tokens),
        "blocks": outline,
        "diagnostics": format_diags(&p.source, report.diagnostics),
    }))
}

fn handle_validate(params: Value) -> Result<Value, (&'static str, String)> {
    let p: SourceParams =
        serde_json::from_value(params).map_err(|e| ("protocol.invalid_params", e.to_string()))?;
    let doc = match KdlAdapter.parse(p.source.as_bytes()) {
        Ok(d) => d,
        Err(e) => {
            return Ok(json!({
                "diagnostics": [{
                    "code": "parse.error",
                    "severity": "error",
                    "message": e.message,
                    "line": null,
                    "column": null,
                    "node_id": null
                }]
            }));
        }
    };
    let report = validate(&doc);
    Ok(json!({ "diagnostics": format_diags(&p.source, report.diagnostics) }))
}

fn is_content_only_op(op: &Op) -> bool {
    matches!(
        op,
        Op::SetSpanText { .. }
            | Op::SetSpanLink { .. }
            | Op::SetSpanDataRef { .. }
            | Op::SetSpanFormat { .. }
            | Op::SetDocumentLocale { .. }
            | Op::SetAsset { .. }
    )
}

fn handle_apply(params: Value) -> Result<Value, (&'static str, String)> {
    let p: ApplyParams =
        serde_json::from_value(params).map_err(|e| ("protocol.invalid_params", e.to_string()))?;

    let all_content_only = p.ops.iter().all(is_content_only_op);
    match p.permission {
        PermissionMode::Readonly => {
            return Err((
                "permission.readonly",
                "document is opened in readonly mode".to_owned(),
            ));
        }
        PermissionMode::ContentOnly => {
            if !all_content_only {
                return Err((
                    "permission.content_only",
                    "only text, link, data-ref, and image edits are allowed in content-only mode"
                        .to_owned(),
                ));
            }
        }
        PermissionMode::Full => {}
    }

    let before = KdlAdapter
        .parse(p.source.as_bytes())
        .map_err(|e| ("parse.error", e.message))?;
    let tx = Transaction {
        ops: p.ops,
        permissions: Permissions::default(),
    };
    let res = run_transaction(&before, &tx).map_err(|e| {
        (
            "tx.apply_failed",
            format!("transaction could not run: {}", e.message),
        )
    })?;
    if matches!(res.status, TxStatus::Rejected) {
        return Err((
            "tx.rejected",
            res.diagnostics
                .iter()
                .map(|d| d.message.as_str())
                .collect::<Vec<_>>()
                .join("; "),
        ));
    }
    let after = KdlAdapter
        .parse(res.source_after.as_bytes())
        .map_err(|e| ("tx.reparse_failed", e.message))?;
    let patched = patch_source(&p.source, &before, &after)
        .map_err(|e| ("patch.failed", format!("source patch failed: {e}")))?;

    if patched.reformatted {
        if p.permission == PermissionMode::ContentOnly {
            return Err((
                "patch.reformat_refused",
                "content-only mode refuses edits that would reformat the document".to_owned(),
            ));
        }
        if !p.allow_reformat {
            return Err((
                "patch.would_reformat",
                "edit cannot be applied without reformatting the document".to_owned(),
            ));
        }
    }

    // Re-parse patched text and verify whole-document canonical equality with
    // the transaction's result (covers styles, sizes, tokens, assets, tables,
    // page props, and nodes without id).
    let verified = KdlAdapter
        .parse(patched.text.as_bytes())
        .map_err(|e| ("verify.reparse_failed", e.message))?;
    let canon_after = KdlAdapter.format(&after).map_err(|e| {
        (
            "verify.format_failed",
            format!("could not format result: {}", e.message),
        )
    })?;
    let canon_verified = KdlAdapter.format(&verified).map_err(|e| {
        (
            "verify.format_failed",
            format!("could not format patched output: {}", e.message),
        )
    })?;
    if canon_verified != canon_after {
        return Err((
            "verify.canonical_mismatch",
            "patched document canonical form does not match transaction result".to_owned(),
        ));
    }

    // Enforce locked brand tokens if supplied.
    if !p.locked_brand_tokens.is_empty()
        && let Err(errs) = check_edit(
            &p.source,
            &patched.text,
            p.permission,
            &p.locked_brand_tokens,
        )
    {
        return Err(("permission.locked_token", errs.join("; ")));
    }

    // For content-only edits, confirm changed bytes lie inside affected nodes.
    if all_content_only && !patched.reformatted {
        let allowed: BTreeSet<String> = res.affected_node_ids.iter().cloned().collect();
        if !verify::content_change_within_affected(&p.source, &patched.text, &before, &allowed) {
            return Err((
                "verify.outside_affected_node",
                "content edit changed bytes outside the affected node(s)".to_owned(),
            ));
        }
    }

    let outline = outline::build_outline(&verified, &patched.text);
    let report = validate(&verified);
    Ok(json!({
        "source": patched.text,
        "reformatted": patched.reformatted,
        "affected_node_ids": res.affected_node_ids,
        "blocks": outline,
        "diagnostics": format_diags(&patched.text, report.diagnostics),
    }))
}

fn format_diags(src: &str, diags: Vec<zenith_core::Diagnostic>) -> Vec<DiagOut> {
    diags
        .into_iter()
        .map(|d| DiagOut {
            code: d.code,
            severity: format!("{:?}", d.severity).to_ascii_lowercase(),
            message: d.message,
            line: d.span.as_ref().map(|s| byte_to_line(src, s.start)),
            column: d.span.as_ref().map(|s| byte_to_col(src, s.start)),
            node_id: d.subject_id,
        })
        .collect()
}

fn byte_to_line(src: &str, offset: usize) -> usize {
    let end = offset.min(src.len());
    src.as_bytes()[..end]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

fn byte_to_col(src: &str, offset: usize) -> usize {
    let end = offset.min(src.len());
    match src.as_bytes()[..end].iter().rposition(|&b| b == b'\n') {
        Some(pos) => end - pos,
        None => end + 1,
    }
}
