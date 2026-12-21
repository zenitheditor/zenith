//! In-process AXP host runtime, deterministic design capabilities,
//! thin LLM meta-tools, and loopback HTTP router for Zenith.

#[cfg(not(target_arch = "wasm32"))]
mod activity;
#[cfg(not(target_arch = "wasm32"))]
mod controller;
#[cfg(not(target_arch = "wasm32"))]
mod engine;
#[cfg(not(target_arch = "wasm32"))]
mod error;
#[cfg(not(target_arch = "wasm32"))]
pub mod host_io;
#[cfg(not(target_arch = "wasm32"))]
mod meta_tools;
#[cfg(not(target_arch = "wasm32"))]
mod provider;
#[cfg(not(target_arch = "wasm32"))]
mod schema;
#[cfg(not(target_arch = "wasm32"))]
mod server;
#[cfg(not(target_arch = "wasm32"))]
mod state_provider;
#[cfg(not(target_arch = "wasm32"))]
mod stdio;

#[cfg(not(target_arch = "wasm32"))]
pub use activity::{
    ACTIVITY_RING_CAPACITY, ActivityBus, ActivityEvent, ActivityPhase, ActivitySnapshot,
    HOST_PRESENCE_URI, HUMAN_ACTIVE_TTL_MS, HostActor, HostPresence, STATE_URI_STUDIO_ACTIVITY,
    STATE_URI_STUDIO_STATE, STATE_URI_STUDIO_UI_TREE, StudioActivityStateProvider,
    StudioAutomationState, UiElementRect, UiTreeSnapshot, WindowGeometry, ZenithActor, now_unix_ms,
};
#[cfg(not(target_arch = "wasm32"))]
pub use controller::{
    LiveActionEnvelope, LiveActionReceiver, LiveStudioController, StudioAction, StudioActionResult,
};
#[cfg(not(target_arch = "wasm32"))]
pub use engine::{
    STATE_URI_DOCUMENT_DIAGNOSTICS, STATE_URI_DOCUMENT_HISTORY, STATE_URI_DOCUMENT_OUTLINE,
    STATE_URI_DOCUMENT_SOURCE, STATE_URI_DOCUMENT_TOKENS, STATE_URI_EDITOR_SESSIONS,
    STATE_URI_PROJECT_SUMMARY, STATE_URI_SELECTION_ACTIVE, STATE_URI_WORKSPACE_FILES,
    ZenithSessionEngine,
};
#[cfg(not(target_arch = "wasm32"))]
pub use error::ZenithAxpError;
#[cfg(not(target_arch = "wasm32"))]
pub use host_io::{
    NativeConfig, NativeFs, NativeLocalFonts, ScopedHost, ThreadPoolRunner, font_index_path,
    global_config_path, os_font_dirs,
};
#[cfg(not(target_arch = "wasm32"))]
pub use meta_tools::{ArtifactSlice, ZenithAxpHost, run_keeper_helper_if_requested};
#[cfg(not(target_arch = "wasm32"))]
pub use provider::{
    PathConfinement, ZENITH_CAPABILITY_NAMES, all_zenith_capabilities,
    all_zenith_session_capabilities, all_zenith_session_wire_capabilities, build_zenith_provider,
    build_zenith_provider_with_controller, build_zenith_provider_with_options,
    build_zenith_provider_with_roots, resolve_workspace_input_path, resolve_workspace_output_path,
};
#[cfg(not(target_arch = "wasm32"))]
pub use server::{
    MAX_AXP_HTTP_BODY_BYTES, ZENITH_DESIGN_PROFILE, ZENITH_DESIGN_PROFILE_VERSION,
    ZENITH_DESIGN_SUPPORTED_VERSIONS, build_loopback_policy,
    build_loopback_policy_with_min_version, build_loopback_router,
};
#[cfg(not(target_arch = "wasm32"))]
pub use stdio::{serve_stdio, serve_stdio_io};
