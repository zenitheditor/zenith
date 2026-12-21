//! Co-hosted loopback AXP endpoint and ActivityBus wiring for `EditServer`.

use std::io::{Read, Write};
use std::net::TcpStream;

use serde_json::{Value, json};
use zenith_cli::edit::{EditOptions, EditServer};

use crate::support::{DOC, raw};

fn http_get(port: u16, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).expect("write request");
    let mut buf = String::new();
    stream.read_to_string(&mut buf).expect("read response");
    let (head, body) = buf.split_once("\r\n\r\n").expect("http framing");
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .expect("status code");
    (status, body.to_owned())
}

fn axp_rpc(port: u16, token: &str, payload: &Value) -> Value {
    let body = serde_json::to_string(payload).expect("serialize rpc payload");
    let req = format!(
        "POST / HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Authorization: Bearer {token}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {len}\r\n\
         Connection: close\r\n\r\n\
         {body}",
        len = body.len(),
    );
    let reply = raw(port, req.as_bytes());
    assert_eq!(
        reply.status,
        200,
        "AXP RPC error: {}",
        String::from_utf8_lossy(&reply.body)
    );
    let json = reply.json();
    assert!(json.get("error").is_none(), "AXP JSON-RPC error: {json}");
    json["result"].clone()
}

#[test]
fn cohosted_axp_discovery_and_activity_updates() {
    let dir = tempfile::tempdir().expect("tempdir");
    let doc = dir.path().join("doc.zen");
    std::fs::write(&doc, DOC).expect("write doc");

    let options = EditOptions {
        path: doc.clone(),
        axp_bind: Some("127.0.0.1:0".parse().expect("bind addr")),
        axp_token: Some("edit-axp-token".into()),
        ..EditOptions::default()
    };
    let server = EditServer::start(&options).expect("start EditServer with AXP");
    let axp_addr = server.axp_addr().expect("axp_addr should be Some");
    assert!(axp_addr.ip().is_loopback());

    let (status, body) = http_get(axp_addr.port(), "/");
    assert_eq!(status, 200, "AXP discovery body: {body}");
    let discovery: Value = serde_json::from_str(&body).expect("discovery JSON");
    assert!(discovery.is_object(), "expected discovery JSON object");

    let cmd_body = json!({ "command": "doc.outline" }).to_string();
    let req = format!(
        "POST /api/cmd HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Authorization: Bearer {token}\r\n\
         Content-Type: application/json\r\n\
         X-Zenith-Client: browser\r\n\
         Content-Length: {len}\r\n\
         Connection: close\r\n\r\n\
         {cmd_body}",
        port = server.addr().port(),
        token = server.token(),
        len = cmd_body.len(),
    );
    let reply = raw(server.addr().port(), req.as_bytes());
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["ok"], true);

    let activity = server.activity();
    assert!(activity.last_seq() > 0, "expected activity event");
    let state = activity.studio_state();
    assert_eq!(state.status.as_deref(), Some("doc.outline"));
    assert_eq!(state.editor_session_count, 1);

    let presence = activity.host_presence();
    assert_eq!(presence.actor, zenith_axp::HostActor::Idle);
    assert!(!presence.busy);

    server.shutdown();
    server.wait();
}

#[test]
fn rejects_non_loopback_axp_bind_and_empty_token() {
    let dir = tempfile::tempdir().expect("tempdir");
    let doc = dir.path().join("doc.zen");
    std::fs::write(&doc, DOC).expect("write doc");

    let non_loopback = EditOptions {
        path: doc.clone(),
        axp_bind: Some("0.0.0.0:0".parse().expect("addr")),
        axp_token: Some("tok".into()),
        ..EditOptions::default()
    };
    let err = match EditServer::start(&non_loopback) {
        Ok(_) => panic!("non-loopback refused"),
        Err(err) => err,
    };
    assert_eq!(err.code, "edit.axp_remote_refused");

    let missing_token = EditOptions {
        path: doc,
        axp_bind: Some("127.0.0.1:0".parse().expect("addr")),
        axp_token: Some("   ".into()),
        ..EditOptions::default()
    };
    let err = match EditServer::start(&missing_token) {
        Ok(_) => panic!("empty token refused"),
        Err(err) => err,
    };
    assert_eq!(err.code, "edit.axp_missing_token");
}

#[test]
fn bidirectional_live_sync_between_edit_server_and_axp() {
    let dir = tempfile::tempdir().expect("tempdir");
    let doc = dir.path().join("doc.zen");
    std::fs::write(&doc, DOC).expect("write doc");

    let axp_token = "edit-axp-sync-token";
    let options = EditOptions {
        path: doc,
        axp_bind: Some("127.0.0.1:0".parse().expect("bind addr")),
        axp_token: Some(axp_token.into()),
        ..EditOptions::default()
    };
    let server = EditServer::start(&options).expect("start EditServer with AXP");
    let axp_port = server.axp_addr().expect("axp_addr").port();
    let edit_port = server.addr().port();

    // 1. Mutate document via EditServer POST /api/cmd (move rect box by dx=7 -> x=(px)27).
    let state_req = format!(
        "GET /api/state HTTP/1.1\r\nHost: 127.0.0.1:{edit_port}\r\n\
         Authorization: Bearer {tok}\r\nConnection: close\r\n\r\n",
        tok = server.token(),
    );
    let initial_version = raw(edit_port, state_req.as_bytes()).json()["version"]
        .as_u64()
        .expect("version");

    let cmd_body = json!({
        "command": "gesture.commit",
        "params": { "node": "box", "dx": 7, "dy": 0 },
        "version": initial_version,
    })
    .to_string();
    let cmd_req = format!(
        "POST /api/cmd HTTP/1.1\r\nHost: 127.0.0.1:{edit_port}\r\n\
         Authorization: Bearer {tok}\r\nContent-Type: application/json\r\n\
         X-Zenith-Client: browser\r\nContent-Length: {len}\r\n\
         Connection: close\r\n\r\n{cmd_body}",
        tok = server.token(),
        len = cmd_body.len(),
    );
    let reply = raw(edit_port, cmd_req.as_bytes());
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.json()["ok"],
        true,
        "cmd reply: {}",
        String::from_utf8_lossy(&reply.body)
    );

    // 2. Open AXP session and confirm state://document/source reflects the EditServer edit.
    let opened = axp_rpc(
        axp_port,
        axp_token,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "session.open",
            "params": {
                "protocol_version": "1.0.0",
                "profiles": {
                    "axp.state": ["1.0"],
                    "axp.execution": ["1.0"]
                },
                "capabilities": ["tool:zenith.doc.tx"]
            }
        }),
    );
    let session_id = opened["session_id"]
        .as_str()
        .expect("session_id")
        .to_owned();
    let cap_token = opened["cap_token"].as_str().expect("cap_token").to_owned();

    let mut synced_to_axp = false;
    for _ in 0..40 {
        let state = axp_rpc(
            axp_port,
            axp_token,
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "state.read",
                "params": {
                    "session_id": session_id,
                    "cap_token": cap_token,
                    "uri": "state://document/source"
                }
            }),
        );
        let source_text = state["value"].as_str().unwrap_or_default();
        if source_text.contains("x=(px)27") {
            synced_to_axp = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert!(
        synced_to_axp,
        "expected EditServer gesture.commit edit to sync into AXP state://document/source"
    );

    // 3. Apply zenith.doc.tx over AXP (move rect box to x=42).
    let started = axp_rpc(
        axp_port,
        axp_token,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "job.start",
            "params": {
                "session_id": session_id,
                "cap_token": cap_token,
                "kind": "capability",
                "name": "zenith.doc.tx",
                "params": {
                    "transaction": {
                        "ops": [{ "op": "set_geometry", "node": "box", "x": 42.0 }]
                    },
                    "dry_run": false
                },
                "wait_ms": 5000
            }
        }),
    );
    let job_id = started["job_id"].as_str().expect("job_id").to_owned();
    fn status_str(v: &serde_json::Value) -> Option<&str> {
        v["status"]["status"]
            .as_str()
            .or_else(|| v["status"].as_str())
    }

    let mut job_done = matches!(
        status_str(&started),
        Some("exited" | "completed" | "succeeded")
    );
    assert!(
        !matches!(status_str(&started), Some("failed" | "cancelled")),
        "AXP zenith.doc.tx job failed immediately: {started}"
    );

    let mut last_status = started;
    if !job_done {
        for _ in 0..80 {
            let status = axp_rpc(
                axp_port,
                axp_token,
                &json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "job.status",
                    "params": {
                        "session_id": session_id,
                        "cap_token": cap_token,
                        "job_id": job_id
                    }
                }),
            );
            assert!(
                !matches!(status_str(&status), Some("failed" | "cancelled")),
                "AXP zenith.doc.tx job failed: {status}"
            );
            if matches!(
                status_str(&status),
                Some("exited" | "completed" | "succeeded")
            ) {
                job_done = true;
                break;
            }
            last_status = status;
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }
    assert!(
        job_done,
        "AXP zenith.doc.tx job did not finish in time; last status: {last_status}"
    );

    // 4. Verify live EditServer GET /api/state?text=1 reflects the AXP edit.
    let state_text_req = format!(
        "GET /api/state?text=1 HTTP/1.1\r\nHost: 127.0.0.1:{edit_port}\r\n\
         Authorization: Bearer {tok}\r\nConnection: close\r\n\r\n",
        tok = server.token(),
    );
    let live_state = raw(edit_port, state_text_req.as_bytes()).json();
    let live_text = live_state["text"].as_str().expect("live text");
    assert!(
        live_text.contains("x=(px)42"),
        "expected EditServer live text to contain AXP edit, got:\n{live_text}"
    );
    assert_eq!(live_state["dirty"], true);

    server.shutdown();
    server.wait();
}

#[test]
fn cohosted_axp_exposes_ui_tree_and_handles_ui_actions() {
    let dir = tempfile::tempdir().expect("tempdir");
    let doc = dir.path().join("doc.zen");
    std::fs::write(&doc, DOC).expect("write doc");

    let axp_token = "edit-axp-ui-action-token";
    let options = EditOptions {
        path: doc,
        axp_bind: Some("127.0.0.1:0".parse().expect("bind addr")),
        axp_token: Some(axp_token.into()),
        ..EditOptions::default()
    };
    let server = EditServer::start(&options).expect("start EditServer with AXP");
    let axp_port = server.axp_addr().expect("axp_addr").port();

    let opened = axp_rpc(
        axp_port,
        axp_token,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "session.open",
            "params": {
                "protocol_version": "1.0.0",
                "profiles": {
                    "axp.state": ["1.0"],
                    "axp.execution": ["1.0"]
                },
                "capabilities": ["tool:zenith.ui.action"]
            }
        }),
    );
    let session_id = opened["session_id"]
        .as_str()
        .expect("session_id")
        .to_owned();
    let cap_token = opened["cap_token"].as_str().expect("cap_token").to_owned();

    // 1. state://studio/ui-tree should be populated with viewport + document elements.
    let ui_tree = axp_rpc(
        axp_port,
        axp_token,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "state.read",
            "params": {
                "session_id": session_id,
                "cap_token": cap_token,
                "uri": "state://studio/ui-tree"
            }
        }),
    );
    let elements = ui_tree["value"]["elements"]
        .as_array()
        .expect("ui-tree elements array");
    assert!(
        elements.iter().any(|e| e["id"] == "canvas.viewport"),
        "expected canvas.viewport in ui-tree: {ui_tree}"
    );
    assert!(
        elements.iter().any(|e| e["id"] == "node.box"),
        "expected node.box in ui-tree: {ui_tree}"
    );

    fn status_str(v: &Value) -> Option<&str> {
        v["status"]["status"]
            .as_str()
            .or_else(|| v["status"].as_str())
    }

    let run_ui_action = |id: u64, params: Value| {
        let started = axp_rpc(
            axp_port,
            axp_token,
            &json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "job.start",
                "params": {
                    "session_id": session_id,
                    "cap_token": cap_token,
                    "kind": "capability",
                    "name": "zenith.ui.action",
                    "params": params,
                    "wait_ms": 5000
                }
            }),
        );
        let job_id = started["job_id"].as_str().expect("job_id").to_owned();
        if matches!(
            status_str(&started),
            Some("exited" | "completed" | "succeeded")
        ) {
            return started;
        }
        assert!(
            !matches!(status_str(&started), Some("failed" | "cancelled")),
            "ui.action job failed immediately: {started}"
        );
        for _ in 0..80 {
            let status = axp_rpc(
                axp_port,
                axp_token,
                &json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "job.status",
                    "params": {
                        "session_id": session_id,
                        "cap_token": cap_token,
                        "job_id": job_id
                    }
                }),
            );
            assert!(
                !matches!(status_str(&status), Some("failed" | "cancelled")),
                "ui.action job failed: {status}"
            );
            if matches!(
                status_str(&status),
                Some("exited" | "completed" | "succeeded")
            ) {
                return status;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("ui.action job {job_id} did not complete in time");
    };

    // 2. Refresh UI tree via zenith.ui.action.
    let refreshed = run_ui_action(3, json!({ "action": "refresh_ui_tree" }));
    assert!(
        matches!(
            status_str(&refreshed),
            Some("exited" | "completed" | "succeeded")
        ),
        "unexpected refresh status: {refreshed}"
    );

    // 3. Select node via zenith.ui.action and verify selection appears in ui-tree.
    let selected = run_ui_action(4, json!({ "action": "select_nodes", "ids": ["box"] }));
    assert!(
        matches!(
            status_str(&selected),
            Some("exited" | "completed" | "succeeded")
        ),
        "unexpected select status: {selected}"
    );

    let after_tree = axp_rpc(
        axp_port,
        axp_token,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "state.read",
            "params": {
                "session_id": session_id,
                "cap_token": cap_token,
                "uri": "state://studio/ui-tree"
            }
        }),
    );
    let after_elements = after_tree["value"]["elements"]
        .as_array()
        .expect("updated ui-tree elements");
    assert!(
        after_elements.iter().any(|e| e["id"] == "selection.box"),
        "expected selection.box after select_nodes: {after_tree}"
    );

    server.shutdown();
    server.wait();
}
