//! CLI contract tests for `zenith axp`.

use std::process::Command;

fn zenith() -> Command {
    Command::new(env!("CARGO_BIN_EXE_zenith"))
}

#[test]
fn axp_help_succeeds() {
    let out = zenith().args(["axp", "--help"]).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("--bind"));
    assert!(stdout.contains("--token"));
    assert!(stdout.contains("--state-dir"));
    assert!(stdout.contains("--socket"));
    assert!(stdout.contains("--reattach-window-secs"));
}

#[test]
fn axp_rejects_empty_token() {
    let out = zenith()
        .args(["axp", "--bind", "127.0.0.1:0", "--token", "   "])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("token"));
}

#[test]
fn axp_rejects_non_loopback_bind() {
    let out = zenith()
        .args(["axp", "--bind", "0.0.0.0:7777", "--token", "secret"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("loopback"));
}

#[test]
fn axp_stdio_responds_to_initialize_and_tools_list() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = zenith()
        .args(["axp", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let payload = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        "\n",
    );
    stdin.write_all(payload.as_bytes()).unwrap();
    drop(stdin);

    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let stdout = String::from_utf8(out.stdout).unwrap();
    let mut by_id = std::collections::BTreeMap::new();
    for line in stdout.lines().filter(|l| !l.trim().is_empty()) {
        let val: serde_json::Value = serde_json::from_str(line).unwrap();
        by_id.insert(val["id"].as_i64().unwrap(), val);
    }

    assert_eq!(by_id.len(), 2);
    assert_eq!(by_id[&1]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(by_id[&1]["result"]["serverInfo"]["name"], "zenith");
    assert_eq!(
        by_id[&2]["result"]["tools"].as_array().unwrap().len(),
        zenith_axp::ZENITH_CAPABILITY_NAMES.len()
    );
}
