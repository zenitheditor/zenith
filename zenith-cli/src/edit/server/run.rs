//! [`EditServer`]: bind, start the threads, and stop them.

use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;
use std::time::Duration;

use axp_transport::AppState;
use serde_json::json;
use zenith_axp::{
    ActivityBus, ActivityPhase, LiveStudioController, PathConfinement, StudioAction,
    StudioActionResult, ZenithActor, ZenithAxpHost, build_loopback_policy,
};
use zenith_editor::{EditorError, Request};

use super::events::Hub;
use super::guard::{Guard, Token};
use super::routes;
use super::shared::Shared;
use super::slots::Slots;
use crate::edit::browser::{self, LaunchFile};
use crate::edit::doc::{DocState, Event, Target};
use crate::edit::http::{HttpError, Response};

/// Open connections, each served by its own thread.
const MAX_CONNECTIONS: usize = 64;
/// Open connections from one non-loopback peer.
const MAX_PER_PEER: usize = 16;
/// Longest wait at shutdown for requests in flight to finish.
const DRAIN: Duration = Duration::from_secs(10);
/// Pause after a failed `accept` (for example, out of file descriptors).
const ACCEPT_BACKOFF: Duration = Duration::from_millis(20);
/// Open event streams.
const MAX_STREAMS: usize = 8;
/// Keep-alive comment interval on event streams.
const PING: Duration = Duration::from_secs(15);
/// Disk poll interval.
const POLL: Duration = Duration::from_millis(250);

/// How to start `zenith edit`.
#[derive(Debug, Clone)]
pub struct EditOptions {
    /// The document.
    pub path: PathBuf,
    /// The directory project reads stay under. Default: the document's
    /// directory.
    pub root: Option<PathBuf>,
    /// The bind address: an IP address or `localhost`.
    pub host: String,
    /// The port. `0` picks a free one.
    pub port: u16,
    /// Allow a non-loopback `host`.
    pub allow_remote: bool,
    /// Optional loopback address for the co-hosted AXP endpoint.
    pub axp_bind: Option<SocketAddr>,
    /// Bootstrap bearer token required when `axp_bind` is `Some`.
    pub axp_token: Option<String>,
}

impl Default for EditOptions {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            root: None,
            host: "127.0.0.1".to_owned(),
            port: 0,
            allow_remote: false,
            axp_bind: None,
            axp_token: None,
        }
    }
}

/// A running editor server.
pub struct EditServer {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
    url: String,
    /// The canonical document path, read at start: the document lock is
    /// held while the document opens.
    path: PathBuf,
    /// The read-only state at start.
    readonly: bool,
    /// The bound address of the optional co-hosted AXP endpoint.
    axp_addr: Option<SocketAddr>,
}

/// What a stop signal (Ctrl-C, `SIGTERM`) did. See
/// [`StopHandle::interrupt`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Interrupt {
    /// The session had no unsaved edits: shutdown started.
    Stopping,
    /// The session has unsaved edits. Every page got a `stopping` event.
    /// The server keeps running. The next signal discards the edits.
    Unsaved {
        /// The document.
        path: PathBuf,
        /// The session version.
        version: u64,
    },
    /// A second signal with unsaved edits: they are dropped and shutdown
    /// started.
    Discarded,
}

/// A handle that stops the server from another thread (a signal handler).
#[derive(Clone)]
pub struct StopHandle {
    shared: Arc<Shared>,
}

impl StopHandle {
    /// Handle one stop signal.
    ///
    /// - Clean session: start shutdown.
    /// - Unsaved edits, first signal: send `stopping` to every page and
    ///   keep running, so the edits can still be saved.
    /// - Unsaved edits, signal after a warning: start shutdown and drop
    ///   them.
    ///
    /// A save (or any return to a clean session) clears the warning, so a
    /// later signal with new edits warns again.
    #[must_use]
    pub fn interrupt(&self) -> Interrupt {
        let shared = &self.shared;
        let doc = shared.doc();
        if !doc.dirty() {
            drop(doc);
            shared.request_stop();
            return Interrupt::Stopping;
        }
        if shared.stop_armed.swap(true, Ordering::SeqCst) {
            drop(doc);
            shared.request_stop();
            return Interrupt::Discarded;
        }
        let path = doc.path().to_path_buf();
        let version = doc.session().version;
        shared.hub.send(vec![Event::new(
            "stopping",
            json!({
                "reason": "signal",
                "path": path,
                "version": version,
                "dirty": true,
            }),
        )]);
        Interrupt::Unsaved { path, version }
    }
}

impl EditServer {
    /// Open the document, bind, and start serving.
    ///
    /// # Errors
    ///
    /// - `edit.bad_host` when `host` is not an IP address or `localhost`.
    /// - `edit.remote_refused` for a non-loopback `host` without
    ///   `allow_remote`.
    /// - `edit.missing_file`, `edit.not_a_file`, `edit.bad_root`,
    ///   `edit.read_failed` from opening the document.
    /// - `edit.bind_failed` when the address cannot be bound.
    /// - `edit.start_failed` when a thread or the token cannot be made.
    pub fn start(options: &EditOptions) -> Result<EditServer, EditorError> {
        let ip = bind_ip(&options.host, options.allow_remote)?;
        let axp_cfg = validate_axp_options(options)?;
        let target = Target::resolve(&options.path, options.root.as_deref())?;
        // Read now, open in the engine on a thread: the URL prints before
        // the first validation of a large document. Requests wait on the
        // document lock, which the load holds until the document is open.
        let doc = DocState::read(target)?;
        let (path, readonly) = (doc.path().to_path_buf(), doc.readonly());
        let saved_text = axp_cfg.as_ref().map(|_| doc.saved_text().to_owned());
        let workspace_root = axp_cfg.as_ref().map(|_| doc.root().to_path_buf());
        let listener = TcpListener::bind(SocketAddr::new(ip, options.port)).map_err(|e| {
            EditorError::new(
                "edit.bind_failed",
                format!(
                    "cannot listen on {}:{}: {e}; pick another --port, or omit it to use a free one",
                    options.host, options.port
                ),
            )
        })?;
        let addr = listener.local_addr().map_err(start_failed)?;
        let token = Token::generate().map_err(|e| {
            EditorError::new("edit.start_failed", format!("cannot make a token: {e}"))
        })?;
        // The token rides in the fragment: a browser never sends it to a
        // server, and it is not in a `Referer`.
        let url = format!("http://{}/#token={}", url_host(addr), token.as_str());
        let guard = Guard::new(token, addr.port(), &options.host);
        let (hub, hub_thread) = Hub::start(MAX_STREAMS, PING).map_err(start_failed)?;
        let slots = Slots::new(MAX_CONNECTIONS, MAX_PER_PEER);
        let shared = Arc::new(Shared::new(doc, hub, guard, addr, slots));
        let mut threads = vec![hub_thread];
        // The load takes the document lock before any connection is
        // accepted, so no request sees the document before it is open.
        let (locked, held) = std::sync::mpsc::channel::<()>();
        let load_shared = Arc::clone(&shared);
        threads.push(spawn("zenith-edit-load", move || {
            load(&load_shared, &locked);
        })?);
        // A closed channel (the thread ended early) also ends the wait.
        let _ = held.recv();
        let watch_shared = Arc::clone(&shared);
        threads.push(spawn("zenith-edit-watch", move || watch(&watch_shared))?);
        let accept_shared = Arc::clone(&shared);
        threads.push(spawn("zenith-edit-accept", move || {
            accept(&accept_shared, &listener);
        })?);
        let axp_addr = match (axp_cfg, saved_text, workspace_root) {
            (Some((bind_addr, axp_token)), Some(source), Some(root)) => {
                match start_axp_thread(&shared, bind_addr, axp_token, source, root) {
                    Ok((addr, axp_thread)) => {
                        threads.push(axp_thread);
                        Some(addr)
                    }
                    Err(e) => {
                        shared.request_stop();
                        for thread in threads {
                            let _ = thread.join();
                        }
                        return Err(e);
                    }
                }
            }
            _ => None,
        };
        Ok(EditServer {
            shared,
            threads,
            url,
            path,
            readonly,
            axp_addr,
        })
    }

    /// The bound address.
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.shared.addr
    }

    /// The bound address of the co-hosted AXP endpoint, if enabled.
    #[must_use]
    pub fn axp_addr(&self) -> Option<SocketAddr> {
        self.axp_addr
    }

    /// The shared activity bus backing `state://host/presence` and `state://studio/*`.
    #[must_use]
    pub fn activity(&self) -> Arc<ActivityBus> {
        Arc::clone(&self.shared.activity)
    }

    /// The per-run token.
    #[must_use]
    pub fn token(&self) -> &str {
        self.shared.guard.token().as_str()
    }

    /// The page URL, with the token.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The canonical document path. It does not wait for the document to
    /// open.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }

    /// `true` when the document was read-only at start, so a save fails
    /// until it is writable. It does not wait for the document to open.
    #[must_use]
    pub fn readonly(&self) -> bool {
        self.readonly
    }

    /// Start shutdown. [`EditServer::wait`] returns once every thread ended.
    pub fn shutdown(&self) {
        self.shared.request_stop();
    }

    /// A handle that stops the server from another thread.
    #[must_use]
    pub fn stop_handle(&self) -> StopHandle {
        StopHandle {
            shared: Arc::clone(&self.shared),
        }
    }

    /// Open the page in the default browser. The token stays off every
    /// command line: the opener gets a private redirect file (see
    /// `browser`), which the server removes after the first authenticated
    /// request, or at exit.
    ///
    /// # Errors
    ///
    /// The I/O error of the file or the opener.
    pub fn open_browser(&self) -> std::io::Result<()> {
        let file = LaunchFile::create(&self.url)?;
        let path = file.path().to_path_buf();
        self.shared.keep_launch(file);
        browser::open(&path).inspect_err(|_| self.shared.drop_launch())
    }

    /// Block until shutdown (`POST /api/shutdown`, a stop signal, or
    /// [`EditServer::shutdown`]) finished. Requests in flight get up to
    /// 10 s to end.
    pub fn wait(self) {
        for thread in self.threads {
            let _ = thread.join();
        }
        self.shared.slots.wait_idle(DRAIN);
        self.shared.drop_launch();
    }
}

/// Open the read document in the engine, holding the document lock from
/// before `locked` is signalled until the document is open. A failed open
/// keeps the read text, which the next command validates.
fn load(shared: &Arc<Shared>, locked: &std::sync::mpsc::Sender<()>) {
    let mut doc = shared.doc();
    let _ = locked.send(());
    if let Err(e) = doc.load() {
        eprintln!("warning[{}]: {}", e.code, e.message);
    }
}

/// Accept connections until shutdown. Each gets a thread of its own while a
/// slot is free. Past a cap, the client gets 503 from a non-blocking write,
/// so a slow client never stalls this loop.
fn accept(shared: &Arc<Shared>, listener: &TcpListener) {
    for stream in listener.incoming() {
        if shared.stopping() {
            break;
        }
        let stream = match stream {
            Ok(stream) => stream,
            Err(_) => {
                std::thread::sleep(ACCEPT_BACKOFF);
                continue;
            }
        };
        let peer = stream
            .peer_addr()
            .map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), |a| a.ip());
        let Some(slot) = shared.slots.acquire(peer) else {
            busy(&stream);
            continue;
        };
        let conn = Arc::clone(shared);
        // A failed spawn drops the closure: the socket closes and the slot
        // returns.
        let _ = std::thread::Builder::new()
            .name("zenith-edit-conn".into())
            .spawn(move || {
                routes::serve(&conn, stream);
                drop(slot);
            });
    }
}

/// Answer 503 with one non-blocking write, then close.
fn busy(stream: &TcpStream) {
    let error = HttpError::new(
        503,
        "edit.busy",
        "the server has too many open connections; retry in a moment",
    );
    let mut bytes = Vec::new();
    if Response::error(&error).write_to(&mut bytes).is_ok() && stream.set_nonblocking(true).is_ok()
    {
        let mut writer = stream;
        let _ = writer.write(&bytes);
    }
}

/// The bind IP of `host`.
fn bind_ip(host: &str, allow_remote: bool) -> Result<IpAddr, EditorError> {
    let ip = if host.eq_ignore_ascii_case("localhost") {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    } else {
        host.parse::<IpAddr>().map_err(|_| {
            EditorError::new(
                "edit.bad_host",
                format!("--host '{host}' is not an IP address or 'localhost'; pass e.g. 127.0.0.1"),
            )
        })?
    };
    if !ip.is_loopback() && !allow_remote {
        return Err(EditorError::new(
            "edit.remote_refused",
            format!(
                "--host '{host}' is not a loopback address; anyone who reaches it can try the \
                 server. Add --allow-remote to serve on it anyway"
            ),
        ));
    }
    Ok(ip)
}

/// The host part of the page URL for `addr`.
fn url_host(addr: SocketAddr) -> String {
    match addr {
        SocketAddr::V4(a) if a.ip().is_unspecified() => format!("127.0.0.1:{}", a.port()),
        SocketAddr::V6(a) if a.ip().is_unspecified() => format!("[::1]:{}", a.port()),
        SocketAddr::V4(a) => a.to_string(),
        SocketAddr::V6(a) => format!("[{}]:{}", a.ip(), a.port()),
    }
}

/// Poll the disk until shutdown.
fn watch(shared: &Shared) {
    while !shared.stopping() {
        std::thread::sleep(POLL);
        let mut doc = shared.doc();
        let events = doc.poll_disk(true);
        let changed = !events.is_empty();
        let reloaded = events
            .iter()
            .any(|e| e.data.get("reloaded") == Some(&serde_json::Value::Bool(true)));
        shared.note_clean(doc.dirty());
        shared.hub.send(events);
        if changed {
            let studio_state = Shared::snapshot_studio_state(&doc, Some("file.reload".into()));
            if reloaded {
                shared.push_axp_source(doc.current_source(), "file.reload");
            }
            drop(doc);
            shared.activity.set_studio_state(studio_state);
        }
    }
}

fn validate_axp_options(
    options: &EditOptions,
) -> Result<Option<(SocketAddr, String)>, EditorError> {
    let Some(addr) = options.axp_bind else {
        return Ok(None);
    };
    if !addr.ip().is_loopback() {
        return Err(EditorError::new(
            "edit.axp_remote_refused",
            format!("--axp-bind '{addr}' must be a loopback address (127.0.0.1 or ::1)"),
        ));
    }
    let token = options
        .axp_token
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| {
            EditorError::new(
                "edit.axp_missing_token",
                "--axp-token is required and must not be empty when --axp-bind is set",
            )
        })?;
    Ok(Some((addr, token.to_owned())))
}

fn start_axp_thread(
    shared: &Arc<Shared>,
    bind_addr: SocketAddr,
    token: String,
    source: String,
    workspace_root: PathBuf,
) -> Result<(SocketAddr, JoinHandle<()>), EditorError> {
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    shared.set_axp_shutdown(shutdown_tx);
    let (source_tx, mut source_rx) =
        tokio::sync::watch::channel::<Option<(u64, String, String)>>(None);
    shared.set_axp_source_tx(source_tx);
    let (bound_tx, bound_rx) = std::sync::mpsc::channel::<Result<SocketAddr, EditorError>>();
    let axp_shared = Arc::clone(shared);
    let thread = spawn("zenith-edit-axp", move || {
        let rt = match tokio::runtime::Runtime::new() {
            Ok(rt) => rt,
            Err(e) => {
                let _ = bound_tx.send(Err(EditorError::new(
                    "edit.axp_start_failed",
                    format!("cannot start tokio runtime for AXP: {e}"),
                )));
                return;
            }
        };
        let confinement = PathConfinement {
            read_root: Some(workspace_root.clone()),
            write_root: Some(workspace_root.clone()),
        };
        let host = match ZenithAxpHost::with_fs_grant_enforcement(source, confinement, true) {
            Ok(host) => host,
            Err(e) => {
                let _ = bound_tx.send(Err(EditorError::new(
                    "edit.axp_start_failed",
                    format!("cannot initialize AXP host: {e}"),
                )));
                return;
            }
        };
        host.attach_activity_bus(Arc::clone(&axp_shared.activity));
        let (initial_state, initial_tree) = {
            let doc = axp_shared.doc();
            (
                Shared::snapshot_studio_state(&doc, Some("axp.start".into())),
                Shared::snapshot_ui_tree(&doc),
            )
        };
        axp_shared.activity.set_studio_state(initial_state);
        axp_shared.activity.set_ui_tree(initial_tree);
        let (live_ctrl, mut live_rx) = LiveStudioController::channel();
        host.attach_live_controller(live_ctrl);
        let commit_shared = Arc::clone(&axp_shared);
        host.engine()
            .set_on_commit(Arc::new(move |rev: u64, next_source: &str| {
                let Some((summary, studio_state, ui_tree)) = tokio::task::block_in_place(|| {
                    let mut doc = commit_shared.doc();
                    if !commit_shared.is_fresh_axp_rev(rev) {
                        return None;
                    }
                    let summary = match doc.apply_external_source(next_source) {
                        Ok(Some(summary)) => summary,
                        Ok(None) => {
                            commit_shared.mark_axp_rev_applied(rev);
                            return None;
                        }
                        Err(e) => {
                            eprintln!("warning[edit.axp_sync_failed]: {e}");
                            return None;
                        }
                    };
                    commit_shared.mark_axp_rev_applied(rev);
                    commit_shared.bump_axp_sync_seq();
                    commit_shared.note_clean(doc.dirty());
                    let studio_state =
                        Shared::snapshot_studio_state(&doc, Some("axp.commit".into()));
                    let ui_tree = Shared::snapshot_ui_tree(&doc);
                    Some((summary, studio_state, ui_tree))
                }) else {
                    return;
                };
                commit_shared.hub.send(vec![Event::new("state", summary)]);
                commit_shared.activity.set_ui_tree(ui_tree);
                commit_shared.record_activity(
                    ZenithActor::ExternalController,
                    ActivityPhase::Idle,
                    Some("axp.commit".into()),
                    studio_state,
                );
            }));
        let policy = match build_loopback_policy(&token, &workspace_root) {
            Ok(policy) => policy,
            Err(e) => {
                let _ = bound_tx.send(Err(EditorError::new(
                    "edit.axp_start_failed",
                    format!("cannot build AXP policy: {e}"),
                )));
                return;
            }
        };
        let state = match AppState::with_runtime(host.runtime().clone()).try_with_policy(policy) {
            Ok(state) => state,
            Err(e) => {
                let _ = bound_tx.send(Err(EditorError::new(
                    "edit.axp_start_failed",
                    format!("cannot configure AXP transport: {e}"),
                )));
                return;
            }
        };
        rt.block_on(async move {
            let listener = match tokio::net::TcpListener::bind(bind_addr).await {
                Ok(listener) => listener,
                Err(e) => {
                    let _ = bound_tx.send(Err(EditorError::new(
                        "edit.axp_bind_failed",
                        format!("cannot bind AXP listener on {bind_addr}: {e}"),
                    )));
                    return;
                }
            };
            let local_addr = match listener.local_addr() {
                Ok(addr) => addr,
                Err(e) => {
                    let _ = bound_tx.send(Err(EditorError::new(
                        "edit.axp_bind_failed",
                        format!("cannot read bound AXP address: {e}"),
                    )));
                    return;
                }
            };
            let _ = bound_tx.send(Ok(local_addr));
            let sync_engine = host.engine().clone();
            let sync_shared = Arc::clone(&axp_shared);
            let sync_task = tokio::spawn(async move {
                while source_rx.changed().await.is_ok() {
                    let item = source_rx.borrow_and_update().clone();
                    if let Some((seq, src, summary)) = item {
                        sync_engine
                            .sync_external_source_if(src, summary, || {
                                sync_shared.current_axp_sync_seq() == seq
                            })
                            .await;
                    }
                }
            });
            let (action_stop_tx, mut action_stop_rx) = tokio::sync::oneshot::channel::<()>();
            let action_shared = Arc::clone(&axp_shared);
            let action_task = tokio::spawn(async move {
                loop {
                    let envelope = tokio::select! {
                        _ = &mut action_stop_rx => break,
                        maybe = live_rx.recv() => match maybe {
                            Some(env) => env,
                            None => break,
                        },
                    };
                    let shared = Arc::clone(&action_shared);
                    let action = envelope.action;
                    let kind = action.kind().to_owned();
                    let (result, studio_state, ui_tree) = tokio::task::block_in_place(|| {
                        let mut doc = shared.doc();
                        let outcome = run_studio_action(&shared, &mut doc, action);
                        let studio_state =
                            Shared::snapshot_studio_state(&doc, Some(format!("ui.{kind}")));
                        let ui_tree = Shared::snapshot_ui_tree(&doc);
                        shared.note_clean(doc.dirty());
                        (outcome, studio_state, ui_tree)
                    });
                    let (action_result, events) = match result {
                        Ok((data, events, summary, toast)) => (
                            StudioActionResult {
                                ok: true,
                                summary,
                                toast,
                                state: Some(studio_state.clone()),
                                data,
                            },
                            events,
                        ),
                        Err(err) => (StudioActionResult::error(err), Vec::new()),
                    };
                    if !events.is_empty() {
                        action_shared.hub.send(events);
                    }
                    action_shared.activity.set_ui_tree(ui_tree);
                    action_shared.record_activity(
                        ZenithActor::ExternalController,
                        ActivityPhase::Idle,
                        Some(format!("ui.{kind}")),
                        studio_state,
                    );
                    let _ = envelope.reply_tx.send(Ok(action_result));
                }
            });
            if let Err(e) = axp_transport::serve_with_shutdown(listener, state, async {
                let _ = shutdown_rx.await;
            })
            .await
            {
                eprintln!("warning[edit.axp_serve_failed]: AXP server error on {local_addr}: {e}");
            }
            axp_shared.clear_axp_source_tx();
            let _ = action_stop_tx.send(());
            drop(host);
            let _ = sync_task.await;
            let _ = action_task.await;
        });
    })?;
    let addr = match bound_rx.recv() {
        Ok(Ok(addr)) => addr,
        Ok(Err(e)) => {
            let _ = thread.join();
            return Err(e);
        }
        Err(_) => {
            let _ = thread.join();
            return Err(EditorError::new(
                "edit.axp_start_failed",
                "AXP thread exited before reporting its bound address",
            ));
        }
    };
    Ok((addr, thread))
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> Result<JoinHandle<()>, EditorError> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(f)
        .map_err(start_failed)
}

fn run_studio_action(
    shared: &Shared,
    doc: &mut DocState,
    action: StudioAction,
) -> Result<(serde_json::Value, Vec<Event>, String, Option<String>), String> {
    let kind = action.kind();
    let request = match action {
        StudioAction::SelectNodes { ids } => Request::new("select.set", json!({ "ids": ids })),
        StudioAction::ClearSelection => Request::new("select.set", json!({ "ids": [] })),
        StudioAction::SetActivePage { page } => Request::new("view.set", json!({ "page": page })),
        StudioAction::SetZoom { zoom } => Request::new("view.set", json!({ "zoom": zoom })),
        StudioAction::SetPan { x, y } => {
            Request::new("view.set", json!({ "pan_x": x, "pan_y": y }))
        }
        StudioAction::FitView => Request::new(
            "view.set",
            json!({ "zoom": 1.0, "pan_x": 0.0, "pan_y": 0.0 }),
        ),
        StudioAction::SetTool { tool } => {
            return Ok((
                json!({ "tool": tool }),
                Vec::new(),
                format!("tool set to {tool}"),
                None,
            ));
        }
        StudioAction::Undo => Request::new("history.undo", json!({})),
        StudioAction::Redo => Request::new("history.redo", json!({})),
        StudioAction::Save => Request::new("file.save", json!({})),
        StudioAction::Reload => Request::new("file.reload", json!({})),
        StudioAction::ExecuteCommand { command, args } => Request::new(&command, args),
        StudioAction::RefreshUiTree => {
            let tree = Shared::snapshot_ui_tree(doc);
            let data = serde_json::to_value(&tree).map_err(|e| e.to_string())?;
            return Ok((data, Vec::new(), "ui tree refreshed".into(), None));
        }
    };
    let ran = doc.execute(&request, Some("axp"));
    let data = ran
        .result
        .map_err(|e| format!("{}: {}", e.code, e.message))?;
    if ran.change.is_some() {
        shared.push_axp_source(doc.current_source(), request.command.clone());
    }
    Ok((data, ran.events, format!("{kind} completed"), None))
}

fn start_failed(e: std::io::Error) -> EditorError {
    EditorError::new("edit.start_failed", format!("cannot start the server: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_loopback_needs_allow_remote() {
        assert_eq!(
            bind_ip("0.0.0.0", false).expect_err("remote").code,
            "edit.remote_refused"
        );
        assert!(bind_ip("0.0.0.0", true).is_ok());
        assert!(bind_ip("localhost", false).is_ok());
        assert!(bind_ip("::1", false).is_ok());
        assert_eq!(
            bind_ip("example.com", true).expect_err("name").code,
            "edit.bad_host"
        );
    }

    #[test]
    fn url_hosts_are_dialable() {
        assert_eq!(url_host(SocketAddr::from(([0, 0, 0, 0], 5))), "127.0.0.1:5");
        assert_eq!(url_host("[::1]:7".parse().expect("addr")), "[::1]:7");
    }
}
