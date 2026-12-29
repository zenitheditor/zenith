# Changelog

All notable changes to Zenith will be documented in this file.

Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Zenith uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

The 0.0.11 entry is the first entry. It covers everything up to and including
0.0.11. Tags `v0.0.1` through `v0.0.10` predate this file and are folded into
it rather than reconstructed, so nothing in that entry is stated as a delta
against an earlier version. Every later entry is a delta against the one below
it.

---

## [Unreleased]

### Added

- **Delivery rendering mode:** pass `--delivery` (or `DataMode::Delivery`) so missing, null, wrong-type, or unparseable data fails with unsilenceable errors and produces no output. Sample fallback text is never emitted, and diagnostics never print data values.
- **Data-bound links:** spans now accept `link-ref` for dynamic URLs (`link` stays as preview fallback). In delivery mode, `LinkPolicy` checks dynamic, fixed, and markdown links against allowed schemes and hosts.
- **Language and direction:** pass `--lang` (BCP 47) and `--dir` (`ltr`, `rtl`, `auto`) to set HTML email `lang`/`dir` and PDF `/Lang`. Output is unchanged when omitted.
- **Template field list:** run `zenith render --fields` (or call `zenith_scene::document_fields_with_imports`) to list every reachable data field, its kinds, and the nodes that use it.
- **Internationalization (`zenith-intl`) & document `locale`:** added 42 CLDR 49.1.0 locales, document-level `locale="..."` and `numbers="auto|latn|native"` attributes, exact base-10 half-away-from-zero formatting for `currency`, `number`, `percent` (including CLDR NBSP and prefix `%`), and `date`, PDF `/Lang` fallback, `Op::SetDocumentLocale`, and `RenderLimits`.
- **Opt-in Indic & Southeast Asian script packs:** default builds embed Arabic, Hebrew, Tamil, CJK SC subset, and monochrome Emoji (`0 B` added). Enable `--features indic` (Devanagari, Bengali, `834 KB`), `--features sea` (Thai, Lao, Myanmar, Khmer, `753 KB`, plus pure-Rust `icu_segmenter` LSTM line breaking), or `--features extended` (both) on `zenith-scene`, `zenith-pipeline`, or `zenith-cli`.
- **Table aggregates & verification:** declare `aggregate id="..." op="sum|count" [field="..."]` and `verify aggregate="..." expected="..."` directly on `table` over `row repeat="..."` records, and display results with `field type="aggregate" target="<table>.<agg>" scope="page|running|brought-forward"`. Moving or hiding columns never changes which amounts are added or checked; no formulas or arithmetic between fields; diagnostics never print monetary values.
- **More table aggregates:** `op="first|last|min|max"` work next to `sum` and `count` in the `page`, `running`, and `brought-forward` scopes, with exact arithmetic and the same checks as `sum`. Where a scope has no value yet (for example `brought-forward` on page 1), the field draws nothing and reports `table.aggregate_absent_on_page`; it never prints 0. Host applications need no change.
- **`keep-with-total`:** `keep-with-total=N` on a paginated or flowing `table` keeps at least N body rows on the last page together with the footer rows. If N rows do not fit, as many as possible move and `table.keep_with_total_unmet` reports it. Tables without the attribute render as before. Host applications have nothing to change, except code that builds `TableNode { .. }` directly: add `keep_with_total: None`.
- **Prepared templates and a shaping cache:** `prepare_template` parses and validates a template once; pass the result with `RenderOptions::with_prepared` to render it many times with different data, also from several threads. It holds no data. Imports and config are read at prepare time, so prepare again when they change; assets, fonts and external text files are still read per render. A prepared template that does not belong to the given source, project folder or flags fails with `render.prepared_mismatch`. Inside one render, repeated words are now shaped once. That cache has a fixed byte cap and is dropped with the render, so no text carries over to another document. Host applications that build `RenderOptions { .. }` with every field listed must add `prepared: None`. Output is unchanged.
- **Groups and subtotals in repeating tables:** `row repeat="items" group-by="department"` groups consecutive records with the same value. Rows with `group-header="items"` directly before and `group-footer="items"` directly after it are drawn once per group, and `field type="aggregate" scope="group"` shows the subtotal there. A group that spans pages has one subtotal; a group header stays with its first record and a group footer with its last. Records are never sorted: sort the list first, or a value that comes back later gets a second subtotal and the warning `table.group_not_contiguous`. Wrong group rows fail with `table.group_invalid`. Host applications have nothing to change, except code that builds `TableRow { .. }` directly: it has new fields. Documents without groups are unchanged.
- **Time and memory limits per render:** `RenderLimits` now enforces `timeout` and `max_memory_bytes` next to `max_pages` in every entry point that takes `RenderOptions`. A render over a limit stops early with `render.limit_exceeded` and no output. The memory limit is a deterministic estimate (cloned rows and pages, scenes, images, raster surfaces, output), not process memory, so a document is accepted or refused the same way on every machine. A timeout needs a host clock (`Host::with_clock`); without one the call fails with `render.clock_missing`. `RenderLimits::recommended()` has no timeout: add `.with_timeout(RenderLimits::RECOMMENDED_TIMEOUT)` and a clock. Host applications that build `RenderLimits { .. }` with every field listed must add `timeout: None`; hosts that build `Host { .. }` directly must add `clock: None`. Without limits, output is unchanged.
- **Single-layout table pagination & uniform auto-width columns with footers:** `paginate_tables` passes its computed `TableLayout` (and once-collected diagnostics) through `resolve_table_flows` to `table/emit.rs` (skipping slices with page-dependent nodes), eliminating duplicate `compute_table_layout` passes. Auto-width tables with `footer-rows` now keep uniform column widths across all pages instead of resizing per page.
- **Architecture docs & public integration contract tests:** added `docs/integration-contract.md`, `docs/architecture.md`, and `zenith-pipeline/tests/contract/` (`contract_01_...`–`contract_11_...`). Auto-width tables with `footer-rows` now share column widths across all pages instead of re-measuring per page.

### Fixed

- **Editor:** Ctrl+Enter in an inspector text field applies the text without also opening Present mode.
- **Browser editor:** a first edit could stay unsaved in the browser, without an error, when a starter was opened right after the first visit to the welcome screen. The welcome screen no longer creates the draft database, and a save that takes longer than 10 seconds now asks you to download the document. The list of drafts no longer opens empty when it refreshes at the same moment. Host applications need no change.

## [0.4.0] — 2026-12-18

### Added

- **Native video export:** `zenith render --video OUT.mp4|.mkv` encodes video in-process with CPU H.264 (default) or AV1, plus optional NVENC GPU encoding. `--codec`, `--encoder`, and `--cq` configure the codec, encoder backend, and constant quality.
- **Email export:** `--email` exports responsive HTML emails, `--email-text` writes a plain-text companion part, and `--email-attachments` attaches referenced assets, backed by email-specific validation diagnostics.
- **Data-bound and paginated tables:** bind repeating table rows to external JSON data using `row repeat="<key>"` with `--data`, and split long tables across pages with `paginate=#true`, `repeat-header`, continuation-page validation, and perception checks.
- **Runtime tokens and deterministic PDFs:** override design tokens at render time and omit timestamps from PDF metadata so identical inputs always produce identical PDF bytes.
- **Raster motion parity:** frame and video exports render camera moves, `draw`/`write`, `follow`, code `lines`, and chart `series` identically to the HTML presenter.
- **Video pacing:** frame and video exports honor page `auto-advance` and `fps`, and page `hold step=N duration=…` sets the settled hold duration for a single step.
- **Frames manifest and JSON summary:** `manifest.json` records a step `timeline` and `events` for every cue, camera move, and page transition (`kind`, node, start, arrive, and end seconds, page box, and from/to pose), where `arrive_sec` marks when motion first reaches within 2% of its target. `--json` reports frame count, `fps`, and total duration.
- **Motion schema command:** `zenith schema motion` outputs the motion grammar, presets, triggers, transitions, easings, and per-exporter feature support.
- **Validation and parsing diagnostics:** added `motion.unknown_keyword`, `motion.unknown_target`, `motion.invalid_hold`, `motion.invalid_cue_entry`, `code.unknown_language`, and `text.collapsed_indent`, plus rejecting extra positional values on a `span` line with a `;` separator hint.
- **Font asset family warning:** rendering warns when a `font` asset registers a family that no `fontFamily` token references and prints the unused family name.
- **KDL syntax highlighting:** `code language="kdl"` (or `"zen"`) highlights `.zen` and KDL code blocks.
- **Fading code focus and chart reveal:** `lines` cues cross-fade code line focus and `series` cues fade chart series in over the cue `duration` and `easing` instead of switching in one frame.
- **Built-in design skill guidance:** updated the built-in design skill with guidance for slide visuals, plain copy, and cold-read critique.

### Changed

- **Cue poses and pivots:** cue pose fields act as end values relative to the authored placement and persist across cues. A cue with pose fields and no preset defaults to `move` and stays visible at step 0, and scale and rotation pivot on the node center.
- **Dithered frame gradients:** frame and video exports dither gradients to prevent 8-bit color banding.
- **Cached motion timelines:** multi-frame renders cache each page's compiled motion timeline instead of rebuilding it per frame.

### Removed

- **`--pipe-ffmpeg` and `--crf`:** replaced by native `--video` and `--cq` without requiring an external `ffmpeg` binary.

### Fixed

- **Nested morph and `follow` coordinates:** shape morphs and `follow` paths inside frames or groups now resolve in page coordinates.
- **Camera `focus` edge clamping:** zoomed `focus` targets near a page edge clamp to the page boundary instead of revealing space outside the page.
- **Frame-rate-independent clip length:** each step ends at the frame nearest its cumulative clip time so total clip length no longer shifts with `fps`.
- **Dashed strokes during `draw` cues:** dashed lines, rectangles, and ellipses keep their dash pattern while animating in frames and video instead of drawing solid until the end.
- **Atomic `--video` output:** `--video` creates missing parent directories, writes to a temporary partial file before renaming on success, closes the file handle before cleanup on Windows, rejects mismatched page sizes, and reuses the frame staging buffer cleanly.
- **Single-frame preview `fps` check:** single-frame motion previews reject `fps=0` like full frame exports instead of falling back to `30`.

## [0.3.0] — 2026-12-03

Deterministic Motion & Presentation Engine release: plain-text `.zen` motion grammar, analytical spring physics, topology-aware vector morphing, zero-dependency offline HTML presenter decks, streaming multi-core PNG/MP4 frame export, and browser editor Motion Inspector + Present Mode.

### Added

- **Declarative `.zen` motion grammar (`zenith-core`):** added `duration` and `easing` design tokens, page-level `transition`, `notes`, and `camera` keyframes, node-level `motion {}` blocks with `morph-key`, `stagger`, and click-step `cue` choreography (`fade-in`, `fade-up`, `fade-down`, `fade-left`, `fade-right`, `scale-in`, `pop`, `pulse`, `fade-out`, `draw`, `write`, `follow`, `lines`, `series`), canonical formatting, and 11 `motion.*` validation diagnostics.
- **Analytical physics & geometry math (`zenith-geometry`, `zenith-core`):** added closed-form damped harmonic spring ODE solver (underdamped, critical, overdamped) with Lyapunov energy settling, cubic-bezier easing, Rust-baked CSS `linear(...)` spring curves, premultiplied Oklab color/gradient interpolation, adaptive 5-point Gauss-Legendre `trim_path` and `sample_motion_path`, and `Paint`/`Hole`-aware Umeyama-Procrustes + Hungarian `GeometryMorph`.
- **Deterministic motion compiler & timeline engine (`zenith-motion`, `zenith-scene`):** new `zenith-motion` crate compiling `.zen` pages into deterministic reverse-step and continuous sub-step (`MotionQuery::StepProgress`) timelines, `CompiledBox` viewBox FLIP `TransformMorph` deltas, hierarchical linear-space Myers LCS text/equation morph planning, and `BeginNode`/`EndNode` opt-in SVG semantic grouping.
- **Zero-dependency offline HTML presenter (`zenith render --html`, `zenith-render`, `zenith-pipeline`):** exports single-file offline HTML decks with per-page `<defs>` ID prefixing, keyboard/touch/hash/BroadcastChannel navigation, speaker notes drawer, overview grid, Safari fallback easing, spring interruption, viewBox-space camera pan/zoom, delta `Follow` paths, `<defs>`-synced `GeometryMorph`, and `Escape` exit handoff.
- **PDF build-step expansion & streaming video export (`zenith-pipeline`, `zenith-cli`):** added `--expand-steps` for PDF handouts (one page per build step), streaming multi-core `--frames <DIR> --fps <N>` and `--pipe-ffmpeg <OUT.mp4>` with bounded memory (`batch_size = 16`), settled hold-frame caching, cross-page `fade`/`slide`/`TransformMorph`/`GeometryMorph` transitions, and `motion.preview_at`.
- **Motion transaction ops & Browser Editor UI (`zenith-tx`, `zenith-editor`, `zenith-cli`):** added comment-preserving `SetPageTransition`, `SetPageNotes`, `SetNodeMotion`, and `ClearNodeMotion` ops, `motion.inspect` and `doc.export` (`html`, `pdf_steps`) editor commands, right-rail **Motion** Inspector panel, full-viewport sandboxed **Present Mode** dialog (with SHA-256 CSP hash), and `examples/motion_showcase.zen`.

### Fixed

- Pruned removed node and subtree IDs from `page.motion.nodes` in `RemoveNode` transactions so `patch_source` round-trips cleanly on motion-authored documents.
- Guarded `BroadcastChannel` and `history.replaceState` in the embedded HTML presenter runtime so sandboxed `srcdoc` Present Mode iframes execute without opaque-origin `SecurityError`.
- Added `zenith-motion` to the crates.io release dependency tier in `.github/workflows/release.yml` and copied root `LICENSE` into `zenith-motion/LICENSE`.

## [0.2.0] — 2026-11-24

Major browser editor workspace & precision-layout upgrade for local + hosted `.zen` design workflows (`https://zenitheditor.github.io/zenith/`).

### Added

- **Multi-document Tab Bar & Non-destructive Home:** open multiple `.zen` files in tabs (`Ctrl+Tab` cycling, middle-click close, `+` new file) and switch to Home (`🏠`) without losing open tabs.
- **New `.zen` file modal & editable Page Size:** create custom-named `.zen` files with page size presets, custom `W × H`, `⇄` orientation swap, and background color (`Alt+N`, `Z` menu, Welcome `Custom size`, `⌘K`); rename files inline in the topbar; resize pages directly in the right Inspector.
- **Assets Browser & drag-onto-canvas:** dedicated left-rail **Assets** tab with live image/SVG thumbnails, drag-and-drop placement onto canvas coordinates, sibling `.zen` switcher, `+ Add` upload, search filter, and missing-asset `Locate` badges.
- **Persistent Workspace Folder Reconnect:** remembers your last opened `FileSystemDirectoryHandle` in IndexedDB for 1-click **`Reconnect <folder>`** across reloads.
- **Canvas Rulers (`⇧R`) & Alt-Hover Distance Redlines:** DPR-aware pixel rulers with selection edge bands, plus live `px` spacing redlines when holding `Alt` over sibling nodes or page edges.
- **Visual Auto-Layout, Boolean Ops & Layer Drag-Reorder:** Frame Auto-Layout controls (`Free / Row / Col / Grid`, `Gap`, `Pad`), 2-node Boolean Ops (`Union / Subtract / Intersect / Exclude`), Layer Tree drag-to-reorder, search filters for Layers and Tokens, hover eye/lock quick toggles, and select-on-right-click with shared Canvas + Layer Tree context menus.
- **Recent Files with Thumbnails & 5-tab Settings Modal:** compact 2-column Recent Files list directly on Home with cached preview thumbnails, automatic browser draft saving for local `.zen` files, and a tabbed Settings modal (`General`, `Editor`, `Fonts`, `Storage`, `Diagnostics`).

### Fixed

- Fixed WASM worker synchronization (`worker.project({ files })`) when importing missing external assets or inserting/dropping images.
- Fixed missing-asset banner to extract real `src="..."` / `import "..."` paths instead of asset IDs, pre-position OS pickers at the `.zen` file's folder (`startIn`), and offer 1-click `Auto-load folder…`.
- Fixed PNG/JPEG/WebP export dialog image lookup (`env.image`) and prevented duplicate `.zen` entries in `.zip` project bundles.
- Fixed inline canvas text editing contrast on dark designs and immediate inline edit trigger after placing a new Text node with `T`.
- Synced Welcome screen theme persistence with the editor layout store.

## [0.1.0] — 2026-11-24

First public minor release of **Zenith — Design as code** for human + AI agent collaboration: stable `.zen` v1 KDL syntax, deterministic pure-Rust PNG/SVG/PDF rendering (with CMYK, ICC, imposition, bleed/marks, and multilingual fallback fonts), multi-agent transactions & MCP server, and the full local + browser WASM visual editor (`https://zenitheditor.github.io/zenith/`).

### Added

- **Insert & drag-and-drop images on canvas:** drop PNG, JPEG, WebP, GIF, or SVG files directly onto the canvas (or click the **Insert image** tool) to attach project assets and insert `image` nodes in one transaction.
- **Layer organization & clipboard:** wired **Group (`⌘G`)**, **Ungroup (`⇧⌘G`)**, **Bring Forward / Send Backward / Front / Back (`⌘]` / `⌘[`)**, and **Copy / Cut / Paste (`⌘C` / `⌘X` / `⌘V`)** into the canvas shortcuts and right-click context menu.
- **Multi-page management:** added **Add**, **Duplicate**, and **Delete** page actions directly in the **Pages** tab.
- **In-app Color & Token swatch popover:** clicking any color swatch in the Inspector opens a floating picker with all document color tokens, hex + alpha slider, and one-click **`+ Save color as token`**.
- **Multi-select shared style editing:** batch-edit Fill token and Opacity across all selected nodes alongside Align & Distribute.

### Changed

- Cleaned up redundant `homepage` and unused workspace `description` fields across workspace `Cargo.toml` manifests for warning-free builds.
- Refreshed README editor screenshots in `assets/editor/` for the `v0.1.0` UI.

## [0.0.19] — 2026-11-24

### Added

- **Inline canvas text editing & structured Inspector (`zenith edit` and GitHub Pages):** double-click any text node, press `Enter`, or place a new `T` node to edit directly on the canvas; widened `256 px` Inspector promotes Text & Typography to the top for text nodes, separates sections cleanly, and evaluates arithmetic expressions (e.g. `600/2`) in numeric fields.
- **Visual token creation & live editing:** add color, dimension, font family, and weight tokens from the **Tokens** tab (`+ Add token`) and edit color tokens inline with live canvas updates via `tx.apply`.
- **Multi-format Export & `.zip` Project Bundle dialog (`doc.export`, `⇧⌘E`):** export `PNG`, `JPEG`, `WebP` (1×–4× scale + quality slider), vector `SVG`, strict `PDF` (Digital sRGB / Print CMYK 300 DPI, current page or all pages), `.zen`, and self-contained `.zip` bundles (`.zen` + project assets/fonts + optional PDF).
- **Smart missing-asset import & multi-select alignment:** automatically detects missing external images/fonts/imports in hosted mode and prompts to import files or attach the project folder; selecting 2+ nodes exposes a 6-way Align & Horizontal/Vertical Distribute bar.
- **Home/Recent navigation, Split-view auto-fit, and canvas right-click context menu:** deduplicated top-left menu with **Home & templates** and **Recent & browser drafts…**, automatic canvas fit when toggling Split view (`⇧1`/`⇧0`), and right-click canvas actions.

## [0.0.18] — 2026-11-24

### Added

- **Redesigned browser & hosted editor (`zenith edit` and GitHub Pages):** new 44 px top bar with Undo/Redo and hold-for-history popover, centered drawing tool pill (`Move`, `Text`, `Rectangle`, `Ellipse`, `Line`, `Hand`), `Design | Split | Code` segmented switch, tabbed left rail (`Layers`, `Pages`, `Tokens`), `⌘K` command palette, never-empty Page properties with drag-to-scrub numeric labels, WCAG AA light-first & dark themes, and a dedicated phone layout (`≤ 720 px`) with bottom sheets.
- **Engine history & drawing commands (`zenith-editor`):** added `history.list`, `history.goto`, and `node.add` (`rect`, `ellipse`, `line`, `text` backed by semantic design tokens).
- **Hosted Welcome screen, browser-local draft recovery, and six curated starters:** added Swiss exhibition poster (`Night Garden`), editorial field brief (`The harbor in focus`), prepress pipeline (`Proof to Press`), 16:9 keynote slide (`Deterministic Design`), 2-page hardware spec sheet (`Meridian M-04`), and 1:1 token card (`Design Like Code`), plus opt-in browser draft recovery and unified file/folder opening.
- **GitHub Pages release deployment workflow (`editor-pages.yml`):** gated on stable release tags on `main` with pre-deploy Chromium smoke tests, deterministic SHA-256 rollback archives, and post-deploy live HTTPS verification.

## [0.0.17] — 2026-11-23

### Added

- Use `(mm)`, `(cm)`, and `(in)` for physical dimensions in `.zen` files.
- Override PDF bleed and control 1-up press marks and color bars through CLI and MCP.
  CLI flags are `--bleed DIM`, `--marks`, `--no-marks`, and `--color-bars`.
- Style tables with rounded corners, alternating row fills, and selectable border styles.
- Add markers and value labels to line and area charts. Round the free ends of grouped bars.
- Format and align running fields with placeholders such as `Page {page} of {pages}`.

### Fixed

- Text and TOC entries honor style `line-height`. Footnotes have more space between entries.
- Orthogonal connectors leave and approach anchors from the outside of their shapes.

## [0.0.16] — 2026-11-23

### Added

- **Deterministic multi-agent transaction merge (`zenith_tx::merge_transactions`):** scopes concurrent `Transaction` batches by touched node/page/token/style/master/asset/document IDs (`BTreeSet`), merges disjoint edits cleanly in deterministic agent order, and reports exact overlapping-scope conflicts without silent overwrites.
- **Automatic overflow pagination (`zenith reflow <DOC.zen> [--apply] [--max-pages N] [--json]`):** spawns continuation pages for overflowing `chain="..."` text flows (preserving `master`, page size, bleed, margins, and layout) until all chained copy fits; dry-run by default with unified diff preview.
- **Editable SVG import (`zenith import svg <INPUT.svg> --out <OUT.zen>`):** converts vector SVGs (shapes, paths, arcs, transforms, group opacity) into native editable `.zen` `path` nodes with deduplicated `color.svg.*` and `size.stroke.*` design tokens (`--force`, `--name`, `--json`).
- **N-up gang-up (`--impose grid`) and cut-and-stack (`--impose cut-and-stack`) PDF imposition** with `--grid CxR` (default `2x2`), 2D outer-bleed preservation, and solid internal cut ticks (CLI `render`, `merge --combine`, and MCP `zenith_render`).
- **CMYK density control bars & 4-plate registration targets (`--color-bars`)** on imposed press sheets (CLI and MCP `zenith_render`).
- **Strict PDF/X `/DestOutputProfile` ICC embedding (`--icc-profile <PATH>`)** for 4-channel CMYK ICC profiles with ISO 15076-1 header validation.
- **Batch PDF press parity:** `zenith merge` and `zenith variant` PDF exports now honor document `colorspace="cmyk"`, and `zenith merge --combine` supports `--colorspace`, `--print`, `--impose`, `--grid`, `--marks`, and `--color-bars`.

### Fixed

- **KDL parser nesting-depth guard (`MAX_KDL_NESTING_DEPTH = 64`):** prevents stack-overflow crashes on adversarial deeply nested KDL inputs at the CLI, MCP, and browser editor trust boundaries.
- **`chart.overflow` lint now detects colliding own-labels inside squashed plot boxes** and suggests a `SetProperty` height/width fix.
- **PDF `/Link` annotation rects now track active scene transforms** (`PushTransform`, `PushScaleTranslate`, `PushTransformMatrix`), keeping clickable links aligned on imposed sheets and rotated text.
- **`zenith tx` `duplicate_page` `created` output now includes duplicated `safe-zone` and `fold` ids.**

## [0.0.15] — 2026-11-22

### Breaking

- **PDF page boxes and links use true physical points (`1 px = 0.75 pt`).** An A4 page now prints at exact 210 × 297 mm instead of 133%. PDF byte hashes change; PNG and SVG are unchanged.
- **Connector arrowheads pull shafts back cleanly.** Arrowhead shafts shorten inside the tip so blunt caps no longer poke past the point. Connector PNGs with arrowheads change.

### Added

- **CMYK PDF export & presets (`--colorspace srgb|cmyk`, `--print`).** Outputs native `DeviceCMYK` (K-only neutrals) with a PDF/X `FOGRA39` `OutputIntent`; `--print` enables CMYK + 300 DPI fallback in one flag, while `--colorspace srgb` forces RGB for digital sharing.
- **Print sheet imposition (`--impose`).** Arrange reading-order pages onto press sheets (`booklet`/`bifold`, `trifold`, `zfold`, `spread`/`2up`) with outer-bleed preservation, `--marks` (crop + dashed fold ticks), `--duplex long-edge`, `--creep <MM>`, and `--signature <N>`. Also available in MCP `zenith_render`.
- **Native vector SVG gradient strokes & diagonal `objectBoundingBox` gradients in PDF.** Gradient-stroked SVGs (e.g. logos) now export as crisp vector PDF shadings instead of rasterizing.
- **Batch PDF output (`zenith merge --format pdf`, `zenith variant --format pdf`, `merge --combine`).** Export multi-page row PDFs and combined PDFs from CLI and MCP `zenith_merge`.
- **Multilingual text & bundled fallback fonts.** Added Arabic, Hebrew, CJK, and monochrome emoji fallback fonts (bundled in CLI, fetched on demand in browser), UAX #9 bidi layout, and UAX #14 CJK line wrapping.
- **Print preflight & font embeddability diagnostics.** Added `image.effective_ppi`, `image.effective_ppi_target`, `ink.rich_black`, `ink.total_coverage`, and `font.not_embeddable`.
- **Variant layout overrides.** `variants` overrides now support `font-size`, `w`/`h` (`"hug"`/`"fill"`), and frame layout properties with full re-layout.
- **New `tx` ops & revision ergonomics.** Added `set_override`, `move_page`, and `swap_pages`; node ops now reach component children; `zenith tx` prints created ids and page order deltas; `tx.unknown_node` suggests closest ids and explains scoped ids; `zenith schema diagnostics <FILTER>` filters diagnostic codes; `zenith inspect` includes styles, fills, assets, masters, and overrides.
- **Frozen stability corpus.** Added a 39-document regression corpus pinned against `0.0.14` to guard parse, validate, format, and render stability.

### Changed

- **Shorter agent-facing CLI output.** Trimmed `zenith tx` diffs, `zenith schema ops`, `zenith tx --help`, and skill routing to reduce token overhead.
- **Print pages skip `image.upscale`** in favor of `image.effective_ppi`.
- **`zenith merge` enforces config policy on PNG as well as SVG**, failing rows on denied codes.

### Fixed

- **Outer page clip scopes no longer force whole-page PDF rasterization**, keeping sibling text and vectors selectable.
- **Connectors respect print bleed offsets** when `bleed > 0`.
- **Browser editor transfers fetched fonts as raw bytes** instead of base64 JSON.
- **Fallback-font runs align to the line baseline**, and hyphenated `code` words keep their monospace face.
- **`find_replace_text` now updates instance overrides, masters, and components.**
- **Variant-only tokens no longer trigger `token.unused`**, and invalid override geometry or `pct` units on `light`/`mesh` are properly reported.
- **Bundled Noto font notices now cite SIL OFL 1.1**, and `zenith schema node light` uses valid units.
- **Sibling nodes on one line without `;` now produce a clear parse error.**

---

## [0.0.14] — 2026-10-12

### Added

- **`zenith schema write`, `zenith tx --help`, and the starter output list `duplicate_node` and `duplicate_page`.** The `schema write` rules also say to check many pages in one call with `zenith render --contact-sheet`. Before, agents retyped each copy of a repeated row or page and looked at every page on its own. In a 3-brief build run they used `duplicate_node` and `duplicate_page` where they used neither before.
- **`zenith tx --apply --png OUT` renders the edited document in the same call.** An edit and a look at it are one step instead of two. `--page N` picks the page (default 1). The page renders before anything is written, so a page that does not render (`tx.png_failed`) leaves the document and the PNG as they were. A rejected edit writes neither file. `--png` may not name the document or the tx file, and its directory must exist, as for `zenith render --png`. If the PNG cannot be written after the edit, the result says the edit is written. The result adds a `png` object (`path`, `width`, `height`, `page`, `pages`) or a `png_error` string to `--json`, always as one object.
- **`content.placeholder` warns about sample text left in a document.** A text or shape node with `role="placeholder"`, or a span that is exactly the fill-command text `<new text>`, still holds sample content. `zenith validate` and `zenith tx` give one document-level warning that names the first six node ids and a count. It has no subject, so `allow "content.placeholder"` silences it. The text ops of `tx` (`set_span_text`, `replace_text`, `find_replace_text`) clear the mark on any node whose text they change, even when only part of the text changed. Other ops and other roles keep it. `role` holds one value, so a node that needs another role cannot also carry the mark. Every text node of every `zenith new --starter` layout carries the mark. In the benchmark, two runs delivered a starter with its sample text in place (1 of 7 and 1 of 17 required strings).

---

## [0.0.13] — 2026-10-12

### Added

- **`zenith schema write` and the `zenith new --starter` output list the common `tx` ops.** The ops are runnable JSON, from the same text as `zenith tx --help`, and a test keeps them identical. In a 4-brief build run with the skill on, `schema op` calls fell from 30 to 10 and the cost per run from $0.078 to $0.044.

### Changed

- **The skill leads with a starter or `zenith schema write`.** It no longer sends an agent to read `authoring-workflow.md` first or to discover syntax one `schema node` call at a time.

---

## [0.0.12] — 2026-10-12

### Added

- **KDL parse errors name the faulty line.** An unclosed block used to point at its opening `{`, often far above the mistake. The error now adds the line before which a `}` is likely missing, or the first line that does not parse on its own (a stray `)` or `"`).
- **`zenith_schema` over MCP has every CLI surface.** It adds `write`, `ports`, `brand`, `block`, `style`, and `defaults`.
- **`zenith new --starter` titles the document like `zenith new`.** Without `--name` the title is `Untitled` and the ids come from the file name, not the starter's sample person or event. `--landscape` makes the wider side the width, so `deck` and `card` stay wide. A starter's own tokens and styles replace a theme pack's with the same id. Printed commands quote a path with spaces.
- **`zenith schema write`** — one page with a working document, the layout rules, and the common attributes of `page`, `frame`, `text`, `rect`, `ellipse`, `line`, and `image`. Types and defaults come from the live schema, and a test validates and renders the example. `--help`, bare `zenith schema`, and the `zenith new --starter` output point to it. In a 4-brief build run it cut `schema node` calls from 27 to 3 and the first write from turn 8–12 to turn 6–9.
- **`zenith new --starter` prints a ready `tx --ops` command** with every single-span text slot id, and `zenith --help` lists the starter first.
- **`zenith perceive page`** — renders pages as `zenith render --png` does, then measures deterministic signals: luminance histogram, value zones, density map, edge map, ink bounds, optical balance, clearspace, and grid conformance. These are signals, not a judgement of design quality.
  - `--page N` or `--all-pages`. `--json` prints a `zenith-perceive-page-v1` envelope with every number rounded to 4 decimal places and no tool version.
  - `clearspace` reads the page margins and `grid_conformance` reads the construction guides. A metric reports `not_applicable` when the page declares no such input.
  - `zenith-cli/tests/perceive_hashes.json` pins the output of every example on every CI target.
- **`zenith_perceive` MCP tool** — the same envelope over MCP, read-only and confined to the server root.
- **Per-child `margin` in auto layout** — `margin`, `margin-x`, `margin-y`, `margin-top`, `margin-right`, `margin-bottom`, and `margin-left` on a child of a `row` or `column` frame. Margins add outer space around that child and never collapse, so one child moves without changing the frame's `gap`.
  - Precedence is side, then axis, then `margin`. A negative value is `node.invalid_value`.
  - Cross axis: `align` start, center, and end place the margin box. `align=stretch` shrinks the stretched size by the cross margins. A hugging frame includes its children's margins.
  - Margin on a grid child, an absolute child, or a child of an absolute frame has no effect and reports `layout.inert_attribute`.
  - `tx` `set_layout` takes the seven fields, and `null` clears one. The `tx.layout_managed` rejection names `margin_top` as the way to offset a child in the flow.
  - A document without margins renders byte-identically.
- **`zenith tx --ops`** — takes the transaction inline, as a `{"ops":[...]}` object or a bare array, so an edit needs no separate file. A file path or `--ops` is required, and not both.
- **`zenith schema op <unknown>` suggests ops.** It lists up to 12 ops whose names or summaries share a word with the name you typed, in place of the list of all 69. It prints the full list only when nothing matches.
- **`zenith new --starter <kind>`** — writes a finished layout to read and adapt: `flyer`, `letterhead`, `handout`, `deck`, `poster`, `menu`, `card`, or `report`. Each validates with no diagnostics at its own size and default theme. The command prints every text node's id and current text with the one `set_span_text` transaction that fills them, so a design is adapted in one call. A blank `zenith new` and `zenith schema` point at the starters.
  - The layout uses the theme contract (`color.*`, `size.*`, `radius.*`, `ui.*` styles, `defaults`), so `--theme` restyles it.
  - `--format`, `--width`, `--height`, and `--landscape` resize it. Type, spacing, margins, and the page box scale to fit the new page. `--pages` conflicts, because the page count comes from the starter.
  - The file gets a minted `doc-id` and a first history version. `--name` sets the project name, the title, and the ids.
  - `zenith-cli/tests/starter_hashes.json` pins the PNG, SVG, and PDF output of every starter on every CI target.

### Changed

- **`zenith inspect` prints a layout outline.** The human output is one line per node: kind, id, final box rounded to 0.1 px, `layout=` for a row, column or grid frame, and the text of a `text` node cut at 48 characters. It shows the final box of every compiled node, not only those that differ from the authored one, and no longer prints authored geometry or text ink bounds, which stay in `--json`. The JSON and the MCP `zenith_inspect` summary gain `text`, `spans`, and `layout` on the nodes that have them. `zenith new --starter` reads the same data for its text-slot list.
- **`set_fill`, `set_stroke`, and `set_stroke_width` accept a `frame`.** They rejected it with `tx.unsupported_property` although a frame paints a fill and stroke, so a button built as a frame could not be recolored by `tx`.
- **`zenith tx` reports what an edit introduces.** The result lists each Error and Warning that `zenith validate` shows on the result and did not show on the input, such as `text.overflow` or `layout.block_overlap`. A diagnostic counts as new by code and node, so an edit that only changes a measured value reports nothing. Before, a text edit that overflowed its box printed `diagnostics: (none)`. A new Warning gives `accepted (with warnings)`. A new Error, such as `text.fit_failed`, rejects the edit and writes nothing. A document that already has an error gives no baseline, so such an edit is never rejected for compile errors.
- **`text.overflow` in a row or column frame names the flow.** When the fix resizes an in-flow child along the frame's main axis (`h` in a column, `w` in a row), the message adds that a taller or wider box moves the siblings after it and a smaller `font-size` does not. The advice to set `h` reflowed the whole stack. A fix on the other axis gets no note.
- **`zenith schema node <kind>` prints a brief by default.** Attribute families such as `padding-x` and `margin-top` fold into their base row, and prose past about 600 characters is cut at a sentence, with a line naming `--notes`. `--notes` prints every row and the full text. `--json` is unchanged. `schema node text` drops from 9.0 KB to 4.4 KB and `frame` from 6.8 KB to 5.3 KB.
- **`zenith tx --help` lists common edits.** Eight runnable one-line ops cover text, fill, token, geometry, margin, add, remove, and visibility. A test checks that every op in the list exists. `--op` works as an alias of `--ops`.
- **`zenith tx` says whether it wrote the file.** The output gains `applied`. A dry run prints `applied: false (dry run, nothing written; add --apply to write the file)`, and `--json` carries `"applied": false`. Before, a dry run printed `changed: true` and a diff, which agents read as done. The MCP `zenith_tx` result carries `applied` too.
- **`zenith inspect` rounds boxes to 0.01 px.** The `box=` and `bounds=` values no longer print float noise such as `52.829999923706055`.

---

## [0.0.11] — 2026-10-10

A plain-text design format and a deterministic engine that agents and people edit, check, and render to PNG, SVG, and PDF.

### Added

- **`.zen` format** — KDL v2 text with `project`, `tokens`, `styles`, `document`, and `page` blocks. Every node carries a stable id.
  - `zenith new` scaffolds a valid document. The first edit stamps a ULID `doc-id` into the file.
  - Unknown nodes pass through unchanged, for forward compatibility.
  - `zenith fmt` writes the canonical form.
- **Design tokens** — `color` (sRGB and native CMYK), `dimension`, `number`, `fontFamily`, `fontWeight`, `gradient`, `shadow`, `filter`, and `mask`. Aliases chain, and a cycle is a diagnostic.
- **Node set** — `rect`, `ellipse`, `line`, `polygon`, `polyline`, `text`, `code`, `image`, `frame`, `group`, `pattern`, `shape`, `connector`, `chart`, `instance`, `field`, `footnote`, `toc`, and `table`.
- **Typography** — `rustybuzz` shaping with bundled Noto Sans and Noto Sans Mono, and font fallback.
  - Knuth–Liang hyphenation, drop caps, tab leaders, text runaround, and threaded text across `chain`ed boxes.
  - Inline spans: bold, italic, underline, strikethrough, highlight, inline code, and links.
  - `text src=` reads body copy from a `.md` or `.txt` file. `format="markdown"` parses inline marks and block structure.
  - `block role=` sets per-role typography at document, page, or text scope.
  - A missing glyph reports `font.glyph_missing`.
- **Visual effects** — linear and radial gradients, layered shadows, Gaussian blur, feathered masks, and 12 Porter-Duff blend modes. Also opacity cascade, per-corner radius, and image fit, clip shape, and object position.
- **Anchors** — 9-point placement against the page, a safe zone, the parent, or a sibling. Precedence is zone, then sibling, then parent, then page. Anchors resolve to explicit geometry. A node without an anchor renders the same as hand-placed coordinates.
- **Recipes** — a `recipes` block records how a generated motif was made: kind, seed, generator, params, palette tokens, and expanded node ids. Typed recipe transactions edit it.
- **Transaction engine** (`zenith tx`) — a typed op set for fill, stroke, geometry, structure, alignment, pages, tokens, find-replace, and more.
  - Dry-run is the default. `--apply` writes the file.
  - It enforces referential integrity and id uniqueness.
  - Each run reports a source diff, moved and resized boxes, affected ids, and an audit record.
  - `zenith fix` applies machine fixes for diagnostics, also dry-run by default.
- **Deterministic rendering** (`zenith render`) — the same bytes in give the same bytes out on any machine. The render path has no time, no randomness, no `HashMap`, no `unsafe`, and no C dependencies.
  - PNG through tiny-skia: one page, all pages, or facing-page spreads.
  - Self-contained SVG with outlined text and embedded assets.
  - Vector PDF with native DeviceRGB and CMYK, MediaBox, TrimBox, BleedBox, and no timestamps. Text is selectable and searchable, and links are clickable. Effects the PDF model lacks rasterize their enclosing scope, and a report lists each fallback.
  - `--scene` dumps the scene IR as JSON.
- **Validation** (`zenith validate`) — 70+ checks, each with a stable code, a message, the node id, and the source location.
  - Three severities: Error blocks rendering, Warning still renders, and Advisory is informational.
  - Checks cover references, raw visual literals instead of tokens, overflow, margins and safe zones, APCA contrast, colorspace and bleed, and the `variants`, `recipes`, and `provenance` blocks.
  - `--json` gives agents a machine-readable result.
- **Variants and data merge** — one design gives many outputs, deterministically.
  - `zenith variant` expands a `variants` block into named sizes, with per-target overrides. Output is PNG or SVG plus a `.zen` companion and a `zenith-variant-manifest-v1` manifest.
  - `zenith merge` renders one design per CSV row from `role="data.<column>"` bindings, for text and image columns. It writes a per-row report and a byte-reproducible manifest.
- **Connectors** — arrows whose endpoints derive from their `from` and `to` nodes, so they reroute when a node moves.
  - Named and divided outline anchors, and page `ports` that project through instances.
  - `straight`, `orthogonal`, and obstacle-avoiding `avoid` routes.
  - Self-loops, arrowheads, and `line-jumps="arc"` or `"gap"` at crossings.
- **Libraries** — packs export `<package>#<item>` items of kind `component`, `token`, or `action`.
  - Embedded packs: `@zenith/flowchart`, `@zenith/filters`, `@zenith/masks`, `@zenith/brand-kit`, and `@zenith/icons-lucide` (1745 icons).
  - A pack is a `.zen` file or a directory of `*.svg`. SVG icons convert to editable `path` nodes.
  - `zenith library search` ranks name over alias over tag. `library add` records `libraries` and `provenance`.
- **History and versions** — per-document history off the render path.
  - `undo` and `redo` walk an ephemeral session timeline of full snapshots.
  - `version` saves a named, content-addressed checkpoint (SHA-256 and DEFLATE). `restore` takes a name or a revspec.
  - `sync` records an edit made outside the engine.
  - Scratch candidates (`scratch`, `candidate`, `promote`, `finalize`) and portable `.zenithbundle` files (`bundle`, `unbundle`).
- **CLI** — the `zenith` binary. Every command takes `--json`, and `zenith schema` describes the authorable surface.
  - Author: `new`, `validate`, `fmt`, `tokens`, `inspect`.
  - Render: `render`. Edit: `tx`, `fix`, `edit`.
  - Variants: `variant`, `merge`. Library: `library list`, `search`, `show`, `add`. Theme: `theme new`.
  - History: `history`, `undo`, `redo`, `version`, `restore`, `sync`. Workspace: `scratch`, `candidate`, `promote`, `finalize`, `bundle`, `unbundle`.
  - Agent: `plugin install`, `plugin uninstall`, `plugin list`, `mcp`. `plugin install` writes a skill or rule file for Claude Code, Codex, OpenCode, Cursor, and other agents.
- **MCP server** (`zenith mcp`) — the full author loop as MCP tools, from `zenith_schema` to `zenith_render` and `zenith_merge`.
  - Results are trimmed JSON. Large and binary outputs return as resource links into a content-addressed store.
  - Six `zenith_editor_*` tools drive editor sessions: open, command, render, sessions, close, and attach to a running `zenith edit`.
  - Stdio is the default transport. The `http` feature adds Streamable HTTP at `/mcp` with a bearer token, loopback bind, Host and Origin checks, an 8 MiB body cap, and `--root` confinement.
  - The npm package `@zenitheditor/zenith-mcp` launches it through `npx`. `server.json` lists it in the MCP registry.
- **Browser editor** (`zenith edit`) — source and rendered canvas side by side. The source text is the source of truth.
  - Security: a 64-hex token from the OS RNG, new on every run, travels in the URL fragment and as a `Bearer` header only. The server binds to loopback unless `--allow-remote`. It checks Host and Origin.
  - Files: the engine reads only under the document's directory or `--root`. `..` and escaping symlinks are errors.
  - Ctrl-C, `SIGTERM`, and `SIGHUP` stop a clean session with exit code 0. With unsaved edits, the first signal warns, and a second discards them and exits with 130.
  - Panels: pages and layers, inspector, and diagnostics. A draggable divider and fullscreen buttons resize the split view.
  - Canvas: click, Shift-click, and band selection. Move, resize, and rotate one node or several as one selection, with snapping to nodes and the page.
  - Every canvas and inspector edit is a transaction. It patches the text in place and keeps comments and layout.
  - The canvas renders only the visible region at device resolution.
  - Undo and redo cover typing and canvas edits in one history. Agents drive the same session over `POST /api/cmd`.
- **Static editor site** — the same page with the engine as a `wasm32-wasip1` module in a Worker, and no server. It opens and saves files on the user's disk. `build-static-editor.mjs` builds the site and writes a CSP `_headers` file.
- **Wasm parity** — the wasm engine and native `zenith edit` give equal results on every example: the PNG SHA-256, diagnostics, a viewport render, and the text after each scripted gesture. An end-to-end test checks this.
- **Crates** — 14 crates on crates.io: 13 libraries and `zenith-tool`, which installs the `zenith` binary.
  - Libraries: `zenith-geometry`, `zenith-core`, `zenith-layout`, `zenith-raster`, `zenith-perception`, `zenith-scene`, `zenith-render`, `zenith-tx`, `zenith-session`, `zenith-zpx`, `zenith-producers`, `zenith-pipeline`, and `zenith-editor`.
  - `zenith-editor-wasm` is not published.
