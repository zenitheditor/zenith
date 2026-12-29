//! Strict Delivery-mode validation helpers, error diagnostics, and
//! post-substitution / post-markdown link validation.
//!
//! Invariant: diagnostic messages in this module NEVER include data values or
//! raw URLs (they may contain secrets such as password-reset tokens). Field
//! paths, node ids, and original list/row indices only.

use std::collections::BTreeMap;

use zenith_core::RenderBudget;
use zenith_core::{
    DataContext, DataMode, DataValueKind, Diagnostic, Document, LinkPolicy, MdBlock, Node, TextSpan,
};

use super::super::markdown_resolve::MdBlockMap;

#[derive(Clone, Copy)]
pub(super) struct SubCtx<'a> {
    pub(super) ctx: &'a DataContext,
    pub(super) mode: DataMode,
    pub(super) row_index: Option<usize>,
    /// True while inside a repeated table row so `item.*` misses never fall
    /// back to outer scalar fields in `Delivery`.
    pub(super) in_row: bool,
    /// Document-level numbering system (`auto` | `latn` | `native`).
    pub(super) numbers: zenith_intl::NumberingSystem,
    /// Document-level BCP 47 locale fallback for formatted spans without their own `locale`.
    pub(super) doc_locale: Option<&'a str>,
    /// Single resolved document-level flag from `util::doc_uses_native_digits`.
    pub(super) native_digits: bool,
    /// Cooperative time/memory budget for row-repeat expansion.
    pub(super) budget: &'a RenderBudget<'a>,
}

/// Check a scalar lookup in `Delivery` mode before accepting a string value.
pub(super) fn check_delivery_scalar<'a>(
    sc: SubCtx<'a>,
    subject_id: &str,
    prop_name: &str,
    path: &str,
) -> Result<&'a str, Diagnostic> {
    if sc.ctx.is_null(path) {
        return Err(delivery_null_diag(
            subject_id,
            prop_name,
            path,
            sc.row_index,
        ));
    }
    if let Some(kind) = sc.ctx.value_kind(path) {
        match kind {
            DataValueKind::Null => {
                return Err(delivery_null_diag(
                    subject_id,
                    prop_name,
                    path,
                    sc.row_index,
                ));
            }
            DataValueKind::Array | DataValueKind::Object => {
                return Err(delivery_type_diag(
                    subject_id,
                    prop_name,
                    path,
                    "scalar",
                    sc.row_index,
                ));
            }
            DataValueKind::Bool | DataValueKind::Number | DataValueKind::String => {}
        }
    }
    if sc.in_row && path.starts_with("item.") && !sc.ctx.fields.contains_key(path) {
        return Err(delivery_missing_field_diag(
            subject_id,
            prop_name,
            path,
            sc.row_index,
        ));
    }
    sc.ctx
        .get(path)
        .ok_or_else(|| delivery_missing_field_diag(subject_id, prop_name, path, sc.row_index))
}

pub(super) fn missing_field_diag(subject_id: &str, prop_name: &str, path: &str) -> Diagnostic {
    Diagnostic::advisory(
        "data.missing_field",
        format!(
            "node '{subject_id}': property '{prop_name}' references data field \
             '{path}' which is not present in the data context (or is not a valid \
             value for this property); left unresolved"
        ),
        None,
        Some(subject_id.to_owned()),
    )
}

fn row_suffix(row_index: Option<usize>) -> String {
    match row_index {
        Some(idx) => format!(" (row {idx})"),
        None => String::new(),
    }
}

pub(super) fn delivery_missing_field_diag(
    subject_id: &str,
    prop_name: &str,
    path: &str,
    row_index: Option<usize>,
) -> Diagnostic {
    Diagnostic::error(
        "data.delivery_missing_field",
        format!(
            "node '{subject_id}'{}: property '{prop_name}' requires data field '{path}', which is missing",
            row_suffix(row_index)
        ),
        None,
        Some(subject_id.to_owned()),
    )
}

pub(super) fn delivery_missing_list_diag(
    subject_id: &str,
    prop_name: &str,
    path: &str,
) -> Diagnostic {
    Diagnostic::error(
        "data.delivery_missing_list",
        format!(
            "node '{subject_id}': property '{prop_name}' requires list field '{path}', which is missing"
        ),
        None,
        Some(subject_id.to_owned()),
    )
}

pub(super) fn delivery_null_diag(
    subject_id: &str,
    prop_name: &str,
    path: &str,
    row_index: Option<usize>,
) -> Diagnostic {
    Diagnostic::error(
        "data.delivery_null_value",
        format!(
            "node '{subject_id}'{}: property '{prop_name}' data field '{path}' is null",
            row_suffix(row_index)
        ),
        None,
        Some(subject_id.to_owned()),
    )
}

pub(super) fn delivery_type_diag(
    subject_id: &str,
    prop_name: &str,
    path: &str,
    expected: &str,
    row_index: Option<usize>,
) -> Diagnostic {
    Diagnostic::error(
        "data.delivery_invalid_type",
        format!(
            "node '{subject_id}'{}: property '{prop_name}' data field '{path}' does not have a valid {expected} value",
            row_suffix(row_index)
        ),
        None,
        Some(subject_id.to_owned()),
    )
}

pub(super) fn delivery_format_diag(
    subject_id: &str,
    path: &str,
    expected: &str,
    row_index: Option<usize>,
) -> Diagnostic {
    Diagnostic::error(
        "data.delivery_format_failed",
        format!(
            "node '{subject_id}'{}: data field '{path}' could not be formatted as {expected}",
            row_suffix(row_index)
        ),
        None,
        Some(subject_id.to_owned()),
    )
}

/// Validate every resolved and fixed `span.link` in `doc` (pages, masters, and
/// reachable components in `only_components`) against `policy` in Delivery mode.
/// Must run AFTER markdown resolution.
pub(in crate::compile) fn validate_document_links_reachable(
    doc: &Document,
    policy: &LinkPolicy,
    only_components: Option<&std::collections::BTreeSet<String>>,
    include_pages: bool,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if include_pages {
        for page in &doc.body.pages {
            for node in &page.children {
                validate_node_links(node, policy, diagnostics);
            }
        }
        for master in &doc.masters {
            for node in &master.children {
                validate_node_links(node, policy, diagnostics);
            }
        }
    }
    if let Some(ids) = only_components {
        for comp in &doc.components {
            if ids.contains(&comp.id) {
                for node in &comp.children {
                    validate_node_links(node, policy, diagnostics);
                }
            }
        }
    }
}

/// Validate every link carried inside parsed block-level markdown (`MdBlockMap`).
pub(in crate::compile) fn validate_md_blocks_links(
    md_blocks: &MdBlockMap,
    policy: &LinkPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let ordered: BTreeMap<&str, &[MdBlock]> = md_blocks
        .iter()
        .map(|(id, blocks)| (id.as_str(), blocks.as_slice()))
        .collect();
    for (node_id, blocks) in ordered {
        for block in blocks {
            let spans: &[TextSpan] = match block {
                MdBlock::Heading { spans, .. }
                | MdBlock::Paragraph { spans }
                | MdBlock::Blockquote { spans }
                | MdBlock::ListItem { spans, .. } => spans,
                MdBlock::CodeBlock { .. } | MdBlock::HorizontalRule => continue,
            };
            validate_spans_links(spans, node_id, policy, diagnostics);
        }
    }
}

fn validate_spans_links(
    spans: &[TextSpan],
    subject_id: &str,
    policy: &LinkPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for span in spans {
        let Some(url) = span.link.as_deref() else {
            continue;
        };
        if let Err(reason) = policy.validate_url(url) {
            let field_info = match span.link_ref.as_deref() {
                Some(path) => format!("link-ref '{path}'"),
                None => "fixed link".to_owned(),
            };
            diagnostics.push(Diagnostic::error(
                "link.invalid_url",
                format!(
                    "node '{subject_id}': {field_info} rejected ({})",
                    reason.as_str()
                ),
                None,
                Some(subject_id.to_owned()),
            ));
        }
    }
}

fn validate_node_links(node: &Node, policy: &LinkPolicy, diagnostics: &mut Vec<Diagnostic>) {
    match node {
        Node::Text(n) => validate_spans_links(&n.spans, &n.id, policy, diagnostics),
        Node::Footnote(n) => validate_spans_links(&n.spans, &n.id, policy, diagnostics),
        Node::Shape(n) => validate_spans_links(&n.spans, &n.id, policy, diagnostics),
        Node::Connector(n) => validate_spans_links(&n.spans, &n.id, policy, diagnostics),
        Node::Pattern(n) => validate_node_links(&n.motif, policy, diagnostics),
        Node::Frame(n) => {
            for child in &n.children {
                validate_node_links(child, policy, diagnostics);
            }
        }
        Node::Group(n) => {
            for child in &n.children {
                validate_node_links(child, policy, diagnostics);
            }
        }
        Node::Instance(n) => {
            for ov in &n.overrides {
                if let Some(spans) = &ov.spans {
                    validate_spans_links(spans, &n.id, policy, diagnostics);
                }
            }
        }
        Node::Table(n) => {
            for row in &n.rows {
                for cell in &row.cells {
                    for child in &cell.children {
                        validate_node_links(child, policy, diagnostics);
                    }
                }
            }
        }
        Node::Unknown(n) => {
            for child in &n.children {
                validate_node_links(child, policy, diagnostics);
            }
        }
        Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Code(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Image(_)
        | Node::Field(_)
        | Node::Toc(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_) => {}
    }
}
