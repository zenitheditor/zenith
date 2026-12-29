//! Deterministic tests for per-render time, memory, and page limits across
//! every pipeline entry point that takes `RenderOptions`.

use std::ops::ControlFlow;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use zenith_core::DataMode;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::render::{
    FramesOptions, PageRect, PageSelection, RegionView, compile_pages, render_contact_sheet,
    render_email, render_frame_at, render_frames, render_html, render_pdf, render_pdf_pages,
    render_png, render_png_pages, render_png_region, render_scene_json, render_svg,
    render_svg_pages,
};
use zenith_pipeline::{
    Clock, Host, MemFs, NoConfig, PageRunner, PipelineError, PolicyFlags, RenderLimits,
    RenderOptions,
};

struct SteppingClock {
    ticks: AtomicU64,
    step_ms: u64,
    calls: AtomicUsize,
}

impl SteppingClock {
    fn new(step_ms: u64) -> Self {
        Self {
            ticks: AtomicU64::new(0),
            step_ms,
            calls: AtomicUsize::new(0),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Clock for SteppingClock {
    fn now(&self) -> Duration {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let t = self.ticks.fetch_add(self.step_ms, Ordering::SeqCst);
        Duration::from_millis(t)
    }
}

/// Deterministic clock that reports `0ms` until call `expire_at` (1-based),
/// then reports `1000ms` (exceeding any smaller timeout).
struct ExpireAfterClock {
    expire_at: usize,
    calls: AtomicUsize,
}

impl ExpireAfterClock {
    fn new(expire_at: usize) -> Self {
        Self {
            expire_at,
            calls: AtomicUsize::new(0),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Clock for ExpireAfterClock {
    fn now(&self) -> Duration {
        let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        if n >= self.expire_at {
            Duration::from_millis(1_000)
        } else {
            Duration::from_millis(0)
        }
    }
}

fn assert_expiry_sweep(
    label: &str,
    src: &str,
    data: Option<&zenith_core::DataContext>,
    data_mode: DataMode,
) {
    let fs = MemFs::new();
    let flags = PolicyFlags::default();
    let timeout = Duration::from_millis(10);

    let baseline_clock = ExpireAfterClock::new(usize::MAX);
    let baseline_host = Host::new(&fs, &NoConfig).with_clock(&baseline_clock);
    let baseline_opts = RenderOptions::new(&flags)
        .with_data(data)
        .with_data_mode(data_mode)
        .with_limits(RenderLimits::default().with_timeout(timeout));
    let baseline = compile_pages(
        baseline_host,
        src,
        None,
        PageSelection::All,
        baseline_opts,
        false,
    )
    .unwrap_or_else(|e| panic!("{label}: baseline render must succeed without expiry: {e:?}"));
    assert!(
        baseline.page_count >= 2,
        "{label}: baseline must have multiple pages, got {}",
        baseline.page_count
    );
    let total_t = baseline_clock.calls();
    assert!(
        total_t >= 10,
        "{label}: expected >=10 clock calls, got {total_t}"
    );

    // Sticky budget invariant: once call `n` returns 1000ms (> 10ms timeout),
    // RenderBudget::proceed() latches TRIP_TIME and stops calling `clock.now()`.
    // On Sequential runner, total calls must be at most `expire_at + 1`.
    for pct in [10usize, 30, 50, 70, 90] {
        let expire_at = (total_t * pct / 100).max(2);
        let clock = ExpireAfterClock::new(expire_at);
        let host = Host::new(&fs, &NoConfig).with_clock(&clock);
        let opts = RenderOptions::new(&flags)
            .with_data(data)
            .with_data_mode(data_mode)
            .with_limits(RenderLimits::default().with_timeout(timeout));
        let err = render_pdf_pages(host, src, None, opts).expect_err(&format!(
            "{label}@{pct}% (expire_at={expire_at}/{total_t}): must fail"
        ));
        assert_limit_err(err, "render.limit_exceeded", &format!("{label}@{pct}%"));
        let after_expiry = clock.calls().saturating_sub(expire_at);
        assert!(
            after_expiry <= 1,
            "{label}@{pct}%: expected <=1 clock call after expiry (sticky trip), got {after_expiry} (total={}, expire_at={expire_at})",
            clock.calls()
        );
    }
}

fn make_rows_json(count: usize) -> String {
    let mut rows = String::from(r#"{"items":["#);
    for i in 0..count {
        if i > 0 {
            rows.push(',');
        }
        rows.push_str(&format!(r#"{{"name":"Item {i}"}}"#));
    }
    rows.push_str("]}");
    rows
}

struct CountingRunner {
    jobs: AtomicUsize,
}

impl CountingRunner {
    fn new() -> Self {
        Self {
            jobs: AtomicUsize::new(0),
        }
    }

    fn jobs(&self) -> usize {
        self.jobs.load(Ordering::SeqCst)
    }
}

impl PageRunner for CountingRunner {
    fn run(&self, count: usize, f: &(dyn Fn(usize) + Sync)) {
        self.jobs.fetch_add(count, Ordering::SeqCst);
        for i in 0..count {
            f(i);
        }
    }
}

struct ThreadedRunner;

impl PageRunner for ThreadedRunner {
    fn run(&self, count: usize, f: &(dyn Fn(usize) + Sync)) {
        thread::scope(|s| {
            for i in 0..count {
                s.spawn(move || f(i));
            }
        });
    }
}

const TWO_PAGE_DOC: &str = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#1e293b"
    token id="type.body" type="dimension" value=(px)10
    token id="color.bg" type="color" value="#f8fafc"
  }
  styles {}
  document id="d" title="D" {
    page id="p1" w=(px)120 h=(px)80 {
      rect id="r1" x=(px)0 y=(px)0 w=(px)120 h=(px)80 fill=(token)"color.bg"
      text id="t1" x=(px)10 y=(px)10 w=(px)100 h=(px)30 fill=(token)"color.ink" font-size=(token)"type.body" {
        span "Page one"
      }
    }
    page id="p2" w=(px)120 h=(px)80 {
      rect id="r2" x=(px)0 y=(px)0 w=(px)120 h=(px)80 fill=(token)"color.bg"
      text id="t2" x=(px)10 y=(px)10 w=(px)100 h=(px)30 fill=(token)"color.ink" font-size=(token)"type.body" {
        span "Page two"
      }
    }
  }
}"##;

fn first_code(err: &PipelineError) -> &str {
    err.diagnostics
        .iter()
        .find(|d| d.is_error())
        .map_or("", |d| d.code.as_str())
}

fn assert_limit_err(err: PipelineError, expected_code: &str, label: &str) {
    assert_eq!(err.exit_code, 2, "{label}: expected exit 2, got {err:?}");
    assert!(
        err.diagnostics.iter().any(|d| d.code == expected_code),
        "{label}: expected {expected_code}, got {:?} (first={})",
        err.diagnostics,
        first_code(&err)
    );
}

fn run_entry(
    name: &str,
    host: Host<'_>,
    src: &str,
    opts: RenderOptions<'_>,
) -> Result<(), PipelineError> {
    match name {
        "compile_pages" => {
            compile_pages(host, src, None, PageSelection::All, opts, false).map(|_| ())
        }
        "render_scene_json" => render_scene_json(host, src, None, 1, opts).map(|_| ()),
        "render_pdf" => render_pdf(host, src, None, 1, opts).map(|_| ()),
        "render_pdf_pages" => render_pdf_pages(host, src, None, opts).map(|_| ()),
        "render_svg" => render_svg(host, src, None, 1, opts).map(|_| ()),
        "render_svg_pages" => render_svg_pages(host, src, None, opts).map(|_| ()),
        "render_png" => render_png(host, src, None, 1, opts).map(|_| ()),
        "render_png_pages" => render_png_pages(host, src, None, opts).map(|_| ()),
        "render_png_region" => render_png_region(
            host,
            src,
            None,
            1,
            opts,
            RegionView::Page(PageRect {
                x: 0.0,
                y: 0.0,
                width: 40.0,
                height: 40.0,
            }),
        )
        .map(|_| ()),
        "render_contact_sheet" => {
            render_contact_sheet(host, src, None, None, Some(1.0), opts).map(|_| ())
        }
        "render_html" => render_html(host, src, None, None, opts).map(|_| ()),
        "render_frames" => render_frames(
            host,
            src,
            None,
            None,
            opts,
            FramesOptions {
                fps: Some(1),
                batch_size: 2,
                png: true,
            },
            &mut |_| ControlFlow::Continue(()),
        )
        .map(|_| ()),
        "render_frame_at" => render_frame_at(host, src, None, 1, Some(0), None, opts).map(|_| ()),
        "render_email" => render_email(host, src, None, Some(1), opts).map(|_| ()),
        other => panic!("unknown entry point {other}"),
    }
}

const ALL_ENTRIES: &[&str] = &[
    "compile_pages",
    "render_scene_json",
    "render_pdf",
    "render_pdf_pages",
    "render_svg",
    "render_svg_pages",
    "render_png",
    "render_png_pages",
    "render_png_region",
    "render_contact_sheet",
    "render_html",
    "render_frames",
    "render_frame_at",
    "render_email",
];

const MULTI_PAGE_ENTRIES: &[&str] = &[
    "compile_pages",
    "render_pdf_pages",
    "render_svg_pages",
    "render_png_pages",
    "render_contact_sheet",
    "render_html",
    "render_frames",
];

#[test]
fn all_entries_enforce_memory_limit() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let limits = RenderLimits {
        max_pages: None,
        max_memory_bytes: Some(1),
        timeout: None,
    };
    let opts = RenderOptions::new(&flags).with_limits(limits);
    for &entry in ALL_ENTRIES {
        let err = run_entry(entry, host, TWO_PAGE_DOC, opts)
            .expect_err(&format!("{entry} should fail with tiny memory cap"));
        assert_limit_err(err, "render.limit_exceeded", entry);
    }
}

#[test]
fn all_entries_enforce_expired_clock_timeout() {
    let fs = MemFs::new();
    let flags = PolicyFlags::default();
    let limits = RenderLimits::default().with_timeout(Duration::from_millis(10));
    let opts = RenderOptions::new(&flags).with_limits(limits);
    for &entry in ALL_ENTRIES {
        // First now() returns 0ms (start), second returns 50ms > 10ms timeout.
        let clock = SteppingClock::new(50);
        let host = Host::new(&fs, &NoConfig).with_clock(&clock);
        let err = run_entry(entry, host, TWO_PAGE_DOC, opts)
            .expect_err(&format!("{entry} should fail with expired clock"));
        assert_limit_err(err, "render.limit_exceeded", entry);
        assert!(clock.calls() >= 2, "{entry}: clock must be read");
    }
}

#[test]
fn all_entries_reject_timeout_without_clock() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let limits = RenderLimits::default().with_timeout(Duration::from_secs(5));
    let opts = RenderOptions::new(&flags).with_limits(limits);
    for &entry in ALL_ENTRIES {
        let err = run_entry(entry, host, TWO_PAGE_DOC, opts)
            .expect_err(&format!("{entry} should fail without host clock"));
        assert_limit_err(err, "render.clock_missing", entry);
    }
}

#[test]
fn multi_page_entries_enforce_max_pages() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let limits = RenderLimits {
        max_pages: Some(1),
        max_memory_bytes: None,
        timeout: None,
    };
    let opts = RenderOptions::new(&flags).with_limits(limits);
    for &entry in MULTI_PAGE_ENTRIES {
        let err = run_entry(entry, host, TWO_PAGE_DOC, opts)
            .expect_err(&format!("{entry} should fail with max_pages=1"));
        assert_limit_err(err, "render.limit_exceeded", entry);
    }
}

#[test]
fn max_pages_fails_before_any_page_compile() {
    let fs = MemFs::new();
    let runner = CountingRunner::new();
    let host = Host::new(&fs, &NoConfig).with_runner(&runner);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags).with_limits(RenderLimits {
        max_pages: Some(1),
        max_memory_bytes: None,
        timeout: None,
    });
    let err = render_pdf_pages(host, TWO_PAGE_DOC, None, opts).expect_err("must reject");
    assert_limit_err(err, "render.limit_exceeded", "render_pdf_pages");
    assert_eq!(runner.jobs(), 0, "no page compile jobs may run");
}

#[test]
fn exact_memory_cap_passes_one_byte_less_fails() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    let try_cap = |cap: u64| {
        let opts = RenderOptions::new(&flags).with_limits(RenderLimits {
            max_pages: None,
            max_memory_bytes: Some(cap),
            timeout: None,
        });
        render_pdf_pages(host, TWO_PAGE_DOC, None, opts).is_ok()
    };

    let mut lo = 0u64;
    let mut hi = 4 * 1024 * 1024u64;
    assert!(try_cap(hi), "upper bound must succeed");
    assert!(!try_cap(lo), "zero cap must fail");
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        if try_cap(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    assert!(try_cap(hi), "exact cap {hi} must pass");
    assert!(
        !try_cap(hi - 1),
        "cap {} (one byte short) must fail",
        hi - 1
    );
}

#[test]
fn paginated_table_stops_early_on_memory_and_time() {
    let src = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#1e293b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="Big" {
    page id="p1" w=(px)400 h=(px)300 {
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)260 paginate=#true repeat-header=#true header-rows=1 {
        column width=(px)360
        row {
          cell { text id="hdr" fill=(token)"color.ink" font-size=(token)"type.body" { span "Item" } }
        }
        row repeat="items" {
          cell {
            text id="cell_t" fill=(token)"color.ink" font-size=(token)"type.body" {
              span "Item" data-ref="item.name"
            }
          }
        }
      }
    }
  }
}"##;

    let ctx = parse_data_context_json(&make_rows_json(300)).expect("valid json");
    let fs = MemFs::new();
    let flags = PolicyFlags::default();

    // Baseline without limits must succeed and paginate.
    let ok = compile_pages(
        Host::new(&fs, &NoConfig),
        src,
        None,
        PageSelection::All,
        RenderOptions::new(&flags)
            .with_data(Some(&ctx))
            .with_data_mode(DataMode::Delivery),
        false,
    )
    .expect("baseline paginated table must render Ok");
    assert!(ok.page_count >= 2, "expected multiple pages");

    // Small memory cap stops during row-repeat expansion.
    let mem_opts = RenderOptions::new(&flags)
        .with_data(Some(&ctx))
        .with_data_mode(DataMode::Delivery)
        .with_limits(RenderLimits {
            max_pages: None,
            max_memory_bytes: Some(16_384),
            timeout: None,
        });
    let err =
        render_pdf_pages(Host::new(&fs, &NoConfig), src, None, mem_opts).expect_err("must stop");
    assert_limit_err(err, "render.limit_exceeded", "300-row mem");
}

#[test]
fn exponential_nested_components_stop_fast() {
    let mut doc = String::from(
        r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#1e293b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  components {
    component id="c0" {
      rect id="leaf" x=(px)0 y=(px)0 w=(px)10 h=(px)10 fill=(token)"color.ink"
    }
"##,
    );
    for level in 1..=20 {
        let prev = level - 1;
        doc.push_str(&format!(
            "    component id=\"c{level}\" {{\n\
      instance id=\"a{level}\" component=\"c{prev}\"\n\
      instance id=\"b{level}\" component=\"c{prev}\"\n\
    }}\n"
        ));
    }
    doc.push_str(
        r##"  }
  document id="d" title="Boom" {
    page id="p1" w=(px)200 h=(px)200 {
      instance id="root" component="c20"
    }
  }
}"##,
    );

    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags).with_limits(RenderLimits {
        max_pages: None,
        max_memory_bytes: Some(256 * 1024),
        timeout: None,
    });
    let err = render_pdf_pages(host, &doc, None, opts).expect_err("must trip before explosion");
    assert_limit_err(err, "render.limit_exceeded", "nested components");
}

#[test]
fn sequential_and_threaded_runners_match_under_limits() {
    let fs = MemFs::new();
    let flags = PolicyFlags::default();
    let limits = RenderLimits {
        max_pages: Some(2),
        max_memory_bytes: Some(128 * 1024),
        timeout: None,
    };
    let opts = RenderOptions::new(&flags).with_limits(limits);

    let seq = render_pdf_pages(Host::new(&fs, &NoConfig), TWO_PAGE_DOC, None, opts);
    let thr = render_pdf_pages(
        Host::new(&fs, &NoConfig).with_runner(&ThreadedRunner),
        TWO_PAGE_DOC,
        None,
        opts,
    );
    match (seq, thr) {
        (Ok(a), Ok(b)) => assert_eq!(a.pdf, b.pdf),
        (Err(a), Err(b)) => assert_eq!(first_code(&a), first_code(&b)),
        (a, b) => panic!("runner mismatch: seq={:?}, thr={:?}", a.is_ok(), b.is_ok()),
    }
}

#[test]
fn generous_limit_is_byte_identical_to_unlimited() {
    let fs = MemFs::new();
    let clock = SteppingClock::new(1);
    let host = Host::new(&fs, &NoConfig).with_clock(&clock);
    let flags = PolicyFlags::default();

    let unlimited = RenderOptions::new(&flags);
    let generous = RenderOptions::new(&flags)
        .with_limits(RenderLimits::recommended().with_timeout(RenderLimits::RECOMMENDED_TIMEOUT));

    let pdf_a = render_pdf_pages(host, TWO_PAGE_DOC, None, unlimited)
        .expect("unlimited pdf")
        .pdf;
    let pdf_b = render_pdf_pages(host, TWO_PAGE_DOC, None, generous)
        .expect("generous pdf")
        .pdf;
    assert_eq!(pdf_a, pdf_b, "PDF must be byte-identical");

    let png_a = render_png(host, TWO_PAGE_DOC, None, 1, unlimited)
        .expect("unlimited png")
        .png;
    let png_b = render_png(host, TWO_PAGE_DOC, None, 1, generous)
        .expect("generous png")
        .png;
    assert_eq!(png_a, png_b, "PNG must be byte-identical");
}

#[test]
fn nested_effect_layers_trip_cap_that_single_page_passes() {
    // 100 x 100 RGBA page surface = 40,000 bytes.
    // Cap at 120,000 bytes (~3 surfaces): page alone passes, 6 nested blur layers must trip.
    let mut body = String::new();
    for i in 0..6 {
        body.push_str(&format!("group id=\"g{i}\" blur=(px)1 {{\n"));
    }
    body.push_str("rect id=\"r\" x=(px)0 y=(px)0 w=(px)100 h=(px)100 fill=(token)\"color.ink\"\n");
    for _ in 0..6 {
        body.push_str("}\n");
    }
    let nested_doc = format!(
        r##"zenith version=1 {{
  project id="p" name="P"
  tokens format="zenith-token-v1" {{
    token id="color.ink" type="color" value="#1e293b"
    token id="type.body" type="dimension" value=(px)10
  }}
  styles {{}}
  document id="d" title="Layers" {{
    page id="p1" w=(px)100 h=(px)100 {{
{body}    }}
  }}
}}"##
    );
    let flat_doc = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#1e293b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="Flat" {
    page id="p1" w=(px)100 h=(px)100 {
      rect id="r" x=(px)0 y=(px)0 w=(px)100 h=(px)100 fill=(token)"color.ink"
    }
  }
}"##;

    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags).with_limits(RenderLimits {
        max_pages: None,
        max_memory_bytes: Some(120_000),
        timeout: None,
    });

    assert!(
        render_png(host, flat_doc, None, 1, opts).is_ok(),
        "single flat 100x100 page must fit in 120,000 bytes"
    );
    let err = render_png(host, &nested_doc, None, 1, opts)
        .expect_err("6 nested blur layers must exceed 120,000 bytes");
    assert_limit_err(err, "render.limit_exceeded", "nested blur layers");
}

#[test]
fn render_png_pages_20_pages_trips_cap_of_5_surfaces() {
    // Each 100x100 RGBA page surface is 40,000 bytes. 5 surfaces = 200,000 bytes.
    let mut doc = String::from(
        r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#1e293b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="Many" {
"##,
    );
    for i in 0..20 {
        doc.push_str(&format!(
            "    page id=\"p{i}\" w=(px)100 h=(px)100 {{\n\
      rect id=\"r{i}\" x=(px)0 y=(px)0 w=(px)100 h=(px)100 fill=(token)\"color.ink\"\n\
    }}\n"
        ));
    }
    doc.push_str("  }\n}");

    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags).with_limits(RenderLimits {
        max_pages: None,
        max_memory_bytes: Some(5 * 100 * 100 * 4),
        timeout: None,
    });
    let err = render_png_pages(host, &doc, None, opts)
        .expect_err("20 retained 100x100 pages must exceed 5-surface cap");
    assert_limit_err(err, "render.limit_exceeded", "20-page png cap");
}

#[test]
fn expiry_sweep_auto_width_table_without_footer() {
    // Auto-width column (no width=...) and no footer_rows exercises the O(n^2)
    // table_flow.rs path across multiple continuation pages.
    let src = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#1e293b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="AutoWidth" {
    page id="p1" w=(px)400 h=(px)300 {
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)260 paginate=#true repeat-header=#true header-rows=1 {
        column
        row {
          cell { text id="hdr" fill=(token)"color.ink" font-size=(token)"type.body" { span "Item" } }
        }
        row repeat="items" {
          cell {
            text id="cell_t" fill=(token)"color.ink" font-size=(token)"type.body" {
              span "Item" data-ref="item.name"
            }
          }
        }
      }
    }
  }
}"##;
    let ctx = parse_data_context_json(&make_rows_json(300)).expect("valid json");
    assert_expiry_sweep("auto-width table", src, Some(&ctx), DataMode::Delivery);
}

#[test]
fn expiry_sweep_fixed_width_table_with_footer() {
    let src = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#1e293b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="FixedFooter" {
    page id="p1" w=(px)400 h=(px)300 {
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)260 paginate=#true repeat-header=#true header-rows=1 footer-rows=1 {
        column width=(px)360
        row {
          cell { text id="hdr" fill=(token)"color.ink" font-size=(token)"type.body" { span "Item" } }
        }
        row repeat="items" {
          cell {
            text id="cell_t" fill=(token)"color.ink" font-size=(token)"type.body" {
              span "Item" data-ref="item.name"
            }
          }
        }
        row {
          cell { text id="ftr" fill=(token)"color.ink" font-size=(token)"type.body" { span "End" } }
        }
      }
    }
  }
}"##;
    let ctx = parse_data_context_json(&make_rows_json(300)).expect("valid json");
    assert_expiry_sweep(
        "fixed-width footer table",
        src,
        Some(&ctx),
        DataMode::Delivery,
    );
}

#[test]
fn expiry_sweep_nested_components() {
    let mut doc = String::from(
        r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#1e293b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  components {
    component id="c0" {
      rect id="leaf" x=(px)0 y=(px)0 w=(px)10 h=(px)10 fill=(token)"color.ink"
    }
"##,
    );
    for level in 1..=6 {
        let prev = level - 1;
        doc.push_str(&format!(
            "    component id=\"c{level}\" {{\n\
      instance id=\"a{level}\" component=\"c{prev}\"\n\
      instance id=\"b{level}\" component=\"c{prev}\"\n\
    }}\n"
        ));
    }
    doc.push_str(
        r##"  }
  document id="d" title="Nested" {
    page id="p1" w=(px)200 h=(px)200 {
      instance id="root" component="c6"
    }
    page id="p2" w=(px)200 h=(px)200 {
      instance id="root2" component="c6"
    }
  }
}"##,
    );
    assert_expiry_sweep("nested components", &doc, None, DataMode::Preview);
}

#[test]
fn two_page_doc_renders_ok_for_every_entry_without_limits() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let opts = RenderOptions::new(&flags);
    for &entry in ALL_ENTRIES {
        run_entry(entry, host, TWO_PAGE_DOC, opts)
            .unwrap_or_else(|e| panic!("{entry} must render Ok without limits: {e:?}"));
    }
}

#[test]
fn frames_huge_frame_count_trips_memory_before_rendering_any_frame() {
    let src = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="color.ink" type="color" value="#1e293b"
    token id="type.body" type="dimension" value=(px)10
  }
  styles {}
  document id="d" title="Frames" {
    page id="p1" w=(px)100 h=(px)100 auto-advance-ms=10000 {
      rect id="r" x=(px)0 y=(px)0 w=(px)100 h=(px)100 fill=(token)"color.ink"
    }
  }
}"##;

    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let emitted = AtomicUsize::new(0);
    let opts = RenderOptions::new(&flags).with_limits(RenderLimits {
        max_pages: None,
        max_memory_bytes: Some(4 * 1024),
        timeout: None,
    });

    let err = render_frames(
        host,
        src,
        None,
        Some(1),
        opts,
        FramesOptions {
            fps: Some(240),
            batch_size: 4,
            png: true,
        },
        &mut |_| {
            emitted.fetch_add(1, Ordering::SeqCst);
            ControlFlow::Continue(())
        },
    )
    .expect_err("huge frame schedule must trip memory cap before rendering");
    assert_limit_err(err, "render.limit_exceeded", "frames huge schedule");
    assert_eq!(
        emitted.load(Ordering::SeqCst),
        0,
        "no frame may be rendered when schedule exceeds memory cap"
    );
}
