//! Data references on master pages (shared headers and footers) follow the same
//! rules as page content: Preview keeps the sample, Delivery refuses it.

use zenith_core::DataMode;
use zenith_pipeline::Host;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::policy::PolicyFlags;
use zenith_pipeline::render::{RenderOptions, render_scene_json};

const SOURCE: &str = r##"zenith version=1 {
  project id="p" name="M"
  masters {
    master id="m1" {
      text id="foot" x=(px)10 y=(px)10 w=(px)300 h=(px)30 { span "SAMPLEMASTER" data-ref="co.name" }
    }
  }
  document id="d" title="M" {
    page id="page.1" w=(px)600 h=(px)400 master="m1" {
      text id="t" x=(px)10 y=(px)100 w=(px)300 h=(px)30 { span "x" }
    }
  }
}
"##;

fn render(json: &str, mode: DataMode) -> Result<String, Vec<String>> {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data = parse_data_context_json(json).expect("data");
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(mode);
    match render_scene_json(host, SOURCE, None, 1, opts) {
        Ok(scene) => {
            let v: serde_json::Value = serde_json::from_str(&scene.json).expect("scene json");
            Ok(v["commands"]
                .as_array()
                .expect("commands")
                .iter()
                .filter(|c| c["op"] == "DrawGlyphRun")
                .flat_map(|c| c["glyphs"].as_array().expect("glyphs").clone())
                .filter_map(|g| g["text"].as_str().map(str::to_owned))
                .collect())
        }
        Err(e) => Err(e.diagnostics.iter().map(|d| d.message.clone()).collect()),
    }
}

#[test]
fn master_text_uses_supplied_data_in_both_modes() {
    let data = r#"{"co":{"name":"REALCO"}}"#;
    assert_eq!(render(data, DataMode::Preview).expect("preview"), "REALCOx");
    assert_eq!(
        render(data, DataMode::Delivery).expect("delivery"),
        "REALCOx"
    );
}

#[test]
fn delivery_refuses_missing_master_data_and_preview_keeps_the_sample() {
    let data = r#"{"other":"1"}"#;
    assert_eq!(
        render(data, DataMode::Preview).expect("preview"),
        "SAMPLEMASTERx"
    );
    let errors = render(data, DataMode::Delivery).expect_err("must refuse");
    assert!(errors.iter().any(|m| m.contains("co.name")), "{errors:?}");
}
