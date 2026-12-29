//! Parse → validate with the merged config policy and brand, plus the small
//! helpers every entry point shares.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use zenith_core::{
    Diagnostic, DiagnosticPolicy, Document, KdlAdapter, KdlSource, apply_policy,
    validate_with_policy,
};

use crate::assets::disk_diagnostics_with_imports;
use crate::error::PipelineError;
use crate::host::Host;
use crate::imports::{
    ImportFiles, LoadedImportGraph, attributed_loader_diagnostics, load_import_graph,
};
use crate::policy::{ConfigLayers, PolicyFlags};

/// A parsed, validated document with the state the entry points share.
#[derive(Debug)]
pub struct Validated {
    /// The parsed document.
    pub doc: Document,
    /// The merged diagnostic policy, applied to compile-stage diagnostics too.
    pub policy: DiagnosticPolicy,
    /// The loaded composition import graph.
    pub imports: LoadedImportGraph,
    /// Policy-governed validation diagnostics. None is an error. Entry points
    /// put them first in their own diagnostic list.
    pub diagnostics: Vec<Diagnostic>,
}

/// Parse `src`, then validate it with the merged policy and brand contract.
///
/// The effective policy is `merge_policy(global, local, in_file, flags)`:
/// the global config always, the local config walked up from `start_dir`
/// when `Some`, the document's own block, then `flags`. The brand contract
/// merges global → local → in-file per category. The import graph loads from
/// `start_dir` through `host.fs`.
///
/// # Errors
///
/// - A config read or parse error: `config.error`, exit code 2.
/// - A parse error: `parse.error` with its span, exit code 2.
/// - Any Error diagnostic after policy: exit code 1, with the import-loader
///   and disk diagnostics added so one round shows every known problem.
pub fn parse_validate(
    host: Host<'_>,
    src: &str,
    start_dir: Option<&Path>,
    flags: &PolicyFlags,
) -> Result<Validated, PipelineError> {
    parse_validate_with(host, src, None, start_dir, flags)
}

/// [`parse_validate`], reusing `parsed` when the caller already holds the
/// parse of `src`.
///
/// `parsed` must be the parse of `src`: the result then equals
/// [`parse_validate`] of `src`, without parsing it again.
///
/// # Errors
///
/// The [`parse_validate`] errors.
pub fn parse_validate_with(
    host: Host<'_>,
    src: &str,
    parsed: Option<&Document>,
    start_dir: Option<&Path>,
    flags: &PolicyFlags,
) -> Result<Validated, PipelineError> {
    let layers = ConfigLayers::load(host.config, start_dir)
        .map_err(|msg| PipelineError::new("config.error", msg, 2))?;

    let doc = match parsed {
        Some(doc) => doc.clone(),
        None => parse(src)?,
    };

    let merged = layers.policy(&doc.diagnostic_policy, flags);
    let effective_brand = layers.brand(&doc.brand_contract);
    let report = validate_with_policy(&doc, &merged, &effective_brand);
    let imports = load_import_graph(host.fs, &doc, start_dir);
    if Diagnostic::has_errors(&report.diagnostics) {
        let mut diagnostics = report.diagnostics;
        diagnostics.extend(attributed_loader_diagnostics(&imports));
        diagnostics.extend(disk_diagnostics_with_imports(
            host.fs, &doc, start_dir, &imports,
        ));
        return Err(PipelineError::blocked(diagnostics, 1)
            .with_import_files(ImportFiles::from_graph(&imports)));
    }

    Ok(Validated {
        doc,
        policy: merged,
        imports,
        diagnostics: report.diagnostics,
    })
}

/// Parse `src` as a `.zen` document.
///
/// # Errors
///
/// A `parse.error` diagnostic with its span, exit code 2.
pub fn parse(src: &str) -> Result<Document, PipelineError> {
    parse_diagnostic(src).map_err(|d| PipelineError::blocked(vec![d], 2))
}

/// Parse `src` as a `.zen` document.
///
/// # Errors
///
/// The `parse.error` diagnostic, with its span.
pub fn parse_diagnostic(src: &str) -> Result<Document, Diagnostic> {
    KdlAdapter
        .parse(src.as_bytes())
        .map_err(|e| Diagnostic::error("parse.error", e.message, e.span, None))
}

/// The pieces of a [`Validated`] document, plus its import diagnostics and
/// file map.
pub(crate) struct ValidatedParts {
    pub(crate) doc: Document,
    pub(crate) policy: DiagnosticPolicy,
    pub(crate) imports: LoadedImportGraph,
    /// Policy-governed validation diagnostics.
    pub(crate) diagnostics: Vec<Diagnostic>,
    /// Attributed import-loader diagnostics.
    pub(crate) import_diagnostics: Vec<Diagnostic>,
    pub(crate) import_files: ImportFiles,
}

impl Validated {
    /// Split into the pieces every entry point needs, adding the attributed
    /// import-loader diagnostics and the import file map.
    pub(crate) fn into_parts(self) -> ValidatedParts {
        let import_diagnostics = attributed_loader_diagnostics(&self.imports);
        let import_files = ImportFiles::from_graph(&self.imports);
        ValidatedParts {
            doc: self.doc,
            policy: self.policy,
            imports: self.imports,
            diagnostics: self.diagnostics,
            import_diagnostics,
            import_files,
        }
    }
}

/// A parsed, validated template reusable across renders with different data.
///
/// Holds no data context and no rendered output. Files read during preparation
/// (imports and config) are snapshotted at [`prepare_template`] time; prepare
/// again when those files change. Assets, fonts, and external text sources
/// (`text src="..."`) are still read on each render.
pub struct PreparedTemplate {
    pub(crate) doc: Document,
    pub(crate) policy: DiagnosticPolicy,
    pub(crate) imports: LoadedImportGraph,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) import_diagnostics: Vec<Diagnostic>,
    pub(crate) import_files: ImportFiles,
    src: String,
    project_dir: Option<PathBuf>,
    flags: PolicyFlags,
    pub(crate) has_text_sources: bool,
}

impl std::fmt::Debug for PreparedTemplate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedTemplate")
            .field("pages", &self.doc.body.pages.len())
            .field("diagnostics", &self.diagnostics.len())
            .field("import_diagnostics", &self.import_diagnostics.len())
            .field("has_project_dir", &self.project_dir.is_some())
            .field("has_flags", &(!self.flags.is_empty()))
            .field("has_text_sources", &self.has_text_sources)
            .finish_non_exhaustive()
    }
}
impl PreparedTemplate {
    /// The parsed document.
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// The merged diagnostic policy.
    #[must_use]
    pub fn policy(&self) -> &DiagnosticPolicy {
        &self.policy
    }

    /// Policy-governed validation diagnostics. None is an error.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Verify that `src`, `project_dir`, and `flags` exactly match the inputs
    /// this template was prepared from.
    ///
    /// # Errors
    ///
    /// Returns `render.prepared_mismatch` (exit code 2) naming which input
    /// differs, never its content.
    pub(crate) fn verify_matches(
        &self,
        src: &str,
        project_dir: Option<&Path>,
        flags: &PolicyFlags,
    ) -> Result<(), PipelineError> {
        if self.src != src {
            return Err(PipelineError::new(
                "render.prepared_mismatch",
                "prepared template mismatch: src differs",
                2,
            ));
        }
        if self.project_dir.as_deref() != project_dir {
            return Err(PipelineError::new(
                "render.prepared_mismatch",
                "prepared template mismatch: project_dir differs",
                2,
            ));
        }
        if &self.flags != flags {
            return Err(PipelineError::new(
                "render.prepared_mismatch",
                "prepared template mismatch: flags differ",
                2,
            ));
        }
        Ok(())
    }
}

/// Parse, load config and imports, and validate `src` into a reusable
/// [`PreparedTemplate`].
///
/// Files (imports and config) are read at prepare time, so call this again
/// when they change. Assets, fonts, and external text sources (`text src="..."`)
/// are still read per render.
///
/// # Errors
///
/// Returns the same errors as rendering `src`:
/// - A config read or parse error: `config.error`, exit code 2.
/// - A parse error: `parse.error` with its span, exit code 2.
/// - Any Error diagnostic after policy: exit code 1, with import-loader and
///   disk diagnostics added.
pub fn prepare_template(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    flags: &PolicyFlags,
) -> Result<PreparedTemplate, PipelineError> {
    let parts = parse_validate(host, src, project_dir, flags)?.into_parts();
    let has_text_sources = doc_has_text_sources(&parts.doc);
    Ok(PreparedTemplate {
        doc: parts.doc,
        policy: parts.policy,
        imports: parts.imports,
        diagnostics: parts.diagnostics,
        import_diagnostics: parts.import_diagnostics,
        import_files: parts.import_files,
        src: src.to_owned(),
        project_dir: project_dir.map(Path::to_path_buf),
        flags: flags.clone(),
        has_text_sources,
    })
}

/// Borrowed or owned validated pieces shared by every render entry point.
pub(crate) struct ResolvedParts<'a> {
    pub(crate) doc: Cow<'a, Document>,
    pub(crate) policy: Cow<'a, DiagnosticPolicy>,
    pub(crate) imports: Cow<'a, LoadedImportGraph>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) import_diagnostics: Cow<'a, [Diagnostic]>,
    pub(crate) import_files: Cow<'a, ImportFiles>,
    pub(crate) has_text_sources: bool,
}

/// Return validated parts either by borrowing `prepared` (after verifying exact
/// input match) or by running [`parse_validate_with`].
pub(crate) fn resolve_parts<'a>(
    host: Host<'_>,
    src: &str,
    parsed: Option<&Document>,
    project_dir: Option<&Path>,
    flags: &PolicyFlags,
    prepared: Option<&'a PreparedTemplate>,
) -> Result<ResolvedParts<'a>, PipelineError> {
    if let Some(prepared) = prepared {
        prepared.verify_matches(src, project_dir, flags)?;
        return Ok(ResolvedParts {
            doc: Cow::Borrowed(&prepared.doc),
            policy: Cow::Borrowed(&prepared.policy),
            imports: Cow::Borrowed(&prepared.imports),
            diagnostics: prepared.diagnostics.clone(),
            import_diagnostics: Cow::Borrowed(&prepared.import_diagnostics),
            import_files: Cow::Borrowed(&prepared.import_files),
            has_text_sources: prepared.has_text_sources,
        });
    }
    let parts = parse_validate_with(host, src, parsed, project_dir, flags)?.into_parts();
    Ok(ResolvedParts {
        doc: Cow::Owned(parts.doc),
        policy: Cow::Owned(parts.policy),
        imports: Cow::Owned(parts.imports),
        diagnostics: parts.diagnostics,
        import_diagnostics: Cow::Owned(parts.import_diagnostics),
        import_files: Cow::Owned(parts.import_files),
        has_text_sources: true,
    })
}

fn doc_has_text_sources(doc: &Document) -> bool {
    doc.body
        .pages
        .iter()
        .any(|p| nodes_have_text_sources(&p.children))
}

fn nodes_have_text_sources(nodes: &[zenith_core::Node]) -> bool {
    for node in nodes {
        match node {
            zenith_core::Node::Text(t) => {
                if t.src.is_some() {
                    return true;
                }
            }
            zenith_core::Node::Frame(f) => {
                if nodes_have_text_sources(&f.children) {
                    return true;
                }
            }
            zenith_core::Node::Group(g) => {
                if nodes_have_text_sources(&g.children) {
                    return true;
                }
            }
            zenith_core::Node::Table(t) => {
                if t.rows
                    .iter()
                    .flat_map(|r| r.cells.iter())
                    .any(|c| nodes_have_text_sources(&c.children))
                {
                    return true;
                }
            }
            zenith_core::Node::Rect(_)
            | zenith_core::Node::Ellipse(_)
            | zenith_core::Node::Line(_)
            | zenith_core::Node::Code(_)
            | zenith_core::Node::Image(_)
            | zenith_core::Node::Polygon(_)
            | zenith_core::Node::Polyline(_)
            | zenith_core::Node::Path(_)
            | zenith_core::Node::Instance(_)
            | zenith_core::Node::Field(_)
            | zenith_core::Node::Toc(_)
            | zenith_core::Node::Footnote(_)
            | zenith_core::Node::Shape(_)
            | zenith_core::Node::Connector(_)
            | zenith_core::Node::Pattern(_)
            | zenith_core::Node::Chart(_)
            | zenith_core::Node::Light(_)
            | zenith_core::Node::Mesh(_)
            | zenith_core::Node::Unknown(_) => {}
        }
    }
    false
}

/// Apply the merged `policy` to compile-stage diagnostics.
///
/// Compile diagnostics (`font.unresolved`, `font.glyph_missing`, …) come
/// from `zenith-scene` after validation, so they never pass the validation
/// choke point. This is where `deny` / `allow` / `warn` reach them. An empty
/// policy is an identity pass. The policy only relabels the list; it never
/// touches rendered bytes.
#[must_use]
pub fn govern_compile_diagnostics(
    diagnostics: Vec<Diagnostic>,
    policy: &DiagnosticPolicy,
) -> Vec<Diagnostic> {
    apply_policy(diagnostics, policy)
}

/// In [`zenith_core::DataMode::Delivery`], missing glyphs must fail the render
/// instead of shipping boxes on paper. In [`zenith_core::DataMode::Preview`]
/// they remain warnings.
pub(crate) fn elevate_delivery_diagnostics(
    diagnostics: &mut [Diagnostic],
    mode: zenith_core::DataMode,
) {
    if mode == zenith_core::DataMode::Delivery {
        for d in diagnostics {
            if matches!(
                d.code.as_str(),
                "font.glyph_missing" | "text.line_height_clips_glyphs" | "email.unsafe_url"
            ) && d.severity == zenith_core::Severity::Warning
            {
                d.severity = zenith_core::Severity::Error;
            }
        }
    }
}

fn collect_page_field_ids(
    nodes: &[zenith_core::Node],
    out: &mut std::collections::BTreeSet<String>,
) {
    for node in nodes {
        match node {
            zenith_core::Node::Field(f)
                if matches!(f.field_type.as_str(), "page-number" | "page-count") =>
            {
                out.insert(f.id.clone());
            }
            zenith_core::Node::Frame(f) => collect_page_field_ids(&f.children, out),
            zenith_core::Node::Group(g) => collect_page_field_ids(&g.children, out),
            zenith_core::Node::Table(t) => {
                for r in &t.rows {
                    for c in &r.cells {
                        collect_page_field_ids(&c.children, out);
                    }
                }
            }
            zenith_core::Node::Field(_)
            | zenith_core::Node::Rect(_)
            | zenith_core::Node::Ellipse(_)
            | zenith_core::Node::Line(_)
            | zenith_core::Node::Text(_)
            | zenith_core::Node::Code(_)
            | zenith_core::Node::Image(_)
            | zenith_core::Node::Polygon(_)
            | zenith_core::Node::Polyline(_)
            | zenith_core::Node::Path(_)
            | zenith_core::Node::Instance(_)
            | zenith_core::Node::Toc(_)
            | zenith_core::Node::Footnote(_)
            | zenith_core::Node::Shape(_)
            | zenith_core::Node::Connector(_)
            | zenith_core::Node::Pattern(_)
            | zenith_core::Node::Chart(_)
            | zenith_core::Node::Light(_)
            | zenith_core::Node::Mesh(_)
            | zenith_core::Node::Unknown(_) => {}
        }
    }
}

/// In [`zenith_core::DataMode::Delivery`], a clipped `page-number` or
/// `page-count` field (e.g. `12` clipped to `1`) must fail the render.
/// In [`zenith_core::DataMode::Preview`] it stays a warning.
pub(crate) fn elevate_page_field_overflow(
    doc: &Document,
    diagnostics: &mut [Diagnostic],
    mode: zenith_core::DataMode,
) {
    if mode != zenith_core::DataMode::Delivery {
        return;
    }
    let has_overflow = diagnostics
        .iter()
        .any(|d| d.code == "text.overflow" && d.severity == zenith_core::Severity::Warning);
    if !has_overflow {
        return;
    }
    let mut ids = std::collections::BTreeSet::new();
    for m in &doc.masters {
        collect_page_field_ids(&m.children, &mut ids);
    }
    for p in &doc.body.pages {
        collect_page_field_ids(&p.children, &mut ids);
    }
    for d in diagnostics {
        if d.code == "text.overflow"
            && d.severity == zenith_core::Severity::Warning
            && d.subject_id.as_deref().is_some_and(|id| ids.contains(id))
        {
            d.severity = zenith_core::Severity::Error;
        }
    }
}

/// The 0-based index of 1-based `page` in `doc`.
///
/// # Errors
///
/// `render.page_out_of_range`, exit code 2, when the document has no pages
/// or `page` is outside `1..=pages`.
pub fn resolve_page_index(doc: &Document, page: usize) -> Result<usize, PipelineError> {
    let n = doc.body.pages.len();
    if doc.body.pages.is_empty() || page < 1 || page > n {
        return Err(PipelineError::new(
            "render.page_out_of_range",
            format!("page {page} out of range; document has {n} page(s); pass --page 1 to {n}"),
            2,
        ));
    }
    Ok(page - 1)
}
