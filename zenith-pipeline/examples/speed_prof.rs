use std::time::Instant;

use zenith_core::{DataMode, parse_str, validate};
use zenith_pipeline::Host;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::fonts::build_font_provider_with_imports;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::render::PdfExportOptions;
use zenith_pipeline::render::BytesAssetProvider;
use zenith_render::pdf::render_pdf_multi_report_with_options;
use zenith_scene::{DocumentPrep, PageCompiler};

fn build_doc() -> &'static str {
    r##"zenith version=1 locale="en-MY" {
  project id="p" name="bench"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="bench" {
    page id="p1" w=(px)595 h=(px)842 background=(token)"color.bg" {
      table id="lines" x=(px)40 y=(px)40 w=(px)515 h=(px)720 paginate=#true repeat-header=#true header-rows=1 {
        aggregate id="net" op="sum" field="amt"
        column width=(px)355
        column width=(px)160
        row {
          cell { text id="h0" font-size=(token)"type.body" fill=(token)"color.ink" { span "Item" } }
          cell { text id="h1" font-size=(token)"type.body" fill=(token)"color.ink" { span "Amount" } }
        }
        row repeat="items" {
          cell { text id="c0" font-size=(token)"type.body" fill=(token)"color.ink" { span "Item" data-ref="item.name" } }
          cell { text id="c1" font-size=(token)"type.body" fill=(token)"color.ink" h-align="end" { span "0" data-ref="item.amt" format="currency" } }
        }
      }
      field id="f_run" type="aggregate" target="lines.net" scope="running" x=(px)360 y=(px)780 w=(px)195 h=(px)20 font-size=(token)"type.body" fill=(token)"color.ink"
    }
  }
}"##
}

fn build_data(n: usize) -> String {
    let mut s = String::with_capacity(n * 90 + 32);
    s.push_str(r#"{"items":["#);
    for i in 0..n {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            r#"{{"name":"Consulting line item {i}","amt":{{"amount_minor":"{}","currency":"MYR"}}}}"#,
            (i + 1) * 100
        ));
    }
    s.push_str("]}");
    s
}

fn bench_rows(n: usize, reps: usize) {
    let src = build_doc();
    let json = build_data(n);
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let imports = zenith_pipeline::imports::ImportGraph::default();
    let assets = BytesAssetProvider::new();

    for r in 1..=reps {
        let t0 = Instant::now();
        let parsed = parse_str(src).unwrap();
        let doc = parsed.document;
        let t_parse = t0.elapsed();

        let t1 = Instant::now();
        let _vd = validate(&doc);
        let t_validate = t1.elapsed();

        let t2 = Instant::now();
        let fonts =
            build_font_provider_with_imports(host, &doc, None, &imports, false).unwrap();
        let t_fonts = t2.elapsed();

        let t3 = Instant::now();
        let data = parse_data_context_json(&json).unwrap();
        let t_data = t3.elapsed();

        let t4 = Instant::now();
        let prep = DocumentPrep::new_with_delivery(
            &doc,
            Some(&data),
            None,
            None,
            DataMode::Delivery,
            zenith_core::LinkPolicy::default(),
        );
        let t_prep = t4.elapsed();

        let t5 = Instant::now();
        let compiler = PageCompiler::new(&prep, &fonts);
        let t_comp_new = t5.elapsed();

        let t6 = Instant::now();
        let pages = compiler.page_count();
        let mut scenes = Vec::with_capacity(pages);
        for i in 0..pages {
            scenes.push(compiler.compile_page(i).scene);
        }
        let t_compile = t6.elapsed();

        let t7 = Instant::now();
        let pdf = render_pdf_multi_report_with_options(
            &scenes,
            &fonts,
            &assets,
            PdfExportOptions::default(),
        )
        .unwrap();
        let t_pdf = t7.elapsed();

        let total = t0.elapsed();
        if r == 1 || r == reps {
            println!(
                "rows={n:4} rep={r:2} pages={pages:3} pdf={:7}B | parse={:5.2}ms val={:5.2}ms fonts={:5.2}ms data={:5.2}ms prep={:6.2}ms comp_new={:6.2}ms compile={:6.2}ms pdf={:6.2}ms | TOTAL={:7.2}ms",
                pdf.bytes.len(),
                t_parse.as_secs_f64() * 1000.0,
                t_validate.as_secs_f64() * 1000.0,
                t_fonts.as_secs_f64() * 1000.0,
                t_data.as_secs_f64() * 1000.0,
                t_prep.as_secs_f64() * 1000.0,
                t_comp_new.as_secs_f64() * 1000.0,
                t_compile.as_secs_f64() * 1000.0,
                t_pdf.as_secs_f64() * 1000.0,
                total.as_secs_f64() * 1000.0,
            );
        }
    }
}

fn main() {
    bench_rows(10, 10);
    bench_rows(200, 1);
    bench_rows(1000, 1);
    bench_rows(5000, 1);
}
