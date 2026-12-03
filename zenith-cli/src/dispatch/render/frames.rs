//! Streaming PNG frame-sequence (`--frames`) and `--pipe-ffmpeg` dispatch.

use std::io::{Read, Write};
use std::ops::ControlFlow;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;

use zenith_pipeline::{FramesOptions, FramesSummary, PipelineError, RenderOptions, render_frames};

const STDERR_CAP: usize = 8192;

/// Drop guard ensuring a spawned `ffmpeg` child is always terminated and reaped
/// even if an early error occurs.
struct FfmpegProcess {
    child: Child,
    stderr_thread: Option<JoinHandle<String>>,
    reaped: bool,
}

impl FfmpegProcess {
    fn spawn(mp4_out: &Path, fps: u32) -> Result<Self, PipelineError> {
        let mut child = Command::new("ffmpeg")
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
                "-vf",
                "pad=ceil(iw/2)*2:ceil(ih/2)*2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(mp4_out)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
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

        let stderr_thread = child.stderr.take().map(|mut err_pipe| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0_u8; 1024];
                while let Ok(n) = err_pipe.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    if let Some(slice) = chunk.get(..n) {
                        buf.extend_from_slice(slice);
                        if buf.len() > STDERR_CAP {
                            let excess = buf.len() - STDERR_CAP;
                            buf.drain(..excess);
                        }
                    }
                }
                String::from_utf8_lossy(&buf).trim().to_owned()
            })
        });

        Ok(Self {
            child,
            stderr_thread,
            reaped: false,
        })
    }

    fn write_frame(&mut self, png: &[u8]) -> std::io::Result<()> {
        if let Some(stdin) = self.child.stdin.as_mut() {
            stdin.write_all(png)?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<(), PipelineError> {
        drop(self.child.stdin.take());
        let status = self.child.wait().map_err(|e| {
            PipelineError::new(
                "render.ffmpeg_wait_failed",
                format!("failed waiting on ffmpeg process: {e}"),
                2,
            )
        })?;
        self.reaped = true;
        let stderr_tail = self
            .stderr_thread
            .take()
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        if !status.success() {
            let detail = if stderr_tail.is_empty() {
                format!("ffmpeg exited with status {status}")
            } else {
                format!("ffmpeg exited with status {status}: {stderr_tail}")
            };
            return Err(PipelineError::new("render.ffmpeg_failed", detail, 2));
        }
        Ok(())
    }
}

impl Drop for FfmpegProcess {
    fn drop(&mut self) {
        if !self.reaped {
            drop(self.child.stdin.take());
            let _ = self.child.kill();
            let _ = self.child.wait();
            if let Some(h) = self.stderr_thread.take() {
                let _ = h.join();
            }
        }
    }
}

/// Stream deterministic PNG frames to `frames_dir` (writing `frame_000001.png`
/// .. + `manifest.json`) and/or pipe lazily into user-installed `ffmpeg`.
pub(super) fn stream_frames_output(
    src: &str,
    project_dir: Option<&Path>,
    page: Option<usize>,
    opts: RenderOptions<'_>,
    fps: Option<u32>,
    frames_dir: Option<&Path>,
    pipe_ffmpeg: Option<&Path>,
) -> Result<FramesSummary, PipelineError> {
    let mut created_dir = false;
    let mut ffmpeg: Option<FfmpegProcess> = None;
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
            if let Some(mp4_out) = pipe_ffmpeg {
                if ffmpeg.is_none() {
                    match FfmpegProcess::spawn(mp4_out, frame.fps) {
                        Ok(proc) => ffmpeg = Some(proc),
                        Err(err) => {
                            io_error = Some(err);
                            return ControlFlow::Break(());
                        }
                    }
                }
                if let Some(proc) = ffmpeg.as_mut()
                    && let Err(e) = proc.write_frame(&frame.png)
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
            }
            ControlFlow::Continue(())
        },
    )?;

    if let Some(err) = io_error {
        return Err(err);
    }
    if let Some(proc) = ffmpeg {
        proc.finish()?;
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
