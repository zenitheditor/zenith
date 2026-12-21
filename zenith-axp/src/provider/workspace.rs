//! Workspace-confined scratch and candidate lifecycle capabilities.

use axp_core::{Error as AxpError, InProcessOutput, InProcessProviderBuilder};
use serde_json::json;
use zenith_session::adapter::{OsClock, OsFs};
use zenith_session::{
    CandidateMeta, CandidateStatus, NewCandidate, StorePaths, get_scratch_snapshot, list_scratch,
    put_scratch, set_candidate_status,
};

use crate::error::ZenithAxpError;
use crate::provider::registry::{
    ProviderState, destructive_approval_annotations, optional_str, register_cap, require_fs_grant,
    required_string, resolve_read_root, resolve_workspace_input_path,
    resolve_workspace_output_path, resolve_write_root,
};
use crate::schema::{workspace_candidate_schema, workspace_scratch_schema};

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
                    let doc_id = match raw_path.as_deref() {
                        Some(p) => {
                            let root = resolve_read_root(&st.confinement, &ctx_clone)?;
                            let resolved = resolve_workspace_input_path(&root, p)?;
                            require_fs_grant(st.enforce_fs_grants, &ctx_clone, &resolved, false)?;
                            let normalized = p.replace('\\', "/");
                            crate::state_provider::sha256_hex(normalized.as_bytes())
                        }
                        None => DEFAULT_DOC_ID.to_owned(),
                    };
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
                let read_root_res = resolve_read_root(&st.confinement, &ctx);
                let write_root_res = resolve_write_root(&st.confinement, &ctx);
                let ctx_clone = ctx;
                Box::pin(async move {
                    let cid = candidate_id?;
                    let status_str = status_str?;
                    let status = parse_status(&status_str)?;
                    let doc_id = match raw_path.as_deref() {
                        Some(p) => {
                            let root = read_root_res?;
                            let resolved = resolve_workspace_input_path(&root, p)?;
                            require_fs_grant(st.enforce_fs_grants, &ctx_clone, &resolved, false)?;
                            let normalized = p.replace('\\', "/");
                            crate::state_provider::sha256_hex(normalized.as_bytes())
                        }
                        None => DEFAULT_DOC_ID.to_owned(),
                    };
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

    b
}
