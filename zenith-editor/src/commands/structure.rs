//! Structure commands: `node.remove`, `node.duplicate`, `node.reorder`,
//! `node.group`, and `node.ungroup`.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;
use zenith_core::{Node, ResolvedValue, TokenType, dim_to_px, resolve_tokens};
use zenith_tx::{AnchorEdit, Op, Permissions, Position};

use super::common::{page_index, params, target, targets};
use crate::ctx::Ctx;
use crate::doc::tree::{Located, all_ids, child_lists, locate, unique_id};
use crate::edit::ops::{OpsEdit, apply_ops};
use crate::error::EditorError;
use crate::gesture::follow::{Reach, held};

/// Run `ops` as an edit with `selection` after it.
fn edit(
    ctx: &mut Ctx<'_, '_>,
    doc: &zenith_core::Document,
    ops: Vec<Op>,
    selection: Vec<String>,
    raw: Value,
) -> Result<Value, EditorError> {
    apply_ops(
        ctx,
        doc,
        OpsEdit {
            label: None,
            ops,
            permissions: Permissions::default(),
            selection: Some(selection),
            notes: Vec::new(),
            gesture: false,
            raw,
        },
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveParams {
    #[serde(default)]
    ids: Option<Vec<String>>,
}

/// Remove `ids` (default: the selection) with their subtrees. The comment
/// lines directly above a removed node go with it; the reply lists them in
/// `removed_comments`. The selection keeps the ids that remain. A node
/// that remains and is anchored to a removed sibling is detached from its
/// anchor first (`detach_anchor`), so it keeps its place.
pub(crate) fn remove(ctx: &mut Ctx<'_, '_>, raw: Value) -> Result<Value, EditorError> {
    let p: RemoveParams = params(ctx, raw.clone())?;
    let ids = targets(ctx, p.ids)?;
    let doc = ctx.editable()?;
    let mut ops: Vec<Op> = Vec::new();
    for id in &ids {
        let Some(located) = locate(&doc, id) else {
            continue;
        };
        if located
            .ancestors
            .iter()
            .filter_map(|a| a.id())
            .any(|a| ids.iter().any(|i| i == a))
        {
            continue;
        }
        // A sibling anchored to a removed node keeps its place: its anchor
        // is detached first, while its target still exists.
        for sibling in located.siblings {
            let anchored_here = sibling
                .anchor_view()
                .and_then(|v| v.anchor_sibling)
                .is_some_and(|target| target == id);
            if let Some(dependent) = sibling.id()
                && anchored_here
                && !ids.iter().any(|i| i == dependent)
            {
                let op = Op::DetachAnchor {
                    node: dependent.to_owned(),
                };
                if !ops.contains(&op) {
                    ops.push(op);
                }
            }
        }
    }
    ops.extend(ids.iter().map(|id| Op::RemoveNode { node: id.clone() }));
    let selection = ctx
        .session
        .selection
        .iter()
        .filter(|s| !ids.contains(s))
        .cloned()
        .collect();
    edit(ctx, &doc, ops, selection, raw)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DuplicateParams {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    ids: Option<Vec<String>>,
    #[serde(default)]
    new_id: Option<String>,
    #[serde(default)]
    dx: f64,
    #[serde(default)]
    dy: f64,
}

/// Duplicate nodes (any kind, containers with their subtree), each right
/// after itself, in one transaction, and select the copies.
///
/// The nodes are `id`, else `ids`, else the selection. A copy's id is the
/// first free of `<id>-copy`, `<id>-copy2`, … (or `new_id`, for one node);
/// descendant ids take the same suffix. A node inside another duplicated
/// node is copied with it, not again. A non-zero `dx` / `dy` (authored px)
/// moves each box-kind copy with `nudge_geometry` in the same transaction.
/// A copy whose node is anchored to another duplicated sibling is anchored
/// to that sibling's copy, and gets no offset on the axes the anchor
/// supplies (the anchor carries it).
pub(crate) fn duplicate(ctx: &mut Ctx<'_, '_>, raw: Value) -> Result<Value, EditorError> {
    let p: DuplicateParams = params(ctx, raw.clone())?;
    let ids = match (p.id, p.ids) {
        (Some(_), Some(_)) => {
            return Err(EditorError::new(
                "editor.invalid_params",
                "'node.duplicate' takes id or ids, not both",
            ));
        }
        (Some(id), None) => vec![id],
        (None, ids) => targets(ctx, ids)?,
    };
    if p.new_id.is_some() && ids.len() > 1 {
        return Err(EditorError::new(
            "editor.invalid_params",
            "new_id names the copy of one node; leave it out to duplicate several",
        ));
    }
    let doc = ctx.editable()?;
    let mut taken: BTreeSet<String> = all_ids(&doc).into_iter().map(str::to_owned).collect();
    let mut planned: Vec<(&String, String, Located<'_>)> = Vec::new();
    for id in &ids {
        let located = locate(&doc, id).ok_or_else(|| EditorError::unknown_node(id))?;
        let inside = located
            .ancestors
            .iter()
            .filter_map(|a| a.id())
            .any(|a| ids.iter().any(|i| i == a));
        if inside {
            continue;
        }
        let new_id = match &p.new_id {
            Some(new_id) => new_id.clone(),
            None => {
                let refs: BTreeSet<&str> = taken.iter().map(String::as_str).collect();
                unique_id(&format!("{id}-copy"), &refs)
            }
        };
        taken.insert(new_id.clone());
        planned.push((id, new_id, located));
    }
    let copy_of = |id: &str| {
        planned
            .iter()
            .find(|(source, _, _)| source.as_str() == id)
            .map(|(_, copy, _)| copy.clone())
    };
    let mut ops: Vec<Op> = Vec::new();
    let mut retarget: Vec<Op> = Vec::new();
    let mut copies: Vec<String> = Vec::new();
    for (id, new_id, located) in &planned {
        ops.push(Op::DuplicateNode {
            node: (*id).clone(),
            new_id: new_id.clone(),
        });
        // A copy anchored to a copied sibling follows that copy: the
        // anchor carries its offset, so it gets no offset of its own.
        let hold = held(located, &ids, Reach::Direct);
        let target_copy = hold
            .target()
            .and_then(|i| ids.get(i))
            .and_then(|target| copy_of(target));
        let (dx, dy) = match &target_copy {
            Some(target_copy) => {
                retarget.push(Op::SetAnchor(AnchorEdit {
                    node: new_id.clone(),
                    anchor_sibling: Some(Some(target_copy.clone())),
                    ..AnchorEdit::default()
                }));
                hold.mask((p.dx, p.dy))
            }
            None => (p.dx, p.dy),
        };
        if dx != 0.0 || dy != 0.0 {
            if located.node.box_view().is_none() && !matches!(located.node, Node::Instance(_)) {
                return Err(EditorError::new(
                    "editor.unsupported",
                    format!(
                        "{} '{id}' has no box, so dx/dy cannot offset its copy; duplicate \
                         without an offset and move the copy with gesture.commit",
                        located.node.kind_str()
                    ),
                ));
            }
            ops.push(Op::NudgeGeometry {
                node: new_id.clone(),
                dx: (dx != 0.0).then_some(dx),
                dy: (dy != 0.0).then_some(dy),
                dw: None,
                dh: None,
                detach: false,
            });
        }
        copies.push(new_id.clone());
    }
    ops.extend(retarget);
    edit(ctx, &doc, ops, copies, raw)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReorderParams {
    #[serde(default)]
    id: Option<String>,
    to: ReorderTo,
}

/// Where `node.reorder` moves a node among its siblings.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ReorderTo {
    /// One step toward the front (later in paint order).
    Forward,
    /// One step toward the back.
    Backward,
    /// To the front.
    Front,
    /// To the back.
    Back,
}

/// Move one node in paint order among its siblings: `forward`,
/// `backward`, `front`, or `back`. In a row / column / grid frame this is
/// also the flow order.
pub(crate) fn reorder(ctx: &mut Ctx<'_, '_>, raw: Value) -> Result<Value, EditorError> {
    let p: ReorderParams = params(ctx, raw.clone())?;
    let id = target(ctx, p.id)?;
    let doc = ctx.editable()?;
    let node = id.clone();
    let op = match p.to {
        ReorderTo::Forward => Op::MoveForward { node },
        ReorderTo::Backward => Op::MoveBackward { node },
        ReorderTo::Front => Op::MoveToFront { node },
        ReorderTo::Back => Op::MoveToBack { node },
    };
    edit(ctx, &doc, vec![op], vec![id], raw)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupParams {
    #[serde(default)]
    ids: Option<Vec<String>>,
    #[serde(default)]
    group_id: Option<String>,
}

/// Wrap `ids` (default: the selection; siblings of one parent) in a new
/// group and select it. The group id defaults to the first free of
/// `group`, `group2`, ….
pub(crate) fn group(ctx: &mut Ctx<'_, '_>, raw: Value) -> Result<Value, EditorError> {
    let p: GroupParams = params(ctx, raw.clone())?;
    let ids = targets(ctx, p.ids)?;
    let doc = ctx.editable()?;
    let group_id = match p.group_id {
        Some(g) => g,
        None => unique_id("group", &all_ids(&doc)),
    };
    let op = Op::Group {
        node_ids: ids,
        group_id: group_id.clone(),
    };
    edit(ctx, &doc, vec![op], vec![group_id], raw)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UngroupParams {
    #[serde(default)]
    id: Option<String>,
}

/// Dissolve one group into its parent and select its former children.
pub(crate) fn ungroup(ctx: &mut Ctx<'_, '_>, raw: Value) -> Result<Value, EditorError> {
    let p: UngroupParams = params(ctx, raw.clone())?;
    let id = target(ctx, p.id)?;
    let doc = ctx.editable()?;
    let located = locate(&doc, &id).ok_or_else(|| EditorError::unknown_node(&id))?;
    let children: Vec<String> = child_lists(located.node)
        .into_iter()
        .flatten()
        .filter_map(|n| n.id().map(str::to_owned))
        .collect();
    let op = Op::Ungroup { group_id: id };
    edit(ctx, &doc, vec![op], children, raw)
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AddKind {
    Rect,
    Ellipse,
    Line,
    Text,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddParams {
    kind: AddKind,
    x: f64,
    y: f64,
    #[serde(default)]
    w: Option<f64>,
    #[serde(default)]
    h: Option<f64>,
    #[serde(default)]
    x2: Option<f64>,
    #[serde(default)]
    y2: Option<f64>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    page: Option<usize>,
    #[serde(default)]
    id: Option<String>,
}

fn fmt_px(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if (r.fract()).abs() < 1e-6 {
        format!("{}", r as i64)
    } else {
        format!("{r:.1}")
    }
}

fn escape_kdl_str(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "")
}

fn create_token_op(id: &str, token_type: &str, value: &str) -> Op {
    Op::CreateToken {
        id: id.to_owned(),
        token_type: token_type.to_owned(),
        value: value.to_owned(),
        set: None,
        layers: Vec::new(),
        filter_ops: Vec::new(),
        stops: Vec::new(),
        angle: None,
        radial: None,
        center_x: None,
        center_y: None,
        radius: None,
        shape: None,
        feather: None,
        invert: None,
    }
}

/// Insert a new `rect`, `ellipse`, `line`, or `text` node on the target
/// page (default: the session page) and select it.
pub(crate) fn add(ctx: &mut Ctx<'_, '_>, raw: Value) -> Result<Value, EditorError> {
    let p: AddParams = params(ctx, raw.clone())?;
    let doc = ctx.editable()?;
    let idx = page_index(ctx, p.page, doc.body.pages.len())?;
    let page = doc
        .body
        .pages
        .get(idx)
        .ok_or_else(|| EditorError::new("render.page_out_of_range", "page out of range"))?;
    let parent = page.id.clone();
    let prefix = match p.kind {
        AddKind::Rect => "rect",
        AddKind::Ellipse => "ellipse",
        AddKind::Line => "line",
        AddKind::Text => "text",
    };
    let id = match p.id {
        Some(id) => id,
        None => unique_id(prefix, &all_ids(&doc)),
    };

    let resolved = resolve_tokens(&doc.tokens).resolved;
    let mut taken_tokens: BTreeSet<String> =
        doc.tokens.tokens.iter().map(|t| t.id.clone()).collect();
    let mut ops: Vec<Op> = Vec::new();

    let mut ensure_token = |base: &str, token_type: &str, value: &str| -> String {
        let mut tid = base.to_owned();
        let mut n = 2_u32;
        while taken_tokens.contains(&tid) {
            tid = format!("{base}-{n}");
            n += 1;
        }
        taken_tokens.insert(tid.clone());
        ops.push(create_token_op(&tid, token_type, value));
        tid
    };

    let color_tok = resolved
        .iter()
        .find(|(_, t)| matches!(t.token_type, TokenType::Color))
        .map(|(k, _)| k.clone())
        .unwrap_or_else(|| ensure_token("color.accent", "color", "#0870a6"));

    let mut dim_tok = |base: &str, px: f64| -> String {
        resolved
            .iter()
            .find(|(_, t)| match &t.value {
                ResolvedValue::Dimension(d) => {
                    dim_to_px(d.value, &d.unit).is_some_and(|v| (v - px).abs() < 1e-6)
                }
                ResolvedValue::Color(_)
                | ResolvedValue::CmykColor { .. }
                | ResolvedValue::Number(_)
                | ResolvedValue::FontFamily(_)
                | ResolvedValue::FontWeight(_)
                | ResolvedValue::Gradient(_)
                | ResolvedValue::Shadow(_)
                | ResolvedValue::Filter(_)
                | ResolvedValue::Mask(_)
                | ResolvedValue::Duration(_)
                | ResolvedValue::Easing(_) => false,
            })
            .map(|(k, _)| k.clone())
            .unwrap_or_else(|| ensure_token(base, "dimension", &format!("(px){}", fmt_px(px))))
    };

    let font_tok = resolved
        .iter()
        .find(|(_, t)| matches!(t.token_type, TokenType::FontFamily))
        .map(|(k, _)| k.clone());

    let x = fmt_px(p.x);
    let y = fmt_px(p.y);
    let color_ref = format!("(token)\"{}\"", escape_kdl_str(&color_tok));
    let source = match p.kind {
        AddKind::Rect => {
            let w = fmt_px(p.w.unwrap_or(120.0).max(1.0));
            let h = fmt_px(p.h.unwrap_or(80.0).max(1.0));
            format!("rect id=\"{id}\" x=(px){x} y=(px){y} w=(px){w} h=(px){h} fill={color_ref}")
        }
        AddKind::Ellipse => {
            let w = fmt_px(p.w.unwrap_or(100.0).max(1.0));
            let h = fmt_px(p.h.unwrap_or(100.0).max(1.0));
            format!("ellipse id=\"{id}\" x=(px){x} y=(px){y} w=(px){w} h=(px){h} fill={color_ref}")
        }
        AddKind::Line => {
            let x2 = fmt_px(p.x2.unwrap_or(p.x + p.w.unwrap_or(120.0)));
            let y2 = fmt_px(p.y2.unwrap_or(p.y + p.h.unwrap_or(0.0)));
            let sw = dim_tok("size.stroke-width.2", 2.0);
            format!(
                "line id=\"{id}\" x1=(px){x} y1=(px){y} x2=(px){x2} y2=(px){y2} stroke={color_ref} stroke-width=(token)\"{}\"",
                escape_kdl_str(&sw)
            )
        }
        AddKind::Text => {
            let w = fmt_px(p.w.unwrap_or(180.0).max(20.0));
            let h = fmt_px(p.h.unwrap_or(32.0).max(16.0));
            let fs = dim_tok("size.font-size.24", 24.0);
            let font = match &font_tok {
                Some(tok) => format!(" font-family=(token)\"{}\"", escape_kdl_str(tok)),
                None => String::new(),
            };
            let body = escape_kdl_str(p.text.as_deref().unwrap_or("Text"));
            format!(
                "text id=\"{id}\" x=(px){x} y=(px){y} w=(px){w} h=(px){h} font-size=(token)\"{}\"{font} fill={color_ref} {{ span \"{body}\" }}",
                escape_kdl_str(&fs)
            )
        }
    };

    ops.push(Op::AddNode {
        parent,
        position: Position::Last,
        source,
    });
    edit(ctx, &doc, ops, vec![id], raw)
}
