//! Field schemas for motion transaction ops.

use super::OpFieldSchema;

const SET_PAGE_TRANSITION: &[OpFieldSchema] = &[
    OpFieldSchema {
        name: "page",
        ty: "page id",
        required: true,
    },
    OpFieldSchema {
        name: "kind",
        ty: "string | null",
        required: false,
    },
    OpFieldSchema {
        name: "duration_ms",
        ty: "f64",
        required: false,
    },
    OpFieldSchema {
        name: "duration_token",
        ty: "token ref",
        required: false,
    },
    OpFieldSchema {
        name: "easing",
        ty: "string",
        required: false,
    },
    OpFieldSchema {
        name: "easing_token",
        ty: "token ref",
        required: false,
    },
];

const SET_PAGE_NOTES: &[OpFieldSchema] = &[
    OpFieldSchema {
        name: "page",
        ty: "page id",
        required: true,
    },
    OpFieldSchema {
        name: "notes",
        ty: "string | null",
        required: false,
    },
];

const SET_NODE_MOTION: &[OpFieldSchema] = &[
    OpFieldSchema {
        name: "node",
        ty: "node id",
        required: true,
    },
    OpFieldSchema {
        name: "morph_key",
        ty: "string",
        required: false,
    },
    OpFieldSchema {
        name: "stagger_ms",
        ty: "f64",
        required: false,
    },
    OpFieldSchema {
        name: "step",
        ty: "u32",
        required: false,
    },
    OpFieldSchema {
        name: "preset",
        ty: "string",
        required: false,
    },
    OpFieldSchema {
        name: "trigger",
        ty: "enum: on-click|with-prev|after-prev",
        required: false,
    },
    OpFieldSchema {
        name: "delay_ms",
        ty: "f64",
        required: false,
    },
    OpFieldSchema {
        name: "duration_ms",
        ty: "f64",
        required: false,
    },
    OpFieldSchema {
        name: "duration_token",
        ty: "token ref",
        required: false,
    },
    OpFieldSchema {
        name: "easing",
        ty: "string",
        required: false,
    },
    OpFieldSchema {
        name: "easing_token",
        ty: "token ref",
        required: false,
    },
];

const CLEAR_NODE_MOTION: &[OpFieldSchema] = &[OpFieldSchema {
    name: "node",
    ty: "node id",
    required: true,
}];

pub(super) fn op_fields(name: &str) -> Option<&'static [OpFieldSchema]> {
    match name {
        "set_page_transition" => Some(SET_PAGE_TRANSITION),
        "set_page_notes" => Some(SET_PAGE_NOTES),
        "set_node_motion" => Some(SET_NODE_MOTION),
        "clear_node_motion" => Some(CLEAR_NODE_MOTION),
        _ => None,
    }
}
