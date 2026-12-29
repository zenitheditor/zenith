//! Tests for `PreparedTemplate` and `prepare_template`.

use std::path::Path;
use std::time::Duration;

use zenith_core::DataMode;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::render::{
    PageRect, PageSelection, RegionView, RenderLimits, RenderOptions, compile_pages,
    render_contact_sheet, render_email, render_frame_at, render_frames, render_html, render_pdf,
    render_pdf_pages, render_png, render_png_pages, render_png_region, render_scene_json,
    render_svg, render_svg_pages,
};
use zenith_pipeline::{
    Clock, ConfigFile, ConfigSource, FramesOptions, Host, MemFs, NoConfig, PolicyFlags,
    PreparedTemplate, prepare_template,
};

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn prepared_template_is_send_and_sync() {
    assert_send_sync::<PreparedTemplate>();
}

const SIMPLE_DOC: &str = r##"zenith version=1 {
  project id="proj.prep" name="Prep"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#111827"
    token id="type.body" type="dimension" value=(px)12
  }
  styles {}
  document id="doc.prep" title="Prep" {
    page id="page.1" w=(px)200 h=(px)100 {
      text id="t1" x=(px)10 y=(px)10 w=(px)180 h=(px)30 fill=(token)"color.ink" font-size=(token)"type.body" { span "Hi" data-ref="greeting" }
    }
  }
}
"##;

/// Document with an import AND a warning diagnostic (unused token / fallback warning)
/// so diagnostic ordering and contents are compared across every entry point.
const IMPORT_WITH_WARN_DOC: &str = r##"zenith version=1 {
  project id="proj.prep" name="Prep"
  imports {
    import id="card" kind="zen" src="card.zen"
  }
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#111827"
    token id="type.body" type="dimension" value=(px)12
    token id="color.unused" type="color" value="#112233"
  }
  styles {}
  document id="doc.prep" title="Prep" {
    page id="page.1" w=(px)200 h=(px)100 {
      instance id="box1" source="card#component.box" x=(px)10 y=(px)10
      text id="t1" x=(px)10 y=(px)50 w=(px)180 h=(px)30 fill=(token)"color.ink" font-size=(token)"type.body" { span "Hi" data-ref="greeting" }
    }
  }
}
"##;

const CARD_IMPORT: &str = r##"zenith version=1 {
  project id="proj.card" name="Card"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#111827"
    token id="type.body" type="dimension" value=(px)12
  }
  styles {}
  document id="doc.card" title="Card" { page id="page.card" w=(px)10 h=(px)10 }
  components {
    component id="box" {
      text id="lbl" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.ink" font-size=(token)"type.body" { span "CARD_LABEL" }
    }
  }
}
"##;

#[test]
fn all_entry_points_match_with_and_without_prepared() {
    let root = Path::new("/proj");
    let fs = MemFs::new().with(root.join("card.zen"), CARD_IMPORT.as_bytes());
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let ctx = parse_data_context_json(r#"{"greeting":"Hello Prepared"}"#).expect("data");

    let prepared =
        prepare_template(host, IMPORT_WITH_WARN_DOC, Some(root), &flags).expect("prepare");
    // Ensure our test document really produces at least one diagnostic to compare.
    let opts_plain = RenderOptions::new(&flags)
        .with_data(Some(&ctx))
        .with_data_mode(DataMode::Delivery);
    let opts_prep = opts_plain.with_prepared(Some(&prepared));

    // compile_pages
    let c_plain = compile_pages(
        host,
        IMPORT_WITH_WARN_DOC,
        Some(root),
        PageSelection::All,
        opts_plain,
        true,
    )
    .expect("compile plain");
    let c_prep = compile_pages(
        host,
        IMPORT_WITH_WARN_DOC,
        Some(root),
        PageSelection::All,
        opts_prep,
        true,
    )
    .expect("compile prep");
    assert_eq!(c_plain.diagnostics, c_prep.diagnostics);
    assert!(
        !c_plain.diagnostics.is_empty(),
        "expected warning diagnostic"
    );
    assert_eq!(c_plain.pages.len(), c_prep.pages.len());
    assert_eq!(
        c_plain.pages[0].scene.to_json().expect("json"),
        c_prep.pages[0].scene.to_json().expect("json")
    );

    // render_scene_json
    let s_plain = render_scene_json(host, IMPORT_WITH_WARN_DOC, Some(root), 1, opts_plain)
        .expect("scene plain");
    let s_prep = render_scene_json(host, IMPORT_WITH_WARN_DOC, Some(root), 1, opts_prep)
        .expect("scene prep");
    assert_eq!(s_plain.json, s_prep.json);
    assert_eq!(s_plain.diagnostics, s_prep.diagnostics);

    // render_png
    let png_plain =
        render_png(host, IMPORT_WITH_WARN_DOC, Some(root), 1, opts_plain).expect("png plain");
    let png_prep =
        render_png(host, IMPORT_WITH_WARN_DOC, Some(root), 1, opts_prep).expect("png prep");
    assert_eq!(png_plain.png, png_prep.png);
    assert_eq!(png_plain.diagnostics, png_prep.diagnostics);

    // render_png_pages
    let pngs_plain = render_png_pages(host, IMPORT_WITH_WARN_DOC, Some(root), opts_plain)
        .expect("png pages plain");
    let pngs_prep = render_png_pages(host, IMPORT_WITH_WARN_DOC, Some(root), opts_prep)
        .expect("png pages prep");
    assert_eq!(pngs_plain.pages, pngs_prep.pages);
    assert_eq!(pngs_plain.diagnostics, pngs_prep.diagnostics);

    // render_png_region
    let view = RegionView::Page(PageRect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 50.0,
    });
    let reg_plain = render_png_region(host, IMPORT_WITH_WARN_DOC, Some(root), 1, opts_plain, view)
        .expect("region plain");
    let reg_prep = render_png_region(host, IMPORT_WITH_WARN_DOC, Some(root), 1, opts_prep, view)
        .expect("region prep");
    assert_eq!(reg_plain.png, reg_prep.png);
    assert_eq!(reg_plain.diagnostics, reg_prep.diagnostics);

    // render_contact_sheet
    let cs_plain = render_contact_sheet(
        host,
        IMPORT_WITH_WARN_DOC,
        Some(root),
        None,
        None,
        opts_plain,
    )
    .expect("contact sheet plain");
    let cs_prep = render_contact_sheet(
        host,
        IMPORT_WITH_WARN_DOC,
        Some(root),
        None,
        None,
        opts_prep,
    )
    .expect("contact sheet prep");
    assert_eq!(cs_plain.png, cs_prep.png);
    assert_eq!(cs_plain.diagnostics, cs_prep.diagnostics);

    // render_svg
    let svg_plain =
        render_svg(host, IMPORT_WITH_WARN_DOC, Some(root), 1, opts_plain).expect("svg plain");
    let svg_prep =
        render_svg(host, IMPORT_WITH_WARN_DOC, Some(root), 1, opts_prep).expect("svg prep");
    assert_eq!(svg_plain.svg, svg_prep.svg);
    assert_eq!(svg_plain.diagnostics, svg_prep.diagnostics);

    // render_svg_pages
    let svgs_plain = render_svg_pages(host, IMPORT_WITH_WARN_DOC, Some(root), opts_plain)
        .expect("svg pages plain");
    let svgs_prep = render_svg_pages(host, IMPORT_WITH_WARN_DOC, Some(root), opts_prep)
        .expect("svg pages prep");
    assert_eq!(svgs_plain.pages.len(), svgs_prep.pages.len());
    assert_eq!(svgs_plain.pages[0].svg, svgs_prep.pages[0].svg);
    assert_eq!(svgs_plain.diagnostics, svgs_prep.diagnostics);

    // render_pdf
    let pdf_plain =
        render_pdf(host, IMPORT_WITH_WARN_DOC, Some(root), 1, opts_plain).expect("pdf plain");
    let pdf_prep =
        render_pdf(host, IMPORT_WITH_WARN_DOC, Some(root), 1, opts_prep).expect("pdf prep");
    assert_eq!(pdf_plain.pdf, pdf_prep.pdf);
    assert_eq!(pdf_plain.diagnostics, pdf_prep.diagnostics);

    // render_pdf_pages
    let pdfs_plain = render_pdf_pages(host, IMPORT_WITH_WARN_DOC, Some(root), opts_plain)
        .expect("pdf pages plain");
    let pdfs_prep = render_pdf_pages(host, IMPORT_WITH_WARN_DOC, Some(root), opts_prep)
        .expect("pdf pages prep");
    assert_eq!(pdfs_plain.pdf, pdfs_prep.pdf);
    assert_eq!(pdfs_plain.diagnostics, pdfs_prep.diagnostics);

    // render_html
    let html_plain = render_html(host, IMPORT_WITH_WARN_DOC, Some(root), Some(1), opts_plain)
        .expect("html plain");
    let html_prep =
        render_html(host, IMPORT_WITH_WARN_DOC, Some(root), Some(1), opts_prep).expect("html prep");
    assert_eq!(html_plain.html, html_prep.html);
    assert_eq!(html_plain.diagnostics, html_prep.diagnostics);

    // render_email: component instances are refused in email, so use the plain document.
    let email_prepared = prepare_template(host, SIMPLE_DOC, None, &flags).expect("prepare");
    let email_plain =
        render_email(host, SIMPLE_DOC, None, Some(1), opts_plain).expect("email plain");
    let email_prep = render_email(
        host,
        SIMPLE_DOC,
        None,
        Some(1),
        opts_plain.with_prepared(Some(&email_prepared)),
    )
    .expect("email prep");
    assert_eq!(email_plain.html, email_prep.html);
    assert_eq!(email_plain.diagnostics, email_prep.diagnostics);

    // render_frames
    let fopts = FramesOptions::default();
    let mut plain_frames = Vec::new();
    let mut prep_frames = Vec::new();
    let f_plain = render_frames(
        host,
        IMPORT_WITH_WARN_DOC,
        Some(root),
        Some(1),
        opts_plain,
        fopts,
        &mut |out| {
            plain_frames.push(out.png);
            std::ops::ControlFlow::Continue(())
        },
    )
    .expect("frames plain");
    let f_prep = render_frames(
        host,
        IMPORT_WITH_WARN_DOC,
        Some(root),
        Some(1),
        opts_prep,
        fopts,
        &mut |out| {
            prep_frames.push(out.png);
            std::ops::ControlFlow::Continue(())
        },
    )
    .expect("frames prep");
    assert_eq!(plain_frames, prep_frames);
    assert_eq!(f_plain.diagnostics, f_prep.diagnostics);

    // render_frame_at
    let fa_plain = render_frame_at(
        host,
        IMPORT_WITH_WARN_DOC,
        Some(root),
        1,
        Some(0),
        None,
        opts_plain,
    )
    .expect("frame_at plain");
    let fa_prep = render_frame_at(
        host,
        IMPORT_WITH_WARN_DOC,
        Some(root),
        1,
        Some(0),
        None,
        opts_prep,
    )
    .expect("frame_at prep");
    assert_eq!(fa_plain.frame.png, fa_prep.frame.png);
    assert_eq!(fa_plain.diagnostics, fa_prep.diagnostics);
}

#[test]
fn debug_does_not_leak_source_text() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let secret = "SECRET_TEMPLATE_SOURCE_MARKER_42";
    let src = SIMPLE_DOC.replace("Prep", secret);
    let prepared = prepare_template(host, &src, None, &flags).expect("prepare");
    let dbg = format!("{prepared:?}");
    assert!(!dbg.contains(secret), "Debug leaked source: {dbg}");
    assert!(dbg.contains("PreparedTemplate"));
}

#[test]
fn mismatch_reports_render_prepared_mismatch_without_leaking_content() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let prepared = prepare_template(host, SIMPLE_DOC, None, &flags).expect("prepare");

    // 1. src differs
    let secret_src = SIMPLE_DOC.replace("Prep", "SECRET_SRC_MARKER");
    let err = render_pdf(
        host,
        &secret_src,
        None,
        1,
        RenderOptions::new(&flags).with_prepared(Some(&prepared)),
    )
    .expect_err("src mismatch must fail");
    assert_eq!(err.exit_code, 2);
    assert_eq!(err.diagnostics[0].code, "render.prepared_mismatch");
    assert!(err.message.contains("src"));
    assert!(!err.message.contains("SECRET_SRC_MARKER"));

    // 2. project_dir differs
    let err = render_pdf(
        host,
        SIMPLE_DOC,
        Some(Path::new("/secret/project/dir")),
        1,
        RenderOptions::new(&flags).with_prepared(Some(&prepared)),
    )
    .expect_err("project_dir mismatch must fail");
    assert_eq!(err.exit_code, 2);
    assert_eq!(err.diagnostics[0].code, "render.prepared_mismatch");
    assert!(err.message.contains("project_dir"));
    assert!(!err.message.contains("secret/project/dir"));

    // 3. flags differ
    let other_flags = PolicyFlags {
        warn: vec!["SECRET_FLAG_CODE".to_owned()],
        ..PolicyFlags::default()
    };
    let err = render_pdf(
        host,
        SIMPLE_DOC,
        None,
        1,
        RenderOptions::new(&other_flags).with_prepared(Some(&prepared)),
    )
    .expect_err("flags mismatch must fail");
    assert_eq!(err.exit_code, 2);
    assert_eq!(err.diagnostics[0].code, "render.prepared_mismatch");
    assert!(err.message.contains("flags"));
    assert!(!err.message.contains("SECRET_FLAG_CODE"));
}

#[test]
fn import_file_changed_after_prepare_uses_prepared_snapshot() {
    let root = Path::new("/proj");
    let main_src = r##"zenith version=1 {
  project id="proj.imp" name="Imp"
  imports {
    import id="card" kind="zen" src="card.zen"
  }
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#111827"
    token id="type.body" type="dimension" value=(px)12
  }
  styles {}
  document id="doc.imp" title="Imp" {
    page id="page.1" w=(px)200 h=(px)100 {
      instance id="box1" source="card#component.box" x=(px)10 y=(px)10
    }
  }
}
"##;
    let card_v1 = r##"zenith version=1 {
  project id="proj.card" name="Card"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#111827"
    token id="type.body" type="dimension" value=(px)12
  }
  styles {}
  document id="doc.card" title="Card" { page id="page.card" w=(px)10 h=(px)10 }
  components {
    component id="box" {
      text id="lbl" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.ink" font-size=(token)"type.body" { span "VERSION_ONE" }
    }
  }
}
"##;
    let card_v2 = card_v1.replace("VERSION_ONE", "VERSION_TWO");

    let fs_v1 = MemFs::new().with(root.join("card.zen"), card_v1.as_bytes());
    let host_v1 = Host::new(&fs_v1, &NoConfig);
    let flags = PolicyFlags::default();
    let prepared = prepare_template(host_v1, main_src, Some(root), &flags).expect("prepare");

    // Mutate import file in a new filesystem backing the render call.
    let fs_v2 = MemFs::new().with(root.join("card.zen"), card_v2.as_bytes());
    let host_v2 = Host::new(&fs_v2, &NoConfig);
    let compiled = compile_pages(
        host_v2,
        main_src,
        Some(root),
        PageSelection::All,
        RenderOptions::new(&flags).with_prepared(Some(&prepared)),
        false,
    )
    .expect("render with prepared");
    let text: String = compiled.pages[0]
        .scene
        .commands
        .iter()
        .filter_map(|c| match c {
            zenith_scene::SceneCommand::DrawGlyphRun { glyphs, .. } => {
                Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
            }
            _ => None,
        })
        .collect();
    assert!(text.contains("VERSION_ONE"), "{text}");
    assert!(!text.contains("VERSION_TWO"), "{text}");
}

struct BadConfig;
impl ConfigSource for BadConfig {
    fn global(&self) -> Result<Option<ConfigFile>, String> {
        Ok(Some(ConfigFile {
            path: std::path::PathBuf::from("/bad.kdl"),
            bytes: b"not valid {{{ kdl".to_vec(),
        }))
    }
    fn local(&self, _start_dir: &Path) -> Result<Option<ConfigFile>, String> {
        Ok(None)
    }
}

#[test]
fn prepare_errors_equal_render_errors() {
    let fs = MemFs::new();
    let flags = PolicyFlags::default();
    let host = Host::new(&fs, &NoConfig);

    // Parse error
    let bad_parse = "zenith version=1 {{{";
    let p_err = prepare_template(host, bad_parse, None, &flags).expect_err("parse err");
    let r_err =
        render_pdf(host, bad_parse, None, 1, RenderOptions::new(&flags)).expect_err("render err");
    assert_eq!(p_err.exit_code, r_err.exit_code);
    assert_eq!(p_err.message, r_err.message);
    assert_eq!(p_err.diagnostics, r_err.diagnostics);

    // Validation error
    let bad_val = r##"zenith version=1 {
  project id="proj.bad" name="Bad"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#111827"
    token id="type.body" type="dimension" value=(px)12
  }
  styles {}
  document id="doc.bad" title="Bad" {
    page id="p" w=(px)100 h=(px)100 {
      rect id="dup" x=(px)0 y=(px)0 w=(px)10 h=(px)10
      rect id="dup" x=(px)0 y=(px)0 w=(px)10 h=(px)10
    }
  }
}
"##;
    let p_err = prepare_template(host, bad_val, None, &flags).expect_err("val err");
    let r_err =
        render_pdf(host, bad_val, None, 1, RenderOptions::new(&flags)).expect_err("render val err");
    assert_eq!(p_err.exit_code, r_err.exit_code);
    assert_eq!(p_err.message, r_err.message);

    // Config error
    let bad_host = Host::new(&fs, &BadConfig);
    let p_err = prepare_template(bad_host, SIMPLE_DOC, None, &flags).expect_err("cfg err");
    let r_err = render_pdf(bad_host, SIMPLE_DOC, None, 1, RenderOptions::new(&flags))
        .expect_err("rcfg err");
    assert_eq!(p_err.exit_code, r_err.exit_code);
    assert_eq!(p_err.message, r_err.message);
}

struct StubClock;
impl Clock for StubClock {
    fn now(&self) -> Duration {
        Duration::from_millis(0)
    }
}

#[test]
fn limits_and_clock_still_apply_with_prepared() {
    let fs = MemFs::new();
    let host_no_clock = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let prepared = prepare_template(host_no_clock, SIMPLE_DOC, None, &flags).expect("prepare");

    // Timeout without clock fails loudly with render.clock_missing.
    let err = render_pdf(
        host_no_clock,
        SIMPLE_DOC,
        None,
        1,
        RenderOptions::new(&flags)
            .with_prepared(Some(&prepared))
            .with_limits(RenderLimits::default().with_timeout(Duration::from_secs(1))),
    )
    .expect_err("timeout without clock must fail");
    assert_eq!(err.diagnostics[0].code, "render.clock_missing");

    // Timeout with clock succeeds.
    let clock = StubClock;
    let host_with_clock = Host::new(&fs, &NoConfig).with_clock(&clock);
    render_pdf(
        host_with_clock,
        SIMPLE_DOC,
        None,
        1,
        RenderOptions::new(&flags)
            .with_prepared(Some(&prepared))
            .with_limits(RenderLimits::default().with_timeout(Duration::from_secs(5))),
    )
    .expect("timeout with clock succeeds");
}
