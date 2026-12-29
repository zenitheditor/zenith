//! Contract tests `contract_01_...` through `contract_11_...`.
//!
//! **RED HERE = YOU BREAK HOST APPLICATIONS.**
//! Every test exercises only the public API of `zenith-core` and `zenith-pipeline`.

use zenith_core::{DataMode, Severity};
use zenith_pipeline::Host;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::policy::PolicyFlags;
use zenith_pipeline::render::{
    PageSelection, RenderLimits, RenderOptions, compile_pages, render_email, render_pdf_pages,
};
use zenith_scene::SceneCommand;

fn invoice_template() -> &'static str {
    r##"zenith version=1 locale="en-MY" {
  project id="contract.inv" name="Invoice"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  masters {
    master id="m" {
      field id="f_bf" type="aggregate" target="lines.net" scope="brought-forward" x=(px)40 y=(px)275 w=(px)140 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="f_pg" type="aggregate" target="lines.net" scope="page" x=(px)200 y=(px)275 w=(px)140 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="f_rn" type="aggregate" target="lines.net" scope="running" x=(px)360 y=(px)275 w=(px)140 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
  document id="d" title="Invoice" {
    page id="p1" w=(px)540 h=(px)320 master="m" background=(token)"color.bg" {
      table id="lines" x=(px)40 y=(px)30 w=(px)460 h=(px)220 paginate=#true repeat-header=#true header-rows=1 {
        aggregate id="net" op="sum" field="amt"
        verify aggregate="net" expected="total"
        column width=(px)300
        column width=(px)160
        row {
          cell { text id="h0" font-size=(token)"type.body" fill=(token)"color.ink" { span "Item" } }
          cell { text id="h1" font-size=(token)"type.body" fill=(token)"color.ink" { span "Amount" } }
        }
        row repeat="items" {
          cell { text id="c0" font-size=(token)"type.body" fill=(token)"color.ink" { span "Item" data-ref="item.name" } }
          cell { text id="c1" font-size=(token)"type.body" fill=(token)"color.ink" align="end" { span "0" data-ref="item.amt" format="currency" } }
        }
      }
    }
  }
}"##
}

fn invoice_json(n: usize) -> String {
    let mut s = String::from(r#"{"items":["#);
    let mut total = 0u64;
    for i in 1..=n {
        if i > 1 {
            s.push(',');
        }
        let minor = (i as u64) * 1000;
        total += minor;
        s.push_str(&format!(
            r#"{{"name":"Line {i}","amt":{{"amount_minor":"{minor}","currency":"MYR"}}}}"#
        ));
    }
    s.push_str(&format!(
        r#"],"total":{{"amount_minor":"{total}","currency":"MYR"}}}}"#
    ));
    s
}

fn page_texts(compiled: &zenith_pipeline::CompiledPages, idx: usize) -> String {
    compiled.pages[idx]
        .scene
        .commands
        .iter()
        .filter_map(|cmd| match cmd {
            SceneCommand::DrawGlyphRun { glyphs, .. } => {
                Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn contract_01_same_input_produces_identical_pdf_bytes() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let ctx = parse_data_context_json(&invoice_json(12)).unwrap();

    let a = render_pdf_pages(
        host,
        invoice_template(),
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
    )
    .unwrap();
    let b = render_pdf_pages(
        host,
        invoice_template(),
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
    )
    .unwrap();
    assert_eq!(a.pdf, b.pdf);
}

#[test]
fn contract_02_delivery_rejects_missing_and_unknown_data() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let bad_ctx = parse_data_context_json(r#"{"items":[{"name":"Only name"}]}"#).unwrap();

    let err = render_pdf_pages(
        host,
        invoice_template(),
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&bad_ctx))
            .with_data_mode(DataMode::Delivery),
    )
    .expect_err("Delivery must refuse missing bound field");
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    );
}

#[test]
fn contract_03_verify_mismatch_refuses_pdf() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let ctx = parse_data_context_json(
        r#"{"items":[{"name":"A","amt":{"amount_minor":"1000","currency":"MYR"}}],"total":{"amount_minor":"999","currency":"MYR"}}"#,
    )
    .unwrap();

    let err = render_pdf_pages(
        host,
        invoice_template(),
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
    )
    .expect_err("mismatched verify total must refuse PDF");
    let diag = err
        .diagnostics
        .iter()
        .find(|d| d.code == "table.verify_total_mismatch")
        .expect("must emit table.verify_total_mismatch");
    assert!(!diag.message.contains("1000") && !diag.message.contains("999"));
}

#[test]
fn contract_04_multipage_table_headers_and_carried_sums() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let ctx = parse_data_context_json(&invoice_json(30)).unwrap();

    let compiled = compile_pages(
        host,
        invoice_template(),
        None,
        PageSelection::All,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
        false,
    )
    .unwrap();
    assert!(compiled.pages.len() >= 2);
    for p in 0..compiled.pages.len() {
        let t = page_texts(&compiled, p);
        assert!(
            t.contains("Item") && t.contains("Amount"),
            "header missing on page {p}: {t}"
        );
    }
    let last = page_texts(&compiled, compiled.pages.len() - 1);
    assert!(
        last.contains("4,650.00"),
        "final total missing on last page: {last}"
    );
}

#[test]
fn contract_05_render_page_limit_enforced() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let ctx = parse_data_context_json(&invoice_json(30)).unwrap();
    let limits = RenderLimits {
        max_pages: Some(1),
        ..RenderLimits::default()
    };

    let err = render_pdf_pages(
        host,
        invoice_template(),
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery)
            .with_limits(limits),
    )
    .expect_err("document exceeding max_pages must fail");
    assert!(
        err.message.contains("page") || err.diagnostics.iter().any(|d| d.code.contains("limit")),
        "unexpected limit error: {err:?}"
    );
}

struct ContractClock(std::sync::atomic::AtomicU64);

impl zenith_pipeline::Clock for ContractClock {
    fn now(&self) -> std::time::Duration {
        let ms = self.0.fetch_add(100, std::sync::atomic::Ordering::SeqCst);
        std::time::Duration::from_millis(ms)
    }
}

#[test]
fn contract_05_render_time_and_memory_limits_enforced() {
    let fs = MemFs::new();
    let flags = PolicyFlags::default();
    let ctx = parse_data_context_json(&invoice_json(30)).unwrap();

    // Timeout without a host clock must fail with render.clock_missing.
    let err = render_pdf_pages(
        Host::new(&fs, &NoConfig),
        invoice_template(),
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery)
            .with_limits(RenderLimits::default().with_timeout(std::time::Duration::from_secs(5))),
    )
    .expect_err("timeout without clock must fail");
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "render.clock_missing"),
        "expected render.clock_missing, got {:?}",
        err.diagnostics
    );

    // Expired clock must fail with render.limit_exceeded.
    let clock = ContractClock(std::sync::atomic::AtomicU64::new(0));
    let err = render_pdf_pages(
        Host::new(&fs, &NoConfig).with_clock(&clock),
        invoice_template(),
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery)
            .with_limits(
                RenderLimits::default().with_timeout(std::time::Duration::from_millis(10)),
            ),
    )
    .expect_err("expired clock must fail");
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "render.limit_exceeded"),
        "expected render.limit_exceeded, got {:?}",
        err.diagnostics
    );

    // Tiny memory cap must fail with render.limit_exceeded.
    let err = render_pdf_pages(
        Host::new(&fs, &NoConfig),
        invoice_template(),
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery)
            .with_limits(RenderLimits {
                max_pages: None,
                max_memory_bytes: Some(16),
                timeout: None,
            }),
    )
    .expect_err("tiny memory cap must fail");
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "render.limit_exceeded"),
        "expected render.limit_exceeded, got {:?}",
        err.diagnostics
    );
}

#[test]
fn contract_06_no_io_outside_host_traits() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let src = r##"zenith version=1 {
  project id="p" name="io"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
  }
  styles {}
  assets {
    image id="missing" src="does-not-exist.png"
  }
  document id="d" title="io" {
    page id="p1" w=(px)100 h=(px)100 background=(token)"color.bg" {
      image id="img" asset="missing" x=(px)0 y=(px)0 w=(px)10 h=(px)10
    }
  }
}"##;
    let res = render_pdf_pages(
        host,
        src,
        Some(std::path::Path::new("/nonexistent-host-root")),
        RenderOptions::new(&flags),
    );
    assert!(
        res.is_err()
            || res
                .unwrap()
                .diagnostics
                .iter()
                .any(|d| d.code.starts_with("asset.")),
        "missing asset must be reported through host fs without falling through"
    );
}

#[test]
fn contract_07_concurrent_renders_do_not_leak_data() {
    let handles: Vec<_> = (0..32usize)
        .map(|i| {
            std::thread::spawn(move || {
                let fs = MemFs::new();
                let host = Host::new(&fs, &NoConfig);
                let flags = PolicyFlags::default();
                let marker = format!("UNIQUE_ROW_MARKER_{i:02}");
                let json = format!(
                    r#"{{"items":[{{"name":"{marker}","amt":{{"amount_minor":"{}","currency":"MYR"}}}}],"total":{{"amount_minor":"{}","currency":"MYR"}}}}"#,
                    (i + 1) * 100,
                    (i + 1) * 100
                );
                let ctx = parse_data_context_json(&json).unwrap();
                let compiled = compile_pages(
                    host,
                    invoice_template(),
                    None,
                    PageSelection::All,
                    RenderOptions::new(&flags)
                        .with_data(Some(&ctx))
                        .with_data_mode(DataMode::Delivery),
                    false,
                )
                .unwrap();
                let text = page_texts(&compiled, 0);
                assert!(text.contains(&marker), "missing own marker {marker}");
                for other in 0..32usize {
                    if other != i {
                        let foreign = format!("UNIQUE_ROW_MARKER_{other:02}");
                        assert!(!text.contains(&foreign), "leaked {foreign} into {i}");
                    }
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}

#[test]
fn contract_07_shared_prepared_template_does_not_leak_data() {
    use std::sync::Arc;
    use zenith_pipeline::prepare_template;

    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let prepared =
        Arc::new(prepare_template(host, invoice_template(), None, &flags).expect("prepare"));

    // Build sequential expected outputs for each thread index.
    let expected: Vec<String> = (0..32usize)
        .map(|i| {
            let marker = format!("UNIQUE_SHARED_MARKER_{i:02}");
            let json = format!(
                r#"{{"items":[{{"name":"{marker}","amt":{{"amount_minor":"{}","currency":"MYR"}}}}],"total":{{"amount_minor":"{}","currency":"MYR"}}}}"#,
                (i + 1) * 100,
                (i + 1) * 100
            );
            let ctx = parse_data_context_json(&json).unwrap();
            let compiled = compile_pages(
                host,
                invoice_template(),
                None,
                PageSelection::All,
                RenderOptions::new(&flags)
                    .with_data(Some(&ctx))
                    .with_data_mode(DataMode::Delivery),
                false,
            )
            .unwrap();
            compiled.pages[0].scene.to_json().unwrap()
        })
        .collect();

    let handles: Vec<_> = (0..32usize)
        .map(|i| {
            let shared = Arc::clone(&prepared);
            let want = expected[i].clone();
            std::thread::spawn(move || {
                let fs = MemFs::new();
                let host = Host::new(&fs, &NoConfig);
                let flags = PolicyFlags::default();
                let marker = format!("UNIQUE_SHARED_MARKER_{i:02}");
                let json = format!(
                    r#"{{"items":[{{"name":"{marker}","amt":{{"amount_minor":"{}","currency":"MYR"}}}}],"total":{{"amount_minor":"{}","currency":"MYR"}}}}"#,
                    (i + 1) * 100,
                    (i + 1) * 100
                );
                let ctx = parse_data_context_json(&json).unwrap();
                let compiled = compile_pages(
                    host,
                    invoice_template(),
                    None,
                    PageSelection::All,
                    RenderOptions::new(&flags)
                        .with_data(Some(&ctx))
                        .with_data_mode(DataMode::Delivery)
                        .with_prepared(Some(&shared)),
                    false,
                )
                .unwrap();
                let text = page_texts(&compiled, 0);
                assert!(text.contains(&marker), "missing own marker {marker}");
                for other in 0..32usize {
                    if other != i {
                        let foreign = format!("UNIQUE_SHARED_MARKER_{other:02}");
                        assert!(!text.contains(&foreign), "leaked {foreign} into {i}");
                    }
                }
                assert_eq!(compiled.pages[0].scene.to_json().unwrap(), want);
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}

#[test]
fn contract_08_multilingual_rtl_and_missing_glyph_error() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let src = r##"zenith version=1 locale="ar-SA" {
  project id="p" name="ar"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)12
  }
  styles {}
  document id="d" title="ar" {
    page id="p1" w=(px)200 h=(px)100 background=(token)"color.bg" {
      text id="t1" x=(px)10 y=(px)10 w=(px)180 h=(px)40 font-size=(token)"type.body" fill=(token)"color.ink" { span "فاتورة" }
    }
  }
}"##;
    let pdf = render_pdf_pages(
        host,
        src,
        None,
        RenderOptions::new(&flags).with_data_mode(DataMode::Delivery),
    )
    .unwrap();
    assert!(pdf.pdf.windows(13).any(|w| w == b"/Lang (ar-SA)"));

    let missing_glyph = src.replace("فاتورة", "𐐷");
    let err = render_pdf_pages(
        host,
        &missing_glyph,
        None,
        RenderOptions::new(&flags).with_data_mode(DataMode::Delivery),
    )
    .expect_err("missing glyph in Delivery must fail");
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "font.glyph_missing")
    );
}

#[test]
fn contract_09_email_output_from_same_template() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let src = r##"zenith version=1 locale="en-MY" {
  project id="p" name="mail"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)12
  }
  styles {}
  document id="d" title="Receipt" {
    page id="p1" w=(px)400 h=(px)200 background=(token)"color.bg" {
      text id="t1" x=(px)10 y=(px)10 w=(px)300 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" { span "Hello" data-ref="greeting" }
    }
  }
}"##;
    let ctx = parse_data_context_json(r#"{"greeting":"World"}"#).unwrap();
    let email = render_email(
        host,
        src,
        None,
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
    )
    .unwrap();
    let html = String::from_utf8_lossy(&email.html);
    let text = String::from_utf8_lossy(&email.text);
    assert!(html.contains("World"));
    assert!(text.contains("World"));
}

#[test]
fn contract_10_errors_use_stable_codes() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let bad = invoice_template().replace("lines.net", "lines.does_not_exist");
    let ctx = parse_data_context_json(&invoice_json(2)).unwrap();

    let err = render_pdf_pages(
        host,
        &bad,
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
    )
    .expect_err("unknown aggregate must fail");
    let diag = err
        .diagnostics
        .iter()
        .find(|d| d.severity == Severity::Error)
        .unwrap();
    assert!(
        diag.code.contains('.'),
        "expected namespace.event code, got {}",
        diag.code
    );
    assert_eq!(diag.code, "table.sum_invalid_value");
}

#[test]
fn contract_11_table_pagination_is_linear_in_rows() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let ctx_small = parse_data_context_json(&invoice_json(50)).unwrap();
    let ctx_large = parse_data_context_json(&invoice_json(250)).unwrap();

    let small = render_pdf_pages(
        host,
        invoice_template(),
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx_small))
            .with_data_mode(DataMode::Delivery),
    )
    .unwrap();
    let large = render_pdf_pages(
        host,
        invoice_template(),
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx_large))
            .with_data_mode(DataMode::Delivery),
    )
    .unwrap();
    // 5x rows must stay well under 7x PDF bytes (linear, not quadratic).
    assert!(
        large.pdf.len() <= small.pdf.len() * 7,
        "PDF grew superlinearly: 50r={}B vs 250r={}B",
        small.pdf.len(),
        large.pdf.len()
    );
}

#[test]
fn contract_04_group_subtotals_across_pages() {
    let src = r##"zenith version=1 locale="en-MY" {
  project id="c04.groups" name="Group subtotals"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
    token id="space.zero" type="dimension" value=(px)0
  }
  styles {}
  document id="d" title="Contract 04" {
    page id="p1" w=(px)400 h=(px)300 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)120 gap=(token)"space.zero" cell-padding=(token)"space.zero" paginate=#true header-rows=1 footer-rows=1 {
        aggregate id="net" op="sum" field="net_amount"
        column width=(px)180
        column width=(px)180
        row {
          cell { rect id="h_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg"; text id="h_l" font-size=(token)"type.body" fill=(token)"color.ink" { span "HDR" } }
          cell { text id="h_a" font-size=(token)"type.body" fill=(token)"color.ink" { span "AMT" } }
        }
        row group-header="items" {
          cell colspan=2 { rect id="gh_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg"; text id="gh_l" font-size=(token)"type.body" fill=(token)"color.ink" { span "D" data-ref="item.dept" } }
        }
        row repeat="items" group-by="dept" {
          cell { rect id="r_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg"; text id="r_l" font-size=(token)"type.body" fill=(token)"color.ink" { span "I" data-ref="item.name" } }
          cell { text id="r_a" font-size=(token)"type.body" fill=(token)"color.ink" { span "0" data-ref="item.net_amount" } }
        }
        row group-footer="items" {
          cell { rect id="gf_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg"; text id="gf_l" font-size=(token)"type.body" fill=(token)"color.ink" { span "SUB" } }
          cell { field id="gf_s" type="aggregate" target="lines.net" scope="group" x=(px)0 y=(px)0 w=(px)160 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" }
        }
        row {
          cell { rect id="ft_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg"; text id="ft_l" font-size=(token)"type.body" fill=(token)"color.ink" { span "GRAND" } }
          cell { field id="ft_s" type="aggregate" target="lines.net" scope="running" x=(px)0 y=(px)0 w=(px)160 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink" }
        }
      }
    }
  }
}"##;
    let data = r#"{
      "items": [
        {"dept":"A","name":"R1","net_amount":"10.00"},
        {"dept":"A","name":"R2","net_amount":"20.00"},
        {"dept":"A","name":"R3","net_amount":"30.00"},
        {"dept":"B","name":"R4","net_amount":"40.00"},
        {"dept":"B","name":"R5","net_amount":"50.00"}
      ]
    }"#;
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let ctx = parse_data_context_json(data).unwrap();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&ctx))
        .with_data_mode(DataMode::Delivery);
    let compiled = compile_pages(host, src, None, PageSelection::All, opts, false).unwrap();
    assert!(compiled.page_count >= 2, "expected several pages");
    let text: String = (0..compiled.pages.len())
        .map(|i| page_texts(&compiled, i))
        .collect();
    for (sum, what) in [("60.00", "A"), ("90.00", "B"), ("150.00", "grand total")] {
        assert_eq!(text.matches(sum).count(), 1, "{what} must be {sum}: {text}");
    }
    let rendered = render_pdf_pages(host, src, None, opts).unwrap();
    assert!(!rendered.pdf.is_empty());
}
