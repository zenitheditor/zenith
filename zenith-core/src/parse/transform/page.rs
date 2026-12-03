//! Transforms for the page-structural nodes: page, fold, and safe-zone.
//!
//! These parsers handle the three KDL node kinds that appear as children of the
//! document body's `page` sequence and carry page-level geometry metadata
//! (dimensions, margins, bleed, baseline grid) together with inline structural
//! decorations (folds and safe-zones) that are separated from renderable
//! children before the main `transform_node` dispatch runs.

use kdl::KdlNode;

use crate::ast::block_style::BlockStyle;
use crate::ast::defaults::DefaultsBlock;

/// Canonical set of property names recognised on a `page` node.
///
/// Both the hyphenated spelling (canonical) and the underscored alias are
/// included for each attribute that accepts either form, matching the lenient
/// parser behaviour. Used by `zenith-core::schema` to surface the authorable
/// attribute list and by tests as a drift guard.
pub(crate) const PAGE_KNOWN_PROPS: &[&str] = &[
    "id",
    "name",
    "source",
    "fit",
    "w",
    "h",
    "background",
    "bleed",
    "margin-inner",
    "margin_inner",
    "margin-outer",
    "margin_outer",
    "margin-top",
    "margin_top",
    "margin-bottom",
    "margin_bottom",
    "baseline-grid",
    "baseline_grid",
    "line-jumps",
    "line_jumps",
    "parity",
    "master",
    "auto-advance",
    "auto_advance",
    "loop",
    "fps",
];

use crate::ast::UnsupportedChild;
use crate::ast::construction::{ConstructionBlock, ConstructionGuideDef};
use crate::ast::document::{Fold, Page, PortDef, SafeZone, SafeZoneType};
use crate::ast::motion::PageMotion;
use crate::ast::node::Node;
use crate::error::{ParseError, ParseErrorCode};

use super::block_style::transform_block_style;
use super::helpers::{
    entry_to_dimension, entry_to_property_value, node_span, optional_bool_prop,
    optional_dimension_prop, optional_i64_prop, optional_string_prop, required_string_prop,
};
use super::node::transform_child;

pub(super) fn transform_page(
    node: &KdlNode,
    sink: &mut Vec<UnsupportedChild>,
) -> Result<Page, ParseError> {
    let id = required_string_prop(node, "id")?.to_owned();
    let name = optional_string_prop(node, "name").map(str::to_owned);
    let source = optional_string_prop(node, "source").map(str::to_owned);
    let fit = optional_string_prop(node, "fit").map(str::to_owned);

    let width = node
        .entry("w")
        .ok_or_else(|| {
            ParseError::at(
                node_span(node),
                ParseErrorCode::InvalidPropertyValue,
                format!("page `{id}` is missing required property `w`"),
            )
        })
        .and_then(|e| entry_to_dimension(e, "w"))?;

    let height = node
        .entry("h")
        .ok_or_else(|| {
            ParseError::at(
                node_span(node),
                ParseErrorCode::InvalidPropertyValue,
                format!("page `{id}` is missing required property `h`"),
            )
        })
        .and_then(|e| entry_to_dimension(e, "h"))?;

    let background = node
        .entry("background")
        .and_then(|e| entry_to_property_value(e).ok());

    // Optional uniform print-bleed margin (e.g. `bleed=(px)35`). Read like any
    // other dimension prop; unit validity (px/pt resolvable, >= 0) is checked by
    // the validator, never the parser, so an out-of-range/odd-unit value is
    // preserved verbatim for a precise warning.
    let bleed = optional_dimension_prop(node, "bleed");

    // Book live-area margins. Read like any other dimension prop; resolvability
    // (px/pt) and sign are checked by the validator's margin advisory, never the
    // parser, so odd-unit/odd-value margins are preserved verbatim. Both the
    // hyphenated and underscored spellings are accepted for forward-compat.
    let margin_inner = optional_dimension_prop(node, "margin-inner")
        .or_else(|| optional_dimension_prop(node, "margin_inner"));
    let margin_outer = optional_dimension_prop(node, "margin-outer")
        .or_else(|| optional_dimension_prop(node, "margin_outer"));
    let margin_top = optional_dimension_prop(node, "margin-top")
        .or_else(|| optional_dimension_prop(node, "margin_top"));
    let margin_bottom = optional_dimension_prop(node, "margin-bottom")
        .or_else(|| optional_dimension_prop(node, "margin_bottom"));

    // Optional page baseline-grid pitch (e.g. `baseline-grid=(px)14`). Read like
    // any other dimension prop; resolvability (px/pt) and sign are checked at
    // compile time (the snap ignores a non-positive/unresolvable value), never
    // the parser, so an odd value is preserved verbatim.
    let baseline_grid = optional_dimension_prop(node, "baseline-grid")
        .or_else(|| optional_dimension_prop(node, "baseline_grid"));

    // Optional page-level line-jump style (`line-jumps="arc"`). Value validity
    // ("none"|"arc"|"gap") is checked by the validator, not the parser, so an
    // unrecognized value is preserved verbatim for a precise warning. Both the
    // hyphenated and underscored spellings are accepted for forward-compat.
    let line_jumps = optional_string_prop(node, "line-jumps")
        .or_else(|| optional_string_prop(node, "line_jumps"))
        .map(str::to_owned);

    // Optional explicit per-page parity override (`parity="verso"`). Value
    // validity ("recto"|"verso") is checked by the validator, not the parser, so
    // an unrecognized value is preserved verbatim for a precise warning.
    let parity = optional_string_prop(node, "parity").map(str::to_owned);

    // Optional master-page reference (`master="m.body"`). Existence is checked by
    // the validator (master.unknown_reference), never the parser.
    let master = optional_string_prop(node, "master").map(str::to_owned);

    let source_span = node_span(node);

    // A page's children block mixes `safe-zone`, `fold`, `construction`,
    // `ports`, `block`, and `defaults` declarations
    // (page metadata, not rendering nodes) with renderable nodes. Split them here:
    // safe-zones go to `page.safe_zones`; folds to `page.folds`; construction
    // guides to `page.construction`; ports to `page.ports`; block style decls to
    // `page.block_styles`; everything else through `transform_node`.
    let mut safe_zones: Vec<SafeZone> = Vec::new();
    let mut folds: Vec<Fold> = Vec::new();
    let mut construction = ConstructionBlock::default();
    let mut ports: Vec<PortDef> = Vec::new();
    let mut block_styles: Vec<BlockStyle> = Vec::new();
    let mut defaults = DefaultsBlock::default();
    let mut motion = PageMotion {
        auto_advance: super::motion::optional_duration_prop(node, "auto-advance")
            .or_else(|| super::motion::optional_duration_prop(node, "auto_advance")),
        loop_deck: optional_bool_prop(node, "loop"),
        fps: optional_i64_prop(node, "fps").and_then(|v| u32::try_from(v).ok()),
        ..PageMotion::default()
    };
    let mut children: Vec<Node> = Vec::new();
    if let Some(doc) = node.children() {
        for child in doc.nodes() {
            match child.name().value() {
                "safe-zone" => safe_zones.push(transform_safe_zone(child)?),
                "fold" => folds.push(transform_fold(child)?),
                "construction" => construction = transform_construction(child)?,
                "ports" => ports.extend(transform_ports(child)?),
                "block" => block_styles.push(transform_block_style(child)?),
                "defaults" => defaults = super::defaults::transform_defaults(child)?,
                "transition" => {
                    motion.transition = Some(super::motion::transform_page_transition(child));
                }
                "notes" => {
                    motion.notes = super::motion::transform_page_notes(child);
                }
                "motion-defaults" => {
                    motion.defaults = Some(super::motion::transform_motion_defaults(child));
                }
                "hold" => {
                    motion.holds.push(super::motion::transform_step_hold(child));
                }
                "camera" => {
                    motion
                        .camera
                        .push(super::motion::transform_camera_keyframe(child));
                }
                _ => {
                    super::motion::collect_inline_node_motions(child, &mut motion.nodes);
                    children.push(transform_child(child, node, sink)?);
                }
            }
        }
    }

    Ok(Page {
        id,
        name,
        source,
        fit,
        width,
        height,
        background,
        bleed,
        margin_inner,
        margin_outer,
        margin_top,
        margin_bottom,
        baseline_grid,
        line_jumps,
        parity,
        master,
        safe_zones,
        folds,
        construction,
        ports,
        block_styles,
        defaults,
        motion,
        children,
        source_span,
    })
}

pub(super) fn transform_ports(node: &KdlNode) -> Result<Vec<PortDef>, ParseError> {
    let mut ports = Vec::new();
    if let Some(children) = node.children() {
        for child in children.nodes() {
            if child.name().value() == "port" {
                ports.push(transform_port_def(child)?);
            }
        }
    }
    Ok(ports)
}

fn transform_port_def(node: &KdlNode) -> Result<PortDef, ParseError> {
    Ok(PortDef {
        node: required_string_prop(node, "node")?.to_owned(),
        id: required_string_prop(node, "id")?.to_owned(),
        anchor: required_string_prop(node, "anchor")?.to_owned(),
        source_span: node_span(node),
    })
}

fn transform_construction(node: &KdlNode) -> Result<ConstructionBlock, ParseError> {
    let mut guides = Vec::new();
    if let Some(children) = node.children() {
        for child in children.nodes() {
            if child.name().value() == "guide" {
                guides.push(transform_construction_guide(child)?);
            }
        }
    }
    Ok(ConstructionBlock { guides })
}

fn transform_construction_guide(node: &KdlNode) -> Result<ConstructionGuideDef, ParseError> {
    let id = required_string_prop(node, "id")?.to_owned();
    let guide_type = optional_string_prop(node, "type")
        .unwrap_or("segment")
        .to_owned();

    Ok(ConstructionGuideDef {
        id,
        guide_type,
        x1: optional_dimension_prop(node, "x1"),
        y1: optional_dimension_prop(node, "y1"),
        x2: optional_dimension_prop(node, "x2"),
        y2: optional_dimension_prop(node, "y2"),
        cx: optional_dimension_prop(node, "cx"),
        cy: optional_dimension_prop(node, "cy"),
        r: optional_dimension_prop(node, "r"),
        label: optional_string_prop(node, "label").map(str::to_owned),
        source_span: node_span(node),
    })
}

/// Transform a `fold` page child into a [`Fold`].
///
/// Reads required `id`; `orientation` maps a string (`"vertical"` /
/// `"horizontal"`, defaulting to `"vertical"` for any other / absent value);
/// `position` is an optional dimension (x for vertical, y for horizontal).
fn transform_fold(node: &KdlNode) -> Result<Fold, ParseError> {
    let id = required_string_prop(node, "id")?.to_owned();

    let orientation = match optional_string_prop(node, "orientation") {
        Some("horizontal") => "horizontal".to_owned(),
        _ => "vertical".to_owned(),
    };

    let position = match node.entry("position") {
        Some(e) => Some(entry_to_dimension(e, "position")?),
        None => None,
    };

    Ok(Fold {
        id,
        orientation,
        position,
        source_span: node_span(node),
    })
}

/// Transform a `safe-zone` page child into a [`SafeZone`].
///
/// Reads required `id` and `x`/`y`/`w`/`h` dimensions; `type` maps to
/// [`SafeZoneType`] (`"exclusion"` → Exclusion, `"required"` → Required, any
/// other / absent value defaults to Exclusion); `label` is optional.
fn transform_safe_zone(node: &KdlNode) -> Result<SafeZone, ParseError> {
    let id = required_string_prop(node, "id")?.to_owned();

    let zone_type = match optional_string_prop(node, "type") {
        Some("required") => SafeZoneType::Required,
        _ => SafeZoneType::Exclusion,
    };

    let x = node
        .entry("x")
        .ok_or_else(|| {
            ParseError::at(
                node_span(node),
                ParseErrorCode::InvalidPropertyValue,
                format!("safe-zone `{id}` is missing required property `x`"),
            )
        })
        .and_then(|e| entry_to_dimension(e, "x"))?;
    let y = node
        .entry("y")
        .ok_or_else(|| {
            ParseError::at(
                node_span(node),
                ParseErrorCode::InvalidPropertyValue,
                format!("safe-zone `{id}` is missing required property `y`"),
            )
        })
        .and_then(|e| entry_to_dimension(e, "y"))?;
    let w = node
        .entry("w")
        .ok_or_else(|| {
            ParseError::at(
                node_span(node),
                ParseErrorCode::InvalidPropertyValue,
                format!("safe-zone `{id}` is missing required property `w`"),
            )
        })
        .and_then(|e| entry_to_dimension(e, "w"))?;
    let h = node
        .entry("h")
        .ok_or_else(|| {
            ParseError::at(
                node_span(node),
                ParseErrorCode::InvalidPropertyValue,
                format!("safe-zone `{id}` is missing required property `h`"),
            )
        })
        .and_then(|e| entry_to_dimension(e, "h"))?;

    let label = optional_string_prop(node, "label").map(str::to_owned);

    Ok(SafeZone {
        id,
        zone_type,
        x,
        y,
        w,
        h,
        label,
        source_span: node_span(node),
    })
}
