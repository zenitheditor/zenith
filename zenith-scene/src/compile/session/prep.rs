//! Document-level compile preparation, run once per document.

use std::collections::BTreeMap;

use zenith_core::RenderBudget;
use zenith_core::defaults::IdAliases;
use zenith_core::{
    DataContext, DataMode, Diagnostic, Document, LinkPolicy, ResolvedToken, resolve_tokens,
};

use super::super::ImageSizes;
use super::super::data_resolve::{
    ReachableSet, compute_reachable, document_fields, document_fields_with_imports,
    scan_for_data_refs, substitute_data_refs_reachable, validate_document_links_reachable,
    validate_md_blocks_links,
};
use super::super::imports::{ImportGraph, ImportScopes, stamp_import};
use super::super::markdown_resolve::{
    MdBlockMap, resolve_markdown_with_mode, scan_for_markdown_text,
};

/// Document-level compile results shared by every page of one document.
///
/// Holds the data-substituted document clone (when one is needed), the parsed
/// markdown blocks, the import scopes, the resolved tokens, and the
/// diagnostics every page reports first. Build it once, then compile pages
/// through a [`PageCompiler`](crate::compile::PageCompiler).
pub struct DocumentPrep<'d> {
    /// The caller's document.
    source: &'d Document,
    /// Data-substituted, markdown-resolved, and defaults-lowered clone.
    /// `None` keeps `source`.
    owned: Option<Document>,
    /// Parsed block-level markdown, keyed by `text` node id.
    pub(in crate::compile) md_blocks: MdBlockMap,
    /// Data context, also passed to imported page sources.
    pub(in crate::compile) data: Option<&'d DataContext>,
    /// Import graph, also passed to imported page sources.
    pub(in crate::compile) imports: Option<&'d ImportGraph<'d>>,
    /// Data-substituted imported documents (populated in Delivery mode so
    /// compiled instances render real values, never authored samples).
    pub(in crate::compile) owned_imports: BTreeMap<String, Document>,
    /// Resolved host token table.
    pub(in crate::compile) resolved: BTreeMap<String, ResolvedToken>,
    /// Data, import, and token diagnostics. Every page reports them first.
    pub(in crate::compile) shared_diagnostics: Vec<Diagnostic>,
    /// Pixel size `(w, h)` of each image / SVG asset, by asset id. Empty
    /// unless set with [`DocumentPrep::with_image_sizes`].
    pub(in crate::compile) image_sizes: ImageSizes,
    /// Internal copy id → authored id of the host and import defaults
    /// lowerings. Every diagnostic a page compile returns maps through it.
    pub(in crate::compile) id_aliases: IdAliases,
    /// Cooperative time/memory budget shared across preparation and page compiles.
    pub(in crate::compile) budget: &'d RenderBudget<'d>,
}

impl<'d> DocumentPrep<'d> {
    /// Run the document-level compile steps for `doc`.
    ///
    /// Pass `Some(data)` to resolve `(data)"field.path"` references. Pass
    /// `Some(imports)` to enable `instance source="…"` and imported page
    /// sources. Diagnostics match the leading diagnostics of
    /// [`compile_page`](crate::compile::compile_page) exactly.
    #[must_use]
    pub fn new(
        doc: &'d Document,
        data: Option<&'d DataContext>,
        imports: Option<&'d ImportGraph<'d>>,
    ) -> Self {
        Self::new_with_overrides(doc, data, imports, None)
    }

    /// Run the document-level compile steps for `doc` with optional
    /// pre-lowering flat `token_overrides` (in [`DataMode::Preview`]).
    #[must_use]
    pub fn new_with_overrides(
        doc: &'d Document,
        data: Option<&'d DataContext>,
        imports: Option<&'d ImportGraph<'d>>,
        token_overrides: Option<&'d BTreeMap<String, String>>,
    ) -> Self {
        Self::new_with_options(doc, data, imports, token_overrides, DataMode::Preview)
    }

    /// Run the document-level compile steps for `doc` with optional
    /// pre-lowering flat `token_overrides` and explicit [`DataMode`].
    #[must_use]
    pub fn new_with_options(
        doc: &'d Document,
        data: Option<&'d DataContext>,
        imports: Option<&'d ImportGraph<'d>>,
        token_overrides: Option<&'d BTreeMap<String, String>>,
        data_mode: DataMode,
    ) -> Self {
        Self::new_with_delivery(doc, data, imports, token_overrides, data_mode, None)
    }

    /// Run the document-level compile steps for `doc` with optional
    /// pre-lowering flat `token_overrides`, [`DataMode`], and [`LinkPolicy`].
    #[must_use]
    pub fn new_with_delivery(
        doc: &'d Document,
        data: Option<&'d DataContext>,
        imports: Option<&'d ImportGraph<'d>>,
        token_overrides: Option<&'d BTreeMap<String, String>>,
        data_mode: DataMode,
        link_policy: Option<&'d LinkPolicy>,
    ) -> Self {
        static UNLIMITED: RenderBudget<'static> = RenderBudget::unlimited();
        Self::new_with_budget(
            doc,
            data,
            imports,
            token_overrides,
            data_mode,
            link_policy,
            &UNLIMITED,
        )
    }

    /// Run the document-level compile steps for `doc` with optional
    /// pre-lowering flat `token_overrides`, [`DataMode`], [`LinkPolicy`], and
    /// a cooperative [`RenderBudget`].
    #[must_use]
    pub fn new_with_budget(
        doc: &'d Document,
        data: Option<&'d DataContext>,
        imports: Option<&'d ImportGraph<'d>>,
        token_overrides: Option<&'d BTreeMap<String, String>>,
        data_mode: DataMode,
        link_policy: Option<&'d LinkPolicy>,
        budget: &'d RenderBudget<'d>,
    ) -> Self {
        let mut diagnostics: Vec<Diagnostic> = Vec::new();
        let default_policy = LinkPolicy::default();
        let active_policy = link_policy.unwrap_or(&default_policy);

        // Data binding and markdown resolution. The document clones only when
        // a data context is given or a markdown text node exists.
        let reachable: ReachableSet = if data_mode == DataMode::Delivery {
            compute_reachable(doc, imports)
        } else {
            ReachableSet::default()
        };
        let mut md_blocks = MdBlockMap::new();
        let mut owned_imports: BTreeMap<String, Document> = BTreeMap::new();
        let owned: Option<Document> = match data {
            Some(ctx) => {
                let mut cloned = doc.clone();
                let local_comps =
                    (data_mode == DataMode::Delivery).then_some(&reachable.local_components);
                substitute_data_refs_reachable(
                    &mut cloned,
                    ctx,
                    data_mode,
                    local_comps,
                    true,
                    budget,
                    &mut diagnostics,
                );
                // Resolve markdown BEFORE validating links so markdown-created
                // links (`[x](javascript:...)`) are checked against LinkPolicy.
                md_blocks = resolve_markdown_with_mode(&mut cloned, data_mode);
                if data_mode == DataMode::Delivery {
                    validate_document_links_reachable(
                        &cloned,
                        active_policy,
                        Some(&reachable.local_components),
                        true,
                        &mut diagnostics,
                    );
                    validate_md_blocks_links(&md_blocks, active_policy, &mut diagnostics);
                    if let Some(graph) = imports {
                        for (import_id, imported_doc) in graph.documents() {
                            let Some(comp_ids) = reachable.imported_components.get(import_id)
                            else {
                                continue;
                            };
                            let mut imp_clone = imported_doc.clone();
                            let mut imp_diags = Vec::new();
                            substitute_data_refs_reachable(
                                &mut imp_clone,
                                ctx,
                                data_mode,
                                Some(comp_ids),
                                false,
                                budget,
                                &mut imp_diags,
                            );
                            let imp_md = resolve_markdown_with_mode(&mut imp_clone, data_mode);
                            validate_document_links_reachable(
                                &imp_clone,
                                active_policy,
                                Some(comp_ids),
                                false,
                                &mut imp_diags,
                            );
                            validate_md_blocks_links(&imp_md, active_policy, &mut imp_diags);
                            stamp_import(&mut imp_diags, import_id);
                            diagnostics.extend(imp_diags);
                            owned_imports.insert(import_id.to_owned(), imp_clone);
                        }
                    }
                }
                Some(cloned)
            }
            None => {
                let has_refs = match data_mode {
                    DataMode::Preview => scan_for_data_refs(doc),
                    DataMode::Delivery => match imports {
                        Some(graph) => !document_fields_with_imports(doc, graph).is_empty(),
                        None => !document_fields(doc).is_empty(),
                    },
                };
                if has_refs {
                    match data_mode {
                        DataMode::Preview => {
                            diagnostics.push(Diagnostic::advisory(
                                "data.no_context",
                                "document contains `(data)` references but no data context was \
                                 provided at compile time; the references are left unresolved",
                                None,
                                None,
                            ));
                        }
                        DataMode::Delivery => {
                            diagnostics.push(Diagnostic::error(
                                "data.delivery_no_context",
                                "document contains data bindings but no data context was provided \
                                 in delivery mode",
                                None,
                                None,
                            ));
                        }
                    }
                }
                let out_doc = if scan_for_markdown_text(doc) {
                    let mut cloned = doc.clone();
                    md_blocks = resolve_markdown_with_mode(&mut cloned, data_mode);
                    Some(cloned)
                } else {
                    None
                };
                if data_mode == DataMode::Delivery {
                    let check_doc = out_doc.as_ref().unwrap_or(doc);
                    validate_document_links_reachable(
                        check_doc,
                        active_policy,
                        Some(&reachable.local_components),
                        true,
                        &mut diagnostics,
                    );
                    validate_md_blocks_links(&md_blocks, active_policy, &mut diagnostics);
                    if let Some(graph) = imports {
                        for (import_id, imported_doc) in graph.documents() {
                            let Some(comp_ids) = reachable.imported_components.get(import_id)
                            else {
                                continue;
                            };
                            let mut imp_diags = Vec::new();
                            if scan_for_markdown_text(imported_doc) {
                                let mut imp_clone = imported_doc.clone();
                                let imp_md = resolve_markdown_with_mode(&mut imp_clone, data_mode);
                                validate_document_links_reachable(
                                    &imp_clone,
                                    active_policy,
                                    Some(comp_ids),
                                    false,
                                    &mut imp_diags,
                                );
                                validate_md_blocks_links(&imp_md, active_policy, &mut imp_diags);
                                owned_imports.insert(import_id.to_owned(), imp_clone);
                            } else {
                                validate_document_links_reachable(
                                    imported_doc,
                                    active_policy,
                                    Some(comp_ids),
                                    false,
                                    &mut imp_diags,
                                );
                            }
                            stamp_import(&mut imp_diags, import_id);
                            diagnostics.extend(imp_diags);
                        }
                    }
                }
                out_doc
            }
        };
        let mut owned = owned;
        if let Some(overrides) = token_overrides.filter(|m| !m.is_empty()) {
            let doc_clone = owned.get_or_insert_with(|| doc.clone());
            zenith_core::apply_token_overrides(&mut doc_clone.tokens, overrides, &mut diagnostics);
        }
        let compiled: &Document = owned.as_ref().unwrap_or(doc);

        if let Some(graph) = imports {
            // Surface import token diagnostics during document prep (matching
            // historical behavior); PageCompiler builds its own scopes using
            // `owned_imports` when populated.
            let _ = ImportScopes::from_graph(graph, compiled, &mut diagnostics);
        }

        let token_resolution = resolve_tokens(&compiled.tokens);
        diagnostics.extend(token_resolution.diagnostics);

        // Defaults lowering runs before layout lowering, so every later pass
        // reads explicit values. A document without a `defaults` block keeps
        // its AST (no clone).
        let mut id_aliases = imports.map(ImportGraph::id_aliases).unwrap_or_default();
        let owned = match zenith_core::defaults::lower(compiled, &token_resolution.resolved) {
            Some(lowered) => {
                id_aliases.extend(&lowered.aliases);
                Some(lowered.document)
            }
            None => owned,
        };

        Self {
            source: doc,
            owned,
            md_blocks,
            data,
            imports,
            owned_imports,
            resolved: token_resolution.resolved,
            shared_diagnostics: diagnostics,
            image_sizes: ImageSizes::new(),
            id_aliases,
            budget,
        }
    }

    /// Set the intrinsic pixel size `(w, h)` of each image / SVG asset, by
    /// asset id (an imported asset uses `import-id/asset-id`).
    ///
    /// Auto-layout sizes a hugging `image` from it: both axes omitted take
    /// the pixel size, one fixed axis keeps the aspect ratio. An image whose
    /// asset has no entry has no intrinsic size (`layout.unsized_child` when
    /// it hugs). Scene compilation reads no files, so the caller decodes the
    /// asset headers.
    #[must_use]
    pub fn with_image_sizes(mut self, sizes: BTreeMap<String, (f64, f64)>) -> Self {
        self.image_sizes = sizes;
        self
    }

    /// The document pages compile against: the substituted or
    /// defaults-lowered clone, else the caller's document.
    #[must_use]
    pub fn document(&self) -> &Document {
        self.owned.as_ref().unwrap_or(self.source)
    }

    /// Resolved host token table from document preparation.
    #[must_use]
    pub fn resolved(&self) -> &BTreeMap<String, ResolvedToken> {
        &self.resolved
    }

    /// The authored id behind `id`. The compiled document holds per-page
    /// copies of components and masters under internal ids; map any id read
    /// from [`DocumentPrep::document`] through this before showing it.
    #[must_use]
    pub fn authored_id<'a>(&'a self, id: &'a str) -> &'a str {
        self.id_aliases.authored_id(id)
    }

    /// Number of pages in the compiled document.
    #[must_use]
    pub fn page_count(&self) -> usize {
        self.document().body.pages.len()
    }

    /// Diagnostics every page reports before its own diagnostics.
    #[must_use]
    pub fn shared_diagnostics(&self) -> &[Diagnostic] {
        &self.shared_diagnostics
    }

    /// Cooperative render budget attached to this prepared document.
    #[must_use]
    pub fn budget(&self) -> &RenderBudget<'_> {
        self.budget
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenith_core::{KdlAdapter, KdlSource, Node, ResolvedValue};

    #[test]
    fn token_overrides_apply_before_resolution_and_defaults_lowering() {
        let src = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="brand.primary" type="color" value="#112233"
    token id="brand.alias" type="color" value=(token)"brand.primary"
    token id="space.md" type="dimension" value=(px)16
    token id="font.body" type="fontFamily" value="Inter"
  }
  styles {
    style id="control" { fill (token)"brand.primary"; radius (token)"space.md" }
  }
  defaults {
    shape style="control"
  }
  document id="d" title="D" {
    page id="p1" w=(mm)210 h=(mm)297 {
      shape id="btn" kind="rectangle" x=(px)10 y=(px)10 w=(px)100 h=(px)40
    }
  }
}"##;
        let doc = KdlAdapter.parse(src.as_bytes()).expect("valid KDL");

        // None and empty overrides are no-ops (no clone when no defaults/data/md, or identical)
        let prep_none = DocumentPrep::new_with_overrides(&doc, None, None, None);
        let empty = BTreeMap::new();
        let prep_empty = DocumentPrep::new_with_overrides(&doc, None, None, Some(&empty));
        assert_eq!(
            prep_none.resolved.get("brand.primary").map(|t| &t.value),
            prep_empty.resolved.get("brand.primary").map(|t| &t.value),
        );

        let mut overrides = BTreeMap::new();
        overrides.insert("brand.primary".to_string(), "#abcdef".to_string());
        overrides.insert("space.md".to_string(), "24pt".to_string());
        overrides.insert("font.body".to_string(), "IBM Plex Sans".to_string());

        let prep = DocumentPrep::new_with_overrides(&doc, None, None, Some(&overrides));
        assert!(prep.shared_diagnostics().is_empty());

        // Alias propagation
        assert_eq!(
            prep.resolved.get("brand.alias").map(|t| &t.value),
            Some(&ResolvedValue::Color("#abcdef".to_string()))
        );
        assert_eq!(
            prep.resolved.get("font.body").map(|t| &t.value),
            Some(&ResolvedValue::FontFamily("IBM Plex Sans".to_string()))
        );

        // defaults::lower propagation onto the shape node + overridden dimension resolution (24pt)
        assert_eq!(
            prep.resolved.get("space.md").map(|t| &t.value),
            Some(&ResolvedValue::Dimension(zenith_core::Dimension {
                value: 24.0,
                unit: zenith_core::Unit::Pt,
            }))
        );
        let Node::Shape(shape_node) = &prep.document().body.pages[0].children[0] else {
            panic!("expected shape node");
        };
        assert_eq!(
            shape_node.radius,
            Some(zenith_core::PropertyValue::TokenRef("space.md".to_string()))
        );
    }

    #[test]
    fn token_overrides_invalid_and_unknown_emit_shared_diagnostics() {
        let src = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="brand.primary" type="color" value="#112233"
  }
  styles {}
  document id="d" title="D" {
    page id="p1" w=(mm)210 h=(mm)297 {
      rect id="r1" x=(px)0 y=(px)0 w=(px)10 h=(px)10
    }
  }
}"##;
        let doc = KdlAdapter.parse(src.as_bytes()).expect("valid KDL");
        let mut overrides = BTreeMap::new();
        overrides.insert("brand.primary".to_string(), "bad-color".to_string());
        overrides.insert("unknown.id".to_string(), "#ffffff".to_string());

        let prep = DocumentPrep::new_with_overrides(&doc, None, None, Some(&overrides));
        assert!(
            prep.shared_diagnostics()
                .iter()
                .any(|d| d.code == "token.invalid_override")
        );
        assert!(
            prep.shared_diagnostics()
                .iter()
                .any(|d| d.code == "token.override_unknown")
        );
        // Original value preserved
        assert_eq!(
            prep.resolved.get("brand.primary").map(|t| &t.value),
            Some(&ResolvedValue::Color("#112233".to_string()))
        );
    }
}
