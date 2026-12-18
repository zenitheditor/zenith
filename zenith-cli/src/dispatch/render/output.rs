//! Output staging, diagnostic gates, and render reports.
use super::run::{RenderRun, Stop};
use crate::cli_helpers::print_diagnostics_stderr;
use crate::commands::serialize_pretty;
use crate::json_types::{DiagnosticJson, RenderOutput};
use crate::json_types::{
    RenderEmailAttachmentJson, RenderFramesJson, RenderImageJson, RenderRasterizedRegionJson,
};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;
use zenith_core::Diagnostic;
use zenith_pipeline::imports::ImportFiles;
const RENDER_SCHEMA: &str = "zenith-render-v1";
impl RenderRun<'_> {
    /// Gate diagnostics and stage output bytes.
    pub(super) fn write(
        &mut self,
        out: &Path,
        bytes: Vec<u8>,
        diagnostics: Vec<Diagnostic>,
        import_files: &ImportFiles,
        label: &str,
    ) -> Result<(), Stop> {
        gate(&diagnostics, import_files)?;
        self.pending.push((out.to_path_buf(), bytes));
        if !self.args.json {
            self.messages
                .push(format!("{label} written to '{}'", out.display()));
        }
        self.diagnostics.extend(diagnostics);
        self.import_files.extend(import_files);
        Ok(())
    }

    pub(super) fn finish_ok(self) -> ExitCode {
        for warning in &self.warnings {
            crate::dispatch::output::warn(warning);
        }
        let diagnostics = Diagnostic::dedup(self.diagnostics);
        if self.args.json {
            print_envelope(
                "ok",
                self.outputs,
                EnvelopeMeta {
                    images: self.images,
                    rasterized_regions: self.rasterized_regions,
                    frames: self.frames,
                    email_attachments: self.email_attachments,
                },
                &diagnostics,
                self.src,
                &self.import_files,
            );
        } else {
            print_diagnostics_stderr(&diagnostics, self.src, &self.import_files);
        }
        ExitCode::SUCCESS
    }

    pub(super) fn finish_blocked(mut self, stop: Stop) -> ExitCode {
        let written: BTreeSet<_> = self.outputs.iter().map(String::as_str).collect();
        self.images
            .retain(|image| written.contains(image.path.as_str()));
        self.rasterized_regions
            .retain(|region| written.contains(region.path.as_str()));
        self.email_attachments.retain(|att| {
            att.path
                .as_deref()
                .is_some_and(|path| written.contains(path))
        });
        self.diagnostics.extend(stop.diagnostics);
        self.import_files.extend(&stop.import_files);
        let diagnostics = Diagnostic::dedup(self.diagnostics);
        if self.args.json {
            print_envelope(
                "blocked",
                self.outputs,
                EnvelopeMeta {
                    images: self.images,
                    rasterized_regions: self.rasterized_regions,
                    frames: self.frames,
                    email_attachments: self.email_attachments,
                },
                &diagnostics,
                self.src,
                &self.import_files,
            );
        } else {
            for path in &self.outputs {
                println!("written: {path}");
            }
            print_diagnostics_stderr(&diagnostics, self.src, &self.import_files);
            eprintln!(
                "render blocked by {} hard diagnostic(s)",
                diagnostics.iter().filter(|d| d.is_error()).count()
            );
        }
        ExitCode::from(stop.exit_code)
    }
    pub(super) fn flush(&mut self) -> Result<(), Stop> {
        gate(&self.diagnostics, &self.import_files)?;
        let mut protected = vec![self.args.path.as_path()];
        protected.extend(self.args.data.as_deref());
        let mut guard = crate::output_file::OutputGuard::new(&protected)
            .map_err(|error| write_stop(&self.args.path, &error))?;
        crate::output_file::check_distinct(self.pending.iter().map(|(path, _)| path.as_path()))
            .map_err(|error| write_stop(&self.args.path, &error))?;
        for (path, _) in &self.pending {
            guard
                .check(path)
                .map_err(|error| write_stop(path, &error))?;
        }
        for dir in &self.directories {
            if let Err(e) = std::fs::create_dir_all(dir) {
                return Err(write_stop(dir, &e));
            }
        }
        for (path, bytes) in self.pending.drain(..) {
            if let Err(e) = guard.write(&path, &bytes) {
                return Err(write_stop(&path, &e));
            }
            self.outputs.push(path.display().to_string());
        }
        for message in &self.messages {
            println!("{message}");
        }
        Ok(())
    }
}
/// Stop with exit code 2 when any diagnostic is an error.
pub(super) fn gate(diagnostics: &[Diagnostic], import_files: &ImportFiles) -> Result<(), Stop> {
    if Diagnostic::has_errors(diagnostics) {
        return Err(Stop {
            diagnostics: diagnostics.to_vec(),
            exit_code: 2,
            import_files: import_files.clone(),
        });
    }
    Ok(())
}

fn write_stop(path: &Path, e: &std::io::Error) -> Stop {
    Stop {
        diagnostics: vec![Diagnostic::error(
            "io.write_failed",
            crate::output_file::write_failure(path, e),
            None,
            None,
        )],
        exit_code: 2,
        import_files: ImportFiles::default(),
    }
}

/// Per-output details printed beside `outputs` in the JSON envelope.
struct EnvelopeMeta {
    images: Vec<RenderImageJson>,
    rasterized_regions: Vec<RenderRasterizedRegionJson>,
    frames: Option<RenderFramesJson>,
    email_attachments: Vec<RenderEmailAttachmentJson>,
}

fn print_envelope(
    status: &'static str,
    outputs: Vec<String>,
    metadata: EnvelopeMeta,
    diagnostics: &[Diagnostic],
    src: &str,
    import_files: &ImportFiles,
) {
    let out = RenderOutput {
        schema: RENDER_SCHEMA,
        status,
        outputs,
        images: metadata.images,
        rasterized_regions: metadata.rasterized_regions,
        frames: metadata.frames,
        email_attachments: metadata.email_attachments,
        diagnostics: DiagnosticJson::located_all_in(diagnostics, src, import_files),
    };
    println!("{}", serialize_pretty(&out));
}
