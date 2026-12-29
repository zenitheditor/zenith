//! Mutating data-binding substitution pass.
//!
//! Review fixes applied here:
//! - C: mixed arrays report every wrong element with its ORIGINAL JSON index,
//!   and row diagnostics inside `repeat` use the row's original JSON index.
//! - E: numeric strings (e.g. `"12"`, `"24.5"`) are accepted in chart series
//!   arrays in Delivery; booleans remain errors.
//! - F: color props resolve to `PropertyValue::Literal` (parsed as color, never
//!   as a token id).

use std::collections::{BTreeMap, BTreeSet};

use zenith_core::{
    ChartNode, CodeNode, ConnectorNode, DataContext, DataFormat, DataMode, DataValueKind,
    Diagnostic, Document, EllipseNode, FieldNode, FootnoteNode, ImageNode, InstanceNode, LineNode,
    Node, PatternNode, PropertyValue, RectNode, ShapeNode, TableCell, TableNode, TableRow,
    TextNode, TextSpan, TocNode, format_data_value, try_format_data_value,
};

use super::super::util::estimated_row_bytes;
use super::super::util::px;
use super::delivery::{
    SubCtx, check_delivery_scalar, delivery_format_diag, delivery_missing_list_diag,
    delivery_null_diag, delivery_type_diag, missing_field_diag,
};
use zenith_core::RenderBudget;

/// Substitute data references in `doc` against `ctx` under `mode`.
/// When `only_components` is `Some(set)`, only components in `set` (plus pages
/// and masters) are substituted; unused components are left untouched.
pub(in crate::compile) fn substitute_data_refs_reachable(
    doc: &mut Document,
    ctx: &DataContext,
    mode: DataMode,
    only_components: Option<&BTreeSet<String>>,
    include_pages: bool,
    budget: &RenderBudget<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if let Some(tag) = doc.locale.as_deref()
        && zenith_intl::resolve_locale(tag).is_none()
    {
        let supported: Vec<&str> = zenith_intl::data_generated::LOCALES
            .iter()
            .map(|l| l.tag)
            .collect();
        diagnostics.push(Diagnostic::error(
            "document.invalid_locale",
            format!(
                "document 'locale' value {tag:?} is not supported; expected one of: {}",
                supported.join(", ")
            ),
            None,
            None,
        ));
    }
    let numbers = super::super::util::resolve_doc_numbers(doc);
    let native_digits = super::super::util::doc_uses_native_digits(doc);
    let sc = SubCtx {
        ctx,
        mode,
        row_index: None,
        in_row: false,
        numbers,
        doc_locale: doc.locale.as_deref(),
        native_digits,
        budget,
    };
    if include_pages {
        for page in &mut doc.body.pages {
            if let Some(bg) = &mut page.background {
                substitute_color_prop(bg, sc, &page.id, "background", diagnostics);
            }
            for node in &mut page.children {
                substitute_node(node, sc, diagnostics);
            }
        }
        for master in &mut doc.masters {
            for node in &mut master.children {
                substitute_node(node, sc, diagnostics);
            }
        }
    }
    if let Some(ids) = only_components {
        for comp in &mut doc.components {
            if ids.contains(&comp.id) {
                for node in &mut comp.children {
                    substitute_node(node, sc, diagnostics);
                }
            }
        }
    }
}

fn substitute_node(node: &mut Node, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    match node {
        Node::Rect(n) => substitute_rect(n, ctx, diagnostics),
        Node::Ellipse(n) => substitute_ellipse(n, ctx, diagnostics),
        Node::Line(n) => substitute_line(n, ctx, diagnostics),
        Node::Text(n) => substitute_text(n, ctx, diagnostics),
        Node::Code(n) => substitute_code(n, ctx, diagnostics),
        Node::Polygon(n) => {
            let id = n.id.clone();
            substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
            substitute_color_prop_opt(&mut n.stroke, ctx, &id, "stroke", diagnostics);
            substitute_dim_prop_opt(&mut n.stroke_width, ctx, &id, "stroke-width", diagnostics);
        }
        Node::Polyline(n) => {
            let id = n.id.clone();
            substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
            substitute_color_prop_opt(&mut n.stroke, ctx, &id, "stroke", diagnostics);
            substitute_dim_prop_opt(&mut n.stroke_width, ctx, &id, "stroke-width", diagnostics);
        }
        Node::Path(n) => {
            let id = n.id.clone();
            substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
            substitute_color_prop_opt(&mut n.stroke, ctx, &id, "stroke", diagnostics);
            substitute_dim_prop_opt(&mut n.stroke_width, ctx, &id, "stroke-width", diagnostics);
        }
        Node::Image(n) => substitute_image(n, ctx, diagnostics),
        Node::Field(n) => substitute_field(n, ctx, diagnostics),
        Node::Footnote(n) => substitute_footnote(n, ctx, diagnostics),
        Node::Toc(n) => substitute_toc(n, ctx, diagnostics),
        Node::Shape(n) => substitute_shape(n, ctx, diagnostics),
        Node::Connector(n) => substitute_connector(n, ctx, diagnostics),
        Node::Pattern(n) => substitute_pattern(n, ctx, diagnostics),
        Node::Chart(n) => substitute_chart(n, ctx, diagnostics),
        Node::Light(n) => {
            let id = n.id.clone();
            substitute_dim_prop_opt(&mut n.x, ctx, &id, "x", diagnostics);
            substitute_dim_prop_opt(&mut n.y, ctx, &id, "y", diagnostics);
            substitute_dim_prop_opt(&mut n.radius, ctx, &id, "radius", diagnostics);
            substitute_color_prop_opt(&mut n.color, ctx, &id, "color", diagnostics);
        }
        Node::Mesh(n) => {
            let id = n.id.clone();
            substitute_dim_prop_opt(&mut n.x, ctx, &id, "x", diagnostics);
            substitute_dim_prop_opt(&mut n.y, ctx, &id, "y", diagnostics);
            substitute_dim_prop_opt(&mut n.w, ctx, &id, "w", diagnostics);
            substitute_dim_prop_opt(&mut n.h, ctx, &id, "h", diagnostics);
            substitute_dim_prop_opt(&mut n.vanishing_x, ctx, &id, "vanishing-x", diagnostics);
            substitute_dim_prop_opt(&mut n.vanishing_y, ctx, &id, "vanishing-y", diagnostics);
            substitute_dim_prop_opt(&mut n.extend, ctx, &id, "extend", diagnostics);
            substitute_color_prop_opt(&mut n.stroke, ctx, &id, "stroke", diagnostics);
            substitute_dim_prop_opt(&mut n.stroke_width, ctx, &id, "stroke-width", diagnostics);
            substitute_dim_prop_opt(&mut n.stroke_dash, ctx, &id, "stroke-dash", diagnostics);
            substitute_dim_prop_opt(&mut n.stroke_gap, ctx, &id, "stroke-gap", diagnostics);
        }
        Node::Frame(n) => substitute_children(&mut n.children, ctx, diagnostics),
        Node::Group(n) => substitute_children(&mut n.children, ctx, diagnostics),
        Node::Instance(n) => substitute_instance(n, ctx, diagnostics),
        Node::Table(n) => substitute_table(n, ctx, diagnostics),
        Node::Unknown(n) => substitute_children(&mut n.children, ctx, diagnostics),
    }
}

fn substitute_children(children: &mut [Node], ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    for child in children.iter_mut() {
        substitute_node(child, ctx, diagnostics);
    }
}

fn substitute_rect(n: &mut RectNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
    substitute_color_prop_opt(&mut n.stroke, ctx, &id, "stroke", diagnostics);
    substitute_color_prop_opt(&mut n.border_top, ctx, &id, "border-top", diagnostics);
    substitute_color_prop_opt(&mut n.border_bottom, ctx, &id, "border-bottom", diagnostics);
    substitute_color_prop_opt(&mut n.border_left, ctx, &id, "border-left", diagnostics);
    substitute_color_prop_opt(&mut n.border_right, ctx, &id, "border-right", diagnostics);
    substitute_color_prop_opt(&mut n.stroke_outer, ctx, &id, "stroke-outer", diagnostics);
    substitute_dim_prop_opt(&mut n.radius, ctx, &id, "radius", diagnostics);
    substitute_dim_prop_opt(&mut n.radius_tl, ctx, &id, "radius-tl", diagnostics);
    substitute_dim_prop_opt(&mut n.radius_tr, ctx, &id, "radius-tr", diagnostics);
    substitute_dim_prop_opt(&mut n.radius_br, ctx, &id, "radius-br", diagnostics);
    substitute_dim_prop_opt(&mut n.radius_bl, ctx, &id, "radius-bl", diagnostics);
    substitute_dim_prop_opt(&mut n.stroke_width, ctx, &id, "stroke-width", diagnostics);
    substitute_dim_prop_opt(&mut n.border_width, ctx, &id, "border-width", diagnostics);
    substitute_dim_prop_opt(
        &mut n.stroke_outer_width,
        ctx,
        &id,
        "stroke-outer-width",
        diagnostics,
    );
}

fn substitute_ellipse(n: &mut EllipseNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
    substitute_color_prop_opt(&mut n.stroke, ctx, &id, "stroke", diagnostics);
    substitute_dim_prop_opt(&mut n.rx, ctx, &id, "rx", diagnostics);
    substitute_dim_prop_opt(&mut n.ry, ctx, &id, "ry", diagnostics);
    substitute_dim_prop_opt(&mut n.stroke_width, ctx, &id, "stroke-width", diagnostics);
}

fn substitute_line(n: &mut LineNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.stroke, ctx, &id, "stroke", diagnostics);
    substitute_dim_prop_opt(&mut n.stroke_width, ctx, &id, "stroke-width", diagnostics);
}

fn substitute_text(n: &mut TextNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
    substitute_color_prop_opt(&mut n.stroke, ctx, &id, "stroke", diagnostics);
    substitute_color_prop_opt(&mut n.contrast_bg, ctx, &id, "contrast-bg", diagnostics);
    substitute_name_prop_opt(&mut n.font_family, ctx, &id, "font-family", diagnostics);
    substitute_dim_prop_opt(&mut n.font_size, ctx, &id, "font-size", diagnostics);
    substitute_dim_prop_opt(&mut n.font_size_min, ctx, &id, "font-size-min", diagnostics);
    substitute_dim_prop_opt(
        &mut n.letter_spacing,
        ctx,
        &id,
        "letter-spacing",
        diagnostics,
    );
    substitute_dim_prop_opt(&mut n.stroke_width, ctx, &id, "stroke-width", diagnostics);
    substitute_spans(&mut n.spans, ctx, &id, diagnostics);
}

fn substitute_code(n: &mut CodeNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
    substitute_name_prop_opt(&mut n.font_family, ctx, &id, "font-family", diagnostics);
    substitute_dim_prop_opt(&mut n.font_size, ctx, &id, "font-size", diagnostics);
    substitute_dim_prop_opt(
        &mut n.letter_spacing,
        ctx,
        &id,
        "letter-spacing",
        diagnostics,
    );
}

fn substitute_image(n: &mut ImageNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_name_prop_opt(&mut n.shadow, ctx, &id, "shadow", diagnostics);
    substitute_name_prop_opt(&mut n.filter, ctx, &id, "filter", diagnostics);
    substitute_name_prop_opt(&mut n.mask, ctx, &id, "mask", diagnostics);
    substitute_dim_prop_opt(&mut n.clip_radius, ctx, &id, "clip-radius", diagnostics);
}

fn substitute_field(n: &mut FieldNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
    substitute_name_prop_opt(&mut n.font_family, ctx, &id, "font-family", diagnostics);
    substitute_dim_prop_opt(&mut n.font_size, ctx, &id, "font-size", diagnostics);
}

fn substitute_footnote(n: &mut FootnoteNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
    substitute_name_prop_opt(&mut n.font_family, ctx, &id, "font-family", diagnostics);
    substitute_dim_prop_opt(&mut n.font_size, ctx, &id, "font-size", diagnostics);
    substitute_spans(&mut n.spans, ctx, &id, diagnostics);
}

fn substitute_toc(n: &mut TocNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
    substitute_name_prop_opt(&mut n.font_family, ctx, &id, "font-family", diagnostics);
    substitute_dim_prop_opt(&mut n.font_size, ctx, &id, "font-size", diagnostics);
}

fn substitute_shape(n: &mut ShapeNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
    substitute_color_prop_opt(&mut n.stroke, ctx, &id, "stroke", diagnostics);
    substitute_dim_prop_opt(&mut n.stroke_width, ctx, &id, "stroke-width", diagnostics);
    substitute_dim_prop_opt(&mut n.radius, ctx, &id, "radius", diagnostics);
    substitute_dim_prop_opt(&mut n.padding, ctx, &id, "padding", diagnostics);
    substitute_spans(&mut n.spans, ctx, &id, diagnostics);
}

fn substitute_connector(n: &mut ConnectorNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.stroke, ctx, &id, "stroke", diagnostics);
    substitute_dim_prop_opt(&mut n.stroke_width, ctx, &id, "stroke-width", diagnostics);
    substitute_spans(&mut n.spans, ctx, &id, diagnostics);
}

fn substitute_pattern(n: &mut PatternNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
    substitute_color_prop_opt(&mut n.stroke, ctx, &id, "stroke", diagnostics);
    substitute_color_prop_opt(&mut n.border_top, ctx, &id, "border-top", diagnostics);
    substitute_color_prop_opt(&mut n.border_bottom, ctx, &id, "border-bottom", diagnostics);
    substitute_color_prop_opt(&mut n.border_left, ctx, &id, "border-left", diagnostics);
    substitute_color_prop_opt(&mut n.border_right, ctx, &id, "border-right", diagnostics);
    substitute_color_prop_opt(&mut n.stroke_outer, ctx, &id, "stroke-outer", diagnostics);
    substitute_dim_prop_opt(&mut n.radius, ctx, &id, "radius", diagnostics);
    substitute_dim_prop_opt(&mut n.radius_tl, ctx, &id, "radius-tl", diagnostics);
    substitute_dim_prop_opt(&mut n.radius_tr, ctx, &id, "radius-tr", diagnostics);
    substitute_dim_prop_opt(&mut n.radius_br, ctx, &id, "radius-br", diagnostics);
    substitute_dim_prop_opt(&mut n.radius_bl, ctx, &id, "radius-bl", diagnostics);
    substitute_dim_prop_opt(&mut n.stroke_width, ctx, &id, "stroke-width", diagnostics);
    substitute_dim_prop_opt(&mut n.border_width, ctx, &id, "border-width", diagnostics);
    substitute_dim_prop_opt(
        &mut n.stroke_outer_width,
        ctx,
        &id,
        "stroke-outer-width",
        diagnostics,
    );
    substitute_node(&mut n.motif, ctx, diagnostics);
}

fn substitute_chart(n: &mut ChartNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
    substitute_color_prop_opt(&mut n.stroke, ctx, &id, "stroke", diagnostics);
    substitute_color_prop_opt(&mut n.border_top, ctx, &id, "border-top", diagnostics);
    substitute_color_prop_opt(&mut n.border_bottom, ctx, &id, "border-bottom", diagnostics);
    substitute_color_prop_opt(&mut n.border_left, ctx, &id, "border-left", diagnostics);
    substitute_color_prop_opt(&mut n.border_right, ctx, &id, "border-right", diagnostics);
    substitute_color_prop_opt(&mut n.stroke_outer, ctx, &id, "stroke-outer", diagnostics);
    substitute_color_prop_opt(&mut n.value_color, ctx, &id, "value-color", diagnostics);
    substitute_dim_prop_opt(&mut n.radius, ctx, &id, "radius", diagnostics);
    substitute_dim_prop_opt(&mut n.radius_tl, ctx, &id, "radius-tl", diagnostics);
    substitute_dim_prop_opt(&mut n.radius_tr, ctx, &id, "radius-tr", diagnostics);
    substitute_dim_prop_opt(&mut n.radius_br, ctx, &id, "radius-br", diagnostics);
    substitute_dim_prop_opt(&mut n.radius_bl, ctx, &id, "radius-bl", diagnostics);
    substitute_dim_prop_opt(&mut n.stroke_width, ctx, &id, "stroke-width", diagnostics);
    substitute_dim_prop_opt(&mut n.border_width, ctx, &id, "border-width", diagnostics);
    substitute_dim_prop_opt(
        &mut n.stroke_outer_width,
        ctx,
        &id,
        "stroke-outer-width",
        diagnostics,
    );
    for pv in &mut n.label_colors {
        substitute_color_prop(pv, ctx, &id, "label-colors", diagnostics);
    }
    for pv in &mut n.slice_colors {
        substitute_color_prop(pv, ctx, &id, "slice-colors", diagnostics);
    }
    for s in &mut n.series {
        substitute_color_prop_opt(&mut s.color, ctx, &id, "series.color", diagnostics);
        substitute_color_prop_opt(
            &mut s.label_color,
            ctx,
            &id,
            "series.label-color",
            diagnostics,
        );
        if let Some(key) = s.data_ref.as_deref() {
            substitute_chart_series_array(&mut s.values, key, ctx, &id, diagnostics);
        }
    }
}

fn substitute_instance(n: &mut InstanceNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    for ov in &mut n.overrides {
        substitute_color_prop_opt(&mut ov.fill, ctx, &id, "override.fill", diagnostics);
        substitute_color_prop_opt(&mut ov.stroke, ctx, &id, "override.stroke", diagnostics);
        substitute_dim_prop_opt(
            &mut ov.stroke_width,
            ctx,
            &id,
            "override.stroke-width",
            diagnostics,
        );
        if let Some(spans) = ov.spans.as_mut() {
            substitute_spans(spans, ctx, &id, diagnostics);
        }
    }
}

fn substitute_table(n: &mut TableNode, ctx: SubCtx<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let id = n.id.clone();
    substitute_color_prop_opt(&mut n.fill, ctx, &id, "fill", diagnostics);
    substitute_color_prop_opt(&mut n.border, ctx, &id, "border", diagnostics);
    substitute_color_prop_opt(&mut n.header_fill, ctx, &id, "header-fill", diagnostics);
    substitute_dim_prop_opt(&mut n.gap, ctx, &id, "gap", diagnostics);
    substitute_dim_prop_opt(&mut n.cell_padding, ctx, &id, "cell-padding", diagnostics);
    substitute_dim_prop_opt(&mut n.border_width, ctx, &id, "border-width", diagnostics);

    let mut expanded: Vec<TableRow> = Vec::with_capacity(n.rows.len());
    for mut row in std::mem::take(&mut n.rows) {
        let Some(key) = row.repeat.as_deref() else {
            for cell in &mut row.cells {
                substitute_cell(cell, ctx, &id, diagnostics);
            }
            expanded.push(row);
            continue;
        };

        // Report mixed-list wrong elements (null / scalar / array) with original indices.
        if ctx.mode == DataMode::Delivery
            && let Some(errors) = ctx.ctx.list_item_errors.get(key)
        {
            for &(orig_idx, kind) in errors {
                let elem_path = format!("{key}[{orig_idx}]");
                if kind == DataValueKind::Null {
                    diagnostics.push(delivery_null_diag(
                        &id,
                        "row.repeat",
                        &elem_path,
                        Some(orig_idx),
                    ));
                } else {
                    diagnostics.push(delivery_type_diag(
                        &id,
                        "row.repeat",
                        &elem_path,
                        "object row",
                        Some(orig_idx),
                    ));
                }
            }
        }

        match ctx.ctx.get_rows(key) {
            None => {
                if ctx.mode == DataMode::Delivery {
                    if ctx.ctx.is_null(key) {
                        diagnostics.push(delivery_null_diag(&id, "row.repeat", key, ctx.row_index));
                    } else if ctx.ctx.value_kind(key).is_some() {
                        diagnostics.push(delivery_type_diag(
                            &id,
                            "row.repeat",
                            key,
                            "list",
                            ctx.row_index,
                        ));
                    } else {
                        diagnostics.push(delivery_missing_list_diag(&id, "row.repeat", key));
                    }
                } else {
                    diagnostics.push(missing_field_diag(&id, "row.repeat", key));
                }
                for cell in &mut row.cells {
                    substitute_cell(cell, ctx, &id, diagnostics);
                }
                expanded.push(row);
            }
            Some(&[]) => {}
            Some(row_slice) => {
                let src_indices = ctx.ctx.row_source_indices.get(key);
                let mut scoped_data = DataContext {
                    fields: BTreeMap::new(),
                    arrays: ctx.ctx.arrays.clone(),
                    rows: ctx.ctx.rows.clone(),
                    null_fields: BTreeSet::new(),
                    value_kinds: BTreeMap::new(),
                    null_row_fields: ctx.ctx.null_row_fields.clone(),
                    row_value_kinds: ctx.ctx.row_value_kinds.clone(),
                    null_array_items: ctx.ctx.null_array_items.clone(),
                    array_item_kinds: ctx.ctx.array_item_kinds.clone(),
                    row_source_indices: ctx.ctx.row_source_indices.clone(),
                    list_item_errors: ctx.ctx.list_item_errors.clone(),
                };
                let row_bytes = estimated_row_bytes(&row);
                for (pos, row_map) in row_slice.iter().enumerate() {
                    if !ctx.budget.proceed() || !ctx.budget.charge(row_bytes) {
                        break;
                    }
                    let orig_idx = src_indices.and_then(|v| v.get(pos).copied()).unwrap_or(pos);
                    let mut cloned = row.clone();
                    cloned.repeat = None;
                    cloned.repeat_source = Some((key.to_owned(), orig_idx));

                    scoped_data.fields.clone_from(&ctx.ctx.fields);
                    scoped_data.null_fields.clone_from(&ctx.ctx.null_fields);
                    scoped_data.value_kinds.clone_from(&ctx.ctx.value_kinds);

                    if ctx.mode == DataMode::Delivery {
                        scoped_data.fields.retain(|k, _| !k.starts_with("item."));
                        scoped_data.null_fields.retain(|k| !k.starts_with("item."));
                        scoped_data
                            .value_kinds
                            .retain(|k, _| !k.starts_with("item."));
                    }

                    for (col, val) in row_map {
                        scoped_data
                            .fields
                            .insert(format!("item.{col}"), val.clone());
                        scoped_data
                            .fields
                            .entry(col.clone())
                            .or_insert_with(|| val.clone());
                    }
                    if let Some(nulls) = ctx.ctx.null_row_fields.get(key).and_then(|m| m.get(&pos))
                    {
                        for col in nulls {
                            scoped_data.null_fields.insert(format!("item.{col}"));
                            if !ctx.ctx.fields.contains_key(col) {
                                scoped_data.null_fields.insert(col.clone());
                            }
                        }
                    }
                    if let Some(kinds) = ctx.ctx.row_value_kinds.get(key).and_then(|m| m.get(&pos))
                    {
                        for (col, &kind) in kinds {
                            scoped_data.value_kinds.insert(format!("item.{col}"), kind);
                            if !ctx.ctx.value_kinds.contains_key(col) {
                                scoped_data.value_kinds.insert(col.clone(), kind);
                            }
                        }
                    }

                    let row_sc = SubCtx {
                        ctx: &scoped_data,
                        mode: ctx.mode,
                        row_index: Some(orig_idx),
                        in_row: true,
                        numbers: ctx.numbers,
                        doc_locale: ctx.doc_locale,
                        native_digits: ctx.native_digits,
                        budget: ctx.budget,
                    };
                    for cell in &mut cloned.cells {
                        for child in &mut cell.children {
                            suffix_node_id(child, pos);
                        }
                        substitute_cell(cell, row_sc, &id, diagnostics);
                    }
                    expanded.push(cloned);
                }
            }
        }
    }
    n.rows = expanded;
}

fn suffix_node_id(node: &mut Node, idx: usize) {
    match node {
        Node::Rect(n) => n.id = format!("{}__{idx}", n.id),
        Node::Ellipse(n) => n.id = format!("{}__{idx}", n.id),
        Node::Line(n) => n.id = format!("{}__{idx}", n.id),
        Node::Text(n) => n.id = format!("{}__{idx}", n.id),
        Node::Code(n) => n.id = format!("{}__{idx}", n.id),
        Node::Image(n) => n.id = format!("{}__{idx}", n.id),
        Node::Polygon(n) => n.id = format!("{}__{idx}", n.id),
        Node::Polyline(n) => n.id = format!("{}__{idx}", n.id),
        Node::Path(n) => n.id = format!("{}__{idx}", n.id),
        Node::Instance(n) => n.id = format!("{}__{idx}", n.id),
        Node::Field(n) => n.id = format!("{}__{idx}", n.id),
        Node::Footnote(n) => n.id = format!("{}__{idx}", n.id),
        Node::Toc(n) => n.id = format!("{}__{idx}", n.id),
        Node::Shape(n) => n.id = format!("{}__{idx}", n.id),
        Node::Connector(n) => n.id = format!("{}__{idx}", n.id),
        Node::Chart(n) => n.id = format!("{}__{idx}", n.id),
        Node::Light(n) => n.id = format!("{}__{idx}", n.id),
        Node::Mesh(n) => n.id = format!("{}__{idx}", n.id),
        Node::Frame(n) => {
            n.id = format!("{}__{idx}", n.id);
            for child in &mut n.children {
                suffix_node_id(child, idx);
            }
        }
        Node::Group(n) => {
            n.id = format!("{}__{idx}", n.id);
            for child in &mut n.children {
                suffix_node_id(child, idx);
            }
        }
        Node::Pattern(n) => {
            n.id = format!("{}__{idx}", n.id);
            suffix_node_id(&mut n.motif, idx);
        }
        Node::Table(n) => {
            n.id = format!("{}__{idx}", n.id);
            for row in &mut n.rows {
                for cell in &mut row.cells {
                    for child in &mut cell.children {
                        suffix_node_id(child, idx);
                    }
                }
            }
        }
        Node::Unknown(n) => {
            if let Some(id) = &mut n.id {
                *id = format!("{id}__{idx}");
            }
            for child in &mut n.children {
                suffix_node_id(child, idx);
            }
        }
    }
}

fn substitute_cell(
    cell: &mut TableCell,
    ctx: SubCtx<'_>,
    table_id: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    substitute_color_prop_opt(&mut cell.fill, ctx, table_id, "cell.fill", diagnostics);
    substitute_color_prop_opt(&mut cell.border, ctx, table_id, "cell.border", diagnostics);
    substitute_dim_prop_opt(
        &mut cell.border_width,
        ctx,
        table_id,
        "cell.border-width",
        diagnostics,
    );
    substitute_children(&mut cell.children, ctx, diagnostics);
}

fn substitute_chart_series_array(
    values: &mut Vec<f64>,
    key: &str,
    sc: SubCtx<'_>,
    subject_id: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if sc.mode == DataMode::Preview {
        match sc.ctx.get_array(key) {
            Some(arr) => {
                *values = arr
                    .iter()
                    .map(|v| {
                        let f = v.trim().parse::<f64>().unwrap_or(0.0);
                        if f.is_finite() { f } else { 0.0 }
                    })
                    .collect();
            }
            None => diagnostics.push(missing_field_diag(subject_id, "series.data-ref", key)),
        }
        return;
    }

    // Delivery mode: report mixed-list object/array items with original indices.
    if let Some(errors) = sc.ctx.list_item_errors.get(key) {
        for &(orig_idx, kind) in errors {
            let elem_path = format!("{key}[{orig_idx}]");
            if kind == DataValueKind::Null {
                diagnostics.push(delivery_null_diag(
                    subject_id,
                    "series.data-ref",
                    &elem_path,
                    sc.row_index,
                ));
            } else {
                diagnostics.push(delivery_type_diag(
                    subject_id,
                    "series.data-ref",
                    &elem_path,
                    "number",
                    sc.row_index,
                ));
            }
        }
    }

    if sc.ctx.is_null(key) {
        diagnostics.push(delivery_null_diag(
            subject_id,
            "series.data-ref",
            key,
            sc.row_index,
        ));
        return;
    }
    if let Some(arr) = sc.ctx.get_array(key) {
        let mut parsed = Vec::with_capacity(arr.len());
        let null_indices = sc.ctx.null_array_items.get(key);
        let item_kinds = sc.ctx.array_item_kinds.get(key);
        let mut ok = sc.ctx.list_item_errors.get(key).is_none_or(Vec::is_empty);

        // Iterate using the original JSON array indices when `array_item_kinds`
        // is populated (so mixed arrays never shift indices).
        let mut scalar_cursor = 0usize;
        if let Some(kinds) = item_kinds {
            for (&orig_idx, &kind) in kinds {
                match kind {
                    DataValueKind::Null => {
                        if !sc.ctx.list_item_errors.contains_key(key) {
                            diagnostics.push(delivery_null_diag(
                                subject_id,
                                "series.data-ref",
                                &format!("{key}[{orig_idx}]"),
                                sc.row_index,
                            ));
                        }
                        scalar_cursor += 1;
                        ok = false;
                    }
                    DataValueKind::Object | DataValueKind::Array => {
                        // Already emitted via `list_item_errors`.
                        ok = false;
                    }
                    DataValueKind::Bool => {
                        diagnostics.push(delivery_type_diag(
                            subject_id,
                            "series.data-ref",
                            &format!("{key}[{orig_idx}]"),
                            "number",
                            sc.row_index,
                        ));
                        scalar_cursor += 1;
                        ok = false;
                    }
                    DataValueKind::Number | DataValueKind::String => {
                        let raw = arr.get(scalar_cursor).map(String::as_str).unwrap_or("");
                        scalar_cursor += 1;
                        match raw.trim().parse::<f64>().ok().filter(|f| f.is_finite()) {
                            Some(f) => parsed.push(f),
                            None => {
                                diagnostics.push(delivery_type_diag(
                                    subject_id,
                                    "series.data-ref",
                                    &format!("{key}[{orig_idx}]"),
                                    "number",
                                    sc.row_index,
                                ));
                                ok = false;
                            }
                        }
                    }
                }
            }
        } else {
            for (idx, raw) in arr.iter().enumerate() {
                if null_indices.is_some_and(|s| s.contains(&idx)) {
                    diagnostics.push(delivery_null_diag(
                        subject_id,
                        "series.data-ref",
                        &format!("{key}[{idx}]"),
                        sc.row_index,
                    ));
                    ok = false;
                    continue;
                }
                match raw.trim().parse::<f64>().ok().filter(|f| f.is_finite()) {
                    Some(f) => parsed.push(f),
                    None => {
                        diagnostics.push(delivery_type_diag(
                            subject_id,
                            "series.data-ref",
                            &format!("{key}[{idx}]"),
                            "number",
                            sc.row_index,
                        ));
                        ok = false;
                    }
                }
            }
        }
        if ok {
            *values = parsed;
        }
        return;
    }

    if sc.ctx.get_rows(key).is_some_and(<[_]>::is_empty) {
        values.clear();
        return;
    }
    if sc.ctx.get_rows(key).is_some() || sc.ctx.value_kind(key).is_some() {
        diagnostics.push(delivery_type_diag(
            subject_id,
            "series.data-ref",
            key,
            "number list",
            sc.row_index,
        ));
    } else {
        diagnostics.push(delivery_missing_list_diag(
            subject_id,
            "series.data-ref",
            key,
        ));
    }
}

fn substitute_spans(
    spans: &mut [TextSpan],
    sc: SubCtx<'_>,
    subject_id: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for span in spans.iter_mut() {
        if let Some(path) = span.data_ref.as_deref() {
            if let Some(fmt) = &span.data_format
                && let Some(intl_res) = try_format_intl_span(sc, path, fmt)
            {
                match intl_res {
                    Ok((formatted, int_end)) => {
                        span.text = formatted;
                        span.integer_end = Some(int_end);
                    }
                    Err((code, msg)) => {
                        if sc.mode == DataMode::Preview {
                            diagnostics.push(Diagnostic::warning(
                                code,
                                msg,
                                None,
                                Some(subject_id.to_owned()),
                            ));
                        } else {
                            diagnostics.push(Diagnostic::error(
                                code,
                                msg,
                                None,
                                Some(subject_id.to_owned()),
                            ));
                        }
                    }
                }
            } else if sc.mode == DataMode::Preview {
                match sc.ctx.get(path) {
                    Some(value) => {
                        span.text = match &span.data_format {
                            Some(fmt) => try_format_number_or_percent_locale(value, fmt, sc)
                                .unwrap_or_else(|| {
                                    let formatted = format_data_value(value, fmt);
                                    apply_numbers_to_formatted(formatted, fmt, sc.native_digits)
                                }),
                            None => value.to_owned(),
                        };
                    }
                    None => diagnostics.push(missing_field_diag(subject_id, "span data-ref", path)),
                }
            } else {
                match check_delivery_scalar(sc, subject_id, "span data-ref", path) {
                    Err(d) => diagnostics.push(d),
                    Ok(value) => match &span.data_format {
                        Some(fmt) => {
                            if matches!(sc.ctx.value_kind(path), Some(DataValueKind::Bool)) {
                                diagnostics.push(delivery_type_diag(
                                    subject_id,
                                    "span data-ref",
                                    path,
                                    format_expected_kind(fmt),
                                    sc.row_index,
                                ));
                            } else {
                                match try_format_number_or_percent_locale(value, fmt, sc).or_else(
                                    || {
                                        try_format_data_value(value, fmt).map(|f| {
                                            apply_numbers_to_formatted(f, fmt, sc.native_digits)
                                        })
                                    },
                                ) {
                                    Some(formatted) => {
                                        span.text = formatted;
                                    }
                                    None => diagnostics.push(delivery_format_diag(
                                        subject_id,
                                        path,
                                        format_expected_kind(fmt),
                                        sc.row_index,
                                    )),
                                }
                            }
                        }
                        None => span.text = value.to_owned(),
                    },
                }
            }
        }

        if let Some(path) = span.link_ref.as_deref() {
            if sc.mode == DataMode::Preview {
                match sc.ctx.get(path) {
                    Some(value) => span.link = Some(value.to_owned()),
                    None => diagnostics.push(missing_field_diag(subject_id, "span link-ref", path)),
                }
            } else {
                match check_delivery_scalar(sc, subject_id, "span link-ref", path) {
                    Err(d) => diagnostics.push(d),
                    Ok(value) => {
                        if matches!(
                            sc.ctx.value_kind(path),
                            Some(DataValueKind::Bool | DataValueKind::Number)
                        ) {
                            diagnostics.push(delivery_type_diag(
                                subject_id,
                                "span link-ref",
                                path,
                                "url",
                                sc.row_index,
                            ));
                        } else {
                            span.link = Some(value.to_owned());
                        }
                    }
                }
            }
        }
    }
}

/// Formats locale-tagged `DataFormat::Currency { locale: Some(tag), .. }`
/// through `zenith_intl::money::format_money` using `{path}.amount_minor` and
/// `{path}.currency` from DATA — NEVER taking the currency from the language.
/// Zero silent rounding: minor-unit digits come strictly from ISO 4217.
/// Returns `None` when `locale` is absent so legacy documents stay byte-identical.
type MoneyObjResult = Result<(String, usize), (&'static str, String)>;

fn try_format_intl_span(sc: SubCtx<'_>, path: &str, fmt: &DataFormat) -> Option<MoneyObjResult> {
    if let DataFormat::Date { locale, date_style } = fmt {
        let tag = locale.as_deref().or(sc.doc_locale)?;
        let Some(loc) = zenith_intl::resolve_locale(tag) else {
            return Some(Err((
                "data.unknown_locale",
                format!("locale '{tag}' is not supported"),
            )));
        };
        let Some(raw) = sc.ctx.get(path) else {
            return Some(Err((
                "data.invalid_date",
                format!("missing date field '{path}'"),
            )));
        };
        let style = match date_style.as_deref().unwrap_or("medium") {
            "short" => zenith_intl::date::DateStyle::Short,
            "medium" => zenith_intl::date::DateStyle::Medium,
            "long" => zenith_intl::date::DateStyle::Long,
            other => {
                return Some(Err((
                    "data.invalid_date",
                    format!("unknown date-style {other:?}; expected short, medium, or long"),
                )));
            }
        };
        return match zenith_intl::date::parse_date_time(raw) {
            Ok(dt) => {
                let s = zenith_intl::date::format_date_with_numbers(&dt, loc, style, sc.numbers);
                let len = s.len();
                Some(Ok((s, len)))
            }
            Err(zenith_intl::date::DateError::TzNameUnsupported) => Some(Err((
                "data.tz_name_unsupported",
                "IANA zone names without numeric offset are not supported".to_owned(),
            ))),
            Err(_) => Some(Err((
                "data.invalid_date",
                format!("invalid ISO date value at '{path}'"),
            ))),
        };
    }
    let DataFormat::Currency { locale, precision } = fmt else {
        return None;
    };
    let tag = locale.as_deref().or(sc.doc_locale)?;
    if precision.is_some() {
        return Some(Err((
            "data.currency_precision_forbidden",
            "money precision comes strictly from ISO 4217; omit 'precision' with locale-aware currency".to_owned(),
        )));
    }
    let Some(loc) = zenith_intl::resolve_locale(tag) else {
        return Some(Err((
            "data.unknown_locale",
            format!("locale '{tag}' is not supported"),
        )));
    };
    let minor_key = format!("{path}.amount_minor");
    let ccy_key = format!("{path}.currency");
    let Some(raw_minor) = sc.ctx.get(&minor_key) else {
        return Some(Err((
            "data.invalid_money",
            format!("missing '{minor_key}' (expected object {{amount_minor, currency}})"),
        )));
    };
    let Some(raw_ccy) = sc.ctx.get(&ccy_key) else {
        return Some(Err((
            "data.invalid_money",
            format!("missing '{ccy_key}' (currency must come from data, not language)"),
        )));
    };
    let ccy = raw_ccy.trim().to_ascii_uppercase();
    let (neg, digits) = match sc.ctx.value_kind(&minor_key) {
        Some(DataValueKind::Number) => match raw_minor.trim().parse::<i128>() {
            Ok(i) => match zenith_intl::money::parse_minor_units_json_int(i) {
                Ok(parts) => parts,
                Err(_) => {
                    return Some(Err((
                        "data.invalid_money",
                        format!("'{minor_key}' exceeds exact JSON integer range ±2^53"),
                    )));
                }
            },
            Err(_) => {
                return Some(Err((
                    "data.invalid_money",
                    format!("'{minor_key}' must be an integer or digit string (no floats)"),
                )));
            }
        },
        Some(DataValueKind::String) => match zenith_intl::money::parse_minor_units_str(raw_minor) {
            Ok(parts) => parts,
            Err(_) => {
                return Some(Err((
                    "data.invalid_money",
                    format!("'{minor_key}' must be an integer digit string"),
                )));
            }
        },
        _ => {
            return Some(Err((
                "data.invalid_money",
                format!("'{minor_key}' must be an integer or digit string"),
            )));
        }
    };
    match zenith_intl::money::format_money_with_numbers(
        neg,
        &digits,
        &ccy,
        loc,
        zenith_intl::money::CurrencyDisplay::Auto,
        zenith_intl::money::SignStyle::Standard,
        sc.numbers,
    ) {
        Ok(parts) => {
            if loc.rtl {
                let (isolated, delta) = isolate_rtl_signed_number_with_delta(&parts.text);
                let adjusted = (parts.integer_end as isize + delta).max(0) as usize;
                Some(Ok((isolated, adjusted)))
            } else {
                Some(Ok((parts.text, parts.integer_end)))
            }
        }
        Err(zenith_intl::money::MoneyError::UnknownCurrency) => Some(Err((
            "data.unknown_currency",
            format!("unknown ISO 4217 currency '{ccy}'"),
        ))),
        Err(_) => Some(Err((
            "data.invalid_money",
            format!("invalid money value at '{path}'"),
        ))),
    }
}

/// In RTL currency strings (e.g. `ar-EG` `"\u{200f}\u{200e}-550.00\u{00a0}MYR"`),
/// isolate ONLY the signed numeric core (`U+2066` LRI ... `U+2069` PDI) so the
/// currency stays on the exact same side as positive amounts (`MYR -550.00`
/// visually, matching positive `MYR 4,500.00`).
/// `zenith_intl::money::format_money` itself stays plain CLDR for exports.
fn isolate_rtl_signed_number_with_delta(raw: &str) -> (String, isize) {
    let bytes = raw.as_bytes();
    let _ = bytes;
    let Some((start, _)) = raw
        .char_indices()
        .find(|&(_, c)| c.is_ascii_digit() || ('\u{0660}'..='\u{0669}').contains(&c) || c == '-')
    else {
        return (raw.to_owned(), 0);
    };
    let mut end = start;
    if raw[start..].starts_with('-') {
        end += 1;
    }
    while let Some(ch) = raw[end..].chars().next() {
        if ch.is_ascii_digit()
            || ('\u{0660}'..='\u{0669}').contains(&ch)
            || matches!(ch, ',' | '.' | '\u{066b}' | '\u{066c}')
        {
            end += ch.len_utf8();
        } else {
            break;
        }
    }
    if end == start {
        return (raw.to_owned(), 0);
    }
    // Drop a stray LRM immediately preceding the signed number so the outer
    // RLM keeps NBSP + currency in the RTL run.
    let prefix = raw[..start].trim_end_matches('\u{200e}');
    let stripped = (start - prefix.len()) as isize;
    let number = &raw[start..end];
    let suffix = &raw[end..];
    // LRI adds 3 UTF-8 bytes before the signed number; stripped LRM removed `stripped`.
    let delta = 3isize - stripped;
    (format!("{prefix}\u{2066}{number}\u{2069}{suffix}"), delta)
}

/// Formats `Number` and `Percent` using exact base-10 string arithmetic
/// (zero `f64` conversion — avoids float rounding bugs on `0.285`, `1.005`,
/// and precision loss on large integers such as `9007199254740993`).
/// Rounding rule: **half away from zero** (`round_half_away_from_zero`).
fn try_format_number_or_percent_locale(
    raw: &str,
    fmt: &DataFormat,
    sc: SubCtx<'_>,
) -> Option<String> {
    let loc = sc.doc_locale.and_then(zenith_intl::resolve_locale)?;
    let (precision, is_percent) = match fmt {
        DataFormat::Number { precision } => (precision.unwrap_or(0) as usize, false),
        DataFormat::Percent { precision } => (precision.unwrap_or(1) as usize, true),
        DataFormat::Currency { .. } | DataFormat::Date { .. } => return None,
    };
    let s = raw.trim();
    let (negative, rest) = if let Some(r) = s.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = s.strip_prefix('+') {
        (false, r)
    } else {
        (false, s)
    };
    let (int_raw, frac_raw) = match rest.split_once('.') {
        Some((i, f)) => (i, f),
        None => (rest, ""),
    };
    if (int_raw.is_empty() && frac_raw.is_empty())
        || !int_raw.bytes().all(|b| b.is_ascii_digit())
        || !frac_raw.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    // Exact decimal scaling by 100 for Percent (shift decimal point right by 2).
    let mut digits = String::with_capacity(int_raw.len() + frac_raw.len() + 2);
    digits.push_str(int_raw);
    digits.push_str(frac_raw);
    let mut frac_len = frac_raw.len();
    if is_percent {
        if frac_len >= 2 {
            frac_len -= 2;
        } else {
            digits.push_str(&"0".repeat(2 - frac_len));
            frac_len = 0;
        }
    }
    // Round half away from zero to `precision` fractional digits.
    let (int_part, frac_part) = round_decimal_digits_half_away(&digits, frac_len, precision);
    let is_zero = int_part.bytes().all(|b| b == b'0') && frac_part.bytes().all(|b| b == b'0');
    let grouped = apply_locale_grouping(&int_part, loc);
    let mut out = String::with_capacity(grouped.len() + precision + 8);
    if negative && !is_zero {
        out.push_str(loc.minus_sign);
    }
    if is_percent {
        out.push_str(loc.percent_prefix);
    }
    out.push_str(&grouped);
    if !frac_part.is_empty() {
        out.push_str(loc.decimal_sep);
        out.push_str(&frac_part);
    }
    if is_percent {
        out.push_str(loc.percent_suffix);
    }
    if sc.native_digits {
        out = zenith_intl::money::to_arabic_indic(&out);
    }
    Some(out)
}

/// Exact base-10 rounding (half away from zero) on an unsigned digit string
/// with `frac_len` fractional digits, producing `(int_part, frac_part)` with
/// `target_prec` fractional digits.
fn round_decimal_digits_half_away(
    digits: &str,
    frac_len: usize,
    target_prec: usize,
) -> (String, String) {
    let mut buf: Vec<u8> = digits.bytes().collect();
    if frac_len > target_prec {
        let drop = frac_len - target_prec;
        let cut = buf.len().saturating_sub(drop);
        let round_up = buf.get(cut).copied().unwrap_or(b'0') >= b'5';
        buf.truncate(cut);
        if round_up {
            let mut carry = true;
            for b in buf.iter_mut().rev() {
                if !carry {
                    break;
                }
                if *b == b'9' {
                    *b = b'0';
                } else {
                    *b += 1;
                    carry = false;
                }
            }
            if carry {
                buf.insert(0, b'1');
            }
        }
    } else if target_prec > frac_len {
        buf.extend(std::iter::repeat_n(b'0', target_prec - frac_len));
    }
    let split = buf.len().saturating_sub(target_prec);
    let mut int_bytes = buf[..split].to_vec();
    let frac_bytes = buf[split..].to_vec();
    let first_nz = int_bytes.iter().position(|&b| b != b'0');
    let int_part = match first_nz {
        Some(idx) => {
            int_bytes.drain(..idx);
            String::from_utf8(int_bytes).unwrap_or_else(|_| "0".to_owned())
        }
        None => "0".to_owned(),
    };
    let frac_part = String::from_utf8(frac_bytes).unwrap_or_default();
    (int_part, frac_part)
}

fn apply_locale_grouping(digits: &str, loc: &zenith_intl::LocaleData) -> String {
    let primary = loc.primary_group as usize;
    let secondary = loc.secondary_group as usize;
    if primary == 0 || digits.len() <= primary {
        return digits.to_owned();
    }
    let bytes = digits.as_bytes();
    let mut chunks: Vec<&str> = Vec::new();
    let mut end = bytes.len();
    let first_start = end - primary;
    chunks.push(&digits[first_start..end]);
    end = first_start;
    let step = if secondary > 0 { secondary } else { primary };
    while end > 0 {
        let start = end.saturating_sub(step);
        chunks.push(&digits[start..end]);
        end = start;
    }
    chunks.reverse();
    chunks.join(loc.group_sep)
}

fn apply_numbers_to_formatted(formatted: String, fmt: &DataFormat, native_digits: bool) -> String {
    if native_digits && matches!(fmt, DataFormat::Number { .. } | DataFormat::Percent { .. }) {
        zenith_intl::money::to_arabic_indic(&formatted)
    } else {
        formatted
    }
}

fn format_expected_kind(fmt: &DataFormat) -> &'static str {
    match fmt {
        DataFormat::Currency { .. } => "currency",
        DataFormat::Percent { .. } => "percent",
        DataFormat::Number { .. } => "number",
        DataFormat::Date { .. } => "date",
    }
}

fn substitute_name_prop_opt(
    prop: &mut Option<PropertyValue>,
    sc: SubCtx<'_>,
    subject_id: &str,
    prop_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(pv) = prop else {
        return;
    };
    let PropertyValue::DataRef(path) = pv else {
        return;
    };
    if sc.mode == DataMode::Preview {
        match sc.ctx.get(path) {
            Some(value) => *pv = PropertyValue::Literal(value.to_owned()),
            None => diagnostics.push(missing_field_diag(subject_id, prop_name, path)),
        }
        return;
    }
    match check_delivery_scalar(sc, subject_id, prop_name, path) {
        Ok(value) => *pv = PropertyValue::Literal(value.to_owned()),
        Err(d) => diagnostics.push(d),
    }
}

/// Resolve a COLOR-typed property to a raw `PropertyValue::Literal` (parsed as
/// a color, never looked up as a token id).
fn substitute_color_prop_opt(
    prop: &mut Option<PropertyValue>,
    sc: SubCtx<'_>,
    subject_id: &str,
    prop_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if let Some(pv) = prop {
        substitute_color_prop(pv, sc, subject_id, prop_name, diagnostics);
    }
}

fn substitute_color_prop(
    pv: &mut PropertyValue,
    sc: SubCtx<'_>,
    subject_id: &str,
    prop_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let PropertyValue::DataRef(path) = pv else {
        return;
    };
    if sc.mode == DataMode::Preview {
        match sc.ctx.get(path) {
            Some(value) => *pv = PropertyValue::Literal(value.to_owned()),
            None => diagnostics.push(missing_field_diag(subject_id, prop_name, path)),
        }
        return;
    }
    let value = match check_delivery_scalar(sc, subject_id, prop_name, path) {
        Ok(v) => v,
        Err(d) => {
            diagnostics.push(d);
            return;
        }
    };
    if matches!(
        sc.ctx.value_kind(path),
        Some(DataValueKind::Bool | DataValueKind::Number)
    ) || crate::color::parse_color(value.trim()).is_none()
    {
        diagnostics.push(delivery_type_diag(
            subject_id,
            prop_name,
            path,
            "color",
            sc.row_index,
        ));
        return;
    }
    *pv = PropertyValue::Literal(value.to_owned());
}

fn substitute_dim_prop_opt(
    prop: &mut Option<PropertyValue>,
    sc: SubCtx<'_>,
    subject_id: &str,
    prop_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(pv) = prop else {
        return;
    };
    let PropertyValue::DataRef(path) = pv else {
        return;
    };
    if sc.mode == DataMode::Preview {
        match sc.ctx.get(path) {
            Some(value) => match parse_px(value) {
                Some(n) => *pv = PropertyValue::Dimension(px(n)),
                None => diagnostics.push(missing_field_diag(subject_id, prop_name, path)),
            },
            None => diagnostics.push(missing_field_diag(subject_id, prop_name, path)),
        }
        return;
    }
    let value = match check_delivery_scalar(sc, subject_id, prop_name, path) {
        Ok(v) => v,
        Err(d) => {
            diagnostics.push(d);
            return;
        }
    };
    if matches!(sc.ctx.value_kind(path), Some(DataValueKind::Bool)) {
        diagnostics.push(delivery_type_diag(
            subject_id,
            prop_name,
            path,
            "dimension",
            sc.row_index,
        ));
        return;
    }
    match parse_px(value) {
        Some(n) => *pv = PropertyValue::Dimension(px(n)),
        None => diagnostics.push(delivery_type_diag(
            subject_id,
            prop_name,
            path,
            "dimension",
            sc.row_index,
        )),
    }
}

fn parse_px(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    let num = trimmed.strip_suffix("px").unwrap_or(trimmed).trim();
    num.parse::<f64>().ok().filter(|n| n.is_finite())
}
