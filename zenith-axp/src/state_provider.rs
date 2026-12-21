//! Lazy AXP [`StateProvider`] and URI revision tracking for [`ZenithSessionEngine`].

use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock, Weak};

use axp_core::StateProvider;
use axp_proto::{StateEntry, StateSummary};
use serde_json::{Value, json};
use zenith_core::{
    KdlAdapter, KdlSource, Node, ResolvedValue, Severity, TokenType, Unit, resolve_tokens, validate,
};

use crate::engine::{
    STATE_URI_DOCUMENT_DIAGNOSTICS, STATE_URI_DOCUMENT_HISTORY, STATE_URI_DOCUMENT_OUTLINE,
    STATE_URI_DOCUMENT_SOURCE, STATE_URI_DOCUMENT_TOKENS, STATE_URI_EDITOR_SESSIONS,
    STATE_URI_PROJECT_SUMMARY, STATE_URI_SELECTION_ACTIVE, STATE_URI_WORKSPACE_FILES, SessionInner,
};

pub(crate) const ENGINE_STATE_PROVIDER_ID: &str = "zenith-engine";

const JSON_CONTENT_TYPE: &str = "application/json";
const TEXT_CONTENT_TYPE: &str = "text/plain";
const MAX_WORKSPACE_FILES: usize = 200;

pub(crate) const DOC_MUTATION_URIS: &[&str] = &[
    STATE_URI_PROJECT_SUMMARY,
    STATE_URI_DOCUMENT_SOURCE,
    STATE_URI_DOCUMENT_DIAGNOSTICS,
    STATE_URI_DOCUMENT_OUTLINE,
    STATE_URI_DOCUMENT_TOKENS,
    STATE_URI_DOCUMENT_HISTORY,
];

pub(crate) const EDITOR_MUTATION_URIS: &[&str] =
    &[STATE_URI_EDITOR_SESSIONS, STATE_URI_SELECTION_ACTIVE];

/// Monotonic per-URI revision counters starting at `1` for each lazy engine state URI.
#[derive(Debug, Clone, Copy)]
pub(crate) struct UriRevisions {
    pub(crate) project_summary: u64,
    pub(crate) document_source: u64,
    pub(crate) document_diagnostics: u64,
    pub(crate) document_outline: u64,
    pub(crate) document_tokens: u64,
    pub(crate) document_history: u64,
    pub(crate) selection_active: u64,
    pub(crate) editor_sessions: u64,
    pub(crate) workspace_files: u64,
}

impl Default for UriRevisions {
    fn default() -> Self {
        Self {
            project_summary: 1,
            document_source: 1,
            document_diagnostics: 1,
            document_outline: 1,
            document_tokens: 1,
            document_history: 1,
            selection_active: 1,
            editor_sessions: 1,
            workspace_files: 1,
        }
    }
}

impl UriRevisions {
    pub(crate) fn bump(&mut self, uri: &str) -> Option<(&'static str, &'static str, u64)> {
        let (canonical_uri, ct, slot) = match uri {
            STATE_URI_PROJECT_SUMMARY => (
                STATE_URI_PROJECT_SUMMARY,
                JSON_CONTENT_TYPE,
                &mut self.project_summary,
            ),
            STATE_URI_DOCUMENT_SOURCE => (
                STATE_URI_DOCUMENT_SOURCE,
                TEXT_CONTENT_TYPE,
                &mut self.document_source,
            ),
            STATE_URI_DOCUMENT_DIAGNOSTICS => (
                STATE_URI_DOCUMENT_DIAGNOSTICS,
                JSON_CONTENT_TYPE,
                &mut self.document_diagnostics,
            ),
            STATE_URI_DOCUMENT_OUTLINE => (
                STATE_URI_DOCUMENT_OUTLINE,
                JSON_CONTENT_TYPE,
                &mut self.document_outline,
            ),
            STATE_URI_DOCUMENT_TOKENS => (
                STATE_URI_DOCUMENT_TOKENS,
                JSON_CONTENT_TYPE,
                &mut self.document_tokens,
            ),
            STATE_URI_DOCUMENT_HISTORY => (
                STATE_URI_DOCUMENT_HISTORY,
                JSON_CONTENT_TYPE,
                &mut self.document_history,
            ),
            STATE_URI_SELECTION_ACTIVE => (
                STATE_URI_SELECTION_ACTIVE,
                JSON_CONTENT_TYPE,
                &mut self.selection_active,
            ),
            STATE_URI_EDITOR_SESSIONS => (
                STATE_URI_EDITOR_SESSIONS,
                JSON_CONTENT_TYPE,
                &mut self.editor_sessions,
            ),
            STATE_URI_WORKSPACE_FILES => (
                STATE_URI_WORKSPACE_FILES,
                JSON_CONTENT_TYPE,
                &mut self.workspace_files,
            ),
            _ => return None,
        };
        *slot = slot.saturating_add(1);
        Some((canonical_uri, ct, *slot))
    }

    pub(crate) fn bump_many(&mut self, uris: &[&str]) -> Vec<(&'static str, &'static str, u64)> {
        let mut out = Vec::with_capacity(uris.len());
        for &uri in uris {
            if let Some(entry) = self.bump(uri) {
                out.push(entry);
            }
        }
        out
    }

    fn summaries(self, prefix: Option<&str>) -> Vec<StateSummary> {
        let all = [
            (
                STATE_URI_PROJECT_SUMMARY,
                JSON_CONTENT_TYPE,
                self.project_summary,
            ),
            (
                STATE_URI_DOCUMENT_SOURCE,
                TEXT_CONTENT_TYPE,
                self.document_source,
            ),
            (
                STATE_URI_DOCUMENT_DIAGNOSTICS,
                JSON_CONTENT_TYPE,
                self.document_diagnostics,
            ),
            (
                STATE_URI_DOCUMENT_OUTLINE,
                JSON_CONTENT_TYPE,
                self.document_outline,
            ),
            (
                STATE_URI_DOCUMENT_TOKENS,
                JSON_CONTENT_TYPE,
                self.document_tokens,
            ),
            (
                STATE_URI_DOCUMENT_HISTORY,
                JSON_CONTENT_TYPE,
                self.document_history,
            ),
            (
                STATE_URI_SELECTION_ACTIVE,
                JSON_CONTENT_TYPE,
                self.selection_active,
            ),
            (
                STATE_URI_EDITOR_SESSIONS,
                JSON_CONTENT_TYPE,
                self.editor_sessions,
            ),
            (
                STATE_URI_WORKSPACE_FILES,
                JSON_CONTENT_TYPE,
                self.workspace_files,
            ),
        ];
        all.into_iter()
            .filter(|(uri, _, _)| prefix.is_none_or(|p| uri.starts_with(p)))
            .map(|(uri, content_type, revision)| StateSummary::new(uri, content_type, revision))
            .collect()
    }
}

/// Lazy [`StateProvider`] backed by a [`Weak`] handle to [`SessionInner`].
pub(crate) struct ZenithStateProvider {
    inner: Weak<RwLock<SessionInner>>,
}

impl ZenithStateProvider {
    pub(crate) fn new(inner: Weak<RwLock<SessionInner>>) -> Self {
        Self { inner }
    }
}

impl StateProvider for ZenithStateProvider {
    fn list(&self, prefix: Option<&str>) -> Vec<StateSummary> {
        let Some(inner) = self.inner.upgrade() else {
            return Vec::new();
        };
        let revs = {
            let guard = inner.read().unwrap_or_else(PoisonError::into_inner);
            guard.uri_revs
        };
        revs.summaries(prefix)
    }

    fn read(&self, uri: &str) -> Option<StateEntry> {
        let inner = self.inner.upgrade()?;
        let (content_type, revision, value) = match uri {
            STATE_URI_PROJECT_SUMMARY => {
                let (rev, doc_rev, source, doc_path, workspace_root, editor_count) = {
                    let guard = inner.read().unwrap_or_else(PoisonError::into_inner);
                    (
                        guard.uri_revs.project_summary,
                        guard.revision,
                        guard.source.clone(),
                        guard.doc_path.clone(),
                        guard.workspace_root.clone(),
                        guard.editor_sessions.len(),
                    )
                };
                let (parsed, page_count, token_count, error_count, warning_count) =
                    summarize_source(&source);
                let val = json!({
                    "revision": doc_rev,
                    "revision_tag": format!("rev-{doc_rev}"),
                    "source_bytes": source.len(),
                    "sha256": sha256_hex(source.as_bytes()),
                    "doc_path": doc_path.map(|p| p.display().to_string()),
                    "workspace_root": workspace_root.map(|p| p.display().to_string()),
                    "parsed": parsed,
                    "page_count": page_count,
                    "token_count": token_count,
                    "error_count": error_count,
                    "warning_count": warning_count,
                    "editor_session_count": editor_count,
                });
                (JSON_CONTENT_TYPE, rev, val)
            }
            STATE_URI_DOCUMENT_SOURCE => {
                let (rev, source) = {
                    let guard = inner.read().unwrap_or_else(PoisonError::into_inner);
                    (guard.uri_revs.document_source, guard.source.clone())
                };
                (TEXT_CONTENT_TYPE, rev, Value::String(source))
            }
            STATE_URI_DOCUMENT_DIAGNOSTICS => {
                let (rev, doc_rev, source) = {
                    let guard = inner.read().unwrap_or_else(PoisonError::into_inner);
                    (
                        guard.uri_revs.document_diagnostics,
                        guard.revision,
                        guard.source.clone(),
                    )
                };
                let val = build_diagnostics_json(doc_rev, &source);
                (JSON_CONTENT_TYPE, rev, val)
            }
            STATE_URI_DOCUMENT_OUTLINE => {
                let (rev, doc_rev, source) = {
                    let guard = inner.read().unwrap_or_else(PoisonError::into_inner);
                    (
                        guard.uri_revs.document_outline,
                        guard.revision,
                        guard.source.clone(),
                    )
                };
                let val = build_outline_json(doc_rev, &source);
                (JSON_CONTENT_TYPE, rev, val)
            }
            STATE_URI_DOCUMENT_TOKENS => {
                let (rev, doc_rev, source) = {
                    let guard = inner.read().unwrap_or_else(PoisonError::into_inner);
                    (
                        guard.uri_revs.document_tokens,
                        guard.revision,
                        guard.source.clone(),
                    )
                };
                let val = build_tokens_json(doc_rev, &source);
                (JSON_CONTENT_TYPE, rev, val)
            }
            STATE_URI_DOCUMENT_HISTORY => {
                let (rev, doc_rev, entries) = {
                    let guard = inner.read().unwrap_or_else(PoisonError::into_inner);
                    let list: Vec<Value> = guard
                        .history
                        .iter()
                        .map(|h| {
                            json!({
                                "revision": h.revision,
                                "label": h.label,
                                "op_count": h.op_count,
                                "sha256": h.sha256,
                            })
                        })
                        .collect();
                    (guard.uri_revs.document_history, guard.revision, list)
                };
                let val = json!({
                    "revision": doc_rev,
                    "count": entries.len(),
                    "entries": entries,
                });
                (JSON_CONTENT_TYPE, rev, val)
            }
            STATE_URI_SELECTION_ACTIVE => {
                let (rev, selection) = {
                    let guard = inner.read().unwrap_or_else(PoisonError::into_inner);
                    (
                        guard.uri_revs.selection_active,
                        guard.active_selection.clone(),
                    )
                };
                let val = json!({ "ids": selection });
                (JSON_CONTENT_TYPE, rev, val)
            }
            STATE_URI_EDITOR_SESSIONS => {
                let (rev, sessions) = {
                    let guard = inner.read().unwrap_or_else(PoisonError::into_inner);
                    let list: Vec<Value> = guard
                        .editor_sessions
                        .iter()
                        .map(|(id, entry)| {
                            json!({
                                "id": id,
                                "version": entry.session.version,
                                "valid": entry.session.valid,
                                "page": entry.session.page,
                                "selection": entry.session.selection,
                                "label": entry.label,
                                "project_dir": entry.project_dir.as_ref().map(|p| p.display().to_string()),
                            })
                        })
                        .collect();
                    (guard.uri_revs.editor_sessions, list)
                };
                let val = json!({
                    "count": sessions.len(),
                    "sessions": sessions,
                });
                (JSON_CONTENT_TYPE, rev, val)
            }
            STATE_URI_WORKSPACE_FILES => {
                let (rev, root): (u64, Option<PathBuf>) = {
                    let guard = inner.read().unwrap_or_else(PoisonError::into_inner);
                    (guard.uri_revs.workspace_files, guard.workspace_root.clone())
                };
                let val = match root {
                    Some(root_dir) => scan_workspace_zen_files(&root_dir),
                    None => json!({
                        "root": null,
                        "count": 0,
                        "truncated": false,
                        "max_entries": MAX_WORKSPACE_FILES,
                        "files": [],
                    }),
                };
                (JSON_CONTENT_TYPE, rev, val)
            }
            _ => return None,
        };
        Some(StateEntry::new(uri, content_type, revision, value))
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub(crate) fn severity_str(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Advisory => "advisory",
    }
}

pub(crate) fn token_type_str(tt: &TokenType) -> &'static str {
    match tt {
        TokenType::Color => "color",
        TokenType::Dimension => "dimension",
        TokenType::Number => "number",
        TokenType::FontFamily => "fontFamily",
        TokenType::FontWeight => "fontWeight",
        TokenType::Gradient => "gradient",
        TokenType::Shadow => "shadow",
        TokenType::Filter => "filter",
        TokenType::Mask => "mask",
        TokenType::Duration => "duration",
        TokenType::Easing => "easing",
        TokenType::Unknown(_) => "unknown",
    }
}

pub(crate) fn resolved_value_str(rv: &ResolvedValue) -> String {
    match rv {
        ResolvedValue::Color(s) => s.clone(),
        ResolvedValue::CmykColor { c, m, y, k, hex } => {
            format!("cmyk({c},{m},{y},{k}) ({hex})")
        }
        ResolvedValue::Dimension(d) => {
            let unit = match &d.unit {
                Unit::Px => "px",
                Unit::Pt => "pt",
                Unit::Mm => "mm",
                Unit::Cm => "cm",
                Unit::In => "in",
                Unit::Pct => "pct",
                Unit::Deg => "deg",
                Unit::Unknown(u) => return format!("{}{u}", d.value),
            };
            format!("{}({unit})", d.value)
        }
        ResolvedValue::Number(n) => n.to_string(),
        ResolvedValue::FontFamily(s) => s.clone(),
        ResolvedValue::FontWeight(w) => w.to_string(),
        ResolvedValue::Gradient(g) => {
            let stops: Vec<String> = g
                .stops
                .iter()
                .map(|(offset, color_token)| format!("{offset}:{color_token}"))
                .collect();
            format!("linear-gradient({}deg, {})", g.angle_deg, stops.join(", "))
        }
        ResolvedValue::Shadow(s) => {
            let layers: Vec<String> = s
                .layers
                .iter()
                .map(|layer| {
                    format!(
                        "{}px {}px {}px {}",
                        layer.dx, layer.dy, layer.blur, layer.color_token
                    )
                })
                .collect();
            format!("shadow({})", layers.join(", "))
        }
        ResolvedValue::Filter(f) => {
            let ops: Vec<String> = f
                .ops
                .iter()
                .map(|op| match op.amount {
                    Some(amount) => format!("{} amount={amount}", op.kind.as_op_name()),
                    None => op.kind.as_op_name().to_owned(),
                })
                .collect();
            format!("filter({})", ops.join(", "))
        }
        ResolvedValue::Mask(m) => {
            format!(
                "mask({}, feather={}, invert={})",
                m.shape.as_shape_name(),
                m.feather,
                m.invert
            )
        }
        ResolvedValue::Duration(d) => d.to_kdl_string(),
        ResolvedValue::Easing(e) => format!("{e:?}"),
    }
}

pub(crate) fn node_kind_str(node: &Node) -> &'static str {
    match node {
        Node::Rect(_) => "rect",
        Node::Ellipse(_) => "ellipse",
        Node::Line(_) => "line",
        Node::Text(_) => "text",
        Node::Code(_) => "code",
        Node::Frame(_) => "frame",
        Node::Group(_) => "group",
        Node::Image(_) => "image",
        Node::Polygon(_) => "polygon",
        Node::Polyline(_) => "polyline",
        Node::Path(_) => "path",
        Node::Instance(_) => "instance",
        Node::Field(_) => "field",
        Node::Footnote(_) => "footnote",
        Node::Toc(_) => "toc",
        Node::Table(_) => "table",
        Node::Shape(_) => "shape",
        Node::Connector(_) => "connector",
        Node::Unknown(_) => "unknown",
        Node::Pattern(_) => "pattern",
        Node::Chart(_) => "chart",
        Node::Light(_) => "light",
        Node::Mesh(_) => "mesh",
    }
}

fn summarize_source(source: &str) -> (bool, usize, usize, usize, usize) {
    let Ok(doc) = KdlAdapter.parse(source.as_bytes()) else {
        return (false, 0, 0, 1, 0);
    };
    let report = validate(&doc);
    let errors = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    let warnings = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .count();
    let token_count = doc.tokens.tokens.len();
    (true, doc.body.pages.len(), token_count, errors, warnings)
}

fn build_diagnostics_json(doc_rev: u64, source: &str) -> Value {
    match KdlAdapter.parse(source.as_bytes()) {
        Ok(doc) => {
            let report = validate(&doc);
            let diags: Vec<Value> = report
                .diagnostics
                .iter()
                .map(|d| {
                    json!({
                        "code": d.code,
                        "severity": severity_str(d.severity),
                        "message": d.message,
                        "subject_id": d.subject_id,
                    })
                })
                .collect();
            let valid = !report
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error);
            json!({
                "revision": doc_rev,
                "parsed": true,
                "valid": valid,
                "diagnostics": diags,
            })
        }
        Err(err) => json!({
            "revision": doc_rev,
            "parsed": false,
            "valid": false,
            "diagnostics": [{
                "code": "parse.error",
                "severity": "error",
                "message": err.message,
                "subject_id": null,
            }],
        }),
    }
}

fn node_outline_json(node: &Node) -> Value {
    let children: Vec<Value> = node
        .children()
        .map(|slice| slice.iter().map(node_outline_json).collect())
        .unwrap_or_default();
    json!({
        "kind": node_kind_str(node),
        "id": node.id(),
        "name": node.name(),
        "children": children,
    })
}

fn build_outline_json(doc_rev: u64, source: &str) -> Value {
    let Ok(doc) = KdlAdapter.parse(source.as_bytes()) else {
        return json!({
            "revision": doc_rev,
            "parsed": false,
            "pages": [],
        });
    };
    let pages: Vec<Value> = doc
        .body
        .pages
        .iter()
        .enumerate()
        .map(|(idx, page)| {
            let children: Vec<Value> = page.children.iter().map(node_outline_json).collect();
            json!({
                "page": idx + 1,
                "id": page.id,
                "name": page.name,
                "width": page.width.to_kdl_string(),
                "height": page.height.to_kdl_string(),
                "children": children,
            })
        })
        .collect();
    json!({
        "revision": doc_rev,
        "parsed": true,
        "page_count": pages.len(),
        "pages": pages,
    })
}

fn build_tokens_json(doc_rev: u64, source: &str) -> Value {
    let Ok(doc) = KdlAdapter.parse(source.as_bytes()) else {
        return json!({
            "revision": doc_rev,
            "parsed": false,
            "tokens": [],
            "diagnostics": [],
        });
    };
    let resolution = resolve_tokens(&doc.tokens);
    let tokens: Vec<Value> = resolution
        .resolved
        .iter()
        .map(|(id, rt)| {
            json!({
                "id": id,
                "type": token_type_str(&rt.token_type),
                "value": resolved_value_str(&rt.value),
            })
        })
        .collect();
    let diagnostics: Vec<Value> = resolution
        .diagnostics
        .iter()
        .map(|d| {
            json!({
                "code": d.code,
                "severity": severity_str(d.severity),
                "message": d.message,
                "subject_id": d.subject_id,
            })
        })
        .collect();
    json!({
        "revision": doc_rev,
        "parsed": true,
        "tokens": tokens,
        "diagnostics": diagnostics,
    })
}

fn scan_workspace_zen_files(root: &Path) -> Value {
    let mut files = Vec::new();
    let mut truncated = false;
    collect_zen_files(root, root, &mut files, &mut truncated);
    files.sort();
    json!({
        "root": root.display().to_string(),
        "count": files.len(),
        "truncated": truncated,
        "max_entries": MAX_WORKSPACE_FILES,
        "files": files,
    })
}

fn collect_zen_files(root: &Path, dir: &Path, out: &mut Vec<String>, truncated: &mut bool) {
    if out.len() >= MAX_WORKSPACE_FILES {
        *truncated = true;
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= MAX_WORKSPACE_FILES {
            *truncated = true;
            return;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = std::fs::symlink_metadata(&path).map(|m| m.file_type()) else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            if matches!(name, "target" | "node_modules" | "conformance") {
                continue;
            }
            collect_zen_files(root, &path, out, truncated);
        } else if path.extension().and_then(|e| e.to_str()) == Some("zen")
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.push(rel.display().to_string());
        }
    }
}
