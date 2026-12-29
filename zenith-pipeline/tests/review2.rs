//! Failing-first tests for Review 2 (points 1–7).

use std::path::Path;

use zenith_core::{
    DataMode, KdlAdapter, KdlSource, TemplateFieldKind, TextDirection, resolve_direction,
    validate_bcp47,
};
use zenith_pipeline::Host;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::policy::PolicyFlags;
use zenith_pipeline::render::{
    RenderOptions, SpreadOptions, ViewOptions, render_email, render_png_spread, view_page,
};
use zenith_scene::{DocumentPrep, ImportGraph, document_fields, document_fields_with_imports};

/// Point 1: Delivery markdown preserves headings, lists, and bold wrapping a bound
/// span, matches Preview bytes for ordinary words, keeps bound values literal
/// (never creates headings/lists/links/backticks/newlines of structure), and
/// checks bound values inside markdown link targets against LinkPolicy.
#[test]
fn r2_1_markdown_preserves_structure_and_keeps_data_literal() {
    let src = r##"zenith version=1 {
  project id="p" name="MD Structure"
  document id="doc.md" title="MD Structure" {
    page id="page.1" w=(px)600 h=(px)600 {
      text id="md_head" x=(px)20 y=(px)20 w=(px)560 h=(px)60 format="markdown" {
        span "# Hello "
        span "World" data-ref="name"
      }
      text id="md_bold" x=(px)20 y=(px)90 w=(px)560 h=(px)40 format="markdown" {
        span "**"
        span "Name" data-ref="name"
        span "**"
      }
      text id="md_list" x=(px)20 y=(px)140 w=(px)560 h=(px)80 format="markdown" {
        span "- First\n- "
        span "Second" data-ref="item"
      }
    }
  }
}
"##;
    let doc = KdlAdapter.parse(src.as_bytes()).unwrap();
    let ordinary = parse_data_context_json(r#"{"name":"Ada","item":"Two"}"#).unwrap();

    let preview_prep =
        DocumentPrep::new_with_delivery(&doc, Some(&ordinary), None, None, DataMode::Preview, None);
    let delivery_prep = DocumentPrep::new_with_delivery(
        &doc,
        Some(&ordinary),
        None,
        None,
        DataMode::Delivery,
        None,
    );
    assert!(
        !delivery_prep
            .shared_diagnostics()
            .iter()
            .any(|d| d.is_error()),
        "unexpected errors: {:?}",
        delivery_prep.shared_diagnostics()
    );

    // Ordinary words: rendered HTML and plain text must match Preview byte-for-byte
    // across heading, bold-wrapping-bound-span, and list blocks.
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let p_email = render_email(
        host,
        src,
        None,
        Some(1),
        RenderOptions::new(&flags).with_data(Some(&ordinary)),
    )
    .unwrap();
    let d_email = render_email(
        host,
        src,
        None,
        Some(1),
        RenderOptions::new(&flags)
            .with_data(Some(&ordinary))
            .with_data_mode(DataMode::Delivery),
    )
    .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&p_email.text),
        String::from_utf8_lossy(&d_email.text),
        "ordinary words markdown plain text must match Preview"
    );
    let p_pdf = zenith_pipeline::render::render_pdf(
        host,
        src,
        None,
        1,
        RenderOptions::new(&flags).with_data(Some(&ordinary)),
    )
    .unwrap();
    let d_pdf = zenith_pipeline::render::render_pdf(
        host,
        src,
        None,
        1,
        RenderOptions::new(&flags)
            .with_data(Some(&ordinary))
            .with_data_mode(DataMode::Delivery),
    )
    .unwrap();
    assert_eq!(
        p_pdf.pdf, d_pdf.pdf,
        "ordinary words markdown PDF bytes must match Preview byte-for-byte"
    );
    // Keep unused variables warning-free.
    let _ = (preview_prep, delivery_prep);

    // Hostile data holding newlines, `#`, `- `, backticks, and link syntax must stay literal.
    let hostile = parse_data_context_json(
        r#"{"name":"Ada\n# Fake\n[evil](https://phish.example) `code`","item":"X\n- Y"}"#,
    )
    .unwrap();
    let hostile_prep =
        DocumentPrep::new_with_delivery(&doc, Some(&hostile), None, None, DataMode::Delivery, None);
    let h_page = &hostile_prep.document().body.pages[0];
    let debug_nodes = format!("{:?}", h_page.children);
    assert!(
        !debug_nodes.contains("link: Some(\"https://phish.example\")"),
        "hostile data injected a markdown link: {debug_nodes}"
    );
}

/// Point 1b: Bound value sitting inside a markdown link target `[x]({url})`
/// must go through LinkPolicy in Delivery.
#[test]
fn r2_1_markdown_link_target_from_data_checked_by_link_policy() {
    let src = r##"zenith version=1 {
  project id="p" name="MD Link"
  document id="doc.mdl" title="MD Link" {
    page id="page.1" w=(px)600 h=(px)200 {
      text id="md_link" x=(px)20 y=(px)20 w=(px)560 h=(px)40 format="markdown" {
        span "[click]("
        span "https://example.com" data-ref="url"
        span ")"
      }
    }
  }
}
"##;
    let doc = KdlAdapter.parse(src.as_bytes()).unwrap();
    let bad = parse_data_context_json(r#"{"url":"javascript:alert(1)"}"#).unwrap();
    let prep =
        DocumentPrep::new_with_delivery(&doc, Some(&bad), None, None, DataMode::Delivery, None);
    assert!(
        prep.shared_diagnostics()
            .iter()
            .any(|d| d.code == "link.invalid_url" && d.is_error()),
        "bound value inside markdown link target must be rejected; got: {:?}",
        prep.shared_diagnostics()
    );
}

/// Point 3: email.unsupported_node must be an un-silenceable Error in Delivery
/// (no artifact returned), while Preview keeps it as a Warning.
#[test]
fn r2_3_email_unsupported_node_is_error_in_delivery_and_warning_in_preview() {
    let src = r##"zenith version=1 {
  project id="p" name="Unsupported"
  diagnostics {
    allow "email.unsupported_node"
    allow "email.delivery_unsupported_node"
  }
  document id="doc.unsup" title="Unsupported" {
    page id="page.1" w=(px)600 h=(px)400 {
      chart id="ch" kind="bar" x=(px)20 y=(px)20 w=(px)400 h=(px)160 {
        series label="S" 1 2 3
      }
    }
  }
}
"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    // Preview succeeds (policy may even allow the warning).
    let preview = render_email(host, src, None, Some(1), RenderOptions::new(&flags));
    assert!(preview.is_ok(), "Preview must not fail on unsupported node");

    // Delivery MUST fail with an un-silenceable Error and no artifact.
    let err = render_email(
        host,
        src,
        None,
        Some(1),
        RenderOptions::new(&flags).with_data_mode(DataMode::Delivery),
    )
    .unwrap_err();
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "email.delivery_unsupported_node" && d.is_error()),
        "expected email.delivery_unsupported_node Error; got: {:?}",
        err.diagnostics
    );
}

/// Point 4: Unused components (local and imported) must NOT require data or
/// appear in `document_fields*` or trigger Delivery link errors.
#[test]
fn r2_4_unused_components_are_not_required_or_listed() {
    let lib_src = r##"zenith version=1 {
  project id="lib" name="Lib"
  components {
    component id="used_badge" {
      text id="used_txt" x=(px)0 y=(px)0 w=(px)100 h=(px)20 {
        span "Sample" data-ref="used.label"
      }
    }
    component id="unused_badge" {
      text id="unused_txt" x=(px)0 y=(px)0 w=(px)100 h=(px)20 {
        span "Sample" data-ref="unused.label" link="javascript:alert(1)"
      }
    }
  }
  document id="doc.lib" title="Lib" {
    page id="p.lib" w=(px)200 h=(px)100 {}
  }
}
"##;
    let main_src = r##"zenith version=1 {
  project id="main" name="Main"
  imports {
    import id="lib" kind="zen" src="lib.zen"
  }
  components {
    component id="local_unused" {
      text id="lu_txt" x=(px)0 y=(px)0 w=(px)100 h=(px)20 {
        span "Sample" data-ref="local_unused.secret"
      }
    }
  }
  document id="doc.main" title="Main" {
    page id="page.1" w=(px)600 h=(px)400 {
      instance id="inst1" source="lib#component.used_badge" x=(px)20 y=(px)20
    }
  }
}
"##;
    let lib_doc = KdlAdapter.parse(lib_src.as_bytes()).unwrap();
    let main_doc = KdlAdapter.parse(main_src.as_bytes()).unwrap();
    let graph = ImportGraph::new().with_document("lib", &lib_doc);

    let fields = document_fields_with_imports(&main_doc, &graph);
    let paths: Vec<&str> = fields.iter().map(|f| f.path.as_str()).collect();
    assert!(
        paths.contains(&"used.label"),
        "missing used.label: {paths:?}"
    );
    assert!(
        !paths.contains(&"unused.label"),
        "unused imported component leaked into fields: {paths:?}"
    );
    assert!(
        !paths.contains(&"local_unused.secret"),
        "unused local component leaked into fields: {paths:?}"
    );

    // Delivery with only `used.label` must succeed (no error for unused components or their links).
    let data = parse_data_context_json(r#"{"used":{"label":"OK"}}"#).unwrap();
    let prep = DocumentPrep::new_with_delivery(
        &main_doc,
        Some(&data),
        Some(&graph),
        None,
        DataMode::Delivery,
        None,
    );
    let errors: Vec<_> = prep
        .shared_diagnostics()
        .iter()
        .filter(|d| d.is_error())
        .collect();
    assert!(
        errors.is_empty(),
        "unused components must not fail Delivery: {errors:?}"
    );

    // Local-only document_fields also excludes unused local components.
    assert!(document_fields(&main_doc).is_empty());
}

/// Point 6: `merge_kind` must be order-independent and expose every kind used
/// when the same field path is bound in two different ways (e.g. Color and Url).
#[test]
fn r2_6_multi_kind_field_is_order_independent_and_exposes_all_kinds() {
    let src_a = r##"zenith version=1 {
  project id="p" name="A"
  document id="doc.a" title="A" {
    page id="page.1" w=(px)400 h=(px)200 {
      rect id="r1" x=(px)0 y=(px)0 w=(px)20 h=(px)20 fill=(data)"shared"
      text id="t1" x=(px)30 y=(px)0 w=(px)200 h=(px)20 {
        span "Link" link-ref="shared"
      }
    }
  }
}
"##;
    let src_b = r##"zenith version=1 {
  project id="p" name="B"
  document id="doc.b" title="B" {
    page id="page.1" w=(px)400 h=(px)200 {
      text id="t1" x=(px)30 y=(px)0 w=(px)200 h=(px)20 {
        span "Link" link-ref="shared"
      }
      rect id="r1" x=(px)0 y=(px)0 w=(px)20 h=(px)20 fill=(data)"shared"
    }
  }
}
"##;
    let doc_a = KdlAdapter.parse(src_a.as_bytes()).unwrap();
    let doc_b = KdlAdapter.parse(src_b.as_bytes()).unwrap();
    let fa = document_fields(&doc_a);
    let fb = document_fields(&doc_b);
    assert_eq!(
        fa[0].kind, fb[0].kind,
        "primary kind must not depend on walk order"
    );
    assert_eq!(
        fa[0].kinds, fb[0].kinds,
        "all kinds must not depend on walk order"
    );
    assert!(fa[0].kinds.contains(&TemplateFieldKind::Color));
    assert!(fa[0].kinds.contains(&TemplateFieldKind::Url));
}

/// Point 7: BCP 47 rejects bare `i`/`x`, direction respects script subtags
/// (`az-Arab` -> rtl, `ar-Latn` -> ltr), and bare `ku` is ltr.
#[test]
fn r2_7_bcp47_and_script_direction() {
    assert!(validate_bcp47("i").is_err(), "bare 'i' is not valid BCP 47");
    assert!(validate_bcp47("x").is_err(), "bare 'x' is not valid BCP 47");
    assert!(validate_bcp47("x-private").is_ok());

    assert_eq!(
        resolve_direction(TextDirection::Auto, Some("az-Arab")),
        "rtl"
    );
    assert_eq!(
        resolve_direction(TextDirection::Auto, Some("ar-Latn")),
        "ltr"
    );
    assert_eq!(resolve_direction(TextDirection::Auto, Some("ku")), "ltr");
    assert_eq!(
        resolve_direction(TextDirection::Auto, Some("ku-Arab")),
        "rtl"
    );
}

/// Point 2: SpreadOptions and ViewOptions carry data_mode + link_policy.
#[test]
fn r2_2_spread_and_view_enforce_delivery_mode() {
    let src = r##"zenith version=1 {
  project id="p" name="Spread"
  document id="doc.sp" title="Spread" {
    page id="p1" w=(px)200 h=(px)200 {
      text id="t1" x=(px)10 y=(px)10 w=(px)180 h=(px)30 {
        span "SAMPLE" data-ref="missing"
      }
    }
    page id="p2" w=(px)200 h=(px)200 {}
  }
}
"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let spread_err = render_png_spread(
        host,
        src,
        None,
        1,
        2,
        None,
        SpreadOptions {
            locked: false,
            flags: &flags,
            data: None,
            data_mode: DataMode::Delivery,
            link_policy: None,
            construction_overlay: false,
            scale: 1.0,
        },
    )
    .unwrap_err();
    assert!(
        spread_err
            .diagnostics
            .iter()
            .any(|d| d.code == "data.delivery_no_context" && d.is_error()),
        "spread in Delivery must fail; got: {:?}",
        spread_err.diagnostics
    );

    let doc = KdlAdapter.parse(src.as_bytes()).unwrap();
    let view_err = view_page(
        host,
        &doc,
        Some(Path::new(".")),
        0,
        ViewOptions {
            data: None,
            data_mode: DataMode::Delivery,
            link_policy: None,
            lint: false,
            raster: None,
            viewport: None,
        },
    )
    .unwrap_err();
    assert!(
        view_err
            .diagnostics
            .iter()
            .any(|d| d.code == "data.delivery_no_context" && d.is_error()),
        "view_page in Delivery must fail; got: {:?}",
        view_err.diagnostics
    );
}
