//! Thin CLI wrapper around [`zenith_pipeline::merge`].
//!
//! Adds filesystem directory creation, [`OutputGuard`] path safety, and
//! disk writing for row outputs and optional `--combine` PDFs.

use std::path::Path;

use zenith_core::{Diagnostic, KdlAdapter, KdlSource};
use zenith_pipeline::merge::{
    BatchExportOptions as PipelineBatchExportOptions, MergeInput, RowOutput, check_combine,
    run_merge_with_combine,
};

use super::combine::CombinedResult;
use super::names::{row_filenames, sanitize_filename};
use crate::commands::render::{BatchExportOptions, BatchFormat};
use crate::native;

pub use zenith_pipeline::merge::MergeError;

/// Result for one CSV data row.
#[derive(Debug)]
pub struct RowResult {
    /// 0-based CSV data row index.
    pub row: usize,
    /// The `--name-by` cell value, or `None`.
    pub key: Option<String>,
    /// Committed filenames in page order, including partially written failed rows.
    pub outputs: Vec<String>,
    /// `None` = ok; `Some(reason)` = failed.
    pub failure: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Summary of a completed merge run. `rows` is the single source of truth,
/// in CSV order.
#[derive(Debug)]
pub struct MergeReport {
    pub rows: Vec<RowResult>,
    /// The `--combine` outcome. `None` when no combined file is asked for.
    pub combined: Option<CombinedResult>,
}

/// Paths a merge writes or protects beyond the row files in `out_dir`.
#[derive(Debug, Clone, Copy, Default)]
pub struct MergeTargets<'a> {
    /// Paths no output can replace: the inputs and the manifest.
    pub reserved: &'a [&'a Path],
    /// Also write one PDF of every successful row's pages here, in CSV order.
    /// It requires PDF output.
    pub combine: Option<&'a Path>,
}

impl MergeReport {
    /// All successfully-written filenames, in row→page order.
    pub fn written(&self) -> Vec<String> {
        self.rows
            .iter()
            .flat_map(|r| r.outputs.iter().cloned())
            .collect()
    }
    /// References to the rows that failed, in CSV order.
    pub fn failed(&self) -> Vec<&RowResult> {
        self.rows.iter().filter(|r| r.failure.is_some()).collect()
    }
    /// Whether any row or the combined file failed.
    pub fn has_failures(&self) -> bool {
        self.rows.iter().any(|r| r.failure.is_some())
            || self
                .combined
                .as_ref()
                .is_some_and(|combined| combined.failure.is_some())
    }
}

pub fn run(
    doc_src: &str,
    csv_src: &str,
    project_dir: Option<&Path>,
    out_dir: &Path,
    name_by: Option<&str>,
) -> Result<MergeReport, MergeError> {
    run_with_format(
        doc_src,
        csv_src,
        project_dir,
        out_dir,
        name_by,
        BatchFormat::Png,
    )
}

pub fn run_with_format(
    doc_src: &str,
    csv_src: &str,
    project_dir: Option<&Path>,
    out_dir: &Path,
    name_by: Option<&str>,
    format: BatchFormat,
) -> Result<MergeReport, MergeError> {
    run_with_options(
        doc_src,
        csv_src,
        project_dir,
        out_dir,
        name_by,
        BatchExportOptions::from(format),
    )
}

pub fn run_with_options(
    doc_src: &str,
    csv_src: &str,
    project_dir: Option<&Path>,
    out_dir: &Path,
    name_by: Option<&str>,
    options: BatchExportOptions,
) -> Result<MergeReport, MergeError> {
    run_with_targets(
        doc_src,
        csv_src,
        project_dir,
        out_dir,
        name_by,
        options,
        MergeTargets::default(),
    )
}

/// Run a merge that protects `targets.reserved` and can write a combined PDF.
pub fn run_with_targets(
    doc_src: &str,
    csv_src: &str,
    project_dir: Option<&Path>,
    out_dir: &Path,
    name_by: Option<&str>,
    options: BatchExportOptions,
    targets: MergeTargets<'_>,
) -> Result<MergeReport, MergeError> {
    let pipeline_opts: PipelineBatchExportOptions = options.into();
    pipeline_opts.check().map_err(|msg| MergeError {
        message: msg,
        exit_code: 2,
    })?;
    check_combine(pipeline_opts.format, targets.combine.is_some()).map_err(|msg| MergeError {
        message: msg,
        exit_code: 2,
    })?;

    // Row files must not replace the inputs, the manifest, or the combined file.
    let mut protected = targets.reserved.to_vec();
    protected.extend(targets.combine);
    let mut output_guard =
        crate::output_file::OutputGuard::new(&protected).map_err(|error| MergeError {
            message: error.to_string(),
            exit_code: 2,
        })?;

    // Pre-flight parse & check planned output paths against reserved inputs and manifests.
    let doc = KdlAdapter
        .parse(doc_src.as_bytes())
        .map_err(|e| MergeError {
            message: crate::report::parse_error_line(doc_src, &e),
            exit_code: 2,
        })?;
    let mut planned_reader = csv::Reader::from_reader(csv_src.as_bytes());
    let name_by_index = name_by.and_then(|col| {
        planned_reader
            .headers()
            .ok()
            .and_then(|h| h.iter().position(|name| name == col))
    });
    for (row, record) in planned_reader.records().enumerate() {
        let Ok(record) = record else { continue };
        let stem = match name_by_index {
            Some(index) => sanitize_filename(record.get(index).unwrap_or("")),
            None => format!("row-{:04}", row + 1),
        };
        for name in row_filenames(&stem, doc.body.pages.len(), options.format) {
            output_guard
                .check(&out_dir.join(name))
                .map_err(|error| MergeError {
                    message: error.to_string(),
                    exit_code: 2,
                })?;
        }
    }

    std::fs::create_dir_all(out_dir).map_err(|e| MergeError {
        message: format!(
            "could not create output directory '{}': {}",
            out_dir.display(),
            e
        ),
        exit_code: 2,
    })?;

    let mut sink = |out: RowOutput| -> Result<(), String> {
        let out_path = out_dir.join(&out.filename);
        output_guard
            .write(&out_path, &out.bytes)
            .map_err(|e| format!("write error '{}': {}", out_path.display(), e))
    };

    let report = run_merge_with_combine(
        native::host(),
        MergeInput {
            doc_src,
            csv_src,
            project_dir,
            name_by,
            options: pipeline_opts,
            combine: targets.combine.is_some(),
        },
        &mut sink,
    )?;

    let combined = match (targets.combine, report.combined) {
        (Some(path), Some(Ok(c))) => match write_combined(path, &c.bytes, targets.reserved) {
            Ok(()) => Some(CombinedResult {
                path: path.to_path_buf(),
                pages: c.pages,
                rows: c.rows,
                excluded: c.excluded,
                failure: None,
            }),
            Err(error) => Some(CombinedResult {
                path: path.to_path_buf(),
                pages: 0,
                rows: c.rows,
                excluded: c.excluded,
                failure: Some(crate::output_file::write_failure(path, &error)),
            }),
        },
        (Some(path), Some(Err(reason))) => {
            let excluded = report
                .rows
                .iter()
                .filter(|r| r.failure.is_some())
                .map(|r| r.row)
                .collect();
            Some(CombinedResult {
                path: path.to_path_buf(),
                pages: 0,
                rows: Vec::new(),
                excluded,
                failure: Some(reason),
            })
        }
        _ => None,
    };

    Ok(MergeReport {
        rows: report
            .rows
            .into_iter()
            .map(|r| RowResult {
                row: r.row,
                key: r.key,
                outputs: r.outputs,
                failure: r.failure,
                diagnostics: r.diagnostics,
            })
            .collect(),
        combined,
    })
}

fn write_combined(path: &Path, bytes: &[u8], reserved: &[&Path]) -> std::io::Result<()> {
    let mut guard = crate::output_file::OutputGuard::new(reserved)?;
    guard.check(path)?;
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    guard.write(path, bytes)
}
