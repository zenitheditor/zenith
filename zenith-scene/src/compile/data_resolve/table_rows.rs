//! Table row expansion (`repeat`, `group-by`, `group-header`, `group-footer`)
//! and stable child node-id suffixing.

use std::collections::{BTreeMap, BTreeSet};

use zenith_core::{
    DataContext, DataMode, DataValueKind, Diagnostic, GroupRowKind, GroupRowSource, Node, TableRow,
};

use super::super::util::estimated_row_bytes;
use super::delivery::{
    SubCtx, delivery_missing_field_diag, delivery_missing_list_diag, delivery_null_diag,
    delivery_type_diag, missing_field_diag,
};
use super::substitute::substitute_cell;

#[derive(Clone, Copy)]
struct TableExpandCtx<'a> {
    table_id: &'a str,
    list_key: &'a str,
    base: SubCtx<'a>,
    src_indices: Option<&'a [usize]>,
}

#[derive(Clone, Copy)]
struct GroupChunkCtx<'a> {
    group_index: usize,
    group_suffix: &'a str,
    first_pos: usize,
    first_orig: usize,
    first_map: &'a BTreeMap<String, String>,
}

#[derive(Clone, Copy)]
struct RecordRow<'a> {
    pos: usize,
    orig_idx: usize,
    row_map: &'a BTreeMap<String, String>,
}

struct ExpandOut<'a> {
    scoped_data: DataContext,
    next_group_index: usize,
    expanded: Vec<TableRow>,
    diagnostics: &'a mut Vec<Diagnostic>,
}

/// Expand all `row` entries of one table in source order.
///
/// `next_group_index` is declared once per table so multiple grouped `repeat`
/// blocks in the same table receive disjoint `group_index` values and `__g<n>`
/// child-id suffixes.
pub(super) fn expand_table_rows(
    table_id: &str,
    raw_rows: Vec<TableRow>,
    ctx: SubCtx<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<TableRow> {
    // Only a repeat reads the scoped copy of the data.
    let has_repeat = raw_rows.iter().any(|r| r.repeat.is_some());
    let mut iter = raw_rows.into_iter().peekable();
    let mut out = ExpandOut {
        scoped_data: if has_repeat {
            clone_scoped_base(ctx.ctx)
        } else {
            DataContext::default()
        },
        next_group_index: 0,
        expanded: Vec::with_capacity(0),
        diagnostics,
    };

    while let Some(mut row) = iter.next() {
        let mut group_headers: Vec<TableRow> = Vec::new();
        let mut group_footers: Vec<TableRow> = Vec::new();

        if let Some(hdr_key) = row.group_header.clone()
            && !hdr_key.is_empty()
        {
            group_headers.push(row);
            while iter
                .peek()
                .is_some_and(|r| r.group_header.as_deref() == Some(hdr_key.as_str()))
            {
                if let Some(h) = iter.next() {
                    group_headers.push(h);
                }
            }
            if iter.peek().is_some_and(|r| {
                r.repeat.as_deref() == Some(hdr_key.as_str()) && r.group_by.is_some()
            }) && let Some(rep) = iter.next()
            {
                row = rep;
            } else {
                for mut hdr in group_headers {
                    for cell in &mut hdr.cells {
                        substitute_cell(cell, ctx, table_id, out.diagnostics);
                    }
                    out.expanded.push(hdr);
                }
                continue;
            }
        }

        if let Some(rep_key) = row.repeat.clone()
            && row.group_by.is_some()
        {
            while iter
                .peek()
                .is_some_and(|r| r.group_footer.as_deref() == Some(rep_key.as_str()))
            {
                if let Some(f) = iter.next() {
                    group_footers.push(f);
                }
            }
        }

        let Some(key) = row.repeat.as_deref() else {
            for cell in &mut row.cells {
                substitute_cell(cell, ctx, table_id, out.diagnostics);
            }
            out.expanded.push(row);
            continue;
        };

        report_list_item_errors(table_id, key, ctx, out.diagnostics);

        match ctx.ctx.get_rows(key) {
            None => {
                report_missing_list(table_id, key, ctx, out.diagnostics);
                for cell in &mut row.cells {
                    substitute_cell(cell, ctx, table_id, out.diagnostics);
                }
                out.expanded.push(row);
            }
            Some(&[]) => {}
            Some(row_slice) => {
                let tctx = TableExpandCtx {
                    table_id,
                    list_key: key,
                    base: ctx,
                    src_indices: ctx.ctx.row_source_indices.get(key).map(Vec::as_slice),
                };

                if let Some(group_by) = row.group_by.as_deref()
                    && !group_by.is_empty()
                {
                    expand_grouped_rows(
                        tctx,
                        group_by,
                        &row,
                        (&group_headers, &group_footers),
                        row_slice,
                        &mut out,
                    );
                } else {
                    let row_bytes = estimated_row_bytes(&row);
                    for (pos, row_map) in row_slice.iter().enumerate() {
                        if !ctx.budget.proceed() || !ctx.budget.charge(row_bytes) {
                            break;
                        }
                        let rec = RecordRow {
                            pos,
                            orig_idx: orig_row_index(tctx.src_indices, pos),
                            row_map,
                        };
                        let expanded_row = expand_record_row(tctx, &row, rec, None, &mut out);
                        out.expanded.push(expanded_row);
                    }
                }
            }
        }
    }

    out.expanded
}

fn orig_row_index(src_indices: Option<&[usize]>, pos: usize) -> usize {
    src_indices.and_then(|v| v.get(pos).copied()).unwrap_or(pos)
}

fn clone_scoped_base(base: &DataContext) -> DataContext {
    DataContext {
        fields: BTreeMap::new(),
        arrays: base.arrays.clone(),
        rows: base.rows.clone(),
        null_fields: BTreeSet::new(),
        value_kinds: BTreeMap::new(),
        null_row_fields: base.null_row_fields.clone(),
        row_value_kinds: base.row_value_kinds.clone(),
        null_array_items: base.null_array_items.clone(),
        array_item_kinds: base.array_item_kinds.clone(),
        row_source_indices: base.row_source_indices.clone(),
        list_item_errors: base.list_item_errors.clone(),
    }
}

fn row_sub_ctx<'a>(scoped_data: &'a DataContext, base: SubCtx<'a>, orig_idx: usize) -> SubCtx<'a> {
    SubCtx {
        ctx: scoped_data,
        mode: base.mode,
        row_index: Some(orig_idx),
        in_row: true,
        numbers: base.numbers,
        doc_locale: base.doc_locale,
        native_digits: base.native_digits,
        budget: base.budget,
    }
}

fn report_list_item_errors(
    table_id: &str,
    key: &str,
    ctx: SubCtx<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if ctx.mode == DataMode::Delivery
        && let Some(errors) = ctx.ctx.list_item_errors.get(key)
    {
        for &(orig_idx, kind) in errors {
            let elem_path = format!("{key}[{orig_idx}]");
            if kind == DataValueKind::Null {
                diagnostics.push(delivery_null_diag(
                    table_id,
                    "row.repeat",
                    &elem_path,
                    Some(orig_idx),
                ));
            } else {
                diagnostics.push(delivery_type_diag(
                    table_id,
                    "row.repeat",
                    &elem_path,
                    "object row",
                    Some(orig_idx),
                ));
            }
        }
    }
}

fn report_missing_list(
    table_id: &str,
    key: &str,
    ctx: SubCtx<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if ctx.mode == DataMode::Delivery {
        if ctx.ctx.is_null(key) {
            diagnostics.push(delivery_null_diag(
                table_id,
                "row.repeat",
                key,
                ctx.row_index,
            ));
        } else if ctx.ctx.value_kind(key).is_some() {
            diagnostics.push(delivery_type_diag(
                table_id,
                "row.repeat",
                key,
                "list",
                ctx.row_index,
            ));
        } else {
            diagnostics.push(delivery_missing_list_diag(table_id, "row.repeat", key));
        }
    } else {
        diagnostics.push(missing_field_diag(table_id, "row.repeat", key));
    }
}

fn expand_grouped_rows(
    tctx: TableExpandCtx<'_>,
    group_by: &str,
    row_tpl: &TableRow,
    boundary: (&[TableRow], &[TableRow]),
    row_slice: &[BTreeMap<String, String>],
    out: &mut ExpandOut<'_>,
) {
    let (group_headers, group_footers) = boundary;
    let path = format!("item.{group_by}");
    let mut group_keys: Vec<String> = Vec::with_capacity(row_slice.len());
    for (pos, row_map) in row_slice.iter().enumerate() {
        let orig_idx = orig_row_index(tctx.src_indices, pos);
        let is_null = tctx
            .base
            .ctx
            .null_row_fields
            .get(tctx.list_key)
            .and_then(|m| m.get(&pos))
            .is_some_and(|s| s.contains(group_by));
        if is_null {
            if tctx.base.mode == DataMode::Delivery {
                out.diagnostics.push(delivery_null_diag(
                    tctx.table_id,
                    "row.group-by",
                    &path,
                    Some(orig_idx),
                ));
            } else {
                out.diagnostics
                    .push(missing_field_diag(tctx.table_id, "row.group-by", &path));
            }
            group_keys.push(String::new());
        } else if let Some(val) = row_map.get(group_by) {
            group_keys.push(val.clone());
        } else {
            if tctx.base.mode == DataMode::Delivery {
                out.diagnostics.push(delivery_missing_field_diag(
                    tctx.table_id,
                    "row.group-by",
                    &path,
                    Some(orig_idx),
                ));
            } else {
                out.diagnostics
                    .push(missing_field_diag(tctx.table_id, "row.group-by", &path));
            }
            group_keys.push(String::new());
        }
    }

    let mut seen_group_keys: BTreeMap<&str, usize> = BTreeMap::new();
    let mut start_pos = 0usize;
    let budget = tctx.base.budget;
    let row_bytes = estimated_row_bytes(row_tpl);
    for chunk in group_keys.chunk_by(|a, b| a == b) {
        let Some(gkey) = chunk.first().map(String::as_str) else {
            continue;
        };
        let end_pos = start_pos + chunk.len();
        let first_orig = orig_row_index(tctx.src_indices, start_pos);
        if let Some(&prev_orig) = seen_group_keys.get(gkey) {
            out.diagnostics.push(Diagnostic::warning(
                "table.group_not_contiguous",
                format!(
                    "table '{}': group value first seen at record {prev_orig} reappears at record {first_orig} and will produce a second subtotal",
                    tctx.table_id
                ),
                row_tpl.source_span,
                Some(tctx.table_id.to_owned()),
            ));
        } else {
            seen_group_keys.insert(gkey, first_orig);
        }

        let group_index = out.next_group_index;
        out.next_group_index += 1;
        let group_suffix = format!("g{group_index}");

        if let Some(first_map) = row_slice.get(start_pos) {
            let gctx = GroupChunkCtx {
                group_index,
                group_suffix: &group_suffix,
                first_pos: start_pos,
                first_orig,
                first_map,
            };
            expand_group_boundary_rows(tctx, gctx, GroupRowKind::Header, group_headers, out);
        }

        for (offset, row_map) in row_slice
            .get(start_pos..end_pos)
            .unwrap_or(&[])
            .iter()
            .enumerate()
        {
            if !budget.proceed() || !budget.charge(row_bytes) {
                return;
            }
            let pos = start_pos + offset;
            let rec = RecordRow {
                pos,
                orig_idx: orig_row_index(tctx.src_indices, pos),
                row_map,
            };
            let group_src = Some(GroupRowSource {
                list_key: tctx.list_key.to_owned(),
                group_index,
                kind: GroupRowKind::Record,
            });
            let expanded_row = expand_record_row(tctx, row_tpl, rec, group_src, out);
            out.expanded.push(expanded_row);
        }

        if let Some(first_map) = row_slice.get(start_pos) {
            let gctx = GroupChunkCtx {
                group_index,
                group_suffix: &group_suffix,
                first_pos: start_pos,
                first_orig,
                first_map,
            };
            expand_group_boundary_rows(tctx, gctx, GroupRowKind::Footer, group_footers, out);
        }

        start_pos = end_pos;
    }
}

fn expand_group_boundary_rows(
    tctx: TableExpandCtx<'_>,
    gctx: GroupChunkCtx<'_>,
    kind: GroupRowKind,
    templates: &[TableRow],
    out: &mut ExpandOut<'_>,
) {
    if templates.is_empty() {
        return;
    }
    populate_row_scope(
        &mut out.scoped_data,
        tctx.base,
        tctx.list_key,
        gctx.first_pos,
        gctx.first_map,
    );
    let first_sc = row_sub_ctx(&out.scoped_data, tctx.base, gctx.first_orig);
    let budget = tctx.base.budget;
    for tpl in templates {
        if !budget.proceed() || !budget.charge(estimated_row_bytes(tpl)) {
            return;
        }
        let mut cloned = tpl.clone();
        match kind {
            GroupRowKind::Header => cloned.group_header = None,
            GroupRowKind::Footer => cloned.group_footer = None,
            GroupRowKind::Record => {}
        }
        cloned.group_source = Some(GroupRowSource {
            list_key: tctx.list_key.to_owned(),
            group_index: gctx.group_index,
            kind,
        });
        for cell in &mut cloned.cells {
            for child in &mut cell.children {
                suffix_node_id_str(child, gctx.group_suffix);
            }
            substitute_cell(cell, first_sc, tctx.table_id, out.diagnostics);
        }
        out.expanded.push(cloned);
    }
}

fn expand_record_row(
    tctx: TableExpandCtx<'_>,
    row_tpl: &TableRow,
    rec: RecordRow<'_>,
    group_source: Option<GroupRowSource>,
    out: &mut ExpandOut<'_>,
) -> TableRow {
    let mut cloned = row_tpl.clone();
    cloned.repeat = None;
    cloned.group_by = None;
    cloned.repeat_source = Some((tctx.list_key.to_owned(), rec.orig_idx));
    cloned.group_source = group_source;
    populate_row_scope(
        &mut out.scoped_data,
        tctx.base,
        tctx.list_key,
        rec.pos,
        rec.row_map,
    );
    let row_sc = row_sub_ctx(&out.scoped_data, tctx.base, rec.orig_idx);
    for cell in &mut cloned.cells {
        for child in &mut cell.children {
            suffix_node_id(child, rec.pos);
        }
        substitute_cell(cell, row_sc, tctx.table_id, out.diagnostics);
    }
    cloned
}

fn populate_row_scope(
    scoped_data: &mut DataContext,
    ctx: SubCtx<'_>,
    key: &str,
    pos: usize,
    row_map: &BTreeMap<String, String>,
) {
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
    if let Some(nulls) = ctx.ctx.null_row_fields.get(key).and_then(|m| m.get(&pos)) {
        for col in nulls {
            scoped_data.null_fields.insert(format!("item.{col}"));
            if !ctx.ctx.fields.contains_key(col) {
                scoped_data.null_fields.insert(col.clone());
            }
        }
    }
    if let Some(kinds) = ctx.ctx.row_value_kinds.get(key).and_then(|m| m.get(&pos)) {
        for (col, &kind) in kinds {
            scoped_data.value_kinds.insert(format!("item.{col}"), kind);
            if !ctx.ctx.value_kinds.contains_key(col) {
                scoped_data.value_kinds.insert(col.clone(), kind);
            }
        }
    }
}

fn suffix_node_id(node: &mut Node, idx: usize) {
    let suffix = idx.to_string();
    suffix_node_id_str(node, &suffix);
}

fn suffix_node_id_str(node: &mut Node, suffix: &str) {
    match node {
        Node::Rect(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Ellipse(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Line(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Text(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Code(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Image(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Polygon(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Polyline(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Path(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Instance(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Field(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Footnote(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Toc(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Shape(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Connector(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Chart(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Light(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Mesh(n) => n.id = format!("{}__{suffix}", n.id),
        Node::Frame(n) => {
            n.id = format!("{}__{suffix}", n.id);
            for child in &mut n.children {
                suffix_node_id_str(child, suffix);
            }
        }
        Node::Group(n) => {
            n.id = format!("{}__{suffix}", n.id);
            for child in &mut n.children {
                suffix_node_id_str(child, suffix);
            }
        }
        Node::Pattern(n) => {
            n.id = format!("{}__{suffix}", n.id);
            suffix_node_id_str(&mut n.motif, suffix);
        }
        Node::Table(n) => {
            n.id = format!("{}__{suffix}", n.id);
            for row in &mut n.rows {
                for cell in &mut row.cells {
                    for child in &mut cell.children {
                        suffix_node_id_str(child, suffix);
                    }
                }
            }
        }
        Node::Unknown(n) => {
            if let Some(id) = &mut n.id {
                *id = format!("{id}__{suffix}");
            }
            for child in &mut n.children {
                suffix_node_id_str(child, suffix);
            }
        }
    }
}
