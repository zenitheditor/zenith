//! Integration tests for repeating table groups and subtotals (`scope="group"`).

use zenith_core::{DataMode, KdlAdapter, KdlSource, validate};
use zenith_pipeline::Host;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::policy::PolicyFlags;
use zenith_pipeline::render::{
    CompiledPages, PageSelection, RenderOptions, compile_pages, render_pdf_pages,
};
use zenith_scene::{SceneCommand, document_fields};

fn compile_with_mode(src: &str, data_json: Option<&str>, mode: DataMode) -> CompiledPages {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data_ctx = data_json.map(|j| parse_data_context_json(j).expect("valid data json"));
    let opts = RenderOptions::new(&flags)
        .with_data(data_ctx.as_ref())
        .with_data_mode(mode);
    compile_pages(host, src, None, PageSelection::All, opts, false)
        .unwrap_or_else(|e| panic!("compile failed: {:?}", e.diagnostics))
}

fn compile_delivery(src: &str, data_json: &str) -> CompiledPages {
    compile_with_mode(src, Some(data_json), DataMode::Delivery)
}

fn compile_delivery_err(src: &str, data_json: &str) -> Vec<zenith_core::Diagnostic> {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let data_ctx = parse_data_context_json(data_json).expect("valid data json");
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data_ctx))
        .with_data_mode(DataMode::Delivery);
    render_pdf_pages(host, src, None, opts)
        .map(|_| ())
        .expect_err("expected the render to be refused")
        .diagnostics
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

fn format_doc(doc: &zenith_core::Document) -> String {
    String::from_utf8(KdlAdapter.format(doc).expect("format")).expect("utf8")
}

fn grouped_doc(table_h: u32, extra_table_props: &str, with_final_footer: bool) -> String {
    let footer_rows = if with_final_footer { 1 } else { 0 };
    let final_footer = if with_final_footer {
        r#"        row {
          cell { rect id="ft_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg"; text id="ft_l" font-size=(token)"type.body" fill=(token)"color.ink" { span "GRAND" } }
          cell { field id="ft_s" type="aggregate" target="lines.net" scope="running" x=(px)0 y=(px)0 w=(px)160 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" }
        }
"#
    } else {
        ""
    };
    format!(
        r##"zenith version=1 locale="en-MY" {{
  project id="grp.test" name="Group test"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
    token id="space.zero" type="dimension" value=(px)0
  }}
  styles {{}}
  document id="d" title="Groups" {{
    page id="p1" w=(px)400 h=(px)400 background=(token)"color.bg" {{
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px){table_h} gap=(token)"space.zero" cell-padding=(token)"space.zero" paginate=#true header-rows=1 footer-rows={footer_rows} {extra_table_props} {{
        aggregate id="net" op="sum" field="net_amount"
        column width=(px)180
        column width=(px)180
        row {{
          cell {{ rect id="h_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg"; text id="h_l" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "HDR" }} }}
          cell {{ text id="h_a" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "AMT" }} }}
        }}
        row group-header="items" {{
          cell colspan=2 {{ rect id="gh_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg"; text id="gh_l" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "DEPT" data-ref="item.dept" }} }}
        }}
        row repeat="items" group-by="dept" {{
          cell {{ rect id="r_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg"; text id="r_l" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "ITEM" data-ref="item.name" }} }}
          cell {{ text id="r_a" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "0" data-ref="item.net_amount" }} }}
        }}
        row group-footer="items" {{
          cell {{ rect id="gf_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg"; text id="gf_l" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "SUB" }} }}
          cell {{ field id="gf_s" type="aggregate" target="lines.net" scope="group" x=(px)0 y=(px)0 w=(px)160 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" }}
        }}
{final_footer}      }}
    }}
  }}
}}"##
    )
}

#[test]
fn groups_span_three_pages_with_repeated_headers_and_subtotals() {
    // Each row is 20px. table_h=120 => 6 rows per page (1 HDR + 5 body rows).
    let src = grouped_doc(120, "", true);
    let data = r#"{
      "items": [
        {"dept":"A","name":"R1","net_amount":"10.00"},
        {"dept":"A","name":"R2","net_amount":"20.00"},
        {"dept":"A","name":"R3","net_amount":"30.00"},
        {"dept":"B","name":"R4","net_amount":"40.00"},
        {"dept":"B","name":"R5","net_amount":"50.00"},
        {"dept":"C","name":"R6","net_amount":"60.00"},
        {"dept":"C","name":"R7","net_amount":"70.00"}
      ]
    }"#;
    let compiled = compile_delivery(&src, data);
    let texts = page_texts(&compiled);
    assert!(
        texts.len() >= 3,
        "expected at least 3 pages, got {}: {texts:?}",
        texts.len()
    );
    for (i, t) in texts.iter().enumerate() {
        assert!(t.contains("HDR"), "page {i} missing table header: {t}");
    }
    let joined = texts.join(" | ");
    assert!(
        joined.contains("60.00"),
        "missing group A subtotal: {joined}"
    );
    assert!(
        joined.contains("90.00"),
        "missing group B subtotal: {joined}"
    );
    assert!(
        joined.contains("130.00"),
        "missing group C subtotal: {joined}"
    );
    assert!(
        joined.contains("280.00"),
        "missing grand total (60+90+130=280): {joined}"
    );
}

#[test]
fn break_after_group_header_keeps_header_with_first_record() {
    // 1 HDR (20) + 2 records R1,R2 (40) + GF_A (20) = 80px.
    // table_h=100 => 5 rows total: 1 HDR + 4 body rows.
    // Put 3 rows in A (GH_A, R1, R2, GF_A = 4 rows), so B's GH_B would sit alone
    // at row 5 if split. It MUST move to page 2 with R3.
    let src = grouped_doc(100, "", false);
    let data = r#"{
      "items": [
        {"dept":"A","name":"R1","net_amount":"10.00"},
        {"dept":"A","name":"R2","net_amount":"20.00"},
        {"dept":"B","name":"R3","net_amount":"30.00"},
        {"dept":"B","name":"R4","net_amount":"40.00"}
      ]
    }"#;
    // Wait: GH_A + R1 + R2 + GF_A = 4 rows fits on page 1; GH_B + R3 = 2 rows overflows to page 2.
    let compiled = compile_delivery(&src, data);
    let texts = page_texts(&compiled);
    assert_eq!(texts.len(), 2, "expected 2 pages, got {texts:?}");
    assert!(texts[0].contains("R1") && texts[0].contains("R2") && texts[0].contains("30.00"));
    assert!(
        !texts[0].split(' ').any(|t| t == "B"),
        "group B header leaked onto page 1: {:?}",
        texts[0]
    );
    assert!(
        texts[1].split(' ').any(|t| t == "B") && texts[1].contains("R3") && texts[1].contains("R4")
    );
}

#[test]
fn break_before_group_footer_keeps_footer_with_last_record() {
    // table_h=100 => 1 HDR + 4 body rows.
    // Group A has 3 records: GH_A, R1, R2, R3, GF_A (5 body rows).
    // Only 4 body rows fit on page 1, so (R3, GF_A) MUST move together to page 2.
    let src = grouped_doc(100, "", false);
    let data = r#"{
      "items": [
        {"dept":"A","name":"R1","net_amount":"10.00"},
        {"dept":"A","name":"R2","net_amount":"20.00"},
        {"dept":"A","name":"R3","net_amount":"30.00"}
      ]
    }"#;
    let compiled = compile_delivery(&src, data);
    let texts = page_texts(&compiled);
    assert_eq!(texts.len(), 2, "expected 2 pages, got {texts:?}");
    assert!(texts[0].contains("R1") && texts[0].contains("R2"));
    assert!(
        !texts[0].contains("R3"),
        "R3 should move with group footer: {:?}",
        texts[0]
    );
    assert!(
        !texts[0].contains("SUB"),
        "SUB should stay on page 2: {:?}",
        texts[0]
    );
    assert!(texts[1].contains("R3") && texts[1].contains("SUB") && texts[1].contains("60.00"));
}

#[test]
fn one_record_group_and_single_group() {
    let src = grouped_doc(200, "", true);
    let single = r#"{"items":[{"dept":"Solo","name":"Only","net_amount":"12.34"}]}"#;
    let compiled = compile_delivery(&src, single);
    let texts = page_texts(&compiled);
    assert_eq!(texts.len(), 1);
    assert!(texts[0].contains("Solo"));
    assert!(texts[0].contains("Only"));
    assert!(texts[0].contains("12.34"));
    assert!(texts[0].contains("GRAND"));
}

#[test]
fn group_footer_with_final_footer_and_keep_with_total() {
    let src = grouped_doc(120, "keep-with-total=2", true);
    let data = r#"{
      "items": [
        {"dept":"A","name":"R1","net_amount":"10.00"},
        {"dept":"A","name":"R2","net_amount":"20.00"},
        {"dept":"A","name":"R3","net_amount":"30.00"},
        {"dept":"B","name":"R4","net_amount":"40.00"}
      ]
    }"#;
    let compiled = compile_delivery(&src, data);
    let texts = page_texts(&compiled);
    assert!(texts.len() >= 2, "expected >=2 pages, got {texts:?}");
    let last = texts.last().expect("last page");
    assert!(last.contains("GRAND") && last.contains("100.00"));
    assert!(last.contains("SUB") && last.contains("40.00"));
}

#[test]
fn two_aggregates_sum_and_max_per_group_with_money() {
    let src = r##"zenith version=1 locale="en-MY" {
  project id="grp.money" name="Money groups"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
    token id="space.zero" type="dimension" value=(px)0
  }
  styles {}
  document id="d" title="Money" {
    page id="p1" w=(px)400 h=(px)400 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)300 gap=(token)"space.zero" cell-padding=(token)"space.zero" header-rows=1 footer-rows=1 {
        aggregate id="net" op="sum" field="amt"
        aggregate id="peak" op="max" field="amt"
        column width=(px)120
        column width=(px)120
        column width=(px)120
        row {
          cell { text id="h0" font-size=(token)"type.body" fill=(token)"color.ink" { span "Dept" } }
          cell { text id="h1" font-size=(token)"type.body" fill=(token)"color.ink" { span "Sum" } }
          cell { text id="h2" font-size=(token)"type.body" fill=(token)"color.ink" { span "Max" } }
        }
        row repeat="items" group-by="dept" {
          cell { text id="d0" font-size=(token)"type.body" fill=(token)"color.ink" { span "X" data-ref="item.dept" } }
          cell { text id="d1" font-size=(token)"type.body" fill=(token)"color.ink" { span "0" data-ref="item.amt" } }
          cell { text id="d2" font-size=(token)"type.body" fill=(token)"color.ink" { span "-" } }
        }
        row group-footer="items" {
          cell { text id="gf0" font-size=(token)"type.body" fill=(token)"color.ink" { span "SUB" } }
          cell { field id="gf1" type="aggregate" target="lines.net" scope="group" x=(px)0 y=(px)0 w=(px)100 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" }
          cell { field id="gf2" type="aggregate" target="lines.peak" scope="group" x=(px)0 y=(px)0 w=(px)100 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" }
        }
        row {
          cell { text id="ft0" font-size=(token)"type.body" fill=(token)"color.ink" { span "TOTAL" } }
          cell { field id="ft1" type="aggregate" target="lines.net" scope="running" x=(px)0 y=(px)0 w=(px)100 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" }
          cell { field id="ft2" type="aggregate" target="lines.peak" scope="running" x=(px)0 y=(px)0 w=(px)100 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" }
        }
      }
    }
  }
}"##;
    let data = r#"{
      "items": [
        {"dept":"A","amt":{"amount_minor":1500,"currency":"MYR"}},
        {"dept":"A","amt":{"amount_minor":3500,"currency":"MYR"}},
        {"dept":"B","amt":{"amount_minor":2000,"currency":"MYR"}}
      ]
    }"#;
    let compiled = compile_delivery(src, data);
    let t = &page_texts(&compiled)[0];
    assert!(t.contains("50.00"), "group A sum should be 50.00: {t}");
    assert!(t.contains("35.00"), "group A max should be 35.00: {t}");
    assert!(t.contains("20.00"), "group B sum/max should be 20.00: {t}");
    assert!(t.contains("70.00"), "grand total should be 70.00: {t}");
}

#[test]
fn non_contiguous_group_warns_without_printing_value() {
    let src = grouped_doc(300, "", true);
    let data = r#"{
      "items": [
        {"dept":"SECRET_DEPT","name":"R1","net_amount":"10.00"},
        {"dept":"OTHER","name":"R2","net_amount":"20.00"},
        {"dept":"SECRET_DEPT","name":"R3","net_amount":"30.00"}
      ]
    }"#;
    let compiled = compile_delivery(&src, data);
    let w = compiled
        .diagnostics
        .iter()
        .find(|d| d.code == "table.group_not_contiguous")
        .expect("expected table.group_not_contiguous warning");
    assert!(
        w.message.contains("lines"),
        "should name table: {}",
        w.message
    );
    assert!(
        w.message.contains("0") && w.message.contains("2"),
        "should name record indices: {}",
        w.message
    );
    assert!(
        !w.message.contains("SECRET_DEPT"),
        "must not leak data value: {}",
        w.message
    );
}

#[test]
fn missing_and_null_group_by_delivery_vs_preview() {
    let src = grouped_doc(300, "", false);
    let missing = r#"{"items":[{"name":"R1","net_amount":"10.00"}]}"#;
    let diags_m = compile_delivery_err(&src, missing);
    assert!(
        diags_m
            .iter()
            .any(|d| d.code == "data.delivery_missing_field" && d.message.contains("row.group-by")),
        "expected delivery missing field for row.group-by, got {diags_m:?}"
    );

    let null_data = r#"{"items":[{"dept":null,"name":"R1","net_amount":"10.00"}]}"#;
    let diags_n = compile_delivery_err(&src, null_data);
    assert!(
        diags_n
            .iter()
            .any(|d| d.code == "data.delivery_null_value" && d.message.contains("row.group-by")),
        "expected delivery null value for row.group-by, got {diags_n:?}"
    );

    let preview = compile_with_mode(&src, Some(null_data), DataMode::Preview);
    assert!(
        preview
            .diagnostics
            .iter()
            .any(|d| d.message.contains("row.group-by"))
    );
}

#[test]
fn empty_list_produces_no_groups_or_group_rows() {
    let src = r##"zenith version=1 locale="en-MY" {
  project id="grp.empty" name="Empty"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
    token id="space.zero" type="dimension" value=(px)0
  }
  styles {}
  document id="d" title="Empty" {
    page id="p1" w=(px)400 h=(px)200 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)120 header-rows=1 {
        aggregate id="cnt" op="count"
        column width=(px)180
        column width=(px)180
        row {
          cell { text id="h0" font-size=(token)"type.body" fill=(token)"color.ink" { span "HDR" } }
          cell { text id="h1" font-size=(token)"type.body" fill=(token)"color.ink" { span "N" } }
        }
        row group-header="items" {
          cell colspan=2 { text id="gh0" font-size=(token)"type.body" fill=(token)"color.ink" { span "NO_HDR" data-ref="item.dept" } }
        }
        row repeat="items" group-by="dept" {
          cell { text id="r0" font-size=(token)"type.body" fill=(token)"color.ink" { span "NO_REC" data-ref="item.name" } }
          cell { text id="r1" font-size=(token)"type.body" fill=(token)"color.ink" { span "0" } }
        }
        row group-footer="items" {
          cell { text id="gf0" font-size=(token)"type.body" fill=(token)"color.ink" { span "NO_FTR" } }
          cell { field id="gf1" type="aggregate" target="lines.cnt" scope="group" x=(px)0 y=(px)0 w=(px)100 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" }
        }
      }
    }
  }
}"##;
    let compiled = compile_delivery(src, r#"{"items":[]}"#);
    let t = &page_texts(&compiled)[0];
    assert!(t.contains("HDR"));
    assert!(!t.contains("NO_HDR") && !t.contains("NO_REC") && !t.contains("NO_FTR"));
}

#[test]
fn validation_errors_for_invalid_groups() {
    let base = |rows: &str, extra: &str| {
        format!(
            r##"zenith version=1 {{
  project id="v" name="V"
  tokens format="zenith-token-v1" {{}}
  styles {{}}
  document id="d" title="D" {{
    page id="p1" w=(px)400 h=(px)300 {{
      table id="t1" x=(px)10 y=(px)10 w=(px)300 h=(px)200 {{
        aggregate id="a" op="count"
        column width=(px)150
        column width=(px)150
{rows}
      }}
{extra}
    }}
  }}
}}"##
        )
    };
    let cases = [
        (
            base(
                r#"        row group-by="dept" { cell { text id="x" { span "x" } }; cell { text id="y" { span "y" } } }"#,
                "",
            ),
            "table.group_invalid",
        ),
        (
            base(
                r#"        row group-header="items" { cell { text id="x" { span "x" } }; cell { text id="y" { span "y" } } }"#,
                "",
            ),
            "table.group_invalid",
        ),
        (
            base(
                r#"        row group-footer="items" { cell { text id="x" { span "x" } }; cell { text id="y" { span "y" } } }"#,
                "",
            ),
            "table.group_invalid",
        ),
        (
            base(
                r#"        row repeat="items" group-by="" { cell { text id="x" { span "x" } }; cell { text id="y" { span "y" } } }"#,
                "",
            ),
            "table.group_invalid",
        ),
        (
            base(
                r#"        row repeat="items" group-header="items" { cell { text id="x" { span "x" } }; cell { text id="y" { span "y" } } }"#,
                "",
            ),
            "table.group_invalid",
        ),
        (
            base(
                r#"        row group-header="items" { cell rowspan=2 { text id="x" { span "x" } }; cell { text id="y" { span "y" } } }
        row repeat="items" group-by="dept" { cell { text id="z" { span "z" } } }"#,
                "",
            ),
            "table.group_invalid",
        ),
        (
            base(
                r#"        row repeat="items" group-by="dept" { cell { text id="x" { span "x" } }; cell { text id="y" { span "y" } } }"#,
                r#"      field id="f" type="aggregate" target="t1.a" scope="group" x=(px)10 y=(px)220 w=(px)100 h=(px)20"#,
            ),
            "table.sum_invalid_value",
        ),
    ];
    for (src, expected_code) in cases {
        let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
        let rep = validate(&doc);
        assert!(
            rep.diagnostics.iter().any(|d| d.code == expected_code),
            "expected {expected_code}, got {:?}\nsrc:\n{src}",
            rep.diagnostics
        );
    }
}

#[test]
fn template_fields_and_format_round_trip() {
    let src = grouped_doc(200, "", true);
    let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
    let fields = document_fields(&doc);
    let items = fields
        .iter()
        .find(|f| f.path == "items")
        .expect("items list field");
    for name in ["dept", "name"] {
        assert!(
            items.item_fields.iter().any(|f| f.path == name),
            "expected {name} under items, got {items:?}"
        );
    }

    let snake = src
        .replace("group-header=", "group_header=")
        .replace("group-by=", "group_by=")
        .replace("group-footer=", "group_footer=");
    let parsed_snake = KdlAdapter.parse(snake.as_bytes()).expect("parse snake");
    let formatted = format_doc(&parsed_snake);
    assert!(formatted.contains("group-header=\"items\""));
    assert!(formatted.contains("group-by=\"dept\""));
    assert!(formatted.contains("group-footer=\"items\""));
    assert!(!formatted.contains("group_source"));
    assert!(!formatted.contains("repeat_source"));
    assert_eq!(
        format_doc(&KdlAdapter.parse(formatted.as_bytes()).expect("reparse")),
        formatted
    );
}

#[test]
fn five_thousand_rows_in_five_hundred_groups_paginates_linearly() {
    // table_h=280, HDR=20, every body row (GH, R, GF)=20, FTR=20.
    // Each group has 1 GH + 10 R + 1 GF = 12 body rows (240px).
    // Each page fits HDR (20) + 12 body rows (240) = 260 <= 280; the next group's
    // [GH, R0] (40px) would push used to 300 > 280, so each page holds exactly 1 group.
    // On page 500, HDR (20) + group 499 (240) + FTR (20) = 280 <= 280 => exactly 500 pages.
    let src = grouped_doc(280, "", true);
    let mut items = String::from("{\"items\":[");
    for i in 0..5_000 {
        if i > 0 {
            items.push(',');
        }
        let g = i / 10;
        items.push_str(&format!(
            "{{\"dept\":\"D{g:03}\",\"name\":\"R{i}\",\"net_amount\":\"1.00\"}}"
        ));
    }
    items.push_str("]}");
    let compiled = compile_delivery(&src, &items);
    let texts = page_texts(&compiled);
    assert_eq!(
        texts.len(),
        500,
        "expected exactly 500 pages (1 group per page)"
    );
    let last = texts.last().expect("last page");
    assert!(
        last.contains("10.00"),
        "last page missing group subtotal 10.00: {last}"
    );
    assert!(
        last.contains("5,000.00"),
        "last page missing grand total 5,000.00: {last}"
    );
}

#[test]
fn two_grouped_lists_in_one_table_keep_distinct_group_subtotals() {
    let src = r##"zenith version=1 locale="en-MY" {
  project id="grp.two" name="Two lists"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
    token id="space.zero" type="dimension" value=(px)0
  }
  styles {}
  document id="d" title="Two lists" {
    page id="p1" w=(px)400 h=(px)400 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)360 gap=(token)"space.zero" cell-padding=(token)"space.zero" header-rows=1 footer-rows=1 {
        aggregate id="net" op="sum" field="amt"
        column width=(px)180
        column width=(px)180
        row {
          cell { text id="h0" font-size=(token)"type.body" fill=(token)"color.ink" { span "Dept" } }
          cell { text id="h1" font-size=(token)"type.body" fill=(token)"color.ink" { span "Amt" } }
        }
        row repeat="a" group-by="dept" {
          cell { text id="a0" font-size=(token)"type.body" fill=(token)"color.ink" { span "X" data-ref="item.dept" } }
          cell { text id="a1" font-size=(token)"type.body" fill=(token)"color.ink" { span "0" data-ref="item.amt" } }
        }
        row group-footer="a" {
          cell { text id="af0" font-size=(token)"type.body" fill=(token)"color.ink" { span "SUB_A" } }
          cell { field id="af1" type="aggregate" target="lines.net" scope="group" x=(px)0 y=(px)0 w=(px)140 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" }
        }
        row repeat="b" group-by="dept" {
          cell { text id="b0" font-size=(token)"type.body" fill=(token)"color.ink" { span "Y" data-ref="item.dept" } }
          cell { text id="b1" font-size=(token)"type.body" fill=(token)"color.ink" { span "0" data-ref="item.amt" } }
        }
        row group-footer="b" {
          cell { text id="bf0" font-size=(token)"type.body" fill=(token)"color.ink" { span "SUB_B" } }
          cell { field id="bf1" type="aggregate" target="lines.net" scope="group" x=(px)0 y=(px)0 w=(px)140 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" }
        }
        row {
          cell { text id="ft0" font-size=(token)"type.body" fill=(token)"color.ink" { span "TOTAL" } }
          cell { field id="ft1" type="aggregate" target="lines.net" scope="running" x=(px)0 y=(px)0 w=(px)140 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" }
        }
      }
    }
  }
}"##;
    let data = r#"{
      "a": [
        {"dept":"A1","amt":"11.00"},
        {"dept":"A1","amt":"22.00"}
      ],
      "b": [
        {"dept":"B1","amt":"100.00"},
        {"dept":"B1","amt":"200.00"}
      ]
    }"#;
    let compiled = compile_delivery(src, data);
    let t = &page_texts(&compiled)[0];
    assert!(t.contains("33.00"), "list a subtotal should be 33.00: {t}");
    assert!(
        t.contains("300.00"),
        "list b subtotal should be 300.00: {t}"
    );
    assert!(
        !t.contains("333.00\n333.00"),
        "subtotals must not merge: {t}"
    );
    assert_eq!(
        t.matches("333.00").count(),
        1,
        "only the grand total should be 333.00: {t}"
    );
}

#[test]
fn ungrouped_rowspan_table_keeps_old_orphan_footer_guard() {
    // table_h=100 => 1 HDR (20) + 4 body rows (20 each) on page 1.
    // Body has 5 rows: R1(rs=2)+R2, R3, R4, R5, then FOOTER (20).
    // Page 1 gets R1..R4 (4 rows), page 2 gets R5 (1 row) + FOOTER (20).
    // Old guard checks prev_len (4) >= 3 && last_len (1) < 2 => moves 1 row (R4)
    // so page 1 has R1..R3 and page 2 has R4, R5, FOOTER.
    let src = r##"zenith version=1 {
  project id="grp.oldguard" name="Old guard"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
    token id="space.zero" type="dimension" value=(px)0
  }
  styles {}
  document id="d" title="Old guard" {
    page id="p1" w=(px)400 h=(px)300 background=(token)"color.bg" {
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)100 gap=(token)"space.zero" cell-padding=(token)"space.zero" paginate=#true header-rows=1 footer-rows=1 {
        column width=(px)180
        column width=(px)180
        row {
          cell { rect id="h_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg" }
          cell { text id="h_t" font-size=(token)"type.body" fill=(token)"color.ink" { span "HDR_M" } }
        }
        row {
          cell rowspan=2 { rect id="r1_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg" }
          cell { text id="r1_t" font-size=(token)"type.body" fill=(token)"color.ink" { span "ROW_1" } }
        }
        row {
          cell { text id="r2_t" font-size=(token)"type.body" fill=(token)"color.ink" { span "ROW_2" } }
        }
        row {
          cell { rect id="r3_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg" }
          cell { text id="r3_t" font-size=(token)"type.body" fill=(token)"color.ink" { span "ROW_3" } }
        }
        row {
          cell { rect id="r4_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg" }
          cell { text id="r4_t" font-size=(token)"type.body" fill=(token)"color.ink" { span "ROW_4" } }
        }
        row {
          cell { rect id="r5_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg" }
          cell { text id="r5_t" font-size=(token)"type.body" fill=(token)"color.ink" { span "ROW_5" } }
        }
        row {
          cell { rect id="f_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg" }
          cell { text id="f_t" font-size=(token)"type.body" fill=(token)"color.ink" { span "FTR_M" } }
        }
      }
    }
  }
}"##;
    let compiled = compile_delivery(src, "{}");
    let texts = page_texts(&compiled);
    assert_eq!(texts.len(), 2, "expected 2 pages, got {texts:?}");
    assert!(
        texts[0].contains("ROW_3") && !texts[0].contains("ROW_4"),
        "old guard should move ROW_4 to page 2: {texts:?}"
    );
    assert!(
        texts[1].contains("ROW_4") && texts[1].contains("ROW_5") && texts[1].contains("FTR_M"),
        "page 2 should hold ROW_4, ROW_5, FTR_M: {texts:?}"
    );
}

#[test]
fn group_orphan_guard_moves_when_it_fits_and_stops_when_it_overflows() {
    // table_h=170, gap=0, pad=0, HDR=20, GH=40, R=20 (no group-footer).
    // Page 1 (avail 170):
    //   HDR (20) + [GH_A (40), A1 (20)] = 80
    //   + [A2 (20)] = 100
    //   + [GH_B (40), B1 (20)] = 160 <= 170 (3 blocks on page 1)
    //   [B2 (20)] => 180 > 170 => starts page 2 with EXACTLY 1 body row (< 2).
    // Variant (a) footer_h=70:
    //   moving [GH_B, B1] (60) gives HDR (20) + GH_B (40) + B1 (20) + B2 (20) + FTR (70) = 170 <= 170
    //   => block IS moved to page 2.
    // Variant (b) footer_h=80:
    //   moving [GH_B, B1] (60) gives HDR (20) + GH_B (40) + B1 (20) + B2 (20) + FTR (80) = 180 > 170
    //   => block is NOT moved to page 2.
    let doc = |footer_h: u32| {
        format!(
            r##"zenith version=1 locale="en-MY" {{
  project id="grp.guard" name="Guard fit"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
    token id="space.zero" type="dimension" value=(px)0
  }}
  styles {{}}
  document id="d" title="Guard" {{
    page id="p1" w=(px)400 h=(px)300 background=(token)"color.bg" {{
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)170 gap=(token)"space.zero" cell-padding=(token)"space.zero" paginate=#true header-rows=1 footer-rows=1 {{
        column width=(px)180
        column width=(px)180
        row {{
          cell {{ rect id="h_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg"; text id="h_l" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "HDR" }} }}
          cell {{ text id="h_a" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "AMT" }} }}
        }}
        row group-header="items" {{
          cell colspan=2 {{ rect id="gh_r" x=(px)0 y=(px)0 w=(px)100 h=(px)40 fill=(token)"color.bg"; text id="gh_l" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "DEPT" data-ref="item.dept" }} }}
        }}
        row repeat="items" group-by="dept" {{
          cell {{ rect id="r_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg"; text id="r_l" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "ITEM" data-ref="item.name" }} }}
          cell {{ text id="r_a" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "0" data-ref="item.val" }} }}
        }}
        row {{
          cell colspan=2 {{ rect id="ft_r" x=(px)0 y=(px)0 w=(px)100 h=(px){footer_h} fill=(token)"color.bg"; text id="ft_l" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "GRAND" }} }}
        }}
      }}
    }}
  }}
}}"##
        )
    };
    let data = r#"{
      "items": [
        {"dept":"GRPA","name":"REC_A1","val":"1"},
        {"dept":"GRPA","name":"REC_A2","val":"2"},
        {"dept":"GRPB","name":"REC_B1","val":"3"},
        {"dept":"GRPB","name":"REC_B2","val":"4"}
      ]
    }"#;

    let fits = page_texts(&compile_delivery(&doc(70), data));
    assert_eq!(fits.len(), 2, "fits: expected 2 pages, got {fits:?}");
    assert!(
        fits[0].contains("REC_A1")
            && fits[0].contains("REC_A2")
            && !fits[0].contains("GRPB")
            && !fits[0].contains("REC_B1"),
        "fits: [GRPB, REC_B1] should move off page 1: {fits:?}"
    );
    assert!(
        fits[1].contains("GRPB")
            && fits[1].contains("REC_B1")
            && fits[1].contains("REC_B2")
            && fits[1].contains("GRAND"),
        "fits: page 2 should hold GRPB, REC_B1, REC_B2, GRAND: {fits:?}"
    );

    let overflows = page_texts(&compile_delivery(&doc(80), data));
    assert_eq!(
        overflows.len(),
        2,
        "overflows: expected 2 pages, got {overflows:?}"
    );
    assert!(
        overflows[0].contains("REC_A1")
            && overflows[0].contains("REC_A2")
            && overflows[0].contains("GRPB")
            && overflows[0].contains("REC_B1"),
        "overflows: [GRPB, REC_B1] must stay on page 1: {overflows:?}"
    );
    assert!(
        overflows[1].contains("REC_B2")
            && overflows[1].contains("GRAND")
            && !overflows[1].contains("GRPB")
            && !overflows[1].contains("REC_B1"),
        "overflows: page 2 should hold only REC_B2 and GRAND: {overflows:?}"
    );
}

#[test]
fn validation_rejects_group_rows_in_header_or_footer_range() {
    let in_header = r##"zenith version=1 {
  project id="v" name="V"
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" title="D" {
    page id="p1" w=(px)400 h=(px)300 {
      table id="t1" x=(px)10 y=(px)10 w=(px)300 h=(px)200 header-rows=1 {
        column width=(px)150
        column width=(px)150
        row group-header="items" { cell { text id="x" { span "x" } }; cell { text id="y" { span "y" } } }
        row repeat="items" group-by="dept" { cell { text id="z" { span "z" } }; cell { text id="w" { span "w" } } }
      }
    }
  }
}"##;
    let in_footer = r##"zenith version=1 {
  project id="v" name="V"
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" title="D" {
    page id="p1" w=(px)400 h=(px)300 {
      table id="t1" x=(px)10 y=(px)10 w=(px)300 h=(px)200 footer-rows=1 {
        column width=(px)150
        column width=(px)150
        row repeat="items" group-by="dept" { cell { text id="z" { span "z" } }; cell { text id="w" { span "w" } } }
        row group-footer="items" { cell { text id="x" { span "x" } }; cell { text id="y" { span "y" } } }
      }
    }
  }
}"##;
    for (label, src) in [("header", in_header), ("footer", in_footer)] {
        let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
        let rep = validate(&doc);
        assert!(
            rep.diagnostics
                .iter()
                .any(|d| d.code == "table.group_invalid"),
            "{label}: expected table.group_invalid, got {:?}",
            rep.diagnostics
        );
    }
}

#[test]
fn missing_aggregate_value_reports_once_not_repeated_per_group() {
    let src = grouped_doc(300, "", true);
    let data = r#"{
      "items": [
        {"dept":"A","name":"R1","net_amount":"bad"},
        {"dept":"B","name":"R2","net_amount":"20.00"}
      ]
    }"#;
    let diags = compile_delivery_err(&src, data);
    let agg_errs: Vec<_> = diags
        .iter()
        .filter(|d| d.code == "table.sum_invalid_value")
        .collect();
    // As without groups: the record, the failed total, and the field that shows
    // the total. The two groups add nothing.
    assert_eq!(
        agg_errs
            .iter()
            .filter(|d| d.message.contains("at row index 0"))
            .count(),
        1,
        "the bad record must be named once, got {agg_errs:?}"
    );
    assert_eq!(agg_errs.len(), 3, "groups repeat errors: {agg_errs:?}");
}
