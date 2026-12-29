//! Integration tests for Item 3 (language & direction) and Item 4
//! (single-walk template field discovery + parity with substitution).

use std::collections::BTreeSet;

use zenith_core::{
    DataContext, DataMode, KdlAdapter, KdlSource, TemplateFieldKind, TextDirection,
    resolve_direction, validate_bcp47,
};
use zenith_pipeline::Host;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::policy::PolicyFlags;
use zenith_pipeline::render::{RenderOptions, render_email, render_pdf};
use zenith_scene::{DocumentPrep, document_fields};

const SIMPLE_TEMPLATE: &str = r##"zenith version=1 {
  project id="p" name="Hello"
  document id="doc.hi" title="Hello" {
    page id="page.1" w=(px)600 h=(px)400 {
      text id="t1" x=(px)24 y=(px)24 w=(px)500 h=(px)40 {
        span "Welcome"
      }
    }
  }
}
"##;

#[test]
fn bcp47_validation_and_direction_resolution() {
    assert_eq!(validate_bcp47("en"), Ok("en".to_owned()));
    assert_eq!(validate_bcp47("ar-SA"), Ok("ar-SA".to_owned()));
    assert_eq!(validate_bcp47("zh-Hans-CN"), Ok("zh-Hans-CN".to_owned()));
    assert!(validate_bcp47("").is_err());
    assert!(validate_bcp47("en--US").is_err());
    assert!(validate_bcp47("123").is_err());
    assert!(validate_bcp47("en_US").is_err());
    assert!(validate_bcp47("toolongsub").is_err());

    assert_eq!(resolve_direction(TextDirection::Auto, Some("ar")), "rtl");
    assert_eq!(resolve_direction(TextDirection::Auto, Some("he-IL")), "rtl");
    assert_eq!(resolve_direction(TextDirection::Auto, Some("en-US")), "ltr");
    assert_eq!(resolve_direction(TextDirection::Ltr, Some("ar")), "ltr");
    assert_eq!(resolve_direction(TextDirection::Rtl, Some("en")), "rtl");
}

#[test]
fn email_and_pdf_emit_lang_dir_when_set_and_stay_identical_when_absent() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    let default_opts = RenderOptions::new(&flags);
    let base_email = render_email(host, SIMPLE_TEMPLATE, None, Some(1), default_opts).unwrap();
    let base_html = String::from_utf8(base_email.html.clone()).unwrap();
    assert!(base_html.starts_with("<!DOCTYPE html>\n<html lang=\"en\" "));
    assert!(!base_html.contains("<body dir="));

    let ar_opts = RenderOptions::new(&flags).with_lang(Some("ar-SA"));
    let ar_email = render_email(host, SIMPLE_TEMPLATE, None, Some(1), ar_opts).unwrap();
    let ar_html = String::from_utf8(ar_email.html).unwrap();
    assert!(
        ar_html.contains("<html lang=\"ar-SA\" dir=\"rtl\""),
        "{ar_html}"
    );
    assert!(ar_html.contains("<body dir=\"rtl\""), "{ar_html}");

    let pdf_ar = render_pdf(host, SIMPLE_TEMPLATE, None, 1, ar_opts).unwrap();
    let pdf_str = String::from_utf8_lossy(&pdf_ar.pdf);
    assert!(
        pdf_str.contains("/Lang (ar-SA)"),
        "PDF catalog must carry /Lang"
    );

    let bad_opts = RenderOptions::new(&flags).with_lang(Some("bad_lang!"));
    assert!(render_email(host, SIMPLE_TEMPLATE, None, Some(1), bad_opts).is_err());
    assert!(render_pdf(host, SIMPLE_TEMPLATE, None, 1, bad_opts).is_err());
}

#[test]
fn document_fields_lists_kinds_item_fields_and_matches_delivery_walk() {
    let src = r##"zenith version=1 {
  project id="p" name="Fields"
  components {
    component id="component.badge" {
      text id="b_txt" x=(px)0 y=(px)0 w=(px)100 h=(px)20 {
        span "B" data-ref="badge.label"
      }
    }
  }
  document id="doc.f" title="Fields" {
    page id="page.1" w=(px)600 h=(px)800 background=(data)"page_bg" {
      instance id="b_inst" component="component.badge" x=(px)500 y=(px)0
      rect id="r1" x=(px)0 y=(px)0 w=(px)100 h=(px)40 fill=(data)"card_color" radius=(data)"card_radius"
      text id="t1" x=(px)0 y=(px)50 w=(px)400 h=(px)30 {
        span "Name" data-ref="user.name"
        span "$0" data-ref="order.total" format="currency" precision=2
        span "0%" data-ref="order.tax_rate" format="percent"
        span "0" data-ref="order.count" format="number"
        span "Reset" link-ref="reset_url"
      }
      table id="tbl" x=(px)0 y=(px)100 w=(px)400 h=(px)180 {
        column width=(px)200
        column width=(px)200
        row repeat="items" {
          cell { text id="c1" { span "N" data-ref="item.name" } }
          cell { text id="c2" { span "U" link-ref="item.url" } }
        }
      }
      chart id="ch" kind="bar" x=(px)0 y=(px)300 w=(px)400 h=(px)160 {
        series label="S" data-ref="sales"
      }
    }
  }
}
"##;
    let doc = KdlAdapter.parse(src.as_bytes()).unwrap();
    let fields = document_fields(&doc);

    // Must be sorted by path and serializable to JSON.
    let paths: Vec<&str> = fields.iter().map(|f| f.path.as_str()).collect();
    let mut sorted = paths.clone();
    sorted.sort_unstable();
    assert_eq!(
        paths, sorted,
        "fields must be returned in stable sorted order"
    );

    let json = serde_json::to_string(&fields).unwrap();
    assert!(
        json.contains("\"currency\"") && json.contains("\"percent\"") && json.contains("\"url\"")
    );

    let find = |p: &str| fields.iter().find(|f| f.path == p).unwrap();
    assert_eq!(find("page_bg").kind, TemplateFieldKind::Color);
    assert_eq!(find("card_color").kind, TemplateFieldKind::Color);
    assert_eq!(find("card_radius").kind, TemplateFieldKind::Dimension);
    assert_eq!(find("user.name").kind, TemplateFieldKind::Text);
    assert_eq!(find("order.total").kind, TemplateFieldKind::Currency);
    assert_eq!(find("order.tax_rate").kind, TemplateFieldKind::Percent);
    assert_eq!(find("order.count").kind, TemplateFieldKind::Number);
    assert_eq!(find("reset_url").kind, TemplateFieldKind::Url);
    assert_eq!(find("sales").kind, TemplateFieldKind::List);

    let items = find("items");
    assert_eq!(items.kind, TemplateFieldKind::List);
    assert_eq!(items.item_fields.len(), 2);
    assert_eq!(items.item_fields[0].path, "name");
    assert_eq!(items.item_fields[1].path, "url");
    assert_eq!(items.item_fields[1].kind, TemplateFieldKind::Url);

    // Parity check: every top-level binding found by `document_fields` must
    // trigger a Delivery error when rendered with an empty DataContext.
    let empty = DataContext::default();
    let prep =
        DocumentPrep::new_with_delivery(&doc, Some(&empty), None, None, DataMode::Delivery, None);
    let diag_text: String = prep
        .shared_diagnostics()
        .iter()
        .map(|d| d.message.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    for field in &fields {
        assert!(
            diag_text.contains(&format!("'{}'", field.path)),
            "document_fields reported '{}' but Delivery did not flag it; diags:\n{diag_text}",
            field.path
        );
    }

    // Reverse parity: every missing field flagged by Delivery must be in
    // `document_fields` (top-level or `item.<field>` inside a list).
    let mut known: BTreeSet<String> = fields.iter().map(|f| f.path.clone()).collect();
    for f in &fields {
        for item in &f.item_fields {
            known.insert(format!("item.{}", item.path));
        }
    }
    for d in prep.shared_diagnostics() {
        if d.code == "data.delivery_missing_field" || d.code == "data.delivery_missing_list" {
            let quoted: Vec<&str> = d.message.split('\'').collect();
            if let Some(path) = quoted.get(quoted.len().saturating_sub(2)) {
                assert!(
                    known.contains(*path),
                    "Delivery flagged '{path}' not returned by document_fields: {known:?}"
                );
            }
        }
    }
}
