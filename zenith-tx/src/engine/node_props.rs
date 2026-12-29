//! `set_node_token` and `set_span_text`: token-valued node properties
//! (corner radius and font) and the text of one span.

use zenith_core::{Diagnostic, Document, Node, PropertyValue, TextSpan};

use super::{clear_placeholder, find_node_any_mut, record_affected};

/// The token-valued node properties `set_node_token` writes, in their KDL
/// spelling.
pub const NODE_TOKEN_PROPERTIES: &[&str] = &["radius", "font-family", "font-size", "font-weight"];

/// The properties `set_node_token` writes on `node`, in
/// [`NODE_TOKEN_PROPERTIES`] order.
pub fn node_token_properties(node: &Node) -> Vec<&'static str> {
    let mut probe = node.clone();
    if let Some(children) = probe.children_mut() {
        children.clear();
    }
    NODE_TOKEN_PROPERTIES
        .iter()
        .copied()
        .filter(|p| slot(&mut probe, p).is_some())
        .collect()
}

/// The canonical spelling of `property`, or `None` when `set_node_token`
/// does not write it.
fn canonical(property: &str) -> Option<&'static str> {
    let hyphenated = property.replace('_', "-");
    NODE_TOKEN_PROPERTIES
        .iter()
        .copied()
        .find(|p| *p == hyphenated)
}

/// The slot of `property` (canonical) on `node`, or `None` for a kind
/// without it.
fn slot<'n>(node: &'n mut Node, property: &str) -> Option<&'n mut Option<PropertyValue>> {
    match property {
        "radius" => radius_mut(node),
        "font-family" => font_family_mut(node),
        "font-size" => font_size_mut(node),
        "font-weight" => font_weight_mut(node),
        _ => None,
    }
}

/// The corner radius of a node. A `light`'s `radius` is its reach, not a
/// corner, so it has none here.
fn radius_mut(node: &mut Node) -> Option<&mut Option<PropertyValue>> {
    match node {
        Node::Rect(n) => Some(&mut n.radius),
        Node::Frame(n) => Some(&mut n.radius),
        Node::Shape(n) => Some(&mut n.radius),
        Node::Pattern(n) => Some(&mut n.radius),
        Node::Chart(n) => Some(&mut n.radius),
        Node::Ellipse(_)
        | Node::Line(_)
        | Node::Text(_)
        | Node::Code(_)
        | Node::Group(_)
        | Node::Image(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Instance(_)
        | Node::Field(_)
        | Node::Toc(_)
        | Node::Footnote(_)
        | Node::Table(_)
        | Node::Connector(_)
        | Node::Light(_)
        | Node::Mesh(_)
        | Node::Unknown(_) => None,
    }
}

fn font_family_mut(node: &mut Node) -> Option<&mut Option<PropertyValue>> {
    match node {
        Node::Text(n) => Some(&mut n.font_family),
        Node::Code(n) => Some(&mut n.font_family),
        Node::Field(n) => Some(&mut n.font_family),
        Node::Footnote(n) => Some(&mut n.font_family),
        Node::Toc(n) => Some(&mut n.font_family),
        Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Frame(_)
        | Node::Group(_)
        | Node::Image(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Instance(_)
        | Node::Table(_)
        | Node::Shape(_)
        | Node::Connector(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_)
        | Node::Unknown(_) => None,
    }
}

fn font_size_mut(node: &mut Node) -> Option<&mut Option<PropertyValue>> {
    match node {
        Node::Text(n) => Some(&mut n.font_size),
        Node::Code(n) => Some(&mut n.font_size),
        Node::Field(n) => Some(&mut n.font_size),
        Node::Footnote(n) => Some(&mut n.font_size),
        Node::Toc(n) => Some(&mut n.font_size),
        Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Frame(_)
        | Node::Group(_)
        | Node::Image(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Instance(_)
        | Node::Table(_)
        | Node::Shape(_)
        | Node::Connector(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_)
        | Node::Unknown(_) => None,
    }
}

fn font_weight_mut(node: &mut Node) -> Option<&mut Option<PropertyValue>> {
    match node {
        Node::Text(n) => Some(&mut n.font_weight),
        Node::Code(n) => Some(&mut n.font_weight),
        Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Frame(_)
        | Node::Group(_)
        | Node::Image(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Instance(_)
        | Node::Field(_)
        | Node::Toc(_)
        | Node::Footnote(_)
        | Node::Table(_)
        | Node::Shape(_)
        | Node::Connector(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_)
        | Node::Unknown(_) => None,
    }
}

fn unknown_node(node_id: &str) -> Diagnostic {
    Diagnostic::error(
        "tx.unknown_node",
        format!("node {node_id:?} not found in document"),
        None,
        Some(node_id.to_owned()),
    )
}

/// Bind `property` of `node_id` to `token`, or remove it when `token` is
/// `None`. The post-apply validation checks the token's type.
pub(super) fn apply_set_node_token(
    node_id: &str,
    property: &str,
    token: Option<&str>,
    doc: &mut Document,
    diagnostics: &mut Vec<Diagnostic>,
    affected: &mut Vec<String>,
) {
    let Some(property) = canonical(property) else {
        diagnostics.push(Diagnostic::error(
            "tx.unsupported_property",
            format!(
                "set_node_token does not write {property:?}; use one of: {}",
                NODE_TOKEN_PROPERTIES.join(", ")
            ),
            None,
            Some(node_id.to_owned()),
        ));
        return;
    };
    let Some(node) = find_node_any_mut(doc, node_id) else {
        diagnostics.push(unknown_node(node_id));
        return;
    };
    let kind = node.kind_str();
    match slot(node, property) {
        Some(slot) => {
            *slot = token.map(|t| PropertyValue::TokenRef(t.to_owned()));
            record_affected(node_id, affected);
        }
        None => diagnostics.push(Diagnostic::error(
            "tx.unsupported_property",
            format!("{property} is not supported on a {kind} node"),
            None,
            Some(node_id.to_owned()),
        )),
    }
}

/// Replace the text of span `index` of `node_id` (a `text` or `shape`).
pub(super) fn apply_set_span_text(
    node_id: &str,
    index: usize,
    text: &str,
    doc: &mut Document,
    diagnostics: &mut Vec<Diagnostic>,
    affected: &mut Vec<String>,
) {
    let Some(node) = find_node_any_mut(doc, node_id) else {
        diagnostics.push(unknown_node(node_id));
        return;
    };
    let kind = node.kind_str();
    let (spans, role): (&mut Vec<TextSpan>, &mut Option<String>) = match node {
        Node::Text(n) => (&mut n.spans, &mut n.role),
        Node::Shape(n) => (&mut n.spans, &mut n.role),
        Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Code(_)
        | Node::Frame(_)
        | Node::Group(_)
        | Node::Image(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Instance(_)
        | Node::Field(_)
        | Node::Toc(_)
        | Node::Footnote(_)
        | Node::Table(_)
        | Node::Connector(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_)
        | Node::Unknown(_) => {
            diagnostics.push(Diagnostic::error(
                "tx.unsupported_property",
                format!("set_span_text is not supported on a {kind} node"),
                None,
                Some(node_id.to_owned()),
            ));
            return;
        }
    };
    let count = spans.len();
    match spans.get_mut(index) {
        Some(span) => {
            text.clone_into(&mut span.text);
            clear_placeholder(role);
            record_affected(node_id, affected);
        }
        None => diagnostics.push(Diagnostic::error(
            "tx.invalid_value",
            format!("{kind} {node_id:?} has {count} span(s); span {index} does not exist"),
            None,
            Some(node_id.to_owned()),
        )),
    }
}

fn spans_mut_for<'a>(
    node_id: &str,
    op_name: &str,
    doc: &'a mut Document,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<(&'a str, &'a mut Vec<TextSpan>)> {
    let Some(node) = find_node_any_mut(doc, node_id) else {
        diagnostics.push(unknown_node(node_id));
        return None;
    };
    let kind = node.kind_str();
    match node {
        Node::Text(n) => Some((kind, &mut n.spans)),
        Node::Shape(n) => Some((kind, &mut n.spans)),
        Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Code(_)
        | Node::Frame(_)
        | Node::Group(_)
        | Node::Image(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Instance(_)
        | Node::Field(_)
        | Node::Toc(_)
        | Node::Footnote(_)
        | Node::Table(_)
        | Node::Connector(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_)
        | Node::Unknown(_) => {
            diagnostics.push(Diagnostic::error(
                "tx.unsupported_property",
                format!("{op_name} is not supported on a {kind} node"),
                None,
                Some(node_id.to_owned()),
            ));
            None
        }
    }
}

/// Set or clear `link` and/or `link-ref` on span `index` of `node_id` (a `text`
/// or `shape`).
pub(super) fn apply_set_span_link(
    node_id: &str,
    index: usize,
    link: Option<Option<&str>>,
    link_ref: Option<Option<&str>>,
    doc: &mut Document,
    diagnostics: &mut Vec<Diagnostic>,
    affected: &mut Vec<String>,
) {
    let Some((kind, spans)) = spans_mut_for(node_id, "set_span_link", doc, diagnostics) else {
        return;
    };
    let count = spans.len();
    match spans.get_mut(index) {
        Some(span) => {
            if let Some(new_link) = link {
                span.link = new_link.map(str::to_owned);
            }
            if let Some(new_ref) = link_ref {
                span.link_ref = new_ref.map(str::to_owned);
            }
            record_affected(node_id, affected);
        }
        None => diagnostics.push(Diagnostic::error(
            "tx.invalid_value",
            format!("{kind} {node_id:?} has {count} span(s); span {index} does not exist"),
            None,
            Some(node_id.to_owned()),
        )),
    }
}

/// Set or clear `data-ref` on span `index` of `node_id` (a `text` or `shape`).
pub(super) fn apply_set_span_data_ref(
    node_id: &str,
    index: usize,
    data_ref: Option<Option<&str>>,
    doc: &mut Document,
    diagnostics: &mut Vec<Diagnostic>,
    affected: &mut Vec<String>,
) {
    let Some((kind, spans)) = spans_mut_for(node_id, "set_span_data_ref", doc, diagnostics) else {
        return;
    };
    let count = spans.len();
    match spans.get_mut(index) {
        Some(span) => {
            if let Some(new_ref) = data_ref {
                span.data_ref = new_ref.map(str::to_owned);
            }
            record_affected(node_id, affected);
        }
        None => diagnostics.push(Diagnostic::error(
            "tx.invalid_value",
            format!("{kind} {node_id:?} has {count} span(s); span {index} does not exist"),
            None,
            Some(node_id.to_owned()),
        )),
    }
}

/// Arguments for [`apply_set_span_format`].
#[derive(Clone, Copy)]
pub(super) struct SpanFormatArgs<'a> {
    pub(super) format: Option<Option<&'a str>>,
    pub(super) locale: Option<Option<&'a str>>,
    pub(super) precision: Option<Option<u8>>,
}

/// Set or clear `data_format` (`format`, `locale`, `precision`) on span `index`
/// of `node_id`. Validates format kind (`currency`, `percent`, `number`) and
/// rejects `precision` combined with locale-aware `currency`.
pub(super) fn apply_set_span_format(
    node_id: &str,
    index: usize,
    args: SpanFormatArgs<'_>,
    doc: &mut Document,
    diagnostics: &mut Vec<Diagnostic>,
    affected: &mut Vec<String>,
) {
    let Some((kind, spans)) = spans_mut_for(node_id, "set_span_format", doc, diagnostics) else {
        return;
    };
    let count = spans.len();
    let Some(span) = spans.get_mut(index) else {
        diagnostics.push(Diagnostic::error(
            "tx.invalid_value",
            format!("{kind} {node_id:?} has {count} span(s); span {index} does not exist"),
            None,
            Some(node_id.to_owned()),
        ));
        return;
    };
    match args.format {
        Some(None) => {
            span.data_format = None;
            span.integer_end = None;
            record_affected(node_id, affected);
        }
        Some(Some("currency")) => {
            let loc = args.locale.flatten().map(str::to_owned);
            let prec = args.precision.flatten();
            if loc.is_some() && prec.is_some() {
                diagnostics.push(Diagnostic::error(
                    "tx.invalid_value",
                    "precision cannot be combined with locale-aware currency format",
                    None,
                    Some(node_id.to_owned()),
                ));
                return;
            }
            span.data_format = Some(zenith_core::DataFormat::Currency {
                locale: loc,
                precision: prec,
            });
            record_affected(node_id, affected);
        }
        Some(Some("percent")) => {
            span.data_format = Some(zenith_core::DataFormat::Percent {
                precision: args.precision.flatten(),
            });
            record_affected(node_id, affected);
        }
        Some(Some("number")) => {
            span.data_format = Some(zenith_core::DataFormat::Number {
                precision: args.precision.flatten(),
            });
            record_affected(node_id, affected);
        }
        Some(Some(other)) => {
            diagnostics.push(Diagnostic::error(
                "tx.invalid_value",
                format!("unknown span format {other:?}; expected currency, percent, or number"),
                None,
                Some(node_id.to_owned()),
            ));
        }
        None => {
            if let Some(zenith_core::DataFormat::Currency {
                locale: cur_loc,
                precision: cur_prec,
            }) = &mut span.data_format
            {
                if let Some(l) = args.locale {
                    *cur_loc = l.map(str::to_owned);
                }
                if let Some(p) = args.precision {
                    *cur_prec = p;
                }
                record_affected(node_id, affected);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_accepts_underscores_and_rejects_others() {
        assert_eq!(canonical("font_size"), Some("font-size"));
        assert_eq!(canonical("radius"), Some("radius"));
        assert_eq!(canonical("stroke-width"), None);
        assert_eq!(canonical("fill"), None);
    }
}
