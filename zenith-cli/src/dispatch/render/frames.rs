//! Streaming PNG frame-sequence (`--frames`) and `--pipe-ffmpeg` dispatch.

use std::io::Write;
use std::ops::ControlFlow;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use zenith_pipeline::{FramesOptions, FramesSummary, PipelineError, RenderOptions, render_frames};

/// Stream deterministic PNG frames to `frames_dir` (writing `frame_000001.png`
/// .. + `manifest.json`) and/or pipe directly into user-installed `ffmpeg`.
pub(super) fn stream_frames_output(
    src: &str,
    project_dir: Option<&Path>,
    page: Option<usize>,
    opts: RenderOptions<'_>,
    fps: u32,
    frames_dir: Option<&Path>,
    pipe_ffmpeg: Option<&Path>,
) -> Result<FramesSummary, PipelineError> {
    if let Some(dir) = frames_dir {
        std::fs::create_dir_all(dir).map_err(|e| {
            PipelineError::new(
                "render.frames_mkdir_failed",
                format!("could not create frames directory '{}': {e}", dir.display()),
                2,
            )
        })?;
    }

    let mut ffmpeg_child: Option<Child> = if let Some(mp4_out) = pipe_ffmpeg {
        let child = Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "image2pipe",
                "-vcodec",
                "png",
                "-r",
                &fps.to_string(),
                "-i",
                "-",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(mp4_out)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                PipelineError::new(
                    "render.ffmpeg_spawn_failed",
                    format!(
                        "failed to spawn `ffmpeg` for '{}': {e}; install ffmpeg on PATH",
                        mp4_out.display()
                    ),
                    2,
                )
            })?;
        Some(child)
    } else {
        None
    };

    let mut io_error: Option<PipelineError> = None;
    let frames_opts = FramesOptions {
        fps,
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
            if let Some(child) = ffmpeg_child.as_mut()
                && let Some(stdin) = child.stdin.as_mut()
                && let Err(e) = stdin.write_all(&frame.png)
            {
                io_error = Some(PipelineError::new(
                    "render.ffmpeg_pipe_failed",
                    format!(
                        "ffmpeg stdin write failed on frame {}: {e}",
                        frame.frame_index + 1
                    ),
                    2,
                ));
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        },
    )?;

    if let Some(mut child) = ffmpeg_child {
        drop(child.stdin.take());
        let status = child.wait().map_err(|e| {
            PipelineError::new(
                "render.ffmpeg_wait_failed",
                format!("failed waiting on ffmpeg process: {e}"),
                2,
            )
        })?;
        if let Some(err) = io_error {
            return Err(err);
        }
        if !status.success() {
            return Err(PipelineError::new(
                "render.ffmpeg_failed",
                format!("ffmpeg exited with status {status}"),
                2,
            ));
        }
    } else if let Some(err) = io_error {
        return Err(err);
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
