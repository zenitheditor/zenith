//! Strict JSON Schema 2020-12 definitions for all 21 Zenith capabilities.

use serde_json::{Value, json};

pub(crate) fn empty_object_schema() -> Value {
    json!({
        "type": "object",
        "properties": {},
        "additionalProperties": false
    })
}

pub(crate) fn schema_get_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "topic": {
                "type": "string",
                "enum": ["overview", "capabilities", "state_uris", "profile"]
            }
        },
        "additionalProperties": false
    })
}

pub(crate) fn fonts_list_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "include_local": { "type": "boolean" }
        },
        "additionalProperties": false
    })
}

pub(crate) fn doc_validate_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "source": { "type": "string" },
            "path": { "type": "string" },
            "project_dir": { "type": "string" }
        },
        "additionalProperties": false
    })
}

pub(crate) fn doc_inspect_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "source": { "type": "string" },
            "path": { "type": "string" },
            "node_id": { "type": "string" }
        },
        "additionalProperties": false
    })
}

pub(crate) fn doc_tokens_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "source": { "type": "string" },
            "path": { "type": "string" },
            "type_filter": { "type": "string" }
        },
        "additionalProperties": false
    })
}

pub(crate) fn doc_fmt_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "source": { "type": "string" },
            "path": { "type": "string" },
            "apply": { "type": "boolean" }
        },
        "additionalProperties": false
    })
}

pub(crate) fn doc_fix_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "source": { "type": "string" },
            "path": { "type": "string" },
            "project_dir": { "type": "string" },
            "apply": { "type": "boolean" }
        },
        "additionalProperties": false
    })
}

pub(crate) fn doc_tx_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "transaction": { "type": "object" },
            "dry_run": { "type": "boolean" },
            "expected_revision": { "type": "integer", "minimum": 1 }
        },
        "required": ["transaction"],
        "additionalProperties": false
    })
}

pub(crate) fn doc_theme_new_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "minLength": 1 },
            "scheme": { "type": "string", "enum": ["light", "dark"] },
            "primary": { "type": "string", "minLength": 7, "maxLength": 7, "pattern": "^#[0-9a-fA-F]{6}$" },
            "secondary": { "type": "string", "minLength": 7, "maxLength": 7, "pattern": "^#[0-9a-fA-F]{6}$" },
            "accent": { "type": "string", "minLength": 7, "maxLength": 7, "pattern": "^#[0-9a-fA-F]{6}$" },
            "neutral": { "type": "string", "minLength": 7, "maxLength": 7, "pattern": "^#[0-9a-fA-F]{6}$" },
            "info": { "type": "string", "minLength": 7, "maxLength": 7, "pattern": "^#[0-9a-fA-F]{6}$" },
            "success": { "type": "string", "minLength": 7, "maxLength": 7, "pattern": "^#[0-9a-fA-F]{6}$" },
            "warning": { "type": "string", "minLength": 7, "maxLength": 7, "pattern": "^#[0-9a-fA-F]{6}$" },
            "error": { "type": "string", "minLength": 7, "maxLength": 7, "pattern": "^#[0-9a-fA-F]{6}$" }
        },
        "required": ["name", "primary"],
        "additionalProperties": false
    })
}

pub(crate) fn render_page_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "format": {
                "type": "string",
                "enum": ["png", "pdf", "svg", "scene", "html", "email"]
            },
            "page": { "type": "integer", "minimum": 1 },
            "scale": { "type": "number", "exclusiveMinimum": 0, "maximum": 8 },
            "source": { "type": "string" },
            "path": { "type": "string" },
            "project_dir": { "type": "string" }
        },
        "additionalProperties": false
    })
}

pub(crate) fn perceive_page_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "page": { "type": "integer", "minimum": 1 },
            "source": { "type": "string" },
            "path": { "type": "string" },
            "project_dir": { "type": "string" }
        },
        "additionalProperties": false
    })
}

pub(crate) fn editor_open_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "source": { "type": "string" },
            "path": { "type": "string" },
            "project_dir": { "type": "string" },
            "label": { "type": "string" }
        },
        "additionalProperties": false
    })
}

pub(crate) fn editor_command_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "session_id": { "type": "string", "minLength": 1 },
            "command": { "type": "string", "minLength": 1 },
            "params": { "type": "object" },
            "version": { "type": "integer", "minimum": 0 }
        },
        "required": ["session_id", "command"],
        "additionalProperties": false
    })
}

pub(crate) fn editor_render_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "session_id": { "type": "string", "minLength": 1 },
            "page": { "type": "integer", "minimum": 1 },
            "scale": { "type": "number", "exclusiveMinimum": 0, "maximum": 4 }
        },
        "required": ["session_id"],
        "additionalProperties": false
    })
}

pub(crate) fn editor_close_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "session_id": { "type": "string", "minLength": 1 }
        },
        "required": ["session_id"],
        "additionalProperties": false
    })
}

pub(crate) fn workspace_scratch_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": { "type": "string", "enum": ["list", "new", "show"] },
            "path": { "type": "string" },
            "candidate_id": { "type": "string" },
            "status": { "type": "string", "enum": ["draft", "selected", "rejected"] },
            "source": { "type": "string" }
        },
        "required": ["action"],
        "additionalProperties": false
    })
}

pub(crate) fn workspace_candidate_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string" },
            "candidate_id": { "type": "string", "minLength": 1 },
            "status": { "type": "string", "enum": ["draft", "selected", "rejected"] }
        },
        "required": ["candidate_id", "status"],
        "additionalProperties": false
    })
}

pub(crate) fn workspace_promote_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string" },
            "candidate_id": { "type": "string", "minLength": 1 },
            "into_page": { "type": "string", "minLength": 1 },
            "id_suffix": { "type": "string" }
        },
        "required": ["candidate_id", "into_page"],
        "additionalProperties": false
    })
}

pub(crate) fn workspace_finalize_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "op": { "type": "string", "enum": ["finalize", "bundle", "unbundle"] },
            "path": { "type": "string" },
            "out_path": { "type": "string" },
            "bundle_path": { "type": "string" }
        },
        "required": ["op"],
        "additionalProperties": false
    })
}

pub(crate) fn merge_run_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "doc_source": { "type": "string" },
            "doc_path": { "type": "string" },
            "data_csv": { "type": "string" },
            "data_path": { "type": "string" },
            "project_dir": { "type": "string" },
            "out_dir": { "type": "string" },
            "name_by": { "type": "string" },
            "format": { "type": "string", "enum": ["png", "svg", "pdf"] },
            "raster_scale": { "type": "number", "exclusiveMinimum": 0, "maximum": 8.0 },
            "cmyk": { "type": "boolean" },
            "combine": { "type": "boolean" }
        },
        "additionalProperties": false
    })
}

pub(crate) fn ui_action_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": [
                    "select_nodes",
                    "clear_selection",
                    "set_active_page",
                    "set_zoom",
                    "set_pan",
                    "fit_view",
                    "set_tool",
                    "undo",
                    "redo",
                    "save",
                    "reload",
                    "execute_command",
                    "refresh_ui_tree"
                ]
            },
            "ids": { "type": "array", "items": { "type": "string" } },
            "page": { "type": "integer", "minimum": 1 },
            "zoom": { "type": "number", "exclusiveMinimum": 0 },
            "x": { "type": "number" },
            "y": { "type": "number" },
            "tool": { "type": "string" },
            "command": { "type": "string" },
            "args": {}
        },
        "required": ["action"],
        "additionalProperties": false
    })
}
