//! [`Shared`]: the state every server thread reaches.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};
use zenith_axp::{
    ActivityBus, ActivityPhase, StudioAutomationState, UiElementRect, UiTreeSnapshot,
    WindowGeometry, ZenithActor,
};
use zenith_editor::Request;

use super::events::Hub;
use super::guard::Guard;
use super::images::ImageCache;
use super::slots::Slots;
use crate::edit::browser::LaunchFile;
use crate::edit::doc::DocState;
use crate::edit::http::Limits;

pub(crate) type AxpSourceTx = tokio::sync::watch::Sender<Option<(u64, String, String)>>;

/// One server's document, image cache, event hub, and request checks.
pub(crate) struct Shared {
    pub(crate) doc: Mutex<DocState>,
    pub(crate) images: Mutex<ImageCache>,
    pub(crate) hub: Hub,
    pub(crate) guard: Guard,
    pub(crate) limits: Limits,
    /// The bound address.
    pub(crate) addr: SocketAddr,
    /// Open-connection caps.
    pub(crate) slots: Arc<Slots>,
    /// The browser redirect file, until the first authenticated request.
    pub(crate) launch: Mutex<Option<LaunchFile>>,
    /// Shared activity bus backing `state://host/presence` and `state://studio/*`.
    pub(crate) activity: Arc<ActivityBus>,
    axp_shutdown: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    axp_source_tx: Mutex<Option<AxpSourceTx>>,
    axp_sync_seq: AtomicU64,
    last_applied_axp_rev: AtomicU64,
    /// A stop signal arrived while the session had unsaved edits. The next
    /// one discards them. Cleared when the session is clean again.
    pub(crate) stop_armed: AtomicBool,
    stop: AtomicBool,
}

impl Shared {
    pub(crate) fn new(
        doc: DocState,
        hub: Hub,
        guard: Guard,
        addr: SocketAddr,
        slots: Arc<Slots>,
    ) -> Self {
        Self {
            doc: Mutex::new(doc),
            images: Mutex::new(ImageCache::default()),
            hub,
            guard,
            limits: Limits::default(),
            addr,
            slots,
            launch: Mutex::new(None),
            activity: Arc::new(ActivityBus::new()),
            axp_shutdown: Mutex::new(None),
            axp_source_tx: Mutex::new(None),
            axp_sync_seq: AtomicU64::new(0),
            last_applied_axp_rev: AtomicU64::new(0),
            stop_armed: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        }
    }

    /// Register the oneshot sender that stops the optional AXP listener.
    pub(crate) fn set_axp_shutdown(&self, tx: tokio::sync::oneshot::Sender<()>) {
        *self
            .axp_shutdown
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(tx);
    }

    /// Register the channel sender used to push live edits to the co-hosted AXP host.
    pub(crate) fn set_axp_source_tx(&self, tx: AxpSourceTx) {
        *self
            .axp_source_tx
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(tx);
    }

    /// Clear the live document source sender so the AXP sync task exits.
    pub(crate) fn clear_axp_source_tx(&self) {
        *self
            .axp_source_tx
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Advance the AXP bidirectional sync sequence and return the new value.
    pub(crate) fn bump_axp_sync_seq(&self) -> u64 {
        self.axp_sync_seq.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Current AXP bidirectional sync sequence.
    pub(crate) fn current_axp_sync_seq(&self) -> u64 {
        self.axp_sync_seq.load(Ordering::Acquire)
    }

    /// Return `true` when `rev` is strictly newer than the last applied AXP commit.
    /// Callers must hold [`Shared::doc`] across this call.
    pub(crate) fn is_fresh_axp_rev(&self, rev: u64) -> bool {
        rev > self.last_applied_axp_rev.load(Ordering::Acquire)
    }

    /// Record `rev` as applied after the incoming AXP commit succeeds.
    /// Callers must hold [`Shared::doc`] across this call.
    pub(crate) fn mark_axp_rev_applied(&self, rev: u64) {
        self.last_applied_axp_rev.store(rev, Ordering::Release);
    }

    /// Push a live document source update to the co-hosted AXP host, if enabled.
    /// Callers must hold [`Shared::doc`] across this call (`doc -> axp_source_tx` lock order).
    pub(crate) fn push_axp_source(&self, source: String, summary: impl Into<String>) {
        let tx = self
            .axp_source_tx
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(tx) = tx {
            let seq = self.bump_axp_sync_seq();
            let _ = tx.send(Some((seq, source, summary.into())));
        }
    }

    /// Build a [`StudioAutomationState`] snapshot from the currently locked document.
    pub(crate) fn snapshot_studio_state(
        doc: &DocState,
        status: Option<String>,
    ) -> StudioAutomationState {
        StudioAutomationState {
            doc_path: doc.path().display().to_string(),
            revision: doc.session().version,
            active_page: doc.session().page.max(1),
            editor_session_count: 1,
            status,
        }
    }

    /// Build a [`UiTreeSnapshot`] from the currently locked document's outline,
    /// viewport, and active selection.
    pub(crate) fn snapshot_ui_tree(doc: &DocState) -> UiTreeSnapshot {
        let mut elements = vec![
            UiElementRect {
                id: "canvas.viewport".into(),
                role: "canvas".into(),
                enabled: true,
                visible: true,
                rect_physical: [0, 0, 1280, 800],
            },
            UiElementRect {
                id: "toolbar.main".into(),
                role: "toolbar".into(),
                enabled: true,
                visible: true,
                rect_physical: [0, 0, 1280, 48],
            },
        ];

        if let Ok(outline) = doc
            .engine_call(Request::new("doc.outline", json!({})))
            .result
            && let Some(pages) = outline.get("pages").and_then(Value::as_array)
        {
            for page in pages {
                let page_num = page.get("page").and_then(Value::as_u64).unwrap_or(1);
                let w = page
                    .get("w")
                    .and_then(Value::as_f64)
                    .map_or(0, |v| v.round() as i32);
                let h = page
                    .get("h")
                    .and_then(Value::as_f64)
                    .map_or(0, |v| v.round() as i32);
                elements.push(UiElementRect {
                    id: format!("page.{page_num}"),
                    role: "page".into(),
                    enabled: true,
                    visible: true,
                    rect_physical: [0, 0, w, h],
                });
                if let Some(children) = page.get("children").and_then(Value::as_array) {
                    collect_outline_elements(children, &mut elements);
                }
            }
        }

        for id in &doc.session().selection {
            elements.push(UiElementRect {
                id: format!("selection.{id}"),
                role: "selection".into(),
                enabled: true,
                visible: true,
                rect_physical: [0, 0, 0, 0],
            });
        }

        UiTreeSnapshot {
            window_geometry: WindowGeometry {
                x: 0,
                y: 0,
                w: 1280,
                h: 800,
                scale: 1.0,
            },
            safe_open_center: [640, 400],
            elements,
        }
    }

    /// Record an activity event and update the `state://studio/state` snapshot.
    /// Callers must not hold [`Shared::doc`] across this call.
    pub(crate) fn record_activity(
        &self,
        actor: ZenithActor,
        phase: ActivityPhase,
        detail: Option<String>,
        state: StudioAutomationState,
    ) {
        self.activity.publish(actor, phase, detail);
        self.activity.set_studio_state(state);
    }

    /// A request proved it holds the token: the browser redirect file has
    /// done its job, so remove it.
    pub(crate) fn authenticated(&self) {
        self.drop_launch();
    }

    /// Keep the redirect file until [`Shared::authenticated`] or shutdown.
    pub(crate) fn keep_launch(&self, file: LaunchFile) {
        *self.launch.lock().unwrap_or_else(PoisonError::into_inner) = Some(file);
    }

    /// Remove the redirect file, if any.
    pub(crate) fn drop_launch(&self) {
        let file = self
            .launch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(file);
    }

    /// Disarm the pending stop once the session is clean again.
    pub(crate) fn note_clean(&self, dirty: bool) {
        if !dirty {
            self.stop_armed.store(false, Ordering::SeqCst);
        }
    }

    /// The document, locked. A panicked holder cannot leave it half
    /// changed (every change is a whole-session swap), so a poisoned lock
    /// is taken as is.
    pub(crate) fn doc(&self) -> MutexGuard<'_, DocState> {
        self.doc.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The image cache, locked.
    pub(crate) fn images(&self) -> MutexGuard<'_, ImageCache> {
        self.images.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `true` once shutdown started.
    pub(crate) fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Start shutdown: stop the event hub and wake the accept loop.
    pub(crate) fn request_stop(&self) {
        if self.stop.swap(true, Ordering::SeqCst) {
            return;
        }
        *self
            .axp_source_tx
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        if let Some(tx) = self
            .axp_shutdown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = tx.send(());
        }
        self.hub.stop();
        let wake = match self.addr {
            SocketAddr::V4(a) if a.ip().is_unspecified() => {
                SocketAddr::from(([127, 0, 0, 1], a.port()))
            }
            SocketAddr::V6(a) if a.ip().is_unspecified() => {
                SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, a.port()))
            }
            other => other,
        };
        let _ = std::net::TcpStream::connect_timeout(&wake, std::time::Duration::from_secs(1));
    }
}

fn collect_outline_elements(layers: &[Value], out: &mut Vec<UiElementRect>) {
    for layer in layers {
        if let Some(id) = layer.get("id").and_then(Value::as_str) {
            let role = layer
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("node")
                .to_owned();
            let visible = layer
                .get("visible")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let locked = layer
                .get("locked")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            out.push(UiElementRect {
                id: format!("node.{id}"),
                role,
                enabled: !locked,
                visible,
                rect_physical: [0, 0, 0, 0],
            });
        }
        if let Some(children) = layer.get("children").and_then(Value::as_array) {
            collect_outline_elements(children, out);
        }
    }
}
