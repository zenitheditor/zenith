//! Thin WASI wrapper over the shared `zenith-core-engine` protocol crate.

pub use zenith_core_engine::{
    MAX_REQUEST_BYTES, PROTOCOL_VERSION, PermissionMode, check_edit, error_response, handle_request,
};
