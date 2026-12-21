//! In-process AXP provider registering Zenith's deterministic design capabilities.

mod doc;
mod editor;
mod merge;
mod registry;
mod render;
mod ui;
mod workspace;

pub use axp_studio::{
    PathConfinement, resolve_workspace_input_path, resolve_workspace_output_path,
};
pub use registry::{
    ZENITH_CAPABILITY_NAMES, all_zenith_capabilities, all_zenith_session_capabilities,
    all_zenith_session_wire_capabilities, build_zenith_provider,
    build_zenith_provider_with_controller, build_zenith_provider_with_options,
    build_zenith_provider_with_roots,
};
