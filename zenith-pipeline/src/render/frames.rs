//! Streaming multi-core PNG frame-sequence renderer (`--frames`, `--pipe-ffmpeg`)
//! and single-frame deterministic preview (`motion.preview_at`).
//!
//! Renders frames in bounded chunks (`batch_size = 16`, peak RAM `O(batch_size)`)
//! through a single cached [`PageCompiler`] and the host's [`crate::PageRunner`],
//! streaming each completed PNG in strict frame order into `on_frame` so broken
//! pipes or user cancellation stop immediately via [`ControlFlow::Break`].

use std::ops::ControlFlow;
use std::path::Path;

use serde::Serialize;
use zenith_core::{BytesAssetProvider, Diagnostic, resolve_tokens};
use zenith_motion::compile_page_motion;
use zenith_render::{encode_png, render_image_scaled};
use zenith_scene::{CompileOptions, DocumentPrep, PageCompiler};

use super::compile::compile_local_for_render_with_options;
use super::options::RenderOptions;
use crate::assets::{
    build_asset_provider_with_imports, build_font_provider_with_imports,
    disk_diagnostics_with_imports, image_sizes, resolve_text_sources,
};
use crate::error::PipelineError;
use crate::host::Host;
use crate::imports::ImportFiles;
use crate::io::map_slice;
use crate::prepare::{
    ValidatedParts, govern_compile_diagnostics, parse_validate_with, resolve_page_index,
};

/// Default chunk size for streaming multi-core frame rendering (`O(threads)` RAM).
pub const DEFAULT_FRAME_BATCH_SIZE: usize = 16;

/// Configuration for [`render_frames`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FramesOptions {
    /// Target frames per second (e.g. `30` or `60`).
    pub fps: u32,
    /// Hold time in seconds after each build step settles (default `0.6`).
    pub hold_sec: f64,
    /// Number of frames rasterized in parallel per streaming batch (default `16`).
    pub batch_size: usize,
}

impl Default for FramesOptions {
    fn default() -> Self {
        Self {
            fps: 30,
            hold_sec: 0.6,
            batch_size: DEFAULT_FRAME_BATCH_SIZE,
        }
    }
}

/// One deterministically rendered PNG frame streamed to the caller.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameOutput {
    /// Zero-based sequential frame index.
    pub frame_index: usize,
    /// Zero-based page index in the document.
    pub page_index: usize,
    /// Active build step (`0..=max_step`) at this timestamp.
    pub step: u32,
    /// Exact timestamp in seconds (`frame_index / fps`).
    pub time_sec: f64,
    /// Rasterized frame width in pixels.
    pub width: u32,
    /// Rasterized frame height in pixels.
    pub height: u32,
    /// Encoded PNG bytes.
    pub png: Vec<u8>,
}

/// Summary returned after [`render_frames`] finishes or stops early.
#[derive(Debug)]
pub struct FramesSummary {
    /// Number of frames actually emitted to `on_frame`.
    pub emitted_frames: usize,
    /// Total planned frames across the selected pages.
    pub planned_frames: usize,
    /// Frames per second used for the sequence.
    pub fps: u32,
    /// Frame width in pixels (from the first emitted frame, or `0`).
    pub width: u32,
    /// Frame height in pixels (from the first emitted frame, or `0`).
    pub height: u32,
    /// Whether `on_frame` returned [`ControlFlow::Break`] before completion.
    pub cancelled: bool,
    /// Deterministic JSON manifest (`zenith-frames-v1`).
    pub manifest_json: String,
    /// Merged diagnostics.
    pub diagnostics: Vec<Diagnostic>,
    /// Files of composition imports.
    pub import_files: ImportFiles,
}

/// Result of [`render_frame_at`] for single-frame preview (`motion.preview_at`).
#[derive(Debug)]
pub struct SingleFrameArtifact {
    pub frame: FrameOutput,
    pub diagnostics: Vec<Diagnostic>,
    pub import_files: ImportFiles,
}

#[derive(Debug, Clone, Copy)]
struct FrameSpec {
    frame_index: usize,
    page_index: usize,
    step: u32,
    time_sec: f64,
}

#[derive(Serialize)]
struct FramesManifest<'a> {
    format: &'a str,
    fps: u32,
    emitted_frames: usize,
    planned_frames: usize,
    width: u32,
    height: u32,
    cancelled: bool,
}

/// Stream deterministic PNG frames for all pages (or 1-based `page`) in bounded
/// multi-core batches through `host.runner`.
///
/// Each frame is delivered in strict ascending `frame_index` order to `on_frame`.
/// Returning [`ControlFlow::Break`] stops rendering immediately without starting
/// subsequent batches.
///
/// # Errors
///
/// Invalid `fps` (`0`), parse/validation errors, out-of-range page, locked
/// asset failure, blocking compile diagnostics, or PNG encoding errors.
pub fn render_frames(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    page: Option<usize>,
    opts: RenderOptions<'_>,
    frames_opts: FramesOptions,
    on_frame: &mut dyn FnMut(FrameOutput) -> ControlFlow<()>,
) -> Result<FramesSummary, PipelineError> {
    if frames_opts.fps == 0 {
        return Err(PipelineError::new(
            "render.invalid_fps",
            "fps must be a positive integer (e.g. 30 or 60)",
            2,
        ));
    }

    let ValidatedParts {
        mut doc,
        policy,
        imports,
        mut diagnostics,
        import_diagnostics,
        import_files,
    } = parse_validate_with(host, src, opts.parsed, project_dir, opts.flags)?.into_parts();

    let indices: Vec<usize> = match page {
        Some(p) => vec![
            resolve_page_index(&doc, p).map_err(|e| e.with_import_files(import_files.clone()))?,
        ],
        None => {
            if doc.body.pages.is_empty() {
                return Err(PipelineError::new(
                    "render.no_pages",
                    "document has no pages to render; add a page node",
                    2,
                )
                .with_import_files(import_files));
            }
            (0..doc.body.pages.len()).collect()
        }
    };

    resolve_text_sources(host.fs, &mut doc, project_dir, &mut diagnostics);
    diagnostics.extend(import_diagnostics);
    let fonts = build_font_provider_with_imports(host, &doc, project_dir, &imports, opts.locked)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let assets = match project_dir {
        Some(dir) => build_asset_provider_with_imports(host.fs, &doc, dir, &imports, opts.locked)
            .map_err(|e| e.with_import_files(import_files.clone()))?,
        None => BytesAssetProvider::new(),
    };
    diagnostics.extend(disk_diagnostics_with_imports(
        host.fs,
        &doc,
        project_dir,
        &imports,
    ));

    let scene_imports = imports.to_scene_graph();
    let prep = DocumentPrep::new(&doc, opts.data, Some(&scene_imports))
        .with_image_sizes(image_sizes(&doc, Some(&imports), &assets));
    let compiler = PageCompiler::new(&prep, &fonts);
    diagnostics.extend(govern_compile_diagnostics(
        compiler.document_diagnostics(),
        &policy,
    ));
    if Diagnostic::has_errors(&diagnostics) {
        return Err(PipelineError::blocked(diagnostics, 2).with_import_files(import_files));
    }

    // Build deterministic frame schedule across all selected pages.
    let resolved = resolve_tokens(&doc.tokens).resolved;
    let fps_f = f64::from(frames_opts.fps);
    let hold_sec = frames_opts.hold_sec.max(1.0 / fps_f);
    let mut schedule: Vec<FrameSpec> = Vec::new();

    for &page_index in &indices {
        let Some(pg) = doc.body.pages.get(page_index) else {
            continue;
        };
        let plan = compile_page_motion(pg, &resolved);
        for step in 0..=plan.max_step {
            let step_dur_sec = if step == 0 {
                hold_sec
            } else {
                let cue_ms = plan
                    .steps
                    .get(&step)
                    .map(|cues| {
                        cues.iter()
                            .map(|c| c.delay_ms + c.duration_ms)
                            .fold(0.0_f64, f64::max)
                    })
                    .unwrap_or(0.0);
                (cue_ms / 1000.0) + hold_sec
            };
            let count = ((step_dur_sec * fps_f).round() as usize).max(1);
            for _ in 0..count {
                let frame_index = schedule.len();
                schedule.push(FrameSpec {
                    frame_index,
                    page_index,
                    step,
                    time_sec: (frame_index as f64) / fps_f,
                });
            }
        }
    }

    let planned_frames = schedule.len();
    let batch_size = frames_opts.batch_size.max(1);
    let mut emitted_frames = 0_usize;
    let mut first_w = 0_u32;
    let mut first_h = 0_u32;
    let mut cancelled = false;

    for chunk in schedule.chunks(batch_size) {
        let batch_results: Vec<Result<(FrameOutput, Vec<Diagnostic>), PipelineError>> =
            map_slice(host.runner, chunk, |spec| {
                rasterize_single_frame(&doc, &compiler, &fonts, &assets, &policy, opts, *spec)
            });

        for item in batch_results {
            let (frame, frame_diags) =
                item.map_err(|e| e.with_import_files(import_files.clone()))?;
            if emitted_frames == 0 {
                first_w = frame.width;
                first_h = frame.height;
                diagnostics.extend(frame_diags);
            }
            emitted_frames += 1;
            if let ControlFlow::Break(()) = on_frame(frame) {
                cancelled = true;
                break;
            }
        }
        if cancelled {
            break;
        }
    }

    let diagnostics = Diagnostic::dedup(diagnostics);
    if Diagnostic::has_errors(&diagnostics) {
        return Err(PipelineError::blocked(diagnostics, 2).with_import_files(import_files));
    }

    let manifest = FramesManifest {
        format: "zenith-frames-v1",
        fps: frames_opts.fps,
        emitted_frames,
        planned_frames,
        width: first_w,
        height: first_h,
        cancelled,
    };
    let manifest_json = serde_json::to_string_pretty(&manifest).map_err(|e| {
        PipelineError::new(
            "render.manifest_failed",
            format!("failed to serialize frame manifest: {e}"),
            2,
        )
        .with_import_files(import_files.clone())
    })?;

    Ok(FramesSummary {
        emitted_frames,
        planned_frames,
        fps: frames_opts.fps,
        width: first_w,
        height: first_h,
        cancelled,
        manifest_json,
        diagnostics,
        import_files,
    })
}

/// Render a single deterministic frame for 1-based `page` at `step` (or
/// `time_sec` mapped onto the page's step timeline). Used by `motion.preview_at`.
pub fn render_frame_at(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    page: usize,
    step: Option<u32>,
    time_sec: Option<f64>,
    opts: RenderOptions<'_>,
) -> Result<SingleFrameArtifact, PipelineError> {
    let ValidatedParts {
        mut doc,
        policy,
        imports,
        mut diagnostics,
        import_diagnostics,
        import_files,
    } = parse_validate_with(host, src, opts.parsed, project_dir, opts.flags)?.into_parts();

    let page_index =
        resolve_page_index(&doc, page).map_err(|e| e.with_import_files(import_files.clone()))?;

    resolve_text_sources(host.fs, &mut doc, project_dir, &mut diagnostics);
    diagnostics.extend(import_diagnostics);
    let fonts = build_font_provider_with_imports(host, &doc, project_dir, &imports, opts.locked)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let assets = match project_dir {
        Some(dir) => build_asset_provider_with_imports(host.fs, &doc, dir, &imports, opts.locked)
            .map_err(|e| e.with_import_files(import_files.clone()))?,
        None => BytesAssetProvider::new(),
    };
    diagnostics.extend(disk_diagnostics_with_imports(
        host.fs,
        &doc,
        project_dir,
        &imports,
    ));

    let scene_imports = imports.to_scene_graph();
    let prep = DocumentPrep::new(&doc, opts.data, Some(&scene_imports))
        .with_image_sizes(image_sizes(&doc, Some(&imports), &assets));
    let compiler = PageCompiler::new(&prep, &fonts);
    diagnostics.extend(govern_compile_diagnostics(
        compiler.document_diagnostics(),
        &policy,
    ));

    let resolved = resolve_tokens(&doc.tokens).resolved;
    let plan = doc
        .body
        .pages
        .get(page_index)
        .map(|pg| compile_page_motion(pg, &resolved));
    let max_step = plan.as_ref().map_or(0, |p| p.max_step);

    let chosen_step = if let Some(s) = step {
        s.min(max_step)
    } else if let Some(t) = time_sec {
        let t_clamped = t.max(0.0);
        // Map seconds onto settled step index using 0.6s default hold per step.
        ((t_clamped / 0.6).floor() as u32).min(max_step)
    } else {
        max_step
    };

    let spec = FrameSpec {
        frame_index: 0,
        page_index,
        step: chosen_step,
        time_sec: time_sec.unwrap_or(0.0).max(0.0),
    };
    let (frame, frame_diags) =
        rasterize_single_frame(&doc, &compiler, &fonts, &assets, &policy, opts, spec)
            .map_err(|e| e.with_import_files(import_files.clone()))?;
    diagnostics.extend(frame_diags);
    let diagnostics = Diagnostic::dedup(diagnostics);
    if Diagnostic::has_errors(&diagnostics) {
        return Err(PipelineError::blocked(diagnostics, 2).with_import_files(import_files));
    }

    Ok(SingleFrameArtifact {
        frame,
        diagnostics,
        import_files,
    })
}

fn rasterize_single_frame(
    doc: &zenith_core::Document,
    compiler: &PageCompiler<'_, zenith_core::BytesFontProvider>,
    fonts: &dyn zenith_core::FontProvider,
    assets: &dyn zenith_core::AssetProvider,
    policy: &zenith_core::DiagnosticPolicy,
    opts: RenderOptions<'_>,
    spec: FrameSpec,
) -> Result<(FrameOutput, Vec<Diagnostic>), PipelineError> {
    let compile_opts = CompileOptions {
        emit_node_groups: false,
        motion_step: Some(spec.step),
    };
    let compiled =
        compile_local_for_render_with_options(doc, compiler, spec.page_index, opts, compile_opts);
    let governed = govern_compile_diagnostics(compiled.diagnostics, policy);
    let image = render_image_scaled(&compiled.scene, opts.scale, fonts, assets).map_err(|e| {
        PipelineError::new(
            "render.frame_failed",
            format!("frame {} rasterization failed: {e}", spec.frame_index),
            2,
        )
    })?;
    let width = image.width;
    let height = image.height;
    let png = encode_png(&image).map_err(|e| {
        PipelineError::new(
            "render.frame_encode_failed",
            format!("frame {} PNG encoding failed: {e}", spec.frame_index),
            2,
        )
    })?;
    Ok((
        FrameOutput {
            frame_index: spec.frame_index,
            page_index: spec.page_index,
            step: spec.step,
            time_sec: spec.time_sec,
            width,
            height,
            png,
        },
        governed,
    ))
}
