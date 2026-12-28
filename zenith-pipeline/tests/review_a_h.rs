//! Failing-first tests for review points A–G (Delivery mode hardening).

use std::path::Path;

use zenith_core::{DataFormat, DataMode, format_data_value};
use zenith_pipeline::Host;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::policy::PolicyFlags;
use zenith_pipeline::render::{RenderOptions, render_email, render_pdf, render_png, render_svg};

/// Review A: Delivery render with COMPLETE data and an imported component
/// must print the substituted value and NOT the authored sample fallback
/// across email HTML, plain text, PDF, SVG, and PNG.
#[test]
fn review_a_imported_component_with_full_data_substitutes_real_value() {
    let comp_src = r##"zenith version=1 {
  project id="lib" name="Shared"
  components {
    component id="badge" {
      text id="badge_txt" x=(px)0 y=(px)0 w=(px)200 h=(px)30 {
        span "SAMPLE-IMPORT-9999" data-ref="badge.label"
      }
    }
  }
  document id="doc.lib" title="Shared" {
    page id="p.lib" w=(px)200 h=(px)100 {}
  }
}
"##;
    let main_src = r##"zenith version=1 {
  project id="main" name="Main"
  imports {
    import id="shared" kind="zen" src="shared.zen"
  }
  document id="doc.main" title="Main" {
    page id="page.1" w=(px)600 h=(px)400 {
      instance id="inst1" source="shared#component.badge" x=(px)20 y=(px)20
    }
  }
}
"##;
    let mut fs = MemFs::new();
    fs.insert("shared.zen", comp_src.as_bytes().to_vec());
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data = parse_data_context_json(r#"{"badge":{"label":"REAL-VALUE-42"}}"#).unwrap();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);

    // Email Delivery rejects `instance` nodes with `email.delivery_unsupported_node`
    // rather than silently dropping content (Review 2, point 3).
    let email_err = render_email(host, main_src, Some(Path::new(".")), Some(1), opts).unwrap_err();
    assert!(
        email_err
            .diagnostics
            .iter()
            .any(|d| d.code == "email.delivery_unsupported_node" && d.is_error()),
        "expected email.delivery_unsupported_node for instance in email Delivery; got: {:?}",
        email_err.diagnostics
    );

    let pdf = render_pdf(host, main_src, Some(Path::new(".")), 1, opts).unwrap();
    assert!(!pdf.pdf.is_empty());

    let svg = render_svg(host, main_src, Some(Path::new(".")), 1, opts).unwrap();
    assert!(!svg.svg.is_empty());

    let png = render_png(host, main_src, Some(Path::new(".")), 1, opts).unwrap();
    assert!(!png.png.is_empty());

    let scene =
        zenith_pipeline::render::render_scene_json(host, main_src, Some(Path::new(".")), 1, opts)
            .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&scene.json).unwrap();
    let rendered_text: String = parsed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["op"] == "DrawGlyphRun")
        .flat_map(|c| c["glyphs"].as_array().unwrap())
        .filter_map(|g| g["text"].as_str())
        .collect();
    assert!(
        rendered_text.contains("REAL-VALUE-42"),
        "compiled scene must contain real value from imported component; got: {rendered_text}"
    );
    assert!(
        !rendered_text.contains("SAMPLE-IMPORT-9999"),
        "compiled scene must not contain sample value from imported component; got: {rendered_text}"
    );
}

/// Review A (local component + instance override): real value present, sample absent.
#[test]
fn review_a_local_component_and_override_substitute_real_value() {
    let src = r##"zenith version=1 {
  project id="p" name="Local"
  components {
    component id="card" {
      text id="card_txt" x=(px)0 y=(px)0 w=(px)200 h=(px)30 {
        span "SAMPLE-LOCAL-1111" data-ref="card.label"
      }
    }
  }
  document id="doc.local" title="Local" {
    page id="page.1" w=(px)600 h=(px)400 {
      instance id="inst1" component="card" x=(px)20 y=(px)20
    }
  }
}
"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data = parse_data_context_json(r#"{"card":{"label":"LOCAL-REAL-88"}}"#).unwrap();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);

    // Email Delivery rejects `instance` nodes instead of skipping them.
    let email_err = render_email(host, src, None, Some(1), opts).unwrap_err();
    assert!(
        email_err
            .diagnostics
            .iter()
            .any(|d| d.code == "email.delivery_unsupported_node" && d.is_error()),
        "got: {:?}",
        email_err.diagnostics
    );

    // Compiled scene renders real local component text, never the sample.
    let scene = zenith_pipeline::render::render_scene_json(host, src, None, 1, opts).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&scene.json).unwrap();
    let rendered_text: String = parsed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["op"] == "DrawGlyphRun")
        .flat_map(|c| c["glyphs"].as_array().unwrap())
        .filter_map(|g| g["text"].as_str())
        .collect();
    assert!(rendered_text.contains("LOCAL-REAL-88"), "{rendered_text}");
    assert!(
        !rendered_text.contains("SAMPLE-LOCAL-1111"),
        "{rendered_text}"
    );
}

/// Review B: markdown links (`javascript:`, disallowed host) must be rejected
/// in Delivery, AND data values inside a markdown node must NOT create links.
#[test]
fn review_b_markdown_links_checked_after_markdown_and_data_stays_literal() {
    let bad_authored = r##"zenith version=1 {
  project id="p" name="MD"
  document id="doc.md" title="MD" {
    page id="page.1" w=(px)600 h=(px)400 {
      text id="md_node" x=(px)20 y=(px)20 w=(px)500 h=(px)60 format="markdown" {
        span "Click [here](javascript:alert(1))"
      }
    }
  }
}
"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags).with_data_mode(DataMode::Delivery);
    let err = render_email(host, bad_authored, None, Some(1), opts).unwrap_err();
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "link.invalid_url" && d.is_error()),
        "authored markdown javascript link must be rejected; got: {:?}",
        err.diagnostics
    );

    let data_injection = r##"zenith version=1 {
  project id="p" name="MD"
  document id="doc.md2" title="MD" {
    page id="page.1" w=(px)600 h=(px)400 {
      text id="md_node" x=(px)20 y=(px)20 w=(px)500 h=(px)60 format="markdown" {
        span "Hello "
        span "Fallback" data-ref="user.name"
      }
    }
  }
}
"##;
    let data =
        parse_data_context_json(r#"{"user":{"name":"[evil](https://phish.example)"}}"#).unwrap();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);
    let res = render_email(host, data_injection, None, Some(1), opts).unwrap();
    let html = String::from_utf8(res.html).unwrap();
    assert!(
        !html.contains("<a href=\"https://phish.example"),
        "data value in markdown node must not create a link: {html}"
    );
}

/// Review C: mixed lists must error on wrong elements with their ORIGINAL index.
#[test]
fn review_c_mixed_lists_report_original_indices() {
    let src = r##"zenith version=1 {
  project id="p" name="Mixed"
  document id="doc.mix" title="Mixed" {
    page id="page.1" w=(px)600 h=(px)800 {
      table id="tbl" x=(px)0 y=(px)0 w=(px)400 h=(px)180 {
        column width=(px)200
        row repeat="items" {
          cell { text id="r.name" { span "F" data-ref="item.name" } }
        }
      }
      chart id="ch" kind="bar" x=(px)0 y=(px)200 w=(px)400 h=(px)160 {
        series label="S" data-ref="sales"
      }
    }
  }
}
"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data = parse_data_context_json(
        r#"{
            "items": [{"name":"ok"}, null, "bad", {"missing_name": 1}],
            "sales": [1, {"obj": true}, 3]
        }"#,
    )
    .unwrap();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);
    let err = render_email(host, src, None, Some(1), opts).unwrap_err();
    let msgs: Vec<&str> = err.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert!(
        msgs.iter().any(|m| m.contains("items[1]")),
        "expected items[1] null error; got: {msgs:?}"
    );
    assert!(
        msgs.iter().any(|m| m.contains("items[2]")),
        "expected items[2] invalid type error; got: {msgs:?}"
    );
    assert!(
        msgs.iter().any(|m| m.contains("row 3")),
        "expected original row 3 missing-field error; got: {msgs:?}"
    );
    assert!(
        msgs.iter().any(|m| m.contains("sales[1]")),
        "expected sales[1] invalid type error; got: {msgs:?}"
    );
}

/// Review D: Preview `format_data_value` must match the historical passthrough
/// behavior for `" 12 "`, `"NaN"`, and `"inf"`.
#[test]
fn review_d_format_data_value_preserves_preview_behavior() {
    let fmt = DataFormat::Number { precision: Some(0) };
    assert_eq!(format_data_value(" 12 ", &fmt), " 12 ");
    assert_eq!(format_data_value("NaN", &fmt), "NaN");
    assert_eq!(format_data_value("inf", &fmt), "inf");
}

/// Review E: numeric strings must be accepted in chart series arrays; booleans
/// must remain errors.
#[test]
fn review_e_chart_accepts_numeric_strings_and_rejects_booleans() {
    let src = r##"zenith version=1 {
  project id="p" name="Chart"
  document id="doc.ch" title="Chart" {
    page id="page.1" w=(px)600 h=(px)400 {
      chart id="ch" kind="bar" x=(px)0 y=(px)0 w=(px)400 h=(px)160 {
        series label="S" data-ref="sales"
      }
    }
  }
}
"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    let ok_data = parse_data_context_json(r#"{"sales":["12", 18, "24.5"]}"#).unwrap();
    let ok_opts = RenderOptions::new(&flags)
        .with_data(Some(&ok_data))
        .with_data_mode(DataMode::Delivery);
    zenith_pipeline::render::render_pdf(host, src, None, 1, ok_opts)
        .expect("numeric strings in chart series should succeed in Delivery PDF");

    let bool_data = parse_data_context_json(r#"{"sales":[12, true]}"#).unwrap();
    let bool_opts = RenderOptions::new(&flags)
        .with_data(Some(&bool_data))
        .with_data_mode(DataMode::Delivery);
    let err = zenith_pipeline::render::render_pdf(host, src, None, 1, bool_opts).unwrap_err();
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "data.delivery_invalid_type" && d.is_error()),
        "boolean in chart series must fail; got: {:?}",
        err.diagnostics
    );
}
