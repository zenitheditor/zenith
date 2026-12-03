//! `motion.inspect {page?}`: return the compiled motion plan and export IR for
//! one page so the browser editor's Present Mode, Step Strip, and Inspector can
//! display build steps, presets, and speaker notes deterministically.

use serde::Deserialize;
use serde_json::{Value, json};
use zenith_core::resolve_tokens;
use zenith_motion::{build_slide_export_ir, compile_page_motion};

use super::common::{page_index, params};
use crate::ctx::Ctx;
use crate::error::EditorError;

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

    Ok(json!({
        "page": index + 1,
        "page_id": page.id,
        "page_count": page_count,
        "notes": page.motion.notes,
        "max_step": ir.max_step,
        "transition": ir.transition,
        "cues": ir.cues,
        "morph_keys": morph_keys,
        "stale": display.stale,
    }))
}
