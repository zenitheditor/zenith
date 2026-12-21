//! Wasm-safe mail-merge execution loop over [`Host`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use zenith_core::{AssetKind, BytesAssetProvider, Diagnostic, KdlAdapter, KdlSource, Severity};
use zenith_scene::{DocumentPrep, PageCompiler};
use zenith_tx::{AddAssetMetadata, Op, OpSpan, Transaction, TxStatus, run_transaction};

use crate::assets::{
    build_asset_provider, build_font_provider, collect_missing_asset_diagnostics, image_sizes,
    resolve_text_sources,
};
use crate::error::format_error_diag;
use crate::host::Host;
use crate::policy::{ConfigLayers, PolicyFlags};

use super::batch::{
    BatchExportOptions, BatchLayout, encode_batch_pdf, encode_batch_scene, load_batch_policy,
};
use super::bindings::{AssetBinding, DataBinding, collect_data_nodes};
use super::blocking::block_row_defects;
use super::combine::{CombinedBytes, Combiner, check_combine};
use super::names::{row_filenames, sanitize_filename};

/// A fatal error that prevents the merge from starting.
#[derive(Debug)]
pub struct MergeError {
    /// Human-readable message.
    pub message: String,
    /// Recommended exit code (always 2 for template/setup errors).
    pub exit_code: u8,
}

impl MergeError {
    pub(super) fn new(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
            exit_code: 2,
        }
    }
}

/// One encoded output emitted by a merge row.
#[derive(Debug)]
pub struct RowOutput {
    /// 0-based CSV data row index.
    pub row: usize,
    /// The `name_by` cell value, or `None`.
    pub key: Option<String>,
    /// Planned output filename (e.g. `row-0001.png` or `alice-page-2.svg`).
    pub filename: String,
    /// Encoded output bytes.
    pub bytes: Vec<u8>,
}

/// Result for one CSV data row.
#[derive(Debug)]
pub struct RowResult {
    /// 0-based CSV data row index.
    pub row: usize,
    /// The `name_by` cell value, or `None`.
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
    /// Combined PDF outcome when `combine` was requested.
    pub combined: Option<Result<CombinedBytes, String>>,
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
        self.rows.iter().any(|r| r.failure.is_some()) || matches!(&self.combined, Some(Err(_)))
    }
}

/// Input bundle for [`run_merge_with_combine`].
#[derive(Debug, Clone, Copy)]
pub struct MergeInput<'a> {
    pub doc_src: &'a str,
    pub csv_src: &'a str,
    pub project_dir: Option<&'a Path>,
    pub name_by: Option<&'a str>,
    pub options: BatchExportOptions,
    pub combine: bool,
}

/// Run a mail-merge without combined PDF output.
pub fn run_merge(
    host: Host<'_>,
    doc_src: &str,
    csv_src: &str,
    project_dir: Option<&Path>,
    name_by: Option<&str>,
    options: BatchExportOptions,
    sink: &mut dyn FnMut(RowOutput) -> Result<(), String>,
) -> Result<MergeReport, MergeError> {
    run_merge_with_combine(
        host,
        MergeInput {
            doc_src,
            csv_src,
            project_dir,
            name_by,
            options,
            combine: false,
        },
        sink,
    )
}

/// Run a mail-merge over [`Host`] and stream each encoded output to `sink`.
///
/// The source `.zen` document is never mutated; each row's document is
/// produced in-memory via the transaction engine and re-parsed before
/// compilation.
pub fn run_merge_with_combine(
    host: Host<'_>,
    input: MergeInput<'_>,
    sink: &mut dyn FnMut(RowOutput) -> Result<(), String>,
) -> Result<MergeReport, MergeError> {
    let MergeInput {
        doc_src,
        csv_src,
        project_dir,
        name_by,
        options,
        combine,
    } = input;
    options.check().map_err(MergeError::new)?;
    let format = options.format;
    check_combine(format, combine).map_err(MergeError::new)?;

    // 1. Parse the template document (once).
    let doc = KdlAdapter.parse(doc_src.as_bytes()).map_err(|e| {
        MergeError::new(format_parse_error(
            doc_src,
            &e.message,
            e.span.as_ref().map(|s| s.start),
        ))
    })?;
    let options = options.resolved_for_doc(&doc);

    let policy =
        load_batch_policy(host.config, format, &doc, project_dir).map_err(MergeError::new)?;
    let layers = ConfigLayers::load(host.config, project_dir).map_err(MergeError::new)?;
    let row_policy = layers.policy(&doc.diagnostic_policy, &PolicyFlags::default());
    let row_brand = layers.brand(&doc.brand_contract);

    // 2. Collect data bindings.
    let mut bindings: Vec<DataBinding> = Vec::new();
    let mut asset_bindings: Vec<AssetBinding> = Vec::new();
    for page in &doc.body.pages {
        collect_data_nodes(&page.children, &mut bindings, &mut asset_bindings)?;
    }
    if bindings.is_empty() && asset_bindings.is_empty() {
        return Err(MergeError::new(
            "error[merge.no_data_nodes]: no role=\"data.*\" template nodes found; tag a text or \
             image node with role=\"data.<column>\"",
        ));
    }

    // 3. Validate: asset bindings require a project_dir.
    if !asset_bindings.is_empty() && project_dir.is_none() {
        return Err(MergeError::new(
            "image data bindings require a project directory (the .zen file must be on disk)",
        ));
    }

    // 4. Parse CSV headers and validate bindings.
    let mut reader = csv::Reader::from_reader(csv_src.as_bytes());
    let headers = reader
        .headers()
        .map_err(|e| MergeError::new(format!("CSV header error: {}", e)))?
        .clone();

    let header_index: BTreeMap<String, usize> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| (h.to_owned(), i))
        .collect();

    let unknown: Vec<String> = bindings
        .iter()
        .filter(|b| !header_index.contains_key(&b.column))
        .map(|b| b.column.clone())
        .collect();
    if !unknown.is_empty() {
        return Err(MergeError::new(format!(
            "CSV column(s) not found in header: {}",
            unknown.join(", ")
        )));
    }

    let unknown_asset: Vec<String> = asset_bindings
        .iter()
        .filter(|b| !header_index.contains_key(&b.column))
        .map(|b| b.column.clone())
        .collect();
    if !unknown_asset.is_empty() {
        return Err(MergeError::new(format!(
            "CSV column(s) not found in header: {}",
            unknown_asset.join(", ")
        )));
    }

    if let Some(col) = name_by
        && !header_index.contains_key(col)
    {
        return Err(MergeError::new(format!(
            "--name-by column {:?} not found in CSV header",
            col
        )));
    }

    let binding_indices: Vec<usize> = bindings
        .iter()
        .map(|b| {
            header_index
                .get(&b.column)
                .copied()
                .ok_or_else(|| MergeError::new(format!("column {:?} not found", b.column)))
        })
        .collect::<Result<Vec<usize>, MergeError>>()?;

    let asset_binding_indices: Vec<usize> = asset_bindings
        .iter()
        .map(|b| {
            header_index
                .get(&b.column)
                .copied()
                .ok_or_else(|| MergeError::new(format!("column {:?} not found", b.column)))
        })
        .collect::<Result<Vec<usize>, MergeError>>()?;

    let name_by_index: Option<usize> = match name_by {
        None => None,
        Some(col) => Some(
            header_index
                .get(col)
                .copied()
                .ok_or_else(|| MergeError::new(format!("--name-by column {:?} not found", col)))?,
        ),
    };

    // 5. Build font + asset providers ONCE from the original doc.
    let fonts = build_font_provider(host, &doc, project_dir, false)
        .map_err(|e| MergeError::new(e.message))?;
    let template_assets = match project_dir {
        Some(dir) => build_asset_provider(host.fs, &doc, dir, false)
            .map_err(|e| MergeError::new(e.message))?,
        None => BytesAssetProvider::new(),
    };
    let mut combiner = match (combine, project_dir) {
        (false, _) => None,
        (true, Some(dir)) => Some(Combiner::new(
            build_asset_provider(host.fs, &doc, dir, false)
                .map_err(|e| MergeError::new(e.message))?,
        )),
        (true, None) => Some(Combiner::new(BytesAssetProvider::new())),
    };

    // 6. Iterate CSV rows.
    let mut rows: Vec<RowResult> = Vec::new();
    let mut used_names: BTreeSet<String> = BTreeSet::new();

    for (row_idx, record_result) in reader.records().enumerate() {
        let record = match record_result {
            Ok(r) => r,
            Err(e) => {
                push_failure(&mut rows, row_idx, None, format!("CSV read error: {}", e));
                continue;
            }
        };

        let row_key: Option<String> =
            name_by_index.map(|col_idx| record.get(col_idx).unwrap_or("").to_owned());

        // Build Transaction ops: ReplaceText ops first, then asset ops.
        let mut ops: Vec<Op> = bindings
            .iter()
            .zip(binding_indices.iter())
            .map(|(binding, &col_idx)| {
                let cell = record.get(col_idx).unwrap_or("");
                Op::ReplaceText {
                    node: binding.node_id.clone(),
                    spans: vec![OpSpan {
                        text: cell.to_owned(),
                        fill: None,
                        font_weight: None,
                        italic: None,
                        underline: None,
                        strikethrough: None,
                        vertical_align: None,
                        footnote_ref: None,
                    }],
                }
            })
            .collect();

        for (binding, &col_idx) in asset_bindings.iter().zip(asset_binding_indices.iter()) {
            let cell = record.get(col_idx).unwrap_or("").trim();
            if cell.is_empty() {
                continue;
            }
            let (asset_id, add_asset) = row_add_asset_op(row_idx, &binding.column, cell);
            ops.push(add_asset);
            ops.push(Op::SetAsset {
                node_id: binding.node_id.clone(),
                asset_id,
            });
        }

        let tx = Transaction {
            ops,
            permissions: Default::default(),
        };

        let tx_result = match run_transaction(&doc, &tx) {
            Ok(r) => r,
            Err(e) => {
                push_failure(
                    &mut rows,
                    row_idx,
                    row_key,
                    format!("transaction engine error: {}", e.message),
                );
                continue;
            }
        };

        if tx_result.status == TxStatus::Rejected {
            let msgs: Vec<String> = tx_result
                .diagnostics
                .iter()
                .map(|d| format!("{}[{}]: {}", severity_str(&d.severity), d.code, d.message))
                .collect();
            push_failure(
                &mut rows,
                row_idx,
                row_key,
                format!("transaction rejected: {}", msgs.join("; ")),
            );
            continue;
        }

        let mut row_doc = match KdlAdapter.parse(tx_result.source_after.as_bytes()) {
            Ok(d) => d,
            Err(e) => {
                push_failure(
                    &mut rows,
                    row_idx,
                    row_key,
                    format!("post-transaction parse error: {}", e.message),
                );
                continue;
            }
        };

        {
            let mut text_src_diags: Vec<Diagnostic> = Vec::new();
            resolve_text_sources(host.fs, &mut row_doc, project_dir, &mut text_src_diags);
            let hard: Vec<String> = text_src_diags
                .iter()
                .filter(|d| d.is_error())
                .map(format_error_diag)
                .collect();
            if !hard.is_empty() {
                push_failure(
                    &mut rows,
                    row_idx,
                    row_key,
                    format!("text source error(s): {}", hard.join("; ")),
                );
                continue;
            }
        }

        let mut row_validation =
            zenith_core::validate_with_policy(&row_doc, &row_policy, &row_brand).diagnostics;
        let validation_errors: Vec<String> = row_validation
            .iter()
            .filter(|d| d.is_error())
            .map(format_error_diag)
            .collect();
        if !validation_errors.is_empty() {
            push_failure(
                &mut rows,
                row_idx,
                row_key,
                format!("validation error(s): {}", validation_errors.join("; ")),
            );
            if let Some(row) = rows.last_mut() {
                row.diagnostics = row_validation;
            }
            continue;
        }

        let mut row_images: Vec<(String, Arc<[u8]>)> = Vec::new();
        let row_assets = if asset_bindings.is_empty() {
            None
        } else {
            let Some(dir) = project_dir else {
                push_failure(
                    &mut rows,
                    row_idx,
                    row_key,
                    "internal: project directory unexpectedly missing".to_owned(),
                );
                continue;
            };
            let mut row_provider = build_asset_provider(host.fs, &doc, dir, false)
                .map_err(|e| MergeError::new(e.message))?;
            let mut row_asset_missing = false;
            for (binding, &col_idx) in asset_bindings.iter().zip(asset_binding_indices.iter()) {
                let cell = record.get(col_idx).unwrap_or("").trim();
                if cell.is_empty() {
                    continue;
                }
                let asset_id = row_asset_id(row_idx, &binding.column);
                let img_path = dir.join(cell);
                match host.fs.read(&img_path) {
                    Ok(bytes) => {
                        let bytes: Arc<[u8]> = bytes.into();
                        row_provider.register(&asset_id, AssetKind::Image, Arc::clone(&bytes));
                        row_images.push((asset_id, bytes));
                    }
                    Err(e) => {
                        push_failure(
                            &mut rows,
                            row_idx,
                            row_key.clone(),
                            format!(
                                "error[asset.missing]: asset '{}' file not found: '{}': {}",
                                asset_id,
                                img_path.display(),
                                e
                            ),
                        );
                        row_asset_missing = true;
                        break;
                    }
                }
            }
            if row_asset_missing {
                continue;
            }
            Some(row_provider)
        };

        if let Some(dir) = project_dir {
            let missing_diags = collect_missing_asset_diagnostics(host.fs, &row_doc, dir);
            let hard: Vec<String> = missing_diags
                .iter()
                .filter(|d| d.is_error())
                .map(format_error_diag)
                .collect();
            if !hard.is_empty() {
                push_failure(
                    &mut rows,
                    row_idx,
                    row_key,
                    format!("asset error(s): {}", hard.join("; ")),
                );
                continue;
            }
        }

        let page_count = row_doc.body.pages.len();
        if page_count == 0 {
            push_failure(
                &mut rows,
                row_idx,
                row_key,
                "row document has no pages".to_owned(),
            );
            continue;
        }

        let row_stem = match name_by_index {
            Some(col_idx) => sanitize_filename(record.get(col_idx).unwrap_or("")),
            None => format!("row-{:04}", row_idx + 1),
        };
        let page_filenames = row_filenames(&row_stem, page_count, format);

        let mut collided = false;
        for fname in &page_filenames {
            if used_names.contains(fname) {
                push_failure(
                    &mut rows,
                    row_idx,
                    row_key.clone(),
                    format!("output filename collision: {fname}"),
                );
                collided = true;
                break;
            }
        }
        if collided {
            continue;
        }

        let mut page_failures: Vec<String> = Vec::new();
        let mut diagnostics = std::mem::take(&mut row_validation);
        let mut page_images: Vec<(String, Vec<u8>)> = Vec::new();
        let mut row_scenes = Vec::new();

        let row_provider = row_assets.as_ref().unwrap_or(&template_assets);
        let prep = DocumentPrep::new(&row_doc, None, None).with_image_sizes(image_sizes(
            &row_doc,
            None,
            row_provider,
        ));
        let compiler = PageCompiler::new(&prep, &fonts);
        for page_index in 0..page_count {
            let mut compile_result = compiler.compile_page(page_index);
            compile_result.diagnostics = block_row_defects(
                zenith_core::apply_policy(compile_result.diagnostics, &row_policy),
                &row_policy,
            );

            let hard_diags: Vec<String> = compile_result
                .diagnostics
                .iter()
                .filter(|d| d.is_error())
                .map(format_error_diag)
                .collect();
            diagnostics.extend(std::mem::take(&mut compile_result.diagnostics));
            if !hard_diags.is_empty() {
                page_failures.push(format!(
                    "page {}: compile error(s): {}",
                    page_index + 1,
                    hard_diags.join("; ")
                ));
                continue;
            }

            let page_fname = match format.layout() {
                BatchLayout::PerPage => page_filenames.get(page_index),
                BatchLayout::PerRow => {
                    row_scenes.push(compile_result.scene);
                    continue;
                }
            };
            let Some(page_fname) = page_fname else {
                page_failures.push(format!("page {}: no output name", page_index + 1));
                continue;
            };
            let image_result = encode_batch_scene(
                options,
                &compile_result.scene,
                &fonts,
                row_provider,
                page_index + 1,
                policy.as_ref(),
            );
            match image_result {
                Ok((bytes, page_diagnostics)) => {
                    diagnostics.extend(page_diagnostics);
                    page_images.push((page_fname.clone(), bytes));
                }
                Err(e) => {
                    page_failures.push(format!(
                        "page {}: {}",
                        page_index + 1,
                        e.iter()
                            .map(|d| d.message.as_str())
                            .collect::<Vec<_>>()
                            .join("; ")
                    ));
                    if format.is_vector() {
                        diagnostics.extend(e);
                    }
                }
            }
        }
        if page_failures.is_empty()
            && let (BatchLayout::PerRow, Some(row_fname)) =
                (format.layout(), page_filenames.first())
        {
            let pages: Vec<usize> = (1..=page_count).collect();
            match encode_batch_pdf(
                options,
                &row_scenes,
                &pages,
                &fonts,
                row_provider,
                policy.as_ref(),
            ) {
                Ok((bytes, row_diagnostics)) => {
                    diagnostics.extend(row_diagnostics);
                    page_images.push((row_fname.clone(), bytes));
                }
                Err(e) => {
                    page_failures.push(
                        e.iter()
                            .map(|d| d.message.as_str())
                            .collect::<Vec<_>>()
                            .join("; "),
                    );
                    diagnostics.extend(e);
                }
            }
        }

        if !page_failures.is_empty() {
            push_failure(&mut rows, row_idx, row_key, page_failures.join("; "));
            if let Some(row) = rows.last_mut() {
                row.diagnostics = diagnostics;
            }
            continue;
        }

        let mut write_failed = false;
        let mut newly_written: Vec<String> = Vec::new();
        for (fname, bytes) in page_images {
            if let Err(err) = sink(RowOutput {
                row: row_idx,
                key: row_key.clone(),
                filename: fname.clone(),
                bytes,
            }) {
                push_failure(&mut rows, row_idx, row_key.clone(), err);
                if let Some(row) = rows.last_mut() {
                    row.diagnostics = std::mem::take(&mut diagnostics);
                    row.outputs = std::mem::take(&mut newly_written);
                }
                write_failed = true;
                break;
            }
            used_names.insert(fname.clone());
            newly_written.push(fname);
        }
        if write_failed {
            continue;
        }
        if let Some(combiner) = &mut combiner {
            combiner.add(row_idx, row_scenes, row_images);
        }
        rows.push(RowResult {
            row: row_idx,
            key: row_key,
            outputs: newly_written,
            diagnostics: Diagnostic::dedup(diagnostics),
            failure: None,
        });
    }

    let combined = combiner.map(|combiner| combiner.finish(options, &fonts, &rows));
    Ok(MergeReport { rows, combined })
}

fn push_failure(rows: &mut Vec<RowResult>, row: usize, key: Option<String>, reason: String) {
    rows.push(RowResult {
        row,
        key,
        outputs: Vec::new(),
        failure: Some(reason),
        diagnostics: Vec::new(),
    });
}

fn row_asset_id(row_idx: usize, column: &str) -> String {
    format!("merge.row.{}.asset.{}", row_idx, column)
}

fn row_add_asset_op(row_idx: usize, column: &str, src: &str) -> (String, Op) {
    let asset_id = row_asset_id(row_idx, column);
    let op = Op::AddAsset {
        id: asset_id.clone(),
        kind: "image".to_owned(),
        src: src.to_owned(),
        sha256: None,
        metadata: Box::new(AddAssetMetadata::default()),
    };
    (asset_id, op)
}

fn severity_str(severity: &Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Advisory => "advisory",
    }
}

fn format_parse_error(source: &str, message: &str, offset: Option<usize>) -> String {
    match offset {
        Some(off) => {
            let line = source.get(..off).unwrap_or("").lines().count().max(1);
            format!("line {line}: {message}")
        }
        None => message.to_owned(),
    }
}
