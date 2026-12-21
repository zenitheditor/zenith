//! Strict JSON Schema 2020-12 definitions and runtime parameter validation
//! for `zenith-axp` capabilities.

mod defs;
mod validate;

pub(crate) use defs::{
    doc_fix_schema, doc_fmt_schema, doc_inspect_schema, doc_theme_new_schema, doc_tokens_schema,
    doc_tx_schema, doc_validate_schema, editor_close_schema, editor_command_schema,
    editor_open_schema, editor_render_schema, empty_object_schema, fonts_list_schema,
    merge_run_schema, perceive_page_schema, render_page_schema, schema_get_schema,
    ui_action_schema, workspace_candidate_schema, workspace_finalize_schema,
    workspace_promote_schema, workspace_scratch_schema,
};
pub(crate) use validate::validate_params_against_schema;
