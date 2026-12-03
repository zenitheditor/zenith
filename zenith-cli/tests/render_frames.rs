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
    let events = manifest["events"].as_array().expect("events array");
    assert_eq!(events.len(), 1, "{events:?}");
    let e = &events[0];
    assert_eq!(e["node"], "card");
    assert_eq!(e["preset"], "fade");
    assert_eq!(e["start_sec"], 0.5);
    assert_eq!(e["end_sec"], 0.7);
    assert_eq!(e["box"], serde_json::json!([8.0, 8.0, 24.0, 16.0]));
    assert_eq!(e["from"][4], 0.0);
    assert_eq!(e["to"][4], 1.0);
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
fn video_flags_require_video_and_check_the_cq_range() {
    let env = Env::with_doc(DECK);
    let out = env.zenith(&["render", "t.zen", "--frames", "frames", "--cq", "18"]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("require --video"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = env.zenith(&["render", "t.zen", "--video", "o.mp4", "--cq", "52"]);
    assert!(!out.status.success(), "cq 52 is out of range for H.264");
    let out = env.zenith(&[
        "render", "t.zen", "--video", "o.mp4", "--codec", "av1", "--cq", "60",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn video_writes_every_frame_to_mp4_and_mkv() {
    let env = Env::with_doc(DECK);
    for (name, codec) in [("o.mp4", "h264"), ("o.mkv", "av1")] {
        let out = env.zenith(&[
            "render", "t.zen", "--video", name, "--codec", codec, "--json",
        ]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let report = json(&out);
        assert_eq!(report["frames"]["count"], 18, "{report}");
        let input = vidr::media::Input::open(&env.path(name))
            .unwrap_or_else(|e| panic!("open {name}: {e}"));
        let facts =
            vidr::media::read_stream_facts(&input).unwrap_or_else(|e| panic!("facts {name}: {e}"));
        assert_eq!(facts.frames.len(), 18, "{name}");
        assert_eq!(facts.geometry.coded.width(), 64, "{name}");
    }
}

#[test]
fn step_hold_overrides_auto_advance_for_its_step() {
    let held = DECK.replace(
        "page id=\"p1\" w=(px)64 h=(px)36 auto-advance=(ms)500 fps=10 {",
        "page id=\"p1\" w=(px)64 h=(px)36 auto-advance=(ms)500 fps=10 {\n      hold step=1 duration=(s)1",
    );
    assert_ne!(held, DECK);
    let env = Env::with_doc(&held);
    let out = env.zenith(&["render", "t.zen", "--frames", "frames", "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Step 1: 200 ms fade + 1 s hold = 12 frames instead of 5; total 18 + 7.
    assert_eq!(json(&out)["frames"]["count"], 25);
}
