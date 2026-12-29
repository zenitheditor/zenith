//! Node types for the renderable layer of a `.zen` document.
//!
//! Wiring-only root: the node-layer types are grouped into cohesion-based
//! submodules and re-exported flat here so the crate's public surface
//! (`zenith_core::RectNode`, `ast::node::Anchor`, …) is unchanged.

mod accessors;
mod anchor;
mod anchor_origin;
mod anchor_view;
mod common;
mod container;
mod effect;
mod layout_item;
mod layout_scan;
mod leaf;
mod meta;
mod space;
mod special;

pub use accessors::{BoxView, PLACEHOLDER_ROLE, PLACEHOLDER_TEXT};
pub use anchor::{
    Anchor, AnchorEdge, ConnectorAnchor, ConnectorAnchorParseError, anchor_xy, parse_anchor,
    parse_anchor_edge, parse_connector_anchor,
};
pub use anchor_origin::{AnchorRefs, AnchorSiblings, derive_anchor_origin};
pub use anchor_view::AnchorView;
pub use common::{Node, ObjectPosition, Point, TextSpan, UnknownProperty, UnknownValue};
pub use container::{
    AggregateOp, FrameNode, GroupNode, GroupRowKind, GroupRowSource, ProtectedRegion,
    TableAggregate, TableCell, TableColumn, TableNode, TableRow, TableVerify,
};
pub use effect::{LightNode, MeshNode};
pub use layout_item::{
    LayoutAlign, LayoutContainer, LayoutItem, LayoutJustify, LayoutKind, LayoutPosition,
    SizeKeyword,
};
pub use layout_scan::subtree_uses_layout;
pub use leaf::{
    AnchorKind, ChartNode, ChartSeries, CodeNode, EllipseNode, ImageNode, LineNode, PathAnchor,
    PathNode, PathSubpath, PathSubpathRef, PatternNode, PolygonNode, PolylineNode, RectNode,
    TextNode,
};
pub use space::{resolve_geometry_px, translate_node};
pub use special::{
    ConnectorNode, FieldNode, FootnoteNode, InstanceNode, Override, ShapeNode, TocNode, UnknownNode,
};
