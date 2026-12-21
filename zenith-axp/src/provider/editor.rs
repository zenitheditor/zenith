//! Interactive `zenith-editor` session capabilities.

use axp_core::{Error as AxpError, InProcessOutput, InProcessProviderBuilder};
use bytes::Bytes;
use serde_json::{Value, json};

use crate::error::ZenithAxpError;
use crate::provider::registry::{
    ProviderState, mutating_annotations, optional_f64, optional_str, optional_usize,
    read_only_annotations, register_cap, required_string, resolve_source_param,
};
use crate::schema::{
    editor_close_schema, editor_command_schema, editor_open_schema, editor_render_schema,
    empty_object_schema,
};

pub(crate) fn register(
    mut b: InProcessProviderBuilder,
    state: &ProviderState,
) -> InProcessProviderBuilder {
    // 12. zenith.editor.open
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.editor.open",
            "Open a stateful zenith-editor session initialized from the active or supplied document",
            "zenith.editor.open(source?: string, path?: string, project_dir?: string, label?: string): object",
            editor_open_schema(),
            None,
            mutating_annotations(false),
            move |params, ctx| {
                let st = st.clone();
                let label = optional_str(params, "label").map(str::to_owned);
                let resolved =
                    resolve_source_param(params, &st.confinement, st.enforce_fs_grants, &ctx);
                Box::pin(async move {
                    let (src, dir) = resolved?.load().await?;
                    let out = st
                        .engine
                        .editor_open(src, dir, label)
                        .await
                        .map_err(ZenithAxpError::into_axp_error)?;
                    InProcessOutput::json(&out)
                })
            }
        );
    }

    // 13. zenith.editor.command
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.editor.command",
            "Execute a zenith-editor command against an open session (stale version maps to RevisionConflict)",
            "zenith.editor.command(session_id: string, command: string, params?: object, version?: integer): object",
            editor_command_schema(),
            None,
            mutating_annotations(false),
            move |params, ctx| {
                let st = st.clone();
                let session_id = required_string(params, "session_id").map(str::to_owned);
                let command = required_string(params, "command").map(str::to_owned);
                let cmd_params = params
                    .get("params")
                    .cloned()
                    .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
                let version = params.get("version").and_then(Value::as_u64);
                let emitter = ctx.emitter;
                Box::pin(async move {
                    let output = st
                        .engine
                        .editor_command(session_id?, command?, cmd_params, version)
                        .await
                        .map_err(ZenithAxpError::into_axp_error)?;
                    let artifact_id = if let Some(png_bytes) = output.png {
                        let emitter = emitter.ok_or_else(|| AxpError::JobSpawn {
                            reason: "editor render output requires an active job emitter"
                                .to_owned(),
                        })?;
                        let meta = emitter.emit_artifact("image/png", Bytes::from(png_bytes))?;
                        Some(meta.id)
                    } else {
                        None
                    };
                    InProcessOutput::json(&json!({
                        "version": output.version,
                        "result": output.result,
                        "artifact_id": artifact_id,
                    }))
                })
            }
        );
    }

    // 14. zenith.editor.render (emits PNG into ArtifactStore)
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.editor.render",
            "Render the active page of an open editor session to a PNG artifact",
            "zenith.editor.render(session_id: string, page?: integer, scale?: number): object",
            editor_render_schema(),
            None,
            read_only_annotations(),
            move |params, ctx| {
                let st = st.clone();
                let session_id = required_string(params, "session_id").map(str::to_owned);
                let page_res = optional_usize(params, "page");
                let scale = optional_f64(params, "scale").unwrap_or(1.0);
                let emitter = ctx.emitter;
                Box::pin(async move {
                    if !scale.is_finite() || !(0.1..=8.0).contains(&scale) {
                        return Err(AxpError::InvalidParams {
                            reason: format!(
                                "invalid `scale` {scale}; expected a finite number in 0.1..=8.0"
                            ),
                        });
                    }
                    let mut cmd_params = serde_json::Map::new();
                    if let Some(p) = page_res? {
                        cmd_params.insert("page".to_owned(), json!(p));
                    }
                    cmd_params.insert("scale".to_owned(), json!(scale));
                    let output = st
                        .engine
                        .editor_command(
                            session_id?,
                            "doc.render".to_owned(),
                            Value::Object(cmd_params),
                            None,
                        )
                        .await
                        .map_err(ZenithAxpError::into_axp_error)?;
                    let png_bytes = output.png.ok_or_else(|| AxpError::JobSpawn {
                        reason: "editor doc.render returned no PNG image".to_owned(),
                    })?;
                    let emitter = emitter.ok_or_else(|| AxpError::JobSpawn {
                        reason: "editor render requires an active job emitter to store artifacts"
                            .to_owned(),
                    })?;
                    let meta = emitter.emit_artifact("image/png", Bytes::from(png_bytes))?;
                    InProcessOutput::json(&json!({
                        "artifact_id": meta.id,
                        "media_type": meta.media_type,
                        "byte_len": meta.byte_len,
                        "version": output.version,
                        "metadata": output.result,
                    }))
                })
            }
        );
    }

    // 15. zenith.editor.sessions
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.editor.sessions",
            "List open interactive zenith-editor sessions",
            "zenith.editor.sessions(): object",
            empty_object_schema(),
            None,
            read_only_annotations(),
            move |_params, _ctx| {
                let st = st.clone();
                Box::pin(async move {
                    let out = st.engine.editor_list().await;
                    InProcessOutput::json(&out)
                })
            }
        );
    }

    // 16. zenith.editor.close
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.editor.close",
            "Close an open zenith-editor session",
            "zenith.editor.close(session_id: string): object",
            editor_close_schema(),
            None,
            mutating_annotations(true),
            move |params, _ctx| {
                let st = st.clone();
                let session_id = required_string(params, "session_id").map(str::to_owned);
                Box::pin(async move {
                    let out = st
                        .engine
                        .editor_close(&session_id?)
                        .await
                        .map_err(ZenithAxpError::into_axp_error)?;
                    InProcessOutput::json(&out)
                })
            }
        );
    }

    b
}
