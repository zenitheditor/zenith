# Zenith Architecture

Zenith is a pure-Rust deterministic document engine (`edition = "2024"`). It
parses `.zen` (KDL) templates, validates them against a typed schema, binds
structured data, lays out pages and tables, and renders PDF, PNG, SVG, and email
outputs via host-provided I/O traits.

For quick-start usage see [`README.md`](../README.md). For contributor
invariants and style rules see [`AGENTS.md`](../AGENTS.md). For the public
embedding contract (`Z1`–`Z11`) see
[`docs/integration-contract.md`](integration-contract.md).

## Build and Test

These match the workspace CI commands (see `.github/workflows/test.yml`):

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Optional script packs (default build size unchanged):

```bash
# Indic (Devanagari, Bengali) fonts
cargo test --workspace --locked --features zenith-tool/indic

# Southeast Asian (Thai, Lao, Myanmar, Khmer) fonts + LSTM line breaking
cargo test --workspace --locked --features zenith-tool/sea

# Both packs (used in CI)
cargo test --workspace --locked --features zenith-tool/extended
```

Contract tests only (public API surface used by host applications):

```bash
cargo test -p zenith-pipeline --test integration_contract --locked
```

## Workspace Map

| Crate | Responsibility |
|---|---|
| `zenith-geometry` | Pure paths, contours, booleans (zero Zenith deps). |
| `zenith-core` | KDL parser, AST, canonical formatter, schema, validation, diagnostic catalog. |
| `zenith-intl` | Pure-data CLDR 49.1.0 formatting for 42 locales (money, decimal, percent, date). |
| `zenith-fonts-fallback` | Optional embedded SIL OFL-1.1 fallback faces (`embed`, `embed-indic`, `embed-sea`). |
| `zenith-layout` | Text shaping (`rustybuzz` + `ttf-parser`) and optional SEA LSTM line breaking (`icu_segmenter`). |
| `zenith-raster` | Raster surface, blend modes, image adjustments. |
| `zenith-scene` | Backend-neutral scene IR, data substitution, table pagination & exact `i128` aggregates, email output. |
| `zenith-render` | Deterministic CPU PNG (`tiny-skia`), SVG, HTML deck, and vector PDF backends. |
| `zenith-tx` | Pure AST transaction ops, apply/dry-run engine, diffs, audit records. |
| `zenith-pipeline` | Host-trait orchestration (`SourceFs`, `ConfigSource`, `LocalFontSource`, `PageRunner`). No `std::fs` / `std::thread` / time. |
| `zenith-editor` / `zenith-editor-wasm` | Stateless editor engine and `wasm32-wasip1` command module. |
| `zenith-cli` (`zenith-tool`) | CLI binary wrapping `zenith-pipeline`. |

## Key Design Decisions

- **Determinism first:** Render paths use `BTreeMap`/`BTreeSet` only. Same bytes
  in produce the same bytes out on any machine.
- **No silent errors in delivery:** In `DataMode::Delivery`, missing fields,
  unknown locales, missing glyphs, clipped page numbers/totals, unsafe email
  URLs, and mismatched `verify` rules refuse output with typed errors.
- **Single-pass layout for uniform paginated tables:** `table_paginate.rs`
  computes `TableLayout` once per uniform paginated table and hands it through
  `table_flow.rs` to `table/emit.rs` (slices with page-dependent nodes always
  re-measure with final text).
- **Exact decimal & money math:** Table aggregates use `i128` minor units /
  fixed-scale decimals — never `f64` and never parsed display text.
- **Master-page aggregates:** `table_sums` walks each page's assigned master
  once; unknown aggregates emit one error naming master and field id, while
  cover pages without the target table skip drawing with a single advisory.
- **Enforced invariants:** See [`AGENTS.md`](../AGENTS.md) for the full list
  (no `unwrap`/`expect`/`panic!` in library code, `unsafe_code = "forbid"`, no
  `#[allow(...)]`, exhaustive matches on Zenith enums, wiring-only module
  roots).

## Known Limits

- `RenderLimits` is cooperative: parsing, validation, markdown resolution, and
  shaping one very long text node run to their end before the next timeout
  check. The memory limit is a deterministic estimate, not process memory.
- Table aggregates run on repeated rows (`row repeat`) only. Groups are runs of
  consecutive records; the engine never sorts, and groups have one level.
- Aggregate fields inside component instances or email outputs are not yet
  supported and return explicit errors.
- `zenith-intl` ships 42 CLDR 49.1.0 locales; CJK Bold is not bundled due to
  unsubsetted size (~17 MB) and can be supplied by the host via `LocalFontSource`.
- `hi-IN` and `th-TH` require enabling `indic`/`sea` (or host-supplied fonts)
  in `DataMode::Delivery`.
