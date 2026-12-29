//! Streaming multi-core PNG frame-sequence renderer (`--frames`, `--video`)
//! and single-frame deterministic preview (`motion.preview_at`).
//!
//! Evaluates continuous sub-step timestamps `t_k = k / fps` through
//! [`MotionQuery::StepProgress`], renders in bounded chunks (`batch_size = 16`,
//! peak RAM `O(batch_size)`), caches settled hold frames to avoid redundant
//! rasterization, and streams each PNG in strict frame order into `on_frame`.

use std::collections::BTreeMap;
use std::ops::ControlFlow;
use std::path::Path;

use serde::Serialize;
use zenith_core::{BytesAssetProvider, Diagnostic, Document};
use zenith_motion::{MotionPlan, MotionQuery, compile_page_motion};
use zenith_render::{RasterImage, RasterOptions, encode_png, render_image_with_budget};
use zenith_scene::{CompileOptions, DocumentPrep, PageCompiler};

use super::compile::compile_local_for_render_with_options;
use super::frame_transitions::{
    PreparedTransition, TransitionRenderCtx, prepare_transition, rasterize_transition_frame,
};
use super::options::RenderOptions;
use super::pacing::{page_auto_advance_ms, step_active_duration_ms, step_dwell_ms, step_hold_ms};
use crate::assets::{
    build_asset_provider_with_imports, build_font_provider_with_imports,
    disk_diagnostics_with_imports, image_sizes, resolve_text_sources,
};
use crate::error::PipelineError;
use crate::host::Host;
use crate::imports::ImportFiles;
use crate::io::map_slice;
use crate::prepare::{
    ResolvedParts, govern_compile_diagnostics, resolve_page_index, resolve_parts,
};

/// Default chunk size for streaming multi-core frame rendering (`O(threads)` RAM).
pub const DEFAULT_FRAME_BATCH_SIZE: usize = 16;

/// Raster switches for every frame: gradients dither so slow gradients do
/// not band in video.
pub(super) const FRAME_RASTER: RasterOptions = RasterOptions {
    dither_gradients: true,
};

/// Frame rate used when neither [`FramesOptions::fps`] nor the first page `fps` is set.
pub const DEFAULT_FPS: u32 = 30;

/// Configuration for [`render_frames`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FramesOptions {
    /// Frames per second. `None` uses the document's first page `fps`, else
    /// [`DEFAULT_FPS`].
    pub fps: Option<u32>,
    /// Number of frames rasterized in parallel per streaming batch (default `16`).
    pub batch_size: usize,
    /// Encode each frame as PNG in [`FrameOutput::png`] (default `true`).
    /// A video encoder reads [`FrameOutput::rgba`] and turns this off.
    pub png: bool,
}

impl Default for FramesOptions {
    fn default() -> Self {
        Self {
            fps: None,
            batch_size: DEFAULT_FRAME_BATCH_SIZE,
            png: true,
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
    /// Frames per second of the whole sequence.
    pub fps: u32,
    /// Rasterized frame width in pixels.
    pub width: u32,
    /// Rasterized frame height in pixels.
    pub height: u32,
    /// Straight-alpha RGBA8 pixels, row-major, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
    /// Encoded PNG bytes. Empty when [`FramesOptions::png`] is off.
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
enum FrameKind {
    Page {
        query: MotionQuery,
        /// When `Some((page_index, step))`, this frame is in the settled hold phase
        /// and can reuse the cached settled PNG bytes for that `(page_index, step)`.
        settled_key: Option<(usize, u32)>,
    },
    Transition {
        /// Index into the precomputed `transitions` slice.
        transition_idx: usize,
        /// Eased progress evaluated from `CompiledTransition::easing`.
        eased_t: f64,
    },
}

impl FrameKind {
    fn settled_key(self) -> Option<(usize, u32)> {
        match self {
            Self::Page { settled_key, .. } => settled_key,
            Self::Transition { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct FrameSpec {
    frame_index: usize,
    page_index: usize,
    step: u32,
    time_sec: f64,
    fps: u32,
    kind: FrameKind,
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
    timeline: Vec<TimelineSegment>,
    events: Vec<super::frame_events::MotionEvent>,
}

/// One contiguous run of frames: a page transition or one build step,
/// including its settled hold. Lets a caller place sound on a step start.
#[derive(Serialize)]
struct TimelineSegment {
    /// 1-based page number.
    page: usize,
    page_id: String,
    /// `"transition"` (this page entering) or `"step"`.
    kind: &'static str,
    step: u32,
    /// 1-based number of the first frame, as in `frame_NNNNNN.png`.
    start_frame: usize,
    start_sec: f64,
    frames: usize,
}

/// The export frame rate: `requested` (`--fps`), else the first page `fps`,
/// else [`DEFAULT_FPS`]. Zero is an error, so frame export and a single-frame
/// preview always agree on the timeline.
fn resolve_fps(doc: &Document, requested: Option<u32>) -> Result<u32, PipelineError> {
    let fps = requested
        .or_else(|| doc.body.pages.first().and_then(|p| p.motion.fps))
        .unwrap_or(DEFAULT_FPS);
    if fps == 0 {
        return Err(PipelineError::new(
            "render.invalid_fps",
            "fps must be a positive integer (e.g. 30 or 60); fix --fps or the first page `fps`",
            2,
        ));
    }
    Ok(fps)
}

/// Group `schedule` into transition and step segments, in frame order.
fn timeline_segments(schedule: &[FrameSpec], doc: &Document, fps: u32) -> Vec<TimelineSegment> {
    let mut out: Vec<TimelineSegment> = Vec::new();
    for spec in schedule {
        let kind = match spec.kind {
            FrameKind::Page { .. } => "step",
            FrameKind::Transition { .. } => "transition",
        };
        if let Some(last) = out.last_mut()
            && last.page == spec.page_index + 1
            && last.kind == kind
            && last.step == spec.step
        {
            last.frames += 1;
            continue;
        }
        out.push(TimelineSegment {
            page: spec.page_index + 1,
            page_id: doc
                .body
                .pages
                .get(spec.page_index)
                .map(|p| p.id.clone())
                .unwrap_or_default(),
            kind,
            step: spec.step,
            start_frame: spec.frame_index + 1,
            start_sec: spec.frame_index as f64 / f64::from(fps.max(1)),
            frames: 1,
        });
    }
    out
}

/// Stream deterministic PNG frames for all pages (or 1-based `page`) in bounded
/// multi-core batches through `host.runner`.
///
/// Active motion intervals evaluate exact sub-step timestamps via
/// [`MotionQuery::StepProgress`]; settled hold frames reuse the cached settled
/// PNG bytes for `(page_index, step)` for exact byte-identity and high throughput.
pub fn render_frames(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    page: Option<usize>,
    opts: RenderOptions<'_>,
    frames_opts: FramesOptions,
    on_frame: &mut dyn FnMut(FrameOutput) -> ControlFlow<()>,
) -> Result<FramesSummary, PipelineError> {
    let watch = super::guard::LimitWatch::start(host, opts.limits)?;
    let stop = || watch.is_expired();
    let budget = watch.make_budget(&stop);
    let ResolvedParts {
        mut doc,
        policy,
        imports,
        mut diagnostics,
        import_diagnostics,
        import_files,
        has_text_sources,
    } = resolve_parts(
        host,
        src,
        opts.parsed,
        project_dir,
        opts.flags,
        opts.prepared,
    )?;
    let import_files = import_files.into_owned();

    let fps = match resolve_fps(&doc, frames_opts.fps) {
        Ok(fps) => fps,
        Err(e) => return Err(e.with_import_files(import_files)),
    };

    if has_text_sources {
        resolve_text_sources(host.fs, doc.to_mut(), project_dir, &mut diagnostics);
    }
    diagnostics.extend(import_diagnostics.iter().cloned());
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
    let img_sizes = image_sizes(&doc, Some(&imports), &assets);
    watch
        .charge_image_sizes(&budget, &img_sizes)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let prep = DocumentPrep::new_with_budget(
        &doc,
        opts.data,
        Some(&scene_imports),
        opts.token_overrides,
        opts.data_mode,
        opts.link_policy,
        &budget,
    )
    .with_image_sizes(img_sizes);
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let compiler = PageCompiler::new(&prep, &fonts);
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let indices: Vec<usize> = match page {
        Some(p) => vec![
            resolve_page_index(compiler.document(), p)
                .map_err(|e| e.with_import_files(import_files.clone()))?,
        ],
        None => {
            let page_count = compiler.page_count();
            if page_count == 0 {
                return Err(PipelineError::new(
                    "render.no_pages",
                    "document has no pages to render; add a page node",
                    2,
                )
                .with_import_files(import_files));
            }
            (0..page_count).collect()
        }
    };
    watch
        .check_pages(indices.len())
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    diagnostics.extend(govern_compile_diagnostics(
        compiler.document_diagnostics(),
        &policy,
    ));
    if Diagnostic::has_errors(&diagnostics) {
        return Err(PipelineError::blocked(diagnostics, 2).with_import_files(import_files));
    }

    // Build deterministic continuous frame schedule across all selected pages,
    // including cross-page transitions (`fade`, `slide`, `morph`) when declared.
    let resolved = prep.resolved();
    let fps_f = f64::from(fps);
    let frame_ms = 1000.0 / fps_f;
    let mut schedule: Vec<FrameSpec> = Vec::new();
    let mut transitions: Vec<PreparedTransition> = Vec::new();
    let mut prev_page_state: Option<(usize, MotionPlan)> = None;
    let mut events: Vec<super::frame_events::MotionEvent> = Vec::new();
    // Ideal clip time in seconds. Each segment ends at the frame nearest its
    // ideal end, so rounding never accumulates and the clip length barely
    // depends on the frame rate.
    let mut clip_sec = 0.0_f64;
    let frames_until = |end_sec: f64, emitted: usize| -> usize {
        ((end_sec * fps_f).round() as usize)
            .saturating_sub(emitted)
            .max(1)
    };

    let trans_ctx = TransitionRenderCtx {
        doc: compiler.document(),
        compiler: &compiler,
        fonts: &fonts,
        assets: &assets,
        policy: &policy,
        opts,
    };

    for &page_index in &indices {
        watch
            .check_budget(&budget)
            .map_err(|e| e.with_import_files(import_files.clone()))?;
        let Some(pg) = compiler.document().body.pages.get(page_index) else {
            continue;
        };
        let plan = compile_page_motion(pg, resolved);
        let auto_advance_ms = page_auto_advance_ms(compiler.document(), page_index);

        if let Some((prev_page_idx, ref prev_plan)) = prev_page_state
            && let Some(ref tr) = plan.transition
            && tr.kind != "cut"
            && tr.duration_ms > 0.0
        {
            let (prepared, trans_diags) = prepare_transition(
                trans_ctx,
                prev_page_idx,
                prev_plan,
                page_index,
                &plan,
                &tr.kind,
                (&watch, &budget),
            )
            .map_err(|e| e.with_import_files(import_files.clone()))?;
            diagnostics.extend(trans_diags);
            let transition_idx = transitions.len();
            transitions.push(prepared);

            clip_sec += tr.duration_ms / 1000.0;
            let trans_frames = frames_until(clip_sec, schedule.len());
            let sched_bytes =
                (trans_frames as u64).saturating_mul(std::mem::size_of::<FrameSpec>() as u64);
            if !budget.proceed() || !budget.charge(sched_bytes) {
                return Err(watch
                    .limit_error(budget.tripped().unwrap_or(zenith_core::BudgetTrip::Memory))
                    .with_import_files(import_files));
            }
            events.push(super::frame_events::transition_event(
                page_index,
                &pg.id,
                tr,
                schedule.len() as f64 / fps_f,
                (schedule.len() + trans_frames) as f64 / fps_f,
            ));
            for local_idx in 0..trans_frames {
                let frame_index = schedule.len();
                let u = ((local_idx as f64) + 0.5) / (trans_frames as f64);
                let eased_t = tr.easing.eval(u, tr.duration_ms);
                schedule.push(FrameSpec {
                    frame_index,
                    page_index,
                    step: 0,
                    time_sec: (frame_index as f64) / fps_f,
                    fps,
                    kind: FrameKind::Transition {
                        transition_idx,
                        eased_t,
                    },
                });
            }
        }

        let mut step_starts: BTreeMap<u32, f64> = BTreeMap::new();
        for step in 0..=plan.max_step {
            step_starts.insert(step, schedule.len() as f64 / fps_f);
            let active_ms = step_active_duration_ms(&plan, step);
            let hold_ms = step_hold_ms(compiler.document(), page_index, step);
            let step_total_sec =
                step_dwell_ms(active_ms, hold_ms, auto_advance_ms, frame_ms) / 1000.0;
            clip_sec += step_total_sec;
            let count = frames_until(clip_sec, schedule.len());
            let sched_bytes =
                (count as u64).saturating_mul(std::mem::size_of::<FrameSpec>() as u64);
            if !budget.proceed() || !budget.charge(sched_bytes) {
                return Err(watch
                    .limit_error(budget.tripped().unwrap_or(zenith_core::BudgetTrip::Memory))
                    .with_import_files(import_files));
            }
            for local_idx in 0..count {
                let frame_index = schedule.len();
                let local_t_ms = (local_idx as f64) * 1000.0 / fps_f;
                let (query, settled_key) = if step == 0 || local_t_ms >= active_ms {
                    (MotionQuery::Step(step), Some((page_index, step)))
                } else {
                    (
                        MotionQuery::StepProgress {
                            step,
                            t_ms: local_t_ms,
                        },
                        None,
                    )
                };
                schedule.push(FrameSpec {
                    frame_index,
                    page_index,
                    step,
                    time_sec: (frame_index as f64) / fps_f,
                    fps,
                    kind: FrameKind::Page { query, settled_key },
                });
            }
        }

        if !plan.steps.is_empty() || !plan.cameras.is_empty() {
            let cameras = compiler.camera_targets(page_index);
            events.extend(super::frame_events::page_events(
                super::frame_events::PageEvents {
                    page_index,
                    page_id: &pg.id,
                    plan: &plan,
                    step_starts: &step_starts,
                    boxes: &compiler.compiled_boxes(page_index),
                    cameras: &cameras,
                },
            ));
        }
        prev_page_state = Some((page_index, plan));
    }

    let planned_frames = schedule.len();
    let timeline = timeline_segments(&schedule, compiler.document(), fps);
    let batch_size = frames_opts.batch_size.max(1);
    let mut emitted_frames = 0_usize;
    let mut first_w = 0_u32;
    let mut first_h = 0_u32;
    let mut cancelled = false;
    // Cache settled hold frames by `(page_index, step)` so identical hold frames
    // are rasterized once and streamed deterministically. A step's frames are
    // contiguous, so the cache keeps only the newest step's frame.
    let mut settled_cache: BTreeMap<(usize, u32), FrameOutput> = BTreeMap::new();
    let mut seen_diag_keys: BTreeMap<(usize, u32), ()> = BTreeMap::new();

    for chunk in schedule.chunks(batch_size) {
        watch
            .check_budget(&budget)
            .map_err(|e| e.with_import_files(import_files.clone()))?;
        let mut to_render: Vec<FrameSpec> = Vec::new();
        for &spec in chunk {
            if let Some(key) = spec.kind.settled_key()
                && (settled_cache.contains_key(&key)
                    || to_render.iter().any(|s| s.kind.settled_key() == Some(key)))
            {
                continue;
            }
            to_render.push(spec);
        }

        let rendered: Vec<Result<(FrameOutput, Vec<Diagnostic>), PipelineError>> =
            map_slice(host.runner, &to_render, |spec| {
                if !budget.proceed() {
                    return Err(watch
                        .limit_error(budget.tripped().unwrap_or(zenith_core::BudgetTrip::Time)));
                }
                rasterize_single_frame(
                    trans_ctx,
                    &transitions,
                    *spec,
                    frames_opts.png,
                    &watch,
                    &budget,
                )
            });

        let mut rendered_by_idx: BTreeMap<usize, FrameOutput> = BTreeMap::new();
        for (spec, item) in to_render.into_iter().zip(rendered) {
            let (frame, frame_diags) =
                item.map_err(|e| e.with_import_files(import_files.clone()))?;
            if seen_diag_keys
                .insert((spec.page_index, spec.step), ())
                .is_none()
            {
                diagnostics.extend(frame_diags);
            }
            if let Some(key) = spec.kind.settled_key() {
                settled_cache.insert(key, frame.clone());
            }
            rendered_by_idx.insert(spec.frame_index, frame);
        }

        for &spec in chunk {
            let frame = if let Some(f) = rendered_by_idx.remove(&spec.frame_index) {
                f
            } else if let Some(key) = spec.kind.settled_key()
                && let Some(cached) = settled_cache.get(&key)
            {
                FrameOutput {
                    frame_index: spec.frame_index,
                    page_index: spec.page_index,
                    step: spec.step,
                    time_sec: spec.time_sec,
                    ..cached.clone()
                }
            } else {
                continue;
            };

            if emitted_frames == 0 {
                first_w = frame.width;
                first_h = frame.height;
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
        // Later chunks reuse at most the last step of this chunk.
        let last_key = chunk.last().and_then(|spec| spec.kind.settled_key());
        settled_cache.retain(|key, _| Some(*key) == last_key);
    }

    let diagnostics = Diagnostic::dedup(diagnostics);
    if Diagnostic::has_errors(&diagnostics) {
        return Err(PipelineError::blocked(diagnostics, 2).with_import_files(import_files));
    }

    let manifest = FramesManifest {
        format: "zenith-frames-v1",
        fps,
        emitted_frames,
        planned_frames,
        width: first_w,
        height: first_h,
        cancelled,
        timeline,
        events,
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
        fps,
        width: first_w,
        height: first_h,
        cancelled,
        manifest_json,
        diagnostics,
        import_files,
    })
}

/// Render a single deterministic frame for 1-based `page` at `step` or
/// continuous `time_sec` mapped against the page's compiled [`MotionPlan`].
pub fn render_frame_at(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    page: usize,
    step: Option<u32>,
    time_sec: Option<f64>,
    opts: RenderOptions<'_>,
) -> Result<SingleFrameArtifact, PipelineError> {
    let watch = super::guard::LimitWatch::start(host, opts.limits)?;
    let stop = || watch.is_expired();
    let budget = watch.make_budget(&stop);
    let ResolvedParts {
        mut doc,
        policy,
        imports,
        mut diagnostics,
        import_diagnostics,
        import_files,
        has_text_sources,
    } = resolve_parts(
        host,
        src,
        opts.parsed,
        project_dir,
        opts.flags,
        opts.prepared,
    )?;
    let import_files = import_files.into_owned();

    if has_text_sources {
        resolve_text_sources(host.fs, doc.to_mut(), project_dir, &mut diagnostics);
    }
    diagnostics.extend(import_diagnostics.iter().cloned());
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
    let img_sizes = image_sizes(&doc, Some(&imports), &assets);
    watch
        .charge_image_sizes(&budget, &img_sizes)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let prep = DocumentPrep::new_with_budget(
        &doc,
        opts.data,
        Some(&scene_imports),
        opts.token_overrides,
        opts.data_mode,
        opts.link_policy,
        &budget,
    )
    .with_image_sizes(img_sizes);
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let compiler = PageCompiler::new(&prep, &fonts);
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let page_index = resolve_page_index(compiler.document(), page)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    diagnostics.extend(govern_compile_diagnostics(
        compiler.document_diagnostics(),
        &policy,
    ));

    let resolved = prep.resolved();
    let plan = compiler
        .document()
        .body
        .pages
        .get(page_index)
        .map(|pg| compile_page_motion(pg, resolved));
    let max_step = plan.as_ref().map_or(0, |p| p.max_step);
    let fps = resolve_fps(compiler.document(), None)?;

    let (chosen_step, query) = if let Some(s) = step {
        let clamped = s.min(max_step);
        if let Some(t) = time_sec {
            (
                clamped,
                MotionQuery::StepProgress {
                    step: clamped,
                    t_ms: (t.max(0.0)) * 1000.0,
                },
            )
        } else {
            (clamped, MotionQuery::Step(clamped))
        }
    } else if let Some(t) = time_sec
        && let Some(ref p) = plan
    {
        let auto_advance_ms = page_auto_advance_ms(compiler.document(), page_index);
        let frame_ms = 1000.0 / f64::from(fps);
        let mut rem_ms = t.max(0.0) * 1000.0;
        let mut found = (max_step, MotionQuery::Step(max_step));
        for s in 0..=max_step {
            let active_ms = step_active_duration_ms(p, s);
            let total_ms = step_dwell_ms(
                active_ms,
                step_hold_ms(compiler.document(), page_index, s),
                auto_advance_ms,
                frame_ms,
            );
            if rem_ms < total_ms {
                let q = if s == 0 || rem_ms >= active_ms {
                    MotionQuery::Step(s)
                } else {
                    MotionQuery::StepProgress {
                        step: s,
                        t_ms: rem_ms,
                    }
                };
                found = (s, q);
                break;
            }
            rem_ms -= total_ms;
        }
        found
    } else {
        (max_step, MotionQuery::Step(max_step))
    };

    let spec = FrameSpec {
        frame_index: 0,
        page_index,
        step: chosen_step,
        time_sec: time_sec.unwrap_or(0.0).max(0.0),
        fps,
        kind: FrameKind::Page {
            query,
            settled_key: None,
        },
    };
    let trans_ctx = TransitionRenderCtx {
        doc: compiler.document(),
        compiler: &compiler,
        fonts: &fonts,
        assets: &assets,
        policy: &policy,
        opts,
    };
    let (frame, frame_diags) = rasterize_single_frame(trans_ctx, &[], spec, true, &watch, &budget)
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
    ctx: TransitionRenderCtx<'_>,
    transitions: &[PreparedTransition],
    spec: FrameSpec,
    png: bool,
    watch: &super::guard::LimitWatch<'_>,
    budget: &zenith_core::RenderBudget<'_>,
) -> Result<(FrameOutput, Vec<Diagnostic>), PipelineError> {
    watch.check_budget(budget)?;
    match spec.kind {
        FrameKind::Page { query, .. } => {
            let compile_opts = CompileOptions {
                emit_node_groups: false,
                motion_query: Some(query),
            };
            let compiled = compile_local_for_render_with_options(
                ctx.doc,
                ctx.compiler,
                spec.page_index,
                ctx.opts,
                compile_opts,
            );
            watch.check_budget(budget)?;
            let governed = govern_compile_diagnostics(compiled.diagnostics, ctx.policy);
            let image = render_image_with_budget(
                &compiled.scene,
                ctx.opts.scale,
                ctx.fonts,
                ctx.assets,
                FRAME_RASTER,
                budget,
            )
            .map_err(|e| {
                if e.is_budget_exceeded() || budget.tripped().is_some() {
                    return watch
                        .limit_error(budget.tripped().unwrap_or(zenith_core::BudgetTrip::Time));
                }
                PipelineError::new(
                    "render.frame_failed",
                    format!("frame {} rasterization failed: {e}", spec.frame_index),
                    2,
                )
            })?;
            watch.check_budget(budget)?;
            Ok((frame_output(spec, image, png)?, governed))
        }
        FrameKind::Transition {
            transition_idx,
            eased_t,
        } => {
            let prepared = transitions.get(transition_idx).ok_or_else(|| {
                PipelineError::new(
                    "render.frame_failed",
                    format!(
                        "missing prepared transition {transition_idx} for frame {}",
                        spec.frame_index
                    ),
                    2,
                )
            })?;
            let image = rasterize_transition_frame(
                ctx,
                prepared,
                eased_t,
                spec.frame_index,
                (watch, budget),
            )?;
            Ok((frame_output(spec, image, png)?, Vec::new()))
        }
    }
}

/// The output of one rasterized frame, with PNG bytes when `png` is on.
fn frame_output(
    spec: FrameSpec,
    image: RasterImage,
    png: bool,
) -> Result<FrameOutput, PipelineError> {
    let png_bytes = if png {
        encode_png(&image).map_err(|e| {
            PipelineError::new(
                "render.frame_encode_failed",
                format!("frame {} PNG encoding failed: {e}", spec.frame_index),
                2,
            )
        })?
    } else {
        Vec::new()
    };
    Ok(FrameOutput {
        frame_index: spec.frame_index,
        page_index: spec.page_index,
        step: spec.step,
        time_sec: spec.time_sec,
        fps: spec.fps,
        width: image.width,
        height: image.height,
        rgba: image.rgba,
        png: png_bytes,
    })
}
