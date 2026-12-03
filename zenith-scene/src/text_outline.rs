//! Materialize compiled text glyph runs into editable compound path nodes.
//!
//! This module operates on [`SceneCommand::DrawGlyphRun`] instead of authored
//! text nodes so callers reuse the same shaping, fallback, feature, and layout
//! decisions that scene compilation already made.

use std::collections::BTreeMap;

use zenith_core::{Dimension, FontProvider, PathNode, PropertyValue, Unit};
use zenith_geometry::{
    CompoundPathGeometry, PathAnchor as GeomPathAnchor, PathGeometry, Point2,
    compound_path_arc_length,
};
use zenith_layout::{
    GlyphOutline, GlyphOutlineSegment, GlyphRunOutlineRequest, LayoutError, PositionedGlyph,
    ZenithGlyphRun, glyph_outline_path_subpaths, glyph_run_outline,
};

use crate::ir::{Color, SceneCommand, SceneGlyph};

/// One outlined glyph extracted from a single [`SceneCommand::DrawGlyphRun`].
///
/// Non-outline glyphs (such as bitmap or color emoji) retain `geometry: None`
/// so motion planners can gracefully fall back to cross-fade + FLIP transform.
#[derive(Debug, Clone, PartialEq)]
pub struct OutlinedSceneGlyph {
    pub source_node_id: Option<String>,
    pub run_index: usize,
    pub glyph_index: usize,
    pub font_id: String,
    pub font_size: f32,
    pub glyph_id: u16,
    pub text: String,
    pub origin: Point2,
    pub color: Color,
    pub stroke_color: Option<Color>,
    pub stroke_width: Option<f64>,
    pub geometry: Option<CompoundPathGeometry>,
    pub arc_length: f64,
}

/// Extract per-glyph outlines for a single `source_node_id` on one compiled
/// page, preserving BiDi visual glyph order and cluster boundaries without
/// recompiling the document.
pub fn outline_glyphs_for_node(
    source_node_id: &str,
    commands: &[SceneCommand],
    fonts: &dyn FontProvider,
) -> Result<Vec<OutlinedSceneGlyph>, LayoutError> {
    let mut out = Vec::new();
    let mut run_index = 0_usize;

    for command in commands {
        let SceneCommand::DrawGlyphRun {
            x,
            y,
            font_id,
            font_size,
            color,
            stroke_color,
            stroke_width,
            glyphs,
            source_node_id: cmd_source,
            ..
        } = command
        else {
            continue;
        };

        let cur_run_index = run_index;
        run_index += 1;
        if cmd_source.as_deref() != Some(source_node_id) {
            continue;
        }

        let origin = Point2::new(*x, *y)
            .map_err(|_| LayoutError::new("glyph run outline requires finite origin"))?;
        let run = scene_glyph_run(font_id, *font_size, glyphs);
        let outlined = glyph_run_outline(GlyphRunOutlineRequest { run: &run, origin }, fonts)?;

        let mut by_index: BTreeMap<usize, CompoundPathGeometry> = BTreeMap::new();
        if let Some(run_outline) = outlined {
            for og in run_outline.glyphs {
                if let Some(geom) = glyph_outline_to_compound_geometry(&og.outline) {
                    by_index.insert(og.glyph_index, geom);
                }
            }
        }

        for (glyph_index, g) in glyphs.iter().enumerate() {
            let g_origin = Point2::new(*x + f64::from(g.dx), *y + f64::from(g.dy))
                .map_err(|_| LayoutError::new("glyph outline requires finite glyph origin"))?;
            let geometry = by_index.remove(&glyph_index);
            let arc_length = geometry
                .as_ref()
                .and_then(|geom| compound_path_arc_length(geom).ok())
                .unwrap_or(0.0);
            out.push(OutlinedSceneGlyph {
                source_node_id: cmd_source.clone(),
                run_index: cur_run_index,
                glyph_index,
                font_id: font_id.clone(),
                font_size: *font_size,
                glyph_id: g.glyph_id,
                text: g.text.clone(),
                origin: g_origin,
                color: *color,
                stroke_color: *stroke_color,
                stroke_width: *stroke_width,
                geometry,
                arc_length,
            });
        }
    }

    Ok(out)
}

fn glyph_outline_to_compound_geometry(outline: &GlyphOutline) -> Option<CompoundPathGeometry> {
    let mut contours: Vec<PathGeometry> = Vec::new();
    let mut current: Vec<GeomPathAnchor> = Vec::new();

    let flush =
        |contours: &mut Vec<PathGeometry>, anchors: &mut Vec<GeomPathAnchor>, closed: bool| {
            if anchors.len() >= 2 {
                if closed
                    && anchors.len() >= 3
                    && let (Some(first), Some(last)) =
                        (anchors.first().copied(), anchors.last().copied())
                    && (first.point.x - last.point.x).abs() <= 1.0e-6
                    && (first.point.y - last.point.y).abs() <= 1.0e-6
                {
                    let in_h = last.in_handle;
                    anchors.pop();
                    if let Some(f) = anchors.first_mut()
                        && f.in_handle.is_none()
                    {
                        f.in_handle = in_h;
                    }
                }
                if let Ok(pg) = PathGeometry::new(std::mem::take(anchors), closed) {
                    contours.push(pg);
                }
            } else {
                anchors.clear();
            }
        };

    for seg in &outline.segments {
        match *seg {
            GlyphOutlineSegment::MoveTo(pt) => {
                flush(&mut contours, &mut current, false);
                if let Ok(a) = GeomPathAnchor::new(pt, None, None) {
                    current.push(a);
                }
            }
            GlyphOutlineSegment::LineTo(pt) => {
                if let Ok(a) = GeomPathAnchor::new(pt, None, None) {
                    current.push(a);
                }
            }
            GlyphOutlineSegment::CubicTo { ctrl1, ctrl2, to } => {
                if let Some(prev) = current.last_mut() {
                    prev.out_handle = Some(ctrl1);
                }
                if let Ok(a) = GeomPathAnchor::new(to, Some(ctrl2), None) {
                    current.push(a);
                }
            }
            GlyphOutlineSegment::Close => {
                flush(&mut contours, &mut current, true);
            }
        }
    }
    flush(&mut contours, &mut current, false);

    if contours.is_empty() {
        None
    } else {
        Some(CompoundPathGeometry::new(contours))
    }
}

/// Convert every glyph-run command in `commands` into one compound [`PathNode`]
/// per run.
///
/// `id_prefix` is combined with a zero-based glyph-run index. Non-text commands
/// and runs whose glyphs have no outline are skipped. The returned nodes carry
/// resolved literal paint values, no source span, and ordered `subpath`
/// contours, making them suitable for later transaction-layer insertion policy.
pub fn outline_glyph_run_commands(
    id_prefix: &str,
    commands: &[SceneCommand],
    fonts: &dyn FontProvider,
) -> Result<Vec<PathNode>, LayoutError> {
    outline_matching_glyph_run_commands(id_prefix, commands, fonts, |_| true)
}

/// Convert glyph-run commands attributed to `source_node_id` into compound
/// [`PathNode`] values.
///
/// This is the intended boundary for callers that want editable outlines for a
/// specific authored `text`/`code` node after scene compilation has resolved
/// shaping, wrapping, fallback, OpenType features, and glyph positioning.
///
/// Glyph-run ids preserve their original encounter order, so filtered-out runs
/// leave gaps instead of being renumbered.
pub fn outline_source_glyph_run_commands(
    source_node_id: &str,
    id_prefix: &str,
    commands: &[SceneCommand],
    fonts: &dyn FontProvider,
) -> Result<Vec<PathNode>, LayoutError> {
    outline_matching_glyph_run_commands(id_prefix, commands, fonts, |source| {
        source.as_deref() == Some(source_node_id)
    })
}

fn outline_matching_glyph_run_commands(
    id_prefix: &str,
    commands: &[SceneCommand],
    fonts: &dyn FontProvider,
    mut include: impl FnMut(&Option<String>) -> bool,
) -> Result<Vec<PathNode>, LayoutError> {
    let mut nodes = Vec::new();
    let mut glyph_run_index = 0usize;

    for command in commands {
        if let SceneCommand::DrawGlyphRun { source_node_id, .. } = command {
            if include(source_node_id) {
                let id = format!("{id_prefix}-{glyph_run_index}");
                if let Some(node) = outline_glyph_run_command(id, command, fonts)? {
                    nodes.push(node);
                }
            }
            glyph_run_index += 1;
        }
    }

    Ok(nodes)
}

/// Convert one [`SceneCommand::DrawGlyphRun`] into a compound [`PathNode`].
///
/// Returns `Ok(None)` for non-glyph-run commands and for glyph runs that do not
/// produce any outline contours, such as whitespace-only runs.
pub fn outline_glyph_run_command(
    id: impl Into<String>,
    command: &SceneCommand,
    fonts: &dyn FontProvider,
) -> Result<Option<PathNode>, LayoutError> {
    let SceneCommand::DrawGlyphRun {
        x,
        y,
        font_id,
        font_size,
        color,
        stroke_color,
        stroke_width,
        glyphs,
        ..
    } = command
    else {
        return Ok(None);
    };

    let origin = Point2::new(*x, *y)
        .map_err(|_| LayoutError::new("glyph run outline command requires finite origin"))?;
    let run = scene_glyph_run(font_id, *font_size, glyphs);
    let Some(outline) = glyph_run_outline(GlyphRunOutlineRequest { run: &run, origin }, fonts)?
    else {
        return Ok(None);
    };

    let mut subpaths = Vec::new();
    for glyph in &outline.glyphs {
        subpaths.extend(glyph_outline_path_subpaths(&glyph.outline)?);
    }
    if subpaths.is_empty() {
        return Ok(None);
    }

    let visible_stroke = (*stroke_color)
        .zip(*stroke_width)
        .filter(|(_, width)| width.is_finite() && *width > 0.0);
    let stroke = visible_stroke.map(|(value, _)| PropertyValue::Literal(color_literal(value)));
    let stroke_width = visible_stroke.map(|(_, value)| {
        PropertyValue::Dimension(Dimension {
            value,
            unit: Unit::Px,
        })
    });

    Ok(Some(PathNode {
        id: id.into(),
        name: None,
        role: None,
        closed: None,
        fill: Some(PropertyValue::Literal(color_literal(*color))),
        stroke,
        stroke_width,
        stroke_alignment: None,
        stroke_linejoin: None,
        stroke_linecap: None,
        stroke_miter_limit: None,
        fill_rule: None,
        opacity: None,
        visible: None,
        locked: None,
        rotate: None,
        style: None,
        anchors: Vec::new(),
        subpaths,
        source_span: None,
        unknown_props: BTreeMap::new(),
    }))
}

fn scene_glyph_run(font_id: &str, font_size: f32, glyphs: &[SceneGlyph]) -> ZenithGlyphRun {
    ZenithGlyphRun {
        font_id: font_id.to_owned(),
        font_size,
        ascent: 0.0,
        descent: 0.0,
        line_height: 0.0,
        advance_width: 0.0,
        glyphs: glyphs
            .iter()
            .map(|glyph| PositionedGlyph {
                glyph_id: glyph.glyph_id,
                x: glyph.dx,
                y: glyph.dy,
                text: glyph.text.clone(),
            })
            .collect(),
    }
}

fn color_literal(color: Color) -> String {
    if let Some([c, m, y, k]) = color.cmyk {
        return format!("cmyk({c},{m},{y},{k})");
    }
    if color.a == 255 {
        format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
    } else {
        format!(
            "#{:02x}{:02x}{:02x}{:02x}",
            color.r, color.g, color.b, color.a
        )
    }
}

/// Compile every page of `doc` and collect outline paths for `source_node_id`.
///
/// Returns path nodes (unpainted — callers apply source fill/stroke) plus any
/// compile diagnostics. Outline conversion errors map to a single
/// `scene.text_outline_failed` error and an empty path list.
///
/// Callers that only want outlines for an eligible text/code node should
/// validate the source **before** calling this (see
/// `zenith_tx::check_text_outline_source`) so wrong-kind targets do not pay
/// multi-page compile cost.
pub fn collect_text_outline_paths(
    doc: &zenith_core::Document,
    fonts: &dyn FontProvider,
    source_node_id: &str,
    id_prefix: &str,
) -> (Vec<PathNode>, Vec<zenith_core::Diagnostic>) {
    use crate::compile::compile_page;
    use zenith_core::Diagnostic;

    /// Keep in sync with `zenith_tx::SCENE_TEXT_OUTLINE_FAILED`.
    const SCENE_TEXT_OUTLINE_FAILED: &str = "scene.text_outline_failed";

    let mut paths = Vec::new();
    let mut diagnostics = Vec::new();
    for page_index in 0..doc.body.pages.len() {
        let result = compile_page(doc, fonts, page_index, None);
        diagnostics.extend(result.diagnostics);
        match outline_source_glyph_run_commands(
            source_node_id,
            id_prefix,
            &result.scene.commands,
            fonts,
        ) {
            Ok(mut page_paths) => paths.append(&mut page_paths),
            Err(error) => {
                diagnostics.push(Diagnostic::error(
                    SCENE_TEXT_OUTLINE_FAILED,
                    format!(
                        "text outline materialization for node '{source_node_id}' failed: {}",
                        error.message
                    ),
                    None,
                    Some(source_node_id.to_owned()),
                ));
                return (Vec::new(), diagnostics);
            }
        }
    }
    (paths, diagnostics)
}

#[cfg(test)]
mod tests {
    use zenith_core::{FontStyle, default_provider};
    use zenith_layout::{
        FontFaceStore, RustybuzzEngine, ShapeRequest, TextDirection, TextLayoutEngine,
    };

    use super::*;

    #[test]
    fn materializes_glyph_run_as_compound_path_node() {
        let provider = default_provider();
        let run = shape_sample_run(&provider, "A");
        let command = command_from_run(run, Color::srgb(17, 34, 51, 255), None, None);

        let node = outline_glyph_run_command("outlined-a", &command, &provider)
            .expect("outline command should not fail")
            .expect("A should have an outline");

        assert_eq!(node.id, "outlined-a");
        assert_eq!(
            node.fill,
            Some(PropertyValue::Literal("#112233".to_owned()))
        );
        assert_eq!(node.stroke, None);
        assert_eq!(node.stroke_width, None);
        assert!(node.anchors.is_empty());
        assert!(!node.subpaths.is_empty());
        assert!(node.source_span.is_none());
    }

    #[test]
    fn preserves_resolved_stroke_paint_and_width() {
        let provider = default_provider();
        let run = shape_sample_run(&provider, "B");
        let command = command_from_run(
            run,
            Color::srgb(1, 2, 3, 128),
            Some(Color::srgb(200, 201, 202, 255)),
            Some(2.5),
        );

        let node = outline_glyph_run_command("outlined-b", &command, &provider)
            .expect("outline command should not fail")
            .expect("B should have an outline");

        assert_eq!(
            node.fill,
            Some(PropertyValue::Literal("#01020380".to_owned()))
        );
        assert_eq!(
            node.stroke,
            Some(PropertyValue::Literal("#c8c9ca".to_owned()))
        );
        assert_eq!(
            node.stroke_width,
            Some(PropertyValue::Dimension(Dimension {
                value: 2.5,
                unit: Unit::Px,
            }))
        );
    }

    #[test]
    fn ignores_non_visible_stroke_data() {
        let provider = default_provider();
        let run = shape_sample_run(&provider, "C");

        let stroke_only = command_from_run(
            run.clone(),
            Color::srgb(4, 5, 6, 255),
            Some(Color::srgb(7, 8, 9, 255)),
            None,
        );
        let width_only = command_from_run(run, Color::srgb(4, 5, 6, 255), None, Some(3.0));

        let stroke_node = outline_glyph_run_command("stroke-only", &stroke_only, &provider)
            .expect("outline command should not fail")
            .expect("C should have an outline");
        let width_node = outline_glyph_run_command("width-only", &width_only, &provider)
            .expect("outline command should not fail")
            .expect("C should have an outline");

        assert_eq!(stroke_node.stroke, None);
        assert_eq!(stroke_node.stroke_width, None);
        assert_eq!(width_node.stroke, None);
        assert_eq!(width_node.stroke_width, None);
    }

    #[test]
    fn whitespace_run_returns_none() {
        let provider = default_provider();
        let run = shape_sample_run(&provider, " ");
        let command = command_from_run(run, Color::srgb(0, 0, 0, 255), None, None);

        let node = outline_glyph_run_command("space", &command, &provider)
            .expect("outline command should not fail");

        assert!(node.is_none());
    }

    #[test]
    fn preserves_cmyk_color_literals() {
        let provider = default_provider();
        let run = shape_sample_run(&provider, "C");
        let command = command_from_run(
            run,
            Color::cmyk(59.0, 85.0, 0.0, 7.0, 97, 36, 237),
            None,
            None,
        );

        let node = outline_glyph_run_command("outlined-c", &command, &provider)
            .expect("outline command should not fail")
            .expect("C should have an outline");

        assert_eq!(
            node.fill,
            Some(PropertyValue::Literal("cmyk(59,85,0,7)".to_owned()))
        );
    }

    #[test]
    fn outlines_only_commands_for_requested_source_node() {
        let provider = default_provider();
        let mut first = command_from_run(
            shape_sample_run(&provider, "A"),
            Color::srgb(0, 0, 0, 255),
            None,
            None,
        );
        let mut second = command_from_run(
            shape_sample_run(&provider, "B"),
            Color::srgb(0, 0, 0, 255),
            None,
            None,
        );
        set_source_node_id(&mut first, "label.one");
        set_source_node_id(&mut second, "label.two");

        let nodes =
            outline_source_glyph_run_commands("label.two", "outlined", &[first, second], &provider)
                .expect("outline filtering should not fail");

        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].id, "outlined-1");
    }

    fn shape_sample_run(provider: &dyn FontProvider, text: &str) -> ZenithGlyphRun {
        let store = FontFaceStore::new(provider);
        let engine = RustybuzzEngine::new(&store);
        let families = [String::from("Noto Sans")];
        engine
            .shape(
                &ShapeRequest {
                    text,
                    families: &families,
                    weight: 400,
                    style: FontStyle::Normal,
                    font_size: 32.0,
                    direction: TextDirection::Ltr,
                    features: &[],
                    kerning_pairs: &[],
                    letter_spacing_px: 0.0,
                },
                provider,
            )
            .expect("sample text should shape")
    }

    fn command_from_run(
        run: ZenithGlyphRun,
        color: Color,
        stroke_color: Option<Color>,
        stroke_width: Option<f64>,
    ) -> SceneCommand {
        SceneCommand::DrawGlyphRun {
            x: 10.0,
            y: 40.0,
            font_id: run.font_id,
            font_size: run.font_size,
            color,
            stroke_color,
            stroke_width,
            link: None,
            selectable: true,
            source_node_id: None,
            glyphs: run
                .glyphs
                .into_iter()
                .map(|glyph| SceneGlyph {
                    glyph_id: glyph.glyph_id,
                    dx: glyph.x,
                    dy: glyph.y,
                    text: glyph.text,
                })
                .collect(),
        }
    }

    fn set_source_node_id(command: &mut SceneCommand, id: &str) {
        if let SceneCommand::DrawGlyphRun { source_node_id, .. } = command {
            *source_node_id = Some(id.to_owned());
        }
    }
}
