//! Workspace-confined scratch and candidate lifecycle capabilities.

use axp_core::{Error as AxpError, InProcessOutput, InProcessProviderBuilder, InvocationContext};
use serde_json::json;
use zenith_core::{KdlAdapter, KdlSource, validate};
use zenith_session::adapter::{OsClock, OsFs};
use zenith_session::{
    CandidateMeta, CandidateStatus, NewCandidate, StorePaths, bundle, finalize_candidates,
    get_scratch_snapshot, list_scratch, put_scratch, set_candidate_status, unbundle,
};
use zenith_tx::{merge_candidate_page, reconcile_candidate_tokens};

use crate::error::ZenithAxpError;
use crate::provider::registry::{
    PathConfinement, ProviderState, destructive_approval_annotations, mutating_annotations,
    optional_str, register_cap, require_fs_grant, required_string, resolve_read_root,
    resolve_workspace_input_path, resolve_workspace_output_path, resolve_write_root,
};
use crate::schema::{
    workspace_candidate_schema, workspace_finalize_schema, workspace_promote_schema,
    workspace_scratch_schema,
};

const WORKSPACE_STORE_DIR: &str = ".zenith/session";
const DEFAULT_DOC_ID: &str = "workspace";

fn parse_status(s: &str) -> Result<CandidateStatus, AxpError> {
    match s {
        "draft" => Ok(CandidateStatus::Draft),
        "selected" => Ok(CandidateStatus::Selected),
        "rejected" => Ok(CandidateStatus::Rejected),
        other => Err(AxpError::InvalidParams {
            reason: format!(
                "unknown candidate status `{other}`; expected draft, selected, or rejected"
            ),
        }),
    }
}

fn status_name(status: CandidateStatus) -> &'static str {
    match status {
        CandidateStatus::Draft => "draft",
        CandidateStatus::Selected => "selected",
        CandidateStatus::Rejected => "rejected",
    }
}

fn resolve_doc_id(
    raw_path: Option<&str>,
    confinement: &PathConfinement,
    enforce_fs_grants: bool,
    ctx: &InvocationContext,
) -> Result<String, AxpError> {
    match raw_path {
        Some(p) => {
            let root = resolve_read_root(confinement, ctx)?;
            let resolved = resolve_workspace_input_path(&root, p)?;
            require_fs_grant(enforce_fs_grants, ctx, &resolved, false)?;
            let normalized = p.replace('\\', "/");
            Ok(crate::state_provider::sha256_hex(normalized.as_bytes()))
        }
        None => Ok(DEFAULT_DOC_ID.to_owned()),
    }
}

pub(crate) fn register(
    mut b: InProcessProviderBuilder,
    state: &ProviderState,
) -> InProcessProviderBuilder {
    // 17. zenith.workspace.scratch
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.workspace.scratch",
            "List, create, or inspect workspace-confined scratch candidates",
            "zenith.workspace.scratch(action: list|new|show, path?: string, candidate_id?: string, status?: string, source?: string): object",
            workspace_scratch_schema(),
            None,
            destructive_approval_annotations(),
            move |params, ctx| {
                let st = st.clone();
                let action = required_string(params, "action").map(str::to_owned);
                let raw_path = optional_str(params, "path").map(str::to_owned);
                let candidate_id = optional_str(params, "candidate_id").map(str::to_owned);
                let status_str = optional_str(params, "status").map(str::to_owned);
                let inline_source = params
                    .get("source")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                let write_root_res = resolve_write_root(&st.confinement, &ctx);
                let ctx_clone = ctx;
                Box::pin(async move {
                    let action = action?;
                    let doc_id = resolve_doc_id(
                        raw_path.as_deref(),
                        &st.confinement,
                        st.enforce_fs_grants,
                        &ctx_clone,
                    )?;
                    let store_root = match action.as_str() {
                        "new" => {
                            let root = write_root_res?;
                            let dir = resolve_workspace_output_path(&root, WORKSPACE_STORE_DIR)?;
                            require_fs_grant(st.enforce_fs_grants, &ctx_clone, &dir, true)?;
                            dir
                        }
                        _ => {
                            let root = resolve_read_root(&st.confinement, &ctx_clone)?;
                            let dir = resolve_workspace_input_path(&root, WORKSPACE_STORE_DIR)?;
                            require_fs_grant(st.enforce_fs_grants, &ctx_clone, &dir, false)?;
                            dir
                        }
                    };
                    let paths = StorePaths::new(store_root);
                    let fs = OsFs;
                    let clock = OsClock;
                    match action.as_str() {
                        "list" => {
                            let entries = list_scratch(&fs, &paths, &doc_id)
                                .map_err(|e| ZenithAxpError::from(e).into_axp_error())?;
                            InProcessOutput::json(&json!({
                                "doc_id": doc_id,
                                "candidates": entries,
                            }))
                        }
                        "show" => {
                            let cid = candidate_id.ok_or_else(|| AxpError::InvalidParams {
                                reason: "action `show` requires `candidate_id`".to_owned(),
                            })?;
                            let entries = list_scratch(&fs, &paths, &doc_id)
                                .map_err(|e| ZenithAxpError::from(e).into_axp_error())?;
                            let entry = entries.iter().find(|e| e.id == cid).ok_or_else(|| {
                                AxpError::InvalidParams {
                                    reason: format!("candidate `{cid}` not found"),
                                }
                            })?;
                            let bytes = get_scratch_snapshot(&fs, &paths, &doc_id, entry)
                                .map_err(|e| ZenithAxpError::from(e).into_axp_error())?;
                            let text = String::from_utf8_lossy(&bytes).into_owned();
                            InProcessOutput::json(&json!({
                                "doc_id": doc_id,
                                "candidate_id": cid,
                                "source": text,
                            }))
                        }
                        "new" => {
                            let status = parse_status(status_str.as_deref().unwrap_or("draft"))?;
                            let source = match inline_source {
                                Some(s) => s,
                                None => st.engine.current_source().await,
                            };
                            let entry = put_scratch(
                                &fs,
                                &paths,
                                &clock,
                                &doc_id,
                                NewCandidate {
                                    page_id: "default",
                                    snapshot: source.as_bytes(),
                                    status,
                                    meta: CandidateMeta::default(),
                                },
                            )
                            .map_err(|e| ZenithAxpError::from(e).into_axp_error())?;
                            InProcessOutput::json(&json!({
                                "doc_id": doc_id,
                                "candidate": entry,
                            }))
                        }
                        other => Err(AxpError::InvalidParams {
                            reason: format!("unknown scratch action `{other}`"),
                        }),
                    }
                })
            }
        );
    }

    // 18. zenith.workspace.candidate
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.workspace.candidate",
            "Update the lifecycle status of a workspace-confined scratch candidate",
            "zenith.workspace.candidate(candidate_id: string, status: draft|selected|rejected, path?: string): object",
            workspace_candidate_schema(),
            None,
            destructive_approval_annotations(),
            move |params, ctx| {
                let st = st.clone();
                let raw_path = optional_str(params, "path").map(str::to_owned);
                let candidate_id = required_string(params, "candidate_id").map(str::to_owned);
                let status_str = required_string(params, "status").map(str::to_owned);
                let write_root_res = resolve_write_root(&st.confinement, &ctx);
                let ctx_clone = ctx;
                Box::pin(async move {
                    let cid = candidate_id?;
                    let status_str = status_str?;
                    let status = parse_status(&status_str)?;
                    let doc_id = resolve_doc_id(
                        raw_path.as_deref(),
                        &st.confinement,
                        st.enforce_fs_grants,
                        &ctx_clone,
                    )?;
                    let root = write_root_res?;
                    let store_root = resolve_workspace_output_path(&root, WORKSPACE_STORE_DIR)?;
                    require_fs_grant(st.enforce_fs_grants, &ctx_clone, &store_root, true)?;
                    let paths = StorePaths::new(store_root);
                    let fs = OsFs;
                    let clock = OsClock;
                    set_candidate_status(&fs, &paths, &clock, &doc_id, &cid, status)
                        .map_err(|e| ZenithAxpError::from(e).into_axp_error())?;
                    InProcessOutput::json(&json!({
                        "doc_id": doc_id,
                        "candidate_id": cid,
                        "status": status_str,
                    }))
                })
            }
        );
    }

    // 19. zenith.workspace.promote
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.workspace.promote",
            "Promote a selected scratch candidate page into a target document page",
            "zenith.workspace.promote(candidate_id: string, into_page: string, path?: string, id_suffix?: string): object",
            workspace_promote_schema(),
            None,
            mutating_annotations(false),
            move |params, ctx| {
                let st = st.clone();
                let raw_path = optional_str(params, "path").map(str::to_owned);
                let candidate_id = required_string(params, "candidate_id").map(str::to_owned);
                let into_page = required_string(params, "into_page").map(str::to_owned);
                let id_suffix = optional_str(params, "id_suffix")
                    .unwrap_or(".promoted")
                    .to_owned();
                let read_root_res = resolve_read_root(&st.confinement, &ctx);
                let write_root_res = resolve_write_root(&st.confinement, &ctx);
                let ctx_clone = ctx;
                Box::pin(async move {
                    let cid = candidate_id?;
                    let into_page = into_page?;
                    let doc_id = resolve_doc_id(
                        raw_path.as_deref(),
                        &st.confinement,
                        st.enforce_fs_grants,
                        &ctx_clone,
                    )?;
                    let write_root = write_root_res?;
                    let store_root =
                        resolve_workspace_output_path(&write_root, WORKSPACE_STORE_DIR)?;
                    require_fs_grant(st.enforce_fs_grants, &ctx_clone, &store_root, true)?;
                    let paths = StorePaths::new(store_root);
                    let fs = OsFs;

                    let entries = list_scratch(&fs, &paths, &doc_id)
                        .map_err(|e| ZenithAxpError::from(e).into_axp_error())?;
                    let entry = entries.iter().find(|e| e.id == cid).ok_or_else(|| {
                        AxpError::InvalidParams {
                            reason: format!("candidate not found: {cid}"),
                        }
                    })?;
                    if entry.status != CandidateStatus::Selected {
                        return Err(AxpError::InvalidParams {
                            reason: format!(
                                "candidate `{cid}` must have status `selected` to promote, got `{}`",
                                status_name(entry.status)
                            ),
                        });
                    }
                    let snap_bytes = get_scratch_snapshot(&fs, &paths, &doc_id, entry)
                        .map_err(|e| ZenithAxpError::from(e).into_axp_error())?;
                    let cand_doc = KdlAdapter
                        .parse(snap_bytes.as_slice())
                        .map_err(|e| ZenithAxpError::from(e).into_axp_error())?;
                    let source_page = if entry.page_id == "*" {
                        cand_doc
                            .body
                            .pages
                            .first()
                            .ok_or_else(|| AxpError::InvalidParams {
                                reason: format!("candidate snapshot `{cid}` has no pages"),
                            })?
                    } else {
                        cand_doc
                            .body
                            .pages
                            .iter()
                            .find(|p| p.id == entry.page_id)
                            .or_else(|| cand_doc.body.pages.first())
                            .ok_or_else(|| AxpError::InvalidParams {
                                reason: format!(
                                    "candidate snapshot `{cid}` has no page `{}` and no pages at all",
                                    entry.page_id
                                ),
                            })?
                    };

                    let main_bytes = match raw_path.as_deref() {
                        Some(p) => {
                            let read_root = read_root_res?;
                            let resolved = resolve_workspace_input_path(&read_root, p)?;
                            require_fs_grant(st.enforce_fs_grants, &ctx_clone, &resolved, false)?;
                            std::fs::read(&resolved).map_err(|err| AxpError::JobSpawn {
                                reason: format!("cannot read `{}`: {err}", resolved.display()),
                            })?
                        }
                        None => st.engine.current_source().await.into_bytes(),
                    };
                    let mut main_doc = KdlAdapter
                        .parse(main_bytes.as_slice())
                        .map_err(|e| ZenithAxpError::from(e).into_axp_error())?;
                    let target_page = main_doc
                        .body
                        .pages
                        .iter_mut()
                        .find(|p| p.id == into_page)
                        .ok_or_else(|| AxpError::InvalidParams {
                            reason: format!("target page `{into_page}` not found"),
                        })?;

                    merge_candidate_page(source_page, target_page, &id_suffix);
                    reconcile_candidate_tokens(&cand_doc.tokens, &mut main_doc.tokens);

                    let report = validate(&main_doc);
                    let errors: Vec<String> = report
                        .diagnostics
                        .iter()
                        .filter(|d| d.is_error())
                        .map(|d| format!("error[{}]: {}", d.code, d.message))
                        .collect();
                    if !errors.is_empty() {
                        return Err(AxpError::InvalidParams {
                            reason: format!(
                                "promote produced validation errors — document not written:\n{}",
                                errors.join("\n")
                            ),
                        });
                    }

                    let formatted =
                        KdlAdapter
                            .format(&main_doc)
                            .map_err(|e| AxpError::JobSpawn {
                                reason: format!("format error: {e}"),
                            })?;
                    let revision = match raw_path.as_deref() {
                        Some(p) => {
                            let target = resolve_workspace_output_path(&write_root, p)?;
                            require_fs_grant(st.enforce_fs_grants, &ctx_clone, &target, true)?;
                            std::fs::write(&target, &formatted).map_err(|err| {
                                AxpError::JobSpawn {
                                    reason: format!("cannot write `{}`: {err}", target.display()),
                                }
                            })?;
                            None
                        }
                        None => {
                            let next_source =
                                String::from_utf8(formatted).map_err(|err| AxpError::JobSpawn {
                                    reason: format!("formatted document is not valid UTF-8: {err}"),
                                })?;
                            Some(st.engine.commit_source(
                                next_source,
                                "workspace.promote".to_owned(),
                                1,
                            ))
                        }
                    };

                    InProcessOutput::json(&json!({
                        "doc_id": doc_id,
                        "candidate_id": cid,
                        "into_page": into_page,
                        "id_suffix": id_suffix,
                        "promoted": true,
                        "revision": revision,
                    }))
                })
            }
        );
    }

    // 20. zenith.workspace.finalize
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.workspace.finalize",
            "Finalize rejected scratch candidates, bundle a session store, or unbundle a portable archive",
            "zenith.workspace.finalize(op: finalize|bundle|unbundle, path?: string, out_path?: string, bundle_path?: string): object",
            workspace_finalize_schema(),
            None,
            destructive_approval_annotations(),
            move |params, ctx| {
                let st = st.clone();
                let op = required_string(params, "op").map(str::to_owned);
                let raw_path = optional_str(params, "path").map(str::to_owned);
                let out_path = optional_str(params, "out_path").map(str::to_owned);
                let bundle_path = optional_str(params, "bundle_path").map(str::to_owned);
                let read_root_res = resolve_read_root(&st.confinement, &ctx);
                let write_root_res = resolve_write_root(&st.confinement, &ctx);
                let ctx_clone = ctx;
                Box::pin(async move {
                    let op = op?;
                    let fs = OsFs;
                    match op.as_str() {
                        "finalize" => {
                            let doc_id = resolve_doc_id(
                                raw_path.as_deref(),
                                &st.confinement,
                                st.enforce_fs_grants,
                                &ctx_clone,
                            )?;
                            let write_root = write_root_res?;
                            let store_root =
                                resolve_workspace_output_path(&write_root, WORKSPACE_STORE_DIR)?;
                            require_fs_grant(st.enforce_fs_grants, &ctx_clone, &store_root, true)?;
                            let paths = StorePaths::new(store_root);
                            let report = finalize_candidates(&fs, &paths, &doc_id)
                                .map_err(|e| ZenithAxpError::from(e).into_axp_error())?;
                            InProcessOutput::json(&json!({
                                "op": "finalize",
                                "doc_id": doc_id,
                                "deleted": report.deleted,
                                "kept": report.kept,
                            }))
                        }
                        "bundle" => {
                            let out_rel = out_path.ok_or_else(|| AxpError::InvalidParams {
                                reason: "op `bundle` requires `out_path`".to_owned(),
                            })?;
                            let doc_id = resolve_doc_id(
                                raw_path.as_deref(),
                                &st.confinement,
                                st.enforce_fs_grants,
                                &ctx_clone,
                            )?;
                            let read_root = read_root_res?;
                            let store_root =
                                resolve_workspace_input_path(&read_root, WORKSPACE_STORE_DIR)?;
                            require_fs_grant(st.enforce_fs_grants, &ctx_clone, &store_root, false)?;
                            let write_root = write_root_res?;
                            let target = resolve_workspace_output_path(&write_root, &out_rel)?;
                            require_fs_grant(st.enforce_fs_grants, &ctx_clone, &target, true)?;
                            let paths = StorePaths::new(store_root);
                            let bytes = bundle(&fs, &paths, &doc_id)
                                .map_err(|e| ZenithAxpError::from(e).into_axp_error())?;
                            std::fs::write(&target, &bytes).map_err(|err| AxpError::JobSpawn {
                                reason: format!(
                                    "cannot write bundle `{}`: {err}",
                                    target.display()
                                ),
                            })?;
                            InProcessOutput::json(&json!({
                                "op": "bundle",
                                "doc_id": doc_id,
                                "out_path": out_rel,
                                "byte_len": bytes.len(),
                            }))
                        }
                        "unbundle" => {
                            let bundle_rel =
                                bundle_path.ok_or_else(|| AxpError::InvalidParams {
                                    reason: "op `unbundle` requires `bundle_path`".to_owned(),
                                })?;
                            let read_root = read_root_res?;
                            let source_bundle =
                                resolve_workspace_input_path(&read_root, &bundle_rel)?;
                            require_fs_grant(
                                st.enforce_fs_grants,
                                &ctx_clone,
                                &source_bundle,
                                false,
                            )?;
                            let write_root = write_root_res?;
                            let store_root =
                                resolve_workspace_output_path(&write_root, WORKSPACE_STORE_DIR)?;
                            require_fs_grant(st.enforce_fs_grants, &ctx_clone, &store_root, true)?;
                            let bytes = std::fs::read(&source_bundle).map_err(|err| {
                                AxpError::JobSpawn {
                                    reason: format!(
                                        "cannot read bundle `{}`: {err}",
                                        source_bundle.display()
                                    ),
                                }
                            })?;
                            let paths = StorePaths::new(store_root);
                            let restored_doc_id = unbundle(&fs, &paths, &bytes)
                                .map_err(|e| ZenithAxpError::from(e).into_axp_error())?;
                            InProcessOutput::json(&json!({
                                "op": "unbundle",
                                "doc_id": restored_doc_id,
                                "bundle_path": bundle_rel,
                            }))
                        }
                        other => Err(AxpError::InvalidParams {
                            reason: format!(
                                "unknown finalize op `{other}`; expected finalize, bundle, or unbundle"
                            ),
                        }),
                    }
                })
            }
        );
    }

    b
}
