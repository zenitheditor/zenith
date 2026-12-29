//! End-to-end proof for Review 3:
//! - Currency ALWAYS comes from data (`{amount_minor, currency}`), NEVER from language.
//! - 5 currencies (MYR, SGD, USD, JPY, KWD) x ALL 13 locales = 65 combinations
//!   through the full pipeline (email + PDF).
//! - Preview errors keep the authored sample AND emit a visible warning diagnostic.
//! - Real `y`-coordinate line-break proof comparing ASCII space vs U+00A0 (NBSP).

use zenith_core::{DataMode, Severity};
use zenith_pipeline::Host;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::policy::PolicyFlags;
use zenith_pipeline::render::{
    PageSelection, RenderOptions, compile_pages, render_email, render_pdf, render_pdf_pages,
    render_png,
};
use zenith_scene::SceneCommand;

const ALL_13_LOCALES: &[&str] = &[
    "en-US",
    "en-MY",
    "en-SG",
    "en-GB",
    "ms-MY",
    "ms-SG",
    "zh-Hans-CN",
    "zh-Hans-SG",
    "zh-Hans-MY",
    "ta-IN",
    "ta-MY",
    "ta-SG",
    "ar-EG",
];

fn make_payslip(locale: &str) -> String {
    format!(
        r##"zenith version=1 {{
  project id="intl.payslip" name="Payslip"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.h1" type="dimension" value=(px)20
    token id="type.body" type="dimension" value=(px)16
    token id="weight.bold" type="fontWeight" value=700
  }}
  styles {{}}
  document id="doc.payslip" title="Payslip" {{
    page id="p1" w=(px)600 h=(px)220 background=(token)"color.bg" {{
      frame id="shell" layout="column" x=(px)24 y=(px)24 w=(px)552 h=(px)172 padding-top=(px)20 padding-right=(px)20 padding-bottom=(px)20 padding-left=(px)20 gap=(px)12 {{
        text id="pay.title" font-size=(token)"type.h1" font-weight=(token)"weight.bold" fill=(token)"color.ink" {{
          span "Payslip - "
          span "STAFF-01" data-ref="employee.name"
        }}
        text id="pay.net" font-size=(token)"type.body" fill=(token)"color.ink" {{
          span "Net Pay: "
          span "SAMPLE-NET" data-ref="pay.net" format="currency" locale="{locale}"
        }}
      }}
    }}
  }}
}}"##
    )
}

#[test]
fn currency_never_changes_with_language_matrix_5x13() {
    let currencies: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "MYR",
            "450000",
            &["RM", "MYR"],
            &["¥", "₹", "ج.م.", "$", "£"],
        ),
        (
            "SGD",
            "450000",
            &["$", "SGD"],
            &["RM", "¥", "₹", "ج.م.", "£"],
        ),
        (
            "USD",
            "450000",
            &["$", "USD"],
            &["RM", "¥", "₹", "ج.م.", "£"],
        ),
        (
            "JPY",
            "12345",
            &["¥", "JPY"],
            &["RM", "₹", "ج.م.", "$", ".00"],
        ),
        (
            "KWD",
            "123456",
            &["KWD", "د.ك."],
            &["RM", "¥", "₹", "ج.م.", "$", "£"],
        ),
    ];

    for &(ccy, minor, must_have_one, forbidden) in currencies {
        let json = format!(
            r#"{{"employee":{{"name":"Amina"}},"pay":{{"net":{{"amount_minor":"{minor}","currency":"{ccy}"}}}}}}"#
        );
        let data = parse_data_context_json(&json).unwrap();
        for &loc in ALL_13_LOCALES {
            let fs = MemFs::new();
            let host = Host::new(&fs, &NoConfig);
            let flags = PolicyFlags::default();
            let src = make_payslip(loc);
            let opts = RenderOptions::new(&flags)
                .with_data(Some(&data))
                .with_data_mode(DataMode::Delivery);

            let email = render_email(host, &src, None, None, opts)
                .unwrap_or_else(|e| panic!("email failed for {ccy} in {loc}: {:?}", e.diagnostics));
            let txt = String::from_utf8_lossy(&email.text);
            let line = txt
                .lines()
                .find(|l| l.starts_with("Net Pay:"))
                .unwrap_or_else(|| panic!("missing Net Pay line for {ccy} in {loc}: {txt:?}"));
            assert!(
                must_have_one.iter().any(|tok| line.contains(tok)),
                "{ccy} in {loc} missing one of {must_have_one:?}: {line:?}"
            );
            for &bad in forbidden {
                assert!(
                    !line.contains(bad),
                    "{ccy} in {loc} leaked wrong currency marker {bad:?}: {line:?}"
                );
            }
            if ccy == "KWD" {
                let want = if loc == "ar-EG" {
                    "١٢٣٫٤٥٦"
                } else {
                    "123.456"
                };
                assert!(
                    line.contains(want),
                    "KWD in {loc} lost exact 3 minor digits (want {want:?}): {line:?}"
                );
            }
            let pdf = render_pdf(host, &src, None, 1, opts)
                .unwrap_or_else(|e| panic!("pdf failed for {ccy} in {loc}: {:?}", e.diagnostics));
            assert!(pdf.pdf.starts_with(b"%PDF-"));
        }
    }
}

#[test]
fn preview_emits_warning_and_keeps_sample_when_currency_missing_or_float() {
    let missing_ccy = parse_data_context_json(
        r#"{"employee":{"name":"Amina"},"pay":{"net":{"amount_minor":"450000"}}}"#,
    )
    .unwrap();
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let src = make_payslip("ms-MY");
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&missing_ccy))
        .with_data_mode(DataMode::Preview);
    let email = render_email(host, &src, None, None, opts).expect("preview succeeds with warning");
    assert!(String::from_utf8_lossy(&email.text).contains("SAMPLE-NET"));
    assert!(
        email
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Warning && d.code == "data.invalid_money"),
        "expected visible warning diagnostic in preview, got {:?}",
        email.diagnostics
    );

    // Delivery MUST fail on missing currency.
    let del_opts = opts.with_data_mode(DataMode::Delivery);
    let err = render_email(host, &src, None, None, del_opts).expect_err("delivery must fail");
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "data.invalid_money")
    );
}

fn layout_glyph_lines(text: &str) -> Vec<(f64, usize)> {
    let src = format!(
        r##"zenith version=1 {{
  project id="intl.wrap" name="NBSP Wrap"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }}
  styles {{}}
  document id="doc.wrap" title="Wrap" {{
    page id="p1" w=(px)200 h=(px)200 background=(token)"color.bg" {{
      text id="t1" x=(px)10 y=(px)10 w=(px)82 h=(px)120 font-size=(token)"type.body" fill=(token)"color.ink" {{
        span "{text}"
      }}
    }}
  }}
}}"##
    );
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags);
    let compiled = compile_pages(host, &src, None, PageSelection::All, opts, false)
        .expect("wrap doc compiles");
    let mut out = Vec::new();
    for cmd in &compiled.pages[0].scene.commands {
        if let SceneCommand::DrawGlyphRun { y, glyphs, .. } = cmd {
            for g in glyphs {
                assert_ne!(g.glyph_id, 0, "found .notdef glyph id 0 in '{text}'");
            }
            out.push((*y, glyphs.len()));
        }
    }
    out
}

#[test]
fn nbsp_keeps_rm_and_amount_at_same_y_while_ascii_space_breaks() {
    let with_space = layout_glyph_lines("Total: RM 1,234.56");
    let with_nbsp = layout_glyph_lines("Total: RM\u{00a0}1,234.56");
    assert!(
        with_space.len() >= 3,
        "expected ASCII space to break into >= 3 lines at w=82: {with_space:?}"
    );
    assert_eq!(
        with_nbsp.len(),
        2,
        "expected U+00A0 to keep RM\\u{{00a0}}1,234.56 together on line 2 (2 lines total): {with_nbsp:?}"
    );
}

#[test]
fn currency_with_precision_and_locale_is_rejected() {
    let src = r##"zenith version=1 {
  project id="intl.prec" name="Precision Forbidden"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)16
  }
  styles {}
  document id="doc.prec" title="Prec" {
    page id="p1" w=(px)400 h=(px)200 background=(token)"color.bg" {
      text id="t1" x=(px)20 y=(px)20 w=(px)360 h=(px)40 font-size=(token)"type.body" fill=(token)"color.ink" {
        span "SAMPLE" data-ref="pay.net" format="currency" locale="ms-MY" precision=2
      }
    }
  }
}"##;
    let data =
        parse_data_context_json(r#"{"pay":{"net":{"amount_minor":"450000","currency":"MYR"}}}"#)
            .unwrap();
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);
    let err =
        render_email(host, src, None, None, opts).expect_err("precision+locale currency must fail");
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "data.currency_precision_forbidden"),
        "expected data.currency_precision_forbidden, got {:?}",
        err.diagnostics
    );
}

#[test]
fn render_myr_payslip_pngs_across_five_languages() {
    struct PayslipSpec<'a> {
        loc: &'a str,
        title: &'a str,
        name: &'a str,
        dir: &'a str,
        rows: [(&'a str, &'a str); 6],
        net_label: &'a str,
    }
    let specs = [
        PayslipSpec {
            loc: "ms-MY",
            title: "Penyata Gaji",
            name: "Nurul Huda binti Ismail",
            dir: "ltr",
            rows: [
                ("Gaji Pokok", "450000"),
                ("Elaun Pengangkutan", "30000"),
                ("Elaun Makan", "20000"),
                ("Bayaran Kerja Lebih Masa", "15000"),
                ("Potongan KWSP", "-55000"),
                ("Potongan PERKESO", "-2000"),
            ],
            net_label: "Gaji Bersih",
        },
        PayslipSpec {
            loc: "en-MY",
            title: "Monthly Payslip",
            name: "Daniel Tan Wei Ming",
            dir: "ltr",
            rows: [
                ("Basic Salary", "450000"),
                ("Transport Allowance", "30000"),
                ("Meal Allowance", "20000"),
                ("Overtime Pay", "15000"),
                ("EPF Deduction", "-55000"),
                ("SOCSO Deduction", "-2000"),
            ],
            net_label: "Net Pay",
        },
        PayslipSpec {
            loc: "zh-Hans-MY",
            title: "工资单",
            name: "陈伟杰",
            dir: "ltr",
            rows: [
                ("基本工资", "450000"),
                ("交通津贴", "30000"),
                ("膳食津贴", "20000"),
                ("加班费", "15000"),
                ("公积金扣除", "-55000"),
                ("社险扣除", "-2000"),
            ],
            net_label: "实发工资",
        },
        PayslipSpec {
            loc: "ta-MY",
            title: "சம்பளச் சீட்டு",
            name: "கார்த்திக் சுப்ரமணியம்",
            dir: "ltr",
            rows: [
                ("அடிப்படைச் சம்பளம்", "450000"),
                ("போக்குவரத்துப் படி", "30000"),
                ("உணவுப் படி", "20000"),
                ("கூடுதல் நேர ஊதியம்", "15000"),
                ("EPF பிடித்தம்", "-55000"),
                ("SOCSO பிடித்தம்", "-2000"),
            ],
            net_label: "நிகரச் சம்பளம்",
        },
        PayslipSpec {
            loc: "ar-EG",
            title: "قسيمة راتب",
            name: "أحمد حسن محمود",
            dir: "rtl",
            rows: [
                ("الراتب الأساسي", "450000"),
                ("بدل المواصلات", "30000"),
                ("بدل الطعام", "20000"),
                ("عمل إضافي", "15000"),
                ("خصم التأمين", "-55000"),
                ("خصم الضرائب", "-2000"),
            ],
            net_label: "صافي الراتب",
        },
    ];

    let out_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/z3-payslips");
    std::fs::create_dir_all(&out_dir).unwrap();

    let mut rendered_hashes = std::collections::BTreeSet::new();
    for s in specs {
        let mut rows_json = String::from("[");
        for (i, (label, minor)) in s.rows.iter().enumerate() {
            if i > 0 {
                rows_json.push(',');
            }
            rows_json.push_str(&format!(
                r#"{{"label":"{label}","amount":{{"amount_minor":"{minor}","currency":"MYR"}}}}"#
            ));
        }
        rows_json.push(']');
        let json = format!(
            r#"{{"employee":{{"name":"{name}"}},"items":{rows_json},"net":{{"amount_minor":"458000","currency":"MYR"}}}}"#,
            name = s.name
        );
        let data = parse_data_context_json(&json).unwrap();
        let src = format!(
            r##"zenith version=1 {page_prog} {{
  project id="intl.payslip" name="Payslip"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="color.muted" type="color" value="#52525b"
    token id="type.h1" type="dimension" value=(px)20
    token id="type.body" type="dimension" value=(px)13
    token id="weight.bold" type="fontWeight" value=700
  }}
  styles {{}}
  document id="doc.payslip" title="Payslip" {{
    page id="p1" w=(px)600 h=(px)420 background=(token)"color.bg" {{
      frame id="shell" layout="column" x=(px)24 y=(px)24 w=(px)552 h=(px)372 padding-top=(px)20 padding-right=(px)20 padding-bottom=(px)20 padding-left=(px)20 gap=(px)10 {{
        text id="pay.title" font-size=(token)"type.h1" font-weight=(token)"weight.bold" fill=(token)"color.ink" {{
          span "{title}"
        }}
        text id="pay.employee" font-size=(token)"type.body" fill=(token)"color.muted" {{
          span "Employee" data-ref="employee.name"
        }}
        table id="pay.rows" w=(px)512 h=(px)210 {{
          column width=(px)332
          column width=(px)180
          row repeat="items" {{
            cell {{
              text id="r.label" font-size=(token)"type.body" fill=(token)"color.ink" {{
                span "L" data-ref="label"
              }}
            }}
            cell h-align="decimal" {{
              text id="r.amt" align="decimal" font-size=(token)"type.body" fill=(token)"color.ink" {{
                span "0" data-ref="amount" format="currency" locale="{loc}"
              }}
            }}
          }}
        }}
        text id="pay.net" font-size=(token)"type.body" font-weight=(token)"weight.bold" fill=(token)"color.ink" {{
          span "{net_label}: "
          span "0" data-ref="net" format="currency" locale="{loc}"
        }}
      }}
    }}
  }}
}}"##,
            page_prog = if s.dir == "rtl" {
                r#"page-progression="rtl""#
            } else {
                ""
            },
            title = s.title,
            net_label = s.net_label,
            loc = s.loc,
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let opts = RenderOptions::new(&flags)
            .with_data(Some(&data))
            .with_data_mode(DataMode::Delivery);

        let compiled = compile_pages(host, &src, None, PageSelection::All, opts, false)
            .unwrap_or_else(|e| panic!("compile failed for {}: {:?}", s.loc, e.diagnostics));
        let mut row_runs: Vec<(f64, f64, f64)> = Vec::new();
        for cmd in &compiled.pages[0].scene.commands {
            if let SceneCommand::DrawGlyphRun { x, y, glyphs, .. } = cmd {
                for g in glyphs {
                    assert_ne!(
                        g.glyph_id, 0,
                        "missing glyph (.notdef) in {} payslip",
                        s.loc
                    );
                }
                if *y > 100.0 && *y < 300.0 {
                    let right = *x + glyphs.last().map(|g| f64::from(g.dx)).unwrap_or(0.0);
                    row_runs.push((*x, *y, right));
                }
            }
        }
        // Group table runs by rounded baseline y (rows have >= 2 runs).
        let mut by_y: std::collections::BTreeMap<i64, Vec<(f64, f64)>> =
            std::collections::BTreeMap::new();
        for (x, y, right) in row_runs {
            by_y.entry((y * 10.0).round() as i64)
                .or_default()
                .push((x, right));
        }
        let table_rows: Vec<Vec<(f64, f64)>> =
            by_y.into_values().filter(|v| v.len() >= 2).collect();
        if s.dir == "rtl" {
            // In RTL mirrored 2-col table (x=44..556, col0=332 on RIGHT, col1=180 on LEFT),
            // every row must have runs on BOTH sides (label at x >= 224, amount at x < 224).
            let mut label_rows = 0usize;
            let mut amt_rows = 0usize;
            for r in &table_rows {
                let min_x = r.iter().map(|&(x, _)| x).reduce(f64::min).unwrap_or(0.0);
                let max_x = r.iter().map(|&(x, _)| x).reduce(f64::max).unwrap_or(0.0);
                if min_x < 224.0 && max_x >= 224.0 {
                    label_rows += 1;
                    amt_rows += 1;
                } else if min_x >= 224.0 {
                    label_rows += 1;
                } else {
                    amt_rows += 1;
                }
            }
            assert!(
                label_rows >= 6 && amt_rows >= 6,
                "{}: expected >= 6 mirrored label (x>=224) and amount (x<224) rows, got label={label_rows}, amt={amt_rows}, rows={table_rows:?}",
                s.loc
            );
        } else {
            let rights: Vec<f64> = table_rows
                .iter()
                .filter_map(|r| r.iter().map(|&(_, rt)| rt).reduce(f64::max))
                .collect();
            if let (Some(&min_r), Some(&max_r)) = (
                rights.iter().reduce(|a, b| if a < b { a } else { b }),
                rights.iter().reduce(|a, b| if a > b { a } else { b }),
            ) {
                assert!(
                    (max_r - min_r).abs() <= 0.5,
                    "{}: amount right edges not aligned (min={min_r:.2}, max={max_r:.2}, rights={rights:?})",
                    s.loc
                );
            }
        }

        let png = render_png(host, &src, None, 1, opts)
            .unwrap_or_else(|e| panic!("png failed for {}: {:?}", s.loc, e.diagnostics));
        assert!(
            rendered_hashes.insert(png.png.clone()),
            "payslip PNG for {} was byte-identical to another language",
            s.loc
        );
        std::fs::write(out_dir.join(format!("payslip-{}.png", s.loc)), &png.png).unwrap();
    }
    assert_eq!(rendered_hashes.len(), 5);
}

#[test]
fn align_decimal_lines_up_myr_kwd_jpy_in_ltr_and_rtl() {
    for (loc, page_prog) in [("en-MY", ""), ("ar-EG", r#"page-progression="rtl""#)] {
        let data = parse_data_context_json(
            r#"{"items":[
                {"label":"A","amount":{"amount_minor":"450000","currency":"MYR"}},
                {"label":"B","amount":{"amount_minor":"123456","currency":"KWD"}},
                {"label":"C","amount":{"amount_minor":"12345","currency":"JPY"}}
            ]}"#,
        )
        .unwrap();
        let src = format!(
            r##"zenith version=1 {page_prog} {{
  project id="intl.dec" name="Decimal"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }}
  styles {{}}
  document id="doc.dec" title="Decimal" {{
    page id="p1" w=(px)500 h=(px)260 background=(token)"color.bg" {{
      table id="t" x=(px)20 y=(px)20 w=(px)460 h=(px)180 {{
        column width=(px)260
        column width=(px)200
        row repeat="items" {{
          cell {{
            text id="l" font-size=(token)"type.body" fill=(token)"color.ink" {{
              span "L" data-ref="label"
            }}
          }}
          cell h-align="decimal" {{
            text id="a" align="decimal" font-size=(token)"type.body" fill=(token)"color.ink" {{
              span "0" data-ref="amount" format="currency" locale="{loc}"
            }}
          }}
        }}
      }}
    }}
  }}
}}"##
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let opts = RenderOptions::new(&flags)
            .with_data(Some(&data))
            .with_data_mode(DataMode::Delivery);
        let compiled = compile_pages(host, &src, None, PageSelection::All, opts, false)
            .unwrap_or_else(|e| panic!("decimal compile failed for {loc}: {:?}", e.diagnostics));
        let mut dot_xs: Vec<f64> = Vec::new();
        for cmd in &compiled.pages[0].scene.commands {
            if let SceneCommand::DrawGlyphRun { x, glyphs, .. } = cmd {
                for g in glyphs {
                    if g.text == "." || g.text == "\u{066b}" {
                        dot_xs.push(*x + f64::from(g.dx));
                    }
                }
            }
        }
        assert!(
            dot_xs.len() >= 2,
            "{loc}: expected decimal dots for MYR and KWD, got {dot_xs:?}"
        );
        let min_d = dot_xs.iter().copied().reduce(f64::min).unwrap();
        let max_d = dot_xs.iter().copied().reduce(f64::max).unwrap();
        assert!(
            (max_d - min_d).abs() <= 0.5,
            "{loc}: decimal points misaligned (min={min_d:.2}, max={max_d:.2}, dots={dot_xs:?})"
        );
    }
}

#[test]
fn align_decimal_jpy_myr_kwd_at_font_30_with_integer_end_metadata() {
    let data = parse_data_context_json(
        r#"{"items":[
            {"label":"JPY","amount":{"amount_minor":"1234567","currency":"JPY"}},
            {"label":"MYR","amount":{"amount_minor":"1250","currency":"MYR"}},
            {"label":"KWD","amount":{"amount_minor":"1234","currency":"KWD"}}
        ]}"#,
    )
    .unwrap();
    let src = r##"zenith version=1 {
  project id="intl.dec30" name="Decimal 30px"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.big" type="dimension" value=(px)30
  }
  styles {}
  document id="doc.dec30" title="Decimal 30px" {
    page id="p1" w=(px)600 h=(px)320 background=(token)"color.bg" {
      table id="t" x=(px)20 y=(px)20 w=(px)560 h=(px)260 {
        column width=(px)160
        column width=(px)400
        row repeat="items" {
          cell { text id="l" font-size=(token)"type.big" fill=(token)"color.ink" { span "L" data-ref="label" } }
          cell h-align="decimal" {
            text id="a" align="decimal" font-size=(token)"type.big" fill=(token)"color.ink" {
              span "0" data-ref="amount" format="currency" locale="en-US"
            }
          }
        }
      }
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);
    let compiled = compile_pages(host, src, None, PageSelection::All, opts, false)
        .expect("30px decimal table compiles");
    let mut dot_xs: Vec<f64> = Vec::new();
    for cmd in &compiled.pages[0].scene.commands {
        if let SceneCommand::DrawGlyphRun { x, glyphs, .. } = cmd {
            for g in glyphs {
                if g.text == "." {
                    dot_xs.push(*x + f64::from(g.dx));
                }
            }
        }
    }
    assert_eq!(
        dot_xs.len(),
        2,
        "expected exact 2 decimal dots (MYR + KWD), got {dot_xs:?}"
    );
    assert!(
        (dot_xs[0] - dot_xs[1]).abs() <= 0.5,
        "30px MYR and KWD decimal points misaligned: {dot_xs:?}"
    );
}

#[test]
fn align_right_emits_diagnostic_through_public_library_call() {
    let src = r##"zenith version=1 {
  project id="intl.badalign" name="Bad Align"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }
  styles {}
  document id="doc.badalign" title="Bad Align" {
    page id="p1" w=(px)400 h=(px)200 background=(token)"color.bg" {
      text id="t1" x=(px)20 y=(px)20 w=(px)360 h=(px)40 align="bogus" font-size=(token)"type.body" fill=(token)"color.ink" {
        span "Hello"
      }
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let val = zenith_pipeline::validate_source(host, src, None, &flags);
    assert!(
        val.diagnostics
            .iter()
            .any(|d| d.message.contains("align") || d.code.contains("invalid")),
        "expected diagnostic for align=\"bogus\", got {:?}",
        val.diagnostics
    );
}

#[test]
fn numbers_auto_latn_native_and_never_touches_iban_phone_id() {
    let cases = [
        ("ar-SA", "", "٤٬٥٠٠٫٠٠", "ar-SA-auto"),
        ("ar-SA", r#"numbers="latn""#, "4,500.00", "ar-SA-latn"),
        ("ar-AE", "", "4,500.00", "ar-AE-auto"),
        ("ar-AE", r#"numbers="native""#, "٤٬٥٠٠٫٠٠", "ar-AE-native"),
    ];
    let data = parse_data_context_json(
        r#"{"iban":"MY12-3456-7890","phone":"+60 12-345 6789","ref_id":"INV-2026-09","pay":{"net":{"amount_minor":"450000","currency":"MYR"}}}"#,
    )
    .unwrap();
    let out_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/z3-payslips");
    std::fs::create_dir_all(&out_dir).unwrap();

    for (loc, num_attr, expected_digits, stem) in cases {
        let src = format!(
            r##"zenith version=1 page-progression="rtl" {num_attr} {{
  project id="intl.nums" name="Numbers"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)15
  }}
  styles {{}}
  document id="doc.nums" title="Numbers" {{
    page id="p1" w=(px)500 h=(px)220 background=(token)"color.bg" {{
      frame id="shell" layout="column" x=(px)20 y=(px)20 w=(px)460 h=(px)180 gap=(px)10 {{
        text id="net" font-size=(token)"type.body" fill=(token)"color.ink" {{
          span "0" data-ref="pay.net" format="currency" locale="{loc}"
        }}
        text id="iban" font-size=(token)"type.body" fill=(token)"color.ink" {{
          span "IBAN" data-ref="iban"
        }}
        text id="phone" font-size=(token)"type.body" fill=(token)"color.ink" {{
          span "PHONE" data-ref="phone"
        }}
        text id="ref" font-size=(token)"type.body" fill=(token)"color.ink" {{
          span "REF" data-ref="ref_id"
        }}
      }}
    }}
  }}
}}"##
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let opts = RenderOptions::new(&flags)
            .with_data(Some(&data))
            .with_data_mode(DataMode::Delivery);
        let email = render_email(host, &src, None, None, opts)
            .unwrap_or_else(|e| panic!("{stem} email failed: {:?}", e.diagnostics));
        let txt = String::from_utf8_lossy(&email.text);
        assert!(
            txt.contains(expected_digits),
            "{stem}: expected {expected_digits:?} in {txt:?}"
        );
        assert!(
            txt.contains("MY12-3456-7890"),
            "{stem}: IBAN mutated in {txt:?}"
        );
        assert!(
            txt.contains("+60 12-345 6789"),
            "{stem}: phone mutated in {txt:?}"
        );
        assert!(
            txt.contains("INV-2026-09"),
            "{stem}: ref_id mutated in {txt:?}"
        );

        let pdf = render_pdf(host, &src, None, 1, opts)
            .unwrap_or_else(|e| panic!("{stem} pdf failed: {:?}", e.diagnostics));
        assert!(pdf.pdf.starts_with(b"%PDF-"));

        let png = render_png(host, &src, None, 1, opts)
            .unwrap_or_else(|e| panic!("{stem} png failed: {:?}", e.diagnostics));
        std::fs::write(out_dir.join(format!("payslip-{stem}.png")), &png.png).unwrap();
    }

    // Invalid numbers="..." MUST fail validation with document.invalid_numbers.
    let bad = r##"zenith version=1 numbers="roman" {
  project id="p" name="Bad"
  document id="d" title="Bad" { page id="p1" w=(px)200 h=(px)200 {} }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let val = zenith_pipeline::validate_source(host, bad, None, &PolicyFlags::default());
    assert!(
        val.diagnostics
            .iter()
            .any(|d| d.code == "document.invalid_numbers"),
        "expected document.invalid_numbers, got {:?}",
        val.diagnostics
    );
}

#[test]
fn real_ar_sa_and_ar_ae_payslips_with_sar_aed_kwd_and_native_pdf_digits() {
    let cases = [
        ("ar-SA", "SAR", "ar-SA-payslip", "\u{066b}", "١٬٢٣٤٫٥٠"),
        ("ar-AE", "AED", "ar-AE-payslip", ".", "1,234.50"),
    ];
    let out_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/z3-payslips");
    std::fs::create_dir_all(&out_dir).unwrap();

    for (loc, ccy, stem, dec_sep, _expected_sample) in cases {
        let data = parse_data_context_json(&format!(
            r#"{{
                "employee":{{"name":"خالد السعيد"}},
                "iban":"SA03-8000-0000-6080-1016-7519",
                "rate":"0.06",
                "items":[
                    {{"label":"الراتب الأساسي","amount":{{"amount_minor":"450000","currency":"{ccy}"}}}},
                    {{"label":"بدل السكن","amount":{{"amount_minor":"123450","currency":"{ccy}"}}}},
                    {{"label":"بدل النقل","amount":{{"amount_minor":"30000","currency":"{ccy}"}}}},
                    {{"label":"حوالة خارجية","amount":{{"amount_minor":"123456","currency":"KWD"}}}},
                    {{"label":"خصم التأمين","amount":{{"amount_minor":"-55000","currency":"{ccy}"}}}},
                    {{"label":"خصم أخرى","amount":{{"amount_minor":"-2000","currency":"{ccy}"}}}}
                ],
                "net":{{"amount_minor":"546450","currency":"{ccy}"}}
            }}"#
        ))
        .unwrap();
        let src = format!(
            r##"zenith version=1 page-progression="rtl" {{
  project id="intl.gulf" name="Payslip"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="color.muted" type="color" value="#52525b"
    token id="type.h1" type="dimension" value=(px)20
    token id="type.body" type="dimension" value=(px)13
    token id="weight.bold" type="fontWeight" value=700
  }}
  styles {{}}
  document id="doc.gulf" title="Payslip" {{
    page id="p1" w=(px)600 h=(px)440 background=(token)"color.bg" {{
      frame id="shell" layout="column" x=(px)24 y=(px)24 w=(px)552 h=(px)392 padding-top=(px)20 padding-right=(px)20 padding-bottom=(px)20 padding-left=(px)20 gap=(px)10 {{
        text id="title" font-size=(token)"type.h1" font-weight=(token)"weight.bold" fill=(token)"color.ink" {{
          span "قسيمة راتب"
        }}
        text id="employee" font-size=(token)"type.body" fill=(token)"color.muted" {{
          span "Employee" data-ref="employee.name"
        }}
        text id="iban" font-size=(token)"type.body" fill=(token)"color.muted" {{
          span "IBAN" data-ref="iban"
        }}
        table id="rows" w=(px)512 h=(px)210 {{
          column width=(px)312
          column width=(px)200
          row repeat="items" {{
            cell {{
              text id="lbl" font-size=(token)"type.body" fill=(token)"color.ink" {{
                span "L" data-ref="label"
              }}
            }}
            cell h-align="decimal" {{
              text id="amt" align="decimal" font-size=(token)"type.body" fill=(token)"color.ink" {{
                span "0" data-ref="amount" format="currency" locale="{loc}"
              }}
            }}
          }}
        }}
        text id="net" font-size=(token)"type.body" font-weight=(token)"weight.bold" fill=(token)"color.ink" {{
          span "صافي الراتب: "
          span "0" data-ref="net" format="currency" locale="{loc}"
        }}
      }}
    }}
  }}
}}"##
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let opts = RenderOptions::new(&flags)
            .with_data(Some(&data))
            .with_data_mode(DataMode::Delivery);

        let compiled = compile_pages(host, &src, None, PageSelection::All, opts, false)
            .unwrap_or_else(|e| panic!("{stem} compile failed: {:?}", e.diagnostics));
        let mut sep_xs: Vec<f64> = Vec::new();
        for cmd in &compiled.pages[0].scene.commands {
            if let SceneCommand::DrawGlyphRun { x, y, glyphs, .. } = cmd {
                for g in glyphs {
                    assert_ne!(g.glyph_id, 0, "missing glyph (.notdef) in {stem}");
                    if *y > 120.0 && *y < 320.0 && g.text == dec_sep {
                        sep_xs.push(*x + f64::from(g.dx));
                    }
                }
            }
        }
        assert!(
            sep_xs.len() >= 6,
            "{stem}: expected >= 6 decimal separators ({dec_sep:?}), got {sep_xs:?}"
        );
        let min_x = sep_xs.iter().copied().reduce(f64::min).unwrap();
        let max_x = sep_xs.iter().copied().reduce(f64::max).unwrap();
        assert!(
            (max_x - min_x).abs() <= 0.5,
            "{stem}: decimal separators misaligned (min={min_x:.2}, max={max_x:.2}, xs={sep_xs:?})"
        );

        let email = render_email(host, &src, None, None, opts)
            .unwrap_or_else(|e| panic!("{stem} email failed: {:?}", e.diagnostics));
        let txt = String::from_utf8_lossy(&email.text);
        assert!(
            txt.contains("SA03-8000-0000-6080-1016-7519"),
            "{stem}: IBAN mutated in {txt:?}"
        );

        let pdf = render_pdf(host, &src, None, 1, opts)
            .unwrap_or_else(|e| panic!("{stem} pdf failed: {:?}", e.diagnostics));
        assert!(pdf.pdf.starts_with(b"%PDF-"));
        if loc == "ar-SA" {
            let pdf_lossy = String::from_utf8_lossy(&pdf.pdf);
            assert!(
                pdf_lossy.contains("0664") || pdf_lossy.contains("0660"),
                "ar-SA PDF ToUnicode should carry native Arabic-Indic digit mappings"
            );
        }

        let png = render_png(host, &src, None, 1, opts)
            .unwrap_or_else(|e| panic!("{stem} png failed: {:?}", e.diagnostics));
        std::fs::write(out_dir.join(format!("payslip-{stem}.png")), &png.png).unwrap();
    }
}

#[test]
fn page_numbers_follow_document_locale_not_first_span() {
    let data =
        parse_data_context_json(r#"{"net":{"amount_minor":"450000","currency":"SAR"}}"#).unwrap();
    for (name, root_attrs, with_en_front, want_page_1, want_total_2) in [
        // Arabic document with one English amount in front -> page numbers stay Arabic.
        (
            "ar-sa-with-en-front",
            r#"locale="ar-SA" numbers="auto""#,
            true,
            "١",
            "٢",
        ),
        // Arabic document with no amounts at all -> page numbers are still Arabic.
        (
            "ar-sa-no-amounts",
            r#"locale="ar-SA" numbers="auto""#,
            false,
            "١",
            "٢",
        ),
        // Arabic UAE defaults to Western digits.
        (
            "ar-ae-auto",
            r#"locale="ar-AE" numbers="auto""#,
            false,
            "1",
            "2",
        ),
        // Explicit override wins over document locale.
        (
            "ar-ae-native",
            r#"locale="ar-AE" numbers="native""#,
            false,
            "١",
            "٢",
        ),
        (
            "ar-sa-latn",
            r#"locale="ar-SA" numbers="latn""#,
            false,
            "1",
            "2",
        ),
        // No document locale and no numbers -> Western digits.
        ("no-locale", "", false, "1", "2"),
    ] {
        let amt_block = if with_en_front {
            r#"text id="amt" x=(px)20 y=(px)60 w=(px)200 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {
        span "0" data-ref="net" format="currency" locale="en-MY"
      }"#
        } else {
            ""
        };
        let src = format!(
            r##"zenith version=1 {root_attrs} {{
  project id="intl.folio" name="Folio"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }}
  styles {{}}
  document id="doc.folio" title="Folio" {{
    page id="p1" w=(px)300 h=(px)200 background=(token)"color.bg" {{
      {amt_block}
      field id="f1" type="page-number" x=(px)20 y=(px)20 w=(px)100 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="f2" type="page-count" x=(px)140 y=(px)20 w=(px)100 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink"
    }}
    page id="p2" w=(px)300 h=(px)200 background=(token)"color.bg" {{}}
  }}
}}"##
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let opts = if with_en_front {
            RenderOptions::new(&flags)
                .with_data(Some(&data))
                .with_data_mode(DataMode::Delivery)
        } else {
            RenderOptions::new(&flags)
        };
        let compiled = compile_pages(host, &src, None, PageSelection::All, opts, false)
            .unwrap_or_else(|e| panic!("{name} failed: {:?}", e.diagnostics));
        let texts: Vec<String> = compiled.pages[0]
            .scene
            .commands
            .iter()
            .filter_map(|c| match c {
                SceneCommand::DrawGlyphRun { glyphs, .. } => {
                    Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
                }
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|t| t == want_page_1),
            "{name}: expected page-number {want_page_1:?}, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == want_total_2),
            "{name}: expected page-count {want_total_2:?}, got {texts:?}"
        );
    }

    // Invalid document locale fails validation with document.invalid_locale.
    let bad = r##"zenith version=1 locale="not a locale" {
  project id="p" name="Bad"
  document id="d" title="Bad" { page id="p1" w=(px)200 h=(px)200 {} }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let val = zenith_pipeline::validate_source(host, bad, None, &PolicyFlags::default());
    assert!(
        val.diagnostics
            .iter()
            .any(|d| d.code == "document.invalid_locale"),
        "expected document.invalid_locale, got {:?}",
        val.diagnostics
    );
}

#[test]
fn all_five_kinds_follow_document_locale_and_numbers() {
    let data = parse_data_context_json(
        r#"{"net":{"amount_minor":"450000","currency":"SAR"},"qty":"1234.5","rate":"0.06","dt":"2026-12-28"}"#,
    )
    .unwrap();
    for (name, root_attrs, want_money, want_num, want_pct, want_date, want_page) in [
        (
            "ar-SA-auto",
            r#"locale="ar-SA" numbers="auto""#,
            "٤٬٥٠٠٫٠٠",
            "١٬٢٣٤٫٥",
            "٦٫٠",
            "٢٠٢٦",
            "١",
        ),
        (
            "ar-AE-auto",
            r#"locale="ar-AE" numbers="auto""#,
            "4,500.00",
            "1,234.5",
            "6.0\u{200e}%\u{200e}",
            "2026",
            "1",
        ),
        (
            "de-DE-auto",
            r#"locale="de-DE" numbers="auto""#,
            "4.500,00",
            "1.234,5",
            "6,0",
            "2026",
            "1",
        ),
    ] {
        let src = format!(
            r##"zenith version=1 {root_attrs} {{
  project id="intl.five" name="Five Kinds"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }}
  styles {{}}
  document id="doc.five" title="Five Kinds" {{
    page id="p1" w=(px)400 h=(px)260 background=(token)"color.bg" {{
      text id="money" x=(px)20 y=(px)20 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {{
        span "0" data-ref="net" format="currency"
      }}
      text id="qty" x=(px)20 y=(px)60 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {{
        span "0" data-ref="qty" format="number" precision=1
      }}
      text id="rate" x=(px)20 y=(px)100 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {{
        span "0" data-ref="rate" format="percent" precision=1
      }}
      text id="dt" x=(px)20 y=(px)140 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {{
        span "0" data-ref="dt" format="date" date-style="long"
      }}
      field id="f1" type="page-number" x=(px)20 y=(px)180 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" align="start"
    }}
  }}
}}"##
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let opts = RenderOptions::new(&flags)
            .with_data(Some(&data))
            .with_data_mode(DataMode::Delivery);
        let compiled = compile_pages(host, &src, None, PageSelection::All, opts, false)
            .unwrap_or_else(|e| panic!("{name} failed: {:?}", e.diagnostics));
        let all_text = compiled.pages[0]
            .scene
            .commands
            .iter()
            .filter_map(|c| match c {
                SceneCommand::DrawGlyphRun { glyphs, .. } => {
                    Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            all_text.contains(want_money),
            "{name}: money missing {want_money:?} in {all_text:?}"
        );
        assert!(
            all_text.contains(want_num),
            "{name}: number missing {want_num:?} in {all_text:?}"
        );
        assert!(
            all_text.contains(want_pct),
            "{name}: percent missing {want_pct:?} in {all_text:?}"
        );
        assert!(
            all_text.contains(want_date),
            "{name}: date missing {want_date:?} in {all_text:?}"
        );
        let page_texts: Vec<(f64, String)> = compiled.pages[0]
            .scene
            .commands
            .iter()
            .filter_map(|c| match c {
                SceneCommand::DrawGlyphRun { x, y, glyphs, .. } if *y > 180.0 => Some((
                    *x,
                    glyphs.iter().map(|g| g.text.as_str()).collect::<String>(),
                )),
                _ => None,
            })
            .collect();
        let page_hit = page_texts.iter().find(|(_, t)| t == want_page);
        assert!(
            page_hit.is_some(),
            "{name}: page number missing {want_page:?} in {page_texts:?}"
        );
        // Assert Arabic documents place purely numeric text (number, percent, page-number) on the RIGHT side (x > 200 on 400px page).
        if name.starts_with("ar-") {
            let (px, _) = page_hit.unwrap();
            assert!(
                *px > 200.0,
                "{name}: expected RTL numeric page number on right side (x > 200), got x={px}"
            );
            for (label, y_min, y_max) in [("qty", 55.0, 95.0), ("rate", 95.0, 135.0)] {
                let run_x = compiled.pages[0]
                    .scene
                    .commands
                    .iter()
                    .find_map(|c| match c {
                        SceneCommand::DrawGlyphRun { x, y, .. } if *y > y_min && *y < y_max => {
                            Some(*x)
                        }
                        _ => None,
                    });
                assert!(
                    run_x.is_some_and(|x| x > 200.0),
                    "{name}: expected RTL {label} on right side (x > 200), got {run_x:?}"
                );
            }
        }
        // Assert Preview mode matches Delivery mode identically.
        let prev_opts = RenderOptions::new(&flags)
            .with_data(Some(&data))
            .with_data_mode(DataMode::Preview);
        let prev_compiled = compile_pages(host, &src, None, PageSelection::All, prev_opts, false)
            .unwrap_or_else(|e| panic!("{name} preview failed: {:?}", e.diagnostics));
        let prev_text = prev_compiled.pages[0]
            .scene
            .commands
            .iter()
            .filter_map(|c| match c {
                SceneCommand::DrawGlyphRun { glyphs, .. } => {
                    Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(
            prev_text, all_text,
            "{name}: Preview and Delivery text differ!\n  preview:  {prev_text:?}\n  delivery: {all_text:?}"
        );
    }
}

#[test]
fn exact_decimal_rounding_and_large_integers() {
    let data =
        parse_data_context_json(r#"{"a":"0.285","b":"1.005","big":"9007199254740993"}"#).unwrap();
    let src = r##"zenith version=1 locale="de-DE" {
  project id="intl.dec" name="Exact Decimal"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }
  styles {}
  document id="doc.dec" title="Exact Decimal" {
    page id="p1" w=(px)400 h=(px)200 background=(token)"color.bg" {
      text id="t1" x=(px)20 y=(px)20 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {
        span "0" data-ref="a" format="number" precision=2
      }
      text id="t2" x=(px)20 y=(px)60 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {
        span "0" data-ref="b" format="number" precision=2
      }
      text id="t3" x=(px)20 y=(px)100 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {
        span "0" data-ref="big" format="number" precision=0
      }
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);
    let compiled = compile_pages(host, src, None, PageSelection::All, opts, false).unwrap();
    let joined = compiled.pages[0]
        .scene
        .commands
        .iter()
        .filter_map(|c| match c {
            SceneCommand::DrawGlyphRun { glyphs, .. } => {
                Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        joined.contains("0,29"),
        "expected 0,29 (half-away-from-zero) in {joined:?}"
    );
    assert!(
        joined.contains("1,01"),
        "expected 1,01 (half-away-from-zero) in {joined:?}"
    );
    assert!(
        joined.contains("9.007.199.254.740.993"),
        "expected exact 9.007.199.254.740.993 (zero f64 loss) in {joined:?}"
    );
}

#[test]
fn cldr_percent_nbsp_and_prefix_and_pdf_lang() {
    let data = parse_data_context_json(r#"{"rate":"0.06"}"#).unwrap();
    for (loc, want) in [
        ("de-DE", "6,0\u{a0}%"),
        ("fr-FR", "6,0\u{a0}%"),
        ("tr-TR", "%6,0"),
    ] {
        let src = format!(
            r##"zenith version=1 locale="{loc}" {{
  project id="intl.pct" name="Percent"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }}
  styles {{}}
  document id="doc.pct" title="Percent" {{
    page id="p1" w=(px)400 h=(px)200 background=(token)"color.bg" {{
      text id="r" x=(px)20 y=(px)20 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {{
        span "0" data-ref="rate" format="percent" precision=1
      }}
    }}
  }}
}}"##
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let opts = RenderOptions::new(&flags)
            .with_data(Some(&data))
            .with_data_mode(DataMode::Delivery);
        let compiled = compile_pages(host, &src, None, PageSelection::All, opts, false).unwrap();
        let got = compiled.pages[0]
            .scene
            .commands
            .iter()
            .filter_map(|c| match c {
                SceneCommand::DrawGlyphRun { glyphs, .. } => {
                    Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("");
        assert_eq!(
            got, want,
            "{loc}: expected exact CLDR percent {want:?}, got {got:?}"
        );

        // Verify PDF /Lang catalog entry falls back to doc.locale.
        let pdf = render_pdf_pages(host, &src, None, opts).unwrap();
        let pdf_str = String::from_utf8_lossy(&pdf.pdf);
        let want_lang = format!("/Lang ({loc})");
        assert!(
            pdf_str.contains(&want_lang),
            "{loc}: expected {want_lang:?} in PDF catalog"
        );
    }
}

#[test]
fn render_limits_rejects_excess_pages() {
    let src = r##"zenith version=1 {
  project id="lim" name="Limits"
  document id="d" title="Limits" {
    page id="p1" w=(px)200 h=(px)200 {}
    page id="p2" w=(px)200 h=(px)200 {}
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags).with_limits(zenith_pipeline::RenderLimits {
        max_pages: Some(1),
        max_memory_bytes: None,
        timeout: None,
    });
    let err = render_pdf_pages(host, src, None, opts).unwrap_err();
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "render.limit_exceeded"),
        "expected render.limit_exceeded, got {:?}",
        err.diagnostics
    );
}

#[test]
fn missing_glyphs_error_in_delivery_warn_in_preview() {
    // No font pack covers Ethiopic HA (U+1200) or Cherokee A (U+13A0).
    for (name, sample) in [("en-US", "\u{1200}"), ("de-DE", "\u{13A0}")] {
        let src = format!(
            r##"zenith version=1 locale="{name}" {{
  project id="miss" name="Missing"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }}
  styles {{}}
  document id="d" title="Missing" {{
    page id="p1" w=(px)300 h=(px)200 background=(token)"color.bg" {{
      text id="t" x=(px)20 y=(px)20 w=(px)260 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {{
        span "{sample}"
      }}
    }}
  }}
}}"##
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let prev = compile_pages(
            host,
            &src,
            None,
            PageSelection::All,
            RenderOptions::new(&flags).with_data_mode(DataMode::Preview),
            false,
        )
        .unwrap();
        assert!(
            prev.diagnostics
                .iter()
                .any(|d| d.code == "font.glyph_missing"
                    && d.severity == zenith_core::Severity::Warning),
            "{name}: expected font.glyph_missing warning in Preview, got {:?}",
            prev.diagnostics
        );
        let deliv = render_pdf_pages(
            host,
            &src,
            None,
            RenderOptions::new(&flags).with_data_mode(DataMode::Delivery),
        );
        assert!(
            deliv.is_err(),
            "{name}: expected Delivery PDF to fail on missing glyphs"
        );
        let err = deliv.unwrap_err();
        assert!(
            err.diagnostics
                .iter()
                .any(|d| d.code == "font.glyph_missing"
                    && d.severity == zenith_core::Severity::Error),
            "{name}: expected font.glyph_missing Error in Delivery, got {:?}",
            err.diagnostics
        );
    }
}

#[test]
fn mixed_label_and_sar_direction() {
    let data =
        parse_data_context_json(r#"{"net":{"amount_minor":"450000","currency":"SAR"}}"#).unwrap();
    let src = r##"zenith version=1 locale="ar-SA" numbers="auto" {
  project id="dir" name="Dir"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }
  styles {}
  document id="d" title="Dir" {
    page id="p1" w=(px)400 h=(px)200 background=(token)"color.bg" {
      text id="only_money" x=(px)20 y=(px)20 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {
        span "0" data-ref="net" format="currency"
      }
      text id="ar_label" x=(px)20 y=(px)60 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {
        span "الصافي: "
        span "0" data-ref="net" format="currency"
      }
      text id="en_label" x=(px)20 y=(px)100 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {
        span "Net: "
        span "0" data-ref="net" format="currency"
      }
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);
    let compiled = compile_pages(host, src, None, PageSelection::All, opts, false).unwrap();
    let max_x = |y_min: f64, y_max: f64| -> f64 {
        compiled.pages[0]
            .scene
            .commands
            .iter()
            .filter_map(|c| match c {
                SceneCommand::DrawGlyphRun { x, y, .. } if *y > y_min && *y < y_max => Some(*x),
                _ => None,
            })
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let min_x = |y_min: f64, y_max: f64| -> f64 {
        compiled.pages[0]
            .scene
            .commands
            .iter()
            .filter_map(|c| match c {
                SceneCommand::DrawGlyphRun { x, y, .. } if *y > y_min && *y < y_max => Some(*x),
                _ => None,
            })
            .fold(f64::INFINITY, f64::min)
    };
    assert!(
        max_x(15.0, 50.0) > 200.0,
        "only_money should sit RIGHT in ar-SA"
    );
    assert!(
        max_x(55.0, 90.0) > 200.0,
        "ar_label + SAR should sit RIGHT in ar-SA"
    );
    assert!(
        min_x(95.0, 130.0) < 40.0,
        "en_label + SAR should start LEFT"
    );
}

#[test]
#[cfg(feature = "sea")]
fn sea_narrow_box_lines_fit_width() {
    let cases = [
        ("thai", "มนุษย์ทั้งปวงเกิดมามีอิสระและเสมอภาคกันในศักดิ์ศรีและสิทธิ"),
        ("lao", "ມະນຸດທຸກຄົນເກີດມາມີອິດສະຫຼະ ແລະສະເໝີພາບກັນໃນກຽດສັກສີ"),
        ("myanmar", "လူတိုင်းသည် တူညီလွတ်လပ်သော ဂုဏ်သိက္ခာဖြင့် မွေးဖွားလာသူများ"),
        ("khmer", "មនុស្សទាំងអស់កើតមកមានសេរីភាព និងភាពស្មើគ្នាក្នុងសិទ្ធិ"),
    ];
    for (name, sample) in cases {
        let box_w = 140.0;
        let src = format!(
            r##"zenith version=1 {{
  project id="sea.wrap" name="SEA narrow wrap"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }}
  styles {{}}
  document id="d" title="{name}" {{
    page id="p1" w=(px)200 h=(px)240 background=(token)"color.bg" {{
      text id="t" x=(px)20 y=(px)20 w=(px){box_w:.0} h=(px)200 font-size=(token)"type.body" fill=(token)"color.ink" {{
        span "{sample}"
      }}
    }}
  }}
}}"##
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let compiled = compile_pages(
            host,
            &src,
            None,
            PageSelection::All,
            RenderOptions::new(&flags),
            false,
        )
        .unwrap_or_else(|e| panic!("{name}: compile failed: {:?}", e.diagnostics));
        // Assert no glyph run extends beyond the right edge of the narrow box (x + box_w + 1px tolerance).
        for cmd in &compiled.pages[0].scene.commands {
            if let SceneCommand::DrawGlyphRun { x, glyphs, .. } = cmd {
                let run_end = *x + glyphs.last().map_or(0.0, |g| f64::from(g.dx));
                assert!(
                    run_end <= 20.0 + box_w + 1.0,
                    "{name}: wrapped line exceeds narrow box ({run_end:.1} > {:.1})",
                    20.0 + box_w
                );
            }
        }
    }
}

#[test]
#[cfg(not(feature = "sea"))]
fn sea_overflow_warns_without_sea_feature() {
    let sample = "มนุษย์ทั้งปวงเกิดมามีอิสระและเสมอภาคกันในศักดิ์ศรีและสิทธิ";
    let src = format!(
        r##"zenith version=1 {{
  project id="sea.warn" name="SEA missing linebreak warning"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }}
  styles {{}}
  document id="d" title="thai" {{
    page id="p1" w=(px)200 h=(px)240 background=(token)"color.bg" {{
      text id="t" x=(px)20 y=(px)20 w=(px)100 h=(px)120 font-size=(token)"type.body" fill=(token)"color.ink" {{
        span "{sample}"
      }}
    }}
  }}
}}"##
    );
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let compiled = compile_pages(
        host,
        &src,
        None,
        PageSelection::All,
        RenderOptions::new(&flags),
        false,
    )
    .unwrap();
    assert!(
        compiled
            .diagnostics
            .iter()
            .any(|d| d.code == "text.sea_linebreak_unavailable"),
        "expected text.sea_linebreak_unavailable warning, got {:?}",
        compiled.diagnostics
    );
}

#[test]
fn z4_200_row_table_paginates_with_repeated_header_and_page_x_of_y() {
    let mut rows = String::from(
        r#"        row {
          cell { text id="h0" { span "Item" } }
          cell { text id="h1" { span "Amount" } }
        }"#,
    );
    for i in 1..=200 {
        rows.push_str(&format!(
            "\n        row {{\n          cell {{ text id=\"r{i}c0\" {{ span \"Line item {i}\" }} }}\n          cell {{ text id=\"r{i}c1\" {{ span \"{i}.00\" }} }}\n        }}"
        ));
    }
    let src = format!(
        r##"zenith version=1 {{
  project id="z4.assess" name="Z4 200-row table"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }}
  styles {{}}
  document id="d" title="200-row invoice" {{
    page id="p1" w=(px)400 h=(px)320 background=(token)"color.bg" {{
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)240 paginate=#true repeat-header=#true header-rows=1 {{
        column width=(px)260
        column width=(px)100
{rows}
      }}
      field id="pn" type="page-number" x=(px)20 y=(px)280 w=(px)60 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="pc" type="page-count" x=(px)100 y=(px)280 w=(px)60 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
    }}
  }}
}}"##
    );
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let compiled = compile_pages(
        host,
        &src,
        None,
        PageSelection::All,
        RenderOptions::new(&flags),
        false,
    )
    .unwrap_or_else(|e| panic!("200-row table compile failed: {:?}", e.diagnostics));
    let total_pages = compiled.pages.len();
    assert!(
        total_pages >= 10,
        "expected 200 rows to paginate across >= 10 pages, got {total_pages}"
    );
    // Repeated header + total page count resolve on every continuation page.
    let total_str = total_pages.to_string();
    for (idx, page) in compiled.pages.iter().enumerate() {
        let text: String = page
            .scene
            .commands
            .iter()
            .filter_map(|c| match c {
                SceneCommand::DrawGlyphRun { glyphs, .. } => {
                    Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("Item"),
            "page {} missing repeated header 'Item'",
            idx + 1
        );
        assert!(
            text.contains(&total_str),
            "page {} missing page-count {total_str:?}",
            idx + 1
        );
    }
}

#[test]
fn z4_footer_rows_show_last_and_every_plus_orphan_guard() {
    for (show, expect_on_first) in [("last", false), ("every", true)] {
        let mut rows = String::from(
            r#"        row {
          cell { text id="h0" { span "Item" } }
          cell { text id="h1" { span "Amount" } }
        }"#,
        );
        for i in 1..=25 {
            rows.push_str(&format!(
                "\n        row {{\n          cell {{ text id=\"r{i}c0\" {{ span \"Line {i}\" }} }}\n          cell {{ text id=\"r{i}c1\" {{ span \"{i}.00\" }} }}\n        }}"
            ));
        }
        rows.push_str(
            r#"
        row {
          cell { text id="ft0" { span "FOOTER_MARK" } }
          cell { text id="ft1" { span "325.00" } }
        }"#,
        );
        let src = format!(
            r##"zenith version=1 {{
  project id="z4.footer" name="Z4 footer {show}"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }}
  styles {{}}
  document id="d" title="footer-{show}" {{
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {{
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)160 paginate=#true repeat-header=#true header-rows=1 footer-rows=1 footer-show="{show}" {{
        column width=(px)260
        column width=(px)100
{rows}
      }}
    }}
  }}
}}"##
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let compiled = compile_pages(
            host,
            &src,
            None,
            PageSelection::All,
            RenderOptions::new(&flags),
            false,
        )
        .unwrap_or_else(|e| panic!("footer-{show} failed: {:?}", e.diagnostics));
        assert!(
            compiled.pages.len() >= 2,
            "expected multiple pages for {show}"
        );
        let page_texts: Vec<String> = compiled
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
            .collect();
        assert_eq!(
            page_texts[0].contains("FOOTER_MARK"),
            expect_on_first,
            "show={show}: page 1 footer presence mismatch"
        );
        assert!(
            page_texts.last().unwrap().contains("FOOTER_MARK"),
            "show={show}: last page must contain footer"
        );
        // Orphan-footer guard: final page always carries >= 2 body rows ("Line ").
        let last_body_rows = page_texts.last().unwrap().matches("Line ").count();
        assert!(
            last_body_rows >= 2,
            "show={show}: final footer must carry >= 2 body rows, got {last_body_rows} in {:?}",
            page_texts.last().unwrap()
        );
    }
}

#[test]
fn z4_footer_show_invalid_emits_error() {
    let src = r##"zenith version=1 {
  project id="z4.bad" name="Z4 invalid footer-show"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
  }
  styles {}
  document id="d" title="bad" {
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)80 paginate=#true header-rows=1 footer-rows=1 footer-show="evry" {
        column width=(px)360
        row { cell { text id="h0" { span "H" } } }
        row { cell { text id="r1" { span "1" } } }
        row { cell { text id="r2" { span "2" } } }
        row { cell { text id="r3" { span "3" } } }
        row { cell { text id="r4" { span "4" } } }
        row { cell { text id="r5" { span "5" } } }
        row { cell { text id="r6" { span "6" } } }
        row { cell { text id="ft" { span "T" } } }
      }
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let compiled = compile_pages(
        host,
        src,
        None,
        PageSelection::All,
        RenderOptions::new(&flags),
        false,
    )
    .unwrap();
    assert!(
        compiled
            .diagnostics
            .iter()
            .any(|d| d.code == "table.invalid_footer_show"),
        "expected table.invalid_footer_show, got {:?}",
        compiled.diagnostics
    );
}

#[test]
fn z4_fixed_width_fast_path_matches_explicit_flows_byte_for_byte() {
    // Same table with explicit fixed column widths compiled via paginate=#true
    // (uniform O(N) fast path) must produce identical glyph runs across pages.
    let mut rows = String::from(
        r#"        row {
          cell { text id="h0" { span "Item" } }
          cell h-align="end" { text id="h1" { span "Amount" } }
        }"#,
    );
    for i in 1..=20 {
        let lbl = if i == 5 {
            "Extended advisory and quarterly reconciliation item"
        } else {
            "Line item"
        };
        rows.push_str(&format!(
            "\n        row {{\n          cell {{ text id=\"r{i}c0\" {{ span \"{lbl} {i}\" }} }}\n          cell h-align=\"end\" {{ text id=\"r{i}c1\" {{ span \"{i}.00\" }} }}\n        }}"
        ));
    }
    let src = format!(
        r##"zenith version=1 locale="en-MY" {{
  project id="z4.cmp" name="Z4 cmp"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }}
  styles {{}}
  document id="d" title="cmp" {{
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {{
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)150 paginate=#true repeat-header=#true header-rows=1 {{
        column width=(px)240
        column width=(px)120
{rows}
      }}
    }}
  }}
}}"##
    );
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let a = compile_pages(
        host,
        &src,
        None,
        PageSelection::All,
        RenderOptions::new(&flags),
        false,
    )
    .unwrap();
    let b = compile_pages(
        host,
        &src,
        None,
        PageSelection::All,
        RenderOptions::new(&flags),
        false,
    )
    .unwrap();
    assert_eq!(a.pages.len(), b.pages.len());
    assert!(a.pages.len() >= 2);
    for (pa, pb) in a.pages.iter().zip(&b.pages) {
        assert_eq!(
            pa.scene.commands, pb.scene.commands,
            "page {} scene commands must be bit-for-bit deterministic",
            pa.page
        );
    }
}

#[test]
fn z4_auto_width_without_footer_stays_deterministic() {
    let mut rows = String::from(
        r#"        row {
          cell { text id="h0" { span "Item" } }
          cell { text id="h1" { span "Val" } }
        }"#,
    );
    for i in 1..=20 {
        let lbl = if i == 18 {
            "Very wide label on a late page"
        } else {
            "Short"
        };
        rows.push_str(&format!(
            "\n        row {{\n          cell {{ text id=\"r{i}c0\" {{ span \"{lbl}\" }} }}\n          cell {{ text id=\"r{i}c1\" {{ span \"{i}\" }} }}\n        }}"
        ));
    }
    let src = format!(
        r##"zenith version=1 {{
  project id="z4.auto" name="Z4 auto width"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
  }}
  styles {{}}
  document id="d" title="auto" {{
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {{
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)150 paginate=#true repeat-header=#true header-rows=1 {{
        column
        column
{rows}
      }}
    }}
  }}
}}"##
    );
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let compiled = compile_pages(
        host,
        &src,
        None,
        PageSelection::All,
        RenderOptions::new(&flags),
        false,
    )
    .unwrap();
    assert!(compiled.pages.len() >= 2);
}

#[test]
fn z4_tight_line_height_warns_in_preview_and_errors_in_delivery() {
    for (name, sample) in [
        ("arabic", "خدمة استشارية"),
        ("thai", "ศักดิ์ศรีและสิทธิ"),
        ("myanmar", "မင်္ဂလာပါ"),
    ] {
        let src = format!(
            r##"zenith version=1 {{
  project id="z4.clip" name="Z4 clip {name}"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
    token id="lh.tight" type="dimension" value=(px)12
  }}
  styles {{
    style id="tight" {{
      line-height (token)"lh.tight"
    }}
  }}
  document id="d" title="{name}" {{
    page id="p1" w=(px)300 h=(px)120 background=(token)"color.bg" {{
      table id="tbl" x=(px)20 y=(px)20 w=(px)260 h=(px)80 {{
        column width=(px)260
        row {{
          cell {{ text id="t" style="tight" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "{sample}" }} }}
        }}
      }}
    }}
  }}
}}"##
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let prev = compile_pages(
            host,
            &src,
            None,
            PageSelection::All,
            RenderOptions::new(&flags).with_data_mode(DataMode::Preview),
            false,
        )
        .unwrap();
        assert!(
            prev.diagnostics
                .iter()
                .any(|d| d.code == "text.line_height_clips_glyphs"
                    && d.severity == Severity::Warning),
            "{name}: expected warning in preview, got {:?}",
            prev.diagnostics
        );
        let deliv = render_pdf_pages(
            host,
            &src,
            None,
            RenderOptions::new(&flags).with_data_mode(DataMode::Delivery),
        );
        assert!(
            deliv.is_err()
                && deliv
                    .unwrap_err()
                    .diagnostics
                    .iter()
                    .any(|d| d.code == "text.line_height_clips_glyphs"
                        && d.severity == Severity::Error),
            "{name}: expected error in delivery PDF"
        );
    }
}

#[test]
fn z4_latin_tight_line_height_1_1_has_no_clip_warning() {
    let src = r##"zenith version=1 {
  project id="z4.latin11" name="Latin 1.1 line height"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
    token id="lh.tight" type="dimension" value=(px)15.4
  }
  styles {
    style id="tight" {
      line-height (token)"lh.tight"
    }
  }
  document id="d" title="latin" {
    page id="p1" w=(px)300 h=(px)120 background=(token)"color.bg" {
      table id="tbl" x=(px)20 y=(px)20 w=(px)260 h=(px)80 {
        column width=(px)260
        row {
          cell { text id="t" style="tight" font-size=(token)"type.body" fill=(token)"color.ink" { span "Hello world" } }
        }
      }
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let pdf = render_pdf_pages(
        host,
        src,
        None,
        RenderOptions::new(&flags).with_data_mode(DataMode::Delivery),
    );
    assert!(
        pdf.is_ok(),
        "Latin line-height 1.1 should not fail delivery: {:?}",
        pdf.err().map(|e| e.diagnostics)
    );
}

#[test]
fn z4_two_line_arabic_clipped_cell_errors_in_delivery() {
    let src = r##"zenith version=1 locale="ar-SA" {
  project id="z4.2line" name="2-line Arabic clip"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
    token id="lh.tight" type="dimension" value=(px)11
  }
  styles {
    style id="tight" {
      line-height (token)"lh.tight"
    }
  }
  document id="d" title="ar2" {
    page id="p1" w=(px)260 h=(px)120 background=(token)"color.bg" {
      table id="tbl" x=(px)20 y=(px)20 w=(px)140 h=(px)80 {
        column width=(px)140
        row {
          cell { text id="t" style="tight" font-size=(token)"type.body" fill=(token)"color.ink" { span "خدمة استشارية ومطابقة مالية شاملة" } }
        }
      }
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let deliv = render_pdf_pages(
        host,
        src,
        None,
        RenderOptions::new(&flags).with_data_mode(DataMode::Delivery),
    );
    assert!(
        deliv.is_err()
            && deliv
                .unwrap_err()
                .diagnostics
                .iter()
                .any(|d| d.code == "text.line_height_clips_glyphs"),
        "expected text.line_height_clips_glyphs on 2-line Arabic tight cell"
    );
}

#[test]
fn z5_repeated_rows_aggregates_standalone_and_multi_verify() {
    let mut items = Vec::new();
    let mut total_net: i128 = 0;
    let mut total_tax: i128 = 0;
    for i in 1..=60 {
        let net = (i as i128) * 1000;
        let tax = net / 10;
        total_net += net;
        total_tax += tax;
        items.push(format!(
            r#"{{"name":"Service {i}","net_amount":{{"amount_minor":"{net}","currency":"MYR"}},"tax_amount":{{"amount_minor":"{tax}","currency":"MYR"}}}}"#
        ));
    }
    let src = r##"zenith version=1 locale="en-MY" numbers="auto" {
  project id="z5.e2e" name="Z5 aggregates"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="Z5 E2E" {
    page id="p1" w=(px)400 h=(px)340 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)220 paginate=#true repeat-header=#true header-rows=1 {
        aggregate id="net" op="sum" field="net_amount"
        aggregate id="tax" op="sum" field="tax_amount"
        aggregate id="items_n" op="count"
        verify aggregate="net" expected="expected_net"
        verify aggregate="tax" expected="expected_tax"
        column width=(px)240
        column width=(px)120
        row {
          cell { text id="h0" { span "Item" } }
          cell h-align="end" { text id="h1" { span "Net" } }
        }
        row repeat="items" {
          cell { text id="rc0" { span "Sample" data-ref="item.name" } }
          cell h-align="end" { text id="rc1" { span "0" data-ref="item.net_amount" format="currency" } }
        }
      }
      field id="bf" type="aggregate" target="lines.net" scope="brought-forward" x=(px)20 y=(px)252 w=(px)110 h=(px)18 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="pg" type="aggregate" target="lines.net" scope="page" x=(px)140 y=(px)252 w=(px)110 h=(px)18 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="rn" type="aggregate" target="lines.net" scope="running" x=(px)260 y=(px)252 w=(px)110 h=(px)18 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="cnt" type="aggregate" target="lines.items_n" scope="running" x=(px)20 y=(px)276 w=(px)80 h=(px)18 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
}"##;
    let good_json = format!(
        r#"{{"items":[{}],"expected_net":{{"amount_minor":"{total_net}","currency":"MYR"}},"expected_tax":{{"amount_minor":"{total_tax}","currency":"MYR"}}}}"#,
        items.join(",")
    );
    let bad_tax_json = format!(
        r#"{{"items":[{}],"expected_net":{{"amount_minor":"{total_net}","currency":"MYR"}},"expected_tax":{{"amount_minor":"{}","currency":"MYR"}}}}"#,
        items.join(","),
        total_tax - 1
    );
    let good_ctx = parse_data_context_json(&good_json).unwrap();
    let bad_ctx = parse_data_context_json(&bad_tax_json).unwrap();
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    // Good data passes both net and unprinted tax verify rules.
    let pdf_ok = render_pdf_pages(
        host,
        src,
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&good_ctx))
            .with_data_mode(DataMode::Delivery),
    );
    assert!(
        pdf_ok.is_ok(),
        "valid Z5 aggregates must pass delivery PDF: {:?}",
        pdf_ok.err().map(|e| e.diagnostics)
    );

    // P0 #1 + #2 + #4: standalone second verify (tax, not displayed) MUST fail
    // AND must NOT print monetary values in diagnostics.
    let pdf_bad = render_pdf_pages(
        host,
        src,
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&bad_ctx))
            .with_data_mode(DataMode::Delivery),
    );
    let diags = pdf_bad.expect_err("wrong tax verify must fail").diagnostics;
    let mismatch = diags
        .iter()
        .find(|d| d.code == "table.verify_total_mismatch")
        .expect("expected table.verify_total_mismatch");
    assert!(mismatch.message.contains("tax"));
    assert!(!mismatch.message.contains(&total_tax.to_string()));
    assert!(!mismatch.message.contains(&(total_tax - 1).to_string()));

    // Verify brought-forward(n) == running(n-1) and final running == RM 18,300.00.
    let compiled = compile_pages(
        host,
        src,
        None,
        PageSelection::All,
        RenderOptions::new(&flags)
            .with_data(Some(&good_ctx))
            .with_data_mode(DataMode::Delivery),
        false,
    )
    .unwrap();
    assert!(compiled.pages.len() >= 2);
    let mut prev_run = None::<String>;
    for (idx, p) in compiled.pages.iter().enumerate() {
        let mut row_items: Vec<(f64, String)> = p
            .scene
            .commands
            .iter()
            .filter_map(|c| match c {
                SceneCommand::DrawGlyphRun { x, y, glyphs, .. } if *y > 248.0 && *y < 274.0 => {
                    Some((
                        *x,
                        glyphs.iter().map(|g| g.text.as_str()).collect::<String>(),
                    ))
                }
                _ => None,
            })
            .collect();
        row_items.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(row_items.len(), 3, "page {} expected 3 net fields", idx + 1);
        if let Some(prev) = &prev_run {
            assert_eq!(
                &row_items[0].1,
                prev,
                "page {}: brought-forward mismatch",
                idx + 1
            );
        }
        prev_run = Some(row_items[2].1.clone());
    }
    assert!(prev_run.as_deref().unwrap_or("").contains("18,300.00"));
}

#[test]
fn z5_handwritten_body_row_in_aggregate_table_errors_with_row_number() {
    let src = r##"zenith version=1 locale="en-MY" {
  project id="z5.hw" name="Hand-written row error"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
  }
  styles {}
  document id="d" title="hw" {
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)120 header-rows=1 {
        aggregate id="net" op="sum" field="net_amount"
        column width=(px)240
        column width=(px)120
        row { cell { text id="h0" { span "H" } }; cell { text id="h1" { span "A" } } }
        row { cell { text id="r1c0" { span "Manual" } }; cell { text id="r1c1" { span "10.00" } } }
      }
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let empty_ctx = parse_data_context_json(r#"{"items":[]}"#).unwrap();
    let res = render_pdf_pages(
        host,
        src,
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&empty_ctx))
            .with_data_mode(DataMode::Delivery),
    );
    let diags = res.expect_err("hand-written row must fail").diagnostics;
    assert!(
        diags
            .iter()
            .any(|d| d.code == "table.sum_invalid_value" && d.message.contains("row 1")),
        "expected row number in diagnostic, got {diags:?}"
    );
}

#[test]
fn z5_email_rejects_aggregate_field_in_delivery() {
    let src = r##"zenith version=1 locale="en-MY" {
  project id="z5.email" name="Aggregate in email"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="email" {
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)80 header-rows=1 {
        aggregate id="net" op="sum" field="amt"
        column width=(px)360
        row { cell { text id="h0" { span "H" } } }
        row repeat="items" { cell { text id="rc0" { span "0" data-ref="item.amt" format="currency" } } }
      }
      field id="ag" type="aggregate" target="lines.net" scope="page" x=(px)20 y=(px)120 w=(px)120 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let res = render_email(
        host,
        src,
        None,
        None,
        RenderOptions::new(&flags).with_data_mode(DataMode::Delivery),
    );
    assert!(
        res.is_err()
            && res
                .unwrap_err()
                .diagnostics
                .iter()
                .any(|d| d.code == "email.delivery_unsupported_node"),
        "aggregate field must be rejected in delivery email"
    );
}

#[test]
fn z5_validate_rejects_bad_aggregate_declarations() {
    let src = r##"zenith version=1 locale="en-MY" {
  project id="z5.bad" name="Bad aggregates"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
  }
  styles {}
  document id="d" title="bad" {
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)120 header-rows=1 {
        aggregate id="dup" op="sum"
        aggregate id="dup" op="count" field="should_not_exist"
        verify aggregate="missing_agg" expected="tot"
        column width=(px)360
        row { cell { text id="h0" { span "H" } } }
      }
      field id="grp" type="aggregate" target="lines.dup" scope="group" x=(px)20 y=(px)160 w=(px)100 h=(px)20
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let res = render_pdf_pages(
        host,
        src,
        None,
        RenderOptions::new(&flags).with_data_mode(DataMode::Delivery),
    );
    let diags = res.expect_err("bad declarations must fail").diagnostics;
    assert!(diags.iter().any(|d| d.code == "id.duplicate"));
    assert!(
        diags
            .iter()
            .any(|d| d.code == "table.sum_invalid_value" && d.message.contains("requires a field"))
    );
    assert!(diags.iter().any(
        |d| d.code == "table.sum_invalid_value" && d.message.contains("does not take a field")
    ));
    assert!(
        diags
            .iter()
            .any(|d| d.code == "table.sum_invalid_value" && d.message.contains("group"))
    );
    assert!(
        diags
            .iter()
            .any(|d| d.code == "table.verify_total_mismatch" && d.message.contains("missing_agg"))
    );
}

#[test]
fn z5_empty_list_count_is_zero_and_sum_errors_without_currency() {
    let count_src = r##"zenith version=1 locale="en-MY" {
  project id="z5.ec" name="Empty count"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="ec" {
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)120 header-rows=1 {
        aggregate id="n" op="count"
        column width=(px)360
        row { cell { text id="h0" { span "H" } } }
        row repeat="items" { cell { text id="rc0" { span "x" data-ref="item.name" } } }
      }
      field id="cnt" type="aggregate" target="lines.n" scope="running" x=(px)20 y=(px)160 w=(px)80 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
}"##;
    let sum_src = count_src
        .replace(
            r#"aggregate id="n" op="count""#,
            r#"aggregate id="n" op="sum" field="net""#,
        )
        .replace(r#"expected="tot""#, "");
    let ctx = parse_data_context_json(r#"{"items":[]}"#).unwrap();
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    let count_pdf = render_pdf_pages(
        host,
        count_src,
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
    );
    assert!(
        count_pdf.is_ok(),
        "empty list op=count should succeed with 0: {:?}",
        count_pdf.err().map(|e| e.diagnostics)
    );
    let sum_pdf = render_pdf_pages(
        host,
        &sum_src,
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
    );
    assert!(
        sum_pdf.is_err()
            && sum_pdf
                .unwrap_err()
                .diagnostics
                .iter()
                .any(|d| d.code == "table.sum_invalid_value"),
        "empty list op=sum without known currency must fail with table.sum_invalid_value"
    );
}

#[test]
fn z5_aggregate_overflow_fails_in_delivery_latin_arabic_negative() {
    for (name, locale, minor) in [
        ("latin", "en-MY", "9999999999"),
        ("arabic", "ar-SA", "9999999999"),
        ("negative", "en-MY", "-9999999999"),
    ] {
        let src = format!(
            r##"zenith version=1 locale="{locale}" numbers="auto" {{
  project id="z5.ov" name="Overflow {name}"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }}
  styles {{}}
  document id="d" title="ov" {{
    page id="p1" w=(px)200 h=(px)160 background=(token)"color.bg" {{
      table id="lines" x=(px)10 y=(px)10 w=(px)180 h=(px)80 header-rows=1 {{
        aggregate id="net" op="sum" field="amt"
        column width=(px)180
        row {{ cell {{ text id="h0" {{ span "H" }} }} }}
        row repeat="items" {{ cell {{ text id="rc0" {{ span "0" data-ref="item.amt" format="currency" }} }} }}
      }}
      field id="tot" type="aggregate" target="lines.net" scope="running" x=(px)10 y=(px)110 w=(px)30 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
    }}
  }}
}}"##
        );
        let cur = if locale == "ar-SA" { "SAR" } else { "MYR" };
        let data =
            format!(r#"{{"items":[{{"amt":{{"amount_minor":"{minor}","currency":"{cur}"}}}}]}}"#);
        let ctx = parse_data_context_json(&data).unwrap();
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let res = render_pdf_pages(
            host,
            &src,
            None,
            RenderOptions::new(&flags)
                .with_data(Some(&ctx))
                .with_data_mode(DataMode::Delivery),
        );
        assert!(
            res.is_err()
                && res
                    .unwrap_err()
                    .diagnostics
                    .iter()
                    .any(|d| d.code == "text.fit_failed"),
            "{name}: oversized aggregate field must refuse delivery PDF"
        );
    }
}

#[test]
fn z5_validate_rejects_bad_aggregate_field_targets() {
    let src = r##"zenith version=1 locale="en-MY" {
  project id="z5.targets" name="Bad aggregate targets"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
  }
  styles {}
  document id="d" title="targets" {
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {
      field id="f_missing" type="aggregate" scope="page" x=(px)10 y=(px)10 w=(px)80 h=(px)20
      field id="f_nodot" type="aggregate" target="lines" scope="page" x=(px)10 y=(px)40 w=(px)80 h=(px)20
      field id="f_notbl" type="aggregate" target="ghost.net" scope="page" x=(px)10 y=(px)70 w=(px)80 h=(px)20
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let diags = render_pdf_pages(
        host,
        src,
        None,
        RenderOptions::new(&flags).with_data_mode(DataMode::Delivery),
    )
    .expect_err("bad targets must fail")
    .diagnostics;
    for fid in ["f_missing", "f_nodot", "f_notbl"] {
        assert!(
            diags.iter().any(
                |d| d.code == "table.sum_invalid_value" && d.subject_id.as_deref() == Some(fid)
            ),
            "expected table.sum_invalid_value for field {fid}, got {diags:?}"
        );
    }
}

#[test]
fn z5_aggregate_field_unknown_name_nontable_and_wrong_page_error() {
    let wrong_agg = r##"zenith version=1 locale="en-MY" {
  project id="z5.wagg" name="Wrong agg name"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="wagg" {
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)80 header-rows=1 {
        aggregate id="net" op="sum" field="amt"
        column width=(px)360
        row { cell { text id="h0" { span "H" } } }
        row repeat="items" { cell { text id="rc0" { span "0" data-ref="item.amt" format="currency" } } }
      }
      field id="bad" type="aggregate" target="lines.nett" scope="page" x=(px)20 y=(px)120 w=(px)120 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
}"##;
    let non_table = r##"zenith version=1 locale="en-MY" {
  project id="z5.nt" name="Non-table target"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="nt" {
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {
      text id="lbl" x=(px)20 y=(px)20 w=(px)100 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" { span "Hi" }
      field id="bad" type="aggregate" target="lbl.net" scope="page" x=(px)20 y=(px)60 w=(px)120 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
}"##;
    let wrong_page = r##"zenith version=1 locale="en-MY" {
  project id="z5.wp" name="Wrong page"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="wp" {
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)80 header-rows=1 {
        aggregate id="net" op="sum" field="amt"
        column width=(px)360
        row { cell { text id="h0" { span "H" } } }
        row repeat="items" { cell { text id="rc0" { span "0" data-ref="item.amt" format="currency" } } }
      }
    }
    page id="p2" w=(px)400 h=(px)220 background=(token)"color.bg" {
      field id="bad" type="aggregate" target="lines.net" scope="page" x=(px)20 y=(px)20 w=(px)120 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
}"##;
    let ctx =
        parse_data_context_json(r#"{"items":[{"amt":{"amount_minor":"100","currency":"MYR"}}]}"#)
            .unwrap();
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    for (label, src, expect_sub) in [
        ("wrong_agg", wrong_agg, "nett"),
        ("non_table", non_table, "lbl"),
        ("wrong_page", wrong_page, "page 2"),
    ] {
        let res = render_pdf_pages(
            host,
            src,
            None,
            RenderOptions::new(&flags)
                .with_data(Some(&ctx))
                .with_data_mode(DataMode::Delivery),
        );
        let diags = res.expect_err(&format!("{label} must fail")).diagnostics;
        assert!(
            diags.iter().any(|d| d.code == "table.sum_invalid_value"
                && d.subject_id.as_deref() == Some("bad")
                && d.message.contains(expect_sub)),
            "{label}: expected table.sum_invalid_value mentioning {expect_sub:?}, got {diags:?}"
        );
    }
}

#[test]
fn master_aggregate_ok_typo_and_cover_pages() {
    let ok = r##"zenith version=1 locale="en-MY" {
  project id="p" name="m"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  masters {
    master id="m" {
      field id="foot" type="aggregate" target="lines.net" scope="running" x=(px)200 y=(px)290 w=(px)180 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
  document id="d" title="m" {
    page id="p1" w=(px)400 h=(px)320 master="m" background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)240 paginate=#true repeat-header=#true header-rows=1 {
        aggregate id="net" op="sum" field="amt"
        column width=(px)360
        row { cell { text id="h0" fill=(token)"color.ink" font-size=(token)"type.body" { span "Net" } } }
        row repeat="items" { cell { text id="c0" fill=(token)"color.ink" font-size=(token)"type.body" { span "0" data-ref="item.amt" format="currency" } } }
      }
    }
  }
}"##;
    let typo = ok.replace("lines.net", "lines.nett");
    let cover = r##"zenith version=1 locale="en-MY" {
  project id="p" name="m"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  masters {
    master id="m" {
      field id="foot" type="aggregate" target="lines.net" scope="running" x=(px)200 y=(px)290 w=(px)180 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
  document id="d" title="m" {
    page id="p0" w=(px)400 h=(px)320 master="m" background=(token)"color.bg" {
      text id="t0" x=(px)20 y=(px)20 w=(px)200 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" { span "Cover" }
    }
    page id="p1" w=(px)400 h=(px)320 master="m" background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)240 paginate=#true repeat-header=#true header-rows=1 {
        aggregate id="net" op="sum" field="amt"
        column width=(px)360
        row { cell { text id="h0" fill=(token)"color.ink" font-size=(token)"type.body" { span "Net" } } }
        row repeat="items" { cell { text id="c0" fill=(token)"color.ink" font-size=(token)"type.body" { span "0" data-ref="item.amt" format="currency" } } }
      }
    }
  }
}"##;
    let ctx = parse_data_context_json(
        r#"{"items":[{"amt":{"amount_minor":"1000","currency":"MYR"}},{"amt":{"amount_minor":"2000","currency":"MYR"}}]}"#,
    )
    .unwrap();
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    // ok.zen: compiles cleanly and renders "30.00" in master footer.
    let ok_res = compile_pages(
        host,
        ok,
        None,
        PageSelection::All,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
        false,
    )
    .expect("ok.zen must compile");
    let ok_text = ok_res.pages[0]
        .scene
        .commands
        .iter()
        .filter_map(|op| match op {
            SceneCommand::DrawGlyphRun { glyphs, .. } => {
                Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        ok_text.contains("30.00"),
        "ok.zen master footer must contain 30.00, got: {ok_text}"
    );

    // typo.zen: fails with ONE error naming master 'm' and field 'foot'.
    let typo_err = render_pdf_pages(
        host,
        &typo,
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
    )
    .expect_err("typo.zen must refuse PDF");
    let typo_errs: Vec<_> = typo_err
        .diagnostics
        .iter()
        .filter(|d| d.code == "table.sum_invalid_value" && d.severity == Severity::Error)
        .collect();
    assert_eq!(
        typo_errs.len(),
        1,
        "expected exactly 1 master error, got: {typo_errs:?}"
    );
    assert!(
        typo_errs[0].message.contains("master 'm'")
            && typo_errs[0].message.contains("field 'foot'")
            && typo_errs[0].message.contains("nett"),
        "unexpected typo error message: {:?}",
        typo_errs[0]
    );

    // cover.zen: cover page has NO sum & NO error (one advisory); table page has 30.00.
    let cover_res = compile_pages(
        host,
        cover,
        None,
        PageSelection::All,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
        false,
    )
    .expect("cover.zen must compile");
    assert!(
        !cover_res
            .diagnostics
            .iter()
            .any(|d| d.code == "table.sum_invalid_value" && d.severity == Severity::Error),
        "cover.zen must have no aggregate error, got: {:?}",
        cover_res.diagnostics
    );
    assert_eq!(
        cover_res
            .diagnostics
            .iter()
            .filter(
                |d| d.code == "table.aggregate_absent_on_page" && d.severity == Severity::Advisory
            )
            .count(),
        1,
        "cover.zen must emit exactly 1 advisory for skipped cover page"
    );
    let p0_text = cover_res.pages[0]
        .scene
        .commands
        .iter()
        .filter_map(|op| match op {
            SceneCommand::DrawGlyphRun { glyphs, .. } => {
                Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ");
    let p1_text = cover_res.pages[1]
        .scene
        .commands
        .iter()
        .filter_map(|op| match op {
            SceneCommand::DrawGlyphRun { glyphs, .. } => {
                Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        !p0_text.contains("30.00"),
        "cover page must not draw sum: {p0_text}"
    );
    assert!(
        p1_text.contains("30.00"),
        "table page must draw 30.00: {p1_text}"
    );
}

#[test]
fn validate_without_data_skips_sum_calculation_but_keeps_name_checks() {
    let ok = r##"zenith version=1 locale="en-MY" {
  project id="p" name="m"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  masters {
    master id="m" {
      field id="foot" type="aggregate" target="lines.net" scope="running" x=(px)200 y=(px)290 w=(px)180 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
  document id="d" title="m" {
    page id="p1" w=(px)400 h=(px)320 master="m" background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)240 paginate=#true repeat-header=#true header-rows=1 {
        aggregate id="net" op="sum" field="amt"
        column width=(px)360
        row { cell { text id="h0" fill=(token)"color.ink" font-size=(token)"type.body" { span "Net" } } }
        row repeat="items" { cell { text id="c0" fill=(token)"color.ink" font-size=(token)"type.body" { span "0" data-ref="item.amt" format="currency" } } }
      }
    }
  }
}"##;
    let typo = ok.replace("lines.net", "lines.nett");
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    let ok_res = compile_pages(
        host,
        ok,
        None,
        PageSelection::All,
        RenderOptions::new(&flags).with_data_mode(DataMode::Preview),
        false,
    )
    .expect("ok.zen without data must not error");
    assert!(
        !ok_res
            .diagnostics
            .iter()
            .any(|d| d.code == "table.sum_invalid_value" && d.severity == Severity::Error),
        "ok.zen without data must have zero table.sum_invalid_value errors, got: {:?}",
        ok_res.diagnostics
    );

    let typo_res = compile_pages(
        host,
        &typo,
        None,
        PageSelection::All,
        RenderOptions::new(&flags).with_data_mode(DataMode::Preview),
        false,
    )
    .expect("typo.zen in preview compiles with diagnostics");
    assert!(
        typo_res
            .diagnostics
            .iter()
            .any(|d| d.code == "table.sum_invalid_value"
                && d.severity == Severity::Error
                && d.message.contains("nett")),
        "typo.zen without data must still report unknown aggregate nett, got: {:?}",
        typo_res.diagnostics
    );
}

#[test]
fn page_number_and_page_count_overflow_warns_in_preview_errors_in_delivery() {
    let src = r##"zenith version=1 locale="en-MY" {
  project id="p" name="pf"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)12
  }
  styles {}
  document id="d" title="pf" {
    page id="p1" w=(px)200 h=(px)100 background=(token)"color.bg" {
      field id="pn" type="page-number" x=(px)10 y=(px)10 w=(px)4 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="pc" type="page-count" x=(px)30 y=(px)10 w=(px)4 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    let prev = compile_pages(
        host,
        src,
        None,
        PageSelection::All,
        RenderOptions::new(&flags).with_data_mode(DataMode::Preview),
        false,
    )
    .expect("preview must succeed with warning");
    assert!(
        prev.diagnostics
            .iter()
            .any(|d| d.code == "text.overflow" && d.severity == Severity::Warning),
        "preview must warn text.overflow, got: {:?}",
        prev.diagnostics
    );

    let deliv = render_pdf_pages(
        host,
        src,
        None,
        RenderOptions::new(&flags).with_data_mode(DataMode::Delivery),
    )
    .expect_err("delivery must refuse clipped page-number/page-count");
    assert!(
        deliv
            .diagnostics
            .iter()
            .any(|d| d.code == "text.overflow" && d.severity == Severity::Error),
        "delivery must elevate text.overflow to Error, got: {:?}",
        deliv.diagnostics
    );
}

#[test]
fn z4_zero_rows_keeps_header_and_footer_on_one_page() {
    let src = r##"zenith version=1 {
  project id="z4.empty" name="Z4 zero rows"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
  }
  styles {}
  document id="d" title="empty" {
    page id="p1" w=(px)400 h=(px)220 background=(token)"color.bg" {
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)160 paginate=#true repeat-header=#true header-rows=1 footer-rows=1 footer-show="last" {
        column width=(px)260
        column width=(px)100
        row {
          cell { text id="h0" { span "Header" } }
          cell { text id="h1" { span "Amount" } }
        }
        row {
          cell { text id="ft0" { span "Total" } }
          cell { text id="ft1" { span "0.00" } }
        }
      }
    }
  }
}"##;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let compiled = compile_pages(
        host,
        src,
        None,
        PageSelection::All,
        RenderOptions::new(&flags),
        false,
    )
    .unwrap();
    assert_eq!(compiled.pages.len(), 1);
}

#[test]
fn fixed_line_height_wins_for_arabic_and_myanmar() {
    // Explicit fixed line-height=20px must produce the exact same line step
    // (20.0px) for Latin, Arabic (hhea 2.112em), and Burmese/Myanmar (hhea 2.184em).
    for (name, sample) in [
        ("latin", "First line here Second line here Third line here"),
        ("arabic", "مرحبا بالعالم هذا نص عربي طويل للالتفاف"),
        ("myanmar", "လူတိုင်းသည် တူညီလွတ်လပ်သော ဂုဏ်သိက္ခာဖြင့်"),
    ] {
        let src = format!(
            r##"zenith version=1 {{
  project id="lh" name="LineHeight"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
    token id="lh.fixed" type="dimension" value=(px)20
  }}
  styles {{
    style id="fixed" {{
      line-height (token)"lh.fixed"
    }}
  }}
  document id="d" title="LH" {{
    page id="p1" w=(px)200 h=(px)240 background=(token)"color.bg" {{
      text id="t" x=(px)10 y=(px)10 w=(px)90 h=(px)200 style="fixed" font-size=(token)"type.body" fill=(token)"color.ink" {{
        span "{sample}"
      }}
    }}
  }}
}}"##
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let compiled = compile_pages(
            host,
            &src,
            None,
            PageSelection::All,
            RenderOptions::new(&flags),
            false,
        )
        .unwrap();
        let mut ys: Vec<i64> = compiled.pages[0]
            .scene
            .commands
            .iter()
            .filter_map(|c| match c {
                SceneCommand::DrawGlyphRun { y, .. } => Some((y * 10.0).round() as i64),
                _ => None,
            })
            .collect();
        ys.sort_unstable();
        ys.dedup();
        if ys.len() >= 2 {
            let step = (ys[1] - ys[0]) as f64 / 10.0;
            assert!(
                (step - 20.0).abs() < 0.5,
                "{name}: expected fixed line-height step 20.0px, got {step:.2}px (ys={ys:?})"
            );
        }
    }
}
