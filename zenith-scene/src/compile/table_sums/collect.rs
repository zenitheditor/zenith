//! AST traversal for sum requests, `verify-total`, and bound row data refs.

use std::collections::{BTreeMap, BTreeSet};

use zenith_core::{Diagnostic, Document, Node, TableNode, TableRow};

pub(super) fn extract_row_data_ref<'a>(
    table_id: &str,
    column: &str,
    row_num: usize,
    row: &'a TableRow,
    col_idx: usize,
) -> Result<&'a str, Diagnostic> {
    let Some(cell) = row.cells.get(col_idx) else {
        return Err(Diagnostic::error(
            "table.sum_invalid_value",
            format!(
                "table '{table_id}' column '{column}' row {row_num} has no cell at index {col_idx}"
            ),
            None,
            Some(table_id.to_owned()),
        ));
    };
    let mut found: Option<&'a str> = None;
    for child in &cell.children {
        if let Node::Text(t) = child {
            for span in &t.spans {
                if let Some(r) = span.data_ref.as_deref() {
                    if found.is_some() {
                        return Err(Diagnostic::error(
                            "table.sum_invalid_value",
                            format!(
                                "table '{table_id}' column '{column}' row {row_num} has multiple data-ref bindings"
                            ),
                            None,
                            Some(table_id.to_owned()),
                        ));
                    }
                    found = Some(r);
                }
            }
        }
    }
    found.ok_or_else(|| {
        Diagnostic::error(
            "table.sum_invalid_value",
            format!("table '{table_id}' column '{column}' row {row_num} has no data-ref binding"),
            None,
            Some(table_id.to_owned()),
        )
    })
}

fn component_has_sum_or_verify(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Field(f) => matches!(
            f.field_type.as_str(),
            "page-sum" | "running-sum" | "carried-sum"
        ),
        Node::Table(t) => {
            t.verify_total.is_some()
                || t.rows.iter().any(|r| {
                    r.cells
                        .iter()
                        .any(|c| component_has_sum_or_verify(&c.children))
                })
        }
        Node::Frame(f) => component_has_sum_or_verify(&f.children),
        Node::Group(g) => component_has_sum_or_verify(&g.children),
        Node::Unknown(u) => component_has_sum_or_verify(&u.children),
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
        | Node::Toc(_)
        | Node::Footnote(_)
        | Node::Shape(_)
        | Node::Connector(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_) => false,
    })
}

pub(super) fn collect_sum_requests(
    doc: &Document,
    nodes: &[Node],
    reqs: &mut BTreeSet<(String, String)>,
    verify_targets: &mut Vec<(String, String)>,
    seen_flows: &mut BTreeMap<String, (String, String)>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for node in nodes {
        match node {
            Node::Field(f) => {
                if matches!(
                    f.field_type.as_str(),
                    "page-sum" | "running-sum" | "carried-sum"
                ) {
                    match (f.target.as_deref(), f.column.as_deref()) {
                        (Some(t), Some(c)) => {
                            reqs.insert((t.to_owned(), c.to_owned()));
                        }
                        _ => {
                            diagnostics.push(Diagnostic::error(
                                "table.sum_invalid_value",
                                format!(
                                    "field '{}': '{}' requires both target=\"<table-id>\" and column=\"<index>\"",
                                    f.id, f.field_type
                                ),
                                f.source_span,
                                Some(f.id.clone()),
                            ));
                        }
                    }
                }
            }
            Node::Table(t) => {
                if let Some(vt) = t.verify_total.as_deref() {
                    match t.flows.as_deref() {
                        None => verify_targets.push((t.id.clone(), vt.to_owned())),
                        Some(fid) => match seen_flows.get(fid) {
                            None => {
                                seen_flows.insert(fid.to_owned(), (t.id.clone(), vt.to_owned()));
                                verify_targets.push((t.id.clone(), vt.to_owned()));
                            }
                            Some((_, prev_vt)) if prev_vt == vt => {}
                            Some((prev_id, prev_vt)) => {
                                diagnostics.push(Diagnostic::error(
                                    "table.verify_total_mismatch",
                                    format!(
                                        "flow '{fid}': conflicting verify-total between table '{prev_id}' ({prev_vt:?}) and table '{}' ({vt:?})",
                                        t.id
                                    ),
                                    t.source_span,
                                    Some(t.id.clone()),
                                ));
                            }
                        },
                    }
                }
                for row in &t.rows {
                    for cell in &row.cells {
                        collect_sum_requests(
                            doc,
                            &cell.children,
                            reqs,
                            verify_targets,
                            seen_flows,
                            diagnostics,
                        );
                    }
                }
            }
            Node::Frame(f) => collect_sum_requests(
                doc,
                &f.children,
                reqs,
                verify_targets,
                seen_flows,
                diagnostics,
            ),
            Node::Group(g) => collect_sum_requests(
                doc,
                &g.children,
                reqs,
                verify_targets,
                seen_flows,
                diagnostics,
            ),
            Node::Unknown(u) => collect_sum_requests(
                doc,
                &u.children,
                reqs,
                verify_targets,
                seen_flows,
                diagnostics,
            ),
            Node::Instance(inst) => {
                if let Some(comp_id) = inst.component.as_deref()
                    && let Some(comp) = doc.components.iter().find(|c| c.id == comp_id)
                    && component_has_sum_or_verify(&comp.children)
                {
                    diagnostics.push(Diagnostic::error(
                        "table.sum_invalid_value",
                        format!(
                            "instance '{}' references component '{comp_id}' containing a table sum field or verify-total, which is not supported inside component instances",
                            inst.id
                        ),
                        inst.source_span,
                        Some(inst.id.clone()),
                    ));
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

pub(super) fn find_table_on_page<'a>(nodes: &'a [Node], target_id: &str) -> Option<&'a TableNode> {
    for node in nodes {
        match node {
            Node::Table(t) if t.id == target_id => return Some(t),
            Node::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        if let Some(found) = find_table_on_page(&cell.children, target_id) {
                            return Some(found);
                        }
                    }
                }
            }
            Node::Frame(f) => {
                if let Some(found) = find_table_on_page(&f.children, target_id) {
                    return Some(found);
                }
            }
            Node::Group(g) => {
                if let Some(found) = find_table_on_page(&g.children, target_id) {
                    return Some(found);
                }
            }
            Node::Unknown(u) => {
                if let Some(found) = find_table_on_page(&u.children, target_id) {
                    return Some(found);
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
    None
}

pub(super) fn find_flow_table_id_on_page<'a>(
    nodes: &'a [Node],
    source_table_id: &str,
    flow_id: &str,
) -> Option<&'a TableNode> {
    for node in nodes {
        match node {
            Node::Table(t) if t.id == source_table_id || t.flows.as_deref() == Some(flow_id) => {
                return Some(t);
            }
            Node::Frame(f) => {
                if let Some(found) =
                    find_flow_table_id_on_page(&f.children, source_table_id, flow_id)
                {
                    return Some(found);
                }
            }
            Node::Group(g) => {
                if let Some(found) =
                    find_flow_table_id_on_page(&g.children, source_table_id, flow_id)
                {
                    return Some(found);
                }
            }
            Node::Unknown(u) => {
                if let Some(found) =
                    find_flow_table_id_on_page(&u.children, source_table_id, flow_id)
                {
                    return Some(found);
                }
            }
            Node::Table(_)
            | Node::Rect(_)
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
    None
}
