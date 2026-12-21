//! Render and perception capabilities storing binary outputs in `ArtifactStore`.

use axp_core::{Error as AxpError, InProcessOutput, InProcessProviderBuilder};
use bytes::Bytes;
use serde_json::{Value, json};

use crate::error::ZenithAxpError;
use crate::provider::registry::{
    ProviderState, optional_f64, optional_str, optional_usize, read_only_annotations, register_cap,
    resolve_source_param,
};
use crate::schema::{perceive_page_schema, render_page_schema};

pub(crate) fn register(
    mut b: InProcessProviderBuilder,
    state: &ProviderState,
) -> InProcessProviderBuilder {
    // 10. zenith.render.page (writes bytes into ArtifactStore; never base64-inlines!)
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.render.page",
            "Render a page to PNG, PDF, SVG, scene JSON, HTML, or email and emit content-addressed artifacts",
            "zenith.render.page(format?: png|pdf|svg|scene|html|email, page?: integer, scale?: number, source?: string, path?: string): object",
            render_page_schema(),
            None,
            read_only_annotations(),
            move |params, ctx| {
                let st = st.clone();
                let format = optional_str(params, "format").unwrap_or("png").to_owned();
                let page_res = optional_usize(params, "page");
                let scale = optional_f64(params, "scale").unwrap_or(1.0);
                let resolved =
                    resolve_source_param(params, &st.confinement, st.enforce_fs_grants, &ctx);
                let cancel_token = ctx.cancel_token.clone();
                let emitter = ctx.emitter;
                Box::pin(async move {
                    if cancel_token.is_cancelled() {
                        return Err(AxpError::JobCancelled);
                    }
                    let page = page_res?.unwrap_or(1);
                    let (src, dir) = resolved?.load().await?;
                    if let Some(em) = &emitter {
                        em.emit_progress(10.0, format!("rendering page {page} as {format}"), None);
                    }
                    if cancel_token.is_cancelled() {
                        return Err(AxpError::JobCancelled);
                    }
                    let rendered = st
                        .engine
                        .render_page(format, page, scale, src, dir)
                        .await
                        .map_err(ZenithAxpError::into_axp_error)?;
                    if cancel_token.is_cancelled() {
                        return Err(AxpError::JobCancelled);
                    }
                    let emitter = emitter.ok_or_else(|| AxpError::JobSpawn {
                        reason: "render requires an active job emitter to store artifacts"
                            .to_owned(),
                    })?;
                    emitter.emit_progress(90.0, "emitting render artifacts", None);
                    let meta =
                        emitter.emit_artifact(rendered.media_type, Bytes::from(rendered.bytes))?;
                    let mut payload = json!({
                        "artifact_id": meta.id,
                        "media_type": meta.media_type,
                        "byte_len": meta.byte_len,
                        "metadata": rendered.metadata,
                    });
                    if let Some(text_bytes) = rendered.text_bytes
                        && let Some(obj) = payload.as_object_mut()
                    {
                        let text_meta = emitter
                            .emit_artifact("text/plain; charset=utf-8", Bytes::from(text_bytes))?;
                        obj.insert(
                            "text_artifact".to_owned(),
                            json!({
                                "artifact_id": text_meta.id,
                                "media_type": text_meta.media_type,
                                "byte_len": text_meta.byte_len,
                            }),
                        );
                    }
                    if !rendered.attachments.is_empty()
                        && let Some(obj) = payload.as_object_mut()
                    {
                        let mut emitted = Vec::with_capacity(rendered.attachments.len());
                        for att in rendered.attachments {
                            let att_meta =
                                emitter.emit_artifact(att.media_type, Bytes::from(att.bytes))?;
                            emitted.push(json!({
                                "content_id": att.content_id,
                                "filename": att.filename,
                                "media_type": att_meta.media_type,
                                "artifact_id": att_meta.id,
                                "byte_len": att_meta.byte_len,
                            }));
                        }
                        obj.insert("attachments".to_owned(), Value::Array(emitted));
                    }
                    InProcessOutput::json(&payload)
                })
            }
        );
    }

    // 11. zenith.perceive.page
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.perceive.page",
            "Measure deterministic page perception metrics from a scale-1 render",
            "zenith.perceive.page(page?: integer, source?: string, path?: string, project_dir?: string): object",
            perceive_page_schema(),
            None,
            read_only_annotations(),
            move |params, ctx| {
                let st = st.clone();
                let page_res = optional_usize(params, "page");
                let resolved =
                    resolve_source_param(params, &st.confinement, st.enforce_fs_grants, &ctx);
                let cancel_token = ctx.cancel_token.clone();
                let emitter = ctx.emitter;
                Box::pin(async move {
                    if cancel_token.is_cancelled() {
                        return Err(AxpError::JobCancelled);
                    }
                    let page = page_res?;
                    let (src, dir) = resolved?.load().await?;
                    if cancel_token.is_cancelled() {
                        return Err(AxpError::JobCancelled);
                    }
                    if let Some(em) = &emitter {
                        em.emit_progress(15.0, "analyzing page perception metrics", None);
                    }
                    let out = st
                        .engine
                        .perceive_page(page, src, dir)
                        .await
                        .map_err(ZenithAxpError::into_axp_error)?;
                    InProcessOutput::json(&out)
                })
            }
        );
    }

    b
}
