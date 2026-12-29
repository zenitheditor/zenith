//! Text in Chinese, Korean, Japanese, Arabic, Hebrew, and emoji renders
//! through the fallback chain with no `font.glyph_missing`, in PNG, SVG,
//! and PDF output.

use zenith_core::Diagnostic;
use zenith_fonts_fallback::fallback_faces;
use zenith_pipeline::render::{
    render_pdf_pages, render_png_pages, render_scene_json, render_svg_pages,
};
use zenith_pipeline::{FsConfig, Host, MemFs, PolicyFlags, RenderOptions};

const DOC: &str = r##"zenith version=1 {
  project id="proj.fallback" name="Fallback"
  tokens format="zenith-token-v1" {}
  styles {}
  document id="doc.fallback" title="Fallback" {
    page id="page.fallback" w=(px)400 h=(px)400 {
      text id="t.zh" x=(px)10 y=(px)10 w=(px)380 h=(px)50 { span "你好" }
      text id="t.ko" x=(px)10 y=(px)70 w=(px)380 h=(px)50 { span "안녕" }
      text id="t.ja" x=(px)10 y=(px)130 w=(px)380 h=(px)50 { span "こんにちは" }
      text id="t.ar" x=(px)10 y=(px)190 w=(px)380 h=(px)50 { span "عربى" }
      text id="t.he" x=(px)10 y=(px)250 w=(px)380 h=(px)50 { span "עברית" }
      text id="t.emoji" x=(px)10 y=(px)310 w=(px)380 h=(px)40 { span "😀" }
      text id="t.ta" x=(px)10 y=(px)355 w=(px)380 h=(px)40 { span "தமிழ்" }
    }
  }
}
"##;

fn assert_no_missing_glyph(format: &str, diagnostics: &[Diagnostic]) {
    let missing: Vec<&Diagnostic> = diagnostics
        .iter()
        .filter(|d| d.code == "font.glyph_missing")
        .collect();
    assert!(missing.is_empty(), "{format}: {missing:?}");
}

#[test]
fn fallback_chain_covers_every_script_in_png_svg_and_pdf() {
    let fs = MemFs::new();
    let config = FsConfig::new(&fs, None);
    let host = Host::new(&fs, &config);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags);

    let png = render_png_pages(host, DOC, None, opts).expect("png renders");
    assert_no_missing_glyph("png", &png.diagnostics);
    let svg = render_svg_pages(host, DOC, None, opts).expect("svg renders");
    assert_no_missing_glyph("svg", &svg.diagnostics);
    let pdf = render_pdf_pages(host, DOC, None, opts).expect("pdf renders");
    assert_no_missing_glyph("pdf", &pdf.diagnostics);
}

#[test]
fn every_fallback_face_shapes_a_run() {
    let fs = MemFs::new();
    let config = FsConfig::new(&fs, None);
    let host = Host::new(&fs, &config);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags);

    // The optional packs add their scripts to the document when they are built in.
    let optional = [
        ("NotoSansDevanagari-Regular.ttf", "नमस्ते"),
        ("NotoSansBengali-Regular.ttf", "নমস্কার"),
        ("NotoSansThai-Regular.ttf", "สวัสดี"),
        ("NotoSansLao-Regular.ttf", "ສະບາຍດີ"),
        ("NotoSansMyanmar-Regular.ttf", "မင်္ဂလာပါ"),
        ("NotoSansKhmer-Regular.ttf", "សួស្តី"),
    ];
    let mut extra = String::new();
    for (i, (file, sample)) in optional.iter().enumerate() {
        if fallback_faces()
            .iter()
            .any(|f| f.file == *file && f.is_embedded())
        {
            extra.push_str(&format!(
                "      text id=\"t.opt{i}\" x=(px)200 y=(px){} w=(px)190 h=(px)50 {{ span \"{sample}\" }}\n",
                10 + i * 60
            ));
        }
    }
    let doc = DOC.replacen(
        "      text id=\"t.zh\"",
        &format!("{extra}      text id=\"t.zh\""),
        1,
    );
    let scene = render_scene_json(host, &doc, None, 1, opts).expect("scene");
    for face in fallback_faces()
        .iter()
        .filter(|f| f.weight == 400 && f.is_embedded())
    {
        assert!(
            scene.json.contains(face.id),
            "no run uses {} ({})",
            face.id,
            face.file
        );
    }
}

#[test]
fn bold_fallback_faces_shape_weight_700_runs() {
    let doc = r##"zenith version=1 {
  project id="proj.fallback.bold" name="Fallback Bold"
  tokens format="zenith-token-v1" {
    token id="w.bold" type="fontWeight" value=700
  }
  styles {}
  document id="doc.fallback.bold" title="Fallback Bold" {
    page id="page.bold" w=(px)400 h=(px)200 {
      text id="t.ar" x=(px)10 y=(px)10 w=(px)380 h=(px)45 font-weight=(token)"w.bold" { span "عربى" }
      text id="t.he" x=(px)10 y=(px)60 w=(px)380 h=(px)45 font-weight=(token)"w.bold" { span "עברית" }
      text id="t.ta" x=(px)10 y=(px)110 w=(px)380 h=(px)45 font-weight=(token)"w.bold" { span "தமிழ்" }
    }
  }
}
"##;
    let fs = MemFs::new();
    let config = FsConfig::new(&fs, None);
    let host = Host::new(&fs, &config);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags);

    let scene = render_scene_json(host, doc, None, 1, opts).expect("bold scene");
    for id in [
        "noto-sans-arabic-700-normal",
        "noto-sans-hebrew-700-normal",
        "noto-sans-tamil-700-normal",
    ] {
        assert!(scene.json.contains(id), "bold run did not select {id}");
    }
    assert!(
        !scene
            .diagnostics
            .iter()
            .any(|d| d.code == "font.weight_fallback"),
        "ar/he/ta bold should not emit weight_fallback: {:?}",
        scene.diagnostics
    );

    // Chinese bold falls back to Regular (400) -> MUST emit font.weight_fallback.
    let zh_doc = r##"zenith version=1 {
  project id="proj.zh.bold" name="ZH Bold"
  tokens format="zenith-token-v1" {
    token id="w.bold" type="fontWeight" value=700
  }
  styles {}
  document id="doc.zh.bold" title="ZH Bold" {
    page id="page.zh" w=(px)400 h=(px)100 {
      text id="t.zh" x=(px)10 y=(px)10 w=(px)380 h=(px)45 font-weight=(token)"w.bold" { span "中文" }
    }
  }
}
"##;
    let zh_scene = render_scene_json(host, zh_doc, None, 1, opts).expect("zh bold scene");
    assert!(
        zh_scene
            .diagnostics
            .iter()
            .any(|d| d.code == "font.weight_fallback"),
        "expected font.weight_fallback for bold CJK, got {:?}",
        zh_scene.diagnostics
    );
}
