//! `motion.inspect {page?}`: return the compiled motion plan and export IR for
//! one page so the browser editor's Present Mode, Step Strip, and Inspector can
//! display build steps, presets, and speaker notes deterministically.

use serde::Deserialize;
use serde_json::{Value, json};
use zenith_core::{FontMissLog, resolve_tokens};
use zenith_motion::{build_slide_export_ir, compile_page_motion};
use zenith_pipeline::{RenderOptions, render_frame_at};

use super::common::{page_index, params};
use super::export::encode_base64;
use crate::ctx::{Ctx, pipeline_error};
use crate::error::EditorError;
use crate::fonts::missing_face_notices;
use crate::wire::DiagnosticOut;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MotionInspectParams {
    #[serde(default)]
    page: Option<usize>,
}

pub(crate) fn run(ctx: &mut Ctx<'_, '_>, raw: Value) -> Result<Value, EditorError> {
    let p: MotionInspectParams = params(ctx, raw)?;
    let display = ctx.display()?;
    let page_count = display.doc.body.pages.len();
    let index = page_index(ctx, p.page, page_count)?;
    let Some(page) = display.doc.body.pages.get(index) else {
        return Err(EditorError::new(
            "editor.page_out_of_range",
            format!(
                "page {} out of range (document has {page_count} page(s))",
                index + 1
            ),
        ));
    };

    let resolved = resolve_tokens(&display.doc.tokens).resolved;
    let plan = compile_page_motion(page, &resolved);
    let ir = build_slide_export_ir(&plan, Vec::new());
    let morph_keys: std::collections::BTreeMap<&str, &str> = page
        .motion
        .nodes
        .iter()
        .filter_map(|(id, nm)| nm.morph_key.as_deref().map(|k| (id.as_str(), k)))
        .collect();
    let authored_cues: std::collections::BTreeMap<&str, Vec<Value>> = page
        .motion
        .nodes
        .iter()
        .map(|(id, nm)| {
            let list = nm
                .cues
                .iter()
                .map(|c| {
                    json!({
                        "step": c.step,
                        "preset": c.preset,
                        "lines": c.lines,
                        "series": c.series,
                        "follow": c.follow,
                    })
                })
                .collect();
            (id.as_str(), list)
        })
        .collect();

    Ok(json!({
        "page": index + 1,
        "page_id": page.id,
        "page_count": page_count,
        "notes": page.motion.notes,
        "max_step": ir.max_step,
        "transition": ir.transition,
        "cues": ir.cues,
        "morph_keys": morph_keys,
        "authored_cues": authored_cues,
        "stale": display.stale,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MotionPreviewAtParams {
    #[serde(default)]
    page: Option<usize>,
    #[serde(default)]
    step: Option<u32>,
    #[serde(default)]
    time_sec: Option<f64>,
    #[serde(default)]
    scale: Option<f64>,
}

/// `motion.preview_at {page?, step?, time_sec?, scale?}`: rasterize a single
/// deterministic PNG frame without bulk stdout JSON buffering.
pub(crate) fn preview_at(ctx: &mut Ctx<'_, '_>, raw: Value) -> Result<Value, EditorError> {
    let p: MotionPreviewAtParams = params(ctx, raw)?;
    let display = ctx.display()?;
    let page_count = display.doc.body.pages.len();
    let index = page_index(ctx, p.page, page_count)?;
    let scale = p.scale.unwrap_or(1.0);
    if !scale.is_finite() || scale <= 0.0 || scale > 4.0 {
        return Err(EditorError::new(
            "editor.invalid_params",
            format!("scale must be in (0, 4], got {scale}"),
        ));
    }

    let log = FontMissLog::new();
    let env = ctx.env;
    let host = env.host.with_font_log(&log);
    let opts = RenderOptions::new(env.flags)
        .with_scale(scale)
        .with_data(env.data)
        .with_parsed(Some(&display.doc));

    ctx.work.compiles += 1;
    let artifact = render_frame_at(
        host,
        &display.text,
        env.project_dir,
        index + 1,
        p.step,
        p.time_sec,
        opts,
    )
    .map_err(|e| pipeline_error(&e, &display.text))?;

    let mut diag_out = DiagnosticOut::all(&artifact.diagnostics, &display.text);
    diag_out.extend(missing_face_notices(&log));

    Ok(json!({
        "format": "png",
        "mime": "image/png",
        "page": index + 1,
        "page_count": page_count,
        "step": artifact.frame.step,
        "time_sec": artifact.frame.time_sec,
        "width": artifact.frame.width,
        "height": artifact.frame.height,
        "bytes": artifact.frame.png.len(),
        "base64": encode_base64(&artifact.frame.png),
        "stale": display.stale,
        "diagnostics": diag_out,
    }))
}
