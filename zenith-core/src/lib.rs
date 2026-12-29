//! Foundation crate for Zenith.
//!
//! Owns the KDL-v2 parser adapter, semantic AST types, canonical formatter,
//! token types and resolution, validation engine with the full diagnostic set,
//! machine fixes for diagnostics (`fix`),
//! AST-based migrations, and deterministic font and asset resolution.
//! Pure geometry (`zenith-geometry`) is the only other Zenith dependency —
//! used for exact path-fill contrast containment.

pub mod asset;
pub mod ast;
pub mod budget;
pub mod color;
pub mod color_interp;
pub mod data;
pub mod defaults;
pub mod diag_catalog;
pub mod diagnostics;
pub mod error;
pub mod fix;
pub mod font;
pub mod format;
pub mod markdown;
pub mod parse;
pub mod patch;
pub mod schema;
mod suggest;
pub mod theme;
pub mod tokens;
pub mod util;
pub mod validate;

// Curated flat re-exports for the most-used public surface.
pub use asset::{AssetData, AssetProvider, BytesAssetProvider};
pub use ast::brand::merge_brand_contract;
pub use ast::{
    ActionDef, AggregateOp, Anchor, AnchorEdge, AnchorKind, AnchorRefs, AnchorSiblings, AnchorView,
    AssetBlock, AssetDecl, AssetKind, BLOCK_ROLE_VOCAB, BlockStyle, BrandContract, CM_PER_INCH,
    CameraKeyframe, ChartNode, ChartSeries, CodeNode, ComponentDef, ConnectorNode,
    ConstructionBlock, ConstructionGuideDef, DEFAULTS_UNSUPPORTED_KINDS, DefaultsBlock,
    DefaultsEntry, DefaultsKind, DefaultsRejection, DiagnosticPolicy, Dimension, Document,
    DocumentBody, Duration, DurationUnit, EasingLiteral, EllipseNode, FieldNode, FilterKind,
    FilterLiteral, FilterOp, FootnoteNode, FrameNode, GradientKind, GradientLiteral,
    GradientStopRef, GroupNode, GroupRowKind, GroupRowSource, ImageNode, ImportDecl, InstanceNode,
    KerningPair, LayoutAlign, LayoutContainer, LayoutItem, LayoutJustify, LayoutKind,
    LayoutPosition, LibraryDef, LightNode, LineNode, MM_PER_INCH, MaskLiteral, MaskShape,
    MasterDef, MeshNode, MotionCue, MotionDefaults, MotionDurationRef, MotionEasingRef, Node,
    NodeMotion, ObjectPosition, Override, PT_PER_INCH, PX_PER_INCH, PX_TO_PT, Page, PageMotion,
    PageTransition, PathAnchor, PathNode, PathSubpath, PathSubpathRef, PatternNode, Point,
    PolicyEntry, PolicyVerb, PolygonNode, PolylineNode, Project, PropertyValue, ProtectedRegion,
    ProvenanceDef, RecipeDef, RecipeParam, RectNode, STYLE_ENUM_KEYS, STYLE_RECOGNIZED_KEYS,
    SafeZone, SafeZoneType, SectionDef, ShadowLayerRef, ShadowLiteral, ShapeNode, SizeKeyword,
    Span, Style, StyleBlock, TableAggregate, TableCell, TableColumn, TableNode, TableRow,
    TableVerify, TextNode, TextSpan, TocNode, Token, TokenBlock, TokenLiteral, TokenMapDecl,
    TokenType, TokenValue, Unit, UnknownNode, UnknownProperty, UnknownStyleProp, UnknownValue,
    VariantDef, VariantOverride, anchor_xy, canonicalize_style_key, derive_anchor_origin,
    dim_to_px, format_number, parse_anchor, parse_anchor_edge, resolve_geometry_px,
    strip_node_spans, strip_spans, style_enum_values, subtree_uses_layout, translate_node,
};
pub use budget::{BudgetTrip, RenderBudget};
pub use color::{
    BlendMode, Cmyk, Color, GradientPaint, GradientStop, apca_lc, best_text_color, cmyk_to_hex,
    cmyk_to_srgb, contrast_ratio, parse_cmyk, parse_rgb, relative_luminance,
};
pub use color_interp::{
    Oklab, lerp_color_oklab, lerp_gradient_oklab, oklab_to_srgb, solid_as_gradient, srgb_to_oklab,
};
pub use data::{
    DataContext, DataFormat, DataMode, DataValueKind, TemplateField, TemplateFieldKind,
    TextDirection, format_data_value, resolve_direction, try_format_data_value, validate_bcp47,
};
#[cfg(feature = "link-policy")]
pub use data::{LinkPolicy, LinkValidationError};
pub use diagnostics::{Diagnostic, DiagnosticExtra, FixHint, Severity};
pub use error::{FormatError, ParseError, ParseErrorCode};
pub use font::{
    BundledFace, BytesFontProvider, FaceRequest, FallbackGlyph, FontAlternateFeature,
    FontAlternateParseError, FontData, FontMissLog, FontProvider, FontSource, FontStyle,
    bundled_face_by_file, bundled_face_for, bundled_faces, default_provider,
    parse_font_alternate_spec,
};
#[cfg(feature = "local-fonts")]
pub use font::{
    FontEmbedding, LocalFontEntry, filter_wanted_families, font_embedding, scan_font_dirs,
};
pub use markdown::{ListKind, MdBlock, parse_block_markdown, parse_inline_markdown};
pub use parse::{KdlAdapter, KdlSource, parse_brand_contract, parse_diagnostic_policy};
pub use patch::{PatchError, PatchErrorCode, Patched, patch_source, try_patch_source};
pub use suggest::{find_suggestion, format_candidate_list, nearest_names};
#[cfg(feature = "syntax-highlight")]
pub use tokens::{
    HighlightToken, SyntaxTheme, TokenKind, builtin_color, is_supported, scan, supported_languages,
    token_id_for_kind,
};
pub use tokens::{
    ResolvedFilter, ResolvedFilterOp, ResolvedGradient, ResolvedMask, ResolvedShadow,
    ResolvedShadowLayer, ResolvedToken, ResolvedValue, TokenResolution, apply_token_overrides,
    resolve_tokens,
};
pub use util::pattern::{PatternLayout, pattern_positions};
pub use util::{LineIndex, hash_unit, line_col};
pub use validate::{
    ChartTextInk, ContentScope, ContentScopes, ContrastInks, GlyphInk, InkLine, LabelInk, ScopeFit,
    ScopeTokens, ValidationReport, apply_policy, layout_geometry_checks, page_contrast_checks,
    validate, validate_with_policy,
};
