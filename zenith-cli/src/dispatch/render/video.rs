//! Native video encode of rendered frames (`--video OUT.mp4|.mkv`) through
//! vidr: RGBA to BT.709 NV12 on numr, an H.264, HEVC, or AV1 encoder, and a
//! one-pass MP4 or Matroska mux. No external program runs.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

use numr::dtype::DType;
use numr::ops::{ChromaSiting, ColorMatrix, ColorRange, ConvLayout, YuvSpec};
use numr::runtime::Runtime;
use numr::tensor::Tensor;
use vidr::Rational;
use vidr::encode::{
    ChromaLocation, ColorFacts, EncodeCodec, EncodeConfig, EncodeFrame, EncodedPacket, Encoder,
    PixelFormat, Preset, RateControl,
};
use vidr::frame::from_rgb;
use vidr::media::{OutputKind, OutputMux, VideoOutput};
use zenith_pipeline::{FrameOutput, PipelineError};

use crate::cli::{VideoCodecArg as VideoCodec, VideoEncoderArg as VideoEncoder};

/// H.273 code point 1: BT.709 matrix, transfer, and primaries.
const BT709: u8 = 1;

fn vidr_codec(codec: VideoCodec) -> EncodeCodec {
    match codec {
        VideoCodec::H264 => EncodeCodec::H264,
        VideoCodec::Hevc => EncodeCodec::Hevc,
        VideoCodec::Av1 => EncodeCodec::Av1,
    }
}

/// The default `--cq` of `codec` and the largest it takes.
pub(super) fn cq_range(codec: VideoCodec) -> (u8, u8) {
    match codec {
        VideoCodec::H264 | VideoCodec::Hevc => (18, 51),
        VideoCodec::Av1 => (24, 63),
    }
}

/// What `--video` asked for.
#[derive(Debug, Clone)]
pub(super) struct VideoRequest {
    pub path: PathBuf,
    pub codec: VideoCodec,
    pub encoder: VideoEncoder,
    /// Constant quality, lower is better.
    pub cq: u8,
}

fn video_error(code: &str, message: String) -> PipelineError {
    PipelineError::new(code, message, 2)
}

/// The sibling file an encode writes before it succeeds: `.<name>.partial`.
/// A finished encode renames it over `path`, so a failed one never replaces
/// an existing file.
fn partial_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(|| "video".into(), |n| n.to_string_lossy().into_owned());
    path.with_file_name(format!(".{name}.partial"))
}

/// A running encode on numr runtime `R`.
struct Stream<R: Runtime<DType = DType>> {
    request: VideoRequest,
    device: R::Device,
    encoder: Box<dyn Encoder<R>>,
    /// Source frame dimensions from the first pushed frame.
    source_width: u32,
    source_height: u32,
    /// Even coded size: odd page sizes repeat their last column or row.
    width: usize,
    height: usize,
    time_base: Rational,
    /// Reused `[1, H, W, 3]` F32 RGB staging buffer across frames.
    rgb_scratch: Vec<f32>,
    /// Packets that arrived before the first config record.
    pending: Vec<EncodedPacket>,
    mux: Option<OutputMux<File>>,
    frames: i64,
}

impl<R: Runtime<DType = DType>> Stream<R>
where
    R::Client: numr::ops::ColorOps<R>,
{
    fn push(&mut self, frame: &FrameOutput) -> Result<(), PipelineError> {
        if (frame.width, frame.height) != (self.source_width, self.source_height) {
            return Err(video_error(
                "render.video_size_mismatch",
                format!(
                    "frame {}: size {}x{} does not match {}x{}; `--video` requires uniform page sizes",
                    frame.frame_index + 1,
                    frame.width,
                    frame.height,
                    self.source_width,
                    self.source_height,
                ),
            ));
        }
        let rgb = rgb_tensor::<R>(
            frame,
            self.width,
            self.height,
            &self.device,
            &mut self.rgb_scratch,
        )?;
        let client = R::default_client(&self.device);
        let spec = YuvSpec::new(ColorMatrix::Bt709, ColorRange::Limited, ChromaSiting::Left);
        let planes =
            from_rgb(&client, &rgb, &spec, PixelFormat::Nv12, ConvLayout::Nhwc).map_err(|e| {
                video_error(
                    "render.video_convert_failed",
                    format!("frame {}: RGB to NV12 failed: {e}", frame.frame_index + 1),
                )
            })?;
        self.encoder
            .send(&EncodeFrame::from(&planes), self.frames, 1)
            .map_err(|e| {
                video_error(
                    "render.video_encode_failed",
                    format!("frame {}: encode failed: {e}", frame.frame_index + 1),
                )
            })?;
        self.frames += 1;
        self.drain()
    }

    fn drain(&mut self) -> Result<(), PipelineError> {
        while let Some(packet) = self.encoder.receive() {
            self.pending.push(packet);
        }
        if self.mux.is_none() {
            let Some(record) = self.encoder.config_record() else {
                return Ok(());
            };
            self.mux = Some(self.start(record.to_vec())?);
        }
        if let Some(mux) = self.mux.as_mut() {
            for packet in self.pending.drain(..) {
                mux.write_video(&packet).map_err(|e| {
                    video_error("render.video_mux_failed", format!("mux failed: {e}"))
                })?;
            }
        }
        Ok(())
    }

    fn start(&self, record: Vec<u8>) -> Result<OutputMux<File>, PipelineError> {
        let path = &self.request.path;
        let partial = partial_path(path);
        let kind = OutputKind::from_path(path).map_err(|e| {
            video_error(
                "render.video_container",
                format!(
                    "'{}': {e}; use a `.mp4` or `.mkv` path for --video",
                    path.display()
                ),
            )
        })?;
        if let Some(parent) = partial.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                video_error(
                    "render.video_write_failed",
                    format!("could not create '{}': {e}", parent.display()),
                )
            })?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&partial)
            .map_err(|e| {
                video_error(
                    "render.video_write_failed",
                    format!("could not create '{}': {e}", partial.display()),
                )
            })?;
        let mut video = VideoOutput::new(
            vidr_codec(self.request.codec),
            record,
            self.width as u32,
            self.height as u32,
            self.time_base,
        );
        video.colour = bt709_facts();
        OutputMux::start_video(file, kind, video).map_err(|e| {
            video_error(
                "render.video_mux_failed",
                format!("could not start '{}': {e}", path.display()),
            )
        })
    }

    fn finish(mut self) -> Result<(), PipelineError> {
        self.encoder
            .flush()
            .map_err(|e| video_error("render.video_encode_failed", format!("flush failed: {e}")))?;
        self.drain()?;
        let Some(mux) = self.mux else {
            return Err(video_error(
                "render.video_encode_failed",
                "the encoder returned no packet; render at least one frame".to_owned(),
            ));
        };
        mux.finish().map(drop).map_err(|e| {
            video_error(
                "render.video_mux_failed",
                format!("could not finish '{}': {e}", self.request.path.display()),
            )
        })?;
        let path = &self.request.path;
        std::fs::rename(partial_path(path), path).map_err(|e| {
            video_error(
                "render.video_write_failed",
                format!("could not write '{}': {e}", path.display()),
            )
        })
    }
}

fn bt709_facts() -> ColorFacts {
    ColorFacts {
        matrix_coefficients: BT709,
        transfer_characteristics: BT709,
        colour_primaries: BT709,
        full_range: false,
        chroma_location: Some(ChromaLocation::Left),
    }
}

/// `frame` as `[1, H, W, 3]` F32 RGB in `0..=1`, composited over black and
/// padded to the even coded size by repeating the last column and row.
fn rgb_tensor<R: Runtime<DType = DType>>(
    frame: &FrameOutput,
    width: usize,
    height: usize,
    device: &R::Device,
    rgb: &mut Vec<f32>,
) -> Result<Tensor<R>, PipelineError> {
    let (fw, fh) = (frame.width as usize, frame.height as usize);
    rgb.clear();
    rgb.reserve(width * height * 3);
    for y in 0..height {
        let sy = y.min(fh.saturating_sub(1));
        for x in 0..width {
            let sx = x.min(fw.saturating_sub(1));
            let at = (sy * fw + sx) * 4;
            let [r, g, b, a] = frame
                .rgba
                .get(at..at + 4)
                .and_then(|s| <[u8; 4]>::try_from(s).ok())
                .unwrap_or([0, 0, 0, 0]);
            let a = f32::from(a) / 255.0;
            rgb.extend_from_slice(&[
                f32::from(r) / 255.0 * a,
                f32::from(g) / 255.0 * a,
                f32::from(b) / 255.0 * a,
            ]);
        }
    }
    Tensor::<R>::from_slice(rgb, &[1, height, width, 3], device).map_err(|e| {
        video_error(
            "render.video_convert_failed",
            format!("frame {}: RGB tensor failed: {e}", frame.frame_index + 1),
        )
    })
}

fn config(request: &VideoRequest, width: usize, height: usize, fps: u32) -> EncodeConfig {
    let rate = Rational::new(i64::from(fps), 1).unwrap_or(Rational::ZERO);
    let base = Rational::new(1, u64::from(fps)).unwrap_or(Rational::ZERO);
    let mut config = EncodeConfig::new(
        vidr_codec(request.codec),
        width as u32,
        height as u32,
        PixelFormat::Nv12,
        rate,
        base,
    );
    config.preset = Preset::P5;
    config.rate_control = RateControl::VbrQuality { cq: request.cq };
    config.gop_length = fps.saturating_mul(2).max(1);
    config.color = bt709_facts();
    config
}

/// A video encode, opened at the first frame once its size and fps are known.
pub(super) struct VideoSink {
    request: VideoRequest,
    stream: Option<AnyStream>,
    /// Set once the finished file replaced the request path.
    done: bool,
}

impl Drop for VideoSink {
    /// A failed or abandoned encode removes its partial file.
    fn drop(&mut self) {
        if !self.done {
            // Close the mux file handle before removing `.partial` on Windows.
            self.stream = None;
            let _ = std::fs::remove_file(partial_path(&self.request.path));
        }
    }
}

enum AnyStream {
    Cpu(Stream<numr::runtime::cpu::CpuRuntime>),
    #[cfg(feature = "nvenc")]
    Cuda(Stream<numr::runtime::cuda::CudaRuntime>),
}

impl VideoSink {
    pub(super) fn new(request: VideoRequest) -> Self {
        Self {
            request,
            stream: None,
            done: false,
        }
    }

    /// Encode one frame, opening the encoder on the first.
    pub(super) fn push(&mut self, frame: &FrameOutput) -> Result<(), PipelineError> {
        if self.stream.is_none() {
            self.stream = Some(self.open(frame)?);
        }
        match self.stream.as_mut() {
            Some(AnyStream::Cpu(s)) => s.push(frame),
            #[cfg(feature = "nvenc")]
            Some(AnyStream::Cuda(s)) => s.push(frame),
            None => Ok(()),
        }
    }

    /// Flush the encoder, finish the file, and move it to the request path.
    pub(super) fn finish(mut self) -> Result<(), PipelineError> {
        let result = match self.stream.take() {
            Some(AnyStream::Cpu(s)) => s.finish(),
            #[cfg(feature = "nvenc")]
            Some(AnyStream::Cuda(s)) => s.finish(),
            None => Err(video_error(
                "render.video_encode_failed",
                "no frame was rendered".to_owned(),
            )),
        };
        self.done = result.is_ok();
        result
    }

    fn open(&self, frame: &FrameOutput) -> Result<AnyStream, PipelineError> {
        let width = (frame.width as usize).next_multiple_of(2);
        let height = (frame.height as usize).next_multiple_of(2);
        let config = config(&self.request, width, height, frame.fps.max(1));
        let time_base = config.time_base;
        match self.request.encoder {
            VideoEncoder::Cpu => {
                let encoder = cpu_encoder(self.request.codec, config)?;
                Ok(AnyStream::Cpu(Stream {
                    request: self.request.clone(),
                    device: numr::runtime::cpu::CpuDevice::new(),
                    encoder,
                    source_width: frame.width,
                    source_height: frame.height,
                    width,
                    height,
                    time_base,
                    rgb_scratch: Vec::with_capacity(width * height * 3),
                    pending: Vec::new(),
                    mux: None,
                    frames: 0,
                }))
            }
            VideoEncoder::Nvenc => nvenc_stream(
                &self.request,
                config,
                width,
                height,
                frame.width,
                frame.height,
            ),
        }
    }
}

type CpuEncoder = Box<dyn Encoder<numr::runtime::cpu::CpuRuntime>>;

fn cpu_encoder(codec: VideoCodec, config: EncodeConfig) -> Result<CpuEncoder, PipelineError> {
    let failed = |e: vidr::EncodeError| {
        video_error(
            "render.video_encoder_failed",
            format!("could not open the {codec:?} encoder: {e}"),
        )
    };
    match codec {
        VideoCodec::H264 => Ok(Box::new(
            vidr::encode::openh264::Openh264Encoder::new(config).map_err(failed)?,
        )),
        VideoCodec::Av1 => Ok(Box::new(
            vidr::encode::rav1r::Rav1rEncoder::new(config).map_err(failed)?,
        )),
        VideoCodec::Hevc => Err(video_error(
            "render.video_encoder_failed",
            "HEVC has no CPU encoder; use `--codec h264` or `--codec av1`, or `--encoder nvenc`"
                .to_owned(),
        )),
    }
}

#[cfg(feature = "nvenc")]
fn nvenc_stream(
    request: &VideoRequest,
    config: EncodeConfig,
    width: usize,
    height: usize,
    source_width: u32,
    source_height: u32,
) -> Result<AnyStream, PipelineError> {
    use numr::runtime::cuda::{CudaDevice, CudaRuntime};
    let device = CudaDevice::new(0);
    let client = CudaRuntime::default_client(&device);
    let encoder = vidr::encode::nvenc::NvencEncoder::new(&client, config).map_err(|e| {
        video_error(
            "render.video_encoder_failed",
            format!("could not open NVENC: {e}; use `--encoder cpu`"),
        )
    })?;
    Ok(AnyStream::Cuda(Stream {
        request: request.clone(),
        device,
        encoder: Box::new(encoder),
        source_width,
        source_height,
        width,
        height,
        time_base: config.time_base,
        rgb_scratch: Vec::with_capacity(width * height * 3),
        pending: Vec::new(),
        mux: None,
        frames: 0,
    }))
}

#[cfg(not(feature = "nvenc"))]
fn nvenc_stream(
    _request: &VideoRequest,
    _config: EncodeConfig,
    _width: usize,
    _height: usize,
    _source_width: u32,
    _source_height: u32,
) -> Result<AnyStream, PipelineError> {
    Err(video_error(
        "render.video_encoder_failed",
        "this zenith build has no NVENC; rebuild with `--features nvenc` or use `--encoder cpu`"
            .to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn test_request(path: PathBuf) -> VideoRequest {
        VideoRequest {
            path,
            codec: VideoCodec::H264,
            encoder: VideoEncoder::Cpu,
            cq: 18,
        }
    }

    fn solid_frame(frame_index: usize, width: u32, height: u32, rgba: [u8; 4]) -> FrameOutput {
        let mut buf = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            buf.extend_from_slice(&rgba);
        }
        FrameOutput {
            frame_index,
            page_index: 0,
            step: 0,
            time_sec: frame_index as f64 / 10.0,
            fps: 10,
            width,
            height,
            rgba: buf,
            png: Vec::new(),
        }
    }

    #[test]
    fn drop_removes_partial_file() {
        let dir = TempDir::new().expect("tempdir");
        let out = dir.path().join("out.mp4");
        let partial = partial_path(&out);
        let mut sink = VideoSink::new(test_request(out.clone()));
        for i in 0..4 {
            sink.push(&solid_frame(i, 64, 36, [255, 0, 0, 255]))
                .expect("push frame");
            if partial.exists() {
                break;
            }
        }
        assert!(partial.exists(), "expected partial file before drop");
        drop(sink);
        assert!(!partial.exists(), "drop must remove partial file");
        assert!(!out.exists());
    }

    #[test]
    fn start_creates_nested_parent_directories() {
        let dir = TempDir::new().expect("tempdir");
        let out = dir.path().join("nested/sub/out.mp4");
        let mut sink = VideoSink::new(test_request(out.clone()));
        sink.push(&solid_frame(0, 64, 36, [0, 255, 0, 255]))
            .expect("push frame 0");
        sink.push(&solid_frame(1, 64, 36, [0, 255, 0, 255]))
            .expect("push frame 1");
        sink.finish().expect("finish encode");
        assert!(out.exists());
        assert!(!partial_path(&out).exists());
    }

    #[test]
    fn rgb_scratch_buffer_is_reused_across_frames() {
        let dir = TempDir::new().expect("tempdir");
        let out = dir.path().join("reuse.mp4");
        let mut sink = VideoSink::new(test_request(out));
        sink.push(&solid_frame(0, 64, 36, [10, 20, 30, 255]))
            .expect("push frame 0");
        let (ptr0, cap0) = match &sink.stream {
            Some(AnyStream::Cpu(s)) => {
                assert_eq!(s.rgb_scratch.len(), 64 * 36 * 3);
                (s.rgb_scratch.as_ptr(), s.rgb_scratch.capacity())
            }
            _ => panic!("expected CPU stream"),
        };
        sink.push(&solid_frame(1, 64, 36, [40, 50, 60, 255]))
            .expect("push frame 1");
        match &sink.stream {
            Some(AnyStream::Cpu(s)) => {
                assert_eq!(s.rgb_scratch.len(), 64 * 36 * 3);
                assert_eq!(s.rgb_scratch.as_ptr(), ptr0);
                assert_eq!(s.rgb_scratch.capacity(), cap0);
            }
            _ => panic!("expected CPU stream"),
        }
        sink.finish().expect("finish encode");
    }

    #[test]
    fn rejects_mismatched_frame_size_and_cleans_partial() {
        let dir = TempDir::new().expect("tempdir");
        let out = dir.path().join("mismatch.mp4");
        let partial = partial_path(&out);
        let mut sink = VideoSink::new(test_request(out.clone()));
        sink.push(&solid_frame(0, 64, 36, [255, 255, 255, 255]))
            .expect("push frame 0");
        let err = sink
            .push(&solid_frame(1, 32, 36, [255, 255, 255, 255]))
            .expect_err("size mismatch must fail");
        assert!(
            err.diagnostics
                .iter()
                .any(|d| d.code == "render.video_size_mismatch"),
            "{err:?}"
        );
        drop(sink);
        assert!(!partial.exists(), "partial file must be cleaned up");
        assert!(!out.exists());
    }
}
