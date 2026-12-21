//! Deterministic generation manifest data for mail-merge runs.

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::run::MergeReport;

/// Format version of the manifest schema itself. Bump ONLY when the manifest
/// structure changes — never on a routine crate release.
const MANIFEST_FORMAT_VERSION: &str = "1";

#[derive(Debug, Serialize)]
pub struct ManifestRowData {
    pub row: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub outputs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct ManifestCombinedData {
    pub path: String,
    pub rows: Vec<usize>,
}

#[derive(Debug, Serialize)]
pub struct MergeManifestData {
    pub schema: &'static str,
    pub generator: &'static str,
    pub source_sha256: String,
    pub data_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_by: Option<String>,
    pub rows: Vec<ManifestRowData>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combined: Option<ManifestCombinedData>,
}

/// Build a deterministic generation manifest from merge inputs and report.
///
/// Inputs are hashed as bytes; NO timestamps, absolute paths, or crate version
/// are embedded, so identical inputs yield a byte-identical manifest.
pub fn build_manifest_data(
    doc_src: &str,
    csv_src: &str,
    name_by: Option<&str>,
    report: &MergeReport,
    combine_path: Option<&str>,
) -> MergeManifestData {
    let source_sha256 = format!("{:x}", Sha256::digest(doc_src.as_bytes()));
    let data_sha256 = format!("{:x}", Sha256::digest(csv_src.as_bytes()));
    let rows = report
        .rows
        .iter()
        .filter(|r| !r.outputs.is_empty())
        .map(|r| ManifestRowData {
            row: r.row,
            key: r.key.clone(),
            outputs: r.outputs.clone(),
            status: r.failure.as_ref().map(|_| "failed"),
        })
        .collect();
    let combined = match (&report.combined, combine_path) {
        (Some(Ok(c)), Some(path)) => Some(ManifestCombinedData {
            path: path.to_owned(),
            rows: c.rows.clone(),
        }),
        _ => None,
    };
    MergeManifestData {
        schema: "zenith-merge-manifest-v1",
        generator: MANIFEST_FORMAT_VERSION,
        source_sha256,
        data_sha256,
        name_by: name_by.map(str::to_owned),
        rows,
        combined,
    }
}
