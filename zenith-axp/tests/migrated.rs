//! Domain, capability, and security tests migrated from legacy MCP suites to AXP.

use axp_proto::{EnforcementTier, JobStatusProto};
use serde_json::{Value, json};
use zenith_axp::{
    NativeFs, PathConfinement, STATE_URI_EDITOR_SESSIONS, ZENITH_CAPABILITY_NAMES, ZenithAxpHost,
};
use zenith_pipeline::SourceFs;

const VALID_DOC: &str = r##"zenith version=1 {
  project id="proj.migrated" name="Migrated Test"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#111111"
  }
  styles {}
  document id="doc.migrated" title="Migrated Test" {
    page id="p1" w=(px)400 h=(px)300 {
      rect id="box1" x=(px)20 y=(px)20 w=(px)120 h=(px)80 fill=(token)"color.ink"
    }
  }
}
"##;

const UNFORMATTED_DOC: &str = r##"zenith version=1 {
project id="proj.fmt"   name="Unformatted"
tokens format="zenith-token-v1" {
token id="color.ink" type="color" value="#222222"
}
styles {}
document id="doc.fmt" title="Unformatted" {
page id="p1" w=(px)200 h=(px)100 {
rect id="r1" x=(px)10 y=(px)10 w=(px)50 h=(px)50 fill=(token)"color.ink"
}
}
}
"##;

const INVALID_DOC: &str = r##"zenith version=1 {
  project id="proj.bad" name="Broken"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#111111"
  }
  styles {}
  document id="doc.bad" title="Broken" {
    page id="p1" w=(px)200 h=(px)100 {
      rect id="r1" x=(px)10 y=(px)10 w=(px)50 h=(px)50 fill=(token)"color.missing"
    }
  }
}
"##;

async fn setup_host(source: &str) -> (tempfile::TempDir, ZenithAxpHost, axp_proto::SessionId) {
    let dir = tempfile::tempdir().expect("tempdir");
    let confinement = PathConfinement {
        read_root: Some(dir.path().to_path_buf()),
        write_root: Some(dir.path().to_path_buf()),
    };
    let host = ZenithAxpHost::with_path_confinement(source, confinement).expect("host");
    let (sid, _token) = host
        .open_ai_session(dir.path(), EnforcementTier::DevNone, None)
        .await
        .expect("session");
    (dir, host, sid)
}

#[tokio::test]
async fn validate_inspect_tokens_and_fmt_round_trip() {
    let (_dir, host, sid) = setup_host(VALID_DOC).await;

    let valid_res = host
        .run_tool(
            &sid,
            "zenith.doc.validate",
            json!({ "source": VALID_DOC }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("validate valid")
        .result
        .expect("valid result");
    assert_eq!(
        valid_res.get("error_count").and_then(Value::as_u64),
        Some(0)
    );

    let invalid_res = host
        .run_tool(
            &sid,
            "zenith.doc.validate",
            json!({ "source": INVALID_DOC }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("validate invalid")
        .result
        .expect("invalid result");
    assert!(
        invalid_res
            .get("error_count")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            > 0
            || invalid_res
                .get("diagnostics")
                .and_then(Value::as_array)
                .is_some_and(|d| !d.is_empty()),
        "expected diagnostics for missing token reference: {invalid_res}"
    );

    let inspect_all = host
        .run_tool(
            &sid,
            "zenith.doc.inspect",
            json!({ "source": VALID_DOC }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("inspect all")
        .result
        .expect("inspect all result");
    assert!(inspect_all["page_count"].as_u64().unwrap_or(0) >= 1);
    assert!(
        inspect_all["pages"]
            .as_array()
            .is_some_and(|p| !p.is_empty())
    );
    assert!(inspect_all["token_count"].as_u64().is_some());

    let inspect_node = host
        .run_tool(
            &sid,
            "zenith.doc.inspect",
            json!({ "source": VALID_DOC, "node_id": "box1" }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("inspect node")
        .result
        .expect("inspect node result");
    assert_eq!(inspect_node["found"], true);
    assert_eq!(inspect_node["id"], "box1");
    assert_eq!(inspect_node["page"], 1);

    let tokens_res = host
        .run_tool(
            &sid,
            "zenith.doc.tokens",
            json!({ "source": VALID_DOC, "type_filter": "color" }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("tokens")
        .result
        .expect("tokens result");
    let tokens_str = tokens_res.to_string();
    assert!(tokens_str.contains("color.bg"));
    assert!(tokens_str.contains("color.ink"));

    let fmt_res = host
        .run_tool(
            &sid,
            "zenith.doc.fmt",
            json!({ "source": UNFORMATTED_DOC, "apply": false }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("fmt")
        .result
        .expect("fmt result");
    assert_eq!(fmt_res["applied"], false);
    assert!(fmt_res["changed"].is_boolean());
    assert!(fmt_res["source"].as_str().is_some_and(|s| !s.is_empty()));
}

#[tokio::test]
async fn fix_dry_run_then_apply() {
    let (_dir, host, sid) = setup_host(UNFORMATTED_DOC).await;

    let dry_res = host
        .run_tool(
            &sid,
            "zenith.doc.fix",
            json!({ "source": UNFORMATTED_DOC, "apply": false }),
            true,
            None,
            Some(10_000),
        )
        .await
        .expect("fix dry run")
        .result
        .expect("fix dry result");
    assert_eq!(dry_res["committed"], false);
    assert!(dry_res["applied"].is_array());
    assert!(dry_res["applied_count"].as_u64().is_some());
    assert!(
        dry_res["source_after"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );

    let apply_res = host
        .run_tool(
            &sid,
            "zenith.doc.fix",
            json!({ "source": UNFORMATTED_DOC, "apply": true }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("fix apply")
        .result
        .expect("fix apply result");
    assert!(apply_res["committed"].is_boolean());
    assert!(apply_res["applied"].is_array());
    assert!(apply_res["applied_count"].as_u64().is_some());
    assert!(
        apply_res["source_after"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
}

#[tokio::test]
async fn schema_and_fonts_and_theme_new() {
    let (_dir, host, sid) = setup_host(VALID_DOC).await;

    let overview = host
        .run_tool(
            &sid,
            "zenith.schema.get",
            json!({ "topic": "overview" }),
            false,
            None,
            Some(5_000),
        )
        .await
        .expect("schema overview")
        .result
        .expect("overview result");
    assert_eq!(
        overview.get("capability_count").and_then(Value::as_u64),
        Some(ZENITH_CAPABILITY_NAMES.len() as u64)
    );

    for topic in ["capabilities", "state_uris", "profile"] {
        let res = host
            .run_tool(
                &sid,
                "zenith.schema.get",
                json!({ "topic": topic }),
                false,
                None,
                Some(5_000),
            )
            .await
            .expect("schema topic")
            .result
            .expect("topic result");
        assert!(res.is_object());
    }

    let fonts = host
        .run_tool(
            &sid,
            "zenith.fonts.list",
            json!({ "include_local": false }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("fonts.list")
        .result
        .expect("fonts result");
    let bundled = fonts["bundled"].as_array().expect("bundled array");
    assert!(!bundled.is_empty(), "expected bundled font families");

    let theme = host
        .run_tool(
            &sid,
            "zenith.doc.theme_new",
            json!({
                "name": "brand",
                "scheme": "dark",
                "primary": "#3366ff",
                "accent": "#ff6633"
            }),
            false,
            None,
            Some(5_000),
        )
        .await
        .expect("theme_new")
        .result
        .expect("theme result");
    assert_eq!(theme.get("name").and_then(Value::as_str), Some("brand"));
    assert_eq!(theme.get("scheme").and_then(Value::as_str), Some("dark"));
    let theme_tokens = theme["tokens"].as_array().expect("tokens array");
    assert!(!theme_tokens.is_empty());
    assert!(
        theme_tokens
            .iter()
            .all(|t| t["id"].as_str().is_some_and(|id| id.starts_with("color.")))
    );
}

#[tokio::test]
async fn render_svg_pdf_and_png_scale() {
    let (_dir, host, sid) = setup_host(VALID_DOC).await;

    let cases: [(&str, f64, &str, &[u8]); 4] = [
        ("svg", 1.0, "image/svg+xml", b"<svg"),
        ("pdf", 1.0, "application/pdf", b"%PDF-"),
        ("png", 1.0, "image/png", b"\x89PNG\r\n\x1a\n"),
        ("png", 2.0, "image/png", b"\x89PNG\r\n\x1a\n"),
    ];

    for (format, scale, expected_mime, magic) in cases {
        let res = host
            .run_tool(
                &sid,
                "zenith.render.page",
                json!({ "format": format, "page": 1, "scale": scale }),
                false,
                None,
                Some(20_000),
            )
            .await
            .expect("render.page")
            .result
            .expect("render result");
        assert_eq!(
            res.get("media_type").and_then(Value::as_str),
            Some(expected_mime)
        );
        let artifact_id = res["artifact_id"].as_str().expect("artifact_id");
        let slice = host
            .read_artifact(artifact_id, None, None)
            .expect("read_artifact");
        assert!(!slice.bytes.is_empty());
        assert!(
            slice.bytes.starts_with(magic),
            "expected {format} bytes to start with {magic:?}"
        );
        assert!(res.get("metadata").is_some());
    }
}

#[tokio::test]
async fn perceive_page_returns_deterministic_metrics() {
    let (_dir, host, sid) = setup_host(VALID_DOC).await;

    let first = host
        .run_tool(
            &sid,
            "zenith.perceive.page",
            json!({ "page": 1 }),
            false,
            None,
            Some(20_000),
        )
        .await
        .expect("perceive first")
        .result
        .expect("perceive first result");
    let second = host
        .run_tool(
            &sid,
            "zenith.perceive.page",
            json!({ "page": 1 }),
            false,
            None,
            Some(20_000),
        )
        .await
        .expect("perceive second")
        .result
        .expect("perceive second result");
    assert!(first.is_object());
    assert_eq!(first, second, "perception metrics must be deterministic");
}

#[tokio::test]
async fn perceive_page_rejects_invalid_page_and_diagnostic_error() {
    let (_dir, host, sid) = setup_host(VALID_DOC).await;

    let bad_page = host
        .run_tool(
            &sid,
            "zenith.perceive.page",
            json!({ "page": 99 }),
            false,
            None,
            Some(20_000),
        )
        .await;
    match bad_page {
        Err(err) => {
            let msg = err.to_string().to_lowercase();
            assert!(
                msg.contains("page") && (msg.contains("range") || msg.contains("bounds")),
                "expected page-range/bounds error for page 99, got: {err}"
            );
        }
        Ok(resp) => {
            assert!(resp.result.is_none(), "expected no result for page 99");
            match resp.status {
                Some(JobStatusProto::Failed { reason, .. }) => {
                    let msg = reason.to_lowercase();
                    assert!(
                        msg.contains("page") && (msg.contains("range") || msg.contains("bounds")),
                        "expected page-range/bounds error reason for page 99, got: {reason}"
                    );
                }
                other => panic!("expected Failed status for page 99, got: {other:?}"),
            }
        }
    }

    let bad_doc = host
        .run_tool(
            &sid,
            "zenith.perceive.page",
            json!({ "page": 1, "source": INVALID_DOC }),
            false,
            None,
            Some(20_000),
        )
        .await;
    match bad_doc {
        Err(err) => {
            let msg = err.to_string().to_lowercase();
            assert!(
                msg.contains("token")
                    || msg.contains("diagnostic")
                    || msg.contains("color.missing"),
                "expected diagnostic/token error for INVALID_DOC, got: {err}"
            );
        }
        Ok(resp) => {
            assert!(
                resp.result.is_none(),
                "expected no result for doc with hard diagnostic"
            );
            match resp.status {
                Some(JobStatusProto::Failed { reason, .. }) => {
                    let msg = reason.to_lowercase();
                    assert!(
                        msg.contains("token")
                            || msg.contains("diagnostic")
                            || msg.contains("color.missing"),
                        "expected diagnostic/token error reason for INVALID_DOC, got: {reason}"
                    );
                }
                other => {
                    panic!("expected Failed status for doc with hard diagnostic, got: {other:?}")
                }
            }
        }
    }
}

#[tokio::test]
async fn merge_formats_png_svg_pdf_and_out_dir() {
    let template = r##"zenith version=1 {
  project id="proj.merge" name="Merge Migrated"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#111111"
  }
  styles {}
  document id="doc.merge" title="Merge Migrated" {
    page id="p1" w=(px)200 h=(px)100 {
      text id="greeting" x=(px)10 y=(px)10 w=(px)180 h=(px)40 fill=(token)"color.ink" role="data.name" { span "Hello"; }
    }
  }
}
"##;
    let csv = "name\nAlice\nBob\n";

    let (dir, host, sid) = setup_host(template).await;

    for format in ["png", "svg", "pdf"] {
        let res = host
            .run_tool(
                &sid,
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
            .expect("merge.run artifact mode")
            .result
            .expect("merge result");
        assert_eq!(res["total_rows"], 2);
        assert_eq!(res["written"], 2);
        assert_eq!(res["failed"], 0);
        assert_eq!(res["format"], format);
        let artifacts = res["artifacts"].as_array().expect("artifacts array");
        assert_eq!(artifacts.len(), 2);
        for art in artifacts {
            let id = art["artifact_id"].as_str().expect("artifact_id");
            let slice = host.read_artifact(id, None, None).expect("read_artifact");
            assert!(!slice.bytes.is_empty());
        }
    }

    let out_dir = dir.path().join("merge_out");
    std::fs::create_dir_all(&out_dir).expect("create out_dir");
    let res = host
        .run_tool(
            &sid,
            "zenith.merge.run",
            json!({
                "doc_source": template,
                "data_csv": csv,
                "name_by": "name",
                "format": "svg",
                "out_dir": "merge_out",
            }),
            false,
            None,
            Some(30_000),
        )
        .await
        .expect("merge.run out_dir mode")
        .result
        .expect("merge out_dir result");
    assert_eq!(res["written"], 2);
    assert_eq!(res["failed"], 0);

    let svg_files: Vec<_> = std::fs::read_dir(&out_dir)
        .expect("read out_dir")
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("svg"))
        .collect();
    assert_eq!(svg_files.len(), 2, "expected 2 SVG files in out_dir");
    for path in svg_files {
        let meta = std::fs::metadata(&path).expect("svg metadata");
        assert!(meta.len() > 0, "expected non-empty SVG at {path:?}");
    }
}

#[tokio::test]
async fn editor_session_lifecycle_open_command_render_sessions_close() {
    let (_dir, host, sid) = setup_host(VALID_DOC).await;

    let open = host
        .run_tool(
            &sid,
            "zenith.editor.open",
            json!({ "label": "migrated" }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("editor.open")
        .result
        .expect("open result");
    let ed_id = open["session_id"].as_str().expect("session_id").to_owned();

    let sessions_state = host
        .read_state(&sid, &[STATE_URI_EDITOR_SESSIONS.to_owned()])
        .expect("read editor sessions state");
    let sessions_entry = &sessions_state.entries[STATE_URI_EDITOR_SESSIONS];
    assert!(
        sessions_entry.value.to_string().contains(&ed_id),
        "expected active editor session {ed_id} in state"
    );

    let cmd = host
        .run_tool(
            &sid,
            "zenith.editor.command",
            json!({ "session_id": ed_id, "command": "doc.outline" }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("editor.command")
        .result
        .expect("command result");
    assert!(cmd.is_object());

    let rendered = host
        .run_tool(
            &sid,
            "zenith.editor.render",
            json!({ "session_id": ed_id, "page": 1, "scale": 1.0 }),
            false,
            None,
            Some(20_000),
        )
        .await
        .expect("editor.render")
        .result
        .expect("render result");
    let artifact_id = rendered["artifact_id"].as_str().expect("artifact_id");
    let slice = host
        .read_artifact(artifact_id, None, None)
        .expect("read editor PNG");
    assert!(slice.bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    let closed = host
        .run_tool(
            &sid,
            "zenith.editor.close",
            json!({ "session_id": ed_id }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("editor.close")
        .result
        .expect("close result");
    assert!(closed.is_object());

    let sessions_after = host
        .read_state(&sid, &[STATE_URI_EDITOR_SESSIONS.to_owned()])
        .expect("read editor sessions state after close");
    let sessions_after_entry = &sessions_after.entries[STATE_URI_EDITOR_SESSIONS];
    assert!(
        !sessions_after_entry.value.to_string().contains(&ed_id),
        "expected closed editor session {ed_id} to be removed from state"
    );
}

#[tokio::test]
async fn merge_run_rejects_combine_for_non_pdf_format() {
    let (_dir, host, sid) = setup_host(VALID_DOC).await;
    let res = host
        .run_tool(
            &sid,
            "zenith.merge.run",
            json!({
                "doc_source": VALID_DOC,
                "data_csv": "name\nAlice\n",
                "format": "png",
                "combine": true,
            }),
            false,
            None,
            Some(30_000),
        )
        .await;
    match res {
        Err(err) => {
            assert!(
                err.to_string().to_lowercase().contains("pdf"),
                "expected PDF error for combine+png, got: {err}"
            );
        }
        Ok(resp) => {
            assert!(resp.result.is_none(), "expected combine+png to fail");
            match resp.status {
                Some(JobStatusProto::Failed { reason, .. }) => {
                    assert!(
                        reason.to_lowercase().contains("pdf"),
                        "expected PDF error reason, got: {reason}"
                    );
                }
                other => panic!("expected Failed status for combine+png, got: {other:?}"),
            }
        }
    }
}

#[test]
fn native_fs_confined_rejects_parent_and_symlink_escape() {
    let root = tempfile::tempdir().expect("tempdir");
    let workspace = root.path().join("workspace");
    let outside = root.path().join("outside");
    std::fs::create_dir_all(&workspace).expect("create workspace");
    std::fs::create_dir_all(&outside).expect("create outside");

    let inside = workspace.join("inside.txt");
    let secret = outside.join("secret.txt");
    std::fs::write(&inside, "inside-ok").expect("write inside");
    std::fs::write(&secret, "top-secret").expect("write secret");

    let fs = NativeFs::confined(workspace.clone());
    assert!(fs.exists(&inside) && fs.is_file(&inside));
    assert_eq!(
        fs.read_to_string(&inside).expect("read inside"),
        "inside-ok"
    );

    let parent_escape = workspace.join("../outside/secret.txt");
    assert!(!fs.exists(&parent_escape) && !fs.is_file(&parent_escape));
    assert!(fs.read_to_string(&parent_escape).is_err());

    #[cfg(unix)]
    {
        let link = workspace.join("secret_link.txt");
        std::os::unix::fs::symlink(&secret, &link).expect("create symlink");
        assert!(!fs.exists(&link) && !fs.is_file(&link));
        assert!(fs.read_to_string(&link).is_err());
    }
}

#[tokio::test]
async fn doc_validate_rejects_outside_asset_via_scoped_host() {
    let root = tempfile::tempdir().expect("tempdir");
    let workspace = root.path().join("workspace");
    let outside = root.path().join("outside");
    std::fs::create_dir_all(&workspace).expect("create workspace");
    std::fs::create_dir_all(&outside).expect("create outside");
    let secret = outside.join("secret.txt");
    std::fs::write(&secret, "top-secret").expect("write secret");

    let confinement = PathConfinement {
        read_root: Some(workspace.clone()),
        write_root: Some(workspace.clone()),
    };
    let host = ZenithAxpHost::with_path_confinement(VALID_DOC, confinement).expect("host");
    let (sid, _token) = host
        .open_ai_session(&workspace, EnforcementTier::DevNone, None)
        .await
        .expect("session");

    let mut cases = vec!["../outside/secret.txt"];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&secret, workspace.join("linked.png")).expect("create symlink");
        cases.push("linked.png");
    }

    for src in cases {
        let doc = format!(
            "zenith version=1 {{\n  project id=\"proj.escape\" name=\"Escape\"\n  assets {{\n    asset id=\"asset.secret\" kind=\"image\" src=\"{src}\"\n  }}\n  tokens format=\"zenith-token-v1\" {{ token id=\"color.bg\" type=\"color\" value=\"#ffffff\" }}\n  styles {{}}\n  document id=\"doc.escape\" title=\"Escape\" {{\n    page id=\"p1\" w=(px)200 h=(px)100 background=(token)\"color.bg\" {{\n      image id=\"img.secret\" asset=\"asset.secret\" x=(px)0 y=(px)0 w=(px)100 h=(px)100 fit=\"stretch\"\n    }}\n  }}\n}}\n"
        );
        let resp = host
            .run_tool(
                &sid,
                "zenith.doc.validate",
                json!({ "source": doc }),
                false,
                None,
                Some(10_000),
            )
            .await
            .expect("validate escaping asset");
        let res = resp.result.unwrap_or_else(|| {
            panic!(
                "expected validate result for src={src}, got status={:?}",
                resp.status
            )
        });
        assert!(
            res["error_count"].as_u64().unwrap_or(0) > 0,
            "src={src}: {res}"
        );
        assert!(
            res["diagnostics"]
                .as_array()
                .is_some_and(|d| d.iter().any(|item| item["code"] == "asset.missing")),
            "expected asset.missing for src={src}: {res}"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn symlink_escape_outside_workspace_is_rejected() {
    let outside_dir = tempfile::tempdir().expect("outside tempdir");
    let outside_file = outside_dir.path().join("secret.zen");
    std::fs::write(&outside_file, VALID_DOC).expect("write outside file");

    let (workspace, host, sid) = setup_host(VALID_DOC).await;
    let link_path = workspace.path().join("escape.zen");
    std::os::unix::fs::symlink(&outside_file, &link_path).expect("create symlink");

    let res = host
        .run_tool(
            &sid,
            "zenith.doc.validate",
            json!({ "path": "escape.zen" }),
            false,
            None,
            Some(5_000),
        )
        .await;
    match res {
        Err(_) => {}
        Ok(resp) => {
            assert!(
                resp.result.is_none(),
                "expected symlink escape to be rejected, got result: {:?}",
                resp.result
            );
            match resp.status {
                Some(JobStatusProto::Failed { reason, .. }) => {
                    let lower = reason.to_lowercase();
                    assert!(
                        lower.contains("escape")
                            || lower.contains("confinement")
                            || lower.contains("permission")
                            || lower.contains("outside"),
                        "unexpected failure reason for symlink escape: {reason}"
                    );
                }
                other => panic!("expected Failed status for symlink escape, got: {other:?}"),
            }
        }
    }
}

#[tokio::test]
async fn run_tx_expected_revision_conflict_is_rejected() {
    let (_dir, host, sid) = setup_host(VALID_DOC).await;

    let tx = json!({
        "ops": [
            {
                "op": "set_geometry",
                "node": "box1",
                "w": 150.0
            }
        ]
    });

    // Stale expected_revision (99 != 1) must be rejected with RevisionConflict.
    let stale_err = host.engine().run_tx(tx.clone(), false, Some(99)).await;
    assert!(
        matches!(
            stale_err,
            Err(zenith_axp::ZenithAxpError::RevisionConflict {
                expected: 99,
                actual: 1
            })
        ),
        "expected RevisionConflict(99, 1), got: {stale_err:?}"
    );

    // Matching expected_revision (1) succeeds and advances revision to 2.
    let ok_res = host
        .run_tool(
            &sid,
            "zenith.doc.tx",
            json!({
                "transaction": tx,
                "dry_run": false,
                "expected_revision": 1
            }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("tx apply")
        .result
        .expect("tx result");
    assert_eq!(ok_res["committed"], true);
    assert_eq!(ok_res["revision"], 2);

    // Replaying with old expected_revision (1) now conflicts with actual 2.
    let replay_err = host.engine().run_tx(tx, false, Some(1)).await;
    assert!(
        matches!(
            replay_err,
            Err(zenith_axp::ZenithAxpError::RevisionConflict {
                expected: 1,
                actual: 2
            })
        ),
        "expected RevisionConflict(1, 2), got: {replay_err:?}"
    );
}

#[tokio::test]
async fn editor_command_stale_version_conflict_is_rejected() {
    let (_dir, host, sid) = setup_host(VALID_DOC).await;

    let open = host
        .run_tool(
            &sid,
            "zenith.editor.open",
            json!({ "label": "stale-check" }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("editor.open")
        .result
        .expect("open result");
    let ed_id = open["session_id"].as_str().expect("session_id").to_owned();

    let err = host
        .engine()
        .editor_command(ed_id, "doc.outline".to_owned(), json!({}), Some(999))
        .await;
    assert!(
        matches!(
            err,
            Err(zenith_axp::ZenithAxpError::RevisionConflict { .. })
        ),
        "expected RevisionConflict for stale editor version, got: {err:?}"
    );
}

#[tokio::test]
async fn workspace_fresh_scratch_list_empty_and_canonical_doc_id() {
    let (dir, host, sid) = setup_host(VALID_DOC).await;
    std::fs::write(dir.path().join("doc.zen"), VALID_DOC).expect("write doc.zen");

    let list_plain = host
        .run_tool(
            &sid,
            "zenith.workspace.scratch",
            json!({ "action": "list", "path": "doc.zen" }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("scratch list doc.zen")
        .result
        .expect("list plain result");
    assert_eq!(list_plain["candidates"], json!([]));

    let list_dot = host
        .run_tool(
            &sid,
            "zenith.workspace.scratch",
            json!({ "action": "list", "path": "./doc.zen" }),
            false,
            None,
            Some(10_000),
        )
        .await
        .expect("scratch list ./doc.zen")
        .result
        .expect("list dot result");
    assert_eq!(list_dot["candidates"], json!([]));
    assert_eq!(
        list_plain["doc_id"], list_dot["doc_id"],
        "expected canonical doc_id for doc.zen and ./doc.zen"
    );
}

#[tokio::test]
async fn stdio_recovers_from_malformed_json_line() {
    use std::io::{Cursor, Write};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct SharedBuf(Arc<Mutex<Vec<u8>>>);

    impl Write for SharedBuf {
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

    let dir = tempfile::tempdir().expect("tempdir");
    let host = std::sync::Arc::new(ZenithAxpHost::new(VALID_DOC).expect("host"));
    let input = b"{not valid json\n{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}\n";
    let out = SharedBuf::default();

    zenith_axp::serve_stdio_io(host, dir.path(), Cursor::new(input.to_vec()), out.clone())
        .await
        .expect("serve_stdio_io");

    let text = String::from_utf8(
        out.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone(),
    )
    .expect("utf8 output");
    let lines: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).expect("valid json response line"))
        .collect();
    assert_eq!(lines.len(), 2, "expected 2 response lines, got: {lines:?}");
    assert_eq!(lines[0]["error"]["code"], -32700);
    assert_eq!(lines[1]["id"], 7);
    assert_eq!(lines[1]["result"], json!({}));
}
