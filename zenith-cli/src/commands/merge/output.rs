//! Merge manifest and JSON report encoding.

use super::MergeReport;
use crate::json_types::{DiagnosticJson, MergeCombinedJson, MergeOutput, MergeRowResult};

/// Build a deterministic generation manifest from the merge inputs and report.
/// Inputs are hashed as bytes; NO timestamps, absolute paths, or crate version
/// are embedded, so identical inputs yield a byte-identical manifest.
/// Rows with committed files are included. Partial rows carry failed status without error text.
/// A written `--combine` PDF adds a `combined` entry with its path and rows.
pub fn build_manifest(
    doc_src: &str,
    csv_src: &str,
    name_by: Option<&str>,
    report: &MergeReport,
) -> crate::json_types::MergeManifest {
    use zenith_pipeline::merge::{MergeReport as PipelineReport, build_manifest_data};
    let pipeline_report = PipelineReport {
        rows: report
            .rows
            .iter()
            .map(|r| zenith_pipeline::merge::RowResult {
                row: r.row,
                key: r.key.clone(),
                outputs: r.outputs.clone(),
                failure: r.failure.clone(),
                diagnostics: Vec::new(),
            })
            .collect(),
        combined: report.combined.as_ref().map(|c| match &c.failure {
            None => Ok(zenith_pipeline::merge::CombinedBytes {
                bytes: Vec::new(),
                pages: c.pages,
                rows: c.rows.clone(),
                excluded: c.excluded.clone(),
            }),
            Some(err) => Err(err.clone()),
        }),
    };
    let combine_path = report
        .combined
        .as_ref()
        .map(|c| c.path.display().to_string());
    let data = build_manifest_data(
        doc_src,
        csv_src,
        name_by,
        &pipeline_report,
        combine_path.as_deref(),
    );
    crate::json_types::MergeManifest {
        schema: data.schema,
        generator: data.generator,
        source_sha256: data.source_sha256,
        data_sha256: data.data_sha256,
        name_by: data.name_by,
        rows: data
            .rows
            .into_iter()
            .map(|r| crate::json_types::ManifestRow {
                row: r.row,
                key: r.key,
                outputs: r.outputs,
                status: r.status,
            })
            .collect(),
        combined: data.combined.map(|c| crate::json_types::ManifestCombined {
            path: c.path,
            rows: c.rows,
        }),
    }
}

/// Convert a completed [`MergeReport`] into the JSON-serialisable envelope.
pub fn to_json_output(report: &MergeReport) -> MergeOutput {
    let n_written = report.rows.iter().filter(|r| r.failure.is_none()).count();
    let n_failed = report.rows.iter().filter(|r| r.failure.is_some()).count();
    MergeOutput {
        schema: "zenith-merge-v1",
        total_rows: report.rows.len(),
        written: n_written,
        failed: n_failed,
        diagnostics: report
            .combined
            .iter()
            .filter_map(|combined| combined.failure.clone())
            .map(|reason| DiagnosticJson::error("merge.combine_failed", reason))
            .collect(),
        combined: report.combined.as_ref().map(|combined| MergeCombinedJson {
            path: combined.path.display().to_string(),
            status: if combined.failure.is_none() {
                "ok"
            } else {
                "failed"
            },
            pages: combined.pages,
            rows: combined.rows.clone(),
            excluded_rows: combined.excluded.clone(),
            error: combined.failure.clone(),
        }),
        rows: report
            .rows
            .iter()
            .map(|r| MergeRowResult {
                row: r.row,
                key: r.key.clone(),
                status: if r.failure.is_none() { "ok" } else { "failed" },
                outputs: r.outputs.clone(),
                diagnostics: {
                    let mut diagnostics = DiagnosticJson::located_all(&r.diagnostics, "");
                    if let Some(reason) = &r.failure
                        && !zenith_core::Diagnostic::has_errors(&r.diagnostics)
                    {
                        diagnostics.push(DiagnosticJson::error("merge.row_failed", reason.clone()));
                    }
                    diagnostics
                },
            })
            .collect(),
    }
}
