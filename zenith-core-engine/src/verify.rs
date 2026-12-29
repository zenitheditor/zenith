//! Canonical whole-document verification, per-node content-edit byte-range
//! checks, and server-side permission / locked-brand-token enforcement
//! (`check_edit`).

use std::collections::{BTreeMap, BTreeSet};

use zenith_core::{Document, KdlAdapter, KdlSource, Node};

use crate::PermissionMode;

/// Find every differing byte range `(start_in_before, end_in_before)` between
/// `before` and `after` using a simple line-by-line prefix/suffix scan that
/// isolates each changed hunk independently (NOT a single min..max envelope).
///
/// If a comment between two edited nodes changes, that line produces its own
/// hunk outside both nodes' spans and is rejected.
pub(crate) fn diff_hunks_in_before(before: &str, after: &str) -> Vec<(usize, usize)> {
    if before == after {
        return Vec::new();
    }
    let b_lines = line_slices(before);
    let a_lines = line_slices(after);

    let mut hunks = Vec::new();
    let mut bi = 0usize;
    let mut ai = 0usize;
    while bi < b_lines.len() && ai < a_lines.len() {
        if b_lines[bi].text == a_lines[ai].text {
            bi += 1;
            ai += 1;
            continue;
        }
        // Try to re-sync at the nearest matching line pair ahead.
        let mut synced = false;
        let max_look = 32usize;
        'search: for dist in 1..=max_look {
            for db in 0..=dist {
                let da = dist - db;
                if bi + db < b_lines.len()
                    && ai + da < a_lines.len()
                    && b_lines[bi + db].text == a_lines[ai + da].text
                {
                    let start = b_lines[bi].start;
                    let end = if db == 0 {
                        start
                    } else {
                        b_lines[bi + db - 1].end
                    };
                    hunks.push((start, end));
                    bi += db;
                    ai += da;
                    synced = true;
                    break 'search;
                }
            }
        }
        if !synced {
            let start = b_lines[bi].start;
            let end = b_lines[b_lines.len() - 1].end;
            hunks.push((start, end));
            return hunks;
        }
    }
    if bi < b_lines.len() {
        hunks.push((b_lines[bi].start, b_lines[b_lines.len() - 1].end));
    } else if ai < a_lines.len() {
        let pos = before.len();
        hunks.push((pos, pos));
    }
    hunks
}

struct LineSlice<'a> {
    start: usize,
    end: usize,
    text: &'a str,
}

fn line_slices(src: &str) -> Vec<LineSlice<'_>> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    for chunk in src.split_inclusive('\n') {
        out.push(LineSlice {
            start: offset,
            end: offset + chunk.len(),
            text: chunk,
        });
        offset += chunk.len();
    }
    if offset < src.len() {
        out.push(LineSlice {
            start: offset,
            end: src.len(),
            text: &src[offset..],
        });
    }
    out
}

/// Find the byte `(start, end)` spans of all nodes matching `ids` in `doc`.
pub(crate) fn node_spans_for(doc: &Document, ids: &BTreeSet<String>) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for page in &doc.body.pages {
        for node in &page.children {
            collect_spans(node, ids, &mut out);
        }
    }
    out
}

fn collect_spans(node: &Node, ids: &BTreeSet<String>, out: &mut Vec<(usize, usize)>) {
    if let Some(id) = node.id()
        && ids.contains(id)
        && let Some(s) = node.source_span()
    {
        out.push((s.start, s.end));
    }
    match node {
        Node::Frame(n) => {
            for c in &n.children {
                collect_spans(c, ids, out);
            }
        }
        Node::Group(n) => {
            for c in &n.children {
                collect_spans(c, ids, out);
            }
        }
        Node::Table(n) => {
            for r in &n.rows {
                for cell in &r.cells {
                    for c in &cell.children {
                        collect_spans(c, ids, out);
                    }
                }
            }
        }
        Node::Unknown(n) => {
            for c in &n.children {
                collect_spans(c, ids, out);
            }
        }
        Node::Text(_)
        | Node::Shape(_)
        | Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Code(_)
        | Node::Image(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Instance(_)
        | Node::Field(_)
        | Node::Toc(_)
        | Node::Footnote(_)
        | Node::Connector(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_) => {}
    }
}

/// Check that EVERY changed hunk in `before_src -> after_src` lies strictly
/// inside at least one individual affected node's `source_span` (never a
/// single envelope spanning gaps between two edited nodes).
///
/// The canonical whole-document check guards semantics; this hunk check guards
/// untouched comments and layout between edited nodes.
pub(crate) fn content_change_within_affected(
    before_src: &str,
    after_src: &str,
    before_doc: &Document,
    affected: &BTreeSet<String>,
) -> bool {
    let hunks = diff_hunks_in_before(before_src, after_src);
    if hunks.is_empty() {
        return true;
    }
    let spans = node_spans_for(before_doc, affected);
    if spans.is_empty() {
        return false;
    }
    hunks.iter().all(|&(h_start, h_end)| {
        let content_end = h_end.min(
            before_src[h_start..h_end]
                .trim_end_matches(&['\n', '\r'][..])
                .len()
                + h_start,
        );
        spans
            .iter()
            .any(|&(s_start, s_end)| h_start >= s_start && content_end <= s_end)
    })
}

/// Canonical skeleton of a document with ONLY content-editable fields cleared.
///
/// Node kinds carrying text/spans:
/// - `Text`, `Shape`: `spans` (`text`, `link`, `link_ref`, `data_ref`) — EDITABLE in `content-only`.
/// - `Image`: `asset`, `name` (alt text) — EDITABLE in `content-only`.
/// - `Table`: no direct text on table itself; child nodes inside cells are visited recursively.
/// - `Code`, `Footnote`, `Chart` (labels), `Toc`, `Field`: NOT editable in `content-only`; left intact so any edit is rejected.
/// - `Frame`, `Group`, `Unknown`: containers whose children are visited recursively.
/// - All geometric / 3D / instance / connector / pattern nodes: left intact.
fn content_stripped_canonical(doc: &Document) -> Result<Vec<u8>, String> {
    let mut cloned = doc.clone();
    for page in &mut cloned.body.pages {
        for node in &mut page.children {
            strip_editable_content(node);
        }
    }
    KdlAdapter.format(&cloned).map_err(|e| e.message)
}

fn strip_editable_content(node: &mut Node) {
    match node {
        Node::Text(n) => {
            for s in &mut n.spans {
                s.text.clear();
                s.link = None;
                s.link_ref = None;
                s.data_ref = None;
            }
        }
        Node::Shape(n) => {
            for s in &mut n.spans {
                s.text.clear();
                s.link = None;
                s.link_ref = None;
                s.data_ref = None;
            }
        }
        Node::Image(n) => {
            n.asset.clear();
            n.name = None;
        }
        Node::Frame(n) => {
            for c in &mut n.children {
                strip_editable_content(c);
            }
        }
        Node::Group(n) => {
            for c in &mut n.children {
                strip_editable_content(c);
            }
        }
        Node::Table(n) => {
            for r in &mut n.rows {
                for cell in &mut r.cells {
                    for c in &mut cell.children {
                        strip_editable_content(c);
                    }
                }
            }
        }
        Node::Unknown(n) => {
            for c in &mut n.children {
                strip_editable_content(c);
            }
        }
        // Exhaustive: adding a new Node kind forces an explicit decision here.
        Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Code(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Instance(_)
        | Node::Field(_)
        | Node::Toc(_)
        | Node::Footnote(_)
        | Node::Connector(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_) => {}
    }
}

fn token_map(doc: &Document) -> BTreeMap<String, String> {
    doc.tokens
        .tokens
        .iter()
        .map(|t| {
            (
                t.id.clone(),
                format!(
                    "{}:{}",
                    crate::outline::token_type_name(&t.token_type),
                    crate::outline::token_value_text(&t.value)
                ),
            )
        })
        .collect()
}

/// Server-side edit enforcement for hosts saving a document back to storage.
///
/// The browser's `permission` mode is strictly a UI convenience; hosts MUST
/// call this function on save to enforce permissions and locked brand tokens.
///
/// What each mode permits:
/// - `Readonly`: **exact byte equality** (`before_src == after_src`). No
///   changes to text, comments, whitespace, formatting, or structure.
/// - `ContentOnly`: edits to `text`/`shape` span fields (`text`, `link`,
///   `link_ref`, `data_ref`) and `image` fields (`asset`, `name`). All tokens,
///   styles, assets declarations, page properties, layout/container properties,
///   `code`/`footnote`/`chart`/`toc`/`field` nodes, node additions/removals,
///   and locked brand tokens are forbidden.
/// - `Full`: any valid edit except changes to `locked_brand_tokens`.
pub fn check_edit(
    before_src: &str,
    after_src: &str,
    permission: PermissionMode,
    locked_brand_tokens: &[String],
) -> Result<(), Vec<String>> {
    if permission == PermissionMode::Readonly {
        if before_src.as_bytes() != after_src.as_bytes() {
            return Err(vec![
                "readonly permission forbids any change (including comments and whitespace)"
                    .to_owned(),
            ]);
        }
        return Ok(());
    }

    let before = KdlAdapter
        .parse(before_src.as_bytes())
        .map_err(|e| vec![format!("parse error (before): {}", e.message)])?;
    let after = KdlAdapter
        .parse(after_src.as_bytes())
        .map_err(|e| vec![format!("parse error (after): {}", e.message)])?;

    let mut errors = Vec::new();

    // Locked brand tokens cannot be added, modified, or removed in any mode.
    if !locked_brand_tokens.is_empty() {
        let tb = token_map(&before);
        let ta = token_map(&after);
        for id in locked_brand_tokens {
            if tb.get(id) != ta.get(id) {
                errors.push(format!("locked brand token '{id}' cannot be modified"));
            }
        }
    }

    if permission == PermissionMode::ContentOnly {
        match (
            content_stripped_canonical(&before),
            content_stripped_canonical(&after),
        ) {
            (Ok(sb), Ok(sa)) if sb != sa => {
                errors.push(
                    "content-only permission forbids structural, token, style, or property changes"
                        .to_owned(),
                );
            }
            (Err(e), _) | (_, Err(e)) => errors.push(e),
            _ => {}
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_change_rejects_comment_edit_between_two_affected_nodes() {
        let before = r##"zenith version=1 {
  project id="p" name="Gap"
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" title="Gap" {
    page id="p1" w=(px)400 h=(px)200 {
      text id="a" x=(px)10 y=(px)10 w=(px)200 h=(px)30 {
        span "One"
      }
      // Untouched comment between a and b
      text id="b" x=(px)10 y=(px)60 w=(px)200 h=(px)30 {
        span "Two"
      }
    }
  }
}
"##;
        let doc = KdlAdapter.parse(before.as_bytes()).unwrap();
        let affected: BTreeSet<String> = ["a".to_owned(), "b".to_owned()].into_iter().collect();

        // Editing only inside a and b passes.
        let ok_after = before
            .replace("span \"One\"", "span \"One!\"")
            .replace("span \"Two\"", "span \"Two!\"");
        assert!(content_change_within_affected(
            before, &ok_after, &doc, &affected
        ));

        // Editing the comment BETWEEN a and b is rejected.
        let bad_after = before
            .replace("span \"One\"", "span \"One!\"")
            .replace("// Untouched comment between a and b", "// TAMPERED")
            .replace("span \"Two\"", "span \"Two!\"");
        assert!(!content_change_within_affected(
            before, &bad_after, &doc, &affected
        ));
    }
}
