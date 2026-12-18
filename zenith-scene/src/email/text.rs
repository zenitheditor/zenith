//! Deterministic plain-text companion generator walking the page AST.

use std::collections::BTreeMap;

use zenith_core::{
    Document, FrameNode, GroupNode, ImageNode, LayoutKind, LineNode, Node, Page, ResolvedToken,
    Style, TableNode, TextNode,
};

use super::style::{build_style_map, detect_frame_cta, detect_text_cta, is_visible_body_node};
use super::validate::sanitize_url;

/// Generate a deterministic plain-text companion body for `page`.
pub(super) fn compile_email_text(
    doc: &Document,
    page: &Page,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> String {
    let style_map = build_style_map(doc);
    let mut blocks: Vec<String> = Vec::new();
    for node in &page.children {
        collect_node_text(node, &style_map, resolved, &mut blocks);
    }
    if blocks.is_empty() {
        return String::new();
    }
    let mut out = blocks.join("\n\n");
    out.push('\n');
    out
}

fn collect_node_text(
    node: &Node,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
    blocks: &mut Vec<String>,
) {
    if !is_visible_body_node(node) {
        return;
    }
    match node {
        Node::Frame(frame) => collect_frame_text(frame, style_map, resolved, blocks),
        Node::Group(group) => collect_group_text(group, style_map, resolved, blocks),
        Node::Text(text) => collect_text_node(text, style_map, resolved, blocks),
        Node::Table(table) => collect_table_text(table, style_map, resolved, blocks),
        Node::Image(img) => collect_image_text(img, blocks),
        Node::Line(line) => collect_line_text(line, blocks),
        Node::Rect(_) => {}
        Node::Ellipse(_)
        | Node::Code(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Instance(_)
        | Node::Field(_)
        | Node::Footnote(_)
        | Node::Toc(_)
        | Node::Shape(_)
        | Node::Connector(_)
        | Node::Unknown(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_) => {}
    }
}

fn collect_frame_text(
    frame: &FrameNode,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
    blocks: &mut Vec<String>,
) {
    if let Some(cta) = detect_frame_cta(frame, style_map, resolved) {
        blocks.push(format!("{} ({})", cta.label.trim(), cta.url));
        return;
    }
    if matches!(frame.layout, Some(LayoutKind::Row)) {
        let mut cells: Vec<String> = Vec::new();
        for child in &frame.children {
            let mut child_blocks = Vec::new();
            collect_node_text(child, style_map, resolved, &mut child_blocks);
            let joined = child_blocks.join(" ");
            let trimmed = joined.trim();
            if !trimmed.is_empty() {
                cells.push(trimmed.to_owned());
            }
        }
        if !cells.is_empty() {
            if cells.iter().all(|c| !c.contains('\n')) {
                blocks.push(cells.join(" | "));
            } else {
                blocks.extend(cells);
            }
        }
        return;
    }
    for child in &frame.children {
        collect_node_text(child, style_map, resolved, blocks);
    }
}

fn collect_group_text(
    group: &GroupNode,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
    blocks: &mut Vec<String>,
) {
    for child in &group.children {
        collect_node_text(child, style_map, resolved, blocks);
    }
}

fn collect_text_node(
    text: &TextNode,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
    blocks: &mut Vec<String>,
) {
    if let Some(cta) = detect_text_cta(text, style_map, resolved) {
        blocks.push(format!("{} ({})", cta.label.trim(), cta.url));
        return;
    }
    let formatted = format_spans_plain(&text.spans);
    let trimmed = formatted.trim();
    if !trimmed.is_empty() {
        blocks.push(trimmed.to_owned());
    }
}

fn format_spans_plain(spans: &[zenith_core::TextSpan]) -> String {
    let mut out = String::new();
    for span in spans {
        if let Some(raw_url) = span.link.as_deref() {
            if let Some(safe_url) = sanitize_url(raw_url) {
                let label = span.text.trim();
                if label.is_empty() {
                    out.push_str(safe_url);
                } else if label == safe_url {
                    out.push_str(&span.text);
                } else {
                    out.push_str(&span.text);
                    out.push_str(" (");
                    out.push_str(safe_url);
                    out.push(')');
                }
            } else {
                out.push_str(&span.text);
            }
        } else {
            out.push_str(&span.text);
        }
    }
    out
}

fn collect_table_text(
    table: &TableNode,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
    blocks: &mut Vec<String>,
) {
    let header_rows = table.header_rows.unwrap_or(0) as usize;
    let mut lines: Vec<String> = Vec::new();
    for (r_idx, row) in table.rows.iter().enumerate() {
        let mut cell_texts: Vec<String> = Vec::with_capacity(row.cells.len());
        for cell in &row.cells {
            let mut inner: Vec<String> = Vec::new();
            for child in &cell.children {
                collect_node_text(child, style_map, resolved, &mut inner);
            }
            let flat = inner
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            cell_texts.push(flat);
        }
        lines.push(cell_texts.join(" | "));
        if header_rows > 0 && r_idx + 1 == header_rows && r_idx + 1 < table.rows.len() {
            lines.push("---".to_owned());
        }
    }
    if !lines.is_empty() {
        blocks.push(lines.join("\n"));
    }
}

fn collect_image_text(img: &ImageNode, blocks: &mut Vec<String>) {
    if let Some(alt) = img.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        blocks.push(format!("[Image: {alt}]"));
    }
}

fn collect_line_text(_line: &LineNode, blocks: &mut Vec<String>) {
    blocks.push("---".to_owned());
}
