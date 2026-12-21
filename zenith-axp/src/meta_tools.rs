//! `ZenithAxpHost` exposing the thin LLM meta-tools (`find_tools`, `inspect_tools`,
//! `read_state`, `run_tool`, `approve_job`, `read_artifact`) and scoped session management.

use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use axp_core::{AxpRuntime, CapToken, CapabilitySet};
use axp_proto::{
    ApprovalDecision, Capability, DescribeBatchResponse, EnforcementTier, IndexResponse, JobId,
    JobRespondResponse, JobStartResponse, SessionId, StateListResponse, StateReadBatchResponse,
};
pub use axp_studio::ArtifactSlice;
use axp_studio::{RunTool, StudioHost};
use serde_json::Value;

use crate::activity::{ActivityBus, StudioActivityStateProvider};
use crate::controller::LiveStudioController;
use crate::engine::ZenithSessionEngine;
use crate::error::ZenithAxpError;
use crate::provider::{
    PathConfinement, all_zenith_session_capabilities, build_zenith_provider_with_controller,
};

const DEFAULT_ARTIFACT_LIMIT_BYTES: usize = 512 * 1024 * 1024;

/// Invokes the `axp_core` keeper helper subprocess entry point when requested by CLI flags.
pub fn run_keeper_helper_if_requested() {
    axp_core::keeper::run_helper_if_requested();
}

/// In-process Zenith AXP host combining [`StudioHost`] and [`ZenithSessionEngine`] behind
/// the 6 thin LLM meta-tools and scoped session lifecycle APIs.
#[derive(Clone)]
pub struct ZenithAxpHost {
    host: StudioHost,
    engine: Arc<ZenithSessionEngine>,
    live_controller: Arc<RwLock<Option<LiveStudioController>>>,
}

impl std::fmt::Debug for ZenithAxpHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZenithAxpHost").finish_non_exhaustive()
    }
}

impl ZenithAxpHost {
    /// Creates a new in-process [`ZenithAxpHost`] initialized with `source`.
    pub fn new(source: impl Into<String>) -> Result<Self, ZenithAxpError> {
        Self::with_path_confinement(source, PathConfinement::default())
    }

    /// Creates a new in-process [`ZenithAxpHost`] with explicit read/write root confinement.
    pub fn with_path_confinement(
        source: impl Into<String>,
        confinement: PathConfinement,
    ) -> Result<Self, ZenithAxpError> {
        Self::with_fs_grant_enforcement(source, confinement, false)
    }

    /// Creates a new in-process [`ZenithAxpHost`] with explicit `PathConfinement` and
    /// configurable `fs.read` / `fs.write` capability grant enforcement.
    pub fn with_fs_grant_enforcement(
        source: impl Into<String>,
        confinement: PathConfinement,
        enforce_fs_grants: bool,
    ) -> Result<Self, ZenithAxpError> {
        Self::with_durable_options(source, confinement, enforce_fs_grants, None, Duration::ZERO)
    }

    /// Creates a new in-process [`ZenithAxpHost`] with optional on-disk artifact storage,
    /// durable session persistence under `state_dir`, and `reattach_window`.
    pub fn with_durable_options(
        source: impl Into<String>,
        confinement: PathConfinement,
        enforce_fs_grants: bool,
        state_dir: Option<&Path>,
        reattach_window: Duration,
    ) -> Result<Self, ZenithAxpError> {
        let mut runtime = AxpRuntime::new();
        if let Some(dir) = state_dir {
            let artifacts = axp_core::ArtifactStore::on_disk(
                dir.join("artifacts"),
                DEFAULT_ARTIFACT_LIMIT_BYTES,
            )?;
            runtime = runtime.with_artifacts(artifacts);
            let durable = axp_core::durable::DurableStore::open(dir, "zenith-axp")?;
            let keeper_exe = if reattach_window.is_zero() {
                None
            } else {
                std::env::current_exe().ok()
            };
            let _restored = runtime.enable_durable_with_reattach_and_policy(
                durable,
                reattach_window,
                0,
                keeper_exe,
                axp_core::RestorePolicy::default(),
            )?;
        }
        let runtime = Arc::new(runtime);
        let engine = Arc::new(ZenithSessionEngine::new(
            source,
            runtime.state().clone(),
            confinement.read_root.clone(),
        )?);
        let live_controller = Arc::new(RwLock::new(None));
        let provider = build_zenith_provider_with_controller(
            engine.as_ref().clone(),
            confinement,
            enforce_fs_grants,
            Arc::clone(&live_controller),
        )?;
        runtime.register_provider(provider)?;
        let host = StudioHost::new(runtime);
        Ok(Self {
            host,
            engine,
            live_controller,
        })
    }

    /// Attaches an [`ActivityBus`] to this host's [`axp_core::HostStateStore`] for live
    /// `state.subscribe` notifications and registers a lazy [`StudioActivityStateProvider`].
    pub fn attach_activity_bus(&self, bus: Arc<ActivityBus>) {
        let store = self.host.runtime().state().clone();
        bus.attach_state_store(store.clone());
        store.register_provider(
            axp_studio::ACTIVITY_STATE_PROVIDER_ID,
            Arc::new(StudioActivityStateProvider::from_bus(&bus)),
        );
    }

    /// Attaches a [`LiveStudioController`] so `zenith.ui.action` dispatches to the live studio.
    pub fn attach_live_controller(&self, controller: LiveStudioController) {
        if let Ok(mut guard) = self.live_controller.write() {
            *guard = Some(controller);
        }
    }

    /// Borrows the underlying [`StudioHost`].
    #[must_use]
    pub fn studio_host(&self) -> &StudioHost {
        &self.host
    }

    /// Borrows the underlying [`AxpRuntime`].
    #[must_use]
    pub fn runtime(&self) -> &AxpRuntime {
        self.host.runtime().as_ref()
    }

    /// Borrows the authoritative [`ZenithSessionEngine`].
    #[must_use]
    pub fn engine(&self) -> &ZenithSessionEngine {
        self.engine.as_ref()
    }

    /// Opens a scoped AI session with all registered Zenith capabilities by default.
    pub async fn open_ai_session(
        &self,
        workspace: impl AsRef<Path>,
        tier: EnforcementTier,
        capabilities: Option<CapabilitySet>,
    ) -> Result<(SessionId, CapToken), ZenithAxpError> {
        let caps =
            capabilities.unwrap_or_else(|| CapabilitySet::new(all_zenith_session_capabilities()));
        let workspace_path = workspace.as_ref().to_path_buf();
        let (sid, token) = self.host.open_session(&workspace_path, tier, caps)?;
        self.engine.set_workspace_root(workspace_path).await;
        let rev_tag = self.engine.revision_tag().await;
        self.host.set_session_revision(&sid, rev_tag);
        Ok((sid, token))
    }

    /// Delegates an attenuated child subagent session linked to `parent_id`.
    pub async fn delegate_subagent_session(
        &self,
        parent_id: &SessionId,
        capabilities: &[Capability],
        ttl_secs: Option<u64>,
        allow_in_process_providers: Option<bool>,
    ) -> Result<(SessionId, EnforcementTier, CapToken), ZenithAxpError> {
        let (child_id, tier, token) = self.host.delegate_session(
            parent_id,
            capabilities,
            ttl_secs,
            allow_in_process_providers,
        )?;
        let rev_tag = self.engine.revision_tag().await;
        self.host.set_session_revision(&child_id, rev_tag);
        Ok((child_id, tier, token))
    }

    /// Closes a live session and all delegated child sessions recursively.
    pub fn close_session(&self, session_id: &SessionId) -> Result<usize, ZenithAxpError> {
        Ok(self.host.close_session(session_id)?)
    }

    /// Lists available host state URIs for `session_id`, optionally filtered by `prefix`.
    pub fn list_state(
        &self,
        session_id: &SessionId,
        prefix: Option<&str>,
    ) -> Result<StateListResponse, ZenithAxpError> {
        Ok(self.host.list_state(session_id, prefix)?)
    }

    /// Meta-tool 1 (`find_tools`): discovers session-visible capabilities.
    pub fn find_tools(
        &self,
        session_id: &SessionId,
        namespace: Option<&str>,
        query: Option<&str>,
        cursor: Option<&str>,
        limit: Option<usize>,
    ) -> Result<IndexResponse, ZenithAxpError> {
        Ok(self
            .host
            .find_tools(session_id, namespace, query, cursor, limit)?)
    }

    /// Meta-tool 2 (`inspect_tools`): fetches signatures, JSON Schemas, and annotations.
    pub fn inspect_tools(
        &self,
        session_id: &SessionId,
        names: &[String],
    ) -> Result<DescribeBatchResponse, ZenithAxpError> {
        Ok(self.host.inspect_tools(session_id, names)?)
    }

    /// Meta-tool 3 (`read_state`): reads one or more live host state snapshots by URI.
    pub fn read_state(
        &self,
        session_id: &SessionId,
        uris: &[String],
    ) -> Result<StateReadBatchResponse, ZenithAxpError> {
        Ok(self.host.read_state(session_id, uris)?)
    }

    /// Meta-tool 4 (`run_tool`): invokes a named capability with optional dry-run,
    /// optimistic revision guard, and bounded synchronous wait.
    pub async fn run_tool(
        &self,
        session_id: &SessionId,
        name: impl Into<String>,
        params: Value,
        dry_run: bool,
        expected_revision: Option<String>,
        wait_ms: Option<u64>,
    ) -> Result<JobStartResponse, ZenithAxpError> {
        let call = RunTool {
            name: name.into(),
            params,
            dry_run,
            expected_revision,
            wait_ms,
        };
        Ok(self.host.run_tool(session_id, call).await?)
    }

    /// Meta-tool 5 (`approve_job`): resolves a pending approval prompt on a paused job.
    pub fn approve_job(
        &self,
        session_id: &SessionId,
        job_id: &JobId,
        approval_id: impl Into<String>,
        decision: ApprovalDecision,
        input: Option<Value>,
    ) -> Result<JobRespondResponse, ZenithAxpError> {
        Ok(self
            .host
            .approve_job(session_id, job_id, approval_id, decision, input)?)
    }

    /// Meta-tool 6 (`read_artifact`): reads a content-addressed binary artifact or byte range.
    pub fn read_artifact(
        &self,
        artifact_id: &str,
        start: Option<u64>,
        end_exclusive: Option<u64>,
    ) -> Result<ArtifactSlice, ZenithAxpError> {
        Ok(self.host.read_artifact(artifact_id, start, end_exclusive)?)
    }
}
