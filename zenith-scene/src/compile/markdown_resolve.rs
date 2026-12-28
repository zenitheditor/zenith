//! Markdown-resolution pass: for each `text` node whose `content_format` is
//! `"markdown"`, parse inline and block-level markdown while keeping data-bound
//! spans strictly literal in `DataMode::Delivery`.
//!
//! In `Delivery` mode, each bound span is replaced by an unforgeable ASCII
//! placeholder before parsing so headings, lists, blockquotes, code blocks, and
//! emphasis wrapping a bound span all keep their exact structure, while hostile
//! data (`\n`, `#`, `- `, backticks, `[evil](url)`) can never inject markup or
//! new blocks. Bound values placed inside a markdown link target (`[x]({url})`)
//! are substituted back into `span.link` and checked by `LinkPolicy` right
//! after this pass.

use std::collections::BTreeMap;

use zenith_core::{
    DataMode, Document, MdBlock, Node, TextNode, TextSpan, parse_block_markdown,
    parse_inline_markdown,
};

/// Side-channel map from `text` node id to its parsed block-level markdown.
pub(super) type MdBlockMap = BTreeMap<String, Vec<MdBlock>>;

/// Whether `doc` contains any `text` node with `content_format == Some("markdown")`.
pub(super) fn scan_for_markdown_text(doc: &Document) -> bool {
    for page in &doc.body.pages {
        for node in &page.children {
            if node_has_markdown_text(node) {
                return true;
            }
        }
    }
    false
}

fn node_has_markdown_text(node: &Node) -> bool {
    match node {
        Node::Text(n) => n.content_format.as_deref() == Some("markdown"),
        Node::Frame(n) => n.children.iter().any(node_has_markdown_text),
        Node::Group(n) => n.children.iter().any(node_has_markdown_text),
        Node::Table(n) => n.rows.iter().any(|row| {
            row.cells
                .iter()
                .any(|cell| cell.children.iter().any(node_has_markdown_text))
        }),
        Node::Unknown(n) => n.children.iter().any(node_has_markdown_text),
        Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Code(_)
        | Node::Image(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Field(_)
        | Node::Footnote(_)
        | Node::Toc(_)
        | Node::Shape(_)
        | Node::Connector(_)
        | Node::Instance(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_) => false,
    }
}

/// Apply the markdown-resolution pass to every page in `doc` in document order.
pub(super) fn resolve_markdown_with_mode(doc: &mut Document, mode: DataMode) -> MdBlockMap {
    let mut blocks: MdBlockMap = MdBlockMap::new();
    for page in &mut doc.body.pages {
        for node in &mut page.children {
            resolve_node(node, mode, &mut blocks);
        }
    }
    blocks
}

fn resolve_node(node: &mut Node, mode: DataMode, blocks: &mut MdBlockMap) {
    match node {
        Node::Text(n) => resolve_text(n, mode, blocks),
        Node::Frame(n) => {
            for child in &mut n.children {
                resolve_node(child, mode, blocks);
            }
        }
        Node::Group(n) => {
            for child in &mut n.children {
                resolve_node(child, mode, blocks);
            }
        }
        Node::Table(n) => {
            for row in &mut n.rows {
                for cell in &mut row.cells {
                    for child in &mut cell.children {
                        resolve_node(child, mode, blocks);
                    }
                }
            }
        }
        Node::Unknown(n) => {
            for child in &mut n.children {
                resolve_node(child, mode, blocks);
            }
        }
        Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Code(_)
        | Node::Image(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Field(_)
        | Node::Footnote(_)
        | Node::Toc(_)
        | Node::Shape(_)
        | Node::Connector(_)
        | Node::Instance(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_) => {}
    }
}

/// Choose a pure-ASCII alphanumeric prefix absent from every span (authored or data).
fn unique_placeholder_prefix(node: &TextNode) -> String {
    let mut prefix = "ZDATAPHR".to_owned();
    while node.spans.iter().any(|s| s.text.contains(&prefix))
        || node
            .spans
            .iter()
            .filter_map(|s| s.link.as_deref())
            .any(|l| l.contains(&prefix))
    {
        prefix.push('X');
    }
    prefix
}

struct Placeholder<'a> {
    token: String,
    span: &'a TextSpan,
}

fn replace_placeholders_in_spans(
    spans: Vec<TextSpan>,
    entries: &[Placeholder<'_>],
) -> Vec<TextSpan> {
    let mut out = Vec::with_capacity(spans.len());
    for mut span in spans {
        // Restore any placeholder placed inside a markdown link target (`[x]({url})`).
        if let Some(mut link) = span.link.take() {
            let mut matched_ref: Option<&str> = None;
            for entry in entries {
                if link.contains(&entry.token) {
                    link = link.replace(&entry.token, &entry.span.text);
                    if matched_ref.is_none() {
                        matched_ref = entry.span.data_ref.as_deref();
                    }
                }
            }
            if span.link_ref.is_none()
                && let Some(r) = matched_ref
            {
                span.link_ref = Some(r.to_owned());
            }
            span.link = Some(link);
        }

        // Split `span.text` around any placeholder tokens, restoring literal text
        // and preserving outer markdown style (bold/italic/underline/link/etc.).
        let mut fragments = vec![span];
        for entry in entries {
            let mut next = Vec::with_capacity(fragments.len());
            for frag in fragments {
                if !frag.text.contains(&entry.token) {
                    next.push(frag);
                    continue;
                }
                let parts: Vec<&str> = frag.text.split(&entry.token).collect();
                for (idx, part) in parts.iter().enumerate() {
                    if !part.is_empty() {
                        let mut lit = frag.clone();
                        lit.text = (*part).to_owned();
                        next.push(lit);
                    }
                    if idx + 1 < parts.len() {
                        let mut restored = frag.clone();
                        restored.text.clone_from(&entry.span.text);
                        if restored.fill.is_none() {
                            restored.fill.clone_from(&entry.span.fill);
                        }
                        if restored.data_ref.is_none() {
                            restored.data_ref.clone_from(&entry.span.data_ref);
                        }
                        if restored.data_format.is_none() {
                            restored.data_format.clone_from(&entry.span.data_format);
                        }
                        if restored.link_ref.is_none() {
                            restored.link_ref.clone_from(&entry.span.link_ref);
                        }
                        if restored.link.is_none() {
                            restored.link.clone_from(&entry.span.link);
                        }
                        next.push(restored);
                    }
                }
            }
            fragments = next;
        }
        out.extend(fragments);
    }
    coalesce_spans(out)
}

fn spans_same_style(a: &TextSpan, b: &TextSpan) -> bool {
    a.fill == b.fill
        && a.font_weight == b.font_weight
        && a.font_features == b.font_features
        && a.font_alternates == b.font_alternates
        && a.letter_spacing == b.letter_spacing
        && a.italic == b.italic
        && a.underline == b.underline
        && a.strikethrough == b.strikethrough
        && a.vertical_align == b.vertical_align
        && a.footnote_ref == b.footnote_ref
        && a.highlight == b.highlight
        && a.code == b.code
        && a.link == b.link
        && a.link_ref == b.link_ref
}

fn coalesce_spans(spans: Vec<TextSpan>) -> Vec<TextSpan> {
    let mut out: Vec<TextSpan> = Vec::with_capacity(spans.len());
    for span in spans {
        if let Some(prev) = out.last_mut()
            && spans_same_style(prev, &span)
        {
            prev.text.push_str(&span.text);
            continue;
        }
        out.push(span);
    }
    out
}

fn replace_placeholders_in_blocks(
    md_blocks: Vec<MdBlock>,
    entries: &[Placeholder<'_>],
) -> Vec<MdBlock> {
    md_blocks
        .into_iter()
        .map(|block| match block {
            MdBlock::Heading { level, spans } => MdBlock::Heading {
                level,
                spans: replace_placeholders_in_spans(spans, entries),
            },
            MdBlock::Paragraph { spans } => MdBlock::Paragraph {
                spans: replace_placeholders_in_spans(spans, entries),
            },
            MdBlock::Blockquote { spans } => MdBlock::Blockquote {
                spans: replace_placeholders_in_spans(spans, entries),
            },
            MdBlock::ListItem {
                kind,
                depth,
                ordinal,
                spans,
            } => MdBlock::ListItem {
                kind,
                depth,
                ordinal,
                spans: replace_placeholders_in_spans(spans, entries),
            },
            MdBlock::CodeBlock { lang, mut content } => {
                for entry in entries {
                    if content.contains(&entry.token) {
                        content = content.replace(&entry.token, &entry.span.text);
                    }
                }
                MdBlock::CodeBlock { lang, content }
            }
            MdBlock::HorizontalRule => MdBlock::HorizontalRule,
        })
        .collect()
}

fn resolve_text(node: &mut TextNode, mode: DataMode, blocks: &mut MdBlockMap) {
    if node.content_format.as_deref() != Some("markdown") {
        return;
    }
    if mode == DataMode::Delivery && node.spans.iter().any(|s| s.data_ref.is_some()) {
        let prefix = unique_placeholder_prefix(node);
        let original = node.spans.clone();
        let mut entries: Vec<Placeholder<'_>> = Vec::new();
        let mut masked = String::new();
        for (idx, span) in original.iter().enumerate() {
            if span.data_ref.is_some() {
                let token = format!("{prefix}{idx}END");
                masked.push_str(&token);
                entries.push(Placeholder { token, span });
            } else {
                masked.push_str(&span.text);
            }
        }
        let parsed_blocks = replace_placeholders_in_blocks(parse_block_markdown(&masked), &entries);
        let parsed_spans = replace_placeholders_in_spans(parse_inline_markdown(&masked), &entries);
        blocks.insert(node.id.clone(), parsed_blocks);
        node.spans = parsed_spans;
        return;
    }
    // Preview mode or authored-only markdown: parse full concatenated text.
    let content: String = node.spans.iter().map(|s| s.text.as_str()).collect();
    blocks.insert(node.id.clone(), parse_block_markdown(&content));
    node.spans = parse_inline_markdown(&content);
}
