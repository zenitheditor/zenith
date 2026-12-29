//! Per-document page compiler: document-wide lookups and pre-passes built once.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::OnceLock;

use zenith_core::{Diagnostic, Document, FontProvider, Style};
use zenith_layout::{
    FontFaceStore, RustybuzzEngine, SHAPE_CACHE_BASE_CAP_BYTES, ShapeCache, ShapeCacheStats,
    effective_shape_cache_cap,
};
use zenith_motion::{BoxBounds, MotionPlan};

use crate::layout::LayoutBox;

use super::super::chain::{ChainAssignments, resolve_chains_document};
use super::super::field::{
    SectionAssignment, build_page_index_map, build_section_assignments,
    build_section_assignments_for,
};
use super::super::field::{TableGroupSumMap, TableSumMap};
use super::super::imports::ImportScopes;
use super::super::table_flow::{TableFlowAssignments, resolve_table_flows};
use super::super::table_paginate::paginate_tables;
use super::super::table_sums::compute_document_table_sums;
use super::super::{ComponentMap, MasterMap};
use super::fonts::FontsRef;
use super::layout::{LayoutPassEnv, LayoutStats, PageLayouts, lower_pages};
use super::prep::DocumentPrep;

/// Compiles pages of one prepared document.
///
/// [`PageCompiler::new`] builds the style, component, and master maps, the
/// page-ref index, the font face store, the section assignments, the
/// auto-layout pre-pass, and the text-chain and table-flow pre-passes once. [`PageCompiler::compile_page`]
/// then compiles any page from them and returns the same result as
/// [`compile_page`](crate::compile::compile_page).
///
/// The compiler is `Sync` when the provider type `F` is `Sync`. Each
/// `compile_page` call builds its own shaping engine, so pages can compile on
/// separate threads.
pub struct PageCompiler<'p, F: ?Sized + FontProvider = dyn FontProvider> {
    pub(super) prep: &'p DocumentPrep<'p>,
    pub(super) fonts: &'p F,
    pub(super) font_faces: FontFaceStore,
    /// Frozen shaping cache populated by the pre-passes; shared read-only by
    /// every page compile engine.
    pub(super) shape_cache: ShapeCache,
    pub(super) style_map: BTreeMap<&'p str, &'p Style>,
    pub(super) component_map: ComponentMap<'p>,
    pub(super) master_map: MasterMap<'p>,
    pub(super) import_scopes: ImportScopes<'p>,
    pub(super) page_index_by_node_id: BTreeMap<String, usize>,
    pub(super) chains: ChainAssignments,
    pub(super) flows: TableFlowAssignments,
    pub(super) table_sums: TableSumMap,
    pub(super) table_group_sums: TableGroupSumMap,
    pub(super) section_assignments: Vec<Option<SectionAssignment<'p>>>,
    /// Chain and table-flow diagnostics. Only page 0 reports them.
    pub(super) page0_diagnostics: Vec<Diagnostic>,
    /// The document with page layout frames lowered to absolute geometry.
    /// Borrowed from `prep` when no page holds a layout frame.
    pub(super) lowered: Cow<'p, Document>,
    /// Per page: layout and geometry-check diagnostics of the lowering.
    pub(super) page_layout_diagnostics: Vec<Vec<Diagnostic>>,
    /// Per page: resolved layout boxes by node id.
    pub(super) layout_boxes: Vec<BTreeMap<String, LayoutBox>>,
    /// Per page: layout pass and measure-probe counts.
    pub(super) layout_stats: Vec<LayoutStats>,
    /// Per page: the static box of every node in page px. Motion scale and
    /// rotation pivot on its center; camera `focus` frames it. Filled on the
    /// first motion compile of the page.
    pub(super) motion_boxes: Vec<OnceLock<BTreeMap<String, BoxBounds>>>,
    /// Per page: compiled motion timeline, filled on the first motion compile
    /// or camera-target query of the page.
    pub(super) motion_plans: Vec<OnceLock<MotionPlan>>,
}

impl<'p, F: ?Sized + FontProvider> PageCompiler<'p, F> {
    /// Build the document-wide page lookups and pre-passes for `prep`.
    ///
    /// Text chains and table flows shape here, once, with `fonts`.
    #[must_use]
    pub fn new(prep: &'p DocumentPrep<'p>, fonts: &'p F) -> Self {
        let doc = prep.document();
        let fonts_ref = FontsRef(fonts);
        let dyn_fonts: &dyn FontProvider = &fonts_ref;

        let style_map: BTreeMap<&str, &Style> = doc
            .styles
            .styles
            .iter()
            .map(|s| (s.id.as_str(), s))
            .collect();

        // First declaration wins on a duplicate id (the validator flags it).
        let mut component_map: ComponentMap = BTreeMap::new();
        for comp in &doc.components {
            component_map.entry(comp.id.as_str()).or_insert(comp);
        }
        let mut master_map: MasterMap = BTreeMap::new();
        for master in &doc.masters {
            master_map.entry(master.id.as_str()).or_insert(master);
        }
        let import_scopes = match prep.imports {
            Some(graph) if !prep.owned_imports.is_empty() => {
                let mut ignored = Vec::new();
                ImportScopes::from_graph_with_overrides(
                    graph,
                    doc,
                    &prep.owned_imports,
                    &mut ignored,
                )
            }
            Some(graph) => {
                let mut ignored = Vec::new();
                ImportScopes::from_graph(graph, doc, &mut ignored)
            }
            None => ImportScopes::disabled(),
        };
        let mut page_index_by_node_id = build_page_index_map(doc);

        let mut section_assignments = build_section_assignments(doc);

        // Each face parses at most once per engine. This engine serves the
        // pre-passes only. Each page compile builds its own engine over the
        // same store, so shaped output is identical.
        let font_faces = FontFaceStore::new(dyn_fonts);
        let mut page0_diagnostics: Vec<Diagnostic> = Vec::new();
        let (layouts, chains, flows, (table_sums, table_group_sums), shape_cache) = {
            let base_cap =
                effective_shape_cache_cap(SHAPE_CACHE_BASE_CAP_BYTES, prep.budget.max_bytes());
            let engine = RustybuzzEngine::with_shape_cache(&font_faces, base_cap);
            // Auto-layout runs first: the pagination, chain, and flow
            // pre-passes read the lowered boxes.
            let mut layouts = lower_pages(
                doc,
                LayoutPassEnv {
                    resolved: &prep.resolved,
                    style_map: &style_map,
                    fonts: dyn_fonts,
                    engine: &engine,
                    md_blocks: &prep.md_blocks,
                    page_index_by_node_id: &page_index_by_node_id,
                    section_assignments: &section_assignments,
                    components: &component_map,
                    imports: &import_scopes,
                    image_sizes: &prep.image_sizes,
                    budget: prep.budget,
                },
            );
            let precomputed_table_layouts = paginate_tables(
                &mut layouts,
                &prep.resolved,
                &style_map,
                dyn_fonts,
                &engine,
                prep.budget,
            );
            if precomputed_table_layouts.is_some() {
                page_index_by_node_id = build_page_index_map(&layouts.doc);
                section_assignments =
                    build_section_assignments_for(&layouts.doc.body.pages, &doc.sections);
            }
            let empty_layouts = BTreeMap::new();
            let precomputed_ref = precomputed_table_layouts.as_ref().unwrap_or(&empty_layouts);
            let lowered: &Document = &layouts.doc;
            let chains = resolve_chains_document(
                lowered,
                &prep.resolved,
                &style_map,
                dyn_fonts,
                &engine,
                &prep.md_blocks,
                (&mut page0_diagnostics, prep.budget),
            );
            let flows = resolve_table_flows(
                lowered,
                &prep.resolved,
                &style_map,
                dyn_fonts,
                &engine,
                precomputed_ref,
                (&mut page0_diagnostics, prep.budget),
            );
            let table_sums =
                compute_document_table_sums(lowered, &flows, prep.data, &mut page0_diagnostics);
            let shape_cache = engine.into_shape_cache().unwrap_or_default();
            (layouts, chains, flows, table_sums, shape_cache)
        };
        let PageLayouts {
            doc: lowered,
            diagnostics: page_layout_diagnostics,
            boxes: layout_boxes,
            stats: layout_stats,
        } = layouts;

        Self {
            prep,
            fonts,
            font_faces,
            shape_cache,
            style_map,
            component_map,
            master_map,
            import_scopes,
            page_index_by_node_id,
            chains,
            flows,
            table_sums,
            table_group_sums,
            section_assignments,
            page0_diagnostics,
            lowered,
            page_layout_diagnostics,
            motion_boxes: (0..layout_stats.len()).map(|_| OnceLock::new()).collect(),
            motion_plans: (0..layout_stats.len()).map(|_| OnceLock::new()).collect(),
            layout_boxes,
            layout_stats,
        }
    }

    /// The prepared document this compiler reads.
    #[must_use]
    pub fn prep(&self) -> &'p DocumentPrep<'p> {
        self.prep
    }

    /// Number of pages in the compiled document.
    #[must_use]
    pub fn page_count(&self) -> usize {
        self.lowered.body.pages.len()
    }

    /// The document pages compile from: the prepared document with every
    /// page's row / column / grid frames lowered to absolute geometry.
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.lowered
    }

    /// The resolved boxes of the layout frames and their flow children on
    /// page `page_index`, by node id, in page-absolute px. `None` for an
    /// out-of-range index. Master-page content is not included.
    #[must_use]
    pub fn layout_boxes(&self, page_index: usize) -> Option<&BTreeMap<String, LayoutBox>> {
        self.layout_boxes.get(page_index)
    }

    /// The auto-layout pass and measure-probe counts of page `page_index`.
    /// `None` for an out-of-range index.
    #[must_use]
    pub fn layout_stats(&self, page_index: usize) -> Option<LayoutStats> {
        self.layout_stats.get(page_index).copied()
    }

    /// Counters from the frozen pre-pass shaping cache.
    #[must_use]
    pub fn shape_cache_stats(&self) -> ShapeCacheStats {
        self.shape_cache.stats()
    }
}
