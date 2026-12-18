//! Integration tests for `zenith_scene::email` (`compile_email_page`).

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::parse;
use zenith_core::Severity;
use zenith_scene::email::GMAIL_CLIP_BYTES;
use zenith_scene::{DocumentPrep, EmailCompileOptions, PreloadedEmailAsset, compile_email_page};

#[test]
fn flow_column_row_rich_spans_table_divider_preheader_and_color_scheme() {
    let src = r##"zenith version=1 {
  project id="proj.mail" name="Weekly Digest"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#111827"
    token id="color.mark" type="color" value="#fef08a"
    token id="color.header" type="color" value="#e2e8f0"
    token id="color.zebra" type="color" value="#f8fafc"
    token id="color.border" type="color" value="#cbd5e1"
    token id="font.sans" type="fontFamily" value="Inter"
    token id="size.body" type="dimension" value=(px)16
    token id="space.gap" type="dimension" value=(px)12
    token id="space.pad" type="dimension" value=(px)8
  }
  styles {}
  document id="doc.mail" title="Weekly Digest" {
    page id="page.1" w=(px)600 h=(px)900 background=(token)"color.bg" {
      text id="pre.1" role="preheader" {
        span "Preview inbox snippet"
      }
      frame id="stack.main" layout="column" gap=(token)"space.gap" padding=(token)"space.pad" {
        frame id="row.top" layout="row" gap=(token)"space.gap" {
          text id="col.left" w=(px)280 font-family=(token)"font.sans" font-size=(token)"size.body" fill=(token)"color.ink" {
            span "Left" font-weight=700
          }
          text id="col.right" w=(px)280 direction="rtl" {
            span "Right" italic=#true underline=#true strikethrough=#true code=#true highlight=(token)"color.mark"
          }
        }
        line id="div.1" x1=(px)0 y1=(px)0 x2=(px)560 y2=(px)0 stroke=(token)"color.border"
        text id="body.link" {
          span "Read more" link="https://example.com/news"
        }
        table id="tbl.1" header-rows=1 header-fill=(token)"color.header" zebra-fill=(token)"color.zebra" border=(token)"color.border" cell-padding=(token)"space.pad" {
          column width=(px)300
          column width=(px)260
          row {
            cell colspan=2 { text id="th.1" { span "Summary" } }
          }
          row {
            cell rowspan=2 { text id="td.a" { span "Merged" } }
            cell { text id="td.b" { span "Row 1" } }
          }
          row {
            cell { text id="td.c" { span "Row 2" } }
          }
        }
      }
    }
  }
}"##;

    let doc = parse(src);
    let prep = DocumentPrep::new(&doc, None, None);
    let out = compile_email_page(
        prep.document(),
        prep.resolved(),
        &BTreeMap::new(),
        EmailCompileOptions::default(),
    );

    assert!(
        out.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        out.diagnostics
    );

    assert!(out.html.contains("<!DOCTYPE html>"));
    assert!(
        out.html
            .contains("<meta name=\"color-scheme\" content=\"light dark\">")
    );
    assert!(
        out.html
            .contains("<meta name=\"supported-color-schemes\" content=\"light dark\">")
    );
    assert!(out.html.contains("<!--[if mso]><table"));
    assert!(out.html.contains("max-width:600px"));
    assert!(out.html.contains("display:none;font-size:1px"));
    assert!(out.html.contains("Preview inbox snippet"));
    // Gap spacer row between column children.
    assert!(out.html.contains("height:12px;line-height:12px"));
    // Row horizontal cell widths + rtl + auto dir.
    assert!(out.html.contains("width=\"280\""));
    assert!(out.html.contains("dir=\"rtl\""));
    assert!(out.html.contains("dir=\"auto\""));
    // Rich spans.
    assert!(out.html.contains("font-weight:700;"));
    assert!(out.html.contains("font-style:italic;"));
    assert!(out.html.contains("text-decoration:underline line-through;"));
    assert!(out.html.contains("<code "));
    assert!(out.html.contains("background-color:#fef08a;"));
    assert!(out.html.contains("href=\"https://example.com/news\""));
    // Divider line.
    assert!(out.html.contains("border-top:1px solid #cbd5e1;"));
    // Table semantics & zebra/header/spans.
    assert!(
        out.html.contains(
            "<colgroup><col style=\"width:300px;\"><col style=\"width:260px;\"></colgroup>"
        )
    );
    assert!(out.html.contains("<thead><tr><th colspan=\"2\""));
    assert!(out.html.contains("background-color:#e2e8f0;"));
    assert!(out.html.contains("rowspan=\"2\""));
    assert!(out.html.contains("background-color:#f8fafc;"));

    // Plain-text companion.
    assert!(!out.text.contains("Preview inbox snippet"));
    assert!(out.text.contains("Left | Right"));
    assert!(out.text.contains("---"));
    assert!(out.text.contains("Read more (https://example.com/news)"));
    assert!(out.text.contains("Merged | Row 1"));
}

#[test]
fn outlook_vml_cta_button_for_frame_and_text() {
    let src = r##"zenith version=1 {
  project id="proj.cta" name="CTA"
  tokens format="zenith-token-v1" {
    token id="color.btn" type="color" value="#1d4ed8"
    token id="color.fg" type="color" value="#ffffff"
    token id="rad.btn" type="dimension" value=(px)8
  }
  styles {}
  document id="doc.cta" title="CTA" {
    page id="page.1" w=(px)600 h=(px)400 {
      frame id="cta.frame" w=(px)220 h=(px)48 fill=(token)"color.btn" radius=(token)"rad.btn" {
        text id="cta.label" fill=(token)"color.fg" {
          span "Get Started" link="https://example.com/start"
        }
      }
      text id="cta.standalone" role="cta" {
        span "Learn More" link="mailto:hello@example.com"
      }
    }
  }
}"##;

    let doc = parse(src);
    let prep = DocumentPrep::new(&doc, None, None);
    let out = compile_email_page(
        prep.document(),
        prep.resolved(),
        &BTreeMap::new(),
        EmailCompileOptions::default(),
    );

    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert!(out.html.contains("<!--[if mso]><v:roundrect"));
    assert!(out.html.contains("fillcolor=\"#1d4ed8\""));
    assert!(out.html.contains("href=\"https://example.com/start\""));
    assert!(
        out.html
            .contains("<!--[if !mso]><!--><a href=\"https://example.com/start\"")
    );
    assert!(out.html.contains("Get Started</a><!--<![endif]-->"));
    assert!(out.html.contains("href=\"mailto:hello@example.com\""));
    assert!(out.text.contains("Get Started (https://example.com/start)"));
    assert!(out.text.contains("Learn More (mailto:hello@example.com)"));
}

#[test]
fn xss_escaping_and_disallowed_url_scheme_stripping() {
    let src = r##"zenith version=1 {
  project id="proj.xss" name="<script>bad</script>"
  styles {}
  document id="doc.xss" {
    page id="page.1" w=(px)600 h=(px)400 {
      text id="t.xss" {
        span "<script>alert(1)</script>" link="javascript:alert(1)"
      }
      text id="t.data" {
        span "DataLink" link="data:text/html,<script>alert(1)</script>"
      }
    }
  }
}"##;

    let doc = parse(src);
    let prep = DocumentPrep::new(&doc, None, None);
    let out = compile_email_page(
        prep.document(),
        prep.resolved(),
        &BTreeMap::new(),
        EmailCompileOptions::default(),
    );

    assert!(!out.html.contains("<script>alert(1)</script>"));
    assert!(!out.html.contains("<script>bad</script>"));
    assert!(out.html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(out.html.contains("&lt;script&gt;bad&lt;/script&gt;"));
    assert!(!out.html.contains("javascript:"));
    assert!(!out.html.contains("data:text/html"));

    let unsafe_diags: Vec<_> = out
        .diagnostics
        .iter()
        .filter(|d| d.code == "email.unsafe_url")
        .collect();
    assert_eq!(unsafe_diags.len(), 2);
    assert_eq!(unsafe_diags[0].severity, Severity::Warning);
    assert!(!out.text.contains("javascript:"));
    assert!(!out.text.contains("data:text/html"));
}

#[test]
fn preloaded_image_emits_cid_and_attachment() {
    let src = r##"zenith version=1 {
  project id="proj.img" name="Images"
  assets {
    asset id="brand/logo" kind="image" src="brand/logo.png"
  }
  styles {}
  document id="doc.img" {
    page id="page.1" w=(px)600 h=(px)400 {
      image id="img.1" asset="brand/logo" name="Brand <Logo>"
    }
  }
}"##;

    let doc = parse(src);
    let prep = DocumentPrep::new(&doc, None, None);
    let bytes: Arc<[u8]> = Arc::from(vec![0x89, 0x50, 0x4E, 0x47].as_slice());
    let mut assets = BTreeMap::new();
    assets.insert(
        "brand/logo".to_owned(),
        PreloadedEmailAsset {
            mime: "image/png".to_owned(),
            bytes: bytes.clone(),
            width: Some(180),
            height: Some(60),
        },
    );

    let out = compile_email_page(
        prep.document(),
        prep.resolved(),
        &assets,
        EmailCompileOptions::default(),
    );

    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert_eq!(out.attachments.len(), 1);
    assert_eq!(out.attachments[0].cid, "brand_logo");
    assert_eq!(out.attachments[0].mime, "image/png");
    assert_eq!(out.attachments[0].bytes, bytes);
    assert!(out.html.contains("src=\"cid:brand_logo\""));
    assert!(out.html.contains("alt=\"Brand &lt;Logo&gt;\""));
    assert!(out.html.contains("width=\"180\" height=\"60\""));
    assert!(
        out.html
            .contains("display:block;border:0;max-width:100%;height:auto;")
    );
    assert!(out.text.contains("[Image: Brand <Logo>]"));
}

#[test]
fn unsupported_nodes_absolute_overlap_and_gmail_clip_risk() {
    let filler = "A".repeat(GMAIL_CLIP_BYTES + 256);
    let src = format!(
        r##"zenith version=1 {{
  project id="proj.warn" name="Warnings"
  styles {{}}
  document id="doc.warn" {{
    page id="page.1" w=(px)600 h=(px)600 {{
      ellipse id="el.vis" x=(px)10 y=(px)10 w=(px)50 h=(px)50
      ellipse id="el.hidden" x=(px)10 y=(px)10 w=(px)50 h=(px)50 visible=#false
      connector id="conn.1" from="el.vis" to="t.big"
      frame id="abs.frame" layout="absolute" x=(px)0 y=(px)0 w=(px)400 h=(px)100 {{
        text id="t.big" {{
          span "{filler}"
        }}
      }}
    }}
  }}
}}"##
    );

    let doc = parse(&src);
    let prep = DocumentPrep::new(&doc, None, None);
    let out = compile_email_page(
        prep.document(),
        prep.resolved(),
        &BTreeMap::new(),
        EmailCompileOptions::default(),
    );

    let unsupported_ids: Vec<Option<&str>> = out
        .diagnostics
        .iter()
        .filter(|d| d.code == "email.unsupported_node")
        .map(|d| d.subject_id.as_deref())
        .collect();
    assert_eq!(unsupported_ids, vec![Some("el.vis"), Some("conn.1")]);

    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "email.absolute_overlap" && d.severity == Severity::Warning),
        "expected email.absolute_overlap warning; got {:?}",
        out.diagnostics
    );
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "email.gmail_clip_risk" && d.severity == Severity::Advisory),
        "expected email.gmail_clip_risk advisory; got {:?}",
        out.diagnostics
    );
}
