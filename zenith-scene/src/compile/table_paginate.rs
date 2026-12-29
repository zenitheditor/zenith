//! Automatic multi-page table pagination pre-pass.
//!
//! Runs after [`super::session::layout::lower_pages`] and before
//! [`super::chain::resolve_chains_document`] and
//! [`super::table_flow::resolve_table_flows`].
//!
//! Any [`TableNode`] with `paginate == Some(true)` and `flows.is_none()` is
//! measured against its own box height. If all body rows fit on the source page,
//! the page and table are left untouched (byte-identical). If rows overflow
//! across `N >= 2` pages, the source table is assigned deterministic flow id
//! `"__paginate_{page_id}_{table_id}"`, the owning page is cloned `N - 1` times
//! immediately after the source page with deterministic page/node IDs, and each
//! continuation table has empty `rows`, `paginate: None`, and the same `flows`
//! id so [`super::table_flow::resolve_table_flows`] distributes the slices.

use std::collections::BTreeMap;

use zenith_core::{
    Diagnostic, FontProvider, Node, Page, ResolvedToken, Style, TableNode, TableRow,
};
use zenith_layout::RustybuzzEngine;

use super::session::layout::{LayoutStats, PageLayouts};
use super::table::{GridDims, TableLayout, compute_table_layout_with_budget, place_cells};
use super::table_flow::{GreedyCtx, block_height, greedy_take, member_box};
use super::text::MeasureEnv;
use super::util::estimated_nodes_bytes;
use super::util::resolve_property_dimension_px;
use zenith_core::RenderBudget;

/// Precomputed layout and once-collected diagnostics for a paginated table.
pub(super) type PrecomputedTable = (TableLayout, Vec<Diagnostic>);

/// Expand pages containing `TableNode`s with `paginate == Some(true)` and
/// `flows.is_none()` when their rows overflow their box.
///
/// Returns `Some(precomputed_layouts)` (keyed by synthesized flow id) if at
/// least one continuation page was inserted, else `None`.
pub(super) fn paginate_tables(
    layouts: &mut PageLayouts<'_>,
    resolved: &BTreeMap<String, ResolvedToken>,
    style_map: &BTreeMap<&str, &Style>,
    fonts: &dyn FontProvider,
    engine: &RustybuzzEngine,
    budget: &RenderBudget<'_>,
) -> Option<BTreeMap<String, PrecomputedTable>> {
    let has_candidate = layouts
        .doc
        .body
        .pages
        .iter()
        .any(|p| has_paginated_table(&p.children));
    if !has_candidate {
        return None;
    }

    let env = MeasureEnv {
        resolved,
        style_map,
        fonts,
        engine,
    };

    let mut precomputed: BTreeMap<String, PrecomputedTable> = BTreeMap::new();
    let mut any_inserted = false;
    let mut page_idx = 0usize;

    while let Some(page) = layouts.doc.body.pages.get(page_idx) {
        let mut plan: BTreeMap<String, (String, usize, TableLayout, Vec<Diagnostic>)> =
            BTreeMap::new();
        if !budget.proceed() {
            return None;
        }
        collect_page_plans(&page.id, &page.children, env, budget, &mut plan);

        let max_pages = plan.values().map(|(_, n, _, _)| *n).max().unwrap_or(1);
        if max_pages < 2 {
            page_idx += 1;
            continue;
        }

        let src_page = page.clone();
        let mut flow_by_table_id: BTreeMap<String, String> = BTreeMap::new();
        for (tid, (fid, n, layout, diags)) in plan {
            if n >= 2 {
                precomputed.insert(fid.clone(), (layout, diags));
                flow_by_table_id.insert(tid, fid);
            }
        }

        let doc_mut = layouts.doc.to_mut();
        if let Some(src_mut) = doc_mut.body.pages.get_mut(page_idx) {
            assign_source_flows(&mut src_mut.children, &flow_by_table_id);
        }

        // Strip rows from paginated tables ONCE on the continuation template
        // before cloning `extra` pages, eliminating O(pages * rows) clones.
        let mut template_page = src_page;
        strip_paginated_rows(&mut template_page.children, &flow_by_table_id);

        let page_bytes = estimated_nodes_bytes(&template_page.children);
        let extra = max_pages - 1;
        let mut clones: Vec<Page> = Vec::with_capacity(extra);
        for k in 0..extra {
            if !budget.proceed() || !budget.charge(page_bytes) {
                return None;
            }
            let suffix = format!("_page_{}", k + 1);
            let mut cloned = template_page.clone();
            cloned.id = format!("{}{}", template_page.id, suffix);
            prepare_continuation_nodes(&mut cloned.children, &suffix, &flow_by_table_id);
            clones.push(cloned);
        }

        let insert_at = page_idx + 1;
        doc_mut.body.pages.splice(insert_at..insert_at, clones);
        layouts.diagnostics.splice(
            insert_at..insert_at,
            std::iter::repeat_with(Vec::new).take(extra),
        );
        layouts.boxes.splice(
            insert_at..insert_at,
            std::iter::repeat_with(BTreeMap::new).take(extra),
        );
        layouts.stats.splice(
            insert_at..insert_at,
            std::iter::repeat_with(LayoutStats::default).take(extra),
        );

        any_inserted = true;
        page_idx += max_pages;
    }

    any_inserted.then_some(precomputed)
}

fn has_paginated_table(nodes: &[Node]) -> bool {
    for node in nodes {
        match node {
            Node::Table(t) => {
                if t.paginate == Some(true) && t.flows.is_none() {
                    return true;
                }
                for row in &t.rows {
                    for cell in &row.cells {
                        if has_paginated_table(&cell.children) {
                            return true;
                        }
                    }
                }
            }
            Node::Frame(f) => {
                if has_paginated_table(&f.children) {
                    return true;
                }
            }
            Node::Group(g) => {
                if has_paginated_table(&g.children) {
                    return true;
                }
            }
            Node::Unknown(u) => {
                if has_paginated_table(&u.children) {
                    return true;
                }
            }
            Node::Rect(_)
            | Node::Ellipse(_)
            | Node::Line(_)
            | Node::Text(_)
            | Node::Code(_)
            | Node::Image(_)
            | Node::Polygon(_)
            | Node::Polyline(_)
            | Node::Path(_)
            | Node::Instance(_)
            | Node::Field(_)
            | Node::Toc(_)
            | Node::Footnote(_)
            | Node::Shape(_)
            | Node::Connector(_)
            | Node::Pattern(_)
            | Node::Chart(_)
            | Node::Light(_)
            | Node::Mesh(_) => {}
        }
    }
    false
}

fn collect_page_plans(
    page_id: &str,
    nodes: &[Node],
    env: MeasureEnv<'_>,
    budget: &RenderBudget<'_>,
    out: &mut BTreeMap<String, (String, usize, TableLayout, Vec<Diagnostic>)>,
) {
    for node in nodes {
        if !budget.proceed() {
            return;
        }
        match node {
            Node::Table(t) => {
                let mut paginates = false;
                if t.paginate == Some(true)
                    && t.flows.is_none()
                    && let Some((pages_needed, layout, diags)) =
                        measure_pages_needed(t, env, budget)
                    && pages_needed >= 2
                {
                    let flow_id = format!("__paginate_{page_id}_{}", t.id);
                    out.insert(t.id.clone(), (flow_id, pages_needed, layout, diags));
                    paginates = true;
                }
                if !paginates {
                    for row in &t.rows {
                        for cell in &row.cells {
                            collect_page_plans(page_id, &cell.children, env, budget, out);
                        }
                    }
                }
            }
            Node::Frame(f) => collect_page_plans(page_id, &f.children, env, budget, out),
            Node::Group(g) => collect_page_plans(page_id, &g.children, env, budget, out),
            Node::Unknown(u) => collect_page_plans(page_id, &u.children, env, budget, out),
            Node::Rect(_)
            | Node::Ellipse(_)
            | Node::Line(_)
            | Node::Text(_)
            | Node::Code(_)
            | Node::Image(_)
            | Node::Polygon(_)
            | Node::Polyline(_)
            | Node::Path(_)
            | Node::Instance(_)
            | Node::Field(_)
            | Node::Toc(_)
            | Node::Footnote(_)
            | Node::Shape(_)
            | Node::Connector(_)
            | Node::Pattern(_)
            | Node::Chart(_)
            | Node::Light(_)
            | Node::Mesh(_) => {}
        }
    }
}

fn measure_pages_needed(
    table: &TableNode,
    env: MeasureEnv<'_>,
    budget: &RenderBudget<'_>,
) -> Option<(usize, TableLayout, Vec<Diagnostic>)> {
    let (w, h) = member_box(table, env.resolved)?;
    let gap = resolve_property_dimension_px(table.gap.as_ref(), env.resolved, 0.0).max(0.0);
    let pad =
        resolve_property_dimension_px(table.cell_padding.as_ref(), env.resolved, 0.0).max(0.0);
    let col_count = table.columns.len().max(1);
    let total_rows = table.rows.len();
    let header_rows = (table.header_rows.unwrap_or(0) as usize).min(total_rows);
    let footer_rows =
        (table.footer_rows.unwrap_or(0) as usize).min(total_rows.saturating_sub(header_rows));
    let body_end = total_rows.saturating_sub(footer_rows);
    let body: &[TableRow] = table.rows.get(header_rows..body_end).unwrap_or(&[]);
    if body.is_empty() {
        return None;
    }

    let repeat_header = table.repeat_header.unwrap_or(true);
    let show_footer_every = footer_rows > 0 && table.footer_show.as_deref() == Some("every");
    let avail = (h - 2.0 * pad).max(0.0);
    let mut scratch_diags: Vec<Diagnostic> = Vec::new();

    // Compute natural row heights ONCE for the whole table (O(N)) rather than
    // re-shaping every remaining row on every generated page (O(N^2)).
    let placed = place_cells(&table.rows, col_count, total_rows);
    let layout = compute_table_layout_with_budget(
        &table.columns,
        &placed,
        GridDims {
            col_count,
            row_count: total_rows,
            gap,
            pad,
            table_w: w,
            table_h: h,
        },
        env,
        (&mut scratch_diags, budget),
        header_rows,
        table.header_style.as_deref(),
    );
    if !budget.proceed() {
        return None;
    }
    let all_natural = &layout.row_natural;
    let full_header_h = block_height(all_natural, 0, header_rows, gap);
    let footer_h = block_height(all_natural, body_end, footer_rows, gap);
    let footer_reserve = if footer_rows > 0 { footer_h + gap } else { 0.0 };
    let every_avail = if show_footer_every {
        (avail - footer_reserve).max(0.0)
    } else {
        avail
    };

    let mut cursor = 0usize;
    let mut pages = 0usize;
    let mut last_used = 0.0f64;

    while cursor < body.len() {
        if !budget.proceed() {
            return None;
        }
        let remaining_body = body.get(cursor..).unwrap_or(&[]);
        let include_header = pages == 0 || repeat_header;
        let eff_header_rows = if include_header { header_rows } else { 0 };
        let header_h = if include_header { full_header_h } else { 0.0 };
        let after_header_gap = if eff_header_rows > 0 { gap } else { 0.0 };
        let mut used = header_h + after_header_gap;
        let body_heights = all_natural
            .get(header_rows + cursor..body_end)
            .unwrap_or(&[]);

        let take = greedy_take(
            remaining_body,
            body_heights,
            GreedyCtx {
                header_rows: 0,
                gap,
                avail: every_avail,
                table_id: &table.id,
                source_span: table.source_span,
            },
            &mut used,
            &mut scratch_diags,
        )
        .max(1)
        .min(remaining_body.len());

        last_used = used;
        cursor += take;
        pages += 1;
    }

    // For show="last", ensure the final page also has room for the footer rows.
    if footer_rows > 0 && !show_footer_every && last_used + footer_reserve > avail + f64::EPSILON {
        pages += 1;
    }

    Some((pages.max(1), layout, scratch_diags))
}

fn assign_source_flows(nodes: &mut [Node], flow_by_table_id: &BTreeMap<String, String>) {
    for node in nodes {
        match node {
            Node::Table(t) => {
                if let Some(flow_id) = flow_by_table_id.get(&t.id) {
                    t.flows = Some(flow_id.clone());
                } else {
                    for row in &mut t.rows {
                        for cell in &mut row.cells {
                            assign_source_flows(&mut cell.children, flow_by_table_id);
                        }
                    }
                }
            }
            Node::Frame(f) => assign_source_flows(&mut f.children, flow_by_table_id),
            Node::Group(g) => assign_source_flows(&mut g.children, flow_by_table_id),
            Node::Unknown(u) => assign_source_flows(&mut u.children, flow_by_table_id),
            Node::Rect(_)
            | Node::Ellipse(_)
            | Node::Line(_)
            | Node::Text(_)
            | Node::Code(_)
            | Node::Image(_)
            | Node::Polygon(_)
            | Node::Polyline(_)
            | Node::Path(_)
            | Node::Instance(_)
            | Node::Field(_)
            | Node::Toc(_)
            | Node::Footnote(_)
            | Node::Shape(_)
            | Node::Connector(_)
            | Node::Pattern(_)
            | Node::Chart(_)
            | Node::Light(_)
            | Node::Mesh(_) => {}
        }
    }
}

fn strip_paginated_rows(nodes: &mut [Node], flow_by_table_id: &BTreeMap<String, String>) {
    for node in nodes {
        match node {
            Node::Table(t) => {
                if let Some(flow_id) = flow_by_table_id.get(&t.id) {
                    t.flows = Some(flow_id.clone());
                    t.rows = Vec::new();
                    t.paginate = None;
                } else {
                    for row in &mut t.rows {
                        for cell in &mut row.cells {
                            strip_paginated_rows(&mut cell.children, flow_by_table_id);
                        }
                    }
                }
            }
            Node::Frame(f) => strip_paginated_rows(&mut f.children, flow_by_table_id),
            Node::Group(g) => strip_paginated_rows(&mut g.children, flow_by_table_id),
            Node::Unknown(u) => strip_paginated_rows(&mut u.children, flow_by_table_id),
            Node::Pattern(p) => {
                strip_paginated_rows(std::slice::from_mut(p.motif.as_mut()), flow_by_table_id)
            }
            Node::Rect(_)
            | Node::Ellipse(_)
            | Node::Line(_)
            | Node::Text(_)
            | Node::Code(_)
            | Node::Image(_)
            | Node::Polygon(_)
            | Node::Polyline(_)
            | Node::Path(_)
            | Node::Instance(_)
            | Node::Field(_)
            | Node::Toc(_)
            | Node::Footnote(_)
            | Node::Shape(_)
            | Node::Connector(_)
            | Node::Chart(_)
            | Node::Light(_)
            | Node::Mesh(_) => {}
        }
    }
}

fn prepare_continuation_nodes(
    nodes: &mut [Node],
    suffix: &str,
    flow_by_table_id: &BTreeMap<String, String>,
) {
    for node in nodes {
        match node {
            Node::Rect(n) => n.id.push_str(suffix),
            Node::Ellipse(n) => n.id.push_str(suffix),
            Node::Line(n) => n.id.push_str(suffix),
            Node::Text(n) => n.id.push_str(suffix),
            Node::Code(n) => n.id.push_str(suffix),
            Node::Image(n) => n.id.push_str(suffix),
            Node::Polygon(n) => n.id.push_str(suffix),
            Node::Polyline(n) => n.id.push_str(suffix),
            Node::Path(n) => n.id.push_str(suffix),
            Node::Instance(n) => n.id.push_str(suffix),
            Node::Field(n) => n.id.push_str(suffix),
            Node::Toc(n) => n.id.push_str(suffix),
            Node::Footnote(n) => n.id.push_str(suffix),
            Node::Shape(n) => n.id.push_str(suffix),
            Node::Connector(n) => n.id.push_str(suffix),
            Node::Pattern(n) => {
                n.id.push_str(suffix);
                prepare_continuation_nodes(
                    std::slice::from_mut(n.motif.as_mut()),
                    suffix,
                    flow_by_table_id,
                );
            }
            Node::Chart(n) => n.id.push_str(suffix),
            Node::Light(n) => n.id.push_str(suffix),
            Node::Mesh(n) => n.id.push_str(suffix),
            Node::Frame(f) => {
                f.id.push_str(suffix);
                prepare_continuation_nodes(&mut f.children, suffix, flow_by_table_id);
            }
            Node::Group(g) => {
                g.id.push_str(suffix);
                prepare_continuation_nodes(&mut g.children, suffix, flow_by_table_id);
            }
            Node::Table(t) => {
                if let Some(flow_id) = flow_by_table_id.get(&t.id) {
                    t.flows = Some(flow_id.clone());
                    t.rows = Vec::new();
                    t.paginate = None;
                } else {
                    for row in &mut t.rows {
                        for cell in &mut row.cells {
                            prepare_continuation_nodes(
                                &mut cell.children,
                                suffix,
                                flow_by_table_id,
                            );
                        }
                    }
                }
                t.id.push_str(suffix);
            }
            Node::Unknown(u) => {
                if let Some(id) = &mut u.id {
                    id.push_str(suffix);
                }
                prepare_continuation_nodes(&mut u.children, suffix, flow_by_table_id);
            }
        }
    }
}
