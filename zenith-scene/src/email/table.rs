//! HTML table emission for `TableNode` in email compilation.

use std::fmt::Write as _;

use zenith_core::{TableNode, TableRow, dim_to_px};

use super::html::{CompileCtx, render_node};
use super::style::{format_num, resolve_h_align, resolve_v_align};

#[derive(Clone, Copy)]
struct TableRowStyle<'a> {
    opacity: f64,
    cell_pad: f64,
    table_fill: Option<&'a str>,
    header_fill: Option<&'a str>,
    zebra_fill: Option<&'a str>,
    table_border: Option<&'a str>,
    table_bw: f64,
    border_style: &'a str,
}

pub(super) fn render_table(
    cx: &mut CompileCtx<'_>,
    table: &TableNode,
    parent_opacity: f64,
) -> String {
    let opacity = parent_opacity * table.opacity.unwrap_or(1.0);
    let style_ref = table.style.as_deref();
    let cell_pad = cx
        .dim(table.cell_padding.as_ref(), style_ref, "padding")
        .unwrap_or(8.0)
        .max(0.0);
    let gap = cx
        .dim(table.gap.as_ref(), style_ref, "gap")
        .unwrap_or(0.0)
        .max(0.0);
    let table_fill = cx.color(table.fill.as_ref(), style_ref, "fill", opacity);
    let header_fill = cx.color(table.header_fill.as_ref(), None, "header-fill", opacity);
    let zebra_fill = cx.color(table.zebra_fill.as_ref(), None, "zebra-fill", opacity);
    let table_border = cx.color(table.border.as_ref(), style_ref, "stroke", opacity);
    let table_bw = cx
        .dim(table.border_width.as_ref(), style_ref, "stroke-width")
        .unwrap_or(1.0)
        .max(0.0);
    let border_style = table.border_style.as_deref().unwrap_or("grid");
    let collapse = table.border_collapse.as_deref().unwrap_or("collapse");
    let table_w = cx.dim(table.w.as_ref(), style_ref, "w");
    let header_rows = table.header_rows.unwrap_or(0) as usize;

    let mut out = String::new();
    let collapse_css = if collapse == "separate" {
        format!(
            "border-collapse:separate;border-spacing:{}px;",
            format_num(gap)
        )
    } else {
        "border-collapse:collapse;".to_owned()
    };
    let width_attr = table_w
        .filter(|w| *w > 0.0)
        .map(format_num)
        .unwrap_or_else(|| "100%".to_owned());
    let width_css = table_w
        .filter(|w| *w > 0.0)
        .map(|w| format!("width:{}px;max-width:100%;", format_num(w)))
        .unwrap_or_else(|| "width:100%;".to_owned());

    let _ = write!(
        out,
        "<table cellpadding=\"0\" cellspacing=\"{}\" border=\"0\" width=\"{width_attr}\" style=\"{width_css}{collapse_css}\">",
        if collapse == "separate" {
            format_num(gap)
        } else {
            "0".to_owned()
        }
    );

    if !table.columns.is_empty() {
        out.push_str("<colgroup>");
        for col in &table.columns {
            if let Some(dim) = &col.width
                && let Some(px) = dim_to_px(dim.value, &dim.unit)
                && px > 0.0
            {
                let _ = write!(out, "<col style=\"width:{}px;\">", format_num(px));
            } else {
                out.push_str("<col>");
            }
        }
        out.push_str("</colgroup>");
    }

    let row_style = TableRowStyle {
        opacity,
        cell_pad,
        table_fill: table_fill.as_deref(),
        header_fill: header_fill.as_deref(),
        zebra_fill: zebra_fill.as_deref(),
        table_border: table_border.as_deref(),
        table_bw,
        border_style,
    };

    let header_count = header_rows.min(table.rows.len());
    if header_count > 0 {
        out.push_str("<thead>");
        for row in table.rows.iter().take(header_count) {
            render_table_row(cx, table, row, true, false, row_style, &mut out);
        }
        out.push_str("</thead>");
    }

    if header_count < table.rows.len() {
        out.push_str("<tbody>");
        for (body_idx, row) in table.rows.iter().skip(header_count).enumerate() {
            let is_zebra = body_idx % 2 == 1;
            render_table_row(cx, table, row, false, is_zebra, row_style, &mut out);
        }
        out.push_str("</tbody>");
    }

    out.push_str("</table>");
    out
}

fn render_table_row(
    cx: &mut CompileCtx<'_>,
    table: &TableNode,
    row: &TableRow,
    is_header: bool,
    is_zebra: bool,
    rs: TableRowStyle<'_>,
    out: &mut String,
) {
    out.push_str("<tr>");
    let tag = if is_header { "th" } else { "td" };
    let inherited_style = if is_header {
        table.header_style.as_deref().or(table.style.as_deref())
    } else {
        table.style.as_deref()
    };
    for cell in &row.cells {
        let cell_fill = cx.color(cell.fill.as_ref(), None, "fill", rs.opacity);
        let bg = cell_fill
            .as_deref()
            .or(if is_header {
                rs.header_fill
            } else if is_zebra {
                rs.zebra_fill
            } else {
                None
            })
            .or(rs.table_fill);

        let cell_border = cx.color(cell.border.as_ref(), None, "stroke", rs.opacity);
        let bc = cell_border.as_deref().or(rs.table_border);
        let bw = cx
            .dim(cell.border_width.as_ref(), None, "stroke-width")
            .unwrap_or(rs.table_bw)
            .max(0.0);

        let h_align = resolve_h_align(
            cell.h_align.as_deref().or(table.h_align.as_deref()),
            inherited_style,
            cx.style_map,
        )
        .unwrap_or("left");
        let v_align = resolve_v_align(
            cell.v_align.as_deref().or(table.v_align.as_deref()),
            inherited_style,
            cx.style_map,
        )
        .unwrap_or("top");

        let mut style = format!(
            "padding:{}px;text-align:{h_align};vertical-align:{v_align};",
            format_num(rs.cell_pad)
        );
        if let Some(bg_color) = bg {
            let _ = write!(style, "background-color:{bg_color};");
        }
        if let Some(border_col) = bc
            && bw > 0.0
        {
            match rs.border_style {
                "none" => {}
                "horizontal" => {
                    let _ = write!(
                        style,
                        "border-bottom:{}px solid {border_col};",
                        format_num(bw)
                    );
                }
                _ => {
                    let _ = write!(style, "border:{}px solid {border_col};", format_num(bw));
                }
            }
        }

        let _ = write!(out, "<{tag}");
        if cell.colspan > 1 {
            let _ = write!(out, " colspan=\"{}\"", cell.colspan);
        }
        if cell.rowspan > 1 {
            let _ = write!(out, " rowspan=\"{}\"", cell.rowspan);
        }
        let _ = write!(out, " style=\"{style}\">");
        for child in &cell.children {
            out.push_str(&render_node(cx, child, inherited_style, rs.opacity));
        }
        let _ = write!(out, "</{tag}>");
    }
    out.push_str("</tr>");
}
