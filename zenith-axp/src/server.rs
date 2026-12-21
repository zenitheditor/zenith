//! Loopback HTTP JSON-RPC + SSE + MCP router wrapping an in-process [`AxpRuntime`].

use std::path::Path;

use axp_core::AxpRuntime;
use axp_proto::EnforcementTier;
pub use axp_studio::server::MAX_AXP_HTTP_BODY_BYTES;
use axp_studio::server::{build_loopback_router_with_policy, default_loopback_policy};
use axp_transport::{DEFAULT_MAX_REQUEST_BODY_BYTES, ServerPolicy};

use crate::error::ZenithAxpError;
use crate::provider::all_zenith_session_wire_capabilities;

/// Vendor AXP profile identifier for Zenith design studio capabilities.
pub const ZENITH_DESIGN_PROFILE: &str = "x-zenith.design";

/// Latest vendor profile version for [`ZENITH_DESIGN_PROFILE`].
pub const ZENITH_DESIGN_PROFILE_VERSION: &str = "1.0";

/// Supported vendor profile versions for [`ZENITH_DESIGN_PROFILE`].
pub const ZENITH_DESIGN_SUPPORTED_VERSIONS: &[&str] = &["1.0"];

/// Builds and validates the security-hardened loopback [`ServerPolicy`] for Zenith,
/// defaulting `min_protocol_version` to [`axp_proto::PROTOCOL_VERSION`].
pub fn build_loopback_policy(
    token: &str,
    workspace_root: impl AsRef<Path>,
) -> Result<ServerPolicy, ZenithAxpError> {
    build_loopback_policy_with_min_version(token, workspace_root, Some(axp_proto::PROTOCOL_VERSION))
}

/// Builds and validates the security-hardened loopback [`ServerPolicy`] for Zenith
/// with an optional `min_protocol_version` override.
pub fn build_loopback_policy_with_min_version(
    token: &str,
    workspace_root: impl AsRef<Path>,
    min_protocol_version: Option<&str>,
) -> Result<ServerPolicy, ZenithAxpError> {
    let root = workspace_root.as_ref();
    let mut policy = default_loopback_policy(token, root)?
        .with_enabled_profiles([
            "axp.core",
            "axp.execution",
            "axp.state",
            "axp.artifact",
            ZENITH_DESIGN_PROFILE,
        ])
        .with_vendor_profile_versions(ZENITH_DESIGN_PROFILE, ZENITH_DESIGN_SUPPORTED_VERSIONS)
        .with_allow_dev_none(true)
        .with_default_workspace_shared(root)?
        .with_default_sandbox_tier(EnforcementTier::DevNone)
        .with_default_capabilities_wire(&all_zenith_session_wire_capabilities())
        .map_err(|err| ZenithAxpError::InvalidInput(err.to_string()))?
        .with_title("Zenith Design Engine")
        .map_err(|err| ZenithAxpError::InvalidInput(err.to_string()))?
        .with_summary("Deterministic KDL design, layout, rendering, and perception AXP endpoint.")
        .map_err(|err| ZenithAxpError::InvalidInput(err.to_string()))?
        .with_max_request_body_bytes(DEFAULT_MAX_REQUEST_BODY_BYTES)
        .with_mcp_edge(true);
    if let Some(min_ver) = min_protocol_version {
        policy = policy.with_min_protocol_version(min_ver);
    }
    policy
        .validate_startup()
        .map_err(ZenithAxpError::InvalidInput)?;
    Ok(policy)
}

/// Builds a security-hardened loopback [`axum::Router`] backed by `runtime`, enforcing
/// bearer bootstrap token authentication, workspace root confinement, L0 discovery metadata,
/// default session policy for in-process Zenith capabilities, inbound MCP edge, and an explicit
/// [`MAX_AXP_HTTP_BODY_BYTES`] body limit.
pub fn build_loopback_router(
    runtime: AxpRuntime,
    token: &str,
    workspace_root: impl AsRef<Path>,
) -> Result<axum::Router, ZenithAxpError> {
    let policy = build_loopback_policy(token, workspace_root)?;
    Ok(build_loopback_router_with_policy(runtime, policy))
}
