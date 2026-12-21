//! Thread-safe authoritative Zenith session engine managing the active `.zen`
//! document, per-handle `zenith-editor` sessions, monotonic `state://` URI
//! revisions, and `spawn_blocking` execution of sync pipeline/editor work.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

use axp_core::HostStateStore;
use serde_json::{Value, json};
use zenith_core::fix::{fix_source_with, unified_diff};
use zenith_core::format::format_document;
use zenith_core::{KdlAdapter, KdlSource, resolve_tokens};
use zenith_editor::{Env, Request, Session, execute};
use zenith_pipeline::perceive::{perceive_pages, report_json};
use zenith_pipeline::render::{
    PageSelection, RenderOptions, render_email, render_html, render_pdf, render_png,
    render_scene_json, render_svg,
};
use zenith_pipeline::{PolicyFlags, validate_source};
use zenith_tx::{Transaction, TxStatus, run_transaction};

use crate::error::ZenithAxpError;
use crate::host_io::ScopedHost;
use crate::state_provider::{
    DOC_MUTATION_URIS, EDITOR_MUTATION_URIS, ENGINE_STATE_PROVIDER_ID, UriRevisions,
    ZenithStateProvider, node_kind_str, resolved_value_str, severity_str, sha256_hex,
    token_type_str,
};

/// State URI for project summary metadata.
pub const STATE_URI_PROJECT_SUMMARY: &str = "state://project/summary";
/// State URI for the active `.zen` source text.
pub const STATE_URI_DOCUMENT_SOURCE: &str = "state://document/source";
/// State URI for active document validation diagnostics.
pub const STATE_URI_DOCUMENT_DIAGNOSTICS: &str = "state://document/diagnostics";
/// State URI for active document page/node outline.
pub const STATE_URI_DOCUMENT_OUTLINE: &str = "state://document/outline";
/// State URI for resolved design tokens.
pub const STATE_URI_DOCUMENT_TOKENS: &str = "state://document/tokens";
/// State URI for document mutation history summary.
pub const STATE_URI_DOCUMENT_HISTORY: &str = "state://document/history";
/// State URI for active editor selection IDs.
pub const STATE_URI_SELECTION_ACTIVE: &str = "state://selection/active";
/// State URI for open interactive `zenith-editor` sessions.
pub const STATE_URI_EDITOR_SESSIONS: &str = "state://editor/sessions";
/// State URI for deterministic `.zen` file discovery inside the workspace.
pub const STATE_URI_WORKSPACE_FILES: &str = "state://workspace/files";

const MAX_HISTORY_ENTRIES: usize = 256;
const MAX_EDITOR_SESSIONS: usize = 16;

#[derive(Debug, Clone)]
pub(crate) struct HistoryEntry {
    pub(crate) revision: u64,
    pub(crate) label: String,
    pub(crate) op_count: usize,
    pub(crate) sha256: String,
}

#[derive(Debug, Clone)]
pub(crate) struct EditorSessionEntry {
    pub(crate) session: Session,
    pub(crate) project_dir: Option<PathBuf>,
    pub(crate) label: Option<String>,
}

#[derive(Debug)]
pub(crate) struct SessionInner {
    pub(crate) source: String,
    pub(crate) doc_path: Option<PathBuf>,
    pub(crate) workspace_root: Option<PathBuf>,
    pub(crate) revision: u64,
    pub(crate) active_selection: Vec<String>,
    pub(crate) editor_sessions: BTreeMap<String, EditorSessionEntry>,
    pub(crate) next_editor_id: u64,
    pub(crate) history: Vec<HistoryEntry>,
    pub(crate) uri_revs: UriRevisions,
}

/// Inline attachment bytes emitted alongside an email render artifact.
#[derive(Debug)]
pub struct RenderedAttachment {
    /// Content-ID referenced as `cid:<content_id>` inside the HTML body.
    pub content_id: String,
    /// Deterministic filename derived from content-ID and MIME type.
    pub filename: String,
    /// MIME media type of the attachment bytes.
    pub media_type: String,
    /// Raw attachment bytes.
    pub bytes: Vec<u8>,
}

/// Output bytes and metadata from [`ZenithSessionEngine::render_page`].
#[derive(Debug)]
pub struct RenderedArtifact {
    /// Raw rendered bytes (PNG, PDF, SVG, scene JSON, or HTML UTF-8).
    pub bytes: Vec<u8>,
    /// MIME media type for [`axp_core::JobEmitter::emit_artifact`].
    pub media_type: &'static str,
    /// Structured JSON metadata describing the render.
    pub metadata: Value,
    /// Optional plain-text companion bytes (populated for `format: "email"`).
    pub text_bytes: Option<Vec<u8>>,
    /// Inline MIME attachments to store as separate artifacts (`format: "email"`).
    pub attachments: Vec<RenderedAttachment>,
}

/// Output of an editor command execution.
#[derive(Debug)]
pub struct EditorCommandOutput {
    /// JSON command result payload.
    pub result: Value,
    /// Optional rendered PNG bytes (from `doc.render` / `gesture.preview`).
    pub png: Option<Vec<u8>>,
    /// Updated session version.
    pub version: u64,
}

type OnCommitHook = Arc<dyn Fn(&str) + Send + Sync>;

/// Authoritative thread-safe session engine backing the `"zenith"` AXP provider.
#[derive(Clone)]
pub struct ZenithSessionEngine {
    inner: Arc<RwLock<SessionInner>>,
    state_store: HostStateStore,
    read_root: Option<PathBuf>,
    on_commit: Arc<RwLock<Option<OnCommitHook>>>,
}

impl std::fmt::Debug for ZenithSessionEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZenithSessionEngine")
            .finish_non_exhaustive()
    }
}

impl ZenithSessionEngine {
    /// Creates a new [`ZenithSessionEngine`] initialized with `source` and registers
    /// its lazy [`ZenithStateProvider`] on `state_store`.
    pub fn new(
        source: impl Into<String>,
        state_store: HostStateStore,
        read_root: Option<PathBuf>,
    ) -> Result<Self, ZenithAxpError> {
        let src = source.into();
        let initial_hash = sha256_hex(src.as_bytes());
        let workspace_root = read_root.clone();
        let inner = Arc::new(RwLock::new(SessionInner {
            source: src,
            doc_path: None,
            workspace_root,
            revision: 1,
            active_selection: Vec::new(),
            editor_sessions: BTreeMap::new(),
            next_editor_id: 1,
            history: vec![HistoryEntry {
                revision: 1,
                label: "initial".to_owned(),
                op_count: 0,
                sha256: initial_hash,
            }],
            uri_revs: UriRevisions::default(),
        }));
        state_store.register_provider(
            ENGINE_STATE_PROVIDER_ID,
            Arc::new(ZenithStateProvider::new(Arc::downgrade(&inner))),
        );
        Ok(Self {
            inner,
            state_store,
            read_root,
            on_commit: Arc::new(RwLock::new(None)),
        })
    }

    /// Registers a callback invoked after each internal commit releases the write lock.
    pub fn set_on_commit(&self, hook: OnCommitHook) {
        let mut guard = self
            .on_commit
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *guard = Some(hook);
    }

    fn scoped_host(&self, fallback_root: Option<&PathBuf>) -> ScopedHost {
        match self.read_root.as_ref().or(fallback_root) {
            Some(root) => ScopedHost::confined(root.clone()),
            None => ScopedHost::unconfined(),
        }
    }

    fn notify_uris(&self, updates: Vec<(&'static str, &'static str, u64)>) {
        for (uri, ct, rev) in updates {
            let _seq = self.state_store.notify_changed(uri, ct, rev);
        }
    }

    /// Returns the current monotonic revision tag (`"rev-<N>"`).
    pub async fn revision_tag(&self) -> String {
        let rev = {
            let guard = self.inner.read().unwrap_or_else(PoisonError::into_inner);
            guard.revision
        };
        format!("rev-{rev}")
    }

    /// Returns a snapshot of the authoritative `.zen` source text.
    pub async fn current_source(&self) -> String {
        let guard = self.inner.read().unwrap_or_else(PoisonError::into_inner);
        guard.source.clone()
    }

    /// Updates the workspace root and bumps `state://workspace/files` and `state://project/summary`.
    pub async fn set_workspace_root(&self, root: PathBuf) {
        let updates = {
            let mut guard = self.inner.write().unwrap_or_else(PoisonError::into_inner);
            guard.workspace_root = Some(root);
            guard
                .uri_revs
                .bump_many(&[STATE_URI_WORKSPACE_FILES, STATE_URI_PROJECT_SUMMARY])
        };
        self.notify_uris(updates);
    }

    fn apply_source_update_locked(
        guard: &mut SessionInner,
        next_source: String,
        label: String,
        op_count: usize,
    ) -> (u64, Vec<(&'static str, &'static str, u64)>) {
        guard.revision = guard.revision.saturating_add(1);
        let rev = guard.revision;
        let hash = sha256_hex(next_source.as_bytes());
        guard.source = next_source;
        guard.history.push(HistoryEntry {
            revision: rev,
            label,
            op_count,
            sha256: hash,
        });
        if guard.history.len() > MAX_HISTORY_ENTRIES {
            let drop_count = guard.history.len() - MAX_HISTORY_ENTRIES;
            guard.history.drain(0..drop_count);
        }
        let updates = guard.uri_revs.bump_many(DOC_MUTATION_URIS);
        (rev, updates)
    }

    /// Replaces the authoritative document source and notifies all document state URIs.
    pub(crate) fn commit_source(&self, next_source: String, label: String, op_count: usize) -> u64 {
        let hook = self
            .on_commit
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let hook_source = hook.as_ref().map(|_| next_source.clone());
        let (rev, updates) = {
            let mut guard = self.inner.write().unwrap_or_else(PoisonError::into_inner);
            Self::apply_source_update_locked(&mut guard, next_source, label, op_count)
        };
        self.notify_uris(updates);
        if let (Some(hook), Some(src)) = (hook, hook_source) {
            hook(&src);
        }
        rev
    }

    /// Synchronizes an externally committed source snapshot into session state without
    /// firing the `on_commit` hook (preventing echo loops).
    pub async fn sync_external_source(
        &self,
        next_source: String,
        summary: impl Into<String>,
    ) -> u64 {
        let (rev, updates) = {
            let mut guard = self.inner.write().unwrap_or_else(PoisonError::into_inner);
            Self::apply_source_update_locked(&mut guard, next_source, summary.into(), 0)
        };
        self.notify_uris(updates);
        rev
    }

    fn resolve_source_and_dir(
        &self,
        override_source: Option<String>,
        override_dir: Option<PathBuf>,
    ) -> (String, Option<PathBuf>) {
        let guard = self.inner.read().unwrap_or_else(PoisonError::into_inner);
        let src = override_source.unwrap_or_else(|| guard.source.clone());
        let dir = override_dir
            .or_else(|| {
                guard
                    .doc_path
                    .as_ref()
                    .and_then(|p| p.parent().map(PathBuf::from))
            })
            .or_else(|| guard.workspace_root.clone());
        (src, dir)
    }

    /// Validates a `.zen` document through `zenith-pipeline`.
    pub async fn validate_doc(
        &self,
        override_source: Option<String>,
        project_dir: Option<PathBuf>,
    ) -> Result<Value, ZenithAxpError> {
        let (src, dir) = self.resolve_source_and_dir(override_source, project_dir);
        let scoped = self.scoped_host(dir.as_ref());
        tokio::task::spawn_blocking(move || {
            let host = scoped.as_host();
            let flags = PolicyFlags::default();
            let validation = validate_source(host, &src, dir.as_deref(), &flags);
            let diags: Vec<Value> = validation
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
            let error_count = validation
                .diagnostics
                .iter()
                .filter(|d| d.severity == zenith_core::Severity::Error)
                .count();
            Ok(json!({
                "valid": error_count == 0,
                "error_count": error_count,
                "diagnostics": diags,
            }))
        })
        .await?
    }

    /// Inspects document structure (pages, nodes, masters, token count).
    pub async fn inspect_doc(
        &self,
        override_source: Option<String>,
        node_id: Option<String>,
    ) -> Result<Value, ZenithAxpError> {
        let (src, _dir) = self.resolve_source_and_dir(override_source, None);
        tokio::task::spawn_blocking(move || {
            let doc = KdlAdapter.parse(src.as_bytes())?;
            if let Some(target_id) = node_id.as_deref() {
                for (page_idx, page) in doc.body.pages.iter().enumerate() {
                    if let Some(found) = find_node_by_id(&page.children, target_id) {
                        return Ok(json!({
                            "found": true,
                            "page": page_idx + 1,
                            "id": found.id(),
                            "kind": node_kind_str(found),
                            "name": found.name(),
                            "child_count": found.children().map_or(0, <[zenith_core::Node]>::len),
                        }));
                    }
                }
                return Ok(json!({
                    "found": false,
                    "id": target_id,
                }));
            }
            let pages: Vec<Value> = doc
                .body
                .pages
                .iter()
                .enumerate()
                .map(|(idx, p)| {
                    let ids: Vec<String> = p
                        .children
                        .iter()
                        .filter_map(|n| n.id().map(str::to_owned))
                        .collect();
                    json!({
                        "page": idx + 1,
                        "id": p.id,
                        "name": p.name,
                        "width": p.width.to_kdl_string(),
                        "height": p.height.to_kdl_string(),
                        "node_count": p.children.len(),
                        "top_level_ids": ids,
                    })
                })
                .collect();
            let token_count = doc.tokens.tokens.len();
            Ok(json!({
                "page_count": pages.len(),
                "token_count": token_count,
                "master_count": doc.masters.len(),
                "pages": pages,
            }))
        })
        .await?
    }

    /// Resolves and lists all design tokens in the active or provided source.
    pub async fn tokens_doc(
        &self,
        override_source: Option<String>,
        type_filter: Option<String>,
    ) -> Result<Value, ZenithAxpError> {
        let (src, _dir) = self.resolve_source_and_dir(override_source, None);
        tokio::task::spawn_blocking(move || {
            let doc = KdlAdapter.parse(src.as_bytes())?;
            let resolution = resolve_tokens(&doc.tokens);
            let tokens: Vec<Value> = resolution
                .resolved
                .iter()
                .filter(|(_, rt)| {
                    type_filter
                        .as_deref()
                        .is_none_or(|f| token_type_str(&rt.token_type) == f)
                })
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
            Ok(json!({
                "tokens": tokens,
                "diagnostics": diagnostics,
            }))
        })
        .await?
    }

    /// Formats the active or supplied `.zen` source canonically. Optionally commits back.
    pub async fn format_doc(
        &self,
        override_source: Option<String>,
        apply: bool,
    ) -> Result<Value, ZenithAxpError> {
        let is_override = override_source.is_some();
        let (src, _dir) = self.resolve_source_and_dir(override_source, None);
        let (formatted, changed) =
            tokio::task::spawn_blocking(move || -> Result<(String, bool), ZenithAxpError> {
                let doc = KdlAdapter.parse(src.as_bytes())?;
                let bytes = format_document(&doc)
                    .map_err(|e| ZenithAxpError::InvalidInput(e.to_string()))?;
                let out = String::from_utf8(bytes)
                    .map_err(|e| ZenithAxpError::InvalidInput(e.to_string()))?;
                let changed = out != src;
                Ok((out, changed))
            })
            .await??;
        let revision = if apply && !is_override && changed {
            Some(self.commit_source(formatted.clone(), "doc.fmt".to_owned(), 1))
        } else {
            None
        };
        Ok(json!({
            "changed": changed,
            "applied": revision.is_some(),
            "revision": revision,
            "source": formatted,
        }))
    }

    /// Runs auto-fix passes on the active or supplied `.zen` source. Optionally commits back.
    pub async fn fix_doc(
        &self,
        override_source: Option<String>,
        project_dir: Option<PathBuf>,
        apply: bool,
    ) -> Result<Value, ZenithAxpError> {
        let is_override = override_source.is_some();
        let (src, dir) = self.resolve_source_and_dir(override_source, project_dir);
        let scoped = self.scoped_host(dir.as_ref());
        let (after, applied_json, diff) = tokio::task::spawn_blocking(move || {
            let host = scoped.as_host();
            let flags = PolicyFlags::default();
            let extra = validate_source(host, &src, dir.as_deref(), &flags).diagnostics;
            let outcome = fix_source_with(&src, &extra)?;
            let applied: Vec<Value> = outcome
                .applied
                .iter()
                .map(|f| {
                    json!({
                        "code": f.code,
                        "subject_id": f.subject_id,
                        "property": f.property,
                        "from": f.from,
                        "to": f.to,
                    })
                })
                .collect();
            let diff = unified_diff("document.zen", &src, &outcome.source_after);
            Ok::<_, ZenithAxpError>((outcome.source_after, applied, diff))
        })
        .await??;
        let revision = if apply && !is_override && !applied_json.is_empty() {
            Some(self.commit_source(after.clone(), "doc.fix".to_owned(), applied_json.len()))
        } else {
            None
        };
        Ok(json!({
            "applied_count": applied_json.len(),
            "applied": applied_json,
            "committed": revision.is_some(),
            "revision": revision,
            "diff": diff,
            "source_after": after,
        }))
    }

    /// Executes a `zenith-tx` [`Transaction`] in dry-run or apply mode.
    pub async fn run_tx(
        &self,
        tx_value: Value,
        dry_run: bool,
        expected_revision: Option<u64>,
    ) -> Result<Value, ZenithAxpError> {
        let tx: Transaction = serde_json::from_value(tx_value)?;
        let apply = !dry_run;
        let (src, current_rev) = {
            let guard = self.inner.read().unwrap_or_else(PoisonError::into_inner);
            (guard.source.clone(), guard.revision)
        };
        if let Some(exp) = expected_revision
            && exp != current_rev
        {
            return Err(ZenithAxpError::RevisionConflict {
                expected: exp,
                actual: current_rev,
            });
        }
        let op_count = tx.ops.len();
        let tx_result = tokio::task::spawn_blocking(move || -> Result<_, ZenithAxpError> {
            let doc = KdlAdapter.parse(src.as_bytes())?;
            let result = run_transaction(&doc, &tx)?;
            Ok(result)
        })
        .await??;

        let accepted = matches!(
            tx_result.status,
            TxStatus::Accepted | TxStatus::AcceptedWithWarnings
        );
        let committed_rev = if apply && accepted {
            let hook = self
                .on_commit
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let hook_source = hook.as_ref().map(|_| tx_result.source_after.clone());
            let (rev, updates) = {
                let mut guard = self.inner.write().unwrap_or_else(PoisonError::into_inner);
                if let Some(exp) = expected_revision
                    && guard.revision != exp
                {
                    return Err(ZenithAxpError::RevisionConflict {
                        expected: exp,
                        actual: guard.revision,
                    });
                }
                Self::apply_source_update_locked(
                    &mut guard,
                    tx_result.source_after.clone(),
                    "doc.tx".to_owned(),
                    op_count,
                )
            };
            self.notify_uris(updates);
            if let (Some(hook), Some(src)) = (hook, hook_source) {
                hook(&src);
            }
            Some(rev)
        } else {
            None
        };

        let status = match tx_result.status {
            TxStatus::Accepted => {
                if apply {
                    "applied"
                } else {
                    "dry_run"
                }
            }
            TxStatus::AcceptedWithWarnings => "accepted_with_warnings",
            TxStatus::Rejected => "rejected",
        };
        let diagnostics: Vec<Value> = tx_result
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
        Ok(json!({
            "status": status,
            "revision": committed_rev.unwrap_or(current_rev),
            "revision_tag": format!("rev-{}", committed_rev.unwrap_or(current_rev)),
            "committed": committed_rev.is_some(),
            "affected_ids": tx_result.affected_node_ids,
            "diagnostics": diagnostics,
            "source_after": tx_result.source_after,
        }))
    }

    /// Renders a page to PNG, PDF, SVG, or scene JSON bytes.
    pub async fn render_page(
        &self,
        format: String,
        page: usize,
        scale: f64,
        override_source: Option<String>,
        project_dir: Option<PathBuf>,
    ) -> Result<RenderedArtifact, ZenithAxpError> {
        let (src, dir) = self.resolve_source_and_dir(override_source, project_dir);
        let scoped = self.scoped_host(dir.as_ref());
        tokio::task::spawn_blocking(move || {
            let host = scoped.as_host();
            let flags = PolicyFlags::default();
            let opts = RenderOptions::new(&flags).with_scale(scale);
            match format.as_str() {
                "png" => {
                    let art = render_png(host, &src, dir.as_deref(), page, opts)?;
                    Ok(RenderedArtifact {
                        bytes: art.png,
                        media_type: "image/png",
                        metadata: json!({
                            "format": "png",
                            "page": page,
                            "page_count": art.page_count,
                            "width": art.width,
                            "height": art.height,
                            "scale": scale,
                            "diagnostic_count": art.diagnostics.len(),
                        }),
                        text_bytes: None,
                        attachments: Vec::new(),
                    })
                }
                "pdf" => {
                    let art = render_pdf(host, &src, dir.as_deref(), page, opts)?;
                    Ok(RenderedArtifact {
                        bytes: art.pdf,
                        media_type: "application/pdf",
                        metadata: json!({
                            "format": "pdf",
                            "page": page,
                            "diagnostic_count": art.diagnostics.len(),
                        }),
                        text_bytes: None,
                        attachments: Vec::new(),
                    })
                }
                "svg" => {
                    let art = render_svg(host, &src, dir.as_deref(), page, opts)?;
                    Ok(RenderedArtifact {
                        bytes: art.svg,
                        media_type: "image/svg+xml",
                        metadata: json!({
                            "format": "svg",
                            "page": art.page,
                            "width": art.width,
                            "height": art.height,
                            "diagnostic_count": art.diagnostics.len(),
                        }),
                        text_bytes: None,
                        attachments: Vec::new(),
                    })
                }
                "scene" => {
                    let art = render_scene_json(host, &src, dir.as_deref(), page, opts)?;
                    Ok(RenderedArtifact {
                        bytes: art.json.into_bytes(),
                        media_type: "application/json",
                        metadata: json!({
                            "format": "scene",
                            "page": page,
                            "diagnostic_count": art.diagnostics.len(),
                        }),
                        text_bytes: None,
                        attachments: Vec::new(),
                    })
                }
                "html" => {
                    let art = render_html(host, &src, dir.as_deref(), Some(page), opts)?;
                    Ok(RenderedArtifact {
                        bytes: art.html,
                        media_type: "text/html; charset=utf-8",
                        metadata: json!({
                            "format": "html",
                            "page": page,
                            "pages": art.pages,
                            "diagnostic_count": art.diagnostics.len(),
                        }),
                        text_bytes: None,
                        attachments: Vec::new(),
                    })
                }
                "email" => {
                    let art = render_email(host, &src, dir.as_deref(), Some(page), opts)?;
                    let attachment_count = art.attachments.len();
                    let attachments = art
                        .attachments
                        .into_iter()
                        .map(|att| {
                            let filename = attachment_filename(&att.cid, &att.mime);
                            RenderedAttachment {
                                content_id: att.cid,
                                filename,
                                media_type: att.mime,
                                bytes: att.bytes.to_vec(),
                            }
                        })
                        .collect();
                    Ok(RenderedArtifact {
                        bytes: art.html,
                        media_type: "text/html; charset=utf-8",
                        metadata: json!({
                            "format": "email",
                            "page": page,
                            "attachment_count": attachment_count,
                            "diagnostic_count": art.diagnostics.len(),
                        }),
                        text_bytes: Some(art.text),
                        attachments,
                    })
                }
                other => Err(ZenithAxpError::InvalidInput(format!(
                    "unsupported render format `{other}`; expected png, pdf, svg, scene, html, or email"
                ))),
            }
        })
        .await?
    }

    /// Runs deterministic page perception metrics via `zenith-pipeline::perceive`.
    pub async fn perceive_page(
        &self,
        page: Option<usize>,
        override_source: Option<String>,
        project_dir: Option<PathBuf>,
    ) -> Result<Value, ZenithAxpError> {
        let (src, dir) = self.resolve_source_and_dir(override_source, project_dir);
        let scoped = self.scoped_host(dir.as_ref());
        tokio::task::spawn_blocking(move || {
            let host = scoped.as_host();
            let flags = PolicyFlags::default();
            let selection = match page {
                Some(p) => PageSelection::One(p),
                None => PageSelection::All,
            };
            let artifact = perceive_pages(host, &src, dir.as_deref(), selection, &flags)?;
            let raw = report_json(&artifact.report)?;
            let value: Value = serde_json::from_str(&raw)?;
            Ok(value)
        })
        .await?
    }

    /// Opens a new interactive `zenith-editor` session.
    pub async fn editor_open(
        &self,
        override_source: Option<String>,
        project_dir: Option<PathBuf>,
        label: Option<String>,
    ) -> Result<Value, ZenithAxpError> {
        let (src, dir) = self.resolve_source_and_dir(override_source, project_dir);
        let dir_for_entry = dir.clone();
        let scoped = self.scoped_host(dir.as_ref());
        let (session, reply) = tokio::task::spawn_blocking(move || {
            let host = scoped.as_host();
            let flags = PolicyFlags::default();
            let env = Env::new(host, dir.as_deref(), &flags);
            let outcome = execute(
                &env,
                Session::new(src.clone()),
                &Request::new("doc.open", json!({ "text": src })),
            );
            let reply = outcome
                .result
                .map_err(|e| ZenithAxpError::InvalidInput(format!("{}: {}", e.code, e.message)))?;
            Ok::<_, ZenithAxpError>((outcome.session, reply))
        })
        .await??;

        let (id, updates) = {
            let mut guard = self.inner.write().unwrap_or_else(PoisonError::into_inner);
            if guard.editor_sessions.len() >= MAX_EDITOR_SESSIONS {
                return Err(ZenithAxpError::InvalidInput(format!(
                    "maximum open editor sessions reached ({MAX_EDITOR_SESSIONS})"
                )));
            }
            let id = format!("ed-{}", guard.next_editor_id);
            guard.next_editor_id = guard.next_editor_id.saturating_add(1);
            guard.active_selection.clone_from(&session.selection);
            guard.editor_sessions.insert(
                id.clone(),
                EditorSessionEntry {
                    session,
                    project_dir: dir_for_entry,
                    label,
                },
            );
            let updates = guard.uri_revs.bump_many(EDITOR_MUTATION_URIS);
            (id, updates)
        };
        self.notify_uris(updates);
        Ok(json!({
            "session_id": id,
            "result": reply,
        }))
    }

    /// Executes an editor command against an open `zenith-editor` session.
    pub async fn editor_command(
        &self,
        session_id: String,
        command: String,
        params: Value,
        version: Option<u64>,
    ) -> Result<EditorCommandOutput, ZenithAxpError> {
        let entry = {
            let guard = self.inner.read().unwrap_or_else(PoisonError::into_inner);
            guard.editor_sessions.get(&session_id).cloned()
        }
        .ok_or_else(|| {
            ZenithAxpError::InvalidInput(format!("unknown editor session `{session_id}`"))
        })?;

        let expected_session_version = entry.session.version;
        let scoped = self.scoped_host(entry.project_dir.as_ref());
        let dir = entry.project_dir.clone();
        let req = Request {
            command,
            params,
            version,
        };
        let (next_session, result, png) = tokio::task::spawn_blocking(move || {
            let host = scoped.as_host();
            let flags = PolicyFlags::default();
            let env = Env::new(host, dir.as_deref(), &flags);
            let outcome = execute(&env, entry.session, &req);
            match outcome.result {
                Ok(value) => Ok((outcome.session, value, outcome.image.map(|img| img.png))),
                Err(err) if err.code == "editor.stale_version" => {
                    Err(ZenithAxpError::RevisionConflict {
                        expected: version.unwrap_or(0),
                        actual: outcome.session.version,
                    })
                }
                Err(err) => Err(ZenithAxpError::InvalidInput(format!(
                    "{}: {}",
                    err.code, err.message
                ))),
            }
        })
        .await??;

        let next_version = next_session.version;
        let updates = {
            let mut guard = self.inner.write().unwrap_or_else(PoisonError::into_inner);
            let slot = guard.editor_sessions.get_mut(&session_id).ok_or_else(|| {
                ZenithAxpError::InvalidInput(format!("unknown editor session `{session_id}`"))
            })?;
            if slot.session.version != expected_session_version {
                return Err(ZenithAxpError::RevisionConflict {
                    expected: expected_session_version,
                    actual: slot.session.version,
                });
            }
            let next_selection = next_session.selection.clone();
            slot.session = next_session;
            guard.active_selection = next_selection;
            guard.uri_revs.bump_many(EDITOR_MUTATION_URIS)
        };
        self.notify_uris(updates);
        Ok(EditorCommandOutput {
            result,
            png,
            version: next_version,
        })
    }

    /// Lists all open editor sessions.
    pub async fn editor_list(&self) -> Value {
        let guard = self.inner.read().unwrap_or_else(PoisonError::into_inner);
        let sessions: Vec<Value> = guard
            .editor_sessions
            .iter()
            .map(|(id, entry)| {
                json!({
                    "session_id": id,
                    "version": entry.session.version,
                    "valid": entry.session.valid,
                    "page": entry.session.page,
                    "selection": entry.session.selection,
                    "label": entry.label,
                })
            })
            .collect();
        json!({
            "count": sessions.len(),
            "sessions": sessions,
        })
    }

    /// Closes an open editor session.
    pub async fn editor_close(&self, session_id: &str) -> Result<Value, ZenithAxpError> {
        let (removed, updates) = {
            let mut guard = self.inner.write().unwrap_or_else(PoisonError::into_inner);
            let removed = guard.editor_sessions.remove(session_id).is_some();
            let updates = if removed {
                guard.uri_revs.bump_many(EDITOR_MUTATION_URIS)
            } else {
                Vec::new()
            };
            (removed, updates)
        };
        if !removed {
            return Err(ZenithAxpError::InvalidInput(format!(
                "unknown editor session `{session_id}`"
            )));
        }
        self.notify_uris(updates);
        Ok(json!({
            "session_id": session_id,
            "closed": true,
        }))
    }
}

fn attachment_filename(cid: &str, mime: &str) -> String {
    let ext = match mime {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/svg+xml" => Some("svg"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        _ => None,
    };
    match ext {
        Some(ext) => format!("{cid}.{ext}"),
        None => cid.to_owned(),
    }
}

fn find_node_by_id<'a>(
    nodes: &'a [zenith_core::Node],
    target: &str,
) -> Option<&'a zenith_core::Node> {
    for node in nodes {
        if node.id() == Some(target) {
            return Some(node);
        }
        if let Some(children) = node.children()
            && let Some(found) = find_node_by_id(children, target)
        {
            return Some(found);
        }
    }
    None
}
