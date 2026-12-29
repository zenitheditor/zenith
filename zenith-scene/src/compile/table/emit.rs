//! Table emission: the [`compile_table`] entry point plus the per-cell fill,
//! border, and clipped-content emission for both separate and collapse modes.

use std::collections::BTreeMap;

use zenith_core::RenderBudget;
use zenith_core::{
    Diagnostic, FontProvider, Node, PropertyValue, ResolvedToken, Style, TableColumn, TableNode,
    TableRow,
};
use zenith_layout::RustybuzzEngine;

use crate::ir::{Color, Paint, SceneCommand};

use super::super::ImageSizes;
use super::super::anchor::AnchorMap;
use super::super::backdrop::fill_backdrop;
use super::super::boxes::BoxRecorder;
use super::super::chain::ChainAssignments;
use super::super::field::FieldCtx;
use super::super::imports::ImportScopes;
use super::super::paint::resolve_property_color;
use super::super::table_flow::TableFlowAssignments;
use super::super::text::{MeasureEnv, empty_md_blocks, measure_text_wrapped_height};
use super::super::util::{resolve_geometry_px, resolve_property_dimension_px};
use super::super::{ComponentMap, NodeCtx, RenderCtx, compile_node, style_enum, style_h_align};

use super::collapse::{EdgeKey, EdgeStyle, accumulate_cell_edges, resolve_border_width};
use super::layout::{
    GridDims, TableLayout, cached_families, compute_table_layout_with_budget, header_styled_text,
};
use super::place::{CellRect, child_declared_box, place_cells};

/// The shared immutable borrow bundle threaded through table emission: the table
/// node itself plus every resolver/lookup the per-cell passes need. Every field
/// is a reference, so the struct is itself `Copy` and forwards without clones.
#[derive(Clone, Copy)]
pub(in crate::compile) struct TableEmitCtx<'a> {
    /// The table node being compiled (its properties drive fill/border/align).
    pub(in crate::compile) table: &'a TableNode,
    /// Resolved token table for dimension / color property resolution.
    pub(in crate::compile) resolved: &'a BTreeMap<String, ResolvedToken>,
    /// Style id → style lookup for the style cascade.
    pub(in crate::compile) style_map: &'a BTreeMap<&'a str, &'a Style>,
    /// Component definitions, for descendant `instance` expansion.
    pub(in crate::compile) components: &'a ComponentMap<'a>,
    /// In-memory imported document scopes, for descendant imported instances.
    pub(in crate::compile) imports: &'a ImportScopes<'a>,
    /// Font provider used to shape and measure text descendants.
    pub(in crate::compile) fonts: &'a dyn FontProvider,
    /// Shaping engine used to shape and measure text descendants.
    pub(in crate::compile) engine: &'a RustybuzzEngine<'a>,
    /// Text-chain assignments cascaded into text descendants.
    pub(in crate::compile) chains: &'a ChainAssignments,
    /// Table-flow assignments cascaded into table descendants.
    pub(in crate::compile) flows: &'a TableFlowAssignments,
    /// Anchor map for `anchor`/`anchor_zone` derived placement.
    pub(in crate::compile) anchors: &'a AnchorMap,
    /// Per-page field context (page index, live area, footnote markers, …).
    pub(in crate::compile) field_ctx: &'a FieldCtx<'a>,
    /// Intrinsic pixel size of each image / SVG asset, for auto-layout.
    pub(in crate::compile) image_sizes: &'a ImageSizes,
    /// Where cell children record their final boxes, when set.
    pub(in crate::compile) boxes: Option<&'a BoxRecorder>,
    /// The backdrop the table draws over (see [`super::super::backdrop`]).
    pub(in crate::compile) backdrop: Color,
    /// Cooperative time/memory budget for this render.
    pub(in crate::compile) budget: &'a RenderBudget<'a>,
}

impl<'a> TableEmitCtx<'a> {
    /// The shared shaping environment for the per-cell / per-text measurers.
    fn measure_env(&self) -> MeasureEnv<'a> {
        MeasureEnv {
            resolved: self.resolved,
            style_map: self.style_map,
            fonts: self.fonts,
            engine: self.engine,
        }
    }

    /// The shared immutable node-compile context for descendant `compile_node`
    /// calls (cell children). Carries the same borrows as this struct minus the
    /// table node itself.
    fn node_ctx(&self) -> NodeCtx<'a> {
        NodeCtx {
            resolved: self.resolved,
            style_map: self.style_map,
            components: self.components,
            imports: self.imports,
            fonts: self.fonts,
            engine: self.engine,
            chains: self.chains,
            flows: self.flows,
            anchors: self.anchors,
            field_ctx: self.field_ctx,
            // Table-cell markdown block layout is out of scope for this unit; a
            // cell's markdown text node keeps the inline path (no regression).
            md_blocks: empty_md_blocks(),
            page_block_styles: &[],
            doc_block_styles: &[],
            image_sizes: self.image_sizes,
            boxes: self.boxes,
            backdrop: self.backdrop,
            emit_node_groups: false,
            page_motion: None,
            motion_states: None,
            budget: self.budget,
        }
    }
}

/// Per-cell scalar emission inputs: cell-padding inset, the cascaded opacity, and
/// whether this placed cell is a header (for fill/style precedence). Bundled into
/// one `Copy` value so the per-cell emitters stay under the argument-count lint.
#[derive(Clone, Copy)]
struct CellEmit {
    pad: f64,
    opacity: f64,
    is_header: bool,
    is_zebra: bool,
    suppress_cell_borders: bool,
}

pub(in crate::compile) fn compile_table(
    cx: TableEmitCtx,
    commands: &mut Vec<SceneCommand>,
    diagnostics: &mut Vec<Diagnostic>,
    ctx: RenderCtx,
) {
    let table = cx.table;

    // Entire subtree excluded when visible=false (no commands emitted).
    if table.visible == Some(false) {
        return;
    }

    // Multi-page flow: if this table id was assigned a slice by the document-wide
    // pre-pass, render that slice's rows + columns (the member box's own geometry,
    // gap, padding, border, fill, header styling still apply). A table NOT in the
    // map (the common case) uses its own rows/columns — byte-identical to before.
    let flow = cx.flows.get(&table.id);
    let rows: &[TableRow] = flow.map(|a| a.rows.as_slice()).unwrap_or(&table.rows);
    let columns: &[TableColumn] = flow.map(|a| a.columns.as_slice()).unwrap_or(&table.columns);

    // ── Resolve table geometry ───────────────────────────────────────────
    let (Some(x_dim), Some(y_dim), Some(w_dim), Some(h_dim)) =
        (&table.x, &table.y, &table.w, &table.h)
    else {
        diagnostics.push(Diagnostic::advisory(
            "scene.missing_geometry",
            format!(
                "table '{}' is missing one or more geometry properties (x, y, w, h); skipped",
                table.id
            ),
            table.source_span,
            Some(table.id.clone()),
        ));
        return;
    };
    let (Some(table_x), Some(table_y), Some(table_w), Some(table_h)) = (
        resolve_geometry_px(Some(x_dim), cx.resolved),
        resolve_geometry_px(Some(y_dim), cx.resolved),
        resolve_geometry_px(Some(w_dim), cx.resolved),
        resolve_geometry_px(Some(h_dim), cx.resolved),
    ) else {
        diagnostics.push(Diagnostic::advisory(
            "scene.missing_geometry",
            format!(
                "table '{}' has an unresolvable geometry unit (x, y, w, h); skipped",
                table.id
            ),
            table.source_span,
            Some(table.id.clone()),
        ));
        return;
    };

    // Absolute page origin (cascade translation applied).
    let origin_x = ctx.dx + table_x;
    let origin_y = ctx.dy + table_y;

    // ── Resolve gap + cell padding (token or literal), default 0 ─────────
    let gap = resolve_property_dimension_px(table.gap.as_ref(), cx.resolved, 0.0).max(0.0);
    let pad = resolve_property_dimension_px(table.cell_padding.as_ref(), cx.resolved, 0.0).max(0.0);

    // Opacity cascade.
    let opacity = (table.opacity.unwrap_or(1.0).clamp(0.0, 1.0)) * ctx.opacity;

    // ── Grid dimensions ──────────────────────────────────────────────────
    let col_count = columns.len().max(1);
    let row_count = rows.len();
    if row_count == 0 {
        // No rows → nothing to draw (the table box itself has no fill in v0). A
        // flow continuation member with an empty assigned slice also lands here.
        return;
    }

    // ── Cell placement (shared occupancy walk) ───────────────────────────
    // Computed ONCE here and reused by the layout pass and the emit pass so a
    // cell occupies byte-identical slots throughout.
    let placed = place_cells(rows, col_count, row_count);

    // Shared shaping environment for the per-cell measurers.
    let env = cx.measure_env();

    // First `header_rows` rows are header rows (clamped to the row count); their
    // text is measured AND rendered with `header_style`, so both agree.
    // Flow continuation members with `repeat_header == Some(false)` carry 0
    // header rows in their assigned slice.
    let header_rows = flow
        .map_or_else(
            || table.header_rows.unwrap_or(0) as usize,
            |a| a.header_rows,
        )
        .min(row_count);

    // ── Column widths + row heights (shared sizing math) ─────────────────
    // The SINGLE sizing implementation, also used by the multi-page flow
    // pre-pass for its fit decisions (see `compute_table_layout`).
    let TableLayout {
        col_widths,
        row_heights,
        row_natural: _,
    } = match flow
        .filter(|a| a.layout_dims == (table_w, table_h, gap, pad))
        .and_then(|a| a.precomputed_layout.as_ref())
    {
        Some(cached) => cached.clone(),
        None => compute_table_layout_with_budget(
            columns,
            &placed,
            GridDims {
                col_count,
                row_count,
                gap,
                pad,
                table_w,
                table_h,
            },
            env,
            (diagnostics, cx.budget),
            header_rows,
            table.header_style.as_deref(),
        ),
    };

    // Left edge of each column (content-box left = origin + pad).
    let mut col_left: Vec<f64> = Vec::with_capacity(col_count);
    let mut cursor = origin_x + pad;
    for w in &col_widths {
        col_left.push(cursor);
        cursor += w + gap;
    }

    let mut row_top: Vec<f64> = Vec::with_capacity(row_count);
    let mut rcursor = origin_y + pad;
    for h in &row_heights {
        row_top.push(rcursor);
        rcursor += h + gap;
    }

    // ── Cell emission (reusing the shared placement walk) ────────────────
    // When border-collapse="collapse" we accumulate all border edges into a
    // BTreeMap (deterministic, float-safe key) and emit them in a single pass
    // after the cell loop. Any other value (including None/"separate"/unknown)
    // uses the default per-cell four-StrokeLine emission unchanged.
    let border_style = table.border_style.as_deref().unwrap_or("grid");
    let horizontal_only = border_style == "horizontal";
    let no_borders = border_style == "none";
    let suppress_cell_borders = horizontal_only || no_borders;
    let collapse_mode =
        !suppress_cell_borders && matches!(table.border_collapse.as_deref(), Some("collapse"));
    let radius = resolve_property_dimension_px(table.radius.as_ref(), cx.resolved, 0.0).max(0.0);

    let total_w: f64 =
        col_widths.iter().sum::<f64>() + gap * (col_count.saturating_sub(1)) as f64 + 2.0 * pad;
    let total_h: f64 =
        row_heights.iter().sum::<f64>() + gap * (row_count.saturating_sub(1)) as f64 + 2.0 * pad;
    let cells_x = origin_x + pad;
    let cells_y = origin_y + pad;
    let cells_w = (total_w - 2.0 * pad).max(0.0);
    let cells_h = (total_h - 2.0 * pad).max(0.0);
    if radius > 0.0 {
        commands.push(SceneCommand::PushClipRoundedRect {
            x: cells_x,
            y: cells_y,
            w: cells_w,
            h: cells_h,
            radius,
        });
    }

    // Accumulator for collapse mode: EdgeKey → EdgeStyle.
    // Populated during the cell loop below; empty (and unused) in separate mode.
    let mut edge_acc: BTreeMap<EdgeKey, EdgeStyle> = BTreeMap::new();
    // Per-row command ranges for single-row cells, used to align mixed-script
    // labels and amounts on one common first baseline (no-op when equal).
    let mut row_cell_runs: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
    // Per-column command ranges for cells requesting `align="decimal"` / `h-align="decimal"`.
    // Carries the optional exact `integer_end` byte offset from `TextSpan` (populated
    // by `zenith_intl::money::format_money_parts`) plus the span text so decimal
    // alignment never guesses whether '.' / ',' is thousands or fractional.
    type DecimalCellEntry<'s> = (usize, usize, f64, f64, Option<(&'s str, usize)>);
    let mut col_decimal_runs: BTreeMap<usize, Vec<DecimalCellEntry<'_>>> = BTreeMap::new();

    // (A placed cell is a header when its starting row index < `header_rows`,
    // computed above. When header_rows is 0/absent, no cell is a header and the
    // output is byte-identical to the pre-header-styling code path.)
    for pc in &placed {
        // Cell rect: from column `pc.col` left to the right edge of the last
        // spanned column (including interior gaps); similarly for rows.
        let raw_left = col_left.get(pc.col).copied().unwrap_or(origin_x + pad);
        let mut span_w = 0.0;
        for c in pc.col..pc.col + pc.cs {
            span_w += col_widths.get(c).copied().unwrap_or(0.0);
        }
        span_w += gap * (pc.cs.saturating_sub(1)) as f64;
        // Mirror columns horizontally in RTL documents so column 0 sits right.
        let left = if ctx.direction == zenith_core::TextDirection::Rtl {
            cells_x + cells_w - ((raw_left - cells_x) + span_w)
        } else {
            raw_left
        };

        let top = row_top.get(pc.row).copied().unwrap_or(origin_y + pad);
        let mut span_h = 0.0;
        for dr in 0..pc.rs {
            span_h += row_heights.get(pc.row + dr).copied().unwrap_or(0.0);
        }
        span_h += gap * (pc.rs.saturating_sub(1)) as f64;

        let rect = CellRect {
            x: left,
            y: top,
            w: span_w.max(0.0),
            h: span_h.max(0.0),
        };

        let is_header = pc.row < header_rows;
        let is_zebra = !is_header && (pc.row - header_rows) % 2 == 1;
        let cell_emit = CellEmit {
            pad,
            opacity,
            is_header,
            is_zebra,
            suppress_cell_borders,
        };

        let mut row_field_ctx = *cx.field_ctx;
        row_field_ctx.group_index = rows
            .get(pc.row)
            .and_then(|r| r.group_source.as_ref())
            .filter(|g| {
                matches!(
                    g.kind,
                    zenith_core::GroupRowKind::Header | zenith_core::GroupRowKind::Footer
                )
            })
            .map(|g| g.group_index);
        let row_cx = TableEmitCtx {
            field_ctx: &row_field_ctx,
            ..cx
        };
        let cmd_start = commands.len();
        if collapse_mode {
            // Accumulate this cell's four edges into the dedup map; fill and
            // content are still emitted immediately via emit_cell_no_border.
            emit_cell_no_border(
                pc.cell,
                &rect,
                cell_emit,
                row_cx,
                commands,
                diagnostics,
                ctx,
            );
            accumulate_cell_edges(
                table,
                pc.cell,
                &rect,
                opacity,
                cx.resolved,
                diagnostics,
                &mut edge_acc,
            );
        } else {
            emit_cell(
                pc.cell,
                &rect,
                cell_emit,
                row_cx,
                commands,
                diagnostics,
                ctx,
            );
        }
        let cmd_end = commands.len();
        if pc.rs == 1 {
            row_cell_runs
                .entry(pc.row)
                .or_default()
                .push((cmd_start, cmd_end));
        }
        let is_decimal = pc.cell.h_align.as_deref() == Some("decimal")
            || pc
                .cell
                .children
                .iter()
                .any(|ch| matches!(ch, Node::Text(t) if t.align.as_deref() == Some("decimal")));
        if is_decimal && pc.cs == 1 {
            let span_anchor = pc.cell.children.iter().find_map(|ch| {
                if let Node::Text(t) = ch {
                    t.spans
                        .iter()
                        .find_map(|s| s.integer_end.map(|ie| (s.text.as_str(), ie)))
                } else {
                    None
                }
            });
            col_decimal_runs.entry(pc.col).or_default().push((
                cmd_start,
                cmd_end,
                rect.x + pad,
                rect.x + rect.w - pad,
                span_anchor,
            ));
        }
    }

    // Align mixed-script cells in the same row to one common first baseline.
    for cells in row_cell_runs.values() {
        if cells.len() < 2 {
            continue;
        }
        let mut cell_first_y: Vec<(usize, usize, f64)> = Vec::new();
        let mut max_y = f64::NEG_INFINITY;
        for &(start, end) in cells {
            let first_y = commands.get(start..end).and_then(|slice| {
                slice.iter().find_map(|c| match c {
                    SceneCommand::DrawGlyphRun { y, .. } => Some(*y),
                    _ => None,
                })
            });
            if let Some(y) = first_y {
                if y > max_y {
                    max_y = y;
                }
                cell_first_y.push((start, end, y));
            }
        }
        for (start, end, first_y) in cell_first_y {
            let delta = max_y - first_y;
            if delta > 0.01
                && let Some(slice) = commands.get_mut(start..end)
            {
                for cmd in slice {
                    if let SceneCommand::DrawGlyphRun { y, .. } = cmd {
                        *y += delta;
                    }
                }
            }
        }
    }

    // Align decimal-marked columns using the exact `TextSpan::integer_end` byte
    // offset provided by `zenith_intl::money::format_money_parts` and the exact
    // shaper advance (`rustybuzz`). Zero glyph-text guessing, zero estimated
    // character widths. Scoped to single-column cells (`pc.cs == 1`) with at
    // least two decimal-aligned rows in the column.
    for cells in col_decimal_runs.values() {
        if cells.len() < 2 {
            continue;
        }
        use zenith_core::FontStyle;
        use zenith_layout::{ShapeRequest, TextDirection as LayoutDir, TextLayoutEngine};
        let mut anchors: Vec<(usize, usize, f64)> = Vec::new();
        let mut max_left_before_anchor = 0.0f64;
        let mut max_right_after_anchor = 0.0f64;
        let mut col_left = f64::INFINITY;
        let mut col_right = 0.0f64;
        for &(start, end, cleft, cright, span_anchor) in cells {
            col_left = cleft;
            col_right = cright;
            let Some(slice) = commands.get(start..end) else {
                continue;
            };
            let Some((run_x, font_id, font_size)) = slice.iter().find_map(|c| {
                if let SceneCommand::DrawGlyphRun {
                    x,
                    font_id,
                    font_size,
                    ..
                } = c
                {
                    Some((*x, font_id.as_str(), *font_size))
                } else {
                    None
                }
            }) else {
                continue;
            };
            let Some((full_text, int_end)) = span_anchor else {
                // Plain text without formatter metadata: never guess separator.
                continue;
            };
            let int_end = int_end.min(full_text.len());
            let prefix = full_text.get(..int_end).unwrap_or(full_text);
            let family = if font_id.contains("mono") {
                "Noto Sans Mono"
            } else if font_id.contains("serif") {
                "Noto Serif"
            } else {
                "Noto Sans"
            };
            let weight: u16 = if font_id.contains("-700-") { 700 } else { 400 };
            let fams = [family.to_owned()];
            let layout_dir = match ctx.direction {
                zenith_core::TextDirection::Ltr | zenith_core::TextDirection::Auto => {
                    LayoutDir::Ltr
                }
                zenith_core::TextDirection::Rtl => LayoutDir::Rtl,
            };
            let req = ShapeRequest {
                text: full_text,
                families: &fams,
                weight,
                style: FontStyle::Normal,
                font_size,
                direction: layout_dir,
                features: &[],
                kerning_pairs: &[],
                letter_spacing_px: 0.0,
            };
            let Ok(shaped) = cx.engine.shape_with_fallback(&req, cx.fonts) else {
                continue;
            };
            let total_adv: f64 = shaped.runs.iter().map(|r| f64::from(r.advance_width)).sum();
            let mut anchor_adv = if layout_dir == LayoutDir::Rtl {
                let suffix = full_text.get(int_end..).unwrap_or("");
                let sreq = ShapeRequest {
                    text: suffix,
                    families: &fams,
                    weight,
                    style: FontStyle::Normal,
                    font_size,
                    direction: LayoutDir::Ltr,
                    features: &[],
                    kerning_pairs: &[],
                    letter_spacing_px: 0.0,
                };
                let _ = sreq;
                let mut found: Option<f64> = None;
                let mut pen = 0.0f64;
                // Find the glyph matching the start of `suffix` inside the full RTL shape.
                let target_prefix = full_text.get(int_end..).unwrap_or("");
                for run in &shaped.runs {
                    for g in &run.glyphs {
                        if !target_prefix.is_empty()
                            && !g.text.is_empty()
                            && target_prefix.starts_with(g.text.as_str())
                        {
                            found = Some(pen + f64::from(g.x));
                        }
                    }
                    pen += f64::from(run.advance_width);
                }
                found.unwrap_or(total_adv)
            } else {
                let preq = ShapeRequest {
                    text: prefix,
                    families: &fams,
                    weight,
                    style: FontStyle::Normal,
                    font_size,
                    direction: layout_dir,
                    features: &[],
                    kerning_pairs: &[],
                    letter_spacing_px: 0.0,
                };
                cx.engine
                    .shape_with_fallback(&preq, cx.fonts)
                    .ok()
                    .map(|res| res.runs.iter().map(|r| f64::from(r.advance_width)).sum())
                    .unwrap_or(total_adv)
            };
            if anchor_adv < 0.0 {
                anchor_adv = 0.0;
            }
            let ax = run_x + anchor_adv;
            let before = anchor_adv.max(0.0);
            let after = (total_adv - anchor_adv).max(0.0);
            if before > max_left_before_anchor {
                max_left_before_anchor = before;
            }
            if after > max_right_after_anchor {
                max_right_after_anchor = after;
            }
            anchors.push((start, end, ax));
        }
        if anchors.len() < 2 {
            continue;
        }
        // Place the widest amount flush at the outer end edge:
        // LTR -> right edge (`col_right`), RTL -> left edge (`col_left`).
        let target_anchor = if ctx.direction == zenith_core::TextDirection::Rtl {
            col_left + max_left_before_anchor
        } else {
            col_right - max_right_after_anchor
        };
        for (start, end, ax) in anchors {
            let delta_x = target_anchor - ax;
            if delta_x.abs() > 0.01
                && let Some(slice) = commands.get_mut(start..end)
            {
                for cmd in slice {
                    if let SceneCommand::DrawGlyphRun { x, .. } = cmd {
                        *x += delta_x;
                    }
                }
            }
        }
    }

    // Collapse mode: emit every unique edge exactly once, in BTreeMap order
    // (deterministic: sorted by quantized endpoint coordinates).
    for edge in edge_acc.values() {
        commands.push(SceneCommand::StrokeLine {
            x1: edge.x1,
            y1: edge.y1,
            x2: edge.x2,
            y2: edge.y2,
            color: edge.color,
            stroke_width: edge.stroke_width,
            stroke_dash: None,
            stroke_gap: None,
            stroke_linecap: None,
        });
    }

    if horizontal_only
        && let Some(prop) = table.border.as_ref()
        && let Some(mut color) = resolve_property_color(prop, cx.resolved, diagnostics, &table.id)
    {
        color.a = (color.a as f64 * opacity).round() as u8;
        let bw = resolve_border_width(table.border_width.as_ref(), cx.resolved, 1.0).max(0.0);
        if bw > 0.0 {
            let x1 = cells_x;
            let x2 = cells_x + cells_w;
            for r in 0..row_count.saturating_sub(1) {
                let y = row_top[r] + row_heights[r] + gap / 2.0;
                commands.push(SceneCommand::StrokeLine {
                    x1,
                    y1: y,
                    x2,
                    y2: y,
                    color,
                    stroke_width: bw,
                    stroke_dash: None,
                    stroke_gap: None,
                    stroke_linecap: None,
                });
            }
        }
    }

    if radius > 0.0 {
        commands.push(SceneCommand::PopClip);
    }
}

/// Emit one cell in collapse mode: background fill and clipped content only
/// (border edges are accumulated separately by [`accumulate_cell_edges`]).
fn emit_cell_no_border(
    cell: &zenith_core::TableCell,
    rect: &CellRect,
    cell_emit: CellEmit,
    cx: TableEmitCtx,
    commands: &mut Vec<SceneCommand>,
    diagnostics: &mut Vec<Diagnostic>,
    ctx: RenderCtx,
) {
    emit_cell_fill(cell, rect, cell_emit, cx, commands, diagnostics);
    emit_cell_children(cell, rect, cell_emit, cx, commands, diagnostics, ctx);
}

/// Emit one cell: background fill, separate border, and clipped/aligned content.
fn emit_cell(
    cell: &zenith_core::TableCell,
    rect: &CellRect,
    cell_emit: CellEmit,
    cx: TableEmitCtx,
    commands: &mut Vec<SceneCommand>,
    diagnostics: &mut Vec<Diagnostic>,
    ctx: RenderCtx,
) {
    emit_cell_fill(cell, rect, cell_emit, cx, commands, diagnostics);

    if cell_emit.suppress_cell_borders {
        emit_cell_children(cell, rect, cell_emit, cx, commands, diagnostics, ctx);
        return;
    }

    let table = cx.table;
    // ── Separate border: each cell draws its own four edges independently ─
    let border_prop: Option<&PropertyValue> = cell.border.as_ref().or(table.border.as_ref());
    if let Some(prop) = border_prop
        && let Some(mut color) = resolve_property_color(prop, cx.resolved, diagnostics, &table.id)
    {
        color.a = (color.a as f64 * cell_emit.opacity).round() as u8;
        // Width: cell.border-width else table.border-width else 1px.
        let bw = resolve_border_width(
            cell.border_width.as_ref().or(table.border_width.as_ref()),
            cx.resolved,
            1.0,
        )
        .max(0.0);
        if bw > 0.0 {
            let x0 = rect.x;
            let y0 = rect.y;
            let x1 = rect.x + rect.w;
            let y1 = rect.y + rect.h;
            // Four edges as independent stroke lines (centered stroke).
            for (ax, ay, bx, by) in [
                (x0, y0, x1, y0), // top
                (x0, y1, x1, y1), // bottom
                (x0, y0, x0, y1), // left
                (x1, y0, x1, y1), // right
            ] {
                commands.push(SceneCommand::StrokeLine {
                    x1: ax,
                    y1: ay,
                    x2: bx,
                    y2: by,
                    color,
                    stroke_width: bw,
                    stroke_dash: None,
                    stroke_gap: None,
                    stroke_linecap: None,
                });
            }
        }
    }

    emit_cell_children(cell, rect, cell_emit, cx, commands, diagnostics, ctx);
}

/// Emit a cell's optional background fill.
///
/// Precedence: cell.fill > header_fill (header only) > table.fill. When the cell
/// is not a header, the default falls back to table.fill directly — byte-identical
/// to the pre-header code path.
fn emit_cell_fill(
    cell: &zenith_core::TableCell,
    rect: &CellRect,
    cell_emit: CellEmit,
    cx: TableEmitCtx,
    commands: &mut Vec<SceneCommand>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let table = cx.table;
    if let Some(prop) = cell_fill_prop(cell, table, cell_emit.is_header, cell_emit.is_zebra)
        && let Some(mut color) = resolve_property_color(prop, cx.resolved, diagnostics, &table.id)
    {
        color.a = (color.a as f64 * cell_emit.opacity).round() as u8;
        commands.push(SceneCommand::FillRect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            paint: Paint::solid(color),
        });
    }
}

/// The fill a cell paints: cell.fill > header_fill (header only) > zebra_fill (odd body row) > table.fill.
fn cell_fill_prop<'t>(
    cell: &'t zenith_core::TableCell,
    table: &'t TableNode,
    is_header: bool,
    is_zebra: bool,
) -> Option<&'t PropertyValue> {
    cell.fill.as_ref().or_else(|| {
        if is_header {
            table.header_fill.as_ref().or(table.fill.as_ref())
        } else if is_zebra {
            table.zebra_fill.as_ref().or(table.fill.as_ref())
        } else {
            table.fill.as_ref()
        }
    })
}

/// Compile a cell's direct children into the cell content box, clipped to it.
///
/// The CELL provides each child's geometry: the content box is the cell rect
/// inset by `pad`. A `Node::Text` child gets auto-box behavior — it wraps to the
/// content width (unless the author set `w`), is aligned horizontally by the
/// cell/table `h-align` (via the text's own `align`), and is offset vertically by
/// the cell/table `v-align` against its measured wrapped height. Author-specified
/// `w`/`x`/`y`/`align` always win, so explicitly-sized cell text is byte-identical
/// to before. Any non-text child keeps the prior declared-box align-slack layout.
fn emit_cell_children(
    cell: &zenith_core::TableCell,
    rect: &CellRect,
    cell_emit: CellEmit,
    cx: TableEmitCtx,
    commands: &mut Vec<SceneCommand>,
    diagnostics: &mut Vec<Diagnostic>,
    ctx: RenderCtx,
) {
    let table = cx.table;
    let node_cx = NodeCtx {
        backdrop: fill_backdrop(
            cell_fill_prop(cell, table, cell_emit.is_header, cell_emit.is_zebra),
            cell_emit.opacity,
            cx.backdrop,
            cx.resolved,
        ),
        ..cx.node_ctx()
    };
    let pad = cell_emit.pad;
    let opacity = cell_emit.opacity;
    let is_header = cell_emit.is_header;

    // ── Content box (cell padding inset) ─────────────────────────────────
    let content_x = rect.x + pad;
    let content_y = rect.y + pad;
    let content_w = (rect.w - 2.0 * pad).max(0.0);
    let content_h = (rect.h - 2.0 * pad).max(0.0);

    // Alignment offsets (cell override else table default). Horizontal shifts
    // the child column within the content width; vertical within its height.
    let h_align = cell
        .h_align
        .as_deref()
        .or(table.h_align.as_deref())
        .or_else(|| style_h_align(&table.style, cx.style_map))
        .unwrap_or("start");
    let v_align = cell
        .v_align
        .as_deref()
        .or(table.v_align.as_deref())
        .or_else(|| style_enum(&table.style, cx.style_map, "v-align").map(String::as_str))
        .unwrap_or("top");

    // Clip cell content to the content box, then compile each child with a
    // RenderCtx translated to the content-box origin (plus the alignment
    // offset) so authored coordinate (0,0) lands at the cell's content corner.
    commands.push(SceneCommand::PushClip {
        x: content_x,
        y: content_y,
        w: content_w,
        h: content_h,
    });

    // Shared shaping environment for the per-text measure pass.
    let env = cx.measure_env();
    let mut family_cache: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for child in &cell.children {
        if let Node::Text(t) = child {
            // ── Text: the CELL provides the box (auto-wrap + h/v align) ──
            // Effective wrap width: author `w` else the content width.
            let wrap_w = child_declared_box(child, cx.resolved)
                .0
                .unwrap_or(content_w);
            // Effective text align: author `align`, else the text style's
            // `align`, else the cell/table h-align mapped to a text align value.
            let h_align_text = match h_align {
                "center" => "center",
                "end" => "end",
                "left" => "left",
                "right" => "right",
                _ => "start",
            };
            // Build the effective styled text (header-style injection via the
            // shared helper so measurement and rendering always agree).
            let eff_hs = if is_header {
                table.header_style.as_deref()
            } else {
                None
            };
            let styled = header_styled_text(t, eff_hs);
            // The text's own style `align` beats the cell/table default.
            let eff_align: &str = t
                .align
                .as_ref()
                .or_else(|| style_enum(&styled.style, cx.style_map, "align"))
                .map_or(h_align_text, String::as_str);

            // Measure wrapped natural height only when vertical alignment uses it;
            // `compile_node` below shapes and emits the text node either way.
            let v_offset = if matches!(v_align, "middle" | "bottom") {
                let families = cached_families(
                    &styled,
                    cx.resolved,
                    cx.style_map,
                    cx.fonts,
                    &mut family_cache,
                );
                let nat_h =
                    measure_text_wrapped_height(&styled, wrap_w, families, env, diagnostics)
                        .unwrap_or(0.0);
                if v_align == "middle" {
                    ((content_h - nat_h) / 2.0).max(0.0)
                } else {
                    (content_h - nat_h).max(0.0)
                }
            } else {
                0.0
            };

            // Override unset geometry/align fields. Author-set w/x/y/align/style
            // are always preserved (header_styled_text never overwrites style when
            // the author already set one).
            let mut cloned = styled.into_owned();
            if cloned.w.is_none() {
                cloned.w = Some(super::super::util::px_prop(wrap_w));
            }
            if cloned.x.is_none() {
                cloned.x = Some(super::super::util::px_prop(0.0));
            }
            if cloned.y.is_none() {
                cloned.y = Some(super::super::util::px_prop(0.0));
            }
            if cloned.align.is_none() {
                cloned.align = Some(eff_align.to_string());
            }
            let effective_child = zenith_core::Node::Text(Box::new(cloned));

            // Horizontal placement is handled by the text's own align, so the
            // ctx carries only the content origin plus the vertical offset.
            let child_ctx = RenderCtx {
                opacity,
                dx: content_x,
                dy: content_y + v_offset,
                baseline_grid: ctx.baseline_grid,
                page_origin: ctx.page_origin,
                motion_shift: ctx.motion_shift,
                direction: ctx.direction,
            };
            let cell_cmd_start = commands.len();
            let _ = compile_node(
                &effective_child,
                node_cx,
                commands,
                diagnostics,
                &mut Vec::new(),
                child_ctx,
            );
            // Warn (error in delivery) when any line's real glyph outline ink
            // (from `ttf_parser::Face::glyph_bounding_box` via
            // `engine.glyph_ink_box`) leaves the clipped cell box OR when two
            // wrapped lines' real ink intervals overlap vertically inside it.
            // Zero script tables, zero letter lists, zero em heuristics.
            use zenith_layout::TextLayoutEngine;
            let mut max_clip_needed: Option<f64> = None;
            let mut line_ink: BTreeMap<i64, (f64, f64)> = BTreeMap::new();
            for cmd in commands.get(cell_cmd_start..).unwrap_or(&[]) {
                if let SceneCommand::DrawGlyphRun {
                    y,
                    font_id,
                    font_size,
                    glyphs,
                    ..
                } = cmd
                {
                    let mut run_top = f64::INFINITY;
                    let mut run_bot = f64::NEG_INFINITY;
                    for g in glyphs {
                        if let Some(b) = cx
                            .engine
                            .glyph_ink_box(font_id, g.glyph_id, *font_size, cx.fonts)
                        {
                            let gt = *y + f64::from(g.dy) + f64::from(b.y_min);
                            let gb = *y + f64::from(g.dy) + f64::from(b.y_max);
                            if gt < run_top {
                                run_top = gt;
                            }
                            if gb > run_bot {
                                run_bot = gb;
                            }
                        }
                    }
                    if run_top.is_finite() && run_bot.is_finite() {
                        if run_top < content_y - 0.5 || run_bot > content_y + content_h + 0.5 {
                            let needed = run_bot - run_top;
                            max_clip_needed =
                                Some(max_clip_needed.map_or(needed, |prev| prev.max(needed)));
                        }
                        let key = (*y * 2.0).round() as i64;
                        line_ink
                            .entry(key)
                            .and_modify(|(t_acc, b_acc)| {
                                *t_acc = (*t_acc).min(run_top);
                                *b_acc = (*b_acc).max(run_bot);
                            })
                            .or_insert((run_top, run_bot));
                    }
                }
            }
            let intervals: Vec<(f64, f64)> = line_ink.into_values().collect();
            let lines_overlap = intervals.windows(2).any(|w| w[0].1 > w[1].0 + 0.5);
            if let Some(needed) = max_clip_needed {
                diagnostics.push(Diagnostic::warning(
                    "text.line_height_clips_glyphs",
                    format!(
                        "text '{}': glyphs need ~{needed:.1}px vertical ink height but clipped cell provides {content_h:.1}px (increase line-height or row height)",
                        t.id
                    ),
                    t.source_span,
                    Some(t.id.clone()),
                ));
            } else if lines_overlap {
                diagnostics.push(Diagnostic::warning(
                    "text.line_height_clips_glyphs",
                    format!(
                        "text '{}': wrapped lines' glyph ink overlaps vertically inside cell (increase line-height)",
                        t.id
                    ),
                    t.source_span,
                    Some(t.id.clone()),
                ));
            }
            continue;
        }

        // ── Non-text: declared-box align-slack into the content box ──────
        let (cw, ch) = child_declared_box(child, cx.resolved);
        let dx_align = match h_align {
            "center" => ((content_w - cw.unwrap_or(content_w)) / 2.0).max(0.0),
            "end" => (content_w - cw.unwrap_or(content_w)).max(0.0),
            _ => 0.0,
        };
        let dy_align = match v_align {
            "middle" => ((content_h - ch.unwrap_or(content_h)) / 2.0).max(0.0),
            "bottom" => (content_h - ch.unwrap_or(content_h)).max(0.0),
            _ => 0.0,
        };
        let child_ctx = RenderCtx {
            opacity,
            dx: content_x + dx_align,
            dy: content_y + dy_align,
            baseline_grid: ctx.baseline_grid,
            page_origin: ctx.page_origin,
            motion_shift: ctx.motion_shift,
            direction: ctx.direction,
        };
        let _ = compile_node(
            child,
            node_cx,
            commands,
            diagnostics,
            &mut Vec::new(),
            child_ctx,
        );
    }

    commands.push(SceneCommand::PopClip);
}
