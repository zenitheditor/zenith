//! `zenith render --frames`: pacing from page `auto-advance` and `fps`, and the
//! JSON report of the frame sequence.

use std::path::PathBuf;
use std::process::{Command, Output};

use tempfile::TempDir;

/// A temp project holding `t.zen`, with an isolated data directory.
struct Env {
    dir: TempDir,
    data: TempDir,
}

impl Env {
    fn with_doc(src: &str) -> Self {
        let env = Self {
            dir: TempDir::new().expect("tempdir"),
            data: TempDir::new().expect("data tempdir"),
        };
        std::fs::write(env.path("t.zen"), src).expect("write doc");
        env
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn zenith(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_zenith"))
            .args(args)
            .current_dir(self.dir.path())
            .env("ZENITH_DATA_DIR", self.data.path())
            .output()
            .expect("run zenith")
    }
}

fn json(out: &Output) -> serde_json::Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("render json: {e}\n{}", String::from_utf8_lossy(&out.stdout)))
}

/// Two pages at 10 fps. Page 1 has one build step and sets a 0.5 s
/// `auto-advance` that page 2 inherits. Page 2 enters with a 0.3 s fade.
const DECK: &str = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="color.fg" type="color" value="#f8fafc"
  }
  styles {}
  document id="d" {
    page id="p1" w=(px)64 h=(px)36 auto-advance=(ms)500 fps=10 {
      rect id="card" x=(px)8 y=(px)8 w=(px)24 h=(px)16 fill=(token)"color.fg" {
        motion {
          cue step=1 preset="fade" duration=(ms)200
        }
      }
    }
    page id="p2" w=(px)64 h=(px)36 {
      transition kind="fade" duration=(ms)300 easing="linear"
      rect id="card2" x=(px)8 y=(px)8 w=(px)24 h=(px)16 fill=(token)"color.fg"
    }
  }
}
"##;

#[test]
fn frames_follow_auto_advance_and_page_fps_and_report_in_json() {
    let env = Env::with_doc(DECK);
    let out = env.zenith(&["render", "t.zen", "--frames", "frames", "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report = json(&out);

    // p1: step 0 (0.5 s) + step 1 (0.5 s) = 10 frames. Fade: 3 frames.
    // p2: step 0 inherits 0.5 s = 5 frames. Total 18 frames at 10 fps.
    let frames = &report["frames"];
    assert_eq!(frames["fps"], 10, "{report}");
    assert_eq!(frames["count"], 18, "{report}");
    assert_eq!(frames["duration_sec"], 1.8, "{report}");
    assert_eq!(frames["width"], 64, "{report}");

    let outputs: Vec<&str> = report["outputs"]
        .as_array()
        .expect("outputs array")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(
        outputs.iter().any(|p| p.ends_with("manifest.json")),
        "{outputs:?}"
    );
    let manifest: serde_json::Value = serde_json::from_slice(
        &std::fs::read(env.path("frames/manifest.json")).expect("read manifest"),
    )
    .expect("manifest json");
    let segments: Vec<(u64, &str, u64, u64)> = manifest["timeline"]
        .as_array()
        .expect("timeline array")
        .iter()
        .map(|s| {
            (
                s["page"].as_u64().unwrap_or(0),
                s["kind"].as_str().unwrap_or(""),
                s["step"].as_u64().unwrap_or(0),
                s["start_frame"].as_u64().unwrap_or(0),
            )
        })
        .collect();
    assert_eq!(
        segments,
        vec![
            (1, "step", 0, 1),
            (1, "step", 1, 6),
            (2, "transition", 0, 11),
            (2, "step", 0, 14),
        ]
    );
    assert!(env.path("frames/frame_000018.png").exists());
    assert!(!env.path("frames/frame_000019.png").exists());
}

#[test]
fn fps_flag_overrides_the_page_fps() {
    let env = Env::with_doc(DECK);
    let out = env.zenith(&[
        "render", "t.zen", "--frames", "frames", "--fps", "20", "--json",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report = json(&out);
    assert_eq!(report["frames"]["fps"], 20, "{report}");
    assert_eq!(report["frames"]["count"], 36, "{report}");
}

#[test]
fn crf_requires_pipe_ffmpeg() {
    let env = Env::with_doc(DECK);
    let out = env.zenith(&["render", "t.zen", "--frames", "frames", "--crf", "18"]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("--crf requires --pipe-ffmpeg"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = env.zenith(&["render", "t.zen", "--pipe-ffmpeg", "o.mp4", "--crf", "52"]);
    assert!(!out.status.success(), "crf 52 is out of range");
}
