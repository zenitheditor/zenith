//! Transforms for container renderable nodes: frame, group, table (with its
//! cell/row/column children), and instance (with its override children).

use kdl::KdlNode;

use crate::ast::UnsupportedChild;
use crate::ast::node::{
    AggregateOp, FrameNode, GroupNode, InstanceNode, LayoutKind, Override, ProtectedRegion,
    TableAggregate, TableCell, TableColumn, TableNode, TableRow, TableVerify, TextSpan,
};
use crate::error::{ParseError, ParseErrorCode};

use super::document::transform_children;
use super::helpers::{
    collect_unknown_props, entry_to_dimension, node_span, optional_bool_prop,
    optional_dimension_prop, optional_f64_prop, optional_i64_prop, optional_property_value,
    optional_property_value_aliased, optional_string_prop, optional_string_prop_aliased,
    optional_u32_prop, required_string_prop, within_parent,
};
use super::layout::{optional_box_size, transform_layout_container, transform_layout_item};
use super::leaf::transform_span;
use super::node::transform_child;

pub(crate) const FRAME_KNOWN_PROPS: &[&str] = &[
    "id",
    "name",
    "role",
    "x",
    "y",
    "w",
    "h",
    "min-w",
    "max-w",
    "min-h",
    "max-h",
    "position",
    "margin",
    "margin-x",
    "margin-y",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "layout",
    "gap",
    "wrap-gap",
    "padding",
    "padding-x",
    "padding-y",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "justify",
    "align",
    "wrap",
    "clip",
    "fill",
    "stroke",
    "stroke-width",
    "stroke_width",
    "radius",
    "columns",
    "rows",
    "opacity",
    "visible",
    "locked",
    "rotate",
    "blend-mode",
    "blend_mode",
    "shadow",
    "filter",
    "mask",
    "blur",
    "style",
    "anchor",
    "anchor-zone",
    "anchor_zone",
    "anchor-sibling",
    "anchor_sibling",
    "anchor-edge",
    "anchor_edge",
    "anchor-gap",
    "anchor_gap",
    "anchor-parent",
    "anchor_parent",
];

pub(super) fn transform_frame(
    node: &KdlNode,
    sink: &mut Vec<UnsupportedChild>,
) -> Result<FrameNode, ParseError> {
    let id = required_string_prop(node, "id")?.to_owned();
    let unknown_props = collect_unknown_props(node, FRAME_KNOWN_PROPS);

    Ok(FrameNode {
        id,
        name: optional_string_prop(node, "name").map(str::to_owned),
        role: optional_string_prop(node, "role").map(str::to_owned),
        x: optional_property_value(node, "x"),
        y: optional_property_value(node, "y"),
        w: optional_box_size(node, "w"),
        h: optional_box_size(node, "h"),
        layout_item: transform_layout_item(node),
        layout: optional_string_prop(node, "layout").map(LayoutKind::from_attr),
        container: transform_layout_container(node),
        clip: optional_bool_prop(node, "clip"),
        fill: optional_property_value(node, "fill"),
        stroke: optional_property_value(node, "stroke"),
        stroke_width: optional_property_value_aliased(node, "stroke-width", "stroke_width"),
        radius: optional_property_value(node, "radius"),
        columns: optional_u32_prop(node, "columns"),
        rows: optional_u32_prop(node, "rows"),
        opacity: optional_f64_prop(node, "opacity"),
        visible: optional_bool_prop(node, "visible"),
        locked: optional_bool_prop(node, "locked"),
        rotate: optional_dimension_prop(node, "rotate"),
        blend_mode: optional_string_prop_aliased(node, "blend-mode", "blend_mode")
            .map(str::to_owned),
        shadow: optional_property_value(node, "shadow"),
        filter: optional_property_value(node, "filter"),
        mask: optional_property_value(node, "mask"),
        blur: optional_dimension_prop(node, "blur"),
        style: optional_string_prop(node, "style").map(str::to_owned),
        children: transform_children(node, sink)?,
        anchor: optional_string_prop(node, "anchor").map(str::to_owned),
        anchor_zone: optional_string_prop(node, "anchor-zone")
            .or_else(|| optional_string_prop(node, "anchor_zone"))
            .map(str::to_owned),
        anchor_sibling: optional_string_prop(node, "anchor-sibling")
            .or_else(|| optional_string_prop(node, "anchor_sibling"))
            .map(str::to_owned),
        anchor_edge: optional_string_prop(node, "anchor-edge")
            .or_else(|| optional_string_prop(node, "anchor_edge"))
            .map(str::to_owned),
        anchor_gap: optional_dimension_prop(node, "anchor-gap")
            .or_else(|| optional_dimension_prop(node, "anchor_gap")),
        anchor_parent: optional_bool_prop(node, "anchor-parent")
            .or_else(|| optional_bool_prop(node, "anchor_parent")),
        source_span: node_span(node),
        unknown_props,
    })
}

pub(crate) const GROUP_KNOWN_PROPS: &[&str] = &[
    "id",
    "name",
    "role",
    "x",
    "y",
    "w",
    "h",
    "min-w",
    "max-w",
    "min-h",
    "max-h",
    "position",
    "margin",
    "margin-x",
    "margin-y",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "opacity",
    "visible",
    "locked",
    "rotate",
    "blend-mode",
    "blend_mode",
    "shadow",
    "filter",
    "mask",
    "blur",
    "style",
    "semantic-role",
    "semantic_role",
    "intensity",
    "layer-priority",
    "layer_priority",
    "symmetry-count",
    "symmetry_count",
    "symmetry-cx",
    "symmetry_cx",
    "symmetry-cy",
    "symmetry_cy",
    "symmetry-start-angle",
    "symmetry_start_angle",
    "symmetry-mode",
    "symmetry_mode",
    "anchor",
    "anchor-zone",
    "anchor_zone",
    "anchor-sibling",
    "anchor_sibling",
    "anchor-edge",
    "anchor_edge",
    "anchor-gap",
    "anchor_gap",
    "anchor-parent",
    "anchor_parent",
];

pub(super) fn transform_group(
    node: &KdlNode,
    sink: &mut Vec<UnsupportedChild>,
) -> Result<GroupNode, ParseError> {
    let id = required_string_prop(node, "id")?.to_owned();

    let unknown_props = collect_unknown_props(node, GROUP_KNOWN_PROPS);

    // A group's children block may contain `protected-region` and
    // `editable-param` metadata children alongside renderable nodes. Split them
    // here, mirroring the page-level split for `safe-zone` and `fold`.
    let mut protected_regions: Vec<ProtectedRegion> = Vec::new();
    let mut editable_param_ids: Vec<String> = Vec::new();
    let mut children = Vec::new();
    if let Some(doc) = node.children() {
        for child in doc.nodes() {
            match child.name().value() {
                "protected-region" => {
                    protected_regions.push(transform_protected_region(child)?);
                }
                "editable-param" => {
                    let param_id = required_string_prop(child, "id")?.to_owned();
                    editable_param_ids.push(param_id);
                }
                "motion" => {}
                _ => children.push(transform_child(child, node, sink)?),
            }
        }
    }

    Ok(GroupNode {
        id,
        name: optional_string_prop(node, "name").map(str::to_owned),
        role: optional_string_prop(node, "role").map(str::to_owned),
        x: optional_property_value(node, "x"),
        y: optional_property_value(node, "y"),
        w: optional_box_size(node, "w"),
        h: optional_box_size(node, "h"),
        layout_item: transform_layout_item(node),
        opacity: optional_f64_prop(node, "opacity"),
        visible: optional_bool_prop(node, "visible"),
        locked: optional_bool_prop(node, "locked"),
        rotate: optional_dimension_prop(node, "rotate"),
        blend_mode: optional_string_prop_aliased(node, "blend-mode", "blend_mode")
            .map(str::to_owned),
        shadow: optional_property_value(node, "shadow"),
        filter: optional_property_value(node, "filter"),
        mask: optional_property_value(node, "mask"),
        blur: optional_dimension_prop(node, "blur"),
        style: optional_string_prop(node, "style").map(str::to_owned),
        semantic_role: optional_string_prop_aliased(node, "semantic-role", "semantic_role")
            .map(str::to_owned),
        intensity: optional_f64_prop(node, "intensity"),
        layer_priority: optional_i64_prop(node, "layer-priority")
            .or_else(|| optional_i64_prop(node, "layer_priority")),
        symmetry_count: optional_u32_prop(node, "symmetry-count")
            .or_else(|| optional_u32_prop(node, "symmetry_count")),
        symmetry_cx: optional_dimension_prop(node, "symmetry-cx")
            .or_else(|| optional_dimension_prop(node, "symmetry_cx")),
        symmetry_cy: optional_dimension_prop(node, "symmetry-cy")
            .or_else(|| optional_dimension_prop(node, "symmetry_cy")),
        symmetry_start_angle: optional_dimension_prop(node, "symmetry-start-angle")
            .or_else(|| optional_dimension_prop(node, "symmetry_start_angle")),
        symmetry_mode: optional_string_prop(node, "symmetry-mode")
            .or_else(|| optional_string_prop(node, "symmetry_mode"))
            .map(str::to_owned),
        children,
        protected_regions,
        editable_param_ids,
        anchor: optional_string_prop(node, "anchor").map(str::to_owned),
        anchor_zone: optional_string_prop(node, "anchor-zone")
            .or_else(|| optional_string_prop(node, "anchor_zone"))
            .map(str::to_owned),
        anchor_sibling: optional_string_prop(node, "anchor-sibling")
            .or_else(|| optional_string_prop(node, "anchor_sibling"))
            .map(str::to_owned),
        anchor_edge: optional_string_prop(node, "anchor-edge")
            .or_else(|| optional_string_prop(node, "anchor_edge"))
            .map(str::to_owned),
        anchor_gap: optional_dimension_prop(node, "anchor-gap")
            .or_else(|| optional_dimension_prop(node, "anchor_gap")),
        anchor_parent: optional_bool_prop(node, "anchor-parent")
            .or_else(|| optional_bool_prop(node, "anchor_parent")),
        source_span: node_span(node),
        unknown_props,
    })
}

/// Transform a `protected-region` group child into a [`ProtectedRegion`].
///
/// Reads required `id` and `x`/`y`/`w`/`h` dimensions; `label` is optional.
/// Mirrors [`transform_safe_zone`](super::page::transform_safe_zone) in page.rs.
fn transform_protected_region(node: &KdlNode) -> Result<ProtectedRegion, ParseError> {
    let id = required_string_prop(node, "id")?.to_owned();

    let x = node
        .entry("x")
        .ok_or_else(|| {
            ParseError::at(
                node_span(node),
                ParseErrorCode::InvalidPropertyValue,
                format!("protected-region `{id}` is missing required property `x`"),
            )
        })
        .and_then(|e| entry_to_dimension(e, "x"))?;
    let y = node
        .entry("y")
        .ok_or_else(|| {
            ParseError::at(
                node_span(node),
                ParseErrorCode::InvalidPropertyValue,
                format!("protected-region `{id}` is missing required property `y`"),
            )
        })
        .and_then(|e| entry_to_dimension(e, "y"))?;
    let w = node
        .entry("w")
        .ok_or_else(|| {
            ParseError::at(
                node_span(node),
                ParseErrorCode::InvalidPropertyValue,
                format!("protected-region `{id}` is missing required property `w`"),
            )
        })
        .and_then(|e| entry_to_dimension(e, "w"))?;
    let h = node
        .entry("h")
        .ok_or_else(|| {
            ParseError::at(
                node_span(node),
                ParseErrorCode::InvalidPropertyValue,
                format!("protected-region `{id}` is missing required property `h`"),
            )
        })
        .and_then(|e| entry_to_dimension(e, "h"))?;

    let label = optional_string_prop(node, "label").map(str::to_owned);

    Ok(ProtectedRegion {
        id,
        x,
        y,
        w,
        h,
        label,
        source_span: node_span(node),
    })
}

pub(crate) const CELL_KNOWN_PROPS: &[&str] = &[
    "colspan",
    "rowspan",
    "fill",
    "border",
    "border-width",
    "border_width",
    "h-align",
    "h_align",
    "v-align",
    "v_align",
];

pub(crate) const ROW_KNOWN_PROPS: &[&str] = &[
    "repeat",
    "group-by",
    "group_by",
    "group-header",
    "group_header",
    "group-footer",
    "group_footer",
];

pub(crate) const COLUMN_KNOWN_PROPS: &[&str] = &["width"];

pub(crate) const TABLE_KNOWN_PROPS: &[&str] = &[
    "id",
    "name",
    "role",
    "x",
    "y",
    "w",
    "h",
    "min-w",
    "max-w",
    "min-h",
    "max-h",
    "position",
    "margin",
    "margin-x",
    "margin-y",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "header-rows",
    "header_rows",
    "flows",
    "paginate",
    "repeat-header",
    "repeat_header",
    "footer-rows",
    "footer_rows",
    "footer-show",
    "footer_show",
    "keep-with-total",
    "keep_with_total",
    "gap",
    "cell-padding",
    "cell_padding",
    "border-collapse",
    "border_collapse",
    "fill",
    "border",
    "border-width",
    "border_width",
    "header-fill",
    "header_fill",
    "zebra-fill",
    "zebra_fill",
    "header-style",
    "header_style",
    "border-style",
    "border_style",
    "radius",
    "h-align",
    "h_align",
    "v-align",
    "v_align",
    "style",
    "opacity",
    "visible",
    "locked",
    "rotate",
    "anchor",
    "anchor-zone",
    "anchor_zone",
    "anchor-sibling",
    "anchor_sibling",
    "anchor-edge",
    "anchor_edge",
    "anchor-gap",
    "anchor_gap",
    "anchor-parent",
    "anchor_parent",
];

/// Transform a `cell` child node into a [`TableCell`].
///
/// `colspan`/`rowspan` default to 1; arbitrary child nodes parse via the same
/// [`transform_children`] used for frame/group children.
fn transform_cell(
    node: &KdlNode,
    sink: &mut Vec<UnsupportedChild>,
) -> Result<TableCell, ParseError> {
    let unknown_props = collect_unknown_props(node, CELL_KNOWN_PROPS);
    Ok(TableCell {
        colspan: optional_u32_prop(node, "colspan").unwrap_or(1),
        rowspan: optional_u32_prop(node, "rowspan").unwrap_or(1),
        children: transform_children(node, sink)?,
        fill: optional_property_value(node, "fill"),
        border: optional_property_value(node, "border"),
        border_width: optional_property_value_aliased(node, "border-width", "border_width"),
        h_align: optional_string_prop_aliased(node, "h-align", "h_align").map(str::to_owned),
        v_align: optional_string_prop_aliased(node, "v-align", "v_align").map(str::to_owned),
        source_span: node_span(node),
        unknown_props,
    })
}

/// Transform a `row` child node into a [`TableRow`] by collecting its `cell`
/// children in source order.
fn transform_row(node: &KdlNode, sink: &mut Vec<UnsupportedChild>) -> Result<TableRow, ParseError> {
    let mut cells: Vec<TableCell> = Vec::new();
    if let Some(children) = node.children() {
        for child in children.nodes() {
            if child.name().value() == "cell" {
                cells.push(transform_cell(child, sink).map_err(|e| within_parent(e, node))?);
            }
        }
    }
    let unknown_props = collect_unknown_props(node, ROW_KNOWN_PROPS);
    Ok(TableRow {
        repeat: optional_string_prop(node, "repeat").map(str::to_owned),
        group_by: optional_string_prop_aliased(node, "group-by", "group_by").map(str::to_owned),
        group_header: optional_string_prop_aliased(node, "group-header", "group_header")
            .map(str::to_owned),
        group_footer: optional_string_prop_aliased(node, "group-footer", "group_footer")
            .map(str::to_owned),
        repeat_source: None,
        group_source: None,
        cells,
        source_span: node_span(node),
        unknown_props,
    })
}

pub(super) fn transform_table(
    node: &KdlNode,
    sink: &mut Vec<UnsupportedChild>,
) -> Result<TableNode, ParseError> {
    let id = required_string_prop(node, "id")?.to_owned();

    // Collect `column` and `row` children in source order.
    let mut columns: Vec<TableColumn> = Vec::new();
    let mut rows: Vec<TableRow> = Vec::new();
    let mut aggregates: Vec<TableAggregate> = Vec::new();
    let mut verifies: Vec<TableVerify> = Vec::new();
    if let Some(children) = node.children() {
        for child in children.nodes() {
            match child.name().value() {
                "column" => columns.push(TableColumn {
                    width: optional_dimension_prop(child, "width"),
                    source_span: node_span(child),
                    unknown_props: collect_unknown_props(child, COLUMN_KNOWN_PROPS),
                }),
                "row" => rows.push(transform_row(child, sink).map_err(|e| within_parent(e, node))?),
                "aggregate" => {
                    let agg_id = required_string_prop(child, "id")?.to_owned();
                    let op_str = required_string_prop(child, "op")?;
                    let op = AggregateOp::parse(op_str).ok_or_else(|| {
                        ParseError::at(
                            node_span(child),
                            ParseErrorCode::InvalidPropertyValue,
                            format!(
                                "aggregate '{agg_id}': unknown op {op_str:?} (allowed: sum, count, first, last, min, max)"
                            ),
                        )
                    })?;
                    let field = optional_string_prop(child, "field").map(str::to_owned);
                    aggregates.push(TableAggregate {
                        id: agg_id,
                        op,
                        field,
                        source_span: node_span(child),
                    });
                }
                "verify" => {
                    let aggregate = required_string_prop(child, "aggregate")?.to_owned();
                    let expected = required_string_prop(child, "expected")?.to_owned();
                    verifies.push(TableVerify {
                        aggregate,
                        expected,
                        source_span: node_span(child),
                    });
                }
                _ => {}
            }
        }
    }

    let unknown_props = collect_unknown_props(node, TABLE_KNOWN_PROPS);

    Ok(TableNode {
        id,
        name: optional_string_prop(node, "name").map(str::to_owned),
        role: optional_string_prop(node, "role").map(str::to_owned),
        x: optional_property_value(node, "x"),
        y: optional_property_value(node, "y"),
        w: optional_box_size(node, "w"),
        h: optional_box_size(node, "h"),
        layout_item: transform_layout_item(node),
        columns,
        rows,
        aggregates,
        verifies,
        header_rows: optional_u32_prop(node, "header-rows")
            .or_else(|| optional_u32_prop(node, "header_rows")),
        flows: optional_string_prop(node, "flows").map(str::to_owned),
        paginate: optional_bool_prop(node, "paginate"),
        repeat_header: optional_bool_prop(node, "repeat-header")
            .or_else(|| optional_bool_prop(node, "repeat_header")),
        footer_rows: optional_u32_prop(node, "footer-rows")
            .or_else(|| optional_u32_prop(node, "footer_rows")),
        footer_show: optional_string_prop_aliased(node, "footer-show", "footer_show")
            .map(str::to_owned),
        keep_with_total: optional_u32_prop(node, "keep-with-total")
            .or_else(|| optional_u32_prop(node, "keep_with_total")),
        gap: optional_property_value(node, "gap"),
        cell_padding: optional_property_value_aliased(node, "cell-padding", "cell_padding"),
        border_collapse: optional_string_prop_aliased(node, "border-collapse", "border_collapse")
            .map(str::to_owned),
        fill: optional_property_value(node, "fill"),
        border: optional_property_value(node, "border"),
        border_width: optional_property_value_aliased(node, "border-width", "border_width"),
        header_fill: optional_property_value_aliased(node, "header-fill", "header_fill"),
        zebra_fill: optional_property_value_aliased(node, "zebra-fill", "zebra_fill"),
        header_style: optional_string_prop_aliased(node, "header-style", "header_style")
            .map(str::to_owned),
        border_style: optional_string_prop_aliased(node, "border-style", "border_style")
            .map(str::to_owned),
        radius: optional_property_value(node, "radius"),
        h_align: optional_string_prop_aliased(node, "h-align", "h_align").map(str::to_owned),
        v_align: optional_string_prop_aliased(node, "v-align", "v_align").map(str::to_owned),
        style: optional_string_prop(node, "style").map(str::to_owned),
        opacity: optional_f64_prop(node, "opacity"),
        visible: optional_bool_prop(node, "visible"),
        locked: optional_bool_prop(node, "locked"),
        rotate: optional_dimension_prop(node, "rotate"),
        anchor: optional_string_prop(node, "anchor").map(str::to_owned),
        anchor_zone: optional_string_prop(node, "anchor-zone")
            .or_else(|| optional_string_prop(node, "anchor_zone"))
            .map(str::to_owned),
        anchor_sibling: optional_string_prop(node, "anchor-sibling")
            .or_else(|| optional_string_prop(node, "anchor_sibling"))
            .map(str::to_owned),
        anchor_edge: optional_string_prop(node, "anchor-edge")
            .or_else(|| optional_string_prop(node, "anchor_edge"))
            .map(str::to_owned),
        anchor_gap: optional_dimension_prop(node, "anchor-gap")
            .or_else(|| optional_dimension_prop(node, "anchor_gap")),
        anchor_parent: optional_bool_prop(node, "anchor-parent")
            .or_else(|| optional_bool_prop(node, "anchor_parent")),
        source_span: node_span(node),
        unknown_props,
    })
}

pub(crate) const INSTANCE_KNOWN_PROPS: &[&str] = &[
    "id",
    "name",
    "role",
    "component",
    "source",
    "x",
    "y",
    "w",
    "h",
    "min-w",
    "max-w",
    "min-h",
    "max-h",
    "position",
    "margin",
    "margin-x",
    "margin-y",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "fit",
    "opacity",
    "visible",
    "locked",
];

/// Transform an `instance` node into an [`InstanceNode`].
///
/// Reads required `id`; optional local `component` or external `source`;
/// optional `x`/`y` origin dimensions, external `w`/`h`/`fit` (`w`/`h` also
/// take the `hug` / `fill` keywords), the layout item attributes, `opacity`/
/// `visible`/`locked`; and collects `override` child nodes into [`Override`]s.
/// Non-`override` children are reported as `block.unknown_child` Errors.
pub(super) fn transform_instance(node: &KdlNode) -> Result<InstanceNode, ParseError> {
    let id = required_string_prop(node, "id")?.to_owned();

    let mut overrides: Vec<Override> = Vec::new();
    if let Some(children) = node.children() {
        for child in children.nodes() {
            if child.name().value() == "override" {
                overrides.push(transform_override(child)?);
            }
        }
    }

    let unknown_props = collect_unknown_props(node, INSTANCE_KNOWN_PROPS);
    let layout_item = transform_layout_item(node);
    // A size keyword (`w="hug"`) lives on the layout item, not on `w`.
    let w = match layout_item.w_keyword {
        Some(_) => None,
        None => optional_dimension_prop(node, "w"),
    };
    let h = match layout_item.h_keyword {
        Some(_) => None,
        None => optional_dimension_prop(node, "h"),
    };

    Ok(InstanceNode {
        id,
        name: optional_string_prop(node, "name").map(str::to_owned),
        role: optional_string_prop(node, "role").map(str::to_owned),
        component: optional_string_prop(node, "component").map(str::to_owned),
        source: optional_string_prop(node, "source").map(str::to_owned),
        x: optional_dimension_prop(node, "x"),
        y: optional_dimension_prop(node, "y"),
        w,
        h,
        layout_item,
        fit: optional_string_prop(node, "fit").map(str::to_owned),
        opacity: optional_f64_prop(node, "opacity"),
        visible: optional_bool_prop(node, "visible"),
        locked: optional_bool_prop(node, "locked"),
        overrides,
        source_span: node_span(node),
        unknown_props,
    })
}

/// Transform an `override ref="..." { … }` instance child into an [`Override`].
///
/// `ref` (required) names a component-LOCAL descendant id. Supported v0 override
/// payload: `span` children (→ `spans`), `fill`, `svg-*`, and `visible` props.
fn transform_override(node: &KdlNode) -> Result<Override, ParseError> {
    let ref_id = required_string_prop(node, "ref")?.to_owned();

    // Collect `span` children; only set `spans` when at least one is present so
    // an override that does not touch text leaves the target's spans untouched.
    let mut span_list: Vec<TextSpan> = Vec::new();
    if let Some(children) = node.children() {
        for child in children.nodes() {
            if child.name().value() == "span" {
                span_list.push(transform_span(child)?);
            }
        }
    }
    let spans = if span_list.is_empty() {
        None
    } else {
        Some(span_list)
    };

    Ok(Override {
        ref_id,
        spans,
        fill: optional_property_value(node, "fill"),
        stroke: optional_property_value(node, "stroke"),
        stroke_width: optional_property_value_aliased(node, "stroke-width", "stroke_width"),
        svg_stroke: optional_property_value_aliased(node, "svg-stroke", "svg_stroke"),
        svg_fill: optional_property_value_aliased(node, "svg-fill", "svg_fill"),
        svg_stroke_width: optional_property_value_aliased(
            node,
            "svg-stroke-width",
            "svg_stroke_width",
        ),
        visible: optional_bool_prop(node, "visible"),
        source_span: node_span(node),
    })
}
