//! Component reachability walk shared by field discovery, data substitution,
//! and Delivery link validation (cycle-safe across local and imported docs).

use std::collections::{BTreeMap, BTreeSet};

use zenith_core::{Document, Node};

use super::super::imports::ImportGraph;

/// Components reachable from a document's pages and masters.
#[derive(Debug, Default)]
pub(in crate::compile) struct ReachableSet {
    pub(in crate::compile) local_components: BTreeSet<String>,
    pub(in crate::compile) imported_components: BTreeMap<String, BTreeSet<String>>,
}

/// Strip an optional `"component."` prefix from an import fragment target.
fn normalize_component_id(raw: &str) -> &str {
    raw.strip_prefix("component.").unwrap_or(raw)
}

/// Compute all local and imported components reachable from `doc.body.pages`
/// and `doc.masters`, following `Node::Instance` references transitively with
/// cycle protection.
pub(in crate::compile) fn compute_reachable(
    doc: &Document,
    imports: Option<&ImportGraph<'_>>,
) -> ReachableSet {
    let mut set = ReachableSet::default();
    let mut queue: Vec<(Option<String>, String)> = Vec::new();

    for page in &doc.body.pages {
        for node in &page.children {
            collect_instance_refs(node, None, &mut set, &mut queue);
        }
    }
    for master in &doc.masters {
        for node in &master.children {
            collect_instance_refs(node, None, &mut set, &mut queue);
        }
    }

    while let Some((origin_import, comp_id)) = queue.pop() {
        let target_doc: Option<&Document> = match origin_import.as_deref() {
            None => Some(doc),
            Some(imp_id) => {
                imports.and_then(|g| g.documents().find(|(id, _)| *id == imp_id).map(|(_, d)| d))
            }
        };
        let Some(tdoc) = target_doc else {
            continue;
        };
        let Some(comp) = tdoc.components.iter().find(|c| c.id == comp_id) else {
            continue;
        };
        for child in &comp.children {
            collect_instance_refs(child, origin_import.as_deref(), &mut set, &mut queue);
        }
    }

    set
}

fn collect_instance_refs(
    node: &Node,
    current_import: Option<&str>,
    set: &mut ReachableSet,
    queue: &mut Vec<(Option<String>, String)>,
) {
    match node {
        Node::Instance(inst) => {
            if let Some(src) = inst.source.as_deref() {
                if let Some((imp_id, target)) = src.split_once('#') {
                    let comp_id = normalize_component_id(target);
                    let entry = set
                        .imported_components
                        .entry(imp_id.to_owned())
                        .or_default();
                    if entry.insert(comp_id.to_owned()) {
                        queue.push((Some(imp_id.to_owned()), comp_id.to_owned()));
                    }
                }
            } else if let Some(comp_id) = inst.component.as_deref() {
                match current_import {
                    None => {
                        if set.local_components.insert(comp_id.to_owned()) {
                            queue.push((None, comp_id.to_owned()));
                        }
                    }
                    Some(imp_id) => {
                        let entry = set
                            .imported_components
                            .entry(imp_id.to_owned())
                            .or_default();
                        if entry.insert(comp_id.to_owned()) {
                            queue.push((Some(imp_id.to_owned()), comp_id.to_owned()));
                        }
                    }
                }
            }
        }
        Node::Frame(n) => {
            for child in &n.children {
                collect_instance_refs(child, current_import, set, queue);
            }
        }
        Node::Group(n) => {
            for child in &n.children {
                collect_instance_refs(child, current_import, set, queue);
            }
        }
        Node::Table(n) => {
            for row in &n.rows {
                for cell in &row.cells {
                    for child in &cell.children {
                        collect_instance_refs(child, current_import, set, queue);
                    }
                }
            }
        }
        Node::Pattern(n) => collect_instance_refs(&n.motif, current_import, set, queue),
        Node::Unknown(n) => {
            for child in &n.children {
                collect_instance_refs(child, current_import, set, queue);
            }
        }
        Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Text(_)
        | Node::Code(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Image(_)
        | Node::Field(_)
        | Node::Footnote(_)
        | Node::Toc(_)
        | Node::Shape(_)
        | Node::Connector(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_) => {}
    }
}
