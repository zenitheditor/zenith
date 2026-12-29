//! Structured outline extraction and canonical format-name token helpers.

use serde::Serialize;
use zenith_core::{Document, Node, TextSpan, Token, TokenLiteral, TokenType, TokenValue};

/// Serializable token metadata using the canonical KDL format names (never Rust debug text).
#[derive(Debug, Serialize)]
pub struct TokenOut {
    pub id: String,
    #[serde(rename = "type")]
    pub token_type: String,
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub set: Option<String>,
}

/// Serializable outline item returned to the thin UI shell.
#[derive(Debug, Serialize)]
pub struct OutlineNode {
    pub id: String,
    pub kind: String,
    pub editable: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub missing_id: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_byte: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_byte: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<SpanOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<OutlineNode>,
}

#[derive(Debug, Serialize)]
pub struct SpanOut {
    pub index: usize,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_ref: Option<String>,
}

pub(crate) fn token_type_name(ty: &TokenType) -> String {
    match ty {
        TokenType::Color => "color".to_owned(),
        TokenType::Dimension => "dimension".to_owned(),
        TokenType::Number => "number".to_owned(),
        TokenType::FontFamily => "fontFamily".to_owned(),
        TokenType::FontWeight => "fontWeight".to_owned(),
        TokenType::Gradient => "gradient".to_owned(),
        TokenType::Shadow => "shadow".to_owned(),
        TokenType::Filter => "filter".to_owned(),
        TokenType::Mask => "mask".to_owned(),
        TokenType::Duration => "duration".to_owned(),
        TokenType::Easing => "easing".to_owned(),
        TokenType::Unknown(s) => s.clone(),
    }
}

pub(crate) fn token_value_text(value: &TokenValue) -> String {
    match value {
        TokenValue::Reference { token_id } => format!("(token)\"{token_id}\""),
        TokenValue::Literal(lit) => match lit {
            TokenLiteral::String(s) => s.clone(),
            TokenLiteral::Dimension(d) => d.to_kdl_string(),
            TokenLiteral::Number(n) => {
                if n.fract() == 0.0 && n.is_finite() {
                    format!("{n:.0}")
                } else {
                    n.to_string()
                }
            }
            TokenLiteral::Duration(d) => match d.to_ms() {
                Some(ms) => format!("(ms){ms}"),
                None => d.value.to_string(),
            },
            TokenLiteral::Easing(e) => format!("{e:?}"),
            TokenLiteral::Gradient(_) => "gradient".to_owned(),
            TokenLiteral::Shadow(_) => "shadow".to_owned(),
            TokenLiteral::Filter(_) => "filter".to_owned(),
            TokenLiteral::Mask(_) => "mask".to_owned(),
        },
    }
}

pub(crate) fn serialize_tokens(tokens: &[Token]) -> Vec<TokenOut> {
    tokens
        .iter()
        .map(|t| TokenOut {
            id: t.id.clone(),
            token_type: token_type_name(&t.token_type),
            value: token_value_text(&t.value),
            set: t.set.clone(),
        })
        .collect()
}

/// Build the full outline for `doc` (no JS `.zen` parsing needed).
pub(crate) fn build_outline(doc: &Document, source: &str) -> Vec<OutlineNode> {
    let mut out = Vec::new();
    for page in &doc.body.pages {
        for node in &page.children {
            out.push(node_to_outline(node, source));
        }
    }
    out
}

fn spans_to_out(spans: &[TextSpan]) -> Vec<SpanOut> {
    spans
        .iter()
        .enumerate()
        .map(|(index, s)| SpanOut {
            index,
            text: s.text.clone(),
            link: s.link.clone(),
            link_ref: s.link_ref.clone(),
            data_ref: s.data_ref.clone(),
        })
        .collect()
}

fn byte_to_line(src: &str, offset: usize) -> usize {
    let end = offset.min(src.len());
    src.as_bytes()[..end]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

fn node_to_outline(node: &Node, source: &str) -> OutlineNode {
    let span = node.source_span();
    let line = span.map(|s| byte_to_line(source, s.start));
    let start_byte = span.map(|s| s.start);
    let end_byte = span.map(|s| s.end);
    let raw_id = node.id();
    let missing_id = raw_id.is_none_or(str::is_empty);
    let id = raw_id.unwrap_or("").to_owned();
    let kind = node.kind_str().to_owned();

    let (base_editable, base_reason, role, spans, asset, alt, children) = match node {
        Node::Text(n) => {
            let locked = n.locked == Some(true);
            (
                !locked,
                locked.then(|| "node is locked".to_owned()),
                n.role.clone(),
                spans_to_out(&n.spans),
                None,
                None,
                Vec::new(),
            )
        }
        Node::Shape(n) => {
            let locked = n.locked == Some(true);
            (
                !locked,
                locked.then(|| "node is locked".to_owned()),
                n.role.clone(),
                spans_to_out(&n.spans),
                None,
                None,
                Vec::new(),
            )
        }
        Node::Image(n) => {
            let locked = n.locked == Some(true);
            (
                !locked,
                locked.then(|| "node is locked".to_owned()),
                None,
                Vec::new(),
                Some(n.asset.clone()),
                n.name.clone(),
                Vec::new(),
            )
        }
        Node::Frame(n) => {
            let locked = n.locked == Some(true);
            (
                !locked,
                locked.then(|| "node is locked".to_owned()),
                n.role.clone(),
                Vec::new(),
                None,
                None,
                n.children
                    .iter()
                    .map(|c| node_to_outline(c, source))
                    .collect(),
            )
        }
        Node::Group(n) => {
            let locked = n.locked == Some(true);
            (
                !locked,
                locked.then(|| "node is locked".to_owned()),
                None,
                Vec::new(),
                None,
                None,
                n.children
                    .iter()
                    .map(|c| node_to_outline(c, source))
                    .collect(),
            )
        }
        Node::Table(n) => {
            let locked = n.locked == Some(true);
            let mut children = Vec::new();
            for row in &n.rows {
                for cell in &row.cells {
                    for child in &cell.children {
                        let mut item = node_to_outline(child, source);
                        let rep = row
                            .repeat
                            .as_ref()
                            .or(row.group_header.as_ref())
                            .or(row.group_footer.as_ref());
                        if rep.is_some() {
                            item.repeat = rep.cloned();
                        }
                        children.push(item);
                    }
                }
            }
            (
                !locked,
                locked.then(|| "node is locked".to_owned()),
                None,
                Vec::new(),
                None,
                None,
                children,
            )
        }
        Node::Unknown(n) => (
            false,
            Some("unsupported node kind (preserved verbatim)".to_owned()),
            None,
            Vec::new(),
            None,
            None,
            n.children
                .iter()
                .map(|c| node_to_outline(c, source))
                .collect(),
        ),
        Node::Chart(_) => (
            false,
            Some("chart nodes are edited in raw code".to_owned()),
            None,
            Vec::new(),
            None,
            None,
            Vec::new(),
        ),
        other => (
            false,
            Some(format!(
                "{} nodes are shown locked in place",
                other.kind_str()
            )),
            None,
            Vec::new(),
            None,
            None,
            Vec::new(),
        ),
    };

    let (editable, locked_reason) = if missing_id && base_editable {
        (
            false,
            Some("node has no id (assign an id in full mode to edit)".to_owned()),
        )
    } else {
        (base_editable, base_reason)
    };

    OutlineNode {
        id,
        kind: match node {
            Node::Unknown(u) => u.kind.clone(),
            _ => kind,
        },
        editable,
        missing_id,
        locked_reason,
        role,
        line,
        start_byte,
        end_byte,
        spans,
        asset,
        alt,
        repeat: None,
        children,
    }
}
