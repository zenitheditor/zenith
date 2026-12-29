//! AST traversal for table aggregates, `verify` rules, and `field type="aggregate"`.

use std::collections::{BTreeMap, BTreeSet};

use zenith_core::{
    AggregateOp, Diagnostic, Document, GroupRowKind, Node, TableAggregate, TableNode, TableVerify,
};

/// All aggregate and verify declarations gathered from a document.
#[derive(Default)]
pub(super) struct CollectedAggregates {
    /// Declared aggregates keyed by `(table_id, agg_id)`.
    pub(super) aggregates: BTreeMap<(String, String), TableAggregate>,
    /// All verify rules `(table_id, verify)`.
    pub(super) verifies: Vec<(String, TableVerify)>,
    /// Every `field type="aggregate"` reference.
    pub(super) field_refs: Vec<FieldRef>,
    /// Seen flow IDs to avoid double-checking continuation clones.
    seen_flows: BTreeSet<String>,
}

/// A `field type="aggregate"` reference on a page or inside a master.
pub(super) struct FieldRef {
    pub(super) field_id: String,
    pub(super) table_id: String,
    pub(super) agg_id: String,
    pub(super) scope: Option<String>,
    pub(super) page_idx: usize,
    /// `Some(master_id)` when declared inside a master; `None` when placed directly on a page.
    pub(super) master_id: Option<String>,
    pub(super) span: Option<zenith_core::Span>,
    /// `Some(table_id)` when the field sits inside a group header or footer row
    /// of that table.
    pub(super) in_group_row_table: Option<String>,
}

fn component_has_aggregate(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Field(f) => f.field_type == "aggregate",
        Node::Table(t) => {
            !t.aggregates.is_empty()
                || !t.verifies.is_empty()
                || t.rows
                    .iter()
                    .any(|r| r.cells.iter().any(|c| component_has_aggregate(&c.children)))
        }
        Node::Frame(f) => component_has_aggregate(&f.children),
        Node::Group(g) => component_has_aggregate(&g.children),
        Node::Unknown(u) => component_has_aggregate(&u.children),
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

pub(super) fn collect_aggregates(
    doc: &Document,
    page_idx: usize,
    master_id: Option<&str>,
    nodes: &[Node],
    out: &mut CollectedAggregates,
    diagnostics: &mut Vec<Diagnostic>,
) {
    collect_aggregates_inner(doc, page_idx, master_id, None, nodes, out, diagnostics);
}

fn collect_aggregates_inner(
    doc: &Document,
    page_idx: usize,
    master_id: Option<&str>,
    in_group_row_table: Option<&str>,
    nodes: &[Node],
    out: &mut CollectedAggregates,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for node in nodes {
        match node {
            Node::Field(f) if f.field_type == "aggregate" => {
                if let Some((t, a)) = f.target.as_deref().and_then(|t| t.split_once('.'))
                    && !t.is_empty()
                    && !a.is_empty()
                {
                    out.field_refs.push(FieldRef {
                        field_id: f.id.clone(),
                        table_id: t.to_owned(),
                        agg_id: a.to_owned(),
                        scope: f.scope.clone(),
                        page_idx,
                        master_id: master_id.map(str::to_owned),
                        span: f.source_span,
                        in_group_row_table: in_group_row_table.map(str::to_owned),
                    });
                } else {
                    let loc = match master_id {
                        Some(mid) => format!("master '{mid}' field '{}'", f.id),
                        None => format!("field '{}'", f.id),
                    };
                    diagnostics.push(Diagnostic::error(
                        "table.sum_invalid_value",
                        format!(
                            "{loc}: type=\"aggregate\" requires target=\"<table>.<aggregate>\""
                        ),
                        f.source_span,
                        Some(f.id.clone()),
                    ));
                }
            }
            Node::Table(t) => {
                let is_source = match t.flows.as_deref() {
                    None => true,
                    Some(fid) => out.seen_flows.insert(fid.to_owned()),
                };
                if is_source {
                    for agg in &t.aggregates {
                        match agg.op {
                            AggregateOp::Sum
                            | AggregateOp::First
                            | AggregateOp::Last
                            | AggregateOp::Min
                            | AggregateOp::Max => {
                                if agg.field.as_deref().is_none_or(str::is_empty) {
                                    diagnostics.push(Diagnostic::error(
                                        "table.sum_invalid_value",
                                        format!(
                                            "table '{}' aggregate '{}': op=\"{}\" requires a field name",
                                            t.id,
                                            agg.id,
                                            agg.op.as_str()
                                        ),
                                        agg.source_span,
                                        Some(t.id.clone()),
                                    ));
                                }
                            }
                            AggregateOp::Count => {
                                if agg.field.is_some() {
                                    diagnostics.push(Diagnostic::error(
                                        "table.sum_invalid_value",
                                        format!(
                                            "table '{}' aggregate '{}': op=\"count\" does not take a field attribute",
                                            t.id, agg.id
                                        ),
                                        agg.source_span,
                                        Some(t.id.clone()),
                                    ));
                                }
                            }
                        }
                        let key = (t.id.clone(), agg.id.clone());
                        if let std::collections::btree_map::Entry::Vacant(e) =
                            out.aggregates.entry(key)
                        {
                            e.insert(agg.clone());
                        } else {
                            diagnostics.push(Diagnostic::error(
                                "id.duplicate",
                                format!(
                                    "table '{}' declares duplicate aggregate id '{}'",
                                    t.id, agg.id
                                ),
                                agg.source_span,
                                Some(t.id.clone()),
                            ));
                        }
                    }
                    for v in &t.verifies {
                        out.verifies.push((t.id.clone(), v.clone()));
                    }
                }
                for row in &t.rows {
                    let row_group_table = row
                        .group_source
                        .as_ref()
                        .filter(|g| matches!(g.kind, GroupRowKind::Header | GroupRowKind::Footer))
                        .map(|_| t.id.as_str())
                        .or_else(|| {
                            (row.group_header.is_some() || row.group_footer.is_some())
                                .then_some(t.id.as_str())
                        });
                    for cell in &row.cells {
                        collect_aggregates_inner(
                            doc,
                            page_idx,
                            master_id,
                            row_group_table,
                            &cell.children,
                            out,
                            diagnostics,
                        );
                    }
                }
            }
            Node::Frame(f) => {
                collect_aggregates_inner(
                    doc,
                    page_idx,
                    master_id,
                    in_group_row_table,
                    &f.children,
                    out,
                    diagnostics,
                );
            }
            Node::Group(g) => {
                collect_aggregates_inner(
                    doc,
                    page_idx,
                    master_id,
                    in_group_row_table,
                    &g.children,
                    out,
                    diagnostics,
                );
            }
            Node::Unknown(u) => {
                collect_aggregates_inner(
                    doc,
                    page_idx,
                    master_id,
                    in_group_row_table,
                    &u.children,
                    out,
                    diagnostics,
                );
            }
            Node::Instance(inst) => {
                if let Some(comp_id) = inst.component.as_deref()
                    && let Some(comp) = doc.components.iter().find(|c| c.id == comp_id)
                    && component_has_aggregate(&comp.children)
                {
                    diagnostics.push(Diagnostic::error(
                        "table.sum_invalid_value",
                        format!(
                            "instance '{}' references component '{comp_id}' containing a table aggregate or verify, which is not supported inside component instances",
                            inst.id
                        ),
                        inst.source_span,
                        Some(inst.id.clone()),
                    ));
                }
            }
            Node::Field(_)
            | Node::Rect(_)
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

pub(super) fn find_flow_table_on_page<'a>(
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
                if let Some(found) = find_flow_table_on_page(&f.children, source_table_id, flow_id)
                {
                    return Some(found);
                }
            }
            Node::Group(g) => {
                if let Some(found) = find_flow_table_on_page(&g.children, source_table_id, flow_id)
                {
                    return Some(found);
                }
            }
            Node::Unknown(u) => {
                if let Some(found) = find_flow_table_on_page(&u.children, source_table_id, flow_id)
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
