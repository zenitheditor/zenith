//! Drawing-command dispatch and shared draw context.
//!
//! [`draw_command`] routes each *drawing* [`SceneCommand`] to its handler in
//! the [`draw`](super::draw) submodules. Structural / capture commands
//! (clip, transform, layer, and the blur/shadow/filter/mask brackets) are
//! handled by the render loop in [`backend`](super::backend) and reach this
//! dispatcher only as already-consumed markers — they are matched explicitly
//! (no wildcard over [`SceneCommand`]) and no-op here.

use tiny_skia::{LineCap, LineJoin, Mask, StrokeDash, Transform};
use zenith_core::{AssetProvider, FontProvider};
use zenith_scene::{LineCap as IrLineCap, LineJoin as IrLineJoin, SceneCommand};

use super::clip::{draw_clip_mask, intersect_masks};
use super::draw;
use super::surface::Surface;

/// Read-only per-command draw context shared by every handler.
///
/// `current_ts` is the active affine transform; `effective_clip` is the top of
/// the clip stack (already intersected with all enclosing clips); `surface` is
/// the device window every target pixmap covers; `device_scale` is the root
/// output scale. Transforms and clips are in full-page device space. A `Copy` bundle so handlers take few arguments without re-deriving
/// any of these per arm.
#[derive(Clone, Copy)]
pub(in crate::tiny_skia) struct DrawCtx<'a> {
    pub(in crate::tiny_skia) current_ts: Transform,
    pub(in crate::tiny_skia) effective_clip: (f64, f64, f64, f64),
    pub(in crate::tiny_skia) surface: Surface,
    /// Root output scale of this render (`1.0` = page pixels). Handlers that
    /// rasterize an intermediate (SVG assets) size it by this factor so the
    /// intermediate stays near 1:1 with device pixels.
    pub(in crate::tiny_skia) device_scale: f64,
    /// Coverage of the active non-axis-aligned clips (see [`super::clip`]);
    /// `None` while every active clip is axis-aligned.
    pub(in crate::tiny_skia) clip_shape: Option<&'a Mask>,
    /// Fill gradients with an ordered dither (frame and video export).
    pub(in crate::tiny_skia) dither_gradients: bool,
}

impl DrawCtx<'_> {
    /// The draw mask for the active clip: the rect clip, intersected with the
    /// rotated clip shape when one is active. `None` skips the draw;
    /// `Some(None)` draws unmasked.
    pub(in crate::tiny_skia) fn clip_mask(&self) -> Option<Option<Mask>> {
        draw_clip_mask(self.effective_clip, self.surface, self.clip_shape)
    }

    /// Restrict a draw-specific `mask` to the rotated clip shape, if any.
    pub(in crate::tiny_skia) fn restrict(&self, mut mask: Mask) -> Mask {
        if let Some(shape) = self.clip_shape {
            intersect_masks(&mut mask, shape);
        }
        mask
    }
}

/// Dispatch one drawing command to its handler.
///
/// Exhaustive over [`SceneCommand`]: every drawing variant routes to a
/// [`draw`] handler; `DrawSvgAsset` is a documented v0 no-op here (the
/// compiler pre-resolves SVG assets to `DrawImage`); and the structural /
/// capture variants are consumed by the render loop before dispatch, so they
/// no-op (matched explicitly, never via a wildcard).
pub(in crate::tiny_skia) fn draw_command(
    target: &mut tiny_skia::Pixmap,
    ctx: DrawCtx<'_>,
    cmd: &SceneCommand,
    fonts: &dyn FontProvider,
    assets: &dyn AssetProvider,
    svg_fontdb: &mut Option<resvg::usvg::fontdb::Database>,
) {
    match cmd {
        SceneCommand::FillRect { .. } => draw::shapes::fill_rect(target, ctx, cmd),
        SceneCommand::FillEllipse { .. } => draw::shapes::fill_ellipse(target, ctx, cmd),
        SceneCommand::StrokeEllipse { .. } => draw::shapes::stroke_ellipse(target, ctx, cmd),
        SceneCommand::StrokeLine { .. } => draw::shapes::stroke_line(target, ctx, cmd),
        SceneCommand::FillPolygon { .. } => draw::shapes::fill_polygon(target, ctx, cmd),
        SceneCommand::StrokePolyline { .. } => draw::shapes::stroke_polyline(target, ctx, cmd),
        SceneCommand::FillPath { .. } => draw::shapes::fill_path(target, ctx, cmd),
        SceneCommand::StrokePath { .. } => draw::shapes::stroke_path(target, ctx, cmd),
        SceneCommand::StrokeRect { .. } => draw::shapes::stroke_rect(target, ctx, cmd),
        SceneCommand::FillRoundedRect { .. } => draw::shapes::fill_rounded_rect(target, ctx, cmd),
        SceneCommand::StrokeRoundedRect { .. } => {
            draw::shapes::stroke_rounded_rect(target, ctx, cmd)
        }
        SceneCommand::DrawGlyphRun { .. } => draw::text::draw_glyph_run(target, ctx, cmd, fonts),
        SceneCommand::DrawImage { .. } => {
            draw::image::draw_image(target, ctx, cmd, assets, fonts, svg_fontdb)
        }

        // SVG assets are pre-resolved to a raster (DrawImage) by the compiler;
        // the raster scene IR never emits this variant. Matched explicitly (no
        // wildcard) and a no-op — the documented v0 limitation, byte-identical
        // to the prior `_ => {}` fall-through that also dropped it.
        SceneCommand::DrawSvgAsset { .. } => {}

        // Structural / capture commands are handled by the render loop before
        // this dispatcher runs (they mutate the clip/transform/capture/layer
        // stacks and `continue`). They are listed here only to keep the match
        // exhaustive over `SceneCommand`; reaching them is impossible, and a
        // no-op is the safe identity.
        SceneCommand::PushClip { .. }
        | SceneCommand::PushClipRoundedRect { .. }
        | SceneCommand::PopClip
        | SceneCommand::PushLayer { .. }
        | SceneCommand::PopLayer
        | SceneCommand::PushTransform { .. }
        | SceneCommand::PushScaleTranslate { .. }
        | SceneCommand::PushTransformMatrix { .. }
        | SceneCommand::PopTransform
        | SceneCommand::BeginShadow { .. }
        | SceneCommand::EndShadow
        | SceneCommand::BeginBlur { .. }
        | SceneCommand::EndBlur
        | SceneCommand::BeginFilter { .. }
        | SceneCommand::EndFilter
        | SceneCommand::BeginMask { .. }
        | SceneCommand::EndMask
        | SceneCommand::BeginNode { .. }
        | SceneCommand::EndNode => {}
    }
}

// ── Dashed stroke helpers ─────────────────────────────────────────────────────

/// Map an IR [`IrLineCap`] to the tiny-skia [`LineCap`].
///
/// `None` → `LineCap::Butt` (the tiny-skia default; byte-identical to the
/// prior `Stroke::default()` behavior).
pub(in crate::tiny_skia) fn map_line_cap(lc: Option<IrLineCap>) -> LineCap {
    match lc {
        Some(IrLineCap::Round) => LineCap::Round,
        Some(IrLineCap::Square) => LineCap::Square,
        // Butt or absent — matches Stroke::default().line_cap.
        Some(IrLineCap::Butt) | None => LineCap::Butt,
    }
}

/// Map an IR [`IrLineJoin`] to the tiny-skia [`LineJoin`].
///
/// `None` -> `LineJoin::Miter`, matching `Stroke::default()`.
pub(in crate::tiny_skia) fn map_line_join(line_join: Option<IrLineJoin>) -> LineJoin {
    match line_join {
        Some(IrLineJoin::Round) => LineJoin::Round,
        Some(IrLineJoin::Bevel) => LineJoin::Bevel,
        Some(IrLineJoin::Miter) | None => LineJoin::Miter,
    }
}

/// Build a [`StrokeDash`] from resolved dash/gap pixel values.
///
/// Returns `None` (solid stroke) when `dash` is `None` or `<= 0`.
/// `StrokeDash::new` returns `None` for invalid intervals, which collapses to
/// a solid stroke — an acceptable safe fallback.
pub(in crate::tiny_skia) fn build_stroke_dash(
    dash: Option<f64>,
    gap: Option<f64>,
) -> Option<StrokeDash> {
    let d = dash?;
    if d <= 0.0 {
        return None;
    }
    let g = gap.unwrap_or(d).max(0.0);
    StrokeDash::new(vec![d as f32, g as f32], 0.0)
}
