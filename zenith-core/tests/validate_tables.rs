//! Integration tests: tables validation.
//!
//! Test bodies moved verbatim from the former in-`src` `validate/check/tests/`
//! concern files; only import paths changed (`crate::`/`super::common` ->
//! `zenith_core::`/`common`).

use std::collections::BTreeMap;
use zenith_core::KdlSource;

#[path = "common/codes.rs"]
mod codes;
#[path = "common/has_code.rs"]
mod has_code;
#[path = "common/minimal_page.rs"]
mod minimal_page;
#[path = "common/minimal_text.rs"]
mod minimal_text;
#[path = "common/px.rs"]
mod px;
#[path = "common/pxv_doc_with.rs"]
mod pxv_doc_with;

use codes::codes;
use has_code::has_code;
use minimal_page::minimal_page;
use minimal_text::minimal_text;
use px::px;
use pxv_doc_with::{doc_with, pxv};
use zenith_core::{Node, TableCell, TableColumn, TableNode, TableRow, validate};

// ── Table validation ──────────────────────────────────────────────────

/// Build a table cell holding a single text child.
fn cell_with_text(id: &str, colspan: u32) -> TableCell {
    TableCell {
        colspan,
        rowspan: 1,
        children: vec![minimal_text(id, None)],
        fill: None,
        border: None,
        border_width: None,
        h_align: None,
        v_align: None,
        source_span: None,
        unknown_props: BTreeMap::new(),
    }
}

/// Build a 2-column / 2-row table with full geometry and the given overrides.
fn table_node(
    id: &str,
    geometry: bool,
    h_align: Option<String>,
    rows: Vec<TableRow>,
    columns: Vec<TableColumn>,
) -> Node {
    Node::Table(Box::new(TableNode {
        id: id.to_owned(),
        name: None,
        role: None,
        x: if geometry { Some(pxv(40.0)) } else { None },
        y: if geometry { Some(pxv(40.0)) } else { None },
        w: if geometry { Some(pxv(400.0)) } else { None },
        h: if geometry { Some(pxv(200.0)) } else { None },
        layout_item: Default::default(),
        columns,
        rows,
        header_rows: None,
        flows: None,
        paginate: None,
        repeat_header: None,
        footer_rows: None,
        footer_show: None,
        keep_with_total: None,
        aggregates: Vec::new(),
        verifies: Vec::new(),
        gap: None,
        cell_padding: None,
        border_collapse: None,
        fill: None,
        border: None,
        border_width: None,
        header_fill: None,
        zebra_fill: None,
        header_style: None,
        border_style: None,
        radius: None,
        h_align,
        v_align: None,
        style: None,
        opacity: None,
        visible: None,
        locked: None,
        rotate: None,
        anchor: None,
        anchor_zone: None,
        anchor_sibling: None,
        anchor_edge: None,
        anchor_gap: None,
        anchor_parent: None,
        source_span: None,
        unknown_props: BTreeMap::new(),
    }))
}

fn two_cols() -> Vec<TableColumn> {
    vec![
        TableColumn {
            width: Some(px(160.0)),
            source_span: None,
            unknown_props: BTreeMap::new(),
        },
        TableColumn {
            width: None,
            source_span: None,
            unknown_props: BTreeMap::new(),
        },
    ]
}

#[test]
fn table_missing_geometry_errors() {
    let rows = vec![TableRow {
        repeat: None,
        repeat_source: None,
        group_by: None,
        group_header: None,
        group_footer: None,
        group_source: None,
        cells: vec![cell_with_text("t.c1", 1), cell_with_text("t.c2", 1)],
        source_span: None,
        unknown_props: BTreeMap::new(),
    }];
    let table = table_node("t.geom", false, None, rows, two_cols());
    let doc = doc_with(vec![], vec![minimal_page("p1", vec![table])]);
    let report = validate(&doc);
    assert!(
        has_code(&report, "node.missing_geometry"),
        "table without x/y/w/h must error node.missing_geometry; got {:?}",
        codes(&report)
    );
}

#[test]
fn table_colspan_overflow_errors() {
    // Single column, but a cell declares colspan=2 → overflow.
    let rows = vec![TableRow {
        repeat: None,
        repeat_source: None,
        group_by: None,
        group_header: None,
        group_footer: None,
        group_source: None,
        cells: vec![cell_with_text("t.c1", 2)],
        source_span: None,
        unknown_props: BTreeMap::new(),
    }];
    let columns = vec![TableColumn {
        width: Some(px(160.0)),
        source_span: None,
        unknown_props: BTreeMap::new(),
    }];
    let table = table_node("t.overflow", true, None, rows, columns);
    let doc = doc_with(vec![], vec![minimal_page("p1", vec![table])]);
    let report = validate(&doc);
    assert!(
        has_code(&report, "table.cell_overflow"),
        "colspan exceeding column count must error table.cell_overflow; got {:?}",
        codes(&report)
    );
}

#[test]
fn table_bad_h_align_warns() {
    let rows = vec![TableRow {
        repeat: None,
        repeat_source: None,
        group_by: None,
        group_header: None,
        group_footer: None,
        group_source: None,
        cells: vec![cell_with_text("t.c1", 1), cell_with_text("t.c2", 1)],
        source_span: None,
        unknown_props: BTreeMap::new(),
    }];
    let table = table_node(
        "t.align",
        true,
        Some("middle".to_owned()), // invalid for h-align
        rows,
        two_cols(),
    );
    let doc = doc_with(vec![], vec![minimal_page("p1", vec![table])]);
    let report = validate(&doc);
    assert!(
        has_code(&report, "table.invalid_h_align"),
        "bad h-align must warn table.invalid_h_align; got {:?}",
        codes(&report)
    );
}

#[test]
fn table_well_formed_is_clean() {
    let rows = vec![
        TableRow {
            repeat: None,
            repeat_source: None,
            group_by: None,
            group_header: None,
            group_footer: None,
            group_source: None,
            cells: vec![cell_with_text("t.c11", 1), cell_with_text("t.c12", 1)],
            source_span: None,
            unknown_props: BTreeMap::new(),
        },
        TableRow {
            repeat: None,
            repeat_source: None,
            group_by: None,
            group_header: None,
            group_footer: None,
            group_source: None,
            cells: vec![cell_with_text("t.c21", 1), cell_with_text("t.c22", 1)],
            source_span: None,
            unknown_props: BTreeMap::new(),
        },
    ];
    let table = table_node("t.ok", true, Some("center".to_owned()), rows, two_cols());
    let doc = doc_with(vec![], vec![minimal_page("p1", vec![table])]);
    let report = validate(&doc);
    assert!(
        !report.has_errors(),
        "well-formed table must have no errors; got {:?}",
        codes(&report)
    );
    assert!(
        !has_code(&report, "table.cell_overflow") && !has_code(&report, "table.invalid_h_align"),
        "well-formed table must not emit table.* warnings; got {:?}",
        codes(&report)
    );
}

#[test]
fn table_cell_text_without_geometry_is_clean() {
    // A cell positions and sizes its children (auto-box), so a cell text that
    // omits x/y/w/h must NOT trigger node.missing_geometry.
    let mut text = minimal_text("t.cell.txt", None);
    if let Node::Text(t) = &mut text {
        t.x = None;
        t.y = None;
        t.w = None;
        t.h = None;
    }
    let cell = TableCell {
        colspan: 1,
        rowspan: 1,
        children: vec![text],
        fill: None,
        border: None,
        border_width: None,
        h_align: None,
        v_align: None,
        source_span: None,
        unknown_props: BTreeMap::new(),
    };
    let columns = vec![TableColumn {
        width: Some(px(160.0)),
        source_span: None,
        unknown_props: BTreeMap::new(),
    }];
    let rows = vec![TableRow {
        repeat: None,
        repeat_source: None,
        group_by: None,
        group_header: None,
        group_footer: None,
        group_source: None,
        cells: vec![cell],
        source_span: None,
        unknown_props: BTreeMap::new(),
    }];
    let table = table_node("t.auto", true, None, rows, columns);
    let doc = doc_with(vec![], vec![minimal_page("p1", vec![table])]);
    let report = validate(&doc);
    assert!(
        !has_code(&report, "node.missing_geometry"),
        "cell text without x/y/w/h must NOT emit node.missing_geometry; got {:?}",
        codes(&report)
    );
}

#[test]
fn table_cell_unknown_property_errors() {
    // A cell with an unrecognized property produces node.unknown_property.
    let mut unknown_props = BTreeMap::new();
    unknown_props.insert(
        "future-cell-prop".to_owned(),
        zenith_core::UnknownProperty {
            value: zenith_core::UnknownValue::String("yes".to_owned()),
            ty: None,
        },
    );
    let cell = TableCell {
        colspan: 1,
        rowspan: 1,
        children: vec![],
        fill: None,
        border: None,
        border_width: None,
        h_align: None,
        v_align: None,
        source_span: None,
        unknown_props,
    };
    let rows = vec![TableRow {
        repeat: None,
        repeat_source: None,
        group_by: None,
        group_header: None,
        group_footer: None,
        group_source: None,
        cells: vec![cell],
        source_span: None,
        unknown_props: BTreeMap::new(),
    }];
    let columns = vec![TableColumn {
        width: Some(px(160.0)),
        source_span: None,
        unknown_props: BTreeMap::new(),
    }];
    let table = table_node("t.cell.unk", true, None, rows, columns);
    let doc = doc_with(vec![], vec![minimal_page("p1", vec![table])]);
    let report = validate(&doc);
    assert!(
        has_code(&report, "node.unknown_property"),
        "cell with unknown property must error node.unknown_property; got {:?}",
        codes(&report)
    );
    assert!(report.has_errors());
}

#[test]
fn table_row_unknown_property_errors() {
    // A row with an unrecognized property produces node.unknown_property.
    let mut row_unknown_props = BTreeMap::new();
    row_unknown_props.insert(
        "future-row-prop".to_owned(),
        zenith_core::UnknownProperty {
            value: zenith_core::UnknownValue::Integer(7),
            ty: None,
        },
    );
    let rows = vec![TableRow {
        repeat: None,
        repeat_source: None,
        group_by: None,
        group_header: None,
        group_footer: None,
        group_source: None,
        cells: vec![cell_with_text("t.r.c1", 1), cell_with_text("t.r.c2", 1)],
        source_span: None,
        unknown_props: row_unknown_props,
    }];
    let table = table_node("t.row.unk", true, None, rows, two_cols());
    let doc = doc_with(vec![], vec![minimal_page("p1", vec![table])]);
    let report = validate(&doc);
    assert!(
        has_code(&report, "node.unknown_property"),
        "row with unknown property must error node.unknown_property; got {:?}",
        codes(&report)
    );
    assert!(report.has_errors());
}

#[test]
fn table_column_unknown_property_errors() {
    // A column with an unrecognized property produces node.unknown_property.
    let mut col_unknown_props = BTreeMap::new();
    col_unknown_props.insert(
        "future-col-prop".to_owned(),
        zenith_core::UnknownProperty {
            value: zenith_core::UnknownValue::Bool(true),
            ty: None,
        },
    );
    let columns = vec![
        TableColumn {
            width: Some(px(160.0)),
            source_span: None,
            unknown_props: col_unknown_props,
        },
        TableColumn {
            width: None,
            source_span: None,
            unknown_props: BTreeMap::new(),
        },
    ];
    let rows = vec![TableRow {
        repeat: None,
        repeat_source: None,
        group_by: None,
        group_header: None,
        group_footer: None,
        group_source: None,
        cells: vec![cell_with_text("t.col.c1", 1), cell_with_text("t.col.c2", 1)],
        source_span: None,
        unknown_props: BTreeMap::new(),
    }];
    let table = table_node("t.col.unk", true, None, rows, columns);
    let doc = doc_with(vec![], vec![minimal_page("p1", vec![table])]);
    let report = validate(&doc);
    assert!(
        has_code(&report, "node.unknown_property"),
        "column with unknown property must error node.unknown_property; got {:?}",
        codes(&report)
    );
    assert!(report.has_errors());
}

#[test]
fn table_clean_no_unknown_property_warning() {
    // A well-formed table with no unknown props on table/columns/rows/cells
    // must NOT produce any node.unknown_property warning.
    let rows = vec![
        TableRow {
            repeat: None,
            repeat_source: None,
            group_by: None,
            group_header: None,
            group_footer: None,
            group_source: None,
            cells: vec![
                cell_with_text("t.clean.c11", 1),
                cell_with_text("t.clean.c12", 1),
            ],
            source_span: None,
            unknown_props: BTreeMap::new(),
        },
        TableRow {
            repeat: None,
            repeat_source: None,
            group_by: None,
            group_header: None,
            group_footer: None,
            group_source: None,
            cells: vec![
                cell_with_text("t.clean.c21", 1),
                cell_with_text("t.clean.c22", 1),
            ],
            source_span: None,
            unknown_props: BTreeMap::new(),
        },
    ];
    let table = table_node("t.clean", true, Some("center".to_owned()), rows, two_cols());
    let doc = doc_with(vec![], vec![minimal_page("p1", vec![table])]);
    let report = validate(&doc);
    assert!(
        !has_code(&report, "node.unknown_property"),
        "clean table must not emit node.unknown_property; got {:?}",
        codes(&report)
    );
    assert!(!report.has_errors());
}

#[test]
fn keep_with_total_parse_format_and_schema() {
    for prop in ["keep-with-total", "keep_with_total"] {
        let src = format!(
            r#"zenith version=1 {{
  project id="kwt" name="KWT"
  tokens format="zenith-token-v1" {{}}
  styles {{}}
  document id="d" title="KWT" {{
    page id="p1" w=(px)400 h=(px)300 {{
      table id="t1" x=(px)20 y=(px)20 w=(px)300 h=(px)200 paginate=#true footer-rows=1 footer-show="last" {prop}=3 {{
        column width=(px)300
        row {{ cell {{ text id="c1" "a" }} }}
        row {{ cell {{ text id="c2" "total" }} }}
      }}
    }}
  }}
}}"#
        );
        let doc = zenith_core::KdlAdapter
            .parse(src.as_bytes())
            .expect("parse should succeed");
        let report = validate(&doc);
        assert!(
            !has_code(&report, "node.unknown_property"),
            "{prop} should be known; got {:?}",
            codes(&report)
        );
        assert!(
            !report.has_errors(),
            "{prop} should validate cleanly; got {:?}",
            codes(&report)
        );
        let formatted_bytes =
            zenith_core::format::format_document(&doc).expect("format should succeed");
        let formatted = std::str::from_utf8(&formatted_bytes).expect("utf-8 formatted");
        let pos_show = formatted
            .find("footer-show=\"last\"")
            .expect("footer-show in formatted output");
        let pos_kwt = formatted
            .find("keep-with-total=3")
            .expect("keep-with-total in formatted output");
        assert!(
            pos_kwt > pos_show,
            "keep-with-total must follow footer-show in canonical format"
        );
        let reparsed = zenith_core::KdlAdapter
            .parse(&formatted_bytes)
            .expect("reparse formatted");
        assert_eq!(
            zenith_core::format::format_document(&reparsed).expect("reformat"),
            formatted_bytes
        );
    }

    let attrs = zenith_core::schema::node_attributes("table");
    assert!(
        attrs.contains(&"keep-with-total"),
        "schema node_attributes(table) should contain keep-with-total: {attrs:?}"
    );
    assert_eq!(
        zenith_core::schema::attribute_type("keep-with-total"),
        "u32 (>= 1)"
    );
}

#[test]
fn keep_with_total_validation_cases() {
    let make_table = |footer_rows: Option<u32>,
                      paginate: Option<bool>,
                      flows: Option<&str>,
                      keep_with_total: Option<u32>| {
        let mut node = table_node("t.kwt", true, None, vec![], two_cols());
        if let Node::Table(t) = &mut node {
            t.footer_rows = footer_rows;
            t.paginate = paginate;
            t.flows = flows.map(str::to_owned);
            t.keep_with_total = keep_with_total;
        }
        node
    };

    // keep-with-total=0 is an error.
    let doc = doc_with(
        vec![],
        vec![minimal_page(
            "p1",
            vec![make_table(Some(1), Some(true), None, Some(0))],
        )],
    );
    let report = validate(&doc);
    assert!(
        has_code(&report, "table.invalid_keep_with_total"),
        "expected table.invalid_keep_with_total; got {:?}",
        codes(&report)
    );
    assert!(report.has_errors());

    // No footer-rows => unused warning.
    let doc = doc_with(
        vec![],
        vec![minimal_page(
            "p1",
            vec![make_table(None, Some(true), None, Some(2))],
        )],
    );
    let report = validate(&doc);
    assert!(
        has_code(&report, "table.keep_with_total_unused"),
        "expected unused warning without footer-rows; got {:?}",
        codes(&report)
    );
    assert!(!report.has_errors());

    // Neither paginates nor flows => unused warning.
    let doc = doc_with(
        vec![],
        vec![minimal_page(
            "p1",
            vec![make_table(Some(1), None, None, Some(2))],
        )],
    );
    let report = validate(&doc);
    assert!(
        has_code(&report, "table.keep_with_total_unused"),
        "expected unused warning without paginate/flows; got {:?}",
        codes(&report)
    );
    assert!(!report.has_errors());

    // Both footer-rows and paginate/flows => clean.
    for (paginate, flows) in [(Some(true), None), (None, Some("f1"))] {
        let doc = doc_with(
            vec![],
            vec![minimal_page(
                "p1",
                vec![make_table(Some(1), paginate, flows, Some(2))],
            )],
        );
        let report = validate(&doc);
        assert!(
            !has_code(&report, "table.keep_with_total_unused"),
            "unexpected unused warning for paginate={paginate:?} flows={flows:?}; got {:?}",
            codes(&report)
        );
        assert!(
            !has_code(&report, "table.invalid_keep_with_total"),
            "unexpected invalid error; got {:?}",
            codes(&report)
        );
    }
}
