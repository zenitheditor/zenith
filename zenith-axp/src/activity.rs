//! Real-time activity stream, presence snapshot, semantic UI tree, and studio
//! automation state types for Zenith's loopback automation protocol.

pub use axp_proto::{HOST_PRESENCE_URI, HostActor, HostPresence};
pub use axp_studio::{
    ACTIVITY_RING_CAPACITY, ActivityPhase, HUMAN_ACTIVE_TTL_MS, STATE_URI_STUDIO_ACTIVITY,
    STATE_URI_STUDIO_STATE, STATE_URI_STUDIO_UI_TREE, UiElementRect, UiTreeSnapshot,
    WindowGeometry, now_unix_ms,
};
use serde::{Deserialize, Serialize};

/// Actor emitting a Zenith studio activity event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZenithActor {
    /// Local interactive user editing source or manipulating the canvas.
    Human,
    /// Primary in-app AI Assistant orchestrator.
    Assistant,
    /// Delegated layout/design subagent worker.
    WorkerDesigner,
    /// Delegated perception/QA subagent worker.
    WorkerReviewer,
    /// External automation or MCP controller.
    ExternalController,
}

impl ZenithActor {
    /// Returns `true` when this actor is an AI orchestrator or delegated AI worker.
    #[must_use]
    pub const fn is_ai(self) -> bool {
        matches!(
            self,
            Self::Assistant | Self::WorkerDesigner | Self::WorkerReviewer
        )
    }

    /// Returns `true` when this actor is a delegated AI worker.
    #[must_use]
    pub const fn is_worker(self) -> bool {
        matches!(self, Self::WorkerDesigner | Self::WorkerReviewer)
    }
}

impl axp_studio::StudioActor for ZenithActor {
    const HUMAN: Self = Self::Human;
    const ASSISTANT: Self = Self::Assistant;

    fn is_ai(self) -> bool {
        Self::is_ai(self)
    }

    fn is_worker(self) -> bool {
        Self::is_worker(self)
    }
}

/// Monotonically sequenced real-time activity event published on [`ActivityBus`].
pub type ActivityEvent = axp_studio::ActivityEvent<ZenithActor>;

/// Point-in-time presence and activity summary served at `state://studio/activity`.
pub type ActivitySnapshot = axp_studio::ActivitySnapshot<ZenithActor>;

/// High-level studio automation state snapshot served at `state://studio/state`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StudioAutomationState {
    /// Active document title or path.
    pub doc_path: String,
    /// Monotonic document revision counter.
    pub revision: u64,
    /// Active page index (1-based).
    pub active_page: usize,
    /// Number of open editor sessions.
    pub editor_session_count: usize,
    /// Most recent status message, if any.
    pub status: Option<String>,
}

/// Thread-safe in-process activity event bus with bounded replay ring, presence tracking,
/// semantic UI tree storage, studio state snapshots, and AXP `HostStateStore` change notifications.
pub type ActivityBus = axp_studio::ActivityBus<ZenithActor, StudioAutomationState>;

/// Lazy AXP [`axp_core::StateProvider`] backed by a weak reference to [`ActivityBus`].
pub type StudioActivityStateProvider =
    axp_studio::ActivityStateProvider<ZenithActor, StudioAutomationState>;
