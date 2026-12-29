//! Integration tests for `keep-with-total` on paginated and flowing tables.

use zenith_core::DataMode;
use zenith_pipeline::Host;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::policy::PolicyFlags;
use zenith_pipeline::render::{
    CompiledPages, PageSelection, RenderOptions, compile_pages, render_pdf_pages,
};
use zenith_scene::SceneCommand;

fn compile_delivery(src: &str, data_json: Option<&str>) -> CompiledPages {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data_ctx = data_json.map(|j| parse_data_context_json(j).expect("valid data json"));
    let opts = RenderOptions::new(&flags)
        .with_data(data_ctx.as_ref())
        .with_data_mode(DataMode::Delivery);
    compile_pages(host, src, None, PageSelection::All, opts, false)
        .unwrap_or_else(|e| panic!("compile failed: {:?}", e.diagnostics))
}

fn page_texts(compiled: &CompiledPages) -> Vec<String> {
    compiled
        .pages
        .iter()
        .map(|p| {
            p.scene
                .commands
                .iter()
                .filter_map(|c| match c {
                    SceneCommand::DrawGlyphRun { glyphs, .. } => {
                        Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

fn extract_rows(page_text: &str) -> Vec<&str> {
    page_text
        .split_whitespace()
        .filter(|tok| tok.starts_with("ROW_") || *tok == "FOOTER_MARK" || *tok == "HDR_MARK")
        .collect()
}

fn fixed_row_xml(id: &str, label: &str, h: u32, rowspan: Option<u32>) -> String {
    let rs = rowspan.map(|r| format!(" rowspan={r}")).unwrap_or_default();
    format!(
        r#"        row {{
          cell{rs} {{ rect id="{id}_r" x=(px)0 y=(px)0 w=(px)100 h=(px){h} fill=(token)"color.bg" }}
          cell {{ text id="{id}_t" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "{label}" }} }}
        }}
"#
    )
}

fn make_paginated_doc(
    body_count: usize,
    table_h: u32,
    header: bool,
    repeat_header: bool,
    footer_h: u32,
    footer_show: &str,
    keep_with_total: Option<u32>,
) -> String {
    let mut rows = String::new();
    if header {
        rows.push_str(&fixed_row_xml("hdr", "HDR_MARK", 20, None));
    }
    for i in 1..=body_count {
        rows.push_str(&fixed_row_xml(
            &format!("b{i}"),
            &format!("ROW_{i:02}"),
            20,
            None,
        ));
    }
    rows.push_str(&fixed_row_xml("ftr", "FOOTER_MARK", footer_h, None));

    let kwt = keep_with_total
        .map(|n| format!(" keep-with-total={n}"))
        .unwrap_or_default();
    let header_rows = if header { 1 } else { 0 };
    format!(
        r##"zenith version=1 {{
  project id="kwt.test" name="KWT test"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
    token id="space.zero" type="dimension" value=(px)0
  }}
  styles {{}}
  document id="d" title="KWT" {{
    page id="p1" w=(px)400 h=(px)400 background=(token)"color.bg" {{
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px){table_h} gap=(token)"space.zero" cell-padding=(token)"space.zero" paginate=#true repeat-header=#{repeat_header} header-rows={header_rows} footer-rows=1 footer-show="{footer_show}"{kwt} {{
        column width=(px)180
        column width=(px)180
{rows}      }}
    }}
  }}
}}"##
    )
}

#[test]
fn footer_alone_exact_one_more_one_less_n3() {
    // Table height 100px, gap=0, pad=0, row=20px, header=20px, footer=20px.
    // Page 1 fits header (20) + 4 body rows (80) = 100px.
    //
    // Case A: 4 body rows + footer (20). Footer alone lands on page 2.
    // keep-with-total=3 moves 3 rows (ROW_02..ROW_04) to page 2, keeping ROW_01 on page 1.
    // Page 2: header (20) + 3 body (60) + footer (20) = 100px (exact fill!).
    let doc_exact = make_paginated_doc(4, 100, true, true, 20, "last", Some(3));
    let compiled = compile_delivery(&doc_exact, None);
    assert_eq!(compiled.pages.len(), 2);
    let texts = page_texts(&compiled);
    assert_eq!(extract_rows(&texts[0]), vec!["HDR_MARK", "ROW_01"]);
    assert_eq!(
        extract_rows(&texts[1]),
        vec!["HDR_MARK", "ROW_02", "ROW_03", "ROW_04", "FOOTER_MARK"]
    );
    assert!(
        !compiled
            .diagnostics
            .iter()
            .any(|d| d.code == "table.keep_with_total_unmet"),
        "exact fill should not emit unmet advisory: {:?}",
        compiled.diagnostics
    );

    // Case B: 5 body rows + footer (20).
    // Greedy: page 1 has ROW_01..04, page 2 has ROW_05 + footer.
    // keep-with-total=3 pulls ROW_03, ROW_04 -> page 2 has ROW_03..05 + footer (exact fill!).
    let doc_one_more = make_paginated_doc(5, 100, true, true, 20, "last", Some(3));
    let compiled = compile_delivery(&doc_one_more, None);
    assert_eq!(compiled.pages.len(), 2);
    let texts = page_texts(&compiled);
    assert_eq!(
        extract_rows(&texts[0]),
        vec!["HDR_MARK", "ROW_01", "ROW_02"]
    );
    assert_eq!(
        extract_rows(&texts[1]),
        vec!["HDR_MARK", "ROW_03", "ROW_04", "ROW_05", "FOOTER_MARK"]
    );
    assert!(
        !compiled
            .diagnostics
            .iter()
            .any(|d| d.code == "table.keep_with_total_unmet")
    );

    // Case C: 7 body rows + footer (20).
    // Greedy: page 1 has ROW_01..04, page 2 has ROW_05..07 + footer (already 3 body rows!).
    let doc_already_three = make_paginated_doc(7, 100, true, true, 20, "last", Some(3));
    let compiled = compile_delivery(&doc_already_three, None);
    assert_eq!(compiled.pages.len(), 2);
    let texts = page_texts(&compiled);
    assert_eq!(
        extract_rows(&texts[0]),
        vec!["HDR_MARK", "ROW_01", "ROW_02", "ROW_03", "ROW_04"]
    );
    assert_eq!(
        extract_rows(&texts[1]),
        vec!["HDR_MARK", "ROW_05", "ROW_06", "ROW_07", "FOOTER_MARK"]
    );
    assert!(
        !compiled
            .diagnostics
            .iter()
            .any(|d| d.code == "table.keep_with_total_unmet")
    );

    // Case D: 6 body rows + footer (20).
    // Greedy: page 1 has ROW_01..04, page 2 has ROW_05..06 + footer (one row less than 3).
    // keep-with-total=3 pulls ROW_04 -> page 2 has ROW_04..06 + footer.
    let doc_one_less = make_paginated_doc(6, 100, true, true, 20, "last", Some(3));
    let compiled = compile_delivery(&doc_one_less, None);
    assert_eq!(compiled.pages.len(), 2);
    let texts = page_texts(&compiled);
    assert_eq!(
        extract_rows(&texts[0]),
        vec!["HDR_MARK", "ROW_01", "ROW_02", "ROW_03"]
    );
    assert_eq!(
        extract_rows(&texts[1]),
        vec!["HDR_MARK", "ROW_04", "ROW_05", "ROW_06", "FOOTER_MARK"]
    );
    assert!(
        !compiled
            .diagnostics
            .iter()
            .any(|d| d.code == "table.keep_with_total_unmet")
    );
}

#[test]
fn tall_footer_moves_as_many_as_fit_and_advises() {
    // Table height 100px, header 20px (repeat), body 20px each, footer 40px.
    // Page 2 remaining space for body: 100 - 20 (hdr) - 40 (ftr) = 40px => at most 2 body rows fit.
    // keep-with-total=3 must move 2 rows (not 3) and emit ONE advisory.
    let src = make_paginated_doc(4, 100, true, true, 40, "last", Some(3));
    let compiled = compile_delivery(&src, None);
    assert_eq!(compiled.pages.len(), 2);
    let texts = page_texts(&compiled);
    assert_eq!(
        extract_rows(&texts[0]),
        vec!["HDR_MARK", "ROW_01", "ROW_02"]
    );
    assert_eq!(
        extract_rows(&texts[1]),
        vec!["HDR_MARK", "ROW_03", "ROW_04", "FOOTER_MARK"]
    );
    let unmet: Vec<_> = compiled
        .diagnostics
        .iter()
        .filter(|d| d.code == "table.keep_with_total_unmet")
        .collect();
    assert_eq!(unmet.len(), 1, "expected 1 unmet advisory, got {:?}", unmet);
    assert!(unmet[0].message.contains("tbl"));
    assert!(unmet[0].message.contains("3"));
    assert!(unmet[0].message.contains("2"));
}

#[test]
fn footer_taller_than_page_warns_without_panic() {
    // Footer 140px > table height 100px.
    let src = make_paginated_doc(4, 100, true, true, 140, "last", Some(3));
    let compiled = compile_delivery(&src, None);
    assert!(compiled.pages.len() >= 2);
    assert!(
        compiled
            .diagnostics
            .iter()
            .any(|d| d.code == "table.footer_exceeds_page"),
        "expected table.footer_exceeds_page; got {:?}",
        compiled.diagnostics
    );
    assert!(
        compiled
            .diagnostics
            .iter()
            .any(|d| d.code == "table.keep_with_total_unmet"),
        "expected table.keep_with_total_unmet; got {:?}",
        compiled.diagnostics
    );
    // Page 1 must retain all 4 body rows; page 2 has only header + footer.
    let texts = page_texts(&compiled);
    assert_eq!(
        extract_rows(&texts[0]),
        vec!["HDR_MARK", "ROW_01", "ROW_02", "ROW_03", "ROW_04"]
    );
    assert_eq!(extract_rows(&texts[1]), vec!["HDR_MARK", "FOOTER_MARK"]);
}

#[test]
fn rowspan_group_moves_whole_across_boundary() {
    // header 0px, table 100px => 5 body rows on page 1 (footer alone on page 2).
    // Body rows: ROW_01 (20), ROW_02 (20, rowspan=2 covering ROW_03), ROW_03 (20), ROW_04 (20), ROW_05 (20).
    // Moving [ROW_05] gives 1, [ROW_04] gives 2, then next group is [ROW_02, ROW_03] (size 2).
    // Moving it leaves ROW_01 on page 1, and page 2 gets ROW_02..05 (4 rows = 80px) + footer (20px) = 100px.
    let mut rows = String::new();
    rows.push_str(&fixed_row_xml("b1", "ROW_01", 20, None));
    rows.push_str(&fixed_row_xml("b2", "ROW_02", 40, Some(2)));
    rows.push_str(
        r#"        row {
          cell { text id="b3_t" font-size=(token)"type.body" fill=(token)"color.ink" { span "ROW_03" } }
        }
"#,
    );
    rows.push_str(&fixed_row_xml("b4", "ROW_04", 20, None));
    rows.push_str(&fixed_row_xml("b5", "ROW_05", 20, None));
    rows.push_str(&fixed_row_xml("ftr", "FOOTER_MARK", 20, None));

    let src = format!(
        r##"zenith version=1 {{
  project id="kwt.rs" name="KWT rowspan"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
    token id="space.zero" type="dimension" value=(px)0
  }}
  styles {{}}
  document id="d" title="KWT rowspan" {{
    page id="p1" w=(px)400 h=(px)400 background=(token)"color.bg" {{
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)100 gap=(token)"space.zero" cell-padding=(token)"space.zero" paginate=#true header-rows=0 footer-rows=1 footer-show="last" keep-with-total=3 {{
        column width=(px)180
        column width=(px)180
{rows}      }}
    }}
  }}
}}"##
    );
    let compiled = compile_delivery(&src, None);
    assert_eq!(compiled.pages.len(), 2);
    let texts = page_texts(&compiled);
    assert_eq!(extract_rows(&texts[0]), vec!["ROW_01"]);
    assert_eq!(
        extract_rows(&texts[1]),
        vec!["ROW_02", "ROW_03", "ROW_04", "ROW_05", "FOOTER_MARK"]
    );
    assert!(
        !compiled
            .diagnostics
            .iter()
            .any(|d| d.code == "table.keep_with_total_unmet")
    );
}

#[test]
fn footer_show_every_and_repeat_header_false() {
    // footer-show="every", table_h=100, header=20 (repeat=true), footer=20.
    // Page 1 avail for body = 100 - 20 (hdr) - 20 (ftr) = 60px (3 rows).
    // 4 body rows => page 1 has ROW_01..03 + footer, page 2 has ROW_04 + footer.
    // keep-with-total=3 pulls ROW_02, ROW_03 -> page 1 has ROW_01 + footer, page 2 has ROW_02..04 + footer.
    let src_every = make_paginated_doc(4, 100, true, true, 20, "every", Some(3));
    let compiled = compile_delivery(&src_every, None);
    assert_eq!(compiled.pages.len(), 2);
    let texts = page_texts(&compiled);
    assert_eq!(
        extract_rows(&texts[0]),
        vec!["HDR_MARK", "ROW_01", "FOOTER_MARK"]
    );
    assert_eq!(
        extract_rows(&texts[1]),
        vec!["HDR_MARK", "ROW_02", "ROW_03", "ROW_04", "FOOTER_MARK"]
    );

    // repeat-header=#false, table_h=100, header=20, footer=20.
    // Page 1 fits header (20) + 4 body (80) = 100px.
    // Page 2 has NO header, so 4 body (80) + footer (20) = 100px fits easily!
    // With 5 body rows: page 1 has HDR + ROW_01..04, page 2 has ROW_05 + footer.
    // keep-with-total=3 pulls ROW_03, ROW_04 -> page 2 has ROW_03..05 + footer.
    let src_no_hdr = make_paginated_doc(5, 100, true, false, 20, "last", Some(3));
    let compiled = compile_delivery(&src_no_hdr, None);
    assert_eq!(compiled.pages.len(), 2);
    let texts = page_texts(&compiled);
    assert_eq!(
        extract_rows(&texts[0]),
        vec!["HDR_MARK", "ROW_01", "ROW_02"]
    );
    assert_eq!(
        extract_rows(&texts[1]),
        vec!["ROW_03", "ROW_04", "ROW_05", "FOOTER_MARK"]
    );
}

#[test]
fn author_flows_with_smaller_last_box_and_non_uniform_width() {
    // Member 1: h=100, w=360. Member 2: h=60, w=320 (non-uniform width triggers fallback!).
    // 5 body rows (20px each) + footer (20px).
    // Greedy: page 1 fits 5 body rows (100px), page 2 gets 0 body rows + footer (20px).
    // Page 2 height 60px fits at most 2 body rows (40px) + footer (20px) = 60px.
    // keep-with-total=3 moves ROW_04, ROW_05 to page 2 and emits unmet advisory (kept 2 of 3).
    let mut rows = String::new();
    for i in 1..=5 {
        rows.push_str(&fixed_row_xml(
            &format!("b{i}"),
            &format!("ROW_{i:02}"),
            20,
            None,
        ));
    }
    rows.push_str(&fixed_row_xml("ftr", "FOOTER_MARK", 20, None));

    let src = format!(
        r##"zenith version=1 {{
  project id="kwt.flow" name="KWT flow"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
    token id="space.zero" type="dimension" value=(px)0
  }}
  styles {{}}
  document id="d" title="KWT flow" {{
    page id="p1" w=(px)400 h=(px)400 background=(token)"color.bg" {{
      table id="t1" flows="f1" x=(px)20 y=(px)20 w=(px)360 h=(px)100 gap=(token)"space.zero" cell-padding=(token)"space.zero" header-rows=0 footer-rows=1 footer-show="last" keep-with-total=3 {{
        column width=(px)180
        column width=(px)180
{rows}      }}
    }}
    page id="p2" w=(px)400 h=(px)400 background=(token)"color.bg" {{
      table id="t2" flows="f1" x=(px)20 y=(px)20 w=(px)320 h=(px)60 gap=(token)"space.zero" cell-padding=(token)"space.zero" {{}}
    }}
  }}
}}"##
    );
    let compiled = compile_delivery(&src, None);
    assert_eq!(compiled.pages.len(), 2);
    let texts = page_texts(&compiled);
    assert_eq!(extract_rows(&texts[0]), vec!["ROW_01", "ROW_02", "ROW_03"]);
    assert_eq!(
        extract_rows(&texts[1]),
        vec!["ROW_04", "ROW_05", "FOOTER_MARK"]
    );
    let unmet: Vec<_> = compiled
        .diagnostics
        .iter()
        .filter(|d| d.code == "table.keep_with_total_unmet")
        .collect();
    assert_eq!(unmet.len(), 1, "expected 1 unmet advisory, got {:?}", unmet);
    assert!(unmet[0].message.contains("2"));
}

#[test]
fn aggregates_follow_moved_rows() {
    // 5 items with amounts 100, 200, 300, 400, 500 (minor units, MYR).
    // Fixed rows (20px) + header (20px) + footer (20px), table_h=100px.
    // Greedy: page 1 has items 1..4 (sum 1000 = RM 10.00), page 2 has item 5 (500 = RM 5.00).
    // keep-with-total=3 moves items 3 and 4 to page 2:
    //   Page 1: items 1..2 => page = RM 3.00, running = RM 3.00, brought-forward = RM 0.00
    //   Page 2: items 3..5 => page = RM 12.00, running = RM 15.00, brought-forward = RM 3.00
    let data = r#"{
        "items": [
            {"name": "ROW_01", "amt": {"amount_minor": "100", "currency": "MYR"}},
            {"name": "ROW_02", "amt": {"amount_minor": "200", "currency": "MYR"}},
            {"name": "ROW_03", "amt": {"amount_minor": "300", "currency": "MYR"}},
            {"name": "ROW_04", "amt": {"amount_minor": "400", "currency": "MYR"}},
            {"name": "ROW_05", "amt": {"amount_minor": "500", "currency": "MYR"}}
        ]
    }"#;
    let src = r##"zenith version=1 locale="en-MY" numbers="auto" {
  project id="kwt.agg" name="KWT agg"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
    token id="space.zero" type="dimension" value=(px)0
  }
  styles {}
  document id="d" title="KWT agg" {
    page id="p1" w=(px)400 h=(px)300 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)100 gap=(token)"space.zero" cell-padding=(token)"space.zero" paginate=#true repeat-header=#true header-rows=1 footer-rows=1 footer-show="last" keep-with-total=3 {
        aggregate id="net" op="sum" field="amt"
        column width=(px)180
        column width=(px)180
        row {
          cell { rect id="hr" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg" }
          cell { text id="ht" font-size=(token)"type.body" fill=(token)"color.ink" { span "HDR_MARK" } }
        }
        row repeat="items" {
          cell { rect id="rr" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg" }
          cell { text id="rt" font-size=(token)"type.body" fill=(token)"color.ink" { span "Item" data-ref="item.name" } }
        }
        row {
          cell { rect id="fr" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg" }
          cell { text id="ft" font-size=(token)"type.body" fill=(token)"color.ink" { span "FOOTER_MARK" } }
        }
      }
      field id="bf" type="aggregate" target="lines.net" scope="brought-forward" x=(px)20 y=(px)160 w=(px)110 h=(px)18 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="pg" type="aggregate" target="lines.net" scope="page" x=(px)140 y=(px)160 w=(px)110 h=(px)18 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="rn" type="aggregate" target="lines.net" scope="running" x=(px)260 y=(px)160 w=(px)110 h=(px)18 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
}"##;
    let compiled = compile_delivery(src, Some(data));
    assert_eq!(compiled.pages.len(), 2);
    let texts = page_texts(&compiled);
    assert_eq!(
        extract_rows(&texts[0]),
        vec!["HDR_MARK", "ROW_01", "ROW_02"]
    );
    assert_eq!(
        extract_rows(&texts[1]),
        vec!["HDR_MARK", "ROW_03", "ROW_04", "ROW_05", "FOOTER_MARK"]
    );
    // Page 1 running is RM 3.00; Page 2 brought-forward is RM 3.00, page is RM 12.00, running is RM 15.00.
    assert!(
        texts[0].contains("3.00"),
        "page 1 should show 3.00: {}",
        texts[0]
    );
    assert!(
        texts[1].contains("3.00") && texts[1].contains("12.00") && texts[1].contains("15.00"),
        "page 2 should show bf=3.00, page=12.00, running=15.00: {}",
        texts[1]
    );
}

#[test]
fn single_page_and_fewer_than_n_rows() {
    // Single page with 2 body rows + keep-with-total=3: nothing to do, no advisory.
    let single = make_paginated_doc(2, 100, true, true, 20, "last", Some(3));
    let compiled = compile_delivery(&single, None);
    assert_eq!(compiled.pages.len(), 1);
    assert!(
        !compiled
            .diagnostics
            .iter()
            .any(|d| d.code == "table.keep_with_total_unmet")
    );

    // Multi-page with only 2 total body rows (page 1 has 1, page 2 has 1) and keep-with-total=3:
    // cannot move because page 1 must keep >= 1 row; emits unmet advisory.
    let few = make_paginated_doc(2, 60, true, true, 20, "last", Some(3));
    let compiled = compile_delivery(&few, None);
    assert_eq!(compiled.pages.len(), 2);
    let unmet: Vec<_> = compiled
        .diagnostics
        .iter()
        .filter(|d| d.code == "table.keep_with_total_unmet")
        .collect();
    assert_eq!(unmet.len(), 1, "expected 1 unmet advisory, got {:?}", unmet);
}

#[test]
fn absent_keep_with_total_uses_default_orphan_guard() {
    // 5 body rows, table_h=100, header=20, footer=20.
    // Old guard only pulls 1 row (to reach 2 on last page when prev has >= 3).
    // Byte-identical output against prior commits is covered by render_hashes / starter_hashes.
    let src = make_paginated_doc(5, 100, true, true, 20, "last", None);
    let compiled = compile_delivery(&src, None);
    assert_eq!(compiled.pages.len(), 2);
    let texts = page_texts(&compiled);
    assert_eq!(
        extract_rows(&texts[0]),
        vec!["HDR_MARK", "ROW_01", "ROW_02", "ROW_03"]
    );
    assert_eq!(
        extract_rows(&texts[1]),
        vec!["HDR_MARK", "ROW_04", "ROW_05", "FOOTER_MARK"]
    );

    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let pdf1 = render_pdf_pages(host, &src, None, RenderOptions::new(&flags))
        .expect("pdf1")
        .pdf;
    let pdf2 = render_pdf_pages(host, &src, None, RenderOptions::new(&flags))
        .expect("pdf2")
        .pdf;
    assert_eq!(pdf1, pdf2);
}
