//! AST type re-exports for zenith-core.

pub mod action;
pub mod asset;
pub mod block_style;
pub mod brand;
pub mod construction;
pub mod defaults;
pub mod document;
pub mod kerning;
pub mod library;
pub mod motion;
pub mod node;
pub mod policy;
pub mod provenance;
pub mod recipe;
pub mod span;
pub mod strip;
pub mod style;
pub mod token;
pub mod unsupported;
pub mod value;
pub mod variant;

// Flat re-exports used throughout the crate.
pub use action::ActionDef;
pub use asset::{AssetBlock, AssetDecl, AssetKind};
pub use block_style::{BLOCK_ROLE_VOCAB, BlockStyle};
pub use brand::BrandContract;
pub use construction::{ConstructionBlock, ConstructionGuideDef};
pub use defaults::{
    DEFAULTS_ENTRY_PROPS, DEFAULTS_UNSUPPORTED_KINDS, DefaultsBlock, DefaultsEntry, DefaultsKind,
    DefaultsRejection, RejectedDefaultsEntry,
};
pub use document::{
    ComponentDef, Document, DocumentBody, Fold, ImportDecl, MasterDef, Page, PortDef, Project,
    SafeZone, SafeZoneType, SectionDef, TokenMapDecl,
};
pub use kerning::KerningPair;
pub use library::LibraryDef;
pub use motion::{
    CUE_PRESETS, CUE_TRIGGERS, CameraKeyframe, Duration, DurationUnit, EasingLiteral, MotionCue,
    MotionDefaults, MotionDurationRef, MotionEasingRef, NAMED_EASINGS, NodeMotion, PageMotion,
    PageTransition, StepHold, TRANSITION_KINDS,
};
pub use node::{
    AggregateOp, Anchor, AnchorEdge, AnchorKind, AnchorRefs, AnchorSiblings, AnchorView, ChartNode,
    ChartSeries, CodeNode, ConnectorAnchor, ConnectorAnchorParseError, ConnectorNode, EllipseNode,
    FieldNode, FootnoteNode, FrameNode, GroupNode, GroupRowKind, GroupRowSource, ImageNode,
    InstanceNode, LayoutAlign, LayoutContainer, LayoutItem, LayoutJustify, LayoutKind,
    LayoutPosition, LightNode, LineNode, MeshNode, Node, ObjectPosition, Override,
    PLACEHOLDER_ROLE, PLACEHOLDER_TEXT, PathAnchor, PathNode, PathSubpath, PathSubpathRef,
    PatternNode, Point, PolygonNode, PolylineNode, ProtectedRegion, RectNode, ShapeNode,
    SizeKeyword, TableAggregate, TableCell, TableColumn, TableNode, TableRow, TableVerify,
    TextNode, TextSpan, TocNode, UnknownNode, UnknownProperty, UnknownValue, anchor_xy,
    derive_anchor_origin, parse_anchor, parse_anchor_edge, parse_connector_anchor,
    resolve_geometry_px, subtree_uses_layout, translate_node,
};
pub use policy::{DiagnosticPolicy, PolicyEntry, PolicyVerb};
pub use provenance::ProvenanceDef;
pub use recipe::{RecipeDef, RecipeParam};
pub use span::Span;
pub use strip::{strip_node_spans, strip_spans};
pub use style::{
    STYLE_ENUM_KEYS, STYLE_RECOGNIZED_KEYS, Style, StyleBlock, UnknownStyleProp,
    canonicalize_style_key, style_enum_values,
};
pub use token::{
    FilterKind, FilterLiteral, FilterOp, GradientKind, GradientLiteral, GradientStopRef,
    MaskLiteral, MaskShape, ShadowLayerRef, ShadowLiteral, Token, TokenBlock, TokenLiteral,
    TokenType, TokenValue,
};
pub use unsupported::{ChildSite, UnsupportedChild};
pub use value::{
    CM_PER_INCH, Dimension, MM_PER_INCH, PT_PER_INCH, PX_PER_INCH, PX_TO_PT, PropertyValue, Unit,
    dim_to_px, format_number,
};
pub use variant::{VariantDef, VariantOverride};
