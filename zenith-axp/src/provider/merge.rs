//! Mail-merge capability storing row outputs in `ArtifactStore` or a confined directory.

use std::path::PathBuf;

use axp_core::{Error as AxpError, InProcessOutput, InProcessProviderBuilder};
use axp_studio::{resolve_workspace_input_path, resolve_workspace_output_path};
use bytes::Bytes;
use serde_json::{Value, json};
use zenith_pipeline::merge::{
    BatchExportOptions, BatchFormat, MergeInput, RowOutput, run_merge_with_combine,
};

use crate::host_io::ScopedHost;
use crate::provider::registry::{
    ProviderState, mutating_annotations, optional_bool, optional_f64, optional_str, register_cap,
    require_fs_grant, resolve_read_root, resolve_write_root,
};
use crate::schema::merge_run_schema;

const MAX_MERGE_INPUT_BYTES: u64 = 16 * 1024 * 1024;

fn read_bounded_utf8(path: &std::path::Path, label: &str) -> Result<String, AxpError> {
    use std::io::Read as _;

    let file = std::fs::File::open(path).map_err(|err| AxpError::JobSpawn {
        reason: format!("failed to open `{}`: {err}", path.display()),
    })?;
    let mut buf = String::new();
    file.take(MAX_MERGE_INPUT_BYTES + 1)
        .read_to_string(&mut buf)
        .map_err(|err| AxpError::JobSpawn {
            reason: format!("failed to read `{}`: {err}", path.display()),
        })?;
    if buf.len() as u64 > MAX_MERGE_INPUT_BYTES {
        return Err(AxpError::InvalidParams {
            reason: format!(
                "{label} `{}` exceeds maximum size ({MAX_MERGE_INPUT_BYTES} bytes)",
                path.display()
            ),
        });
    }
    Ok(buf)
}

pub(crate) fn register(
    mut b: InProcessProviderBuilder,
    state: &ProviderState,
) -> InProcessProviderBuilder {
    let st = state.clone();
    register_cap!(
        b,
        "zenith.merge.run",
        "Mail-merge a .zen document over CSV rows into artifacts or workspace files.",
        "zenith.merge.run(doc_source?: string, doc_path?: string, data_csv?: string, data_path?: string, project_dir?: string, out_dir?: string, name_by?: string, format?: png|svg|pdf, raster_scale?: number, cmyk?: boolean, combine?: boolean): object",
        merge_run_schema(),
        None,
        mutating_annotations(false),
        move |params, ctx| {
            let st = st.clone();
            let doc_source = optional_str(params, "doc_source").map(str::to_owned);
            let doc_path = optional_str(params, "doc_path").map(str::to_owned);
            let data_csv = optional_str(params, "data_csv").map(str::to_owned);
            let data_path = optional_str(params, "data_path").map(str::to_owned);
            let project_dir_param = optional_str(params, "project_dir").map(str::to_owned);
            let out_dir_param = optional_str(params, "out_dir").map(str::to_owned);
            let name_by = optional_str(params, "name_by").map(str::to_owned);
            let format_str = optional_str(params, "format").unwrap_or("png").to_owned();
            let raster_scale = optional_f64(params, "raster_scale").unwrap_or(1.0);
            let cmyk_res = optional_bool(params, "cmyk");
            let combine_res = optional_bool(params, "combine");
            let read_root_res = resolve_read_root(&st.confinement, &ctx);
            let write_root_res = if out_dir_param.is_some() {
                Some(resolve_write_root(&st.confinement, &ctx))
            } else {
                None
            };
            let cancel_token = ctx.cancel_token.clone();
            let emitter = ctx.emitter.clone();

            // Resolve input paths & fs.read / fs.write grants synchronously before async block.
            let inputs_res: Result<_, AxpError> = (|| {
                let cmyk = cmyk_res?;
                let combine = combine_res?.unwrap_or(false);
                let format = match format_str.as_str() {
                    "png" => BatchFormat::Png,
                    "svg" => BatchFormat::Svg,
                    "pdf" => BatchFormat::Pdf,
                    other => {
                        return Err(AxpError::InvalidParams {
                            reason: format!("invalid format `{other}`; expected png, svg, or pdf"),
                        });
                    }
                };
                let options = BatchExportOptions {
                    format,
                    raster_scale,
                    cmyk,
                    impose: None,
                };
                options
                    .check()
                    .map_err(|reason| AxpError::InvalidParams { reason })?;

                let read_root = read_root_res?;
                let (doc_inline, doc_file, inferred_dir) = match (doc_source, doc_path) {
                    (Some(src), _) => (Some(src), None, None),
                    (None, Some(raw)) => {
                        let resolved = resolve_workspace_input_path(&read_root, &raw)?;
                        require_fs_grant(st.enforce_fs_grants, &ctx, &resolved, false)?;
                        let dir = resolved.parent().map(PathBuf::from);
                        (None, Some(resolved), dir)
                    }
                    (None, None) => {
                        return Err(AxpError::InvalidParams {
                            reason: "provide either doc_source or doc_path".to_owned(),
                        });
                    }
                };

                let (csv_inline, csv_file) = match (data_csv, data_path) {
                    (Some(csv), _) => (Some(csv), None),
                    (None, Some(raw)) => {
                        let resolved = resolve_workspace_input_path(&read_root, &raw)?;
                        require_fs_grant(st.enforce_fs_grants, &ctx, &resolved, false)?;
                        (None, Some(resolved))
                    }
                    (None, None) => {
                        return Err(AxpError::InvalidParams {
                            reason: "provide either data_csv or data_path".to_owned(),
                        });
                    }
                };

                let project_dir = match project_dir_param {
                    Some(raw) => {
                        let resolved = resolve_workspace_input_path(&read_root, &raw)?;
                        require_fs_grant(st.enforce_fs_grants, &ctx, &resolved, false)?;
                        Some(resolved)
                    }
                    None => inferred_dir,
                };

                let out_dir = match (out_dir_param, write_root_res) {
                    (Some(raw), Some(root_res)) => {
                        let write_root = root_res?;
                        let resolved = resolve_workspace_output_path(&write_root, &raw)?;
                        require_fs_grant(st.enforce_fs_grants, &ctx, &resolved, true)?;
                        Some(resolved)
                    }
                    _ => None,
                };

                Ok((
                    doc_inline,
                    doc_file,
                    csv_inline,
                    csv_file,
                    project_dir,
                    out_dir,
                    options,
                    combine,
                    read_root,
                ))
            })();

            Box::pin(async move {
                if cancel_token.is_cancelled() {
                    return Err(AxpError::JobCancelled);
                }
                let (
                    doc_inline,
                    doc_file,
                    csv_inline,
                    csv_file,
                    project_dir,
                    out_dir,
                    options,
                    combine,
                    read_root,
                ) = inputs_res?;

                let payload = tokio::task::spawn_blocking(move || -> Result<Value, AxpError> {
                    if cancel_token.is_cancelled() {
                        return Err(AxpError::JobCancelled);
                    }
                    let doc_src = match (doc_inline, doc_file) {
                        (Some(src), _) => src,
                        (None, Some(path)) => read_bounded_utf8(&path, "doc_path")?,
                        (None, None) => {
                            return Err(AxpError::InvalidParams {
                                reason: "provide either doc_source or doc_path".to_owned(),
                            });
                        }
                    };
                    let csv_src = match (csv_inline, csv_file) {
                        (Some(csv), _) => csv,
                        (None, Some(path)) => read_bounded_utf8(&path, "data_path")?,
                        (None, None) => {
                            return Err(AxpError::InvalidParams {
                                reason: "provide either data_csv or data_path".to_owned(),
                            });
                        }
                    };

                    if let Some(em) = &emitter {
                        em.emit_progress(5.0, "starting mail-merge", None);
                    }

                    let scoped_host = ScopedHost::confined(read_root);
                    let host = scoped_host.as_host();

                    let mut artifacts: Vec<Value> = Vec::new();
                    let mut written_paths: Vec<String> = Vec::new();
                    let mut processed_rows: usize = 0;

                    if let Some(dir) = &out_dir {
                        std::fs::create_dir_all(dir).map_err(|err| AxpError::JobSpawn {
                            reason: format!(
                                "failed to create output directory `{}`: {err}",
                                dir.display()
                            ),
                        })?;
                    }

                    let mut sink = |out: RowOutput| -> Result<(), String> {
                        if cancel_token.is_cancelled() {
                            return Err("operation cancelled".to_owned());
                        }
                        processed_rows = processed_rows.saturating_add(1);
                        if let Some(em) = &emitter {
                            em.emit_progress(
                                10.0,
                                format!("merging row {processed_rows}"),
                                Some(json!({ "row": out.row, "key": out.key })),
                            );
                        }
                        if let Some(dir) = &out_dir {
                            let path = dir.join(&out.filename);
                            std::fs::write(&path, &out.bytes).map_err(|err| {
                                format!("failed to write `{}`: {err}", path.display())
                            })?;
                            written_paths.push(path.display().to_string());
                            Ok(())
                        } else {
                            let emitter = emitter.as_ref().ok_or_else(|| {
                                "merge without out_dir requires an active job emitter to store artifacts"
                                    .to_owned()
                            })?;
                            let meta = emitter
                                .emit_artifact(options.format.media_type(), Bytes::from(out.bytes))
                                .map_err(|err| err.to_string())?;
                            artifacts.push(json!({
                                "row": out.row,
                                "key": out.key,
                                "filename": out.filename,
                                "artifact_id": meta.id,
                                "media_type": meta.media_type,
                                "byte_len": meta.byte_len,
                            }));
                            Ok(())
                        }
                    };

                    let report = run_merge_with_combine(
                        host,
                        MergeInput {
                            doc_src: &doc_src,
                            csv_src: &csv_src,
                            project_dir: project_dir.as_deref(),
                            name_by: name_by.as_deref(),
                            options,
                            combine,
                        },
                        &mut sink,
                    )
                    .map_err(|err| {
                        if cancel_token.is_cancelled() {
                            AxpError::JobCancelled
                        } else {
                            AxpError::InvalidParams {
                                reason: err.message,
                            }
                        }
                    })?;

                    if cancel_token.is_cancelled() {
                        return Err(AxpError::JobCancelled);
                    }

                    let combined_json = match report.combined {
                        Some(Ok(c)) => {
                            if let Some(dir) = &out_dir {
                                let path = dir.join("combined.pdf");
                                std::fs::write(&path, &c.bytes).map_err(|err| {
                                    AxpError::JobSpawn {
                                        reason: format!(
                                            "failed to write `{}`: {err}",
                                            path.display()
                                        ),
                                    }
                                })?;
                                json!({
                                    "status": "ok",
                                    "path": path.display().to_string(),
                                    "pages": c.pages,
                                    "rows": c.rows,
                                    "excluded_rows": c.excluded,
                                })
                            } else {
                                let emitter = emitter.as_ref().ok_or_else(|| {
                                    AxpError::JobSpawn {
                                        reason: "merge combine requires an active job emitter"
                                            .to_owned(),
                                    }
                                })?;
                                let meta = emitter
                                    .emit_artifact("application/pdf", Bytes::from(c.bytes))?;
                                json!({
                                    "status": "ok",
                                    "artifact_id": meta.id,
                                    "media_type": meta.media_type,
                                    "byte_len": meta.byte_len,
                                    "pages": c.pages,
                                    "rows": c.rows,
                                    "excluded_rows": c.excluded,
                                })
                            }
                        }
                        Some(Err(reason)) => json!({
                            "status": "failed",
                            "error": reason,
                        }),
                        None => Value::Null,
                    };

                    if let Some(em) = &emitter {
                        em.emit_progress(100.0, "mail-merge complete", None);
                    }

                    let written = report.rows.iter().filter(|r| r.failure.is_none()).count();
                    let failed = report.rows.iter().filter(|r| r.failure.is_some()).count();
                    let rows_json: Vec<Value> = report
                        .rows
                        .iter()
                        .map(|r| {
                            json!({
                                "row": r.row,
                                "key": r.key,
                                "status": if r.failure.is_none() { "ok" } else { "failed" },
                                "outputs": r.outputs,
                                "error": r.failure,
                            })
                        })
                        .collect();

                    let mut payload = json!({
                        "schema": "zenith-merge-v1",
                        "format": options.format.extension(),
                        "total_rows": report.rows.len(),
                        "written": written,
                        "failed": failed,
                        "rows": rows_json,
                    });
                    if let Some(obj) = payload.as_object_mut() {
                        if out_dir.is_some() {
                            obj.insert(
                                "outputs".to_owned(),
                                Value::Array(written_paths.into_iter().map(Value::String).collect()),
                            );
                        } else {
                            obj.insert("artifacts".to_owned(), Value::Array(artifacts));
                        }
                        if !combined_json.is_null() {
                            obj.insert("combined".to_owned(), combined_json);
                        }
                    }
                    Ok(payload)
                })
                .await
                .map_err(|e| AxpError::JobSpawn {
                    reason: format!("worker task failed: {e}"),
                })??;

                InProcessOutput::json(&payload)
            })
        }
    );

    b
}
