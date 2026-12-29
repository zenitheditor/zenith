//! Per-node compile dispatcher.

use zenith_core::{Diagnostic, Node};

use crate::ir::SceneCommand;

use super::backdrop::fill_backdrop;
use super::boxes::{Compiled, StreamId};
use super::chart::compile_chart;
use super::container::{compile_frame, compile_group, compile_instance};
use super::ctx::NodeCtx;
use super::effect::{compile_light, compile_mesh};
use super::field::resolve_field_to_text;
use super::image::compile_image;
use super::leaf::{
    ConnectorEnv, RectEllipseEnv, ShapeCompileEnv, compile_connector, compile_ellipse,
    compile_line, compile_path, compile_polygon, compile_polyline, compile_rect, compile_shape,
};
use super::line_jumps;
use super::pattern::compile_pattern;
use super::pipeline::RenderCtx;
use super::style_prop;
use super::table::{TableEmitCtx, compile_table};
use super::text::{TextCompileEnv, compile_code, compile_text, empty_md_blocks};
use super::toc::resolve_toc_to_text;

// ── Node dispatch ─────────────────────────────────────────────────────────────

/// Route a single node to the submodule that compiles its kind.
///
/// Each arm forwards the full cascade context to a `compile_*` function; the
/// emitted `SceneCommand` stream is identical to the previous inline match.
///
/// Returns the child's laid-out content height in pixels for the kinds whose
/// height comes from their content (`text`/`code`); every other kind returns
/// `0.0`. Page compile ignores this value. The auto-layout measure pass
/// (`compile::intrinsic`) compiles `text`/`code` into scratch buffers and
/// reads it as the hug height.
pub(in crate::compile) fn compile_node(
    node: &Node,
    cx: NodeCtx,
    commands: &mut Vec<SceneCommand>,
    diagnostics: &mut Vec<Diagnostic>,
    connector_strokes: &mut Vec<usize>,
    ctx: RenderCtx,
) -> f64 {
    if !cx.budget.proceed() {
        return 0.0;
    }
    // Non-printing guide nodes (`role="guide"`) are excluded from render output
    // entirely — including their subtree when the guide is a group/frame.
    if node.role() == Some("guide") {
        return 0.0;
    }
    let node_id = node.id().filter(|id| !id.is_empty());
    let motion_state = node_id
        .and_then(|id| cx.motion_states.and_then(|frame| frame.states.get(id)))
        .copied()
        .map(|mut state| {
            // A `follow` cue places the node on its path.
            if let Some(&(dx, dy, angle)) =
                node_id.and_then(|id| cx.motion_states.and_then(|frame| frame.follow.get(id)))
            {
                state.tx = dx;
                state.ty = dy;
                state.rotate_deg = angle;
            }
            state
        });
    if let Some(state) = motion_state
        && !state.visible
    {
        return 0.0;
    }

    let mut effective_ctx = ctx;
    let mut pushed_motion_xform = false;
    if let Some(state) = motion_state {
        effective_ctx.opacity *= state.opacity.clamp(0.0, 1.0);
        effective_ctx.dx += state.tx;
        effective_ctx.dy += state.ty;
        effective_ctx.motion_shift = (ctx.motion_shift.0 + state.tx, ctx.motion_shift.1 + state.ty);
    }

    let start = commands.len();
    let stream = StreamId::of(commands);
    // The rank is taken before the children compile: a parent ranks below
    // them.
    let rank = cx.boxes.map(|recorder| recorder.begin(stream, start));
    let emit_group = if cx.emit_node_groups { node_id } else { None };
    if let Some(id) = emit_group {
        let motion_key = cx
            .page_motion
            .and_then(|m| m.nodes.get(id))
            .and_then(|nm| nm.morph_key.clone());
        commands.push(SceneCommand::BeginNode {
            id: id.to_owned(),
            motion_key,
        });
    }
    if let Some(state) = motion_state
        && ((state.scale - 1.0).abs() > 1.0e-6 || state.rotate_deg.abs() > 1.0e-6)
    {
        let pivot = node_id
            .and_then(|id| cx.motion_states.and_then(|frame| frame.boxes.get(id)))
            .map(|b| {
                (
                    b.x + 0.5 * b.w + ctx.page_origin.0 + effective_ctx.motion_shift.0,
                    b.y + 0.5 * b.h + ctx.page_origin.1 + effective_ctx.motion_shift.1,
                )
            });
        let (pcx, pcy) = pivot.unwrap_or_else(|| {
            node_id
                .and_then(|id| cx.anchors.get(id))
                .map_or((effective_ctx.dx, effective_ctx.dy), |&(ax, ay)| {
                    (ax + effective_ctx.dx, ay + effective_ctx.dy)
                })
        });
        let (sin_r, cos_r) = zenith_geometry::math::sin_cos(state.rotate_deg.to_radians());
        let a = state.scale * cos_r;
        let b = state.scale * sin_r;
        let c = -state.scale * sin_r;
        let d = state.scale * cos_r;
        let e = pcx - (a * pcx + c * pcy);
        let f = pcy - (b * pcx + d * pcy);
        commands.push(SceneCommand::PushTransformMatrix { a, b, c, d, e, f });
        pushed_motion_xform = true;
    }
    let content_h = compile_kind(
        node,
        cx,
        commands,
        diagnostics,
        connector_strokes,
        effective_ctx,
    );
    if let Some(state) = motion_state
        && state.trim_end < 1.0
    {
        super::motion_reveal::reveal(commands, start, state.trim_end, state.write);
    }
    if let Some(focus) =
        node_id.and_then(|id| cx.motion_states.and_then(|frame| frame.lines.get(id)))
    {
        super::motion_reveal::dim_code_lines(commands, start, focus);
    }
    if let Some(id) = node_id
        && let Some(reveals) = cx.motion_states.and_then(|frame| frame.series.get(id))
    {
        super::motion_reveal::fade_series(commands, start, id, reveals);
    }
    if pushed_motion_xform {
        commands.push(SceneCommand::PopTransform);
    }
    if emit_group.is_some() {
        commands.push(SceneCommand::EndNode);
    }
    if let (Some(recorder), Some(rank)) = (cx.boxes, rank) {
        recorder.record(Compiled {
            node,
            cx,
            ctx: effective_ctx,
            commands,
            stream,
            start,
            content_h,
            rank,
        });
    }
    content_h
}

/// Compile `node` by kind; returns the content height as [`compile_node`].
fn compile_kind(
    node: &Node,
    cx: NodeCtx,
    commands: &mut Vec<SceneCommand>,
    diagnostics: &mut Vec<Diagnostic>,
    connector_strokes: &mut Vec<usize>,
    ctx: RenderCtx,
) -> f64 {
    let NodeCtx {
        resolved,
        style_map,
        components,
        imports,
        fonts,
        engine,
        chains,
        flows,
        anchors,
        field_ctx,
        md_blocks,
        page_block_styles,
        doc_block_styles,
        image_sizes,
        boxes,
        backdrop,
        emit_node_groups: _,
        page_motion: _,
        motion_states: _,
        budget: _,
    } = cx;

    match node {
        Node::Rect(rect) => {
            compile_rect(
                rect,
                RectEllipseEnv {
                    resolved,
                    style_map,
                    anchors,
                },
                commands,
                diagnostics,
                ctx,
            );
            0.0
        }
        Node::Ellipse(ellipse) => {
            compile_ellipse(
                ellipse,
                RectEllipseEnv {
                    resolved,
                    style_map,
                    anchors,
                },
                commands,
                diagnostics,
                ctx,
            );
            0.0
        }
        Node::Light(light) => {
            compile_light(light, resolved, commands, diagnostics, ctx);
            0.0
        }
        Node::Mesh(mesh) => {
            compile_mesh(mesh, resolved, commands, diagnostics, ctx);
            0.0
        }
        Node::Text(text) => compile_text(
            text,
            TextCompileEnv {
                resolved,
                style_map,
                fonts,
                engine,
                chains,
                footnote_markers: field_ctx.footnote_markers,
                node_boxes: field_ctx.node_boxes,
                anchors,
                md_blocks,
                page_block_styles,
                doc_block_styles,
            },
            commands,
            diagnostics,
            ctx,
        ),
        Node::Line(line) => {
            compile_line(line, resolved, style_map, commands, diagnostics, ctx);
            0.0
        }
        Node::Frame(frame) => {
            // The frame fill is the backdrop its children draw over.
            let fill = frame
                .fill
                .as_ref()
                .or_else(|| style_prop(&frame.style, style_map, "fill"));
            let opacity = frame.opacity.unwrap_or(1.0) * ctx.opacity;
            let inner = NodeCtx {
                backdrop: fill_backdrop(fill, opacity, backdrop, resolved),
                ..cx
            };
            compile_frame(frame, inner, commands, diagnostics, connector_strokes, ctx);
            0.0
        }
        Node::Group(group) => {
            compile_group(group, cx, commands, diagnostics, connector_strokes, ctx);
            0.0
        }
        Node::Instance(instance) => {
            compile_instance(instance, cx, commands, diagnostics, connector_strokes, ctx);
            0.0
        }
        Node::Field(field) => {
            // Resolve the field against this page into a concrete single-line
            // text node and compile it via the normal text path. An unresolved
            // field (absent running-head side, unknown type, unresolved
            // page-ref) yields nothing.
            if let Some(text_node) = resolve_field_to_text(field, field_ctx) {
                compile_text(
                    &text_node,
                    TextCompileEnv {
                        resolved,
                        style_map,
                        fonts,
                        engine,
                        chains,
                        footnote_markers: field_ctx.footnote_markers,
                        node_boxes: field_ctx.node_boxes,
                        anchors,
                        md_blocks: empty_md_blocks(),
                        page_block_styles: &[],
                        doc_block_styles: &[],
                    },
                    commands,
                    diagnostics,
                    ctx,
                );
            }
            0.0
        }
        Node::Toc(toc) => {
            // Resolve the toc against the full document into a multi-line
            // tab-leader text block and compile it via the normal text path.
            // A toc with no matching headings, no selector, or visible=false
            // yields nothing.
            if let Some(text_node) =
                resolve_toc_to_text(toc, field_ctx.pages, field_ctx.page_index_by_node_id)
            {
                compile_text(
                    &text_node,
                    TextCompileEnv {
                        resolved,
                        style_map,
                        fonts,
                        engine,
                        chains,
                        footnote_markers: field_ctx.footnote_markers,
                        node_boxes: field_ctx.node_boxes,
                        anchors,
                        md_blocks: empty_md_blocks(),
                        page_block_styles: &[],
                        doc_block_styles: &[],
                    },
                    commands,
                    diagnostics,
                    ctx,
                );
            }
            0.0
        }
        Node::Image(image) => {
            compile_image(
                image,
                resolved,
                style_map,
                commands,
                diagnostics,
                anchors,
                ctx,
            );
            0.0
        }
        Node::Polygon(poly) => {
            compile_polygon(poly, resolved, style_map, commands, diagnostics, ctx);
            0.0
        }
        Node::Polyline(poly) => {
            compile_polyline(poly, resolved, style_map, commands, diagnostics, ctx);
            0.0
        }
        Node::Path(path) => {
            compile_path(path, resolved, style_map, commands, diagnostics, ctx);
            0.0
        }
        Node::Code(code) => {
            compile_code(
                code,
                TextCompileEnv {
                    resolved,
                    style_map,
                    fonts,
                    engine,
                    chains,
                    footnote_markers: field_ctx.footnote_markers,
                    node_boxes: field_ctx.node_boxes,
                    anchors,
                    md_blocks: empty_md_blocks(),
                    page_block_styles: &[],
                    doc_block_styles: &[],
                },
                commands,
                diagnostics,
                ctx,
            )
            .height
        }
        Node::Table(table) => {
            compile_table(
                TableEmitCtx {
                    table,
                    resolved,
                    style_map,
                    components,
                    imports,
                    fonts,
                    engine,
                    chains,
                    flows,
                    anchors,
                    field_ctx,
                    image_sizes,
                    boxes,
                    backdrop,
                    budget: cx.budget,
                },
                commands,
                diagnostics,
                ctx,
            );
            0.0
        }
        Node::Shape(shape) => {
            compile_shape(
                shape,
                commands,
                diagnostics,
                ShapeCompileEnv {
                    resolved,
                    style_map,
                    fonts,
                    engine,
                    chains,
                    footnote_markers: field_ctx.footnote_markers,
                    node_boxes: field_ctx.node_boxes,
                    anchors,
                    ctx,
                },
            );
            0.0
        }
        Node::Connector(connector) => {
            // Record the connector's stroke (top-level OR nested) at its dispatch
            // point so the opt-in line-jump post-pass can hop it. The post-pass
            // filters by transform depth, so rotated/bracketed connectors are
            // excluded there, not here.
            let start = commands.len();
            compile_connector(
                connector,
                commands,
                diagnostics,
                ConnectorEnv {
                    resolved,
                    style_map,
                    fonts,
                    engine,
                    chains,
                    footnote_markers: field_ctx.footnote_markers,
                    node_boxes: field_ctx.node_boxes,
                    connector_outline_boxes: field_ctx.connector_outline_boxes,
                    connector_target_kinds: field_ctx.connector_target_kinds,
                    connector_closed_rings: field_ctx.connector_closed_rings,
                    connector_open_polylines: field_ctx.connector_open_polylines,
                    connector_path_geometries: field_ctx.connector_path_geometries,
                    port_map: field_ctx.port_map,
                    anchors,
                    ctx,
                },
            );
            line_jumps::record_connector_stroke(commands, start, connector_strokes);
            0.0
        }
        Node::Pattern(p) => compile_pattern(p, cx, commands, diagnostics, ctx),
        Node::Chart(c) => compile_chart(c, cx, commands, diagnostics, ctx),
        Node::Footnote(_) => {
            // Footnotes are NON-flowing page furniture: they carry no x/y/w/h
            // and are NOT rendered in the normal z-order dispatch. The page-level
            // footnote pass (`footnote::compile_footnote_zone`, run by
            // `compile_page`) collects every page-level footnote in source order,
            // auto-numbers them, and renders the bottom zone + separator. A
            // footnote reached here (e.g. nested in a container) renders nothing.
            0.0
        }
        Node::Unknown(unknown) => {
            diagnostics.push(Diagnostic::advisory(
                "scene.unsupported_node",
                format!(
                    "unknown node kind '{}' cannot be compiled; the node is skipped \
                     (forward-compatibility: this kind may be supported in a later version)",
                    unknown.kind
                ),
                unknown.source_span,
                None,
            ));
            0.0
        }
    }
}
