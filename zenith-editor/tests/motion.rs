use serde_json::json;
use zenith_editor::{Env, Request, Session, execute};
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::{Host, PolicyFlags};

const DOC: &str = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#0f172a"
    token id="color.accent" type="color" value="#38bdf8"
    token id="motion.fast" type="duration" value=(ms)220
    token id="motion.spring" type="easing" {
      spring stiffness=260 damping=24 mass=1
    }
  }
  styles {}
  document id="doc.1" {
    page id="page.1" w=(px)1280 h=(px)720 background=(token)"color.bg" {
      transition kind="fade" duration=(token)"motion.fast" easing=(token)"motion.spring"
      notes "Speaker note one"
      rect id="card.1" x=(px)100 y=(px)100 w=(px)200 h=(px)120 fill=(token)"color.accent" {
        motion {
          cue step=1 preset="fade-up" duration=(token)"motion.fast" easing=(token)"motion.spring"
        }
      }
    }
  }
}
"##;

#[test]
fn editor_motion_inspect_and_html_pdf_steps_export() {
    let fs = MemFs::new();
    let cfg = NoConfig;
    let host = Host::new(&fs, &cfg);
    let flags = PolicyFlags::default();
    let env = Env::new(host, None, &flags);

    let opened = execute(
        &env,
        Session::new(""),
        &Request::new("doc.open", json!({ "text": DOC })),
    );
    assert!(opened.result.is_ok(), "doc.open: {:?}", opened.result);

    let inspected = execute(
        &env,
        opened.session,
        &Request::new("motion.inspect", json!({})),
    );
    let body = inspected.result.expect("motion.inspect ok");
    assert_eq!(body["page_id"], "page.1");
    assert_eq!(body["notes"], "Speaker note one");
    assert_eq!(body["max_step"], 1);
    assert_eq!(body["cues"].as_array().unwrap().len(), 1);

    let html_out = execute(
        &env,
        inspected.session,
        &Request::new("doc.export", json!({ "format": "html" })),
    );
    let html_val = html_out.result.expect("html export ok");
    assert_eq!(html_val["format"], "html");
    assert_eq!(html_val["mime"], "text/html");
    assert!(html_val["bytes"].as_u64().unwrap() > 1000);

    let pdf_out = execute(
        &env,
        html_out.session,
        &Request::new("doc.export", json!({ "format": "pdf_steps" })),
    );
    let pdf_val = pdf_out.result.expect("pdf_steps export ok");
    assert_eq!(pdf_val["format"], "pdf_steps");
    assert_eq!(pdf_val["mime"], "application/pdf");
    assert!(pdf_val["bytes"].as_u64().unwrap() > 100);

    let prev0 = execute(
        &env,
        pdf_out.session,
        &Request::new("motion.preview_at", json!({ "step": 0, "scale": 0.25 })),
    );
    let p0 = prev0.result.expect("preview_at step 0 ok");
    assert_eq!(p0["format"], "png");
    assert_eq!(p0["step"], 0);
    assert_eq!(p0["width"], 320);
    assert_eq!(p0["height"], 180);

    let prev1 = execute(
        &env,
        prev0.session,
        &Request::new("motion.preview_at", json!({ "step": 1, "scale": 0.25 })),
    );
    let p1 = prev1.result.expect("preview_at step 1 ok");
    assert_eq!(p1["step"], 1);
    assert_ne!(
        p0["base64"], p1["base64"],
        "step 0 (hidden entrance) and step 1 (visible card) must render distinct PNGs"
    );
}
