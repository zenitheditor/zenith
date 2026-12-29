//! Container node structs that own child `Node`s: frame, group, and the table
//! family (table + column/row/cell).

use std::collections::BTreeMap;

use crate::ast::Span;
use crate::ast::value::{Dimension, PropertyValue};

use super::common::{Node, UnknownProperty};
use super::layout_item::{LayoutContainer, LayoutItem, LayoutKind};

/// A `frame` node — a container that clips and (optionally) lays out its
/// children, rendering them in source order (first child = bottom of z-order).
///
/// An absolute frame (no `layout`) has required geometry (x, y, w, h) that
/// defines the clip rectangle. Every frame translates its children: a child
/// `x` / `y` counts from the frame's top-left ([`Node::child_space`]). A
/// `row` / `column` / `grid` frame places its flow children inside its padded
/// content box.
/// `fill` / `stroke` / `radius` paint the frame box under its children, and a
/// clipping frame with a radius clips to the rounded box.
///
/// Opacity cascades (multiplies) into all descendant node alphas, exactly as
/// in `GroupNode`.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameNode {
    pub id: String,
    pub name: Option<String>,
    pub role: Option<String>,
    /// Required: clip-rectangle left edge in the parent's child space.
    pub x: Option<PropertyValue>,
    /// Required: clip-rectangle top edge in the parent's child space.
    pub y: Option<PropertyValue>,
    /// Clip-rectangle width (optional on a layout frame placed by its parent).
    pub w: Option<PropertyValue>,
    /// Clip-rectangle height (optional on a layout frame placed by its parent).
    pub h: Option<PropertyValue>,
    /// Layout mode. `column` stacks children top to bottom inside the padded
    /// content box with `gap` between them; `grid` tiles children row-major into
    /// a `columns × rows` grid with uniform `gap` gutters; `row` stacks children
    /// left to right; `None` / `absolute` keeps authored child coordinates,
    /// counted from the frame's top-left.
    pub layout: Option<LayoutKind>,
    /// Container attributes (`gap`, `padding*`, `justify`, `align`, `wrap`, …).
    pub container: LayoutContainer,
    /// Clip children to the frame box. `None` → clip, except for `row` /
    /// `column` frames, which default to no clip.
    pub clip: Option<bool>,
    /// Background paint drawn under the children (color or gradient token).
    pub fill: Option<PropertyValue>,
    /// Border color token drawn around the frame box.
    pub stroke: Option<PropertyValue>,
    /// Border width (dimension token).
    pub stroke_width: Option<PropertyValue>,
    /// Corner radius of the background and border (dimension token).
    pub radius: Option<PropertyValue>,
    /// Item attributes used when this frame is a child of a `row` / `column` frame.
    pub layout_item: LayoutItem,
    /// Grid column count for `layout="grid"` (ignored otherwise). When the frame
    /// uses grid layout, children tile row-major into `columns` columns; absent →
    /// treated as 1 column. KDL: `columns=2`.
    pub columns: Option<u32>,
    /// Grid row count for `layout="grid"` (ignored otherwise). Absent → derived as
    /// `ceil(child_count / columns)` so the grid grows to fit its children. KDL:
    /// `rows=3`.
    pub rows: Option<u32>,
    /// Opacity that cascades (multiplies) into all descendant node alphas.
    pub opacity: Option<f64>,
    /// When `Some(false)` the entire subtree (including the clip) is excluded
    /// from the render.
    pub visible: Option<bool>,
    pub locked: Option<bool>,
    /// Rotation in degrees, applied at render about the node's center (the
    /// subtree rotates with it; see the compile-site notes for clip limitations).
    pub rotate: Option<Dimension>,
    /// Compositing blend mode: `"normal"` (default) or one of the 11 separable
    /// blends. `None`/`"normal"` render source-over (byte-identical).
    pub blend_mode: Option<String>,
    /// Drop shadow / outer glow, as a `(token)` ref to a `shadow` token.
    pub shadow: Option<PropertyValue>,
    /// Color/image filter stack, as a `(token)` ref to a `filter` token.
    pub filter: Option<PropertyValue>,
    /// Soft reveal mask, as a `(token)` ref to a `mask` token.
    pub mask: Option<PropertyValue>,
    /// Gaussian blur radius applied to the node's own rendered ink (sigma in
    /// the declared unit, resolved to pixels at compile time). `None` / 0 →
    /// no blur (byte-identical to having no attribute).
    pub blur: Option<Dimension>,
    pub style: Option<String>,
    /// Child nodes in source order.
    pub children: Vec<Node>,
    /// Page-relative placement anchor (one of the nine named positions, e.g.
    /// `"bottom-right"`). When present and recognized, the compile step derives
    /// the node's x and/or y from the page and node dimensions. An explicitly-
    /// authored x or y always wins.
    pub anchor: Option<String>,
    /// Optional safe-zone reference for the anchor. See [`RectNode::anchor_zone`](super::RectNode::anchor_zone).
    pub anchor_zone: Option<String>,
    /// Optional sibling node id for sibling-relative anchor positioning.
    /// See [`RectNode::anchor_sibling`](super::RectNode::anchor_sibling).
    pub anchor_sibling: Option<String>,
    /// Adjacent-placement edge relative to `anchor-sibling`: `above`/`below`/`before`/`after`.
    /// See [`RectNode::anchor_edge`](super::RectNode::anchor_edge).
    pub anchor_edge: Option<String>,
    /// Gap (px) between this node and its `anchor-sibling` edge when `anchor-edge` is set.
    /// See [`RectNode::anchor_gap`](super::RectNode::anchor_gap).
    pub anchor_gap: Option<Dimension>,
    /// Parent-relative anchor toggle. See [`RectNode::anchor_parent`](super::RectNode::anchor_parent).
    pub anchor_parent: Option<bool>,
    /// Source declaration span, when available.
    pub source_span: Option<Span>,
    /// Unknown properties preserved for forward-compat.
    pub unknown_props: BTreeMap<String, UnknownProperty>,
}

impl FrameNode {
    /// True when the frame clips its children. `clip` defaults on, except for
    /// stacking frames (`row` / `column`).
    pub fn clips(&self) -> bool {
        self.clip
            .unwrap_or_else(|| !self.layout.as_ref().is_some_and(LayoutKind::is_stack))
    }
}

/// A named text-safe rectangle declared on a [`GroupNode`] as a
/// `protected-region` child.
///
/// Declared as `protected-region id="…" x=(px)N y=(px)N w=(px)N h=(px)N`
/// (with an optional `label`). Non-rendering metadata: it is not emitted to
/// the scene and carries no visual properties of its own. Consumers (e.g.
/// external layout tools) may consult it to avoid placing text over UI chrome
/// or other reserved areas.
#[derive(Debug, Clone, PartialEq)]
pub struct ProtectedRegion {
    pub id: String,
    pub x: Dimension,
    pub y: Dimension,
    pub w: Dimension,
    pub h: Dimension,
    pub label: Option<String>,
    pub source_span: Option<Span>,
}

/// A `group` node — a container that holds child nodes and renders them in
/// source order (first child = bottom of z-order).
///
/// Groups introduce recursive nesting: a group can contain any mix of leaf
/// nodes and further groups.  The group itself emits no scene command; it
/// only propagates a render context (opacity cascade + translation offset)
/// to its descendants.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupNode {
    pub id: String,
    pub name: Option<String>,
    pub role: Option<String>,
    /// Advisory x-translation offset applied to the subtree (default 0).
    pub x: Option<PropertyValue>,
    /// Advisory y-translation offset applied to the subtree (default 0).
    pub y: Option<PropertyValue>,
    /// Advisory bounding width — NOT used to scale children.
    pub w: Option<PropertyValue>,
    /// Advisory bounding height — NOT used to scale children.
    pub h: Option<PropertyValue>,
    /// Item attributes used when this node is a child of a `row` / `column` frame.
    pub layout_item: LayoutItem,
    /// Opacity that cascades (multiplies) into all descendant node alphas.
    pub opacity: Option<f64>,
    /// When `Some(false)` the entire subtree is excluded from the render.
    pub visible: Option<bool>,
    pub locked: Option<bool>,
    /// Rotation in degrees, applied at render about the node's center (the
    /// subtree rotates with it; see the compile-site notes for clip limitations).
    pub rotate: Option<Dimension>,
    /// Compositing blend mode: `"normal"` (default) or one of the 11 separable
    /// blends. `None`/`"normal"` render source-over (byte-identical).
    pub blend_mode: Option<String>,
    /// Drop shadow / outer glow, as a `(token)` ref to a `shadow` token.
    pub shadow: Option<PropertyValue>,
    /// Color/image filter stack, as a `(token)` ref to a `filter` token.
    pub filter: Option<PropertyValue>,
    /// Soft reveal mask, as a `(token)` ref to a `mask` token.
    pub mask: Option<PropertyValue>,
    /// Gaussian blur radius applied to the node's own rendered ink (sigma in
    /// the declared unit, resolved to pixels at compile time). `None` / 0 →
    /// no blur (byte-identical to having no attribute).
    pub blur: Option<Dimension>,
    pub style: Option<String>,
    /// Advisory semantic layer role for external tooling (e.g. `"background"`,
    /// `"overlay"`). Non-rendering; distinct from the structural `role` field.
    /// Open-ended string; no value is invalid.
    pub semantic_role: Option<String>,
    /// Advisory visual prominence hint in the range `0.0..=1.0`. Non-rendering;
    /// values outside this range produce a validation warning.
    pub intensity: Option<f64>,
    /// Advisory z-ordering hint for external tooling. Non-rendering; all integer
    /// values are valid.
    pub layer_priority: Option<i64>,
    /// Live radial symmetry count for this group's child subtree. When set to
    /// `n > 1`, the compiler renders the authored children once, then renders
    /// `n - 1` deterministic rotated copies around `symmetry_cx/cy`.
    pub symmetry_count: Option<u32>,
    /// Live radial symmetry center X coordinate.
    pub symmetry_cx: Option<Dimension>,
    /// Live radial symmetry center Y coordinate.
    pub symmetry_cy: Option<Dimension>,
    /// Optional starting angle for generated copies, in degrees. In `radial`
    /// mode this is the angular offset of the first rotated copy; in `mirror`
    /// mode it is the angle of the primary reflection axis.
    pub symmetry_start_angle: Option<Dimension>,
    /// Live symmetry mode: `"radial"` (rotated copies, the default when absent)
    /// or `"mirror"` (dihedral reflection about `symmetry_cx/cy` at the
    /// `symmetry_start_angle` axis). Absent renders byte-identical to `radial`.
    pub symmetry_mode: Option<String>,
    /// Child nodes in source order.
    pub children: Vec<Node>,
    /// Advisory text-safe rectangles declared as `protected-region` children.
    /// Non-rendering metadata; defaults to empty (byte-identical output when absent).
    pub protected_regions: Vec<ProtectedRegion>,
    /// Ids of parameters that external tooling is permitted to tweak, declared
    /// as `editable-param id="…"` children. Non-rendering metadata; defaults to
    /// empty (byte-identical output when absent).
    pub editable_param_ids: Vec<String>,
    /// Page-relative placement anchor (one of the nine named positions, e.g.
    /// `"bottom-right"`). When present and recognized, the compile step derives
    /// the node's x and/or y from the page and node dimensions. An explicitly-
    /// authored x or y always wins.
    pub anchor: Option<String>,
    /// Optional safe-zone reference for the anchor. See [`RectNode::anchor_zone`](super::RectNode::anchor_zone).
    pub anchor_zone: Option<String>,
    /// Optional sibling node id for sibling-relative anchor positioning.
    /// See [`RectNode::anchor_sibling`](super::RectNode::anchor_sibling).
    pub anchor_sibling: Option<String>,
    /// Adjacent-placement edge relative to `anchor-sibling`: `above`/`below`/`before`/`after`.
    /// See [`RectNode::anchor_edge`](super::RectNode::anchor_edge).
    pub anchor_edge: Option<String>,
    /// Gap (px) between this node and its `anchor-sibling` edge when `anchor-edge` is set.
    /// See [`RectNode::anchor_gap`](super::RectNode::anchor_gap).
    pub anchor_gap: Option<Dimension>,
    /// Parent-relative anchor toggle. See [`RectNode::anchor_parent`](super::RectNode::anchor_parent).
    pub anchor_parent: Option<bool>,
    /// Source declaration span, when available.
    pub source_span: Option<Span>,
    /// Unknown properties preserved for forward-compat.
    pub unknown_props: BTreeMap<String, UnknownProperty>,
}

/// A single column declaration in a [`TableNode`] (a `column` child).
///
/// `width` absent means an AUTO column: its width is content-based (the natural
/// width its cells demand), scaled to fit the table's leftover width.
#[derive(Debug, Clone, PartialEq)]
pub struct TableColumn {
    /// Explicit column width; `None` = auto (content-based width).
    pub width: Option<Dimension>,
    /// Source declaration span, when available.
    pub source_span: Option<Span>,
    /// Unknown properties preserved for forward-compat.
    pub unknown_props: BTreeMap<String, UnknownProperty>,
}

/// A single cell in a [`TableRow`] (a `cell` child).
///
/// A cell holds ordinary child nodes (text/rect/image/…) — the same node model
/// used by `frame`/`group` children — and may span multiple columns/rows via
/// `colspan`/`rowspan` (HTML-table cell flow).
#[derive(Debug, Clone, PartialEq)]
pub struct TableCell {
    /// Number of columns this cell spans (default 1).
    pub colspan: u32,
    /// Number of rows this cell spans (default 1).
    pub rowspan: u32,
    /// Cell content — ordinary nodes in source order.
    pub children: Vec<Node>,
    /// Per-cell background fill override (token-required color).
    pub fill: Option<PropertyValue>,
    /// Per-cell border color override (token-required color).
    pub border: Option<PropertyValue>,
    /// Per-cell border width override (token/dimension).
    pub border_width: Option<PropertyValue>,
    /// Per-cell horizontal alignment override (`start`/`center`/`end`).
    pub h_align: Option<String>,
    /// Per-cell vertical alignment override (`top`/`middle`/`bottom`).
    pub v_align: Option<String>,
    /// Source declaration span, when available.
    pub source_span: Option<Span>,
    /// Unknown properties preserved for forward-compat.
    pub unknown_props: BTreeMap<String, UnknownProperty>,
}

/// Operation for a declared [`TableAggregate`].
///
/// All six operations (`Sum`, `Count`, `First`, `Last`, `Min`, and `Max`) are
/// supported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AggregateOp {
    Sum,
    Count,
    First,
    Last,
    Min,
    Max,
}

impl AggregateOp {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Count => "count",
            Self::First => "first",
            Self::Last => "last",
            Self::Min => "min",
            Self::Max => "max",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "sum" => Some(Self::Sum),
            "count" => Some(Self::Count),
            "first" => Some(Self::First),
            "last" => Some(Self::Last),
            "min" => Some(Self::Min),
            "max" => Some(Self::Max),
            _ => None,
        }
    }
}

/// A declared aggregate on a [`TableNode`], independent of displayed columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableAggregate {
    pub id: String,
    pub op: AggregateOp,
    /// Record field name for `sum`, `first`, `last`, `min`, and `max` (absent for `count`).
    pub field: Option<String>,
    pub source_span: Option<Span>,
}

/// A declared equality check comparing a table's final aggregate value
/// against a caller-supplied bound data field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableVerify {
    pub aggregate: String,
    pub expected: String,
    pub source_span: Option<Span>,
}

/// Kind of row inside an expanded repeating group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupRowKind {
    Header,
    Record,
    Footer,
}

/// AST-only group membership mark stamped on expanded group header, record, and
/// footer rows. Never written to KDL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRowSource {
    /// Source table's list key (same as `repeat`).
    pub list_key: String,
    /// 0-based index of the group within the table's expanded repeating block.
    pub group_index: usize,
    /// Whether this row is a group header, a record, or a group footer.
    pub kind: GroupRowKind,
}
/// A single row in a [`TableNode`] (a `row` child), holding cells left→right.
#[derive(Debug, Clone, PartialEq)]
pub struct TableRow {
    /// Optional data-binding key for repeating this row over `DataContext::rows`
    /// (e.g. `repeat="items"`). `None` for ordinary static rows.
    pub repeat: Option<String>,
    /// Optional record field name to group consecutive repeated records by
    /// (e.g. `group-by="department"`). Valid only when `repeat` is set.
    pub group_by: Option<String>,
    /// Optional list key for a group header row placed directly before a
    /// `row repeat="<key>" group-by="..."`. Expands once per group.
    pub group_header: Option<String>,
    /// Optional list key for a group footer row placed directly after a
    /// `row repeat="<key>" group-by="..."`. Expands once per group.
    pub group_footer: Option<String>,
    /// AST-only origin `(list_key, original_row_index)` stamped when `repeat`
    /// expands a row. Never written to KDL. Used by table sums so repeated rows
    /// resolve bound fields directly from `DataContext::rows`.
    pub repeat_source: Option<(String, usize)>,
    /// AST-only group mark stamped when `repeat` + `group-by` expands rows.
    /// Never written to KDL.
    pub group_source: Option<GroupRowSource>,
    /// Cells in source order (left→right).
    pub cells: Vec<TableCell>,
    /// Source declaration span, when available.
    pub source_span: Option<Span>,
    /// Unknown properties preserved for forward-compat.
    pub unknown_props: BTreeMap<String, UnknownProperty>,
}

/// A `table` node — a grid container of `column`/`row`/`cell` children.
///
/// Renders tables with explicit, proportional, or content-based (auto) column
/// widths; separate or collapsed borders; styled header rows; and multi-page
/// flow when a table is taller than its page.
#[derive(Debug, Clone, PartialEq)]
pub struct TableNode {
    pub id: String,
    pub name: Option<String>,
    pub role: Option<String>,
    /// Required: table box left edge in the parent's child space.
    pub x: Option<PropertyValue>,
    /// Required: table box top edge in the parent's child space.
    pub y: Option<PropertyValue>,
    /// Required: table box width.
    pub w: Option<PropertyValue>,
    /// Required: table box height.
    pub h: Option<PropertyValue>,
    /// Item attributes used when this node is a child of a `row` / `column` frame.
    pub layout_item: LayoutItem,
    /// Column declarations, order = left→right.
    pub columns: Vec<TableColumn>,
    /// Row declarations, order = top→bottom.
    pub rows: Vec<TableRow>,
    /// Declared table aggregates (`aggregate id="..." op="sum|count|first|last|min|max" [field="..."]`).
    pub aggregates: Vec<TableAggregate>,
    /// Declared table equality checks (`verify aggregate="..." expected="..."`).
    pub verifies: Vec<TableVerify>,
    /// First N rows are headers: styled via `header_fill`/`header_style` and
    /// repeated atop each page slice in multi-page flow.
    pub header_rows: Option<u32>,
    /// Multi-page flow id. Tables sharing a `flows` id form ONE logical table:
    /// the FIRST member (page-order, then source-order) is the SOURCE carrying
    /// all rows + columns; continuation members declare the same id with empty
    /// rows and receive the body-row slice that fits their box, with header rows
    /// repeated. Mirrors the text-node `chain` field. `None` = standalone table.
    pub flows: Option<String>,
    /// When `Some(true)` and `flows` is `None`, the compiler automatically
    /// clones the owning page as needed and distributes overflowing body rows
    /// across continuation pages via `table_flow`.
    pub paginate: Option<bool>,
    /// Whether `header_rows` repeat atop continuation pages in a table flow or
    /// auto-paginated table. `None` / `Some(true)` repeats headers (default);
    /// `Some(false)` renders headers only on the first page.
    pub repeat_header: Option<bool>,
    /// Last N rows are footer rows (e.g. page subtotal or grand total).
    pub footer_rows: Option<u32>,
    /// When `footer_rows` appear in multi-page flow: `"last"` (default) shows
    /// them only on the final page; `"every"` repeats them on every page.
    pub footer_show: Option<String>,
    /// Minimum number of body rows to keep with the final footer rows when the
    /// table spans multiple pages. `None` keeps the default orphan-footer guard.
    pub keep_with_total: Option<u32>,
    /// Uniform gutter between cells in px (token or literal).
    pub gap: Option<PropertyValue>,
    /// Inset inside each cell in px (token or literal).
    pub cell_padding: Option<PropertyValue>,
    /// Border model: `"separate"` (default) or `"collapse"`; both are rendered.
    pub border_collapse: Option<String>,
    /// Default cell background (token-required color).
    pub fill: Option<PropertyValue>,
    /// Default cell border color (token-required color).
    pub border: Option<PropertyValue>,
    /// Default border width (token/dimension).
    pub border_width: Option<PropertyValue>,
    /// Header-row background override, applied to header cells (precedence:
    /// cell.fill > header_fill > table.fill).
    pub header_fill: Option<PropertyValue>,
    /// Alternating body-row background override (`(row - header_rows) % 2 == 1`).
    pub zebra_fill: Option<PropertyValue>,
    /// Header text style ref, applied to header-row cell text.
    pub header_style: Option<String>,
    /// Border drawing style: `"grid"` (default), `"horizontal"` (row dividers only),
    /// or `"none"` (no border strokes).
    pub border_style: Option<String>,
    /// Corner radius of the table box (token or dimension); when positive, clips
    /// cell fills and borders to a rounded rectangle.
    pub radius: Option<PropertyValue>,
    /// Default horizontal alignment (`start`(default)/`center`/`end`).
    pub h_align: Option<String>,
    /// Default vertical alignment (`top`(default)/`middle`/`bottom`).
    pub v_align: Option<String>,
    pub style: Option<String>,
    pub opacity: Option<f64>,
    pub visible: Option<bool>,
    pub locked: Option<bool>,
    /// Rotation — parsed and preserved but not yet applied at render for tables.
    pub rotate: Option<Dimension>,
    /// Page-relative placement anchor (one of the nine named positions, e.g.
    /// `"bottom-right"`). When present and recognized, the compile step derives
    /// the node's x and/or y from the page and node dimensions. An explicitly-
    /// authored x or y always wins.
    pub anchor: Option<String>,
    /// Optional safe-zone reference for the anchor. See [`RectNode::anchor_zone`](super::RectNode::anchor_zone).
    pub anchor_zone: Option<String>,
    /// Optional sibling node id for sibling-relative anchor positioning.
    /// See [`RectNode::anchor_sibling`](super::RectNode::anchor_sibling).
    pub anchor_sibling: Option<String>,
    /// Adjacent-placement edge relative to `anchor-sibling`: `above`/`below`/`before`/`after`.
    /// See [`RectNode::anchor_edge`](super::RectNode::anchor_edge).
    pub anchor_edge: Option<String>,
    /// Gap (px) between this node and its `anchor-sibling` edge when `anchor-edge` is set.
    /// See [`RectNode::anchor_gap`](super::RectNode::anchor_gap).
    pub anchor_gap: Option<Dimension>,
    /// Parent-relative anchor toggle. See [`RectNode::anchor_parent`](super::RectNode::anchor_parent).
    pub anchor_parent: Option<bool>,
    /// Source declaration span, when available.
    pub source_span: Option<Span>,
    /// Unknown properties preserved for forward-compat.
    pub unknown_props: BTreeMap<String, UnknownProperty>,
}
