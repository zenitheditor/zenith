//! Parity integration tests for `zenith-axp`: live studio controller,
//! semantic UI tree state, monotonic commit hooks, strict input validation,
//! bounded file reads, and durable state persistence.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axp_proto::{EnforcementTier, JobStatusProto};
use serde_json::{Value, json};
use zenith_axp::{
    ActivityBus, LiveStudioController, PathConfinement, STATE_URI_STUDIO_UI_TREE, StudioAction,
    StudioActionResult, UiElementRect, UiTreeSnapshot, WindowGeometry, ZenithAxpHost,
};

const SAMPLE_DOC: &str = r##"zenith version=1 {
  project id="proj.parity" name="Parity Document"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#111111"
  }
  styles {}
  document id="doc.parity" title="Parity Document" {
    page id="p1" w=(px)400 h=(px)300 {
      rect id="box1" x=(px)20 y=(px)20 w=(px)120 h=(px)80 fill=(token)"color.ink"
    }
  }
}
"##;

fn is_exited_ok(status: &Option<JobStatusProto>) -> bool {
    matches!(status, Some(JobStatusProto::Exited { code: 0 }))
}

fn is_failed(status: &Option<JobStatusProto>) -> bool {
    matches!(status, Some(JobStatusProto::Failed { .. }))
}

#[tokio::test]
async fn ui_action_fails_cleanly_without_live_controller() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let run = host
        .run_tool(
            &sid,
            "zenith.ui.action",
            json!({ "action": "refresh_ui_tree" }),
            false,
            None,
            Some(10_000),
        )
        .await;

    match run {
        Err(err) => {
            let msg = err.to_string().to_lowercase();
            assert!(
                msg.contains("controller") || msg.contains("live") || msg.contains("attached"),
                "unexpected error message: {msg}"
            );
        }
        Ok(res) => {
            assert!(
                is_failed(&res.status),
                "expected failure without live controller, got {:?}",
                res.status
            );
        }
    }
}

#[tokio::test]
async fn ui_action_dispatches_live_controller_and_rejects_unknown_action() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let (ctrl, mut rx) = LiveStudioController::channel();
    host.attach_live_controller(ctrl);

    let received_actions = Arc::new(Mutex::new(Vec::<String>::new()));
    let log = Arc::clone(&received_actions);
    let pump = tokio::spawn(async move {
        while let Some(env) = rx.recv().await {
            log.lock().expect("lock").push(env.action.kind().to_owned());
            let reply = match env.action {
                StudioAction::SelectNodes { ids } => StudioActionResult {
                    ok: true,
                    summary: format!("selected {} node(s)", ids.len()),
                    toast: None,
                    state: None,
                    data: json!({ "selection": ids }),
                },
                other => StudioActionResult {
                    ok: true,
                    summary: format!("handled {}", other.kind()),
                    toast: None,
                    state: None,
                    data: json!({}),
                },
            };
            let _ = env.reply_tx.send(Ok(reply));
        }
    });

    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let run = host
        .run_tool(
            &sid,
            "zenith.ui.action",
            json!({ "action": "select_nodes", "ids": ["box1"] }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("run_tool select_nodes");
    assert!(
        is_exited_ok(&run.status),
        "expected Exited{{0}}, got {:?}",
        run.status
    );
    assert_eq!(
        *received_actions.lock().expect("lock"),
        vec!["select_nodes".to_owned()]
    );

    // Unknown action must be rejected.
    let bad = host
        .run_tool(
            &sid,
            "zenith.ui.action",
            json!({ "action": "teleport_moon" }),
            false,
            None,
            Some(10_000),
        )
        .await;
    match bad {
        Err(_) => {}
        Ok(res) => assert!(
            is_failed(&res.status),
            "expected Failed, got {:?}",
            res.status
        ),
    }

    drop(host);
    let _ = pump.await;
}

#[tokio::test]
async fn state_studio_ui_tree_reflects_updates_and_bumps_revision() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let bus = Arc::new(ActivityBus::new());
    host.attach_activity_bus(Arc::clone(&bus));

    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let tree_v1 = UiTreeSnapshot {
        window_geometry: WindowGeometry {
            x: 0,
            y: 0,
            w: 1280,
            h: 800,
            scale: 1.0,
        },
        safe_open_center: [640, 400],
        elements: vec![UiElementRect {
            id: "canvas.viewport".into(),
            role: "canvas".into(),
            enabled: true,
            visible: true,
            rect_physical: [0, 0, 1280, 800],
        }],
    };
    bus.set_ui_tree(tree_v1);

    let first = host
        .read_state(&sid, &[STATE_URI_STUDIO_UI_TREE.to_owned()])
        .expect("read ui-tree v1");
    let first_entry = first
        .entries
        .get(STATE_URI_STUDIO_UI_TREE)
        .expect("ui-tree entry");
    let first_rev = first_entry.revision;
    let first_val: Value = first_entry.value.clone();
    assert_eq!(first_val["elements"].as_array().map(Vec::len), Some(1));

    let tree_v2 = UiTreeSnapshot {
        window_geometry: WindowGeometry {
            x: 0,
            y: 0,
            w: 1440,
            h: 900,
            scale: 2.0,
        },
        safe_open_center: [720, 450],
        elements: vec![
            UiElementRect {
                id: "canvas.viewport".into(),
                role: "canvas".into(),
                enabled: true,
                visible: true,
                rect_physical: [0, 0, 1440, 900],
            },
            UiElementRect {
                id: "node.box1".into(),
                role: "rect".into(),
                enabled: true,
                visible: true,
                rect_physical: [20, 20, 120, 80],
            },
        ],
    };
    bus.set_ui_tree(tree_v2);

    let second = host
        .read_state(&sid, &[STATE_URI_STUDIO_UI_TREE.to_owned()])
        .expect("read ui-tree v2");
    let second_entry = second
        .entries
        .get(STATE_URI_STUDIO_UI_TREE)
        .expect("ui-tree entry");
    assert!(
        second_entry.revision > first_rev,
        "expected ui-tree rev to bump ({} -> {})",
        first_rev,
        second_entry.revision
    );
    assert_eq!(
        second_entry.value["elements"].as_array().map(Vec::len),
        Some(2)
    );
}

#[tokio::test]
async fn on_commit_hook_delivers_strictly_monotonic_revisions() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let commits = Arc::new(Mutex::new(Vec::<(u64, String)>::new()));
    let commits_ref = Arc::clone(&commits);
    host.engine()
        .set_on_commit(Arc::new(move |rev: u64, src: &str| {
            commits_ref
                .lock()
                .expect("lock")
                .push((rev, src.to_owned()));
        }));

    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    for x in [40.0, 60.0] {
        let run = host
            .run_tool(
                &sid,
                "zenith.doc.tx",
                json!({
                    "transaction": {
                        "ops": [{ "op": "set_geometry", "node": "box1", "x": x }]
                    },
                    "dry_run": false
                }),
                false,
                None,
                Some(10_000),
            )
            .await
            .expect("tx");
        assert!(
            is_exited_ok(&run.status),
            "expected Exited{{0}}, got {:?}",
            run.status
        );
    }

    let seen = commits.lock().expect("lock");
    assert_eq!(seen.len(), 2, "expected 2 commits, got {}", seen.len());
    assert!(
        seen[0].0 < seen[1].0,
        "expected strictly monotonic revisions: {} vs {}",
        seen[0].0,
        seen[1].0
    );
    assert!(seen[0].1.contains("x=(px)40"));
    assert!(seen[1].1.contains("x=(px)60"));
}

#[tokio::test]
async fn doc_provider_rejects_non_bool_include_local_and_unknown_scheme() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let fonts_res = host
        .run_tool(
            &sid,
            "zenith.fonts.list",
            json!({ "include_local": "yes" }),
            false,
            None,
            Some(10_000),
        )
        .await;
    match fonts_res {
        Err(_) => {}
        Ok(res) => assert!(
            is_failed(&res.status),
            "expected Failed, got {:?}",
            res.status
        ),
    }

    let theme_res = host
        .run_tool(
            &sid,
            "zenith.doc.theme_new",
            json!({ "name": "t", "primary": "#112233", "scheme": "sepia" }),
            false,
            None,
            Some(10_000),
        )
        .await;
    match theme_res {
        Err(_) => {}
        Ok(res) => assert!(
            is_failed(&res.status),
            "expected Failed, got {:?}",
            res.status
        ),
    }
}

#[tokio::test]
async fn editor_render_rejects_invalid_scale() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let opened = host
        .run_tool(
            &sid,
            "zenith.editor.open",
            json!({ "source": SAMPLE_DOC }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("editor open");
    assert!(
        is_exited_ok(&opened.status),
        "expected Exited{{0}}, got {:?}",
        opened.status
    );
    let session_id = opened
        .result
        .as_ref()
        .and_then(|v| v.get("session_id"))
        .and_then(Value::as_str)
        .expect("editor session_id")
        .to_owned();

    for bad_scale in [0.0, -1.0, 99.0] {
        let res = host
            .run_tool(
                &sid,
                "zenith.editor.render",
                json!({ "session_id": session_id, "scale": bad_scale }),
                false,
                None,
                Some(10_000),
            )
            .await;
        match res {
            Err(_) => {}
            Ok(job) => assert!(
                is_failed(&job.status),
                "expected scale={bad_scale} to fail, got {:?}",
                job.status
            ),
        }
    }
}

#[tokio::test]
async fn merge_run_rejects_oversize_input_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let big_csv = dir.path().join("huge.csv");
    let file = std::fs::File::create(&big_csv).expect("create huge csv");
    // Sparse file slightly over 16 MiB (does not allocate real disk blocks on Unix).
    file.set_len(16 * 1024 * 1024 + 1024).expect("set_len");

    let confinement = PathConfinement {
        read_root: Some(dir.path().to_path_buf()),
        write_root: Some(dir.path().to_path_buf()),
    };
    let host = ZenithAxpHost::with_path_confinement(SAMPLE_DOC, confinement).expect("host");
    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let res = host
        .run_tool(
            &sid,
            "zenith.merge.run",
            json!({
                "doc_source": SAMPLE_DOC,
                "data_path": big_csv.display().to_string(),
                "out_dir": dir.path().join("out").display().to_string()
            }),
            false,
            None,
            Some(10_000),
        )
        .await;
    match res {
        Err(_) => {}
        Ok(job) => assert!(
            is_failed(&job.status),
            "expected Failed, got {:?}",
            job.status
        ),
    }
}

#[tokio::test]
async fn host_with_durable_options_persists_state_dir() {
    let dir = tempfile::tempdir().expect("tempdir");
    let workspace = dir.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("create workspace");
    let state_dir = dir.path().join("axp-state");
    let host = ZenithAxpHost::with_durable_options(
        SAMPLE_DOC,
        PathConfinement::default(),
        false,
        Some(&state_dir),
        Duration::ZERO,
    )
    .expect("host with durable options");

    let (sid, _token) = host
        .open_ai_session(&workspace, EnforcementTier::DevNone, None)
        .await
        .expect("session");
    let run = host
        .run_tool(
            &sid,
            "zenith.doc.validate",
            json!({ "source": SAMPLE_DOC }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("validate");
    assert!(
        is_exited_ok(&run.status),
        "expected Exited{{0}}, got {:?}",
        run.status
    );
    assert!(
        state_dir.exists(),
        "expected durable state_dir to be created"
    );
    assert!(
        state_dir.join("artifacts").exists(),
        "expected durable artifacts dir to be created"
    );
}
