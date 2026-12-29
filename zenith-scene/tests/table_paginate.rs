//! Integration tests for automatic multi-page `table` pagination (`paginate=#true`
//! and `repeat-header`).

mod common;

use common::parse;
use zenith_core::default_provider;
use zenith_scene::ir::SceneCommand;
use zenith_scene::{CompileResult, DocumentPrep, PageCompiler};

fn glyph_run_count(result: &CompileResult) -> usize {
    result
        .scene
        .commands
        .iter()
        .filter(|c| matches!(c, SceneCommand::DrawGlyphRun { .. }))
        .count()
}

fn glyph_runs_near_y(result: &CompileResult, y_min: f64, y_max: f64) -> Vec<Vec<u32>> {
    result
        .scene
        .commands
        .iter()
        .filter_map(|c| match c {
            SceneCommand::DrawGlyphRun { y, glyphs, .. } if *y >= y_min && *y <= y_max => {
                Some(glyphs.iter().map(|g| u32::from(g.glyph_id)).collect())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn paginate_fits_on_one_page_is_byte_identical() {
    let make_src = |paginate_attr: &str| {
        format!(
            r##"zenith version=1 {{
  project id="proj.fit" name="Fit"
  tokens format="zenith-token-v1" {{
    token id="color.ink" type="color" value="#000000"
  }}
  styles {{}}
  document id="doc.fit" title="Fit" {{
    page id="page.1" w=(px)400 h=(px)400 {{
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)200 header-rows=1 {paginate_attr} cell-padding=(px)0 gap=(px)0 {{
        column
        row {{ cell {{ text id="h" x=(px)0 y=(px)0 fill=(token)"color.ink" {{ span "HEAD" }} }} }}
        row {{ cell {{ text id="b1" x=(px)0 y=(px)0 fill=(token)"color.ink" {{ span "row-1" }} }} }}
        row {{ cell {{ text id="b2" x=(px)0 y=(px)0 fill=(token)"color.ink" {{ span "row-2" }} }} }}
      }}
    }}
  }}
}}"##
        )
    };

    let fonts = default_provider();
    let doc_plain = parse(&make_src(""));
    let prep_plain = DocumentPrep::new(&doc_plain, None, None);
    let comp_plain = PageCompiler::new(&prep_plain, &fonts);

    let doc_pag = parse(&make_src("paginate=#true"));
    let prep_pag = DocumentPrep::new(&doc_pag, None, None);
    let comp_pag = PageCompiler::new(&prep_pag, &fonts);

    assert_eq!(comp_pag.page_count(), 1);
    let json_plain = comp_plain
        .compile_page(0)
        .scene
        .to_json()
        .expect("serialize plain");
    let json_pag = comp_pag
        .compile_page(0)
        .scene
        .to_json()
        .expect("serialize paginated");
    assert_eq!(json_plain, json_pag);
}

#[test]
fn paginate_three_page_overflow_repeats_header_and_resolves_page_fields() {
    let src = r##"zenith version=1 {
  project id="proj.pg3" name="PG3"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#000000"
  }
  styles {}
  document id="doc.pg3" title="PG3" {
    page id="page.1" w=(px)400 h=(px)400 {
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)70 header-rows=1 paginate=#true cell-padding=(px)0 gap=(px)0 {
        column
        row { cell { text id="h" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "HEAD" } } }
        row { cell { text id="b1" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-1" } } }
        row { cell { text id="b2" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-2" } } }
        row { cell { text id="b3" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-3" } } }
        row { cell { text id="b4" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-4" } } }
        row { cell { text id="b5" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-5" } } }
        row { cell { text id="b6" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-6" } } }
      }
      field id="pn" type="page-number" x=(px)20 y=(px)350 w=(px)50 h=(px)30 fill=(token)"color.ink"
      field id="pc" type="page-count" x=(px)100 y=(px)350 w=(px)50 h=(px)30 fill=(token)"color.ink"
    }
  }
}"##;

    let doc = parse(src);
    let fonts = default_provider();
    let prep = DocumentPrep::new(&doc, None, None);
    let compiler = PageCompiler::new(&prep, &fonts);

    assert_eq!(compiler.page_count(), 3);

    let p1 = compiler.compile_page(0);
    let p2 = compiler.compile_page(1);
    let p3 = compiler.compile_page(2);

    // 6 body rows + 3 repeated headers + 2 fields per page (6) = 15 glyph runs.
    let total_runs = glyph_run_count(&p1) + glyph_run_count(&p2) + glyph_run_count(&p3);
    assert_eq!(total_runs, 15);

    // Verify page-number and page-count fields on each page:
    // Each page has 2 runs near y=350..385: [page_number, page_count].
    let f1 = glyph_runs_near_y(&p1, 345.0, 385.0);
    let f2 = glyph_runs_near_y(&p2, 345.0, 385.0);
    let f3 = glyph_runs_near_y(&p3, 345.0, 385.0);
    assert_eq!(f1.len(), 2);
    assert_eq!(f2.len(), 2);
    assert_eq!(f3.len(), 2);
    // page-count is identical ("3") on all 3 pages.
    assert_eq!(f1[1], f2[1]);
    assert_eq!(f2[1], f3[1]);
    // page-number on page 1, 2, 3 are all distinct, and page 3's page-number equals page-count ("3").
    assert_ne!(f1[0], f2[0]);
    assert_ne!(f2[0], f3[0]);
    assert_eq!(f3[0], f3[1]);
}

#[test]
fn paginate_repeat_header_false_omits_header_on_continuation_pages() {
    let src = r##"zenith version=1 {
  project id="proj.nrh" name="NRH"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#000000"
  }
  styles {}
  document id="doc.nrh" title="NRH" {
    page id="page.1" w=(px)400 h=(px)400 {
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)70 header-rows=1 paginate=#true repeat-header=#false cell-padding=(px)0 gap=(px)0 {
        column
        row { cell { text id="h" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "HEAD" } } }
        row { cell { text id="b1" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-1" } } }
        row { cell { text id="b2" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-2" } } }
        row { cell { text id="b3" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-3" } } }
        row { cell { text id="b4" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-4" } } }
        row { cell { text id="b5" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-5" } } }
        row { cell { text id="b6" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-6" } } }
      }
    }
  }
}"##;

    let doc = parse(src);
    let fonts = default_provider();
    let prep = DocumentPrep::new(&doc, None, None);
    let compiler = PageCompiler::new(&prep, &fonts);

    assert!(compiler.page_count() >= 2);
    let total_runs: usize = (0..compiler.page_count())
        .map(|i| glyph_run_count(&compiler.compile_page(i)))
        .sum();
    // 1 header (only on page 1) + 6 body rows = 7 glyph runs.
    assert_eq!(total_runs, 7);
}

#[test]
fn paginate_oversized_single_row_terminates_in_one_page() {
    let src = r##"zenith version=1 {
  project id="proj.ovr" name="OVR"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#000000"
  }
  styles {}
  document id="doc.ovr" title="OVR" {
    page id="page.1" w=(px)400 h=(px)400 {
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)10 header-rows=1 paginate=#true cell-padding=(px)0 gap=(px)0 {
        column
        row { cell { text id="h" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "HEAD" } } }
        row { cell { text id="b1" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "oversized-single-row" } } }
      }
    }
  }
}"##;

    let doc = parse(src);
    let fonts = default_provider();
    let prep = DocumentPrep::new(&doc, None, None);
    let compiler = PageCompiler::new(&prep, &fonts);

    assert_eq!(compiler.page_count(), 1);
    assert_eq!(glyph_run_count(&compiler.compile_page(0)), 2);
}

#[test]
fn paginated_outer_table_does_not_paginate_nested_table() {
    let src = r##"zenith version=1 {
  project id="proj.nested" name="Nested"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#000000"
  }
  styles {}
  document id="doc.nested" title="Nested" {
    page id="page.1" w=(px)400 h=(px)400 {
      table id="outer" x=(px)20 y=(px)20 w=(px)360 h=(px)80 header-rows=1 paginate=#true cell-padding=(px)0 gap=(px)0 {
        column
        row { cell { text id="oh" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "OUTER_HEAD" } } }
        row {
          cell {
            table id="inner" x=(px)0 y=(px)0 w=(px)340 h=(px)30 header-rows=1 paginate=#true cell-padding=(px)0 gap=(px)0 {
              column
              row { cell { text id="ih" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "IH" } } }
              row { cell { text id="ib1" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "in-1" } } }
              row { cell { text id="ib2" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "in-2" } } }
              row { cell { text id="ib3" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "in-3" } } }
              row { cell { text id="ib4" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "in-4" } } }
              row { cell { text id="ib5" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "in-5" } } }
            }
          }
        }
        row { cell { text id="ob2" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "out-2" } } }
        row { cell { text id="ob3" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "out-3" } } }
      }
    }
  }
}"##;

    let doc = parse(src);
    let fonts = default_provider();
    let prep = DocumentPrep::new(&doc, None, None);
    let compiler = PageCompiler::new(&prep, &fonts);

    assert_eq!(compiler.page_count(), 2);

    let outer = match &compiler.document().body.pages[0].children[0] {
        zenith_core::Node::Table(t) => t,
        other => panic!("expected outer table, got {other:?}"),
    };
    assert_eq!(outer.flows.as_deref(), Some("__paginate_page.1_outer"));

    let inner = match &outer.rows[1].cells[0].children[0] {
        zenith_core::Node::Table(t) => t,
        other => panic!("expected inner table, got {other:?}"),
    };
    assert_eq!(inner.flows, None);

    let _ = compiler.compile_page(0);
    let _ = compiler.compile_page(1);
}

#[test]
fn paginate_suffixes_pattern_motif_ids_on_continuation_pages() {
    let src = r##"zenith version=1 {
  project id="proj.patpag" name="PatPag"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#000000"
  }
  styles {}
  document id="doc.patpag" title="PatPag" {
    page id="page.1" w=(px)400 h=(px)400 {
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)70 header-rows=1 paginate=#true cell-padding=(px)0 gap=(px)0 {
        column
        row { cell { text id="h" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "HEAD" } } }
        row { cell { text id="b1" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-1" } } }
        row { cell { text id="b2" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-2" } } }
        row { cell { text id="b3" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-3" } } }
        row { cell { text id="b4" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-4" } } }
      }
      pattern id="pat" kind="grid" x=(px)20 y=(px)250 w=(px)100 h=(px)50 spacing=(px)50 {
        ellipse id="dot" x=(px)0 y=(px)0 w=(px)10 h=(px)10 fill=(token)"color.ink"
      }
    }
  }
}"##;

    let doc = parse(src);
    let fonts = default_provider();
    let prep = DocumentPrep::new(&doc, None, None);
    let compiler = PageCompiler::new(&prep, &fonts);

    assert_eq!(compiler.page_count(), 2);

    let p0_pat = match &compiler.document().body.pages[0].children[1] {
        zenith_core::Node::Pattern(p) => p,
        other => panic!("expected pattern on page 0, got {other:?}"),
    };
    assert_eq!(p0_pat.id, "pat");
    assert_eq!(p0_pat.motif.id(), Some("dot"));

    let p1_pat = match &compiler.document().body.pages[1].children[1] {
        zenith_core::Node::Pattern(p) => p,
        other => panic!("expected pattern on page 1, got {other:?}"),
    };
    assert_eq!(p1_pat.id, "pat_page_1");
    assert_eq!(p1_pat.motif.id(), Some("dot_page_1"));

    let _ = compiler.compile_page(0);
    let _ = compiler.compile_page(1);
}

#[test]
fn paginate_three_page_diagnostic_parity() {
    let src = r##"zenith version=1 {
  project id="proj.diag" name="Diag"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#000000"
  }
  styles {}
  document id="doc.diag" title="Diag" {
    page id="page.1" w=(px)400 h=(px)400 {
      table id="tbl" x=(px)20 y=(px)20 w=(px)160 h=(px)70 header-rows=1 paginate=#true cell-padding=(px)0 gap=(px)0 {
        column width=(px)160
        row { cell { text id="h" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "HEAD" } } }
        row { cell { text id="b1" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "missing 𐐷 glyph" } } }
        row { cell { text id="b2" x=(px)0 y=(px)0 font="NoSuchFontXYZ" fill=(token)"color.ink" { span "unknown font" } } }
        row { cell { text id="b3" x=(px)0 y=(px)0 fill=(token)"color.missing" { span "bad token" } } }
        row { cell { text id="b4" x=(px)0 y=(px)0 fill=(token)"color.ink" line-height=(px)6 { span "overflowing text line one two three four five" } } }
        row { cell { text id="b5" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-5" } } }
        row { cell { text id="b6" x=(px)0 y=(px)0 fill=(token)"color.ink" { span "row-6" } } }
      }
    }
  }
}"##;

    let doc = parse(src);
    let fonts = default_provider();
    let prep = DocumentPrep::new(&doc, None, None);
    let compiler = PageCompiler::new(&prep, &fonts);

    let page_count = compiler.page_count();
    assert!(page_count >= 3, "expected >= 3 pages, got {page_count}");

    let mut diags: Vec<String> = Vec::new();
    for d in compiler.document_diagnostics() {
        diags.push(d.code.clone());
    }
    for i in 0..page_count {
        let res = compiler.compile_page(i);
        for d in &res.diagnostics {
            diags.push(d.code.clone());
        }
    }
    eprintln!("DIAGS({page_count} pages): {diags:?}");
    assert!(
        diags.iter().any(|c| c == "font.glyph_missing"),
        "expected font.glyph_missing in {diags:?}"
    );
    assert_eq!(
        diags,
        vec![
            "font.glyph_missing",
            "table.flow_overflow",
            "font.glyph_missing",
            "table.flow_overflow",
            "contrast.indeterminate_backdrop",
            "contrast.indeterminate_backdrop",
            "contrast.indeterminate_backdrop",
            "contrast.indeterminate_backdrop",
            "contrast.indeterminate_backdrop",
            "contrast.indeterminate_backdrop",
            "scene.unresolved_token",
            "text.line_height_clips_glyphs",
        ]
    );
}

/// A warning found while the shared table layout is measured must reach the
/// document warnings and the first page once, and the page that draws the row
/// once. The shared layout is measured for a fixed-width table or one with
/// footer rows; the auto-width table without a footer takes the other path and
/// must report the same.
#[test]
fn paginate_reports_a_missing_glyph_once_per_place() {
    let cell = |id: &str, text: &str| {
        format!(
            "        row {{ cell {{ text id=\"{id}\" x=(px)0 y=(px)0 fill=(token)\"color.ink\" {{ span \"{text}\" }} }} }}\n"
        )
    };
    let fonts = default_provider();
    for (label, props, column, header, footer) in [
        ("fixed", "", "column width=(px)160", false, false),
        (
            "fixed, header",
            "header-rows=1",
            "column width=(px)160",
            true,
            false,
        ),
        (
            "fixed, header and footer",
            "header-rows=1 footer-rows=1",
            "column width=(px)160",
            true,
            true,
        ),
        ("auto", "", "column", false, false),
        (
            "auto, header and footer",
            "header-rows=1 footer-rows=1",
            "column",
            true,
            true,
        ),
    ] {
        let mut rows = String::new();
        if header {
            rows.push_str(&cell("head", "HEAD"));
        }
        for i in 0..12 {
            rows.push_str(&cell(&format!("b{i}"), &format!("row-{i}")));
        }
        // U+10437 is in no bundled font.
        rows.push_str(&cell("odd", "missing 𐐷 glyph"));
        if footer {
            rows.push_str(&cell("foot", "FOOT"));
        }
        let src = format!(
            r##"zenith version=1 {{
  project id="proj.once" name="Once"
  tokens format="zenith-token-v1" {{
    token id="color.ink" type="color" value="#000000"
  }}
  styles {{}}
  document id="doc.once" title="Once" {{
    page id="page.1" w=(px)400 h=(px)400 {{
      table id="tbl" x=(px)20 y=(px)20 w=(px)160 h=(px)100 {props} paginate=#true cell-padding=(px)0 gap=(px)0 {{
        {column}
{rows}      }}
    }}
  }}
}}"##
        );
        let doc = parse(&src);
        let prep = DocumentPrep::new(&doc, None, None);
        let compiler = PageCompiler::new(&prep, &fonts);
        let pages = compiler.page_count();
        assert!(pages >= 3, "{label}: expected >= 3 pages, got {pages}");

        let missing = |diags: &[zenith_core::Diagnostic]| {
            diags
                .iter()
                .filter(|d| d.code == "font.glyph_missing")
                .count()
        };
        assert_eq!(
            missing(&compiler.document_diagnostics()),
            1,
            "{label}: document warnings"
        );
        // The row is the last body row, so the last page draws it.
        let per_page: Vec<usize> = (0..pages)
            .map(|i| missing(&compiler.compile_page(i).diagnostics))
            .collect();
        let mut expected = vec![0; pages];
        expected[0] = 1;
        expected[pages - 1] = 1;
        assert_eq!(per_page, expected, "{label}: warnings per page");
    }
}
