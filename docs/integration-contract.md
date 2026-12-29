# Zenith Integration Contract

This document defines what a **host application** embedding Zenith may rely on
within a major version. Every promise has a stable identifier (`Z1`–`Z11`) and a
corresponding public-API test (`contract_01_...`–`contract_11_...`) in
[`zenith-pipeline/tests/contract/`](../zenith-pipeline/tests/contract/README.md).
A promise without a test is not a promise.

## Compatibility Rules

- Within a major version, changes are **additive only**. Existing valid `.zen`
  documents remain valid and render identically when new attributes are absent.
- Breaking behavior or removals require deprecation for at least **one minor
  version** before removal, plus a new major version.
- Every release entry in `CHANGELOG.md` documents what a host application must
  change (or explicitly states no action is required).

---

## Promises

### Z1 — Determinism (`contract_01_same_input_produces_identical_pdf_bytes`)
Given identical document source, data context, fonts, assets, and Zenith
version, rendering produces byte-for-byte identical PDF output across repeated
calls and machines. Render paths use ordered collections (`BTreeMap`/`BTreeSet`)
with no wall-clock time or randomness.

### Z2 — Strict Delivery Mode (`contract_02_delivery_rejects_missing_and_unknown_data`)
In `DataMode::Delivery`, missing bound fields, invalid values, unsupported
locales, and unresolvable aggregate targets produce error diagnostics and refuse
PDF output. Preview mode (`DataMode::Preview`) keeps authored samples and emits
warnings.

### Z3 — Aggregate Verification (`contract_03_verify_mismatch_refuses_pdf`)
Every declared `verify` rule on a table (including standalone rules with no
displayed field and multiple rules per table) is evaluated from exact `i128`
bound record data. A mismatch emits `table.verify_total_mismatch` (without
leaking monetary/data values in the message) and refuses PDF output.

### Z4 — Multi-Page Tables, Repeated Headers, and Carried Sums (`contract_04_multipage_table_headers_and_carried_sums`, `contract_04_group_subtotals_across_pages`)
A table with `paginate=#true` and `repeat-header=#true` splits whole rows across
pages without cutting a row in half, repeats header rows on continuation pages,
and computes exact `page`, `running`, and `brought-forward` aggregates from
bound `row repeat` records so `carried(page n) == running(page n - 1)`.
With `group-by`, each group of consecutive records gets one exact subtotal
(`scope="group"`), also when it spans pages; the subtotals add up to the final
`running` total.

### Z5 — Render Limits (`contract_05_render_page_limit_enforced`, `contract_05_render_time_and_memory_limits_enforced`)
When a host configures `RenderLimits`, a document over `max_pages`,
`max_memory_bytes`, or `timeout` fails cleanly with `render.limit_exceeded` and
no output rather than exhausting resources. The memory limit is a deterministic
estimate, not process memory: the same document gets the same answer on every
machine. The timeout is checked cooperatively and needs a host-supplied
`Clock`; a timeout without a clock fails with `render.clock_missing`.
`RenderLimits::recommended()` sets pages and memory, not the timeout.
`SpreadOptions` and `ViewOptions` carry no limits.

### Z6 — Host-Provided I/O Isolation (`contract_06_no_io_outside_host_traits`)
`zenith-pipeline`, `zenith-scene`, `zenith-render`, and `zenith-core` perform
no network calls and read no files outside the host-provided `SourceFs`,
`ConfigSource`, and `LocalFontSource` traits.

### Z7 — Concurrent Render Isolation (`contract_07_concurrent_renders_do_not_leak_data`, `contract_07_shared_prepared_template_does_not_leak_data`)
Running many renders concurrently (32 threads with distinct data payloads)
produces isolated outputs: no text or data from one render appears in another,
and no document data is retained after a render returns.
The same holds when the threads share one `PreparedTemplate`: it holds the
parsed template and its imports, never render data. A prepared template that does
not match the source, project folder, or flags fails with
`render.prepared_mismatch`.

### Z8 — Multilingual Rendering and Missing-Glyph Errors (`contract_08_multilingual_rtl_and_missing_glyph_error`)
Documents support BCP 47 `locale="..."` (42 CLDR 49.1.0 locales), RTL base
direction, PDF `/Lang`, and optional `indic`/`sea`/`extended` script packs. In
`DataMode::Delivery`, missing glyphs fail with `font.glyph_missing` naming the
missing character/script instead of silently printing tofu boxes.

### Z9 — Email Output from the Same Template Language (`contract_09_email_output_from_same_template`)
`render_email` compiles the same `.zen` template language into HTML, plain text,
and MIME-ready content, rejects unsafe URLs in `DataMode::Delivery`
(`email.unsafe_url`), and rejects unsupported paginated-aggregate fields in
Delivery (`email.delivery_unsupported_node`).

### Z10 — Typed Diagnostics with Stable Codes (`contract_10_errors_use_stable_codes`)
All validation, compile, and delivery failures surface as structured
`Diagnostic` values with stable `<namespace>.<snake_event>` codes registered
in `zenith-core/src/diag_catalog/`.

### Z11 — Work-Based Pagination Regression Check (`contract_11_table_pagination_is_linear_in_rows`)
For uniform fixed-column (or footer) paginated tables, per-row work scales
linearly with row count rather than quadratically. Tests assert bounded PDF
object/command growth and structural invariants rather than wall-clock
milliseconds.

---

## Not Yet Promised

- **A shaping cache shared between renders** (each render has its own bounded
  cache, dropped when the render ends).
