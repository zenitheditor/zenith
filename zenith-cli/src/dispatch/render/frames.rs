//! Streaming PNG frame-sequence (`--frames`) and native video (`--video`)
//! dispatch.

use std::ops::ControlFlow;
use std::path::Path;

use zenith_pipeline::{FramesOptions, FramesSummary, PipelineError, RenderOptions, render_frames};

use super::video::{VideoRequest, VideoSink};

/// Where a frame stream goes.
#[derive(Debug, Clone)]
pub(super) struct FrameSinks<'a> {
    /// `--fps`; `None` uses the document's first page `fps`.
    pub fps: Option<u32>,
    pub frames_dir: Option<&'a Path>,
    pub video: Option<VideoRequest>,
}

/// Stream deterministic frames to `frames_dir` (writing `frame_000001.png` ..
/// and `manifest.json`) and/or encode them to a video file.
pub(super) fn stream_frames_output(
    src: &str,
    project_dir: Option<&Path>,
    page: Option<usize>,
    opts: RenderOptions<'_>,
    sinks: FrameSinks<'_>,
) -> Result<FramesSummary, PipelineError> {
    let FrameSinks {
        fps,
        frames_dir,
        video,
    } = sinks;
    let mut created_dir = false;
    let mut video = video.map(VideoSink::new);
    let mut io_error: Option<PipelineError> = None;
    let frames_opts = FramesOptions {
        fps,
        png: frames_dir.is_some(),
        ..FramesOptions::default()
    };

    let summary = render_frames(
        crate::native::host(),
        src,
        project_dir,
        page,
        opts,
        frames_opts,
        &mut |frame| {
            if let Some(dir) = frames_dir {
                if !created_dir {
                    if let Err(e) = std::fs::create_dir_all(dir) {
                        io_error = Some(PipelineError::new(
                            "render.frames_mkdir_failed",
                            format!("could not create frames directory '{}': {e}", dir.display()),
                            2,
                        ));
                        return ControlFlow::Break(());
                    }
                    created_dir = true;
                }
                let file = dir.join(format!("frame_{:06}.png", frame.frame_index + 1));
                if let Err(e) = std::fs::write(&file, &frame.png) {
                    io_error = Some(PipelineError::new(
                        "render.frame_write_failed",
                        format!("could not write frame '{}': {e}", file.display()),
                        2,
                    ));
                    return ControlFlow::Break(());
                }
            }
            if let Some(sink) = video.as_mut()
                && let Err(e) = sink.push(&frame)
            {
                io_error = Some(e);
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        },
    )?;

    if let Some(err) = io_error {
        return Err(err);
    }
    if let Some(sink) = video {
        let path = sink.path().to_path_buf();
        sink.finish().inspect_err(|_| {
            let _ = std::fs::remove_file(&path);
        })?;
    }

    if let Some(dir) = frames_dir {
        let manifest_path = dir.join("manifest.json");
        std::fs::write(&manifest_path, &summary.manifest_json).map_err(|e| {
            PipelineError::new(
                "render.manifest_write_failed",
                format!("could not write '{}': {e}", manifest_path.display()),
                2,
            )
        })?;
    }

    Ok(summary)
}
