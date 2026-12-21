//! Integration tests for `zenith-axp`.

use axp_proto::{EnforcementTier, JobStatusProto};
use serde_json::{Value, json};
use tower::ServiceExt;
use zenith_axp::{
    PathConfinement, STATE_URI_DOCUMENT_SOURCE, STATE_URI_PROJECT_SUMMARY, ZENITH_CAPABILITY_NAMES,
    ZenithAxpError, ZenithAxpHost, build_loopback_router,
};

const SAMPLE_DOC: &str = r##"zenith version=1 {
  project id="proj.sample" name="Sample Document"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#111111"
  }
  styles {}
  document id="doc.sample" title="Sample Document" {
    page id="p1" w=(px)400 h=(px)300 {
      rect id="box1" x=(px)20 y=(px)20 w=(px)120 h=(px)80 fill=(token)"color.ink"
    }
  }
}
"##;

#[tokio::test]
async fn discovery_and_state_listing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let index = host
        .find_tools(&sid, None, None, None, Some(100))
        .expect("find_tools");
    assert_eq!(index.entries.len(), ZENITH_CAPABILITY_NAMES.len());

    let inspected = host
        .inspect_tools(
            &sid,
            &[
                "zenith.doc.validate".to_owned(),
                "zenith.render.page".to_owned(),
            ],
        )
        .expect("inspect_tools");
    assert_eq!(inspected.capabilities.len(), 2);

    let state = host.list_state(&sid, Some("state://")).expect("list_state");
    assert!(
        state
            .entries
            .iter()
            .any(|s| s.uri == STATE_URI_PROJECT_SUMMARY)
    );
    assert!(
        state
            .entries
            .iter()
            .any(|s| s.uri == STATE_URI_DOCUMENT_SOURCE)
    );
}

#[tokio::test]
async fn validate_tx_dry_run_apply_and_revision_bumps() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let before_state = host
        .read_state(
            &sid,
            &[
                STATE_URI_PROJECT_SUMMARY.to_owned(),
                STATE_URI_DOCUMENT_SOURCE.to_owned(),
            ],
        )
        .expect("read_state before");
    let summary_rev_before = before_state.entries[STATE_URI_PROJECT_SUMMARY].revision;
    let source_rev_before = before_state.entries[STATE_URI_DOCUMENT_SOURCE].revision;

    let val_job = host
        .run_tool(
            &sid,
            "zenith.doc.validate",
            json!({}),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("validate");
    assert!(val_job.result.is_some());

    let tx_body = json!({
        "ops": [
            {
                "op": "set_geometry",
                "node": "box1",
                "x": 40.0
            }
        ]
    });
    let dry = host
        .run_tool(
            &sid,
            "zenith.doc.tx",
            json!({ "transaction": tx_body, "dry_run": true }),
            true,
            None,
            Some(10_000),
        )
        .await
        .expect("tx dry run");
    let dry_res = dry.result.expect("dry result");
    assert_eq!(
        dry_res.get("status").and_then(Value::as_str),
        Some("dry_run")
    );
    assert_eq!(
        dry_res.get("committed").and_then(Value::as_bool),
        Some(false)
    );

    let apply = host
        .run_tool(
            &sid,
            "zenith.doc.tx",
            json!({ "transaction": tx_body, "dry_run": false }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("tx apply");
    let apply_res = apply.result.expect("apply result");
    assert_eq!(
        apply_res.get("status").and_then(Value::as_str),
        Some("applied")
    );
    assert_eq!(
        apply_res.get("committed").and_then(Value::as_bool),
        Some(true)
    );

    let after_state = host
        .read_state(
            &sid,
            &[
                STATE_URI_PROJECT_SUMMARY.to_owned(),
                STATE_URI_DOCUMENT_SOURCE.to_owned(),
            ],
        )
        .expect("read_state after");
    assert!(after_state.entries[STATE_URI_PROJECT_SUMMARY].revision > summary_rev_before);
    assert!(after_state.entries[STATE_URI_DOCUMENT_SOURCE].revision > source_rev_before);
}

#[tokio::test]
async fn render_page_emits_artifact_and_reads_back() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let job = host
        .run_tool(
            &sid,
            "zenith.render.page",
            json!({ "format": "png", "page": 1, "scale": 1.0 }),
            false,
            None,
            Some(20_000),
        )
        .await
        .expect("render png");
    let res = job.result.expect("render result");
    let artifact_id = res
        .get("artifact_id")
        .and_then(Value::as_str)
        .expect("artifact_id");
    assert_eq!(
        res.get("media_type").and_then(Value::as_str),
        Some("image/png")
    );

    let slice = host
        .read_artifact(artifact_id, None, None)
        .expect("read_artifact");
    assert!(slice.bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[tokio::test]
async fn render_page_html_and_email_emit_artifacts() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let html_job = host
        .run_tool(
            &sid,
            "zenith.render.page",
            json!({ "format": "html", "page": 1 }),
            false,
            None,
            Some(20_000),
        )
        .await
        .expect("render html");
    let html_res = html_job.result.expect("html result");
    let html_id = html_res
        .get("artifact_id")
        .and_then(Value::as_str)
        .expect("html artifact_id");
    assert_eq!(
        html_res.get("media_type").and_then(Value::as_str),
        Some("text/html; charset=utf-8")
    );
    let html_slice = host
        .read_artifact(html_id, None, None)
        .expect("read html artifact");
    let html_text = std::str::from_utf8(&html_slice.bytes).expect("utf8 html");
    assert!(html_text.contains("<html") || html_text.contains("<!DOCTYPE html>"));

    let email_job = host
        .run_tool(
            &sid,
            "zenith.render.page",
            json!({ "format": "email", "page": 1 }),
            false,
            None,
            Some(20_000),
        )
        .await
        .expect("render email");
    let email_res = email_job.result.expect("email result");
    let email_html_id = email_res
        .get("artifact_id")
        .and_then(Value::as_str)
        .expect("email html artifact_id");
    assert_eq!(
        email_res.get("media_type").and_then(Value::as_str),
        Some("text/html; charset=utf-8")
    );
    let text_art = email_res.get("text_artifact").expect("email text_artifact");
    let text_id = text_art
        .get("artifact_id")
        .and_then(Value::as_str)
        .expect("email text artifact_id");
    assert_eq!(
        text_art.get("media_type").and_then(Value::as_str),
        Some("text/plain; charset=utf-8")
    );

    let email_html_slice = host
        .read_artifact(email_html_id, None, None)
        .expect("read email html");
    assert!(!email_html_slice.bytes.is_empty());
    let email_text_slice = host
        .read_artifact(text_id, None, None)
        .expect("read email text");
    assert!(std::str::from_utf8(&email_text_slice.bytes).is_ok());
}

#[tokio::test]
async fn workspace_scratch_promote_and_finalize_lifecycle() {
    let dir = tempfile::tempdir().expect("tempdir");
    let confinement = PathConfinement {
        read_root: Some(dir.path().to_path_buf()),
        write_root: Some(dir.path().to_path_buf()),
    };
    let host = ZenithAxpHost::with_path_confinement(SAMPLE_DOC, confinement).expect("host");
    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let scratch_job = host
        .run_tool(
            &sid,
            "zenith.workspace.scratch",
            json!({
                "action": "new",
                "status": "draft",
                "source": SAMPLE_DOC
            }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("scratch new");
    let scratch_res = scratch_job.result.expect("scratch result");
    let cid = scratch_res
        .pointer("/candidate/id")
        .and_then(Value::as_str)
        .expect("candidate id")
        .to_owned();

    let sel_job = host
        .run_tool(
            &sid,
            "zenith.workspace.candidate",
            json!({ "candidate_id": cid, "status": "selected" }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("candidate select");
    assert_eq!(
        sel_job
            .result
            .expect("select result")
            .get("status")
            .and_then(Value::as_str),
        Some("selected")
    );

    let promote_job = host
        .run_tool(
            &sid,
            "zenith.workspace.promote",
            json!({
                "candidate_id": cid,
                "into_page": "p1",
                "id_suffix": ".cand"
            }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("promote");
    let promote_res = promote_job.result.expect("promote result");
    assert_eq!(
        promote_res.get("promoted").and_then(Value::as_bool),
        Some(true)
    );
    assert!(
        promote_res
            .get("revision")
            .and_then(Value::as_u64)
            .is_some()
    );

    let rej_job = host
        .run_tool(
            &sid,
            "zenith.workspace.scratch",
            json!({
                "action": "new",
                "status": "rejected",
                "source": SAMPLE_DOC
            }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("scratch rejected");
    assert!(rej_job.result.is_some());

    let fin_job = host
        .run_tool(
            &sid,
            "zenith.workspace.finalize",
            json!({ "op": "finalize" }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("finalize");
    let fin_res = fin_job.result.expect("finalize result");
    assert_eq!(fin_res.get("op").and_then(Value::as_str), Some("finalize"));
    assert!(fin_res.get("deleted").and_then(Value::as_array).is_some());
    assert!(fin_res.get("kept").and_then(Value::as_u64).is_some());

    let bundle_job = host
        .run_tool(
            &sid,
            "zenith.workspace.finalize",
            json!({
                "op": "bundle",
                "out_path": "session.zenithbundle"
            }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("bundle");
    let bundle_res = bundle_job.result.expect("bundle result");
    assert_eq!(bundle_res.get("op").and_then(Value::as_str), Some("bundle"));
    assert!(
        bundle_res
            .get("byte_len")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            > 0
    );
    assert!(dir.path().join("session.zenithbundle").exists());

    let unbundle_job = host
        .run_tool(
            &sid,
            "zenith.workspace.finalize",
            json!({
                "op": "unbundle",
                "bundle_path": "session.zenithbundle"
            }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("unbundle");
    let unbundle_res = unbundle_job.result.expect("unbundle result");
    assert_eq!(
        unbundle_res.get("op").and_then(Value::as_str),
        Some("unbundle")
    );
    assert_eq!(
        unbundle_res.get("doc_id").and_then(Value::as_str),
        Some("workspace")
    );
}

#[tokio::test]
async fn editor_open_command_and_stale_version_conflict() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let open = host
        .run_tool(
            &sid,
            "zenith.editor.open",
            json!({}),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("editor.open");
    let open_res = open.result.expect("open result");
    let ed_id = open_res
        .get("session_id")
        .and_then(Value::as_str)
        .expect("session_id")
        .to_owned();

    let outline = host
        .run_tool(
            &sid,
            "zenith.editor.command",
            json!({ "session_id": ed_id, "command": "doc.outline" }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("doc.outline");
    assert!(outline.result.is_some());

    let stale = host
        .run_tool(
            &sid,
            "zenith.editor.command",
            json!({
                "session_id": ed_id,
                "command": "doc.format",
                "version": 999
            }),
            false,
            None,
            Some(10_000),
        )
        .await;
    match stale {
        Ok(resp) => {
            assert!(resp.result.is_none(), "expected no result on conflict");
            match resp.status {
                Some(JobStatusProto::Failed { reason, .. }) => {
                    assert!(
                        reason.contains("revision conflict") && reason.contains("rev-999"),
                        "unexpected failure reason: {reason}"
                    );
                }
                other => panic!("expected Failed status, got: {other:?}"),
            }
        }
        other => panic!("expected Ok(Failed) response, got: {other:?}"),
    }
}

#[tokio::test]
async fn invalid_params_and_path_escape_are_rejected() {
    let dir = tempfile::tempdir().expect("tempdir");
    let confinement = PathConfinement {
        read_root: Some(dir.path().to_path_buf()),
        write_root: Some(dir.path().to_path_buf()),
    };
    let host = ZenithAxpHost::with_path_confinement(SAMPLE_DOC, confinement).expect("host");
    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let bad_param = host
        .run_tool(
            &sid,
            "zenith.schema.get",
            json!({ "unexpected_field": true }),
            false,
            None,
            Some(5_000),
        )
        .await;
    match bad_param {
        Err(ZenithAxpError::Axp(axp_core::Error::SchemaValidation { ref field_path, .. }))
            if field_path == "/unexpected_field" => {}
        other => panic!("expected SchemaValidation at /unexpected_field, got: {other:?}"),
    }

    let escape = host
        .run_tool(
            &sid,
            "zenith.doc.validate",
            json!({ "path": "../outside.zen" }),
            false,
            None,
            Some(5_000),
        )
        .await;
    match escape {
        Err(_) => {}
        Ok(resp) => {
            assert!(resp.result.is_none(), "expected no result on path escape");
            match resp.status {
                Some(JobStatusProto::Failed { reason, .. }) => {
                    let lower = reason.to_lowercase();
                    assert!(
                        lower.contains("escape")
                            || lower.contains("confinement")
                            || lower.contains("permission")
                            || lower.contains("outside"),
                        "unexpected failure reason for path escape: {reason}"
                    );
                }
                other => panic!("expected ../ path escape to be rejected, got: {other:?}"),
            }
        }
    }
}

#[tokio::test]
async fn loopback_router_serves_discovery_and_mcp_edge() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let router = build_loopback_router(host.runtime().clone(), "test-bearer-token", dir.path())
        .expect("router");

    let discovery = router
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri("/")
                .header(axum::http::header::HOST, "127.0.0.1")
                .body(axum::body::Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(discovery.status(), axum::http::StatusCode::OK);

    let mcp_req = router
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(axum::http::header::HOST, "127.0.0.1")
                .header(
                    axum::http::header::AUTHORIZATION,
                    "Bearer test-bearer-token",
                )
                .header(axum::http::header::CONTENT_TYPE, "application/json")
                .header(
                    axum::http::header::ACCEPT,
                    "application/json, text/event-stream",
                )
                .body(axum::body::Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "method": "initialize",
                        "params": {
                            "protocolVersion": "2025-03-26",
                            "capabilities": {},
                            "clientInfo": { "name": "zenith-test", "version": "1.0.0" }
                        }
                    })
                    .to_string(),
                ))
                .expect("mcp request"),
        )
        .await
        .expect("mcp response");
    assert_eq!(mcp_req.status(), axum::http::StatusCode::OK);
}

#[tokio::test]
async fn loopback_router_rejects_bad_auth_host_and_origin() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(SAMPLE_DOC).expect("host");
    let router = build_loopback_router(host.runtime().clone(), "test-bearer-token", dir.path())
        .expect("router");
    let init_body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "zenith-test", "version": "1.0.0" }
        }
    })
    .to_string();

    let missing_auth = router
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(axum::http::header::HOST, "127.0.0.1")
                .header(axum::http::header::CONTENT_TYPE, "application/json")
                .header(
                    axum::http::header::ACCEPT,
                    "application/json, text/event-stream",
                )
                .body(axum::body::Body::from(init_body.clone()))
                .expect("request"),
        )
        .await
        .expect("response");
    assert!(
        matches!(
            missing_auth.status(),
            axum::http::StatusCode::UNAUTHORIZED | axum::http::StatusCode::FORBIDDEN
        ),
        "expected 401/403 for missing auth, got {}",
        missing_auth.status()
    );

    let wrong_token = router
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(axum::http::header::HOST, "127.0.0.1")
                .header(axum::http::header::AUTHORIZATION, "Bearer wrong-token")
                .header(axum::http::header::CONTENT_TYPE, "application/json")
                .header(
                    axum::http::header::ACCEPT,
                    "application/json, text/event-stream",
                )
                .body(axum::body::Body::from(init_body.clone()))
                .expect("request"),
        )
        .await
        .expect("response");
    assert!(
        matches!(
            wrong_token.status(),
            axum::http::StatusCode::UNAUTHORIZED | axum::http::StatusCode::FORBIDDEN
        ),
        "expected 401/403 for wrong token, got {}",
        wrong_token.status()
    );

    let bad_host = router
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(axum::http::header::HOST, "evil.example.com")
                .header(
                    axum::http::header::AUTHORIZATION,
                    "Bearer test-bearer-token",
                )
                .header(axum::http::header::CONTENT_TYPE, "application/json")
                .header(
                    axum::http::header::ACCEPT,
                    "application/json, text/event-stream",
                )
                .body(axum::body::Body::from(init_body.clone()))
                .expect("request"),
        )
        .await
        .expect("response");
    assert!(
        matches!(
            bad_host.status(),
            axum::http::StatusCode::BAD_REQUEST | axum::http::StatusCode::FORBIDDEN
        ),
        "expected 400/403 for non-loopback Host, got {}",
        bad_host.status()
    );

    let bad_origin = router
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(axum::http::header::HOST, "127.0.0.1")
                .header(axum::http::header::ORIGIN, "https://evil.example.com")
                .header(
                    axum::http::header::AUTHORIZATION,
                    "Bearer test-bearer-token",
                )
                .header(axum::http::header::CONTENT_TYPE, "application/json")
                .header(
                    axum::http::header::ACCEPT,
                    "application/json, text/event-stream",
                )
                .body(axum::body::Body::from(init_body))
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(bad_origin.status(), axum::http::StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn merge_run_emits_row_artifacts() {
    let template = r##"zenith version=1 {
  project id="proj.merge" name="Merge Test"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#111111"
  }
  styles {}
  document id="doc.merge" title="Merge Test" {
    page id="p1" w=(px)200 h=(px)100 {
      text id="greeting" x=(px)10 y=(px)10 w=(px)180 h=(px)40 fill=(token)"color.ink" role="data.name" { span "Hello"; }
    }
  }
}
"##;
    let csv = "name\nAlice\nBob\n";

    let dir = tempfile::tempdir().expect("tempdir");
    let host = ZenithAxpHost::new(template).expect("host");
    let (session_id, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");

    for format in ["png", "svg"] {
        let resp = host
            .run_tool(
                &session_id,
                "zenith.merge.run",
                json!({
                    "doc_source": template,
                    "data_csv": csv,
                    "name_by": "name",
                    "format": format,
                }),
                false,
                None,
                Some(30_000),
            )
            .await
            .expect("invoke zenith.merge.run");
        let result = resp.result.expect("merge result");
        assert_eq!(result["total_rows"], 2);
        assert_eq!(result["written"], 2);
        assert_eq!(result["failed"], 0);
        assert_eq!(result["format"], format);

        let artifacts = result["artifacts"].as_array().expect("artifacts array");
        assert_eq!(artifacts.len(), 2);
        for (idx, expected_name) in ["Alice", "Bob"].iter().enumerate() {
            let art = &artifacts[idx];
            assert_eq!(art["row"], idx);
            assert_eq!(art["key"], *expected_name);
            let artifact_id = art["artifact_id"].as_str().expect("artifact_id");
            let slice = host
                .read_artifact(artifact_id, None, None)
                .expect("read_artifact");
            assert!(
                !slice.bytes.is_empty(),
                "empty {format} artifact for {expected_name}"
            );
        }
    }
}

#[derive(Clone, Default)]
struct SharedBuf(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for SharedBuf {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn stdio_bridge_handles_initialize_list_and_call() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let confinement = PathConfinement {
        read_root: Some(tmp.path().to_path_buf()),
        write_root: Some(tmp.path().to_path_buf()),
    };
    let host = std::sync::Arc::new(
        ZenithAxpHost::with_path_confinement(SAMPLE_DOC, confinement).expect("build host"),
    );

    let input = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "zenith.schema.get", "arguments": {} }
        }),
    ]
    .iter()
    .map(|v| format!("{}\n", serde_json::to_string(v).expect("serialize")))
    .collect::<String>();

    let reader = std::io::Cursor::new(input.into_bytes());
    let writer = SharedBuf::default();
    let out_buf = writer.0.clone();

    zenith_axp::serve_stdio_io(host, tmp.path(), reader, writer)
        .await
        .expect("serve_stdio_io");

    let raw = String::from_utf8(
        out_buf
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone(),
    )
    .expect("utf8 output");

    let mut by_id = std::collections::BTreeMap::new();
    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let val: Value = serde_json::from_str(line).expect("json-rpc line");
        let id = val["id"].as_i64().expect("numeric id");
        by_id.insert(id, val);
    }

    assert_eq!(by_id.len(), 4);
    assert_eq!(by_id[&1]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(by_id[&1]["result"]["serverInfo"]["name"], "zenith");
    assert_eq!(by_id[&2]["result"], json!({}));

    let tools = by_id[&3]["result"]["tools"]
        .as_array()
        .expect("tools array");
    assert_eq!(tools.len(), ZENITH_CAPABILITY_NAMES.len());

    assert_eq!(by_id[&4]["result"]["isError"], false);
    assert!(by_id[&4]["result"]["structuredContent"].is_object());
}
