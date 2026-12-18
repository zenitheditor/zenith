use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

struct Env {
    dir: TempDir,
    store: TempDir,
}

impl Env {
    fn new(src: &str) -> Self {
        let env = Self {
            dir: tempfile::tempdir().expect("document directory"),
            store: tempfile::tempdir().expect("store directory"),
        };
        fs::write(env.dir.path().join("doc.zen"), src).expect("write document");
        env
    }

    fn write_file(&self, name: &str, bytes: &[u8]) {
        fs::write(self.dir.path().join(name), bytes).expect("write asset");
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_zenith"))
            .args(["render", "doc.zen"])
            .args(args)
            .current_dir(self.dir.path())
            .env("ZENITH_DATA_DIR", self.store.path())
            .output()
            .expect("run render")
    }

    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.dir.path().join(name)).expect("read output")
    }
}

fn tiny_png_1x1() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x60,
        0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0xE5, 0x27, 0xDE, 0xFC, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}

const EMAIL_DOC: &str = r##"zenith version=1 {
  project id="proj.email" name="Receipt"
  assets {
    asset id="logo" kind="image" src="logo.png"
  }
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#f8fafc"
    token id="color.ink" type="color" value="#0f172a"
    token id="space.md" type="dimension" value=(px)16
  }
  styles {
    style id="body.text" { fill (token)"color.ink" }
  }
  defaults {
    text style="body.text"
  }
  document id="doc.email" title="Receipt" {
    page id="page.1" w=(px)600 h=(px)400 background=(token)"color.bg" {
      frame id="card" x=(px)0 y=(px)0 w=(px)600 layout="column" padding=(token)"space.md" gap=(token)"space.md" {
        image id="img.logo" asset="logo" w=(px)1 h=(px)1 name="Acme Logo"
        text id="greeting" { span "Hello email" }
      }
    }
  }
}
"##;

fn parse_json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|error| {
        panic!(
            "JSON error: {error}; stdout: {}; stderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

#[test]
fn email_text_without_email_reports_specific_usage_error() {
    let env = Env::new(EMAIL_DOC);
    let out = env.run(&["--email-text", "mail.txt"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--email-text requires --email <OUT>"),
        "got stderr: {stderr}"
    );
}

#[test]
fn email_attachments_without_email_reports_specific_usage_error() {
    let env = Env::new(EMAIL_DOC);
    let out = env.run(&["--email-attachments", "atts"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--email-attachments requires --email <OUT>"),
        "got stderr: {stderr}"
    );
}

#[test]
fn email_with_text_and_attachments_writes_files_and_reports_json() {
    let env = Env::new(EMAIL_DOC);
    let png = tiny_png_1x1();
    env.write_file("logo.png", &png);

    let out = env.run(&[
        "--email",
        "mail.html",
        "--email-text",
        "mail.txt",
        "--email-attachments",
        "atts",
        "--json",
    ]);
    assert!(
        out.status.success(),
        "stdout: {}; stderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let report = parse_json(&out);
    assert_eq!(report["schema"], "zenith-render-v1");
    assert_eq!(report["status"], "ok");

    let expected_att_path = Path::new("atts").join("logo.png").display().to_string();
    assert_eq!(
        report["outputs"],
        serde_json::json!(["mail.html", "mail.txt", expected_att_path])
    );

    let attachments = report["email_attachments"]
        .as_array()
        .expect("email_attachments array");
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0]["cid"], "logo");
    assert_eq!(attachments[0]["mime"], "image/png");
    assert_eq!(attachments[0]["bytes"], png.len());
    assert_eq!(attachments[0]["path"], expected_att_path);

    let html = String::from_utf8(env.read("mail.html")).expect("utf8 html");
    assert!(html.contains("src=\"cid:logo\""), "{html}");
    let text = String::from_utf8(env.read("mail.txt")).expect("utf8 text");
    assert!(text.contains("Hello email"), "{text}");
    assert_eq!(env.read(&expected_att_path), png);
}

#[test]
fn email_cid_image_without_email_attachments_warns_and_omits_path() {
    let env = Env::new(EMAIL_DOC);
    let png = tiny_png_1x1();
    env.write_file("logo.png", &png);

    let out = env.run(&["--email", "mail.html", "--json"]);
    assert!(
        out.status.success(),
        "stdout: {}; stderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("warning:") && stderr.contains("--email-attachments <DIR>"),
        "expected warning naming --email-attachments <DIR>, got: {stderr}"
    );

    let report = parse_json(&out);
    assert_eq!(report["status"], "ok");
    assert_eq!(report["outputs"], serde_json::json!(["mail.html"]));

    let attachments = report["email_attachments"]
        .as_array()
        .expect("email_attachments array");
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0]["cid"], "logo");
    assert_eq!(attachments[0]["mime"], "image/png");
    assert_eq!(attachments[0]["bytes"], png.len());
    assert!(
        attachments[0].get("path").is_none(),
        "path must be omitted when --email-attachments is not given: {:?}",
        attachments[0]
    );
}
