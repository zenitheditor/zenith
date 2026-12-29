//! Integration tests for `first`, `last`, `min`, and `max` table aggregates.

use zenith_core::DataMode;
use zenith_pipeline::Host;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::policy::PolicyFlags;
use zenith_pipeline::render::{PageSelection, RenderOptions, compile_pages, render_pdf_pages};
use zenith_scene::SceneCommand;

fn row_texts(scene_cmds: &[SceneCommand], y_min: f64, y_max: f64) -> Vec<(f64, String)> {
    let mut items: Vec<(f64, String)> = scene_cmds
        .iter()
        .filter_map(|c| match c {
            SceneCommand::DrawGlyphRun { x, y, glyphs, .. } if *y > y_min && *y < y_max => Some((
                *x,
                glyphs.iter().map(|g| g.text.as_str()).collect::<String>(),
            )),
            _ => None,
        })
        .collect();
    items.sort_by(|a, b| a.0.total_cmp(&b.0));
    items
}

fn unsorted_money_rows() -> (Vec<i128>, String) {
    // Unsorted values spanning 3+ pages where first, last, min, and max all differ.
    let mut vals: Vec<i128> = vec![
        5_000, 12_000, -2_000, 8_000, 3_500, 1_200, 9_900, 4_400, 7_100, 2_200,
    ];
    for i in 0..35 {
        vals.push(((i as i128 * 37) % 150 - 30) * 100);
    }
    vals.push(-99_000); // global min
    vals.push(88_000); // global max
    for i in 0..10 {
        vals.push((i as i128 + 1) * 500);
    }
    vals.push(4_200); // global last (differs from first=5000, min=-99000, max=88000)

    let items: Vec<String> = vals
        .iter()
        .enumerate()
        .map(|(i, v)| {
            format!(r#"{{"name":"Row {i}","amount":{{"amount_minor":"{v}","currency":"MYR"}}}}"#)
        })
        .collect();
    let json = format!("[{}]", items.join(","));
    (vals, json)
}

#[test]
fn money_first_last_min_max_across_pages_and_verify() {
    let (vals, items_json) = unsorted_money_rows();
    let first_val = vals[0];
    let last_val = vals[vals.len() - 1];
    let min_val = *vals.iter().min().unwrap();
    let max_val = *vals.iter().max().unwrap();
    assert_ne!(first_val, last_val);
    assert_ne!(first_val, min_val);
    assert_ne!(first_val, max_val);
    assert_ne!(last_val, min_val);
    assert_ne!(last_val, max_val);
    assert_ne!(min_val, max_val);

    let src = r##"zenith version=1 locale="en-MY" numbers="auto" {
  project id="agg.money" name="Aggregate ops money"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="Aggregate ops money" {
    page id="p1" w=(px)400 h=(px)380 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)210 paginate=#true repeat-header=#true header-rows=1 {
        aggregate id="a_first" op="first" field="amount"
        aggregate id="a_last" op="last" field="amount"
        aggregate id="a_min" op="min" field="amount"
        aggregate id="a_max" op="max" field="amount"
        verify aggregate="a_first" expected="exp_first"
        verify aggregate="a_last" expected="exp_last"
        verify aggregate="a_min" expected="exp_min"
        verify aggregate="a_max" expected="exp_max"
        column width=(px)240
        column width=(px)120
        row {
          cell { text id="h0" { span "Item" } }
          cell h-align="end" { text id="h1" { span "Amount" } }
        }
        row repeat="items" {
          cell { text id="rc0" { span "Sample" data-ref="item.name" } }
          cell h-align="end" { text id="rc1" { span "0" data-ref="item.amount" format="currency" } }
        }
      }
      field id="f_bf" type="aggregate" target="lines.a_first" scope="brought-forward" format="BF:{value}" x=(px)20 y=(px)240 w=(px)110 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="f_pg" type="aggregate" target="lines.a_first" scope="page" x=(px)140 y=(px)240 w=(px)110 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="f_rn" type="aggregate" target="lines.a_first" scope="running" x=(px)260 y=(px)240 w=(px)110 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"

      field id="l_bf" type="aggregate" target="lines.a_last" scope="brought-forward" x=(px)20 y=(px)264 w=(px)110 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="l_pg" type="aggregate" target="lines.a_last" scope="page" x=(px)140 y=(px)264 w=(px)110 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="l_rn" type="aggregate" target="lines.a_last" scope="running" x=(px)260 y=(px)264 w=(px)110 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"

      field id="mn_bf" type="aggregate" target="lines.a_min" scope="brought-forward" x=(px)20 y=(px)288 w=(px)110 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="mn_pg" type="aggregate" target="lines.a_min" scope="page" x=(px)140 y=(px)288 w=(px)110 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="mn_rn" type="aggregate" target="lines.a_min" scope="running" x=(px)260 y=(px)288 w=(px)110 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"

      field id="mx_bf" type="aggregate" target="lines.a_max" scope="brought-forward" x=(px)20 y=(px)312 w=(px)110 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="mx_pg" type="aggregate" target="lines.a_max" scope="page" x=(px)140 y=(px)312 w=(px)110 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="mx_rn" type="aggregate" target="lines.a_max" scope="running" x=(px)260 y=(px)312 w=(px)110 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
}"##;

    let good_json = format!(
        r#"{{"items":{items_json},"exp_first":{{"amount_minor":"{first_val}","currency":"MYR"}},"exp_last":{{"amount_minor":"{last_val}","currency":"MYR"}},"exp_min":{{"amount_minor":"{min_val}","currency":"MYR"}},"exp_max":{{"amount_minor":"{max_val}","currency":"MYR"}}}}"#
    );
    let bad_json = format!(
        r#"{{"items":{items_json},"exp_first":{{"amount_minor":"{first_val}","currency":"MYR"}},"exp_last":{{"amount_minor":"{last_val}","currency":"MYR"}},"exp_min":{{"amount_minor":"{}","currency":"MYR"}},"exp_max":{{"amount_minor":"{max_val}","currency":"MYR"}}}}"#,
        min_val - 1
    );
    let good_ctx = parse_data_context_json(&good_json).unwrap();
    let bad_ctx = parse_data_context_json(&bad_json).unwrap();
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    // Delivery PDF succeeds even with page 1 brought-forward absent advisories.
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
        "valid money ops must pass delivery PDF: {:?}",
        pdf_ok.err().map(|e| e.diagnostics)
    );

    // Wrong verify fails without leaking monetary values.
    let diags = render_pdf_pages(
        host,
        src,
        None,
        RenderOptions::new(&flags)
            .with_data(Some(&bad_ctx))
            .with_data_mode(DataMode::Delivery),
    )
    .expect_err("wrong min verify must fail")
    .diagnostics;
    let mismatch = diags
        .iter()
        .find(|d| d.code == "table.verify_total_mismatch")
        .expect("expected table.verify_total_mismatch");
    assert!(mismatch.message.contains("a_min"));
    assert!(!mismatch.message.contains(&min_val.to_string()));
    assert!(!mismatch.message.contains(&(min_val - 1).to_string()));

    // Compile and verify drawn text on every page + advisories.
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
    assert!(
        compiled.pages.len() >= 3,
        "expected >= 3 pages, got {}",
        compiled.pages.len()
    );

    let absent: Vec<_> = compiled
        .diagnostics
        .iter()
        .filter(|d| d.code == "table.aggregate_absent_on_page")
        .collect();
    assert_eq!(
        absent.len(),
        4,
        "expected exactly one advisory per brought-forward field id: {absent:?}"
    );

    let bands = [
        (236.0, 258.0),
        (260.0, 282.0),
        (284.0, 306.0),
        (308.0, 330.0),
    ];
    let mut prev_runs: [Option<String>; 4] = [None, None, None, None];
    for (pidx, page) in compiled.pages.iter().enumerate() {
        for (bidx, &(ymin, ymax)) in bands.iter().enumerate() {
            let items = row_texts(&page.scene.commands, ymin, ymax);
            if pidx == 0 {
                // Page 1 brought-forward draws nothing (even with format="BF:{value}").
                assert_eq!(
                    items.len(),
                    2,
                    "page 1 band {bidx}: brought-forward must draw nothing, got {items:?}"
                );
                prev_runs[bidx] = Some(items[1].1.clone());
            } else {
                assert_eq!(
                    items.len(),
                    3,
                    "page {} band {bidx}: expected 3 fields, got {items:?}",
                    pidx + 1
                );
                let bf_text = items[0]
                    .1
                    .strip_prefix("BF:")
                    .unwrap_or(items[0].1.as_str());
                assert_eq!(
                    Some(bf_text),
                    prev_runs[bidx].as_deref(),
                    "page {} band {bidx}: brought-forward must match previous running",
                    pidx + 1
                );
                prev_runs[bidx] = Some(items[2].1.clone());
            }
        }
    }
    assert!(prev_runs[0].as_deref().unwrap().contains("50.00"));
    assert!(prev_runs[1].as_deref().unwrap().contains("42.00"));
    assert!(prev_runs[2].as_deref().unwrap().contains("990.00"));
    assert!(prev_runs[3].as_deref().unwrap().contains("880.00"));
}

#[test]
fn decimal_first_last_min_max_across_pages() {
    let mut vals: Vec<i128> = vec![150, 920, -45, 310, 440, 275];
    for i in 0..45 {
        vals.push((i as i128 * 19) % 500 + 10);
    }
    vals.push(-125); // min = -1.25
    vals.push(1575); // max = 15.75
    vals.push(325); // last = 3.25

    let items: Vec<String> = vals
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let neg = if *v < 0 { "-" } else { "" };
            let abs = v.unsigned_abs();
            format!(
                r#"{{"name":"Item {i}","qty":"{neg}{}.{:02}"}}"#,
                abs / 100,
                abs % 100
            )
        })
        .collect();

    let src = r##"zenith version=1 locale="en-US" {
  project id="agg.dec" name="Aggregate ops decimal"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="Aggregate ops decimal" {
    page id="p1" w=(px)400 h=(px)340 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)210 paginate=#true repeat-header=#true header-rows=1 {
        aggregate id="d_first" op="first" field="qty"
        aggregate id="d_last" op="last" field="qty"
        aggregate id="d_min" op="min" field="qty"
        aggregate id="d_max" op="max" field="qty"
        verify aggregate="d_first" expected="exp_first"
        verify aggregate="d_last" expected="exp_last"
        verify aggregate="d_min" expected="exp_min"
        verify aggregate="d_max" expected="exp_max"
        column width=(px)240
        column width=(px)120
        row {
          cell { text id="h0" { span "Item" } }
          cell h-align="end" { text id="h1" { span "Qty" } }
        }
        row repeat="items" {
          cell { text id="rc0" { span "Sample" data-ref="item.name" } }
          cell h-align="end" { text id="rc1" { span "0" data-ref="item.qty" } }
        }
      }
      field id="f_rn" type="aggregate" target="lines.d_first" scope="running" x=(px)20 y=(px)250 w=(px)80 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="l_rn" type="aggregate" target="lines.d_last" scope="running" x=(px)110 y=(px)250 w=(px)80 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="mn_rn" type="aggregate" target="lines.d_min" scope="running" x=(px)200 y=(px)250 w=(px)80 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="mx_rn" type="aggregate" target="lines.d_max" scope="running" x=(px)290 y=(px)250 w=(px)80 h=(px)16 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
}"##;

    let data_json = format!(
        r#"{{"items":[{}],"exp_first":"1.50","exp_last":"3.25","exp_min":"-1.25","exp_max":"15.75"}}"#,
        items.join(",")
    );
    let ctx = parse_data_context_json(&data_json).unwrap();
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    let compiled = compile_pages(
        host,
        src,
        None,
        PageSelection::All,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
        false,
    )
    .unwrap();
    assert!(compiled.pages.len() >= 3);
    let last_page = compiled.pages.last().unwrap();
    let texts = row_texts(&last_page.scene.commands, 246.0, 268.0);
    assert_eq!(texts.len(), 4);
    assert_eq!(texts[0].1, "1.50");
    assert_eq!(texts[1].1, "3.25");
    assert_eq!(texts[2].1, "-1.25");
    assert_eq!(texts[3].1, "15.75");
}

#[test]
fn missing_field_and_empty_list_and_mixed_errors() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    // Missing field gives table.sum_invalid_value naming the real op.
    for op in ["first", "last", "min", "max"] {
        let src = format!(
            r##"zenith version=1 locale="en-MY" {{
  project id="agg.nofield" name="No field"
  tokens format="zenith-token-v1" {{ token id="color.bg" type="color" value="#ffffff" }}
  styles {{}}
  document id="d" title="No field" {{
    page id="p1" w=(px)400 h=(px)300 background=(token)"color.bg" {{
      table id="t" x=(px)20 y=(px)20 w=(px)360 h=(px)200 header-rows=1 {{
        aggregate id="a" op="{op}"
        column width=(px)360
        row {{ cell {{ text id="h" {{ span "H" }} }} }}
        row repeat="items" {{ cell {{ text id="r" {{ span "0" data-ref="item.amount" }} }} }}
      }}
    }}
  }}
}}"##
        );
        let ctx = parse_data_context_json(r#"{"items":[{"amount":"1.00"}]}"#).unwrap();
        let diags = render_pdf_pages(
            host,
            &src,
            None,
            RenderOptions::new(&flags)
                .with_data(Some(&ctx))
                .with_data_mode(DataMode::Delivery),
        )
        .expect_err("missing field must fail")
        .diagnostics;
        let err = diags
            .iter()
            .find(|d| d.code == "table.sum_invalid_value" && d.message.contains(op))
            .unwrap_or_else(|| {
                panic!("expected table.sum_invalid_value naming {op}, got {diags:?}")
            });
        assert!(err.message.contains("requires a field name"));
    }

    // Empty list gives table.sum_invalid_value naming the real op.
    for op in ["first", "last", "min", "max"] {
        let src = format!(
            r##"zenith version=1 locale="en-MY" {{
  project id="agg.empty" name="Empty"
  tokens format="zenith-token-v1" {{ token id="color.bg" type="color" value="#ffffff" }}
  styles {{}}
  document id="d" title="Empty" {{
    page id="p1" w=(px)400 h=(px)300 background=(token)"color.bg" {{
      table id="t" x=(px)20 y=(px)20 w=(px)360 h=(px)200 header-rows=1 {{
        aggregate id="a" op="{op}" field="amount"
        column width=(px)360
        row {{ cell {{ text id="h" {{ span "H" }} }} }}
        row repeat="items" {{ cell {{ text id="r" {{ span "0" data-ref="item.amount" }} }} }}
      }}
    }}
  }}
}}"##
        );
        let ctx = parse_data_context_json(r#"{"items":[]}"#).unwrap();
        let diags = render_pdf_pages(
            host,
            &src,
            None,
            RenderOptions::new(&flags)
                .with_data(Some(&ctx))
                .with_data_mode(DataMode::Delivery),
        )
        .expect_err("empty list must fail")
        .diagnostics;
        let err = diags
            .iter()
            .find(|d| d.code == "table.sum_invalid_value" && d.message.contains(op))
            .unwrap_or_else(|| {
                panic!("expected table.sum_invalid_value naming {op}, got {diags:?}")
            });
        assert!(err.message.contains("empty list"));
    }

    // Mixed currency, scale, and kind are rejected even for first/last.
    let cases = [
        (
            "table.sum_mixed_currency",
            r#"{"items":[{"v":{"amount_minor":"10","currency":"MYR"}},{"v":{"amount_minor":"20","currency":"USD"}}]}"#,
        ),
        (
            "table.sum_mixed_scale",
            r#"{"items":[{"v":"1.00"},{"v":"2.0"}]}"#,
        ),
        (
            "table.sum_mixed_kind",
            r#"{"items":[{"v":{"amount_minor":"10","currency":"MYR"}},{"v":"2.00"}]}"#,
        ),
    ];
    for (expected_code, json) in cases {
        let src = r##"zenith version=1 locale="en-MY" {
  project id="agg.mix" name="Mixed"
  tokens format="zenith-token-v1" { token id="color.bg" type="color" value="#ffffff" }
  styles {}
  document id="d" title="Mixed" {
    page id="p1" w=(px)400 h=(px)300 background=(token)"color.bg" {
      table id="t" x=(px)20 y=(px)20 w=(px)360 h=(px)200 header-rows=1 {
        aggregate id="a_first" op="first" field="v"
        aggregate id="a_last" op="last" field="v"
        column width=(px)360
        row { cell { text id="h" { span "H" } } }
        row repeat="items" { cell { text id="r" { span "0" data-ref="item.v" } } }
      }
    }
  }
}"##;
        let ctx = parse_data_context_json(json).unwrap();
        let diags = render_pdf_pages(
            host,
            src,
            None,
            RenderOptions::new(&flags)
                .with_data(Some(&ctx))
                .with_data_mode(DataMode::Delivery),
        )
        .expect_err("mixed data must fail")
        .diagnostics;
        assert!(
            diags.iter().any(|d| d.code == expected_code),
            "expected {expected_code}, got {diags:?}"
        );
    }
}

#[test]
fn master_page_aggregate_field_draws_nothing_on_page_1_and_one_advisory() {
    let mut items = Vec::new();
    for i in 1..=50 {
        let amt = (i as i128) * 100;
        items.push(format!(
            r#"{{"name":"Item {i}","amount":{{"amount_minor":"{amt}","currency":"MYR"}}}}"#
        ));
    }
    let data_json = format!(r#"{{"items":[{}]}}"#, items.join(","));
    let src = r##"zenith version=1 locale="en-MY" {
  project id="agg.master" name="Master aggregate"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  masters {
    master id="m1" w=(px)400 h=(px)320 {
      field id="m_bf" type="aggregate" target="lines.a_max" scope="brought-forward" x=(px)20 y=(px)260 w=(px)150 h=(px)18 font-size=(token)"type.body" fill=(token)"color.ink"
      field id="m_rn" type="aggregate" target="lines.a_max" scope="running" x=(px)200 y=(px)260 w=(px)150 h=(px)18 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
  document id="d" title="Master aggregate" {
    page id="p1" master="m1" w=(px)400 h=(px)320 background=(token)"color.bg" {
      table id="lines" x=(px)20 y=(px)20 w=(px)360 h=(px)210 paginate=#true repeat-header=#true header-rows=1 {
        aggregate id="a_max" op="max" field="amount"
        column width=(px)240
        column width=(px)120
        row {
          cell { text id="h0" { span "Item" } }
          cell h-align="end" { text id="h1" { span "Amount" } }
        }
        row repeat="items" {
          cell { text id="rc0" { span "Sample" data-ref="item.name" } }
          cell h-align="end" { text id="rc1" { span "0" data-ref="item.amount" format="currency" } }
        }
      }
    }
  }
}"##;

    let ctx = parse_data_context_json(&data_json).unwrap();
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    let compiled = compile_pages(
        host,
        src,
        None,
        PageSelection::All,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
        false,
    )
    .unwrap();
    assert!(compiled.pages.len() >= 3);

    let absent: Vec<_> = compiled
        .diagnostics
        .iter()
        .filter(|d| d.code == "table.aggregate_absent_on_page")
        .collect();
    assert_eq!(absent.len(), 1, "expected 1 advisory, got {absent:?}");

    let p1 = row_texts(&compiled.pages[0].scene.commands, 256.0, 280.0);
    assert_eq!(p1.len(), 1, "page 1 must draw only running, got {p1:?}");
    let p2 = row_texts(&compiled.pages[1].scene.commands, 256.0, 280.0);
    assert_eq!(p2.len(), 2, "page 2 must draw bf + running, got {p2:?}");
    assert_eq!(p2[0].1, p1[0].1);
}
