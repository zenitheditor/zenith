//! Dispatch logic for `zenith render`.
//!
//! Requested outputs stage before writing. Hard diagnostics block every staged output.
//! Diagnostics merge and print once as JSON or grouped stderr lines.
//! JSON uses the `zenith-render-v1` envelope with `ok` or `blocked` status.

use std::path::Path;
use std::process::ExitCode;

use zenith_core::{DataContext, DataMode, Diagnostic, KdlAdapter, KdlSource, TextDirection};

use crate::cli::{PdfColorspaceArg, RenderArgs};
use crate::cli_helpers::{parse_spread_spec, read_file};
use crate::commands;
use crate::json_types::RenderImageJson;
use crate::report::CliError;
use zenith_pipeline::imports::ImportFiles;
use zenith_pipeline::{ImposeOptions, PipelineError, PolicyFlags, RenderOptions, SpreadOptions};

use super::output::gate;

pub(in crate::dispatch) fn dispatch_render(args: RenderArgs) -> ExitCode {
    let json = args.json;
    if args.email_text.is_some() && args.email.is_none() {
        return CliError::usage("error: --email-text requires --email <OUT>").emit(json);
    }
    if args.email_attachments.is_some() && args.email.is_none() {
        return CliError::usage("error: --email-attachments requires --email <OUT>").emit(json);
    }
    if args.fields {
        let src = match read_file(&args.path) {
            Ok(s) => s,
            Err(e) => return e.emit(json),
        };
        let doc = match KdlAdapter.parse(src.as_bytes()) {
            Ok(d) => d,
            Err(e) => {
                return CliError::new(
                    "parse.error",
                    format!("error[parse.error]: {}", e.message),
                    2,
                )
                .emit(json);
            }
        };
        let native_host = crate::native::host();
        let imports =
            zenith_pipeline::imports::load_import_graph(native_host.fs, &doc, args.path.parent());
        let scene_imports = imports.to_scene_graph();
        let fields = zenith_scene::document_fields_with_imports(&doc, &scene_imports);
        if json {
            match serde_json::to_string_pretty(&fields) {
                Ok(text) => println!("{text}"),
                Err(e) => {
                    return CliError::new("render.fields_serialize_failed", e.to_string(), 2)
                        .emit(true);
                }
            }
        } else {
            for f in &fields {
                println!("{} ({:?}) [{}]", f.path, f.kind, f.node_ids.join(", "));
            }
        }
        return ExitCode::SUCCESS;
    }
    if args.scene.is_none()
        && args.png.is_none()
        && args.svg.is_none()
        && args.html.is_none()
        && args.email.is_none()
        && args.frames.is_none()
        && args.video.is_none()
        && args.all_pages_svg.is_none()
        && args.pdf.is_none()
        && args.all_pages.is_none()
        && args.contact_sheet.is_none()
    {
        return CliError::usage(
            "error: at least one of --scene <OUT>, --png <OUT>, --svg <OUT>, --html <OUT>, --email <OUT>, --frames <DIR>, --video <OUT>, --pdf <OUT>, --all-pages <DIR>, --all-pages-svg <DIR>, or --contact-sheet <OUT> is required",
        )
        .emit(json);
    }
    let scale = match args.scale.as_deref().map(parse_scale).transpose() {
        Ok(s) => s,
        Err(msg) => return CliError::usage(msg).emit(json),
    };
    if scale.is_some()
        && args.png.is_none()
        && args.frames.is_none()
        && args.video.is_none()
        && args.all_pages.is_none()
        && args.contact_sheet.is_none()
    {
        return CliError::usage(
            "error: --scale applies only to PNG outputs; add --png <OUT>, --frames <DIR>, --video <OUT>, --all-pages <DIR>, or --contact-sheet <OUT>",
        )
        .emit(json);
    }
    if args.fps.is_some() && args.frames.is_none() && args.video.is_none() {
        return CliError::usage("error: --fps requires --frames <DIR> or --video <OUT>").emit(json);
    }
    if (args.codec.is_some() || args.encoder.is_some() || args.cq.is_some()) && args.video.is_none()
    {
        return CliError::usage("error: --codec, --encoder, and --cq require --video <OUT>")
            .emit(json);
    }
    if let Some(cq) = args.cq {
        let codec = args.codec.unwrap_or(crate::cli::VideoCodecArg::H264);
        let (_, max) = super::video::cq_range(codec);
        if cq == 0 || cq > max {
            return CliError::usage(format!(
                "error: --cq {cq} is out of range for {codec:?}; use 1-{max}"
            ))
            .emit(json);
        }
    }
    if args.colorspace.is_some() && args.pdf.is_none() {
        return CliError::usage("error: --colorspace requires --pdf <OUT>").emit(json);
    }
    if args.print && args.pdf.is_none() {
        return CliError::usage("error: --print requires --pdf <OUT>").emit(json);
    }
    if args.expand_steps && args.pdf.is_none() {
        return CliError::usage("error: --expand-steps requires --pdf <OUT>").emit(json);
    }
    if args.print && args.colorspace == Some(PdfColorspaceArg::Srgb) {
        return CliError::usage("error: --print cannot be combined with --colorspace srgb")
            .emit(json);
    }
    if args.icc_profile.is_some() && args.pdf.is_none() {
        return CliError::usage("error: --icc-profile requires --pdf <OUT>").emit(json);
    }
    if args.icc_profile.is_some() && args.colorspace == Some(PdfColorspaceArg::Srgb) {
        return CliError::usage("error: --icc-profile cannot be combined with --colorspace srgb")
            .emit(json);
    }
    if args.impose.impose.is_some() && args.pdf.is_none() {
        return CliError::usage("error: --impose requires --pdf <OUT>").emit(json);
    }
    if (args.impose.marks
        || args.impose.no_marks
        || args.impose.color_bars
        || args.impose.bleed.is_some())
        && args.pdf.is_none()
    {
        return CliError::usage(
            "error: --marks, --no-marks, --color-bars, and --bleed require --pdf <OUT>",
        )
        .emit(json);
    }
    if args.impose.impose.is_some() && args.page.is_some() {
        return CliError::usage("error: --impose cannot be combined with --page").emit(json);
    }
    let impose = match args.impose.to_impose_options() {
        Ok(opts) => opts,
        Err(msg) => return CliError::usage(msg).emit(json),
    };
    let bleed_px = match args.impose.parse_bleed_px() {
        Ok(px) => px,
        Err(msg) => return CliError::usage(msg).emit(json),
    };
    let cmyk = match args.colorspace {
        Some(PdfColorspaceArg::Cmyk) => Some(true),
        Some(PdfColorspaceArg::Srgb) => Some(false),
        None if args.print || args.icc_profile.is_some() => Some(true),
        None => None,
    };
    let icc_profile: Option<Vec<u8>> = match &args.icc_profile {
        Some(path) => match std::fs::read(path) {
            Ok(bytes) => Some(bytes),
            Err(e) => {
                return CliError::new(
                    "render.icc_read_failed",
                    format!(
                        "error[render.icc_read_failed]: could not read ICC profile '{}': {e}",
                        path.display()
                    ),
                    2,
                )
                .emit(json);
            }
        },
        None => None,
    };
    let raster_scale = match args
        .raster_scale
        .as_deref()
        .map(|raw| commands::render::parse_scale_flag(raw, "--raster-scale"))
        .transpose()
    {
        Ok(scale) => scale.unwrap_or(if args.print { 300.0 / 96.0 } else { 1.0 }),
        Err(message) => return CliError::usage(message).emit(json),
    };
    if args.raster_scale.is_some()
        && args.pdf.is_none()
        && args.svg.is_none()
        && args.html.is_none()
        && args.all_pages_svg.is_none()
    {
        return CliError::usage(
            "error: --raster-scale requires --pdf <OUT>, --svg <OUT>, --html <OUT>, or --all-pages-svg <DIR>",
        )
        .emit(json);
    }
    if args.spread.is_some() && args.png.is_none() {
        return CliError::usage("error: --spread requires --png <OUT>").emit(json);
    }
    if args.spread.is_some() && args.pdf.is_some() {
        return CliError::usage("error: --spread cannot be combined with --pdf (not supported)")
            .emit(json);
    }
    let spread = match args.spread.as_deref().map(parse_spread_spec).transpose() {
        Ok(pair) => pair,
        Err(msg) => return CliError::usage(msg).emit(json),
    };
    let src = match read_file(&args.path) {
        Ok(s) => s,
        Err(e) => return e.emit(json),
    };
    // Load the data context once so `(data)"field"` refs resolve on every
    // output.
    let data_ctx: Option<DataContext> = match &args.data {
        Some(data_path) => match commands::render::load_data_context(data_path) {
            Ok(ctx) => Some(ctx),
            Err(e) => {
                return CliError::new(
                    "data.load_failed",
                    format!(
                        "error[data.load_failed]: {e}; check '{}' is valid JSON or CSV",
                        data_path.display()
                    ),
                    2,
                )
                .emit(json);
            }
        },
        None => None,
    };
    let flags = PolicyFlags {
        allow: args.allow.clone(),
        warn: args.warn.clone(),
        deny: args.deny.clone(),
    };
    let mut run = RenderRun {
        args: &args,
        src: &src,
        flags: &flags,
        data: data_ctx.as_ref(),
        scale,
        raster_scale,
        cmyk,
        icc_profile: icc_profile.as_deref(),
        impose,
        bleed_px,
        pending: Vec::new(),
        directories: Vec::new(),
        messages: Vec::new(),
        outputs: Vec::new(),
        images: Vec::new(),
        rasterized_regions: Vec::new(),
        frames: None,
        email_attachments: Vec::new(),
        warnings: Vec::new(),
        diagnostics: Vec::new(),
        import_files: ImportFiles::default(),
    };
    match run.render_all(spread).and_then(|()| run.flush()) {
        Ok(()) => run.finish_ok(),
        Err(stop) => run.finish_blocked(stop),
    }
}

/// Parse a `--scale` value: a finite number with `0 < F <= 4`.
fn parse_scale(raw: &str) -> Result<f64, String> {
    commands::render::parse_scale_flag(raw, "--scale")
}

/// Why a render run stopped.
pub(super) struct Stop {
    /// Diagnostics of the failing output. At least one is an error.
    pub(super) diagnostics: Vec<Diagnostic>,
    pub(super) exit_code: u8,
    /// Files of the composition imports behind the diagnostic spans.
    pub(super) import_files: ImportFiles,
}

impl From<PipelineError> for Stop {
    fn from(e: PipelineError) -> Self {
        Self {
            diagnostics: e.diagnostics,
            exit_code: e.exit_code,
            import_files: e.import_files,
        }
    }
}

/// State of one `zenith render` invocation.
pub(super) struct RenderRun<'a> {
    pub(super) args: &'a RenderArgs,
    pub(super) src: &'a str,
    pub(super) flags: &'a PolicyFlags,
    pub(super) data: Option<&'a DataContext>,
    /// The checked `--scale`, when given.
    pub(super) scale: Option<f64>,
    pub(super) raster_scale: f64,
    pub(super) cmyk: Option<bool>,
    pub(super) icc_profile: Option<&'a [u8]>,
    pub(super) impose: Option<ImposeOptions>,
    pub(super) bleed_px: Option<f64>,
    pub(super) directories: Vec<std::path::PathBuf>,
    pub(super) messages: Vec<String>,
    pub(super) pending: Vec<(std::path::PathBuf, Vec<u8>)>,
    /// Written paths, in write order.
    pub(super) outputs: Vec<String>,
    /// Written PNGs with size and scale, in write order.
    pub(super) images: Vec<RenderImageJson>,
    pub(super) rasterized_regions: Vec<crate::json_types::RenderRasterizedRegionJson>,
    /// The frame sequence of `--frames` / `--video`, once written.
    pub(super) frames: Option<crate::json_types::RenderFramesJson>,
    /// Inline CID attachments from `--email`, in attachment order.
    pub(super) email_attachments: Vec<crate::json_types::RenderEmailAttachmentJson>,
    /// Non-fatal warnings queued to print to stderr on success.
    pub(super) warnings: Vec<String>,
    /// Diagnostics of every finished output, in output order.
    pub(super) diagnostics: Vec<Diagnostic>,
    /// Files of the composition imports behind the diagnostic spans.
    pub(super) import_files: ImportFiles,
}

impl RenderRun<'_> {
    /// The raster scale of this run (`1.0` when `--scale` is absent).
    fn output_scale(&self) -> f64 {
        self.scale.unwrap_or(1.0)
    }

    pub(super) fn entry_options(&self) -> RenderOptions<'_> {
        RenderOptions {
            locked: self.args.locked,
            subset: !self.args.embed_full_fonts,
            flags: self.flags,
            data: self.data,
            data_mode: if self.args.delivery {
                DataMode::Delivery
            } else {
                DataMode::Preview
            },
            link_policy: None,
            lang: self.args.lang.as_deref(),
            direction: self.args.dir.map(TextDirection::from),
            construction_overlay: self.args.construction_overlay,
            scale: self.output_scale(),
            raster_scale: self.raster_scale,
            cmyk: self.cmyk,
            icc_profile: self.icc_profile,
            impose: self.impose,
            bleed_px: self.bleed_px,
            expand_steps: self.args.expand_steps,
            parsed: None,
            token_overrides: None,
            pdf_metadata: None,
            limits: zenith_pipeline::RenderLimits::default(),
            prepared: None,
        }
    }

    fn render_all(&mut self, spread: Option<(usize, usize)>) -> Result<(), Stop> {
        let args = self.args;
        let dir = args.path.parent();
        if let (Some((page_a, page_b)), Some(png_out)) = (spread, &args.png) {
            let artifact = commands::render::to_png_spread(
                self.src,
                dir,
                page_a,
                page_b,
                args.gutter,
                SpreadOptions {
                    locked: args.locked,
                    flags: self.flags,
                    data: self.data,
                    data_mode: if args.delivery {
                        DataMode::Delivery
                    } else {
                        DataMode::Preview
                    },
                    link_policy: None,
                    construction_overlay: args.construction_overlay,
                    scale: self.output_scale(),
                },
            )?;
            let image = self.image(png_out, "spread", (artifact.width, artifact.height));
            self.write(
                png_out,
                artifact.png,
                artifact.diagnostics,
                &artifact.import_files,
                "spread PNG",
            )?;
            self.record_image(RenderImageJson {
                pages: vec![page_a, page_b],
                ..image
            });
        }
        if let Some(scene_out) = &args.scene {
            let artifact = commands::render::to_scene_json_with_options(
                self.src,
                dir,
                args.page.unwrap_or(1),
                self.entry_options(),
            )?;
            self.write(
                scene_out,
                artifact.json.into_bytes(),
                artifact.diagnostics,
                &artifact.import_files,
                "scene",
            )?;
        }
        // --spread already wrote the composited image to the --png target.
        if let (Some(png_out), None) = (&args.png, spread) {
            let artifact = commands::render::to_png_with_dir_options(
                self.src,
                dir,
                args.page.unwrap_or(1),
                self.entry_options(),
            )?;
            let image = self.image(png_out, "png", (artifact.width, artifact.height));
            self.write(
                png_out,
                artifact.png,
                artifact.diagnostics,
                &artifact.import_files,
                "PNG",
            )?;
            self.record_image(RenderImageJson {
                pages: vec![args.page.unwrap_or(1)],
                ..image
            });
        }
        if let Some(pdf_out) = &args.pdf {
            // `--page N` selects one page. Without it every page goes into one
            // multi-page PDF.
            let artifact = match args.page {
                Some(n) => commands::render::to_pdf_with_dir_options(
                    self.src,
                    dir,
                    n,
                    self.entry_options(),
                ),
                None => commands::render::to_pdf_all_pages_with_dir_options(
                    self.src,
                    dir,
                    self.entry_options(),
                ),
            }?;
            self.rasterized_regions
                .extend(artifact.rasterized_regions.into_iter().map(|region| {
                    crate::json_types::RenderRasterizedRegionJson {
                        path: pdf_out.display().to_string(),
                        format: "pdf",
                        page: region.page,
                        command_start: region.command_start,
                        command_end: region.command_end,
                        reason: format!("{:?}", region.reason),
                        raster_scale: (self.raster_scale != 1.0).then_some(self.raster_scale),
                    }
                }));
            self.write(
                pdf_out,
                artifact.pdf,
                artifact.diagnostics,
                &artifact.import_files,
                "PDF",
            )?;
        }
        self.render_svg_outputs()?;
        if let Some(html_out) = &args.html {
            let artifact = commands::render::to_html_with_dir_options(
                self.src,
                dir,
                args.page,
                self.entry_options(),
            )?;
            self.write(
                html_out,
                artifact.html,
                artifact.diagnostics,
                &artifact.import_files,
                "HTML",
            )?;
        }
        if let Some(email_out) = &args.email {
            let artifact = commands::render::to_email_with_dir_options(
                self.src,
                dir,
                args.page,
                self.entry_options(),
            )?;
            self.write(
                email_out,
                artifact.html,
                artifact.diagnostics,
                &artifact.import_files,
                "email HTML",
            )?;
            if let Some(text_out) = &args.email_text {
                self.write(
                    text_out,
                    artifact.text,
                    Vec::new(),
                    &artifact.import_files,
                    "email text",
                )?;
            }
            if let Some(att_dir) = &args.email_attachments {
                if !artifact.attachments.is_empty() {
                    self.directories.push(att_dir.to_path_buf());
                }
                let count = artifact.attachments.len();
                for att in artifact.attachments {
                    let att_path = att_dir.join(email_attachment_filename(&att.cid, &att.mime));
                    self.email_attachments
                        .push(crate::json_types::RenderEmailAttachmentJson {
                            cid: att.cid,
                            mime: att.mime,
                            bytes: att.bytes.len(),
                            path: Some(att_path.display().to_string()),
                        });
                    self.pending.push((att_path, att.bytes.to_vec()));
                }
                if !self.args.json && count > 0 {
                    self.messages.push(format!(
                        "{count} email attachment(s) written to '{}'",
                        att_dir.display()
                    ));
                }
            } else if !artifact.attachments.is_empty() {
                let count = artifact.attachments.len();
                for att in artifact.attachments {
                    self.email_attachments
                        .push(crate::json_types::RenderEmailAttachmentJson {
                            cid: att.cid,
                            mime: att.mime,
                            bytes: att.bytes.len(),
                            path: None,
                        });
                }
                self.warnings.push(format!(
                    "email HTML references {count} inline cid: attachment(s) not written to disk; pass --email-attachments <DIR> to write them"
                ));
            }
        }
        if args.frames.is_some() || args.video.is_some() {
            let fps = args.fps;
            let render_opts = RenderOptions::new(self.flags)
                .with_scale(self.output_scale())
                .with_locked(args.locked)
                .with_construction_overlay(args.construction_overlay)
                .with_data(self.data);
            let summary = super::frames::stream_frames_output(
                self.src,
                dir,
                args.page,
                render_opts,
                super::frames::FrameSinks {
                    fps,
                    frames_dir: args.frames.as_deref(),
                    video: args.video.clone().map(|path| {
                        let codec = args.codec.unwrap_or(crate::cli::VideoCodecArg::H264);
                        super::video::VideoRequest {
                            path,
                            codec,
                            encoder: args.encoder.unwrap_or(crate::cli::VideoEncoderArg::Cpu),
                            cq: args.cq.unwrap_or(super::video::cq_range(codec).0),
                        }
                    }),
                },
            )?;
            gate(&summary.diagnostics, &summary.import_files)?;
            self.diagnostics.extend(summary.diagnostics);
            self.import_files.extend(&summary.import_files);
            let duration_sec = summary.emitted_frames as f64 / f64::from(summary.fps.max(1));
            self.frames = Some(crate::json_types::RenderFramesJson {
                count: summary.emitted_frames,
                fps: summary.fps,
                duration_sec,
                width: summary.width,
                height: summary.height,
            });
            if let Some(fdir) = &args.frames {
                self.outputs
                    .push(fdir.join("manifest.json").display().to_string());
            }
            if let Some(mp4) = &args.video {
                self.outputs.push(mp4.display().to_string());
            }
            if !args.json {
                if let Some(fdir) = &args.frames {
                    self.messages.push(format!(
                        "frames written to '{}' ({} frame(s) @ {} fps = {duration_sec:.2} s, {}x{} px)",
                        fdir.display(),
                        summary.emitted_frames,
                        summary.fps,
                        summary.width,
                        summary.height
                    ));
                }
                if let Some(mp4) = &args.video {
                    self.messages.push(format!(
                        "video encoded to '{}' ({} frame(s) @ {} fps = {duration_sec:.2} s)",
                        mp4.display(),
                        summary.emitted_frames,
                        summary.fps
                    ));
                }
            }
        }
        if let Some(out_dir) = &args.all_pages {
            self.render_pages(out_dir)?;
        }
        if let Some(sheet_out) = &args.contact_sheet {
            self.render_contact_sheet(sheet_out)?;
        }
        Ok(())
    }

    /// Render the contact sheet to `out` and record it.
    fn render_contact_sheet(&mut self, out: &Path) -> Result<(), Stop> {
        let sheet = commands::render::to_contact_sheet(
            self.src,
            self.args.path.parent(),
            self.args.page,
            self.scale,
            self.entry_options(),
        )?;
        gate(&sheet.diagnostics, &sheet.import_files)?;
        self.pending.push((out.to_path_buf(), sheet.png));
        if !self.args.json {
            self.messages.push(format!(
                "contact sheet written to '{}' ({}x{} px, {} page(s), {} column(s), scale {})",
                out.display(),
                sheet.width,
                sheet.height,
                sheet.pages.len(),
                sheet.columns,
                sheet.scale
            ));
        }
        self.images.push(RenderImageJson {
            path: out.display().to_string(),
            kind: "contact_sheet",
            width: sheet.width,
            height: sheet.height,
            scale: sheet.scale,
            pages: sheet.pages,
            columns: Some(sheet.columns),
            rows: Some(sheet.rows),
        });
        self.diagnostics.extend(sheet.diagnostics);
        self.import_files.extend(&sheet.import_files);
        Ok(())
    }

    /// An image record for `path` at this run's scale (pages filled by the
    /// caller).
    fn image(
        &self,
        path: &Path,
        kind: &'static str,
        (width, height): (u32, u32),
    ) -> RenderImageJson {
        RenderImageJson {
            path: path.display().to_string(),
            kind,
            width,
            height,
            scale: self.output_scale(),
            pages: Vec::new(),
            columns: None,
            rows: None,
        }
    }

    /// Record a written PNG and print its size in human mode.
    fn record_image(&mut self, image: RenderImageJson) {
        if !self.args.json {
            self.messages.push(format!(
                "  {}x{} px, scale {}",
                image.width, image.height, image.scale
            ));
        }
        self.images.push(image);
    }

    fn render_pages(&mut self, out_dir: &Path) -> Result<(), Stop> {
        self.directories.push(out_dir.to_path_buf());
        let artifact = commands::render::to_png_all_pages_options(
            self.src,
            self.args.path.parent(),
            self.entry_options(),
        )?;
        // Block on hard diagnostics before any page reaches disk.
        gate(&artifact.diagnostics, &artifact.import_files)?;
        let page_count = artifact.pages.len();
        for (i, (png, size)) in artifact.pages.into_iter().zip(artifact.sizes).enumerate() {
            let page_path = out_dir.join(format!("page-{}.png", i + 1));
            let image = self.image(&page_path, "page", size);
            self.pending.push((page_path, png));
            self.images.push(RenderImageJson {
                pages: vec![i + 1],
                ..image
            });
        }
        if !self.args.json {
            self.messages.push(format!(
                "{} page(s) written to '{}' (scale {})",
                page_count,
                out_dir.display(),
                self.output_scale()
            ));
        }
        self.diagnostics.extend(artifact.diagnostics);
        self.import_files.extend(&artifact.import_files);
        Ok(())
    }
}

fn email_attachment_filename(cid: &str, mime: &str) -> String {
    let stem = cid.trim_start_matches('.');
    let stem = if stem.is_empty() { "attachment" } else { stem };
    let ext = match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        _ => "bin",
    };
    format!("{stem}.{ext}")
}

#[cfg(test)]
mod tests {
    use super::email_attachment_filename;

    #[test]
    fn email_attachment_filename_strips_leading_dots_and_maps_mime() {
        assert_eq!(email_attachment_filename("logo", "image/png"), "logo.png");
        assert_eq!(
            email_attachment_filename("..hero", "image/jpeg"),
            "hero.jpg"
        );
        assert_eq!(email_attachment_filename("anim", "image/gif"), "anim.gif");
        assert_eq!(email_attachment_filename("pic", "image/webp"), "pic.webp");
        assert_eq!(
            email_attachment_filename("mark", "image/svg+xml"),
            "mark.svg"
        );
        assert_eq!(
            email_attachment_filename("...", "application/octet-stream"),
            "attachment.bin"
        );
    }
}
