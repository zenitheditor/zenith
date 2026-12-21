//! Live studio action channel for routing `zenith.ui.action` AXP calls into a running UI.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

use crate::activity::StudioAutomationState;

const LIVE_ACTION_CHANNEL_CAPACITY: usize = 64;

/// Declarative action dispatched by `zenith.ui.action` to an attached live studio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum StudioAction {
    /// Selects the given node IDs on the canvas.
    SelectNodes { ids: Vec<String> },
    /// Clears the current canvas selection.
    ClearSelection,
    /// Switches the active page (1-based index).
    SetActivePage { page: usize },
    /// Sets the canvas zoom factor.
    SetZoom { zoom: f64 },
    /// Sets the canvas pan offset.
    SetPan { x: f64, y: f64 },
    /// Fits the active page in the viewport.
    FitView,
    /// Selects an editor tool by name.
    SetTool { tool: String },
    /// Undoes the last document edit.
    Undo,
    /// Redoes the last undone edit.
    Redo,
    /// Saves the active document.
    Save,
    /// Reloads the active document from disk.
    Reload,
    /// Runs a named studio command with optional JSON arguments.
    ExecuteCommand {
        command: String,
        #[serde(default)]
        args: Value,
    },
    /// Requests a fresh semantic UI tree snapshot.
    RefreshUiTree,
}

impl StudioAction {
    /// Returns the canonical `snake_case` action identifier.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::SelectNodes { .. } => "select_nodes",
            Self::ClearSelection => "clear_selection",
            Self::SetActivePage { .. } => "set_active_page",
            Self::SetZoom { .. } => "set_zoom",
            Self::SetPan { .. } => "set_pan",
            Self::FitView => "fit_view",
            Self::SetTool { .. } => "set_tool",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Save => "save",
            Self::Reload => "reload",
            Self::ExecuteCommand { .. } => "execute_command",
            Self::RefreshUiTree => "refresh_ui_tree",
        }
    }
}

/// Structured result returned by the live studio for a [`StudioAction`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudioActionResult {
    /// Whether the action completed successfully.
    pub ok: bool,
    /// Human-readable summary of the outcome.
    pub summary: String,
    /// Optional transient UI toast message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toast: Option<String>,
    /// Optional updated studio automation state snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<StudioAutomationState>,
    /// Optional action-specific JSON payload.
    #[serde(default)]
    pub data: Value,
}

impl StudioActionResult {
    /// Constructs a failed [`StudioActionResult`] with the given summary message.
    #[must_use]
    pub fn error(summary: impl Into<String>) -> Self {
        Self {
            ok: false,
            summary: summary.into(),
            toast: None,
            state: None,
            data: Value::Null,
        }
    }
}

/// Action request paired with its oneshot reply channel.
#[derive(Debug)]
pub struct LiveActionEnvelope {
    /// Requested action.
    pub action: StudioAction,
    /// Reply channel carrying the action outcome.
    pub reply_tx: oneshot::Sender<Result<StudioActionResult, String>>,
}

/// Cloneable sender handle attached to a [`crate::ZenithAxpHost`] for dispatching
/// `zenith.ui.action` calls to a live studio loop.
#[derive(Clone, Debug)]
pub struct LiveStudioController {
    tx: mpsc::Sender<LiveActionEnvelope>,
}

impl LiveStudioController {
    /// Creates a bounded `(LiveStudioController, LiveActionReceiver)` pair.
    #[must_use]
    pub fn channel() -> (Self, LiveActionReceiver) {
        let (tx, rx) = mpsc::channel(LIVE_ACTION_CHANNEL_CAPACITY);
        (Self { tx }, LiveActionReceiver { rx })
    }

    /// Dispatches `action` to the live studio and awaits its reply.
    pub async fn dispatch(&self, action: StudioAction) -> Result<StudioActionResult, String> {
        let (reply_tx, reply_rx) = oneshot::channel();
        let envelope = LiveActionEnvelope { action, reply_tx };
        self.tx
            .send(envelope)
            .await
            .map_err(|_| "live studio controller is closed".to_owned())?;
        reply_rx
            .await
            .map_err(|_| "live studio dropped action reply channel".to_owned())?
    }

    /// Returns `true` when the receiving studio loop has dropped.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }
}

/// Receiver end of a [`LiveStudioController`] channel owned by the studio loop.
#[derive(Debug)]
pub struct LiveActionReceiver {
    rx: mpsc::Receiver<LiveActionEnvelope>,
}

impl LiveActionReceiver {
    /// Awaits the next [`LiveActionEnvelope`], returning `None` when all senders drop.
    pub async fn recv(&mut self) -> Option<LiveActionEnvelope> {
        self.rx.recv().await
    }

    /// Attempts to receive the next [`LiveActionEnvelope`] without waiting.
    pub fn try_recv(&mut self) -> Result<LiveActionEnvelope, mpsc::error::TryRecvError> {
        self.rx.try_recv()
    }
}
