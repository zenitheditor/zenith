//! Delivery mode vs Preview mode integration tests.
//!
//! Covers:
//! - `DataMode::Preview` preserves existing fallback behavior and bytes.
//! - `DataMode::Delivery` turns every missing field, null, wrong type, missing
//!   list, missing row field, unparseable format, and missing data context into
//!   an un-silenceable `Error` diagnostic and returns no artifact.
//! - Data values are never included in diagnostic messages.
//! - Delivery with complete valid data is byte-identical to Preview.

use zenith_core::DataMode;
use zenith_pipeline::Host;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::policy::PolicyFlags;
use zenith_pipeline::render::{
    RenderOptions, render_email, render_html, render_pdf, render_png, render_svg,
};

const SAMPLE_TEMPLATE: &str = r##"zenith version=1 {
  project id="p" name="Reset Notice"
  document id="doc1" title="Reset Notice" {
    page id="page1" name="Page 1" w=(px)600 h=(px)400 {
      text id="greeting" x=(px)24 y=(px)24 w=(px)552 h=(px)40 {
        span "Sample greeting "
        span "SAMPLE-USER-1234" data-ref="user.name"
      }
      text id="code" x=(px)24 y=(px)80 w=(px)552 h=(px)40 {
        span "Code: "
        span "000000" data-ref="reset_code"
      }
    }
  }
}
"##;

const RICH_TEMPLATE: &str = r##"zenith version=1 {
  project id="p" name="Order Summary"
  document id="doc.rich" title="Order Summary" {
    page id="page.1" w=(px)600 h=(px)800 {
      frame id="card" x=(px)0 y=(px)0 w=(px)600 layout="column" padding=(px)16 gap=(px)12 {
        group id="nested" {
          text id="customer" x=(px)0 y=(px)0 w=(px)400 h=(px)30 {
            span "Fallback Customer" data-ref="customer"
          }
          rect id="swatch" x=(px)0 y=(px)36 w=(px)40 h=(px)20 fill=(data)"accent" radius=(data)"corner_radius"
        }
        text id="total" {
          span "$0.00" data-ref="amount" format="currency" precision=2
        }
        table id="items" header-rows=1 {
          column width=(px)300
          column width=(px)150
          row {
            cell { text id="h.name" { span "Item" } }
            cell { text id="h.qty" { span "Qty" } }
          }
          row repeat="items" {
            cell { text id="r.name" { span "Fallback Item" data-ref="item.name" } }
            cell { text id="r.qty" { span "0" data-ref="item.qty" } }
          }
        }
        chart id="sales_chart" kind="bar" w=(px)400 h=(px)160 {
          series label="Sales" data-ref="sales"
        }
      }
    }
  }
}
"##;

#[test]
fn preview_prints_sample_code_when_field_missing() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data = parse_data_context_json(r#"{"user":{"name":"Ada"}}"#).unwrap();
    let opts = RenderOptions::new(&flags).with_data(Some(&data));

    let email = render_email(host, SAMPLE_TEMPLATE, None, Some(1), opts).unwrap();
    let html = String::from_utf8(email.html).unwrap();
    let text = String::from_utf8(email.text).unwrap();
    assert!(
        text.contains("000000"),
        "Preview keeps sample fallback code in plain text"
    );
    assert!(
        html.contains("000000"),
        "Preview keeps sample fallback code in HTML"
    );

    let pdf = render_pdf(host, SAMPLE_TEMPLATE, None, 1, opts).unwrap();
    assert!(!pdf.pdf.is_empty(), "Preview still produces PDF bytes");
    assert!(
        pdf.diagnostics
            .iter()
            .any(|d| d.code == "data.missing_field")
    );
}

#[test]
fn delivery_rejects_missing_field_across_email_pdf_svg_png_html() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data = parse_data_context_json(r#"{"user":{"name":"Ada"}}"#).unwrap();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);

    let err_email = render_email(host, SAMPLE_TEMPLATE, None, Some(1), opts).unwrap_err();
    assert!(
        err_email
            .diagnostics
            .iter()
            .any(|d| d.code == "data.delivery_missing_field" && d.is_error()),
        "got: {:?}",
        err_email.diagnostics
    );

    let err_pdf = render_pdf(host, SAMPLE_TEMPLATE, None, 1, opts).unwrap_err();
    assert!(
        err_pdf
            .diagnostics
            .iter()
            .any(|d| d.code == "data.delivery_missing_field" && d.is_error()),
        "got: {:?}",
        err_pdf.diagnostics
    );

    let err_svg = render_svg(host, SAMPLE_TEMPLATE, None, 1, opts).unwrap_err();
    assert!(
        err_svg
            .diagnostics
            .iter()
            .any(|d| d.code == "data.delivery_missing_field")
    );

    let err_png = render_png(host, SAMPLE_TEMPLATE, None, 1, opts).unwrap_err();
    assert!(
        err_png
            .diagnostics
            .iter()
            .any(|d| d.code == "data.delivery_missing_field")
    );

    let err_html = render_html(host, SAMPLE_TEMPLATE, None, Some(1), opts).unwrap_err();
    assert!(
        err_html
            .diagnostics
            .iter()
            .any(|d| d.code == "data.delivery_missing_field")
    );
}

#[test]
fn delivery_rejects_missing_data_context_on_bound_document() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags).with_data_mode(DataMode::Delivery);

    let err = render_email(host, SAMPLE_TEMPLATE, None, Some(1), opts).unwrap_err();
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "data.delivery_no_context" && d.is_error()),
        "got: {:?}",
        err.diagnostics
    );
}

#[test]
fn delivery_reports_all_errors_and_never_leaks_values() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let secret = "SECRET-TOKEN-998877";
    let json = format!(
        r#"{{
            "customer": null,
            "accent": "{secret}",
            "corner_radius": "not-a-number-{secret}",
            "amount": "bad-money-{secret}",
            "items": [
                {{"name": "Widget", "qty": 2}},
                {{"name": "Gadget"}}
            ],
            "sales": [1, null, "bad-{secret}"]
        }}"#
    );
    let data = parse_data_context_json(&json).unwrap();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);

    let err = render_email(host, RICH_TEMPLATE, None, Some(1), opts).unwrap_err();
    let codes: Vec<&str> = err.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(
        codes.contains(&"data.delivery_null_value"),
        "codes: {codes:?}"
    );
    assert!(
        codes.contains(&"data.delivery_invalid_type"),
        "codes: {codes:?}"
    );
    assert!(
        codes.contains(&"data.delivery_format_failed"),
        "codes: {codes:?}"
    );
    assert!(
        codes.contains(&"data.delivery_missing_field"),
        "codes: {codes:?}"
    );

    for d in &err.diagnostics {
        assert!(
            !d.message.contains(secret),
            "diagnostic leaked secret value: {}",
            d.message
        );
    }
}

#[test]
fn delivery_rejects_non_scalar_object_and_missing_repeat_list() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data = parse_data_context_json(
        r##"{
            "customer": {"nested": "obj"},
            "accent": "#2563eb",
            "corner_radius": 8,
            "amount": 42.5,
            "sales": [10, 20]
        }"##,
    )
    .unwrap();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);

    let err = render_email(host, RICH_TEMPLATE, None, Some(1), opts).unwrap_err();
    let codes: Vec<&str> = err.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(
        codes.contains(&"data.delivery_invalid_type"),
        "codes: {codes:?}"
    );
    assert!(
        codes.contains(&"data.delivery_missing_list"),
        "codes: {codes:?}"
    );
}

#[test]
fn delivery_accepts_empty_list_and_empty_string_and_matches_preview_bytes() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data = parse_data_context_json(
        r##"{
            "customer": "",
            "accent": "#2563eb",
            "corner_radius": 8,
            "amount": 1234.5,
            "items": [],
            "sales": []
        }"##,
    )
    .unwrap();

    let preview_opts = RenderOptions::new(&flags).with_data(Some(&data));
    let delivery_opts = preview_opts.with_data_mode(DataMode::Delivery);

    // Email Delivery rejects `RICH_TEMPLATE` because it contains a chart node
    // (unsupported by email export; Review 2 point 3).
    let d_email_err = render_email(host, RICH_TEMPLATE, None, Some(1), delivery_opts).unwrap_err();
    assert!(
        d_email_err
            .diagnostics
            .iter()
            .any(|d| d.code == "email.delivery_unsupported_node" && d.is_error())
    );

    // Chart-free template matches byte-identically between Preview and Delivery in email.
    let sample_data =
        parse_data_context_json(r#"{"user":{"name":""},"reset_code":"482913"}"#).unwrap();
    let p_email = render_email(
        host,
        SAMPLE_TEMPLATE,
        None,
        Some(1),
        RenderOptions::new(&flags).with_data(Some(&sample_data)),
    )
    .unwrap();
    let d_email = render_email(
        host,
        SAMPLE_TEMPLATE,
        None,
        Some(1),
        RenderOptions::new(&flags)
            .with_data(Some(&sample_data))
            .with_data_mode(DataMode::Delivery),
    )
    .unwrap();
    assert_eq!(p_email.html, d_email.html);
    assert_eq!(p_email.text, d_email.text);

    // PDF supports charts and matches Preview bytes identically in Delivery.
    let p_pdf = render_pdf(host, RICH_TEMPLATE, None, 1, preview_opts).unwrap();
    let d_pdf = render_pdf(host, RICH_TEMPLATE, None, 1, delivery_opts).unwrap();
    assert_eq!(p_pdf.pdf, d_pdf.pdf);
}

#[test]
fn delivery_errors_cannot_be_silenced_by_policy() {
    let src = r##"zenith version=1 {
  project id="p" name="Policy Test"
  diagnostics {
    allow "data.delivery_missing_field"
    allow "data.delivery_null_value"
    warn "data.delivery_format_failed"
  }
  document id="doc.pol" title="Policy Test" {
    page id="page.1" w=(px)600 h=(px)400 {
      text id="t1" x=(px)20 y=(px)20 w=(px)500 h=(px)40 {
        span "Fallback" data-ref="missing"
      }
    }
  }
}
"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data = parse_data_context_json(r#"{}"#).unwrap();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);

    let err = render_email(host, src, None, Some(1), opts).unwrap_err();
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "data.delivery_missing_field" && d.is_error()),
        "policy must not lower delivery errors; got: {:?}",
        err.diagnostics
    );
}

#[test]
fn delivery_escapes_script_quotes_kdl_and_template_markers_as_plain_text() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let payload = r#"<script>alert("x")</script> span "kdl" {{x}}"#;
    let json = serde_json::json!({
        "user": { "name": payload },
        "reset_code": "482913"
    })
    .to_string();
    let data = parse_data_context_json(&json).unwrap();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);

    let email = render_email(host, SAMPLE_TEMPLATE, None, Some(1), opts).unwrap();
    let html = String::from_utf8(email.html).unwrap();
    let text = String::from_utf8(email.text).unwrap();

    assert!(!html.contains("<script>"), "raw script tag must be escaped");
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("{{x}}"));
    assert!(text.contains(payload));
}

#[test]
fn delivery_checks_component_and_import_bindings() {
    let comp_src = r##"zenith version=1 {
  project id="lib" name="Shared"
  components {
    component id="badge" {
      text id="badge_txt" x=(px)0 y=(px)0 w=(px)200 h=(px)30 {
        span "Sample" data-ref="badge.label"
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
      instance id="inst1" source="shared#badge" x=(px)20 y=(px)20
    }
  }
}
"##;
    let mut fs = MemFs::new();
    fs.insert("shared.zen", comp_src.as_bytes().to_vec());
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data = parse_data_context_json(r#"{}"#).unwrap();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);

    let err = render_email(
        host,
        main_src,
        Some(std::path::Path::new(".")),
        Some(1),
        opts,
    )
    .unwrap_err();
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "data.delivery_missing_field" && d.is_error()),
        "expected missing binding error from imported component; got: {:?}",
        err.diagnostics
    );
}
