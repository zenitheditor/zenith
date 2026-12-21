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
