//! Multi-page table flow ("table chain") pre-pass.
//!
//! A *table flow* is the set of `table` nodes that share the same `flows` id. A
//! single logical table whose rows overflow its artboard continues onto
//! author-placed continuation `table` boxes on later pages, repeating its header
//! rows on every member. This mirrors the threaded text-chain system in
//! [`super::chain`]: the FIRST member (page-order, then source-order) is the
//! SOURCE — it carries ALL the body rows plus the column definitions; each
//! continuation member declares the same `flows` id with EMPTY rows and receives
//! the body-row slice that fits its own box height, with the source's header
//! rows cloned in front.
//!
//! This module runs ONCE per document (across ALL pages), BEFORE the main
//! compile walk, producing a single [`TableFlowAssignments`] map keyed by member
//! table id. [`super::table::compile_table`] consults that map: a flow member
//! renders its ASSIGNED rows + columns instead of its own; a non-flow table is
//! wholly unaffected (byte-identical).
//!
//! ## v0 design choices (documented)
//!
//! - **Content source.** The flow's content is the rows of the FIRST member
//!   (page-then-source order). Continuation members declare `flows=id` with empty
//!   `row` children. Only the source's rows are distributed; continuation rows
//!   (if any author error leaves some) are ignored in favor of the assigned
//!   slice.
//! - **Header repetition.** The first `header-rows` rows of the source are the
//!   header block, cloned to the front of every member's assigned slice so the
//!   existing `is_header` logic in `compile_table` styles them on every page.
//! - **Row granularity.** Rows are never split mid-row. A `rowspan` group that
//!   would straddle a member boundary is pushed WHOLE to the next member. If a
//!   single group is taller than an entire member box it is placed anyway and
//!   clipped per-cell (a `table.flow_overflow` advisory is emitted).
//! - **Last member.** The final member takes all remaining body rows even if they
//!   overflow its box (its per-cell clip handles the overflow), mirroring the
//!   chain's last-member policy.
//!
//! ## Determinism
//!
//! Members are collected in document (page, then source) order via a depth-first
//! walk into frames/groups, grouped by id in a [`BTreeMap`]. The result is keyed
//! by node id. Measurement reuses the deterministic `compute_table_layout`. No
//! `HashMap`/time/random reaches output.

use std::collections::BTreeMap;

use zenith_core::{
    Diagnostic, FontProvider, Node, RenderBudget, ResolvedToken, Style, TableColumn, TableNode,
    TableRow,
};
use zenith_layout::RustybuzzEngine;

use super::table::{GridDims, TableLayout, compute_table_layout_with_budget, place_cells};
use super::text::MeasureEnv;
use super::util::{resolve_geometry_px, resolve_property_dimension_px};

/// The rows + columns a single flow member must render: the source's header rows
/// cloned in front of this member's assigned body-row slice, plus the source's
/// column definitions (so every member shares the same column structure).
pub(crate) struct TableFlowAssignment {
    pub(super) columns: Vec<TableColumn>,
    pub(super) rows: Vec<TableRow>,
    pub(super) header_rows: usize,
    /// Precomputed layout from the document-wide pagination pass when all
    /// columns are fixed (or `footer_rows` is active), every member shares the
    /// same `(w, gap, pad)`, and this slice has no page-dependent nodes.
    pub(super) precomputed_layout: Option<TableLayout>,
    /// `(table_w, table_h, gap, pad)` that `precomputed_layout` was built for.
    pub(super) layout_dims: (f64, f64, f64, f64),
}

fn nodes_have_page_dependent(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Field(_) | Node::Instance(_) | Node::Table(_) | Node::Footnote(_) | Node::Toc(_) => {
            true
        }
        Node::Frame(f) => nodes_have_page_dependent(&f.children),
        Node::Group(g) => nodes_have_page_dependent(&g.children),
        Node::Unknown(u) => nodes_have_page_dependent(&u.children),
        Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Text(_)
        | Node::Code(_)
        | Node::Image(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Shape(_)
        | Node::Connector(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_) => false,
    })
}

fn row_is_page_dependent(row: &TableRow) -> bool {
    row.cells
        .iter()
        .any(|c| nodes_have_page_dependent(&c.children))
}

/// Map from member table id → its assigned rows/columns. A table whose id is
/// absent is NOT a flow member and renders exactly as before.
pub(crate) type TableFlowAssignments = BTreeMap<String, TableFlowAssignment>;

/// A collected flow member: its node id and the resolved box width/height (px)
/// plus gap/pad used to distribute rows. The member's draw geometry is resolved
/// independently inside `compile_table`; only the extents needed for the fit
/// decision are carried here.
struct Member<'a> {
    table: &'a TableNode,
    w: f64,
    h: f64,
    gap: f64,
    pad: f64,
}

/// Resolve a table node's explicit box to pixels, or `None` if any of
/// `x`/`y`/`w`/`h` is absent, a non-dimension, an unresolved token, or uses an
/// unsupported unit. Raw `(px)` dims are byte-identical to the prior read;
/// dimension token refs resolve via the token table.
pub(super) fn member_box(
    table: &TableNode,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> Option<(f64, f64)> {
    // Full geometry must resolve to be a valid member box (mirrors the chain
    // pre-pass), even though only w/h drive the fit decision.
    resolve_geometry_px(table.x.as_ref(), resolved)?;
    resolve_geometry_px(table.y.as_ref(), resolved)?;
    Some((
        resolve_geometry_px(table.w.as_ref(), resolved)?,
        resolve_geometry_px(table.h.as_ref(), resolved)?,
    ))
}

/// Depth-first walk in source order collecting `(flow_id → ordered members)`.
/// Recurses into frame/group children and table cells, mirroring how the chain
/// collection walks the tree.
fn collect_flows<'a>(
    nodes: &'a [Node],
    resolved: &BTreeMap<String, ResolvedToken>,
    members: &mut BTreeMap<String, Vec<Member<'a>>>,
) {
    for node in nodes {
        match node {
            Node::Table(t) => {
                if let Some(flow_id) = &t.flows
                    && let Some((w, h)) = member_box(t, resolved)
                {
                    let gap = resolve_property_dimension_px(t.gap.as_ref(), resolved, 0.0).max(0.0);
                    let pad = resolve_property_dimension_px(t.cell_padding.as_ref(), resolved, 0.0)
                        .max(0.0);
                    members.entry(flow_id.clone()).or_default().push(Member {
                        table: t,
                        w,
                        h,
                        gap,
                        pad,
                    });
                }
                // A flow table's own cells may host nested flow tables; recurse.
                for row in &t.rows {
                    for cell in &row.cells {
                        collect_flows(&cell.children, resolved, members);
                    }
                }
            }
            Node::Frame(f) => collect_flows(&f.children, resolved, members),
            Node::Group(g) => collect_flows(&g.children, resolved, members),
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
            | Node::Footnote(_)
            | Node::Toc(_)
            | Node::Shape(_)
            | Node::Connector(_)
            | Node::Pattern(_)
            | Node::Chart(_)
            | Node::Light(_)
            | Node::Mesh(_)
            | Node::Unknown(_) => {}
        }
    }
}

/// Build the DOCUMENT-WIDE table-flow assignment map across every page.
///
/// Members are collected in (page-order, then source-order). For each flow id the
/// first member is the SOURCE: its header rows repeat on every member and its
/// body rows are distributed greedily so each member takes the rows that fit its
/// own box height; the last member keeps any remainder. Returns an empty map when
/// no `flows` members are present, in which case `compile_table` behaves exactly
/// as before for every table.
pub(super) fn resolve_table_flows<'a>(
    doc: &'a zenith_core::Document,
    resolved: &BTreeMap<String, ResolvedToken>,
    style_map: &BTreeMap<&str, &Style>,
    fonts: &dyn FontProvider,
    engine: &RustybuzzEngine,
    precomputed_layouts: &BTreeMap<String, (TableLayout, Vec<Diagnostic>)>,
    (diagnostics, budget): (&mut Vec<Diagnostic>, &RenderBudget<'_>),
) -> TableFlowAssignments {
    let mut members: BTreeMap<String, Vec<Member<'a>>> = BTreeMap::new();
    for page in &doc.body.pages {
        collect_flows(&page.children, resolved, &mut members);
    }

    let env = MeasureEnv {
        resolved,
        style_map,
        fonts,
        engine,
    };

    let mut assignments: TableFlowAssignments = BTreeMap::new();
    for (flow_id, flow_members) in &members {
        if !budget.proceed() {
            return assignments;
        }
        distribute_one_flow(
            flow_members,
            env,
            precomputed_layouts.get(flow_id),
            (diagnostics, budget),
            &mut assignments,
        );
    }
    assignments
}

/// Total natural height (incl. interior gaps) of `count` consecutive natural row
/// heights starting at `start`, using `gap` between rows.
pub(super) fn block_height(row_natural: &[f64], start: usize, count: usize, gap: f64) -> f64 {
    if count == 0 {
        return 0.0;
    }
    let mut h = 0.0;
    for i in 0..count {
        h += row_natural.get(start + i).copied().unwrap_or(0.0);
    }
    h + gap * (count.saturating_sub(1)) as f64
}

/// The rowspan extent (number of consecutive body rows that must stay together)
/// of the body row at offset `i` within `body`, clamped to `[1, remaining]`. A
/// row whose cells declare `rowspan>1` forms a group with the following rows so a
/// `rowspan` cell is never split across a member boundary (v0: single-level
/// grouping by the row's own max rowspan).
fn rowspan_extent(body: &[TableRow], i: usize, remaining: usize) -> usize {
    let span = body
        .get(i)
        .map(|r| {
            r.cells
                .iter()
                .map(|c| c.rowspan.max(1) as usize)
                .max()
                .unwrap_or(1)
        })
        .unwrap_or(1);
    span.clamp(1, remaining.max(1))
}

/// Atomic body-row extent starting at `i` within `body` (clamped to `[1, remaining]`).
///
/// Used identically by both `table_paginate::measure_pages_needed` and
/// `table_flow::distribute_one_flow` (via [`greedy_take`]) plus final-footer
/// guards (`keep-with-total` and the default orphan guard). Keeps:
/// - `rowspan > 1` groups whole
/// - every group's `Header` row(s) with its first `Record` row
/// - every group's last `Record` row with its `Footer` row(s)
pub(super) fn block_extent(body: &[TableRow], i: usize, remaining: usize) -> usize {
    let limit = (i + remaining).min(body.len());
    if i >= limit {
        return 0;
    }
    let mut end = (i + rowspan_extent(body, i, limit - i)).min(limit);
    let mut scan = i;
    while scan < end {
        let Some(row) = body.get(scan) else {
            break;
        };
        let rs = row
            .cells
            .iter()
            .map(|c| c.rowspan.max(1) as usize)
            .max()
            .unwrap_or(1);
        let rs_end = (scan + rs).min(limit);
        if rs_end > end {
            end = rs_end;
        }
        if let Some(gs) = row.group_source.as_ref() {
            match gs.kind {
                zenith_core::GroupRowKind::Header => {
                    if scan + 1 == end
                        && end < limit
                        && let Some(next_gs) = body.get(end).and_then(|r| r.group_source.as_ref())
                        && next_gs.group_index == gs.group_index
                        && matches!(
                            next_gs.kind,
                            zenith_core::GroupRowKind::Header | zenith_core::GroupRowKind::Record
                        )
                    {
                        end += 1;
                    }
                }
                zenith_core::GroupRowKind::Record => {
                    if scan + 1 == end {
                        while end < limit
                            && let Some(next_gs) =
                                body.get(end).and_then(|r| r.group_source.as_ref())
                            && next_gs.group_index == gs.group_index
                            && next_gs.kind == zenith_core::GroupRowKind::Footer
                        {
                            end += 1;
                        }
                    }
                }
                zenith_core::GroupRowKind::Footer => {}
            }
        }
        scan += 1;
    }
    (end - i).clamp(1, remaining.max(1))
}

/// Distribute one flow group's source body rows across its members, writing a
/// [`TableFlowAssignment`] per member into `assignments`.
fn distribute_one_flow(
    flow_members: &[Member<'_>],
    env: MeasureEnv,
    precomputed: Option<&(TableLayout, Vec<Diagnostic>)>,
    (diagnostics, budget): (&mut Vec<Diagnostic>, &RenderBudget<'_>),
    assignments: &mut TableFlowAssignments,
) {
    let Some(source) = flow_members.first() else {
        return;
    };
    let src = source.table;
    let columns: Vec<TableColumn> = src.columns.clone();
    let total_rows = src.rows.len();
    let raw_header_rows = src.header_rows.unwrap_or(0) as usize;
    let raw_footer_rows = src.footer_rows.unwrap_or(0) as usize;
    if raw_header_rows.saturating_add(raw_footer_rows) > total_rows {
        diagnostics.push(Diagnostic::warning(
            "table.header_footer_overflow",
            format!(
                "table '{}': header-rows ({raw_header_rows}) + footer-rows ({raw_footer_rows}) exceeds row count ({total_rows})",
                src.id
            ),
            src.source_span,
            Some(src.id.clone()),
        ));
    }
    let header_rows = raw_header_rows.min(total_rows);
    let footer_rows = raw_footer_rows.min(total_rows.saturating_sub(header_rows));
    let body_end = total_rows.saturating_sub(footer_rows);
    let header: Vec<TableRow> = src.rows.get(..header_rows).unwrap_or(&[]).to_vec();
    let body: &[TableRow] = src.rows.get(header_rows..body_end).unwrap_or(&[]);
    let footer: Vec<TableRow> = src.rows.get(body_end..).unwrap_or(&[]).to_vec();
    let repeat_header = src.repeat_header.unwrap_or(true);
    let footer_show = match src.footer_show.as_deref() {
        None | Some("last") => FooterShow::Last,
        Some("every") => FooterShow::Every,
        Some(other) => {
            diagnostics.push(Diagnostic::error(
                "table.invalid_footer_show",
                format!(
                    "table '{}': invalid footer-show {other:?} — allowed values: last, every",
                    src.id
                ),
                src.source_span,
                Some(src.id.clone()),
            ));
            FooterShow::Last
        }
    };
    let show_footer_every = footer_rows > 0 && footer_show == FooterShow::Every;

    let last_index = flow_members.len().saturating_sub(1);
    let col_count = columns.len().max(1);

    // Fast O(N) path: when every column has an explicit fixed width (or
    // footer_rows is active) and every flow member shares the same width, gap,
    // and padding, measure all rows ONCE instead of re-shaping remaining rows
    // for every continuation page (O(N^2)). Auto-width tables without
    // footer_rows keep per-page layout so existing documents stay byte-identical.
    let fixed_or_footer = footer_rows > 0 || columns.iter().all(|c| c.width.is_some());
    let uniform_geometry = fixed_or_footer
        && flow_members.iter().all(|m| {
            (m.w - source.w).abs() <= f64::EPSILON
                && (m.gap - source.gap).abs() <= f64::EPSILON
                && (m.pad - source.pad).abs() <= f64::EPSILON
        });
    let shared_layout: Option<TableLayout> = if uniform_geometry && flow_members.len() > 1 {
        if let Some((cached, cached_diags)) = precomputed {
            diagnostics.extend(cached_diags.iter().cloned());
            Some(cached.clone())
        } else {
            let total_rows = src.rows.len();
            let placed = place_cells(&src.rows, col_count, total_rows);
            Some(compute_table_layout_with_budget(
                &columns,
                &placed,
                GridDims {
                    col_count,
                    row_count: total_rows,
                    gap: source.gap,
                    pad: source.pad,
                    table_w: source.w,
                    table_h: source.h,
                },
                env,
                (diagnostics, budget),
                header_rows,
                src.header_style.as_deref(),
            ))
        }
    } else {
        None
    };
    let shared_heights: Option<&[f64]> = shared_layout.as_ref().map(|l| l.row_natural.as_slice());

    let footer_h = shared_heights.map_or(0.0, |all| {
        block_height(all, body_end, footer_rows, source.gap)
    });
    let footer_reserve = if footer_rows > 0 {
        footer_h + source.gap
    } else {
        0.0
    };
    if footer_rows > 0 && footer_reserve >= (source.h - 2.0 * source.pad).max(0.0) {
        diagnostics.push(Diagnostic::warning(
            "table.footer_exceeds_page",
            format!(
                "table '{}': footer height ({footer_h:.1}px) leaves no room for body rows on a page",
                src.id
            ),
            src.source_span,
            Some(src.id.clone()),
        ));
    }

    // Pass 1: compute body-row slice ranges `(start, end)` per member.
    let mut slices: Vec<(usize, usize)> = Vec::with_capacity(flow_members.len());
    let mut cursor = 0usize;

    for (mi, member) in flow_members.iter().enumerate() {
        if !budget.proceed() {
            return;
        }
        let is_last = mi == last_index;
        let include_header = mi == 0 || repeat_header;
        let eff_header_rows = if include_header { header_rows } else { 0 };
        let remaining_body: &[TableRow] = body.get(cursor..).unwrap_or(&[]);

        let take = if is_last {
            remaining_body.len()
        } else if let Some(all_natural) = shared_heights {
            let header_h = if include_header {
                block_height(all_natural, 0, header_rows, member.gap)
            } else {
                0.0
            };
            let base_avail = (member.h - 2.0 * member.pad).max(0.0);
            let avail = if show_footer_every {
                (base_avail - footer_reserve).max(0.0)
            } else {
                base_avail
            };
            let after_header_gap = if eff_header_rows > 0 { member.gap } else { 0.0 };
            let mut used = header_h + after_header_gap;
            let body_heights = all_natural
                .get(header_rows + cursor..body_end)
                .unwrap_or(&[]);
            greedy_take(
                remaining_body,
                body_heights,
                GreedyCtx {
                    header_rows: 0,
                    gap: member.gap,
                    avail,
                    table_id: &src.id,
                    source_span: src.source_span,
                },
                &mut used,
                diagnostics,
            )
        } else {
            let mut candidate: Vec<TableRow> = if include_header {
                header.clone()
            } else {
                Vec::new()
            };
            candidate.extend_from_slice(remaining_body);
            let row_count = candidate.len();
            if row_count == 0 {
                0
            } else {
                let placed = place_cells(&candidate, col_count, row_count);
                let layout = compute_table_layout_with_budget(
                    &columns,
                    &placed,
                    GridDims {
                        col_count,
                        row_count,
                        gap: member.gap,
                        pad: member.pad,
                        table_w: member.w,
                        table_h: member.h,
                    },
                    env,
                    (diagnostics, budget),
                    eff_header_rows,
                    src.header_style.as_deref(),
                );
                let row_natural = &layout.row_natural;
                let header_h = block_height(row_natural, 0, eff_header_rows, member.gap);
                let avail = (member.h - 2.0 * member.pad).max(0.0);
                let after_header_gap = if eff_header_rows > 0 { member.gap } else { 0.0 };
                let mut used = header_h + after_header_gap;
                greedy_take(
                    remaining_body,
                    row_natural,
                    GreedyCtx {
                        header_rows: eff_header_rows,
                        gap: member.gap,
                        avail,
                        table_id: &src.id,
                        source_span: src.source_span,
                    },
                    &mut used,
                    diagnostics,
                )
            }
        };

        let take = take.min(remaining_body.len());
        slices.push((cursor, cursor.saturating_add(take)));
        cursor = cursor.saturating_add(take);
    }

    if footer_rows > 0 && slices.len() >= 2 {
        let has_groups = body.iter().any(|r| r.group_source.is_some());
        let orphan_blocks = match src.keep_with_total {
            None if !has_groups => {
                // Exact pre-group orphan-footer guard: byte-identical for tables without groups.
                let last_idx = slices.len() - 1;
                while let (Some(prev), Some(last)) = (
                    slices.get(last_idx - 1).copied(),
                    slices.get(last_idx).copied(),
                ) {
                    if last.1.saturating_sub(last.0) < 2 && prev.1.saturating_sub(prev.0) >= 3 {
                        if let Some(p) = slices.get_mut(last_idx - 1) {
                            p.1 -= 1;
                        }
                        if let Some(l) = slices.get_mut(last_idx) {
                            l.0 -= 1;
                        }
                    } else {
                        break;
                    }
                }
                None
            }
            Some(0) => None,
            None => Some(None),
            Some(k) => Some(Some(k as usize)),
        };

        if let Some(target_opt) = orphan_blocks
            && let Some(last_member) = flow_members.last()
            && let (Some(prev_slice), Some(last_slice)) = (
                slices.len().checked_sub(2).and_then(|i| slices.get(i)),
                slices.last(),
            )
        {
            let eff_header_rows = if repeat_header { header_rows } else { 0 };
            let prev_start = prev_slice.0;
            let last_end = last_slice.1;
            let fallback_layout = if shared_heights.is_none() {
                let mut candidate: Vec<TableRow> = if repeat_header {
                    header.clone()
                } else {
                    Vec::new()
                };
                candidate.extend_from_slice(body.get(prev_start..last_end).unwrap_or(&[]));
                candidate.extend_from_slice(&footer);
                let row_count = candidate.len();
                let placed = place_cells(&candidate, col_count, row_count);
                let mut scratch_diags = Vec::new();
                Some(compute_table_layout_with_budget(
                    &columns,
                    &placed,
                    GridDims {
                        col_count,
                        row_count,
                        gap: last_member.gap,
                        pad: last_member.pad,
                        table_w: last_member.w,
                        table_h: last_member.h,
                    },
                    env,
                    (&mut scratch_diags, budget),
                    eff_header_rows,
                    src.header_style.as_deref(),
                ))
            } else {
                None
            };
            let (heights, body_idx_origin, body_idx_shift, footer_base) =
                if let Some(all_natural) = shared_heights {
                    (all_natural, 0, header_rows, body_end)
                } else if let Some(layout) = &fallback_layout {
                    (
                        layout.row_natural.as_slice(),
                        prev_start,
                        eff_header_rows,
                        eff_header_rows + last_end.saturating_sub(prev_start),
                    )
                } else {
                    (&[][..], 0, 0, 0)
                };
            let kwt_ctx = KeepWithTotalCtx {
                target: target_opt.unwrap_or(2),
                header_rows: eff_header_rows,
                footer_rows,
                body_idx_origin,
                body_idx_shift,
                footer_base,
                gap: last_member.gap,
                avail: (last_member.h - 2.0 * last_member.pad).max(0.0),
                table_id: &src.id,
                source_span: src.source_span,
            };
            match target_opt {
                Some(_) => apply_keep_with_total(kwt_ctx, body, heights, &mut slices, diagnostics),
                None => apply_group_orphan_guard(kwt_ctx, body, heights, &mut slices),
            }
        }
    }

    // Pass 2: materialize assignments (header + body slice + optional footer).
    for (mi, (member, (start, end))) in flow_members.iter().zip(slices).enumerate() {
        let is_last = mi == last_index;
        let include_header = mi == 0 || repeat_header;
        let eff_header_rows = if include_header { header_rows } else { 0 };
        let include_footer = footer_rows > 0 && (show_footer_every || is_last);
        let mut rows: Vec<TableRow> = if include_header {
            header.clone()
        } else {
            Vec::new()
        };
        rows.extend_from_slice(body.get(start..end).unwrap_or(&[]));
        if include_footer {
            rows.extend_from_slice(&footer);
        }
        let precomputed_layout = shared_layout.as_ref().and_then(|shared| {
            // Re-measure any slice whose cells contain page-dependent nodes
            // (fields, nested tables, instances, footnotes, TOC).
            if rows.iter().any(row_is_page_dependent) {
                return None;
            }
            // When header rows are omitted on a continuation page, a different
            // `header_style` could change row heights — only reuse when header
            // styling matches or no header rows exist.
            let mut row_natural = Vec::with_capacity(rows.len());
            if include_header {
                row_natural.extend_from_slice(shared.row_natural.get(0..header_rows)?);
            }
            row_natural.extend_from_slice(
                shared
                    .row_natural
                    .get(header_rows + start..header_rows + end)?,
            );
            if include_footer {
                row_natural
                    .extend_from_slice(shared.row_natural.get(body_end..body_end + footer_rows)?);
            }
            let total_gap_h = member.gap * (row_natural.len().saturating_sub(1)) as f64;
            let avail_h = (member.h - total_gap_h - 2.0 * member.pad).max(0.0);
            let sum_rows: f64 = row_natural.iter().sum();
            let row_scale = if sum_rows > avail_h && sum_rows > 0.0 {
                avail_h / sum_rows
            } else {
                1.0
            };
            let row_heights = row_natural
                .iter()
                .map(|h| (h * row_scale).max(0.0))
                .collect();
            Some(TableLayout {
                col_widths: shared.col_widths.clone(),
                row_heights,
                row_natural,
            })
        });
        assignments.insert(
            member.table.id.clone(),
            TableFlowAssignment {
                columns: columns.clone(),
                rows,
                header_rows: eff_header_rows,
                precomputed_layout,
                layout_dims: (member.w, member.h, member.gap, member.pad),
            },
        );
    }
}

/// Scalar inputs for [`apply_keep_with_total`].
#[derive(Clone, Copy)]
struct KeepWithTotalCtx<'a> {
    target: usize,
    header_rows: usize,
    footer_rows: usize,
    body_idx_origin: usize,
    body_idx_shift: usize,
    footer_base: usize,
    gap: f64,
    avail: f64,
    table_id: &'a str,
    source_span: Option<zenith_core::Span>,
}

/// Move whole rowspan groups from the end of the penultimate member to the
/// front of the final member so at least `ctx.target` body rows sit above the
/// final footer, while keeping >= 1 whole group on the previous page and never
/// exceeding `ctx.avail` on the last page. Emits one
/// `table.keep_with_total_unmet` advisory when `target` cannot be reached.
fn apply_keep_with_total(
    ctx: KeepWithTotalCtx<'_>,
    body: &[TableRow],
    heights: &[f64],
    slices: &mut [(usize, usize)],
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some((last_slice, rest)) = slices.split_last_mut() else {
        return;
    };
    let Some(prev_slice) = rest.last_mut() else {
        return;
    };
    let prev_start = prev_slice.0;
    let prev_end = prev_slice.1;
    let last_end = last_slice.1;

    if last_end.saturating_sub(last_slice.0) >= ctx.target {
        return;
    }

    let header_h = block_height(heights, 0, ctx.header_rows, ctx.gap);
    let footer_h = block_height(heights, ctx.footer_base, ctx.footer_rows, ctx.gap);

    // Collect forward rowspan group boundaries within the penultimate slice so
    // moves always respect whole groups and leave >= 1 whole group behind.
    let mut group_starts: Vec<usize> = Vec::new();
    let mut pos = prev_start;
    while pos < prev_end {
        group_starts.push(pos);
        let ext = block_extent(body, pos, prev_end - pos);
        pos += ext;
    }

    while last_slice.1.saturating_sub(last_slice.0) < ctx.target && group_starts.len() > 1 {
        let Some(&move_start) = group_starts.last() else {
            break;
        };
        let body_count = last_end.saturating_sub(move_start);
        let body_offset = ctx.body_idx_shift + move_start.saturating_sub(ctx.body_idx_origin);
        let body_h = block_height(heights, body_offset, body_count, ctx.gap);
        let header_gap = if ctx.header_rows > 0 && (body_count > 0 || ctx.footer_rows > 0) {
            ctx.gap
        } else {
            0.0
        };
        let footer_gap = if body_count > 0 && ctx.footer_rows > 0 {
            ctx.gap
        } else {
            0.0
        };
        let total_h = header_h + header_gap + body_h + footer_gap + footer_h;
        if total_h > ctx.avail {
            break;
        }
        group_starts.pop();
        prev_slice.1 = move_start;
        last_slice.0 = move_start;
    }

    let kept = last_slice.1.saturating_sub(last_slice.0);
    if kept < ctx.target {
        diagnostics.push(Diagnostic::advisory(
            "table.keep_with_total_unmet",
            format!(
                "table '{}': keep-with-total={} could not be met; kept {kept} body row(s) with the final footer",
                ctx.table_id, ctx.target
            ),
            ctx.source_span,
            Some(ctx.table_id.to_owned()),
        ));
    }
}

/// Default orphan-footer guard for tables with groups: move whole atomic blocks
/// from the end of the penultimate page to the front of the last page while the
/// last page has `< 2` rows, the penultimate page has `>= 3` blocks, AND the
/// candidate last page still fits within `ctx.avail`.
fn apply_group_orphan_guard(
    ctx: KeepWithTotalCtx<'_>,
    body: &[TableRow],
    heights: &[f64],
    slices: &mut [(usize, usize)],
) {
    let Some((last_slice, rest)) = slices.split_last_mut() else {
        return;
    };
    let Some(prev_slice) = rest.last_mut() else {
        return;
    };
    let prev_start = prev_slice.0;
    let prev_end = prev_slice.1;
    let last_end = last_slice.1;

    let header_h = block_height(heights, 0, ctx.header_rows, ctx.gap);
    let footer_h = block_height(heights, ctx.footer_base, ctx.footer_rows, ctx.gap);

    let mut block_starts: Vec<usize> = Vec::new();
    let mut pos = prev_start;
    while pos < prev_end {
        block_starts.push(pos);
        pos += block_extent(body, pos, prev_end - pos);
    }

    while last_slice.1.saturating_sub(last_slice.0) < 2 && block_starts.len() >= 3 {
        let Some(&move_start) = block_starts.last() else {
            break;
        };
        let body_count = last_end.saturating_sub(move_start);
        let body_offset = ctx.body_idx_shift + move_start.saturating_sub(ctx.body_idx_origin);
        let body_h = block_height(heights, body_offset, body_count, ctx.gap);
        let header_gap = if ctx.header_rows > 0 && (body_count > 0 || ctx.footer_rows > 0) {
            ctx.gap
        } else {
            0.0
        };
        let footer_gap = if body_count > 0 && ctx.footer_rows > 0 {
            ctx.gap
        } else {
            0.0
        };
        if header_h + header_gap + body_h + footer_gap + footer_h > ctx.avail {
            break;
        }
        block_starts.pop();
        prev_slice.1 = move_start;
        last_slice.0 = move_start;
    }
}

/// Scalar inputs for [`greedy_take`]: the header-row offset into the candidate
/// layout, the inter-row gap, the member's available body height, and the source
/// table id / span used for the overflow advisory. Bundled into one `Copy` value
/// so the greedy walk stays under the argument-count lint without suppression.
/// Parsed value of `TableNode::footer_show`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FooterShow {
    Last,
    Every,
}

#[derive(Clone, Copy)]
pub(super) struct GreedyCtx<'a> {
    pub(super) header_rows: usize,
    pub(super) gap: f64,
    pub(super) avail: f64,
    pub(super) table_id: &'a str,
    pub(super) source_span: Option<zenith_core::Span>,
}

/// Greedily accumulate whole rowspan groups of `body` into a non-last member.
///
/// `row_natural` is the natural per-row height of the candidate layout
/// `header ++ body` (so body row `j` is at index `gc.header_rows + j`). Groups are
/// added while their height keeps `used <= gc.avail`. Termination + non-empty
/// guarantee: if not even the FIRST group fits, that group is taken anyway (so a
/// member never stalls the flow with a zero slice) and a `table.flow_overflow`
/// advisory is emitted. Returns the number of body rows taken (≥1 when body is
/// non-empty, capped at `body.len()`).
pub(super) fn greedy_take(
    body: &[TableRow],
    row_natural: &[f64],
    gc: GreedyCtx<'_>,
    used: &mut f64,
    diagnostics: &mut Vec<Diagnostic>,
) -> usize {
    let GreedyCtx {
        header_rows,
        gap,
        avail,
        table_id,
        source_span,
    } = gc;
    let mut taken = 0usize;
    while taken < body.len() {
        let remaining = body.len() - taken;
        let extent = block_extent(body, taken, remaining);
        // Height of this group within the candidate layout's natural rows.
        let group_h = block_height(row_natural, header_rows + taken, extent, gap);
        // The inter-row gap that would precede this group (if rows precede it).
        let lead_gap = if taken > 0 { gap } else { 0.0 };

        if *used + lead_gap + group_h <= avail || taken == 0 {
            // Fits — OR this is the first group and we MUST place ≥1 to advance.
            if taken == 0 && *used + lead_gap + group_h > avail {
                // First group does not fit even alone: place + clip, advise once.
                diagnostics.push(Diagnostic::advisory(
                    "table.flow_overflow",
                    format!(
                        "table flow '{table_id}': a rowspan group is taller than a \
                         continuation box; placed and clipped"
                    ),
                    source_span,
                    Some(table_id.to_owned()),
                ));
            }
            *used += lead_gap + group_h;
            taken += extent;
        } else {
            break;
        }
    }
    taken.min(body.len())
}
