//! The `tiny-skia` raster backend: the [`RasterBackend`] implementation and the
//! command-dispatch render loop.
//!
//! The loop owns the clip / transform stacks, the effect-capture stack, and the
//! compositing-layer stack. Structural and capture commands (clip, transform,
//! layer, and the blur/shadow/filter/mask brackets) are handled inline here —
//! they mutate those stacks and `continue`. Drawing commands resolve the active
//! target pixmap and delegate to [`draw_command`](super::commands::draw_command),
//! which routes each to a handler in the [`draw`](super::draw) submodules.

use std::rc::Rc;

use tiny_skia::{FilterQuality, Mask, Pixmap, PixmapPaint, Transform};
use zenith_core::{AssetProvider, FontProvider};
use zenith_raster::{LinearRgba, blend_pixel, decode_srgb_u8, encode_linear_to_srgb_u8};
use zenith_scene::{
    BlendMode as IrBlendMode, FilterSpec, MaskSpec, Scene, SceneCommand, ShadowSpec,
};

use super::clip::{push_clip_shape, push_rounded_clip_shape};
use super::commands::{DrawCtx, draw_command};
use super::crop::{draw_ink_region, draw_region, ink_bbox};
use super::encode::{encode_straight_png, premultiplied_to_straight_rgba};
use super::filter::apply_filters;
use super::mask::attenuate_by_mask;
use super::paths::{device_bounds, intersect_rects};
use super::pixels::premultiplied_to_straight;
use super::pool::{CapturePool, Dirty};
use super::scale::{scale_filters, scale_mask, scale_shadows, scaled_px};
use super::shadow::{composite_blur, composite_shadows};
use super::surface::{ScratchScope, Surface};
use crate::backend::{RasterBackend, RasterImage};
use crate::error::RenderError;
use crate::render::RasterOptions;

// ── TinySkiaBackend ───────────────────────────────────────────────────────────

/// CPU rasterization backend backed by the `tiny-skia` library.
///
/// Determinism guarantees:
/// - Anti-aliasing is disabled for rect fills → integer-aligned rects produce
///   exact, reproducible pixels with no sub-pixel variance.
/// - Anti-aliasing is enabled for glyph fills — glyph edges are curved and
///   require AA for legible output. tiny-skia AA is pure-software and
///   deterministic on the same machine (no GPU, no random numbers).
/// - No `HashMap`, no random numbers, no timestamps.
/// - PNG encoding writes no timestamps.
pub struct TinySkiaBackend;

#[derive(Debug, Clone, Copy)]
enum LayerBlend {
    SourceOver,
    Raster(IrBlendMode),
}

/// Map a scene-IR [`IrBlendMode`] to the compositing path used when a layer is
/// painted back onto its parent. `None` and `Some(Normal)` keep the existing
/// tiny-skia source-over path byte-identical; all other modes use the shared
/// linear-light raster blender at the layer boundary.
fn map_layer_blend(b: Option<IrBlendMode>) -> LayerBlend {
    match b {
        None | Some(IrBlendMode::Normal) => LayerBlend::SourceOver,
        Some(IrBlendMode::Multiply) => LayerBlend::Raster(IrBlendMode::Multiply),
        Some(IrBlendMode::Screen) => LayerBlend::Raster(IrBlendMode::Screen),
        Some(IrBlendMode::Overlay) => LayerBlend::Raster(IrBlendMode::Overlay),
        Some(IrBlendMode::Darken) => LayerBlend::Raster(IrBlendMode::Darken),
        Some(IrBlendMode::Lighten) => LayerBlend::Raster(IrBlendMode::Lighten),
        Some(IrBlendMode::ColorDodge) => LayerBlend::Raster(IrBlendMode::ColorDodge),
        Some(IrBlendMode::ColorBurn) => LayerBlend::Raster(IrBlendMode::ColorBurn),
        Some(IrBlendMode::HardLight) => LayerBlend::Raster(IrBlendMode::HardLight),
        Some(IrBlendMode::SoftLight) => LayerBlend::Raster(IrBlendMode::SoftLight),
        Some(IrBlendMode::Difference) => LayerBlend::Raster(IrBlendMode::Difference),
        Some(IrBlendMode::Exclusion) => LayerBlend::Raster(IrBlendMode::Exclusion),
        Some(IrBlendMode::Hue) => LayerBlend::Raster(IrBlendMode::Hue),
        Some(IrBlendMode::Saturation) => LayerBlend::Raster(IrBlendMode::Saturation),
        Some(IrBlendMode::Color) => LayerBlend::Raster(IrBlendMode::Color),
        Some(IrBlendMode::Luminosity) => LayerBlend::Raster(IrBlendMode::Luminosity),
    }
}

// The effect type associated with an active offscreen capture. Either a
// shadow (blurred shadow layers composited behind the crisp ink) or a
// Gaussian blur (the ink itself blurred in place) or a color filter.
enum CaptureEffect {
    Shadow(Vec<ShadowSpec>),
    Blur(f64),
    Filter(Vec<FilterSpec>),
    Mask(MaskSpec),
}

// One entry of the effect-capture stack. Effect captures (blur/shadow/
// filter) nest: each Begin* pushes a layer, each End* pops it and
// composites the captured ink onto the target below.
struct CaptureLayer {
    /// The offscreen ink buffer. `None` when allocation failed — draws
    /// fall through to the target below and the matching End* skips
    /// compositing (keeps Begin*/End* balanced so nesting stays correct).
    pm: Option<Pixmap>,
    effect: CaptureEffect,
}

// Resolve the current draw / composite target, innermost-first: the
// topmost effect-capture entry that holds a buffer, else the top blend
// layer, else the base canvas. With an empty `capture_stack` this is
// exactly the old `layer_stack.last() else base` target.
fn current_target<'a>(
    capture_stack: &'a mut [CaptureLayer],
    layer_stack: &'a mut [(Pixmap, f32, LayerBlend)],
    base: &'a mut Pixmap,
) -> &'a mut Pixmap {
    if let Some(layer) = capture_stack.iter_mut().rev().find(|l| l.pm.is_some()) {
        // safe: just checked is_some
        if let Some(pm) = layer.pm.as_mut() {
            return pm;
        }
    }
    if let Some((pm, _, _)) = layer_stack.last_mut() {
        return pm;
    }
    base
}

fn composite_raster_blend_layer(
    target: &mut Pixmap,
    layer: &Pixmap,
    opacity: f32,
    mode: IrBlendMode,
) -> Result<(), RenderError> {
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return Ok(());
    }

    let target_data = target.data_mut();
    let layer_data = layer.data();
    if target_data.len() != layer_data.len() {
        return Err(RenderError::new(
            "pixel buffer length mismatch during layer compositing",
        ));
    }
    if !target_data.len().is_multiple_of(4) {
        return Err(RenderError::new(
            "invalid RGBA pixel buffer length during layer compositing",
        ));
    }

    for (target_pixel, layer_pixel) in target_data
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(layer_data.as_chunks::<4>().0.iter())
    {
        let [_, _, _, source_alpha] = layer_pixel;
        if *source_alpha == 0 {
            continue;
        }

        let backdrop = premul_srgb_u8_to_linear_rgba(target_pixel)?;
        let source = scale_linear_rgba(premul_srgb_u8_to_linear_rgba(layer_pixel)?, opacity)?;
        let blended = blend_pixel(mode, backdrop, source)
            .map_err(|e| RenderError::new(format!("layer blend failed: {e:?}")))?;
        write_linear_rgba_to_premul_srgb_u8(target_pixel, blended)?;
    }

    Ok(())
}

fn premul_srgb_u8_to_linear_rgba(pixel: &[u8]) -> Result<LinearRgba, RenderError> {
    let [r, g, b, a] = pixel else {
        return Err(RenderError::new("invalid premultiplied RGBA pixel length"));
    };
    let (sr, sg, sb, sa) = premultiplied_to_straight(*r, *g, *b, *a);
    let alpha = f32::from(sa) / 255.0;
    LinearRgba::straight(
        decode_srgb_u8(sr),
        decode_srgb_u8(sg),
        decode_srgb_u8(sb),
        alpha,
    )
    .map_err(|e| RenderError::new(format!("linear pixel conversion failed: {e:?}")))
}

fn scale_linear_rgba(pixel: LinearRgba, opacity: f32) -> Result<LinearRgba, RenderError> {
    LinearRgba::premultiplied(
        pixel.r() * opacity,
        pixel.g() * opacity,
        pixel.b() * opacity,
        pixel.a() * opacity,
    )
    .map_err(|e| RenderError::new(format!("layer opacity application failed: {e:?}")))
}

fn write_linear_rgba_to_premul_srgb_u8(
    dst: &mut [u8],
    pixel: LinearRgba,
) -> Result<(), RenderError> {
    let [r, g, b, a] = dst else {
        return Err(RenderError::new("invalid premultiplied RGBA pixel length"));
    };

    let alpha = pixel.a();
    let alpha_u8 = quantize_unit_to_u8(alpha);
    if alpha_u8 == 0 || alpha <= 0.0 {
        *r = 0;
        *g = 0;
        *b = 0;
        *a = 0;
        return Ok(());
    }

    let straight_r = encode_linear_to_srgb_u8(clamp_unit(pixel.r() / alpha));
    let straight_g = encode_linear_to_srgb_u8(clamp_unit(pixel.g() / alpha));
    let straight_b = encode_linear_to_srgb_u8(clamp_unit(pixel.b() / alpha));
    *r = premultiply_u8(straight_r, alpha_u8);
    *g = premultiply_u8(straight_g, alpha_u8);
    *b = premultiply_u8(straight_b, alpha_u8);
    *a = alpha_u8;
    Ok(())
}

fn premultiply_u8(channel: u8, alpha: u8) -> u8 {
    let result = (u16::from(channel) * u16::from(alpha) + 127) / 255;
    result.min(255) as u8
}

fn quantize_unit_to_u8(channel: f32) -> u8 {
    let scaled = clamp_unit(channel) * 255.0;
    let lower = scaled.floor();
    let fraction = scaled - lower;
    let lower_int = lower as u16;

    let rounded = if fraction < 0.5 {
        lower_int
    } else if fraction > 0.5 {
        lower_int + 1
    } else if lower_int.is_multiple_of(2) {
        lower_int
    } else {
        lower_int + 1
    };

    if rounded >= 255 { 255 } else { rounded as u8 }
}

fn clamp_unit(channel: f32) -> f32 {
    if !channel.is_finite() || channel <= 0.0 {
        0.0
    } else if channel >= 1.0 {
        1.0
    } else {
        channel
    }
}

impl TinySkiaBackend {
    /// Same as [`Self::rasterize_with`], enforcing a cooperative [`zenith_core::RenderBudget`].
    ///
    /// # Errors
    ///
    /// As [`RasterBackend::rasterize_scaled`], or when `budget` trips.
    pub fn rasterize_with_budget(
        &self,
        scene: &Scene,
        scale: f64,
        fonts: &dyn FontProvider,
        assets: &dyn AssetProvider,
        options: RasterOptions,
        budget: &zenith_core::RenderBudget<'_>,
    ) -> Result<RasterImage, RenderError> {
        self.rasterize_with_budget_mode(scene, scale, fonts, assets, options, (budget, false))
    }

    /// Same as [`Self::rasterize_with_budget`], charging the base surface as
    /// retained memory when `retained` is `true` (so multi-page callers do not
    /// double-count it against nested temporary surfaces).
    pub(crate) fn rasterize_with_budget_mode(
        &self,
        scene: &Scene,
        scale: f64,
        fonts: &dyn FontProvider,
        assets: &dyn AssetProvider,
        options: RasterOptions,
        (budget, retained): (&zenith_core::RenderBudget<'_>, bool),
    ) -> Result<RasterImage, RenderError> {
        let width = scaled_px(scene.width, scale, "width")?;
        let height = scaled_px(scene.height, scale, "height")?;
        let pixmap = rasterize_surface_with_budget_mode(
            scene,
            scale,
            Surface::page(width, height),
            fonts,
            assets,
            options,
            (budget, retained),
        )?;
        Ok(straight_image(&pixmap))
    }

    /// [`RasterBackend::rasterize_scaled`] with explicit [`RasterOptions`].
    ///
    /// # Errors
    ///
    /// As [`RasterBackend::rasterize_scaled`].
    pub fn rasterize_with(
        &self,
        scene: &Scene,
        scale: f64,
        fonts: &dyn FontProvider,
        assets: &dyn AssetProvider,
        options: RasterOptions,
    ) -> Result<RasterImage, RenderError> {
        let width = scaled_px(scene.width, scale, "width")?;
        let height = scaled_px(scene.height, scale, "height")?;
        let pixmap = rasterize_surface(
            scene,
            scale,
            Surface::page(width, height),
            fonts,
            assets,
            options,
        )?;
        Ok(straight_image(&pixmap))
    }
}

impl RasterBackend for TinySkiaBackend {
    fn rasterize_scaled(
        &self,
        scene: &Scene,
        scale: f64,
        fonts: &dyn FontProvider,
        assets: &dyn AssetProvider,
    ) -> Result<RasterImage, RenderError> {
        // Device size: `max(1, round(page × scale))` per axis (see `scale`).
        let width = scaled_px(scene.width, scale, "width")?;
        let height = scaled_px(scene.height, scale, "height")?;
        let pixmap = rasterize_surface(
            scene,
            scale,
            Surface::page(width, height),
            fonts,
            assets,
            RasterOptions::default(),
        )?;
        Ok(straight_image(&pixmap))
    }

    fn encode_png(&self, image: &RasterImage) -> Result<Vec<u8>, RenderError> {
        encode_straight_png(image)
    }
}

/// Convert tiny-skia's premultiplied RGBA8 to a straight-alpha image.
pub(super) fn straight_image(pixmap: &Pixmap) -> RasterImage {
    RasterImage {
        width: pixmap.width(),
        height: pixmap.height(),
        rgba: premultiplied_to_straight_rgba(pixmap.data()),
    }
}

/// Rasterize `scene` at `scale` onto `surface`, a device window of the page.
///
/// Every target pixmap (base canvas, layers, effect captures) covers
/// `surface`. The transform and clip stacks stay in full-page device space
/// (see `surface`). With `Surface::page` this is the full-page render.
///
/// # Errors
///
/// Returns [`RenderError`] when the surface pixmap cannot be allocated or a
/// blend layer fails to composite.
pub(super) fn rasterize_surface(
    scene: &Scene,
    scale: f64,
    surface: Surface,
    fonts: &dyn FontProvider,
    assets: &dyn AssetProvider,
    options: RasterOptions,
) -> Result<Pixmap, RenderError> {
    let unlimited = zenith_core::RenderBudget::unlimited();
    rasterize_surface_with_budget(scene, scale, surface, fonts, assets, options, &unlimited)
}

pub(super) fn rasterize_surface_with_budget(
    scene: &Scene,
    scale: f64,
    surface: Surface,
    fonts: &dyn FontProvider,
    assets: &dyn AssetProvider,
    options: RasterOptions,
    budget: &zenith_core::RenderBudget<'_>,
) -> Result<Pixmap, RenderError> {
    rasterize_surface_with_budget_mode(
        scene,
        scale,
        surface,
        fonts,
        assets,
        options,
        (budget, false),
    )
}

pub(super) fn rasterize_surface_with_budget_mode(
    scene: &Scene,
    scale: f64,
    surface: Surface,
    fonts: &dyn FontProvider,
    assets: &dyn AssetProvider,
    options: RasterOptions,
    (budget, retained): (&zenith_core::RenderBudget<'_>, bool),
) -> Result<Pixmap, RenderError> {
    let (width, height) = (surface.w, surface.h);
    let surface_bytes = u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(4);
    if !budget.proceed() {
        return Err(RenderError::budget_exceeded());
    }
    let ok = if retained {
        budget.charge(surface_bytes)
    } else {
        budget.admits(surface_bytes)
    };
    if !ok {
        return Err(RenderError::budget_exceeded());
    }
    // Scratch buffers live for this render only.
    let _scratch = ScratchScope::enter();
    let mut pixmap = Pixmap::new(width, height)
        .ok_or_else(|| RenderError::new(format!("failed to allocate pixmap ({width}×{height})")))?;
    // Background starts fully transparent (0,0,0,0) — the deterministic default.

    // Clip stack: each entry is (x, y, x2, y2) in device coordinates.
    // The outermost clip is the page rectangle at the output scale.
    let page_clip = (0.0_f64, 0.0_f64, scene.width * scale, scene.height * scale);
    let mut clip_stack: Vec<(f64, f64, f64, f64)> = vec![page_clip];
    // Parallel to `clip_stack`: the coverage of the active non-axis-aligned
    // clips (see `clip`). `None` while every active clip is axis-aligned,
    // so documents without rotated clips draw exactly as before.
    let mut shape_stack: Vec<Option<Rc<Mask>>> = vec![None];

    // Transform stack: the top entry is the current affine transform applied
    // to every draw. The base entry is the output scale. At scale 1 it is
    // identity, so unrotated scenes pass `Transform::identity()` to every
    // draw call (byte-identical to an unscaled render).
    let base_ts = if scale == 1.0 {
        Transform::identity()
    } else {
        Transform::from_scale(scale as f32, scale as f32)
    };
    let mut transform_stack: Vec<Transform> = vec![base_ts];

    // Lazily-built fontdb for SVG text→path conversion. Initialised at most
    // once per render, only when an SVG asset is actually drawn. Never loads
    // system fonts — only the registered faces from `fonts`.
    let mut svg_fontdb: Option<resvg::usvg::fontdb::Database> = None;

    // The effect-capture stack. The innermost active capture (topmost entry
    // with `Some(pm)`) is the current draw target; an empty stack means
    // draws target the top blend layer or the real canvas — byte-identical
    // to before this stack existed.
    let mut capture_stack: Vec<CaptureLayer> = Vec::new();
    // Capture buffers, all zero while idle: one allocation serves every
    // capture that does not nest.
    let mut live_bytes: u64 = if retained { 0 } else { surface_bytes };
    let mut pool = CapturePool::new(width, height);

    // Active compositing layers. Each entry is a full-page offscreen pixmap
    // that buffers the ink of a blend-mode node (or its children), plus the
    // opacity and blend route used to composite it back onto its parent at
    // the matching PopLayer. Empty in the common case — with no layers
    // active the draw target resolution is byte-identical to before (the
    // layer check below short-circuits on an empty Vec).
    let mut layer_stack: Vec<(Pixmap, f32, LayerBlend)> = Vec::new();

    for (cmd_idx, cmd) in scene.commands.iter().enumerate() {
        if (cmd_idx & 0xFF) == 0 && !budget.proceed() {
            return Err(RenderError::budget_exceeded());
        }
        // Hoist once per iteration. Push/pop arms mutate the stack and
        // never consume current_ts; draw arms read it and never mutate the
        // stack — so hoisting is behavior-identical to reading in each arm.
        let current_ts = *transform_stack.last().unwrap_or(&base_ts);

        // ── Structural / capture commands first ───────────────────────────
        // These never draw into a target pixmap; they mutate the clip /
        // transform stacks or open/close the shadow capture, then `continue`
        // so the drawing dispatch below is reached only by drawing commands.
        match cmd {
            SceneCommand::PushClip { x, y, w, h } => {
                let new_rect = device_bounds(current_ts, (*x, *y, x + w, y + h));
                let current = *clip_stack.last().unwrap_or(&page_clip);
                // Push the intersection so the stack always represents the
                // effective clip at the current nesting depth.
                let intersected =
                    intersect_rects(current, new_rect).unwrap_or((0.0, 0.0, 0.0, 0.0)); // empty → degenerate
                clip_stack.push(intersected);
                let parent = shape_stack.last().and_then(Option::as_ref);
                shape_stack.push(push_clip_shape(
                    parent,
                    current_ts,
                    (*x, *y, *w, *h),
                    surface,
                ));
                continue;
            }

            // Same rect part as `PushClip`; the shape part adds the AA
            // rounded path under the current transform.
            SceneCommand::PushClipRoundedRect { x, y, w, h, radius } => {
                let new_rect = device_bounds(current_ts, (*x, *y, x + w, y + h));
                let current = *clip_stack.last().unwrap_or(&page_clip);
                let intersected =
                    intersect_rects(current, new_rect).unwrap_or((0.0, 0.0, 0.0, 0.0));
                clip_stack.push(intersected);
                let parent = shape_stack.last().and_then(Option::as_ref);
                shape_stack.push(push_rounded_clip_shape(
                    parent,
                    current_ts,
                    (*x, *y, *w, *h),
                    *radius,
                    surface,
                ));
                continue;
            }

            // Never pop below the page clip (index 0).
            SceneCommand::PopClip => {
                if clip_stack.len() > 1 {
                    clip_stack.pop();
                }
                if shape_stack.len() > 1 {
                    shape_stack.pop();
                }
                continue;
            }

            SceneCommand::PushTransform { angle_deg, cx, cy } => {
                let rot = Transform::from_rotate_at(*angle_deg as f32, *cx as f32, *cy as f32);
                transform_stack.push(current_ts.pre_concat(rot));
                continue;
            }

            SceneCommand::PushScaleTranslate { sx, sy, tx, ty } => {
                let scale_translate =
                    Transform::from_row(*sx as f32, 0.0, 0.0, *sy as f32, *tx as f32, *ty as f32);
                transform_stack.push(current_ts.pre_concat(scale_translate));
                continue;
            }

            SceneCommand::PushTransformMatrix { a, b, c, d, e, f } => {
                let matrix = Transform::from_row(
                    *a as f32, *b as f32, *c as f32, *d as f32, *e as f32, *f as f32,
                );
                transform_stack.push(current_ts.pre_concat(matrix));
                continue;
            }

            SceneCommand::PopTransform => {
                if transform_stack.len() > 1 {
                    transform_stack.pop();
                }
                continue;
            }

            // Open an offscreen capture for shadowed ink. Always pushes a
            // capture layer so Begin/End stay balanced and captures nest.
            // On allocation failure `pm` is `None` — pushed anyway so the
            // ink draws crisp (no shadow) and the matching End* is balanced.
            SceneCommand::BeginShadow { shadows } => {
                let (pm, alloc_new) = pool.take_with_budget(budget, live_bytes, surface_bytes)?;
                if alloc_new && pm.is_some() {
                    live_bytes = live_bytes.saturating_add(surface_bytes);
                }
                capture_stack.push(CaptureLayer {
                    pm,
                    effect: CaptureEffect::Shadow(scale_shadows(shadows, scale)),
                });
                continue;
            }

            // Close the active shadow capture: paint the blurred shadow
            // layers onto the target below this capture, then composite the
            // crisp ink. After the pop, `current_target` sees the stack
            // without this layer — the next capture, blend layer, or base.
            SceneCommand::EndShadow => {
                if let Some(layer) = capture_stack.pop()
                    && let (Some(ink), CaptureEffect::Shadow(shadows)) = (layer.pm, layer.effect)
                {
                    let shadow_target =
                        current_target(&mut capture_stack, &mut layer_stack, &mut pixmap);
                    let dirty = composite_shadows(shadow_target, &ink, &shadows);
                    if !pool.give(ink, dirty) {
                        live_bytes = live_bytes.saturating_sub(surface_bytes);
                    }
                }
                continue;
            }

            // Open an offscreen capture for a Gaussian-blurred element.
            // Always pushes (nesting); `None` buffer on alloc failure draws
            // crisp and keeps Begin/End balanced.
            SceneCommand::BeginBlur { radius } => {
                let (pm, alloc_new) = pool.take_with_budget(budget, live_bytes, surface_bytes)?;
                if alloc_new && pm.is_some() {
                    live_bytes = live_bytes.saturating_add(surface_bytes);
                }
                capture_stack.push(CaptureLayer {
                    pm,
                    effect: CaptureEffect::Blur(radius * scale),
                });
                continue;
            }

            // Close the active blur capture: blur the ink, then composite
            // it onto the target below this capture.
            SceneCommand::EndBlur => {
                if let Some(layer) = capture_stack.pop()
                    && let (Some(mut ink), CaptureEffect::Blur(sigma)) = (layer.pm, layer.effect)
                {
                    let blur_target =
                        current_target(&mut capture_stack, &mut layer_stack, &mut pixmap);
                    let dirty = composite_blur(blur_target, &mut ink, sigma);
                    if !pool.give(ink, dirty) {
                        live_bytes = live_bytes.saturating_sub(surface_bytes);
                    }
                }
                continue;
            }

            // Open an offscreen capture for a color-filtered element. Always
            // pushes (nesting). An empty filter list — or allocation failure
            // — yields a `None` buffer: draws fall through (crisp, no
            // filter) and the matching EndFilter skips compositing, exactly
            // as the old empty-list/alloc-failure no-op did.
            SceneCommand::BeginFilter { filters } => {
                let pm = if filters.is_empty() {
                    None
                } else {
                    let (pm, alloc_new) =
                        pool.take_with_budget(budget, live_bytes, surface_bytes)?;
                    if alloc_new && pm.is_some() {
                        live_bytes = live_bytes.saturating_add(surface_bytes);
                    }
                    pm
                };
                capture_stack.push(CaptureLayer {
                    pm,
                    effect: CaptureEffect::Filter(scale_filters(filters, scale)),
                });
                continue;
            }

            // Close the active filter capture: transform the captured ink
            // in place, then composite it onto the target below this capture.
            // A filter never changes a zero-alpha pixel or makes alpha zero,
            // so the ink box is the same before and after the filter. Empty
            // ink draws nothing.
            SceneCommand::EndFilter => {
                if let Some(layer) = capture_stack.pop()
                    && let (Some(mut ink), CaptureEffect::Filter(filters)) =
                        (layer.pm, layer.effect)
                {
                    let dirty = match ink_bbox(&ink) {
                        Some(bbox) => {
                            apply_filters(&mut ink, &filters, surface.origin());
                            let filter_target =
                                current_target(&mut capture_stack, &mut layer_stack, &mut pixmap);
                            draw_region(filter_target, &ink, bbox, &PixmapPaint::default());
                            Dirty::Region(bbox)
                        }
                        None => Dirty::Clean,
                    };
                    if !pool.give(ink, dirty) {
                        live_bytes = live_bytes.saturating_sub(surface_bytes);
                    }
                }
                continue;
            }

            // Open an offscreen capture for a masked element. Always pushes
            // (nesting). On allocation failure `pm` is `None` — draws fall
            // through (unmasked) and the matching EndMask skips compositing,
            // keeping Begin/End balanced.
            SceneCommand::BeginMask { mask } => {
                let (pm, alloc_new) = pool.take_with_budget(budget, live_bytes, surface_bytes)?;
                if alloc_new && pm.is_some() {
                    live_bytes = live_bytes.saturating_add(surface_bytes);
                }
                capture_stack.push(CaptureLayer {
                    pm,
                    effect: CaptureEffect::Mask(scale_mask(*mask, scale)),
                });
                continue;
            }

            // Close the active mask capture: attenuate the captured ink by
            // the coverage field, then composite it onto the target below.
            // Attenuation keeps zero bytes zero, so only the ink box is
            // masked and drawn. Empty ink draws nothing.
            SceneCommand::EndMask => {
                if let Some(layer) = capture_stack.pop()
                    && let (Some(mut ink), CaptureEffect::Mask(spec)) = (layer.pm, layer.effect)
                {
                    let dirty = match ink_bbox(&ink) {
                        Some(bbox) => {
                            attenuate_by_mask(&mut ink, &spec, bbox, surface);
                            let target =
                                current_target(&mut capture_stack, &mut layer_stack, &mut pixmap);
                            draw_region(target, &ink, bbox, &PixmapPaint::default());
                            Dirty::Region(bbox)
                        }
                        None => Dirty::Clean,
                    };
                    if !pool.give(ink, dirty) {
                        live_bytes = live_bytes.saturating_sub(surface_bytes);
                    }
                }
                continue;
            }

            // Open a compositing layer: allocate a full-page offscreen pixmap
            // that the following draws (and any nested layers/shadows) paint
            // into, to be composited back at PopLayer. On allocation failure
            // we skip pushing — draws then fall through to the previous
            // target and paint source-over (degraded, never a crash).
            SceneCommand::PushLayer {
                opacity,
                blend_mode,
            } => {
                if !budget.proceed() || !budget.admits(live_bytes.saturating_add(surface_bytes)) {
                    return Err(RenderError::budget_exceeded());
                }
                if let Some(pm) = Pixmap::new(width, height) {
                    live_bytes = live_bytes.saturating_add(surface_bytes);
                    layer_stack.push((pm, *opacity as f32, map_layer_blend(*blend_mode)));
                }
                continue;
            }

            // Close the most-recent layer: composite its buffered ink onto
            // the NEW current target — the next layer down if one remains,
            // else the active shadow capture, else the canvas — using the
            // layer's opacity and blend route.
            SceneCommand::PopLayer => {
                if let Some((layer_pm, op, bm)) = layer_stack.pop() {
                    live_bytes = live_bytes.saturating_sub(surface_bytes);
                    // After popping this blend layer, composite onto the new
                    // current target: the next blend layer down if any, else
                    // the innermost active capture, else the base canvas.
                    // `current_target` resolves capture-first, so when a
                    // capture is open and no blend layer remains it returns
                    // the capture pixmap — byte-identical to the old order.
                    let target_after_pop =
                        current_target(&mut capture_stack, &mut layer_stack, &mut pixmap);
                    match bm {
                        // Transparent layer pixels leave the target unchanged,
                        // so only the layer's ink box is drawn.
                        LayerBlend::SourceOver => {
                            draw_ink_region(
                                target_after_pop,
                                &layer_pm,
                                &PixmapPaint {
                                    opacity: op.clamp(0.0, 1.0),
                                    blend_mode: tiny_skia::BlendMode::SourceOver,
                                    quality: FilterQuality::Nearest,
                                },
                            );
                        }
                        LayerBlend::Raster(mode) => {
                            composite_raster_blend_layer(target_after_pop, &layer_pm, op, mode)?;
                        }
                    }
                }
                continue;
            }

            // Drawing commands: fall through to the dispatch below (no
            // `continue`). Listed explicitly so this structural match stays
            // exhaustive over `SceneCommand` — no wildcard arm.
            SceneCommand::FillRect { .. }
            | SceneCommand::StrokeRect { .. }
            | SceneCommand::FillRoundedRect { .. }
            | SceneCommand::StrokeRoundedRect { .. }
            | SceneCommand::FillEllipse { .. }
            | SceneCommand::StrokeEllipse { .. }
            | SceneCommand::StrokeLine { .. }
            | SceneCommand::FillPolygon { .. }
            | SceneCommand::StrokePolyline { .. }
            | SceneCommand::FillPath { .. }
            | SceneCommand::StrokePath { .. }
            | SceneCommand::DrawImage { .. }
            | SceneCommand::DrawSvgAsset { .. }
            | SceneCommand::DrawGlyphRun { .. }
            | SceneCommand::BeginNode { .. }
            | SceneCommand::EndNode => {}
        }

        // The active drawing target, innermost-first: the topmost effect
        // capture holding a buffer (capture ink is always the innermost draw
        // target), else the top compositing layer if any, else the real
        // canvas. Computed once per drawing command, after the structural
        // match above has run (so no borrow overlaps). With no capture and no
        // layer active this resolves to `&mut pixmap` exactly as before —
        // the no-layer path is byte-identical.
        let target: &mut Pixmap = current_target(&mut capture_stack, &mut layer_stack, &mut pixmap);

        let ctx = DrawCtx {
            current_ts,
            effective_clip: *clip_stack.last().unwrap_or(&page_clip),
            surface,
            device_scale: scale,
            clip_shape: shape_stack.last().and_then(Option::as_deref),
            dither_gradients: options.dither_gradients,
        };
        draw_command(target, ctx, cmd, fonts, assets, &mut svg_fontdb);
    }

    Ok(pixmap)
}
