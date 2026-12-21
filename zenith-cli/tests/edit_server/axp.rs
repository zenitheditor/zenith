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
    assert_eq!(presence.actor, zenith_axp::HostActor::Human);
    assert!(presence.busy);
    assert!(presence.reason.is_some());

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
