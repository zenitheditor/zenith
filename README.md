<div align="center">

# Zenith

<img src="assets/showcase/hero.png" alt="Zenith — give your AI agent the power to create and edit real designs" width="900">

<h3>Design as code — where humans and AI agents collaborate on real designs.</h3>

<p>
Plain-text <strong>.zen</strong> design files you can read, diff, review, validate, and edit visually in the browser or with an AI agent — compiled <strong>deterministically</strong> to pixel-exact PNG, self-contained SVG, and print-ready PDF.
</p>

<p>
  <a href="https://zenitheditor.github.io/zenith/"><strong>Try the editor ↗</strong></a> ·
  <a href="#install"><strong>Install</strong></a> ·
  <a href="#quick-start"><strong>Quick start</strong></a> ·
  <a href="#what-it-does"><strong>Features</strong></a> ·
  <a href="#validation--the-safety-net"><strong>Validation</strong></a> ·
  <a href="#command-surface"><strong>Commands</strong></a> ·
  <a href="#use-with-your-coding-agent"><strong>Agents</strong></a>
</p>

<p>
  <a href="https://zenitheditor.github.io/zenith/"><img src="https://img.shields.io/badge/editor-try%20in%20browser-0870a6" alt="Try Zenith editor in browser"></a>
  <a href="https://github.com/zenitheditor/zenith/actions/workflows/ci.yml"><img src="https://github.com/zenitheditor/zenith/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <a href="https://github.com/zenitheditor/zenith/releases"><img src="https://img.shields.io/github/v/release/zenitheditor/zenith?include_prereleases&label=release" alt="Latest GitHub release"></a>
  <a href="https://crates.io/crates/zenith-tool"><img src="https://img.shields.io/crates/v/zenith-tool?label=crates.io" alt="zenith-tool on crates.io"></a>
  <a href="https://crates.io/crates/zenith-tool"><img src="https://img.shields.io/crates/d/zenith-tool?label=downloads" alt="crates.io downloads"></a>
  <a href="https://registry.modelcontextprotocol.io/v0/servers/io.github.zenitheditor%2Fzenith/versions/latest"><img src="https://img.shields.io/badge/MCP-registry-5b5bd6" alt="MCP registry listing"></a>
  <a href="https://github.com/zenitheditor/zenith-showcase"><img src="https://img.shields.io/badge/showcase-examples-0a7f5a" alt="Zenith showcase examples"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/zenitheditor/zenith" alt="License"></a>
</p>

<sub><i>Every banner and diagram in this README is itself created using Zenith — source in <a href="assets/showcase">assets/showcase/</a>.</i></sub>

</div>

---

Zenith brings **design as code** to posters, decks, reports, diagrams, books, and print layouts. A `.zen` file is plain-text [KDL](https://kdl.dev) that both humans and AI agents can own together: agents generate and refactor layouts, tokens, and copy through validated transactions or MCP, while you inspect, drag, tweak, and polish the exact same file visually in the browser — and every build renders to the **same pixels every time** as PNG, self-contained SVG, or print-ready PDF.

## Try it in the browser

**[Open the live Zenith editor →](https://zenitheditor.github.io/zenith/)** — runs the full Rust engine locally in your browser via WebAssembly (nothing is uploaded). Start from six curated templates, open a `.zen` file or project folder your agent created, or run `zenith edit poster.zen` locally.

<p align="center">
  <a href="https://zenitheditor.github.io/zenith/">
    <img src="assets/editor/editor-split.png" alt="Zenith browser editor in Split view — plain-text .zen source on the left, live deterministic canvas and Inspector on the right" width="900">
  </a>
</p>

- **One source of truth for humans and AI:** drag, draw, or edit in the Inspector and Zenith patches the `.zen` text in place; let your coding agent edit the same file via CLI or MCP and see changes live.
- **Design, Split, or Code views:** switch seamlessly between a focused canvas, side-by-side KDL source, and inline diagnostics with live error underlines.
- **Token-governed & validated:** edit semantic colors, typography, and dimensions in one place with instant preflight diagnostics.

> The sections below are collapsed to keep this page skimmable — click any heading's ▸ to expand it. **Install** and **Quick start** are open by default.

## Install

The recommended way to install the `zenith` CLI is the install script, which detects your platform and downloads the matching prebuilt binary from GitHub Releases.

**Linux / macOS**

```bash
curl -fsSL https://raw.githubusercontent.com/zenitheditor/zenith/main/scripts/install.sh | sh
```

**Windows (PowerShell)**

```powershell
irm https://raw.githubusercontent.com/zenitheditor/zenith/main/scripts/install.ps1 | iex
```

Set `ZENITH_INSTALL_DIR` to change the install location (default `~/.local/bin`):

```bash
ZENITH_INSTALL_DIR=/usr/local/bin \
  curl -fsSL https://raw.githubusercontent.com/zenitheditor/zenith/main/scripts/install.sh | sh
```

### With cargo

```bash
cargo install zenith-tool    # from crates.io (installs the `zenith` binary)
cargo install --git https://github.com/zenitheditor/zenith zenith-tool   # from source
```

Fifteen library crates are published under their own names for Rust projects that build on the engine directly: `zenith-geometry`, `zenith-session`, `zenith-fonts-fallback`, `zenith-core`, `zenith-layout`, `zenith-raster`, `zenith-motion`, `zenith-scene`, `zenith-perception`, `zenith-zpx`, `zenith-render`, `zenith-tx`, `zenith-producers`, `zenith-pipeline`, and `zenith-editor`. `zenith-editor-wasm` and `zenith-editor-bench` are not published.

### With npm

```bash
npm install -g @zenitheditor/zenith-mcp
npx -y @zenitheditor/zenith-mcp --help
```

The npm package installs the matching prebuilt `zenith` binary from GitHub Releases and is focused
on the MCP Registry launch path. The unscoped `zenith` binary remains the Rust CLI.

### GitHub Releases

Download directly from [GitHub Releases](https://github.com/zenitheditor/zenith/releases):

| Platform | Architecture  | Asset                                 |
| :------- | :------------ | :------------------------------------ |
| Linux    | x86_64        | `zenith-<version>-linux-x64.tar.gz`   |
| Linux    | aarch64       | `zenith-<version>-linux-arm64.tar.gz` |
| macOS    | x86_64        | `zenith-<version>-macos-x64.tar.gz`   |
| macOS    | Apple Silicon | `zenith-<version>-macos-arm64.tar.gz` |
| Windows  | x86_64        | `zenith-<version>-windows-x64.zip`    |

### Update

```bash
zenith update                   # latest stable release
zenith update --pre             # latest prerelease
zenith update --version <tag>   # a specific release tag, e.g. the ones on the Releases page
```

Verify with `zenith --version`.

### Build from source

For local development or source installs:

```bash
git clone --recurse-submodules https://github.com/zenitheditor/zenith
cd zenith
cargo build --release
cargo install --path zenith-cli   # installs `zenith` to ~/.cargo/bin
./scripts/install.sh --local      # installs the local build to ~/.local/bin
```

The release binary lands at `target/release/zenith`. The build needs a C++ compiler for the OpenH264 video encoder behind `zenith render --video`. Everything else is pure Rust, and `unsafe` is forbidden in Zenith's own crates.

## Quick start

```bash
zenith validate examples/hello.zen          # report diagnostics (add --json for machine output)
zenith fmt examples/hello.zen               # canonical, idempotent formatting
zenith fix draft.zen --apply                # apply machine fixes (tokens, typos) in one step
zenith tokens examples/hello.zen            # list design tokens and their resolved values
zenith inspect examples/hello.zen           # print the node tree (read-only)
zenith render examples/hello.zen --png hello.png          # render to PNG

zenith render examples/multipage.zen --all-pages out/     # one PNG per page
zenith render examples/hello.zen --pdf hello.pdf          # print-ready PDF
zenith render examples/hello.zen --svg hello.svg          # self-contained SVG
zenith render examples/multipage.zen --svg page.svg --page 2
zenith render examples/multipage.zen --all-pages-svg svg-pages/
zenith render examples/hello.zen --scene scene.json       # dump the scene IR
```

| Export flag | Output |
| --- | --- |
| `--svg OUT` | Page 1 by default, with outlined text. |
| `--pdf OUT` | Every page in one PDF by default. |
| `--page N` | Selects one page for single-output flags, including PDF. |
| `--all-pages-svg DIR` | Writes `page-N.svg` in document order. |
| `--raster-scale F` | SVG/PDF fallback resolution. Finite `0 < F <= 4`, default 1. |
| `--scale F` | PNG output scale. Finite `0 < F <= 4`, default 1. |
| `--colorspace srgb\|cmyk` | Override PDF output colorspace (`cmyk` emits DeviceCMYK + `FOGRA39` PDF/X `OutputIntent`). |
| `--print` | Press-ready PDF preset (`--colorspace cmyk` + 300 DPI fallback `--raster-scale 3.125`). |
| `--icc-profile PATH` | Embed a 4-channel CMYK ICC profile as PDF/X `/DestOutputProfile` (implies CMYK). |
| `--impose MODE` | Press sheet imposition for multi-page PDFs (`booklet`, `trifold`, `zfold`, `spread`), with `--marks`, `--duplex`, `--creep`, and `--signature`. |
| `--deny render.svg_rasterized` | Blocks SVG exports requiring raster fallback. |
| `--deny render.pdf_rasterized` | Blocks PDF exports requiring raster fallback. |

- **SVG assets:** RGB colors and embedded image assets keep the artifact self-contained.
- **SVG text:** Outlines preserve appearance and lose editing, selection, and search.
- **SVG fallback:** Effects capture their complete scope. Non-normal blends capture the page. Crossed scopes and bitmap glyphs require capture.
- **PDF fallback:** Unsupported features capture their required scope or page. Captured text loses selection and search. Captured links lose click targets.
- **Resolution:** `--raster-scale` changes fallback pixels without changing vector geometry or page dimensions. Existing bitmap assets retain source resolution.
- **Reports:** `render.svg_rasterized` and `render.pdf_rasterized` report pages, command ranges, and reasons. JSON includes structured rasterized regions.
- **PDF errors:** CLI and MCP reject capture and resource errors. Legacy library APIs returning `Vec<u8>` retain compatibility emission. Use report APIs for strict errors.
- **Policy:** Blocking diagnostics prevent output writes. Read the export report after source validation.
- **Writes:** Each file uses a temporary sibling and rename. Write errors preserve existing destinations. Earlier committed outputs can remain after later I/O errors.
- **Batch reports:** Partial rows and variants retain committed paths with failed status. Manifest write errors retain batch error counts.
- **Filesystem limits:** Writes reject read-only destinations. Symlink outputs replace the resolved target and retain the link. Replacement preserves permissions and leaves other hard links unchanged. Crash durability is not guaranteed.

```bash
zenith render examples/multipage.zen --pdf book.pdf --raster-scale 2 --json
zenith render examples/hello.zen --svg hello.svg --raster-scale 2 --json
```

The smallest valid document:

```kdl
zenith version=1 {
  project id="proj.hello" name="Hello Zenith"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#f8fafc"
    token id="color.ink" type="color" value="#111827"
    token id="font.body" type="fontFamily" value="Noto Sans"
    token id="size.heading" type="dimension" value=(px)42
  }
  styles {}
  document id="doc.hello" title="Hello Zenith" {
    page id="page.hello" w=(px)480 h=(px)160 {
      rect id="rect.bg" x=(px)0 y=(px)0 w=(px)480 h=(px)160 fill=(token)"color.bg"
      text id="text.hello" x=(px)24 y=(px)24 w=(px)432 h=(px)112 fill=(token)"color.ink" font-family=(token)"font.body" font-size=(token)"size.heading" { span "Hello Zenith" }
    }
  }
}
```

See [`examples/`](./examples) for runnable `.zen` files covering shapes, rich text, inline `markdown` (loaded from an external file), code blocks, images, frames/groups, multi-page documents and styles, plus the richer features — `gradient`, `shadow`, `blur`, `filter`, `mask`, `table`, `flowchart` (shapes + connectors), charts (bar/line/area/pie/donut/sparkline, with legends, value labels, and data binding), and `anchors`.

## Why

<details><summary>Code got source control, types, tests, and PRs. Design files got none of that — and that hurts people and blocks AI.</summary>

Code got source control, types, tests, and pull requests. Design files got none of that. They're opaque blobs — you can't diff them, you can't review a change, and the same file can render differently on different machines.

That's a problem for people, and it's a bigger problem for AI. Agents can already write code and open pull requests, because code is text they can read and reason about. Drop them into a design tool and they go blind. Ask an agent to "make the heading brand red and tighten the layout" and there's nothing safe to grab onto — no stable target, no validation, no preview, no way to check the result.

Zenith fixes that. The goal is to make design files as safe to automate as code:

- **Plain text** you own — readable, diffable, yours forever.
- **Stable IDs** so every change is a reviewable patch, not a mouse drag.
- **Deterministic rendering** — the same file always produces the same pixels.
- **Real validation** — text fits, colors come from the design system, nothing falls off the page.
- **Safe edits** — every change is a typed transaction, checked and previewable before it lands, with a source diff and an audit record.

</details>

## It's not AI image generation

<details><summary>The opposite of an image model: Zenith generates the editable <em>design</em>, not a flat picture.</summary>

This is the most common mix-up, so it's worth being blunt: Zenith is the opposite of an image model like Nano Banana, ChatGPT image, or Grok Imagine.

An image generator gives you a flat picture. It's a bag of pixels — you can't open it up and move the logo, you can't force the headline to use your exact brand color, and asking for "the same thing but with a different date" gives you a different image. There's nothing to edit, review, or guarantee.

Zenith doesn't generate a picture. It generates the _design itself_ — a structured, editable document where every element is real and addressable. An agent (or a person) can change one line, swap a color token, or regenerate a hundred on-brand variants, and every render is exact and repeatable. AI writes and edits the source; Zenith guarantees what it means and how it looks.

</details>

## Agent-native first, not a tool with an API bolted on

<details><summary>The foundation is a programmatic, deterministic engine; the visual editor is a client on top — automation is the front door.</summary>

Most design tools are built for a human dragging boxes, and an automation API gets added later as an afterthought — a thin, limited layer over a model that was never meant to be driven by software.

Zenith is built the other way around. The foundation is a programmatic, text-based, deterministic engine. Agents, scripts, and the command line drive it directly. So automation isn't a side door; it's the front door.

**The editor.** The engine and the CLI are the surface an AI agent drives. The [browser editor](#browser-editor) is a client on top of the same engine: a designer nudges a box, an agent restyles a hundred variants, and both operate on the identical deterministic core with the same validation, transactions, and version history. The GUI is not a separate product with automation bolted on.

</details>

## How it works

<details><summary>One deterministic pipeline: parse + validate → AST → compile → scene IR → render (PNG/SVG/PDF).</summary>

A `.zen` document flows through a single deterministic pipeline. Each stage is a separate crate with a clean contract boundary, so a GPU backend or an editor can consume the same scene IR:

<p align="center"><img src="assets/showcase/pipeline.png" alt="Pipeline: .zen source → validate → compile → scene IR → render" width="900"></p>

<sub><i>Rendered by Zenith — source: <a href="assets/showcase/pipeline.zen"><code>assets/showcase/pipeline.zen</code></a>.</i></sub>

```text
  design.zen  (KDL plain text)
       │  parse + validate           zenith-core   →  diagnostics (Error/Warning/Advisory)
       ▼
  Document AST  ──transaction ops──▶  Document AST'  zenith-tx  →  dry-run / apply + audit record
       │  compile                    zenith-scene + zenith-layout
       │    · resolve tokens, geometry, anchors
       │    · shape text (rustybuzz), wrap, hyphenate
       ▼
  Scene IR  (backend-neutral display list)
       │  render                     zenith-render
       ├─▶ PNG   (tiny-skia, byte-identical)
       ├─▶ SVG   (outlined text, embedded assets)
       └─▶ PDF   (vector, native CMYK, bleed / trim / crop)

  local history / undo / versions    zenith-session   (off the render path; never affects pixels)
```

Everything that touches the render path is **deterministic**: no time, no randomness, no `HashMap`, no `unsafe` in Zenith's own code. The same bytes in always produce the same bytes out, on any machine. Every dependency is pure Rust except one: `--video` links the OpenH264 C++ library through vidr.

</details>

## What it does

<details><summary>Tokens, a full node set, real typography, visual effects, anchors, recipes, a transaction engine, deterministic PNG/SVG/PDF, history, libraries, and data-merge.</summary>

- **Scaffold & identity** — `zenith new` creates a ready-to-edit document (minimal valid template, or a finished themeable layout with `--starter flyer|letterhead|handout|deck|poster|menu|card|report`, default `.zen` extension, parent dirs created) with a stable `doc-id` minted on first write; any `.zen` gains its identity and workspace store transparently on the first edit — no manual setup step.
- **Plain-text `.zen` format** — KDL v2 source with `project` / `tokens` / `styles` / `document` / `page` structure; every node carries a stable id.
- **Design tokens** — `color` (sRGB **and** native CMYK), `dimension`, `number`, `fontFamily`, `fontWeight`, `gradient` (linear/radial), `shadow`, `filter`, and `mask`, with alias chains and cycle detection.
- **A full node set** — `rect`, `ellipse`, `line`, `polygon`, `polyline`, `text`, `code`, `image`, `frame`, `group`, `pattern`, `shape`, `connector`, `chart`, `instance`, `field`, `footnote`, `toc`, and `table`, plus lossless pass-through of unknown nodes for forward compatibility.
- **Real typography** — `rustybuzz` shaping with bundled Noto Sans / Noto Sans Mono, font fallback, Knuth–Liang hyphenation, rich inline spans (bold/italic/underline/strikethrough/highlight/inline-code/link), threaded text flow (chains), drop-caps, tab-leaders, text runaround, and a `font.glyph_missing` diagnostic when a glyph is unavailable.
- **Lean long-form text** — keep the `.zen` small by sourcing body copy from an external `.md`/`.txt` file (`text src="copy/article.md"`) or a data field, and opt into **markdown** (`format="markdown"`) for both inline marks (`**bold**`, `*italic*`, `==highlight==`, `++underline++`, `~~strike~~`, `` `code` ``, `[label](url)`) and full **block structure** — `# headings` (h1–h6), blank-line paragraphs, blockquotes, ordered/unordered lists, fenced code blocks, and `---` rules. Per-role typography (font, size, weight, fill, spacing) is controlled by `block role="h1" …` declarations at document, page, or text scope (cascade: text > page > doc), so the `.zen` owns all layout and styling while the `.md` file stays pure prose. For long-form content that exceeds one box, link multiple `text` nodes with `chain` for manual pagination; a `text.overflow` warning fires when content doesn't fit.
- **Visual effects** — linear & radial gradients, layered shadows, Gaussian blur, feathered masks, 12 Porter-Duff blend modes, opacity cascade, per-corner radius, and image fit / clip-shape / object-position.
- **Anchors** — 9-point placement relative to the page, a safe-zone, the parent container, or a sibling node (precedence: zone > sibling > parent > page), all materializing to explicit, deterministic geometry (absent anchor = byte-identical to hand-placed coordinates).
- **Procedural recipes** — a `recipes` provenance block records how a generated motif was made (kind, seed, generator, params, palette tokens, expanded node ids), inspectable and editable via typed recipe transactions, so procedural visuals stay reproducible and re-tunable.
- **Transaction engine** — a typed op set (set fill/stroke/geometry, add/remove/reparent/group, align/distribute, page ops (add, move, swap, reorder), instance overrides, token ops, find-replace, pattern detach, and more) applied as **dry-run by default**, with referential-integrity and id-uniqueness enforcement, a source diff, moved/resized node boxes, affected node ids, and an audit record.
- **Deterministic rendering** — pixel-exact PNG via tiny-skia and print-ready PDF (native DeviceRGB/CMYK, MediaBox/TrimBox/BleedBox in points at 1 px = 0.75 pt, no embedded timestamps), single page, all pages, or facing-page spreads. The scene IR can be dumped to JSON.
- **Real PDF text, not pictures** — PDF output embeds genuine, selectable / searchable / indexable text (subsetted fonts + ToUnicode) and clickable hyperlinks by default; set `selectable=#false` on a `text`/`code` node to render it as outlines instead. `--embed-full-fonts` embeds whole faces in place of subsets. Opaque linear and radial gradients retain native shading. Bitmap glyphs, translucent gradients, and gradients with outer or non-strict stop offsets rasterize their complete enclosing scopes. Effects and compositing layers requiring group opacity rasterize their complete enclosing scopes. Non-normal blends rasterize the whole page to preserve the backdrop. Text and links inside rasterized ranges lose selectability and clickability. Text outside those ranges retains native PDF behavior. Imported SVG paths with supported fills and solid strokes retain native vectors. Imported radial gradients, gradient strokes, patterns, clips, masks, filters, nested images, and unsupported paint transforms rasterize their complete enclosing scopes at page pixel resolution. SVG group opacity and placement opacity use the same fallback.
- **Local history** — per-document identity (ULID doc-id stamped in the file, ignored by the renderer), an ephemeral session DAG for undo/redo, and a durable content-addressed version store (SHA-256 + DEFLATE) with named versions and restore — entirely off the render path.
- **Workspace scratch candidates** — content-addressed `.zen` snapshots for design exploration, stored alongside history: `scratch new` records a candidate, `scratch list`/`show` review them, `candidate` transitions their lifecycle (draft → selected | rejected), `promote --into <page>` merges a selected candidate into the deliverable, and `finalize` drops the rejected ones. `bundle`/`unbundle` pack the whole per-doc store (history + scratch) into a portable, deterministic `.zenithbundle`.
- **Library subsystem** — embedded preset packs (`@zenith/flowchart`, `@zenith/filters`, `@zenith/masks`, `@zenith/brand-kit`); `library add` materializes an item into a self-contained document with `libraries` + `provenance` tracking. Inspect any item with `zenith library show <pkg>#<item>`.
- **AI-asset provenance** — when an image/illustration from an image model is composed in as an `asset`, Zenith records how it was made: `ai-prompt`, `ai-model`, `ai-provider`, `ai-seed`, `ai-license`, `ai-source-rights`, `ai-safety-status`, `ai-reuse-policy` (alongside the `sha256` content lock). Run `zenith schema asset` for the full field list.
- **Variable-data merge** — `role="data.<column>"` bindings drive CSV mail-merge across text and image columns and multi-page templates, with a per-row JSON report and a byte-reproducible manifest.
- **Self-describing CLI** — `zenith schema` emits the authorable surface (every node kind + its attributes, the transaction op set, token types, and the `page`/`asset`/`document`/`variant`/`diagnostics`/`brand` surfaces) as human text or `--json`, so an agent discovers what it can author from the CLI itself rather than guessing — paired with `zenith validate`'s actionable diagnostics for the fix loop.

</details>

## Validation — the safety net

<details><summary>70+ checks (Error / Warning / Advisory) that catch what's wrong, risky, or off-brand <em>before</em> you render or print.</summary>

`zenith validate file.zen` is the step that makes design files safe to edit and trustworthy to ship. It's like a compiler's type-checker, but for a document: it reads the source and reports everything that is wrong, risky, or off-brand **before** you render or print — so an agent (or you) never has to "render it and eyeball it" to find out something broke.

It runs **70+ checks**, each reported as a diagnostic with a stable code (e.g. `text.overflow`), a human message, the offending node id, and the source location. Every diagnostic has one of three severities:

| Severity     | Meaning                                            | Effect                                                                                 |
| ------------ | -------------------------------------------------- | -------------------------------------------------------------------------------------- |
| **Error**    | A definite problem that would produce wrong output | **Blocks rendering** — `render` refuses and `validate` exits non-zero until it's fixed |
| **Warning**  | A likely problem or risky construct                | Output still produced; worth a look                                                    |
| **Advisory** | Informational note                                 | Never blocks; just FYI                                                                 |

What it actually checks, in plain terms:

- **Structure & references resolve** — every node id is unique and every reference points at something real: token refs, image assets, connector targets, fields, masters/sections (`id.duplicate`, `token.unknown_reference`, `asset.unknown_reference`, `connector.missing_target`). No dangling links, no typos that silently render nothing.
- **Design-system discipline** — visual properties must come from **tokens, not raw hex** (`token.raw_visual_literal`), so a brand change is one edit; it also flags cyclic, mistyped, or unused tokens (`token.cyclic_reference`, `token.type_mismatch`, `token.unused`).
- **Nothing falls off or overflows** — geometry is present and on-canvas, text actually fits its box, children stay inside their frame, and content respects page margins and safe zones (`node.missing_geometry`, `text.overflow`, `text.fit_failed`, `frame.child_overflow`, `margin.violation`, `safe_zone.violation`). Anchors must resolve to a real reference frame (`anchor.unresolved_sibling`, `anchor.cycle`).
- **Readable & print-ready** — text/background contrast is checked against **WCAG 3 (APCA)** (`contrast.low`); colorspace, bleed, and page parity are validated so a PDF is actually printable (`document.invalid_colorspace`, `page.invalid_bleed`). On a print page (a `bleed`, or `colorspace="cmyk"`), preflight checks image resolution against 150 and 300 ppi (`image.effective_ppi`, `image.effective_ppi_target`), rich black on text under 24 px (`ink.rich_black`), and CMYK ink over 300% (`ink.total_coverage`). A font whose license forbids embedding is reported before PDF export (`font.not_embeddable`).
- **Model integrity** — the newer `variants`, `recipes`, and `provenance` blocks are checked too, so generated/derived work stays consistent (`variant.unknown_source`, `recipe.unknown_palette_token`).

Why it matters:

- **For people** — you catch "the headline ran off the page", "this grey-on-grey is unreadable", "that color isn't a brand token", or "the print file has the wrong colorspace" _before_ exporting, not after.
- **For agents** — `zenith validate --json` is a precise, machine-readable contract. An agent edits the source, validates, and _knows_ whether the change is sound — the safety net that makes hands-off editing trustworthy.

<p align="center"><img src="assets/showcase/loop.png" alt="The agentic loop: author → validate → render → inspect → edit" width="620"></p>

<sub><i>Rendered by Zenith — source: <a href="assets/showcase/loop.zen"><code>assets/showcase/loop.zen</code></a>.</i></sub>

</details>

### Perception

<details><summary>Deterministic signals measured from the render. Signals, not taste: no aesthetic score, no vision model.</summary>

`zenith perceive page file.zen [--page N | --all-pages] [--json]` renders each page as `zenith render --png` does at scale 1. It then measures the trim box (a bleed is cut off). `zenith perceive vector` measures path geometry from the source instead.

The output describes pixels and declared geometry. It is not a judgement of design quality. Read it as evidence, then decide.

| Metric | What it measures |
| --- | --- |
| `histogram` | Ten-bin Rec.709 luminance histogram, with min, max, and mean. |
| `value_zones` | Pixel count, mean, and spread per zone: shadow below 1/3, midtone below 2/3, highlight above. |
| `density_map` | Luminance contrast energy in up to 4 × 4 cells, the strongest cell, and the 70/20/10 energy split. |
| `edge_map` | Luminance steps between neighbour pixels. Hard at 0.25 and above, lost below 0.03. |
| `optical_balance` | Offset of the ink centre from the page centre, in px and as a fraction of the page. |
| `clearspace` | Distance from the ink to each page edge, against the smallest declared page margin. |
| `grid_conformance` | Largest distance from a top-level node box corner (plus the union corners and centre) to the nearest construction guide. |

Ink is every pixel that differs from the most common pixel of the page.

How to read `--json`:

- `schema` is `1`. A breaking change to the shape bumps it. The envelope has no tool version, so a release does not change its bytes.
- `pages[].metrics.<name>.status` is `measured` or `not_applicable`. A `not_applicable` metric carries a `reason`.
- `clearspace` needs all four margins: `margin-top`, `margin-bottom`, `margin-inner`, and `margin-outer` (page or document). `grid_conformance` needs a `construction` block with `segment` or `circle` guides. No metric invents a threshold or an input.
- Each measured metric has a `diagnostics` array of `code`, `severity` (`info` or `warning`), and `message`.
- Every non-integer number is rounded half away from zero to `decimals` (4) places.
- The exit code is 0 when the pages measure. A perception diagnostic is a signal and never fails the command. Hard validation errors block it, as they block `render`.

Determinism: the same document gives the same bytes on every target. `zenith-cli/tests/perceive_hashes.json` pins the output of every example on Linux x64 and arm64, macOS arm64 and x64, and Windows x64. MCP exposes the same envelope as `zenith_perceive` (`doc`, `page`, `all_pages`).

</details>

## Variants

<details><summary>Two ways to generate many outputs from one design: <code>zenith variant</code> (sizes) and <code>zenith merge</code> (data).</summary>

Two complementary ways to generate many outputs from one design — one varies **size**, the other varies **content**.

<p align="center"><img src="assets/showcase/variants.png" alt="One canonical design rendered at square, story, and banner sizes" width="900"></p>

<sub><i>Rendered by Zenith — source: <a href="assets/showcase/variants.zen"><code>assets/showcase/variants.zen</code></a>.</i></sub>

### Size / format variants (`zenith variant`)

A `variants` block expands one canonical page into named target sizes. Each target produces a `.zen` companion and PNG or SVG image. Per-target `override`s change visibility, text, geometry, fill, and `font-size`. On a layout frame they also change `layout`, `gap`, `padding*`, `justify`, `align`, and `wrap`, and auto-layout runs again at the new size. Source token edits propagate to every variant. Anchored nodes reflow to each size.

```kdl
variants {
  variant id="story" source="page.main" w=(px)1080 h=(px)1920 {
    override node="root" w=(px)1080 h=(px)1920 padding-y=(px)120
    override node="title" font-size=(token)"size.title.story"
    override node="stats" layout="column" gap=(px)32
  }
  variant id="banner" source="page.main" w=(px)1920 h=(px)1080 {
    override node="root" w=(px)1920 h=(px)1080
    override node="main" layout="row" gap=(px)96 align="center"
    override node="hero" w="fill"
  }
}
```

[`examples/variants.zen`](examples/variants.zen) retargets one auto-layout square to a story and a banner this way.

```bash
zenith variant poster.zen --out-dir out/ --manifest manifest.json
zenith variant poster.zen --out-dir svg/ --format svg --raster-scale 2
```

| Batch flag | Contract |
| --- | --- |
| `--format png\|svg` | Selects PNG or SVG. PNG is the default. SVG variants retain `.zen` companions. |
| `--raster-scale F` | SVG only. Finite `0 < F <= 4`, default 1. |
| `--manifest PATH` | Records committed outputs, including partial entries with failed status. |

Batch commands have no `--deny` flags. Document, local, and global policy govern fallback diagnostics. Denied fallback prevents writes for that variant. I/O errors can leave earlier outputs. There is no batch rollback.

Generation is deterministic (same source → byte-identical outputs + manifest, `schema: zenith-variant-manifest-v1`).

### Data mail-merge (`zenith merge`)

One template plus a CSV becomes **one rendered design per row** — for localized posts, personalized graphics, certificates, or campaign variants. Mark the variable text/image nodes with `role="data.<column>"` (the columns are the CSV header), then merge:

```kdl
# in poster.zen — bind the headline to the CSV "name" column:
text id="hero.name" role="data.name" x=(px)60 y=(px)160 w=(px)680 h=(px)90 fill=(token)"color.ink" font-family=(token)"font.body" font-size=(token)"size.heading" { span "Name" }
```

```bash
zenith merge poster.zen people.csv --out-dir out/ --name-by name --manifest manifest.json
zenith merge poster.zen people.csv --out-dir svg/ --name-by name --format svg --raster-scale 2
```

PNG is the default merge format. Multi-page filenames include `-page-N` before `.png` or `.svg`. SVG fallback diagnostics respect document, local, and global policy. Denied fallback prevents writes for that row. I/O errors can leave earlier committed outputs. Reports retain those paths.

Every row renders independently and deterministically. `--name-by` names files by a column (`Alice.png`, `Bob.png`); `--manifest` writes a byte-reproducible batch record (template + data hashes and per-row provenance) for CI. Image columns work too — a `role="data.logo"` image node swaps its asset path per row.

</details>

## Connectors

<details><summary>Semantic arrows whose endpoints are <em>derived</em> from their <code>from</code>/<code>to</code> nodes — auto-routing, arrowheads, self-loops, and line jumps.</summary>

A `connector` is a semantic arrow between two nodes. It has **no authored geometry** — you give it a `from` and a `to` node id, and the engine derives both endpoints from those targets' resolved boxes at compile time. Move either box and the connector reroutes automatically; the same source always produces the same path. It is a stroke-only leaf (no fill, no children); a `stroke` color is required for it to render.

- **Endpoint anchoring** — `from-anchor` / `to-anchor` pick where each end attaches. Use named grid anchors (`top-left`, `bottom`, `center-right`) for simple flowcharts, or divided outline anchors like `35/60` for polished diagrams that need several distinct links around one shape. Divided anchors start at top center and proceed clockwise; ellipses use their perimeter and rectangles walk their outline by edge length. The default, `auto`, picks the edge facing the other box.
- **Ports** — a page can declare semantic attachment points with `ports { port node="agent" id="memory.vector" anchor="38/60" }`; connectors can then use `from="agent#memory.vector"` or `to="store#in"`. Component ports project through instances, so `connector from="agent.instance#out"` stays tied to the component's internal geometry without copying coordinates.
- **Route modes** (`route=`) — `straight` (default) draws a direct line; `orthogonal` draws a right-angle elbow; `avoid` runs an obstacle-avoiding orthogonal router that bends the path around the other node boxes (falling back to a plain elbow when no clear path exists).
- **Self-loops** — when `from` and `to` name the **same** node, the connector becomes a small loop off one edge (the side taken from the anchor, default `top`).
- **Arrowheads** — `marker-start` / `marker-end` = `arrow` add a filled arrowhead in the stroke color (default `none`); heads orient along the actual routed segment, so they land axis-aligned.
- **Line jumps** — a page-level `line-jumps="arc"` or `line-jumps="gap"` makes connectors hop where they cross: the crossing line gets a small semicircular bump (`arc`) or a broken gap (`gap`) so overlapping arrows read clearly. Deterministic — the horizontal line hops over the vertical one — and it applies to nested connectors too. Absent (`none` / default) renders byte-identically.
- **Styling** — `stroke` (required), `stroke-width`, `opacity`, `rotate`, and a `style` ref, following the same property/style cascade as the other primitives.

```kdl
page id="pg" w=(px)640 h=(px)360 line-jumps="arc" {
  ports {
    port node="n.start" id="out" anchor="1/4"
    port node="n.end" id="in" anchor="3/4"
  }
  shape id="n.start"  kind="process" x=(px)40  y=(px)150 w=(px)130 h=(px)60 fill=(token)"c.node" stroke=(token)"c.line" { span "Start" }
  shape id="n.end"    kind="process" x=(px)470 y=(px)150 w=(px)130 h=(px)60 fill=(token)"c.node" stroke=(token)"c.line" { span "Finish" }
  shape id="n.block"  kind="process" x=(px)290 y=(px)130 w=(px)70  h=(px)100 fill=(token)"c.block" stroke=(token)"c.blockline" { span "Block" }

  // Auto-routed flow bends around the Block instead of crossing it…
  connector id="e.flow"  from="n.start#out" to="n.end#in" route="avoid" marker-end="arrow" stroke=(token)"c.flow"  stroke-width=(token)"cw"
  // …and where a second connector crosses it, the page's line-jumps hops it.
  connector id="e.cross" from="n.top"   to="n.bottom" marker-end="arrow"               stroke=(token)"c.cross" stroke-width=(token)"cw"
}
```

See [`examples/connector-routing.zen`](./examples/connector-routing.zen) for a complete runnable document.

</details>

## Icons & libraries

<details><summary>Reusable packs in two formats: a <code>.zen</code> file, or a plain directory of <code>*.svg</code>. The full Lucide icon set (1745 icons) ships embedded.</summary>

A **pack** exports named **items** addressed `<package>#<item>`, materialized into a document with `zenith library add`. Items come in three kinds: `component` (a node group, placed as an `instance`), `token` (a filter/mask token), and `action` (a canned transaction).

A pack is stored in one of two formats:

- **A `.zen` file** — the feature-rich format: tokens, components, and actions, authored directly. It declares its own identity with a `library` self-entry.
- **A directory of `*.svg`** — the plug-and-install format, for icon sets. Each `*.svg` is one icon; its id is the file stem. There is nothing to author: drop a folder into `<project>/libraries/` and it is a pack, addressed `@local/<dirname>#<stem>`.

SVG icons are converted to **native, editable `path` nodes** at add-time — not embedded as an opaque raster or an `<image>` reference. Restyle them with instance overrides (`override ref="icon.0" stroke=(token)"brand" …`) like any other geometry. Conversion is deterministic and scoped: adding one icon converts one icon.

The embedded `@zenith/icons-lucide` pack carries the complete [Lucide](https://lucide.dev/) set (1745 icons, ISC AND MIT). Because that is far too many to enumerate, discovery is search-first:

```bash
zenith library search sync                       # → refresh-cw (matched on its alias)
zenith library search arrow --category navigation
zenith library search cloud --kind component --limit 5
zenith library show  @zenith/icons-lucide#house  # format, license, aliases, tags, geometry
zenith library add   @zenith/icons-lucide#house --into poster.zen --page pg --at 40,40
```

Search is ranked, not a substring scan: an item **named** for your query beats one **aliased** to it, which beats one merely **tagged** with it — so `home` returns `house`, not `lamp`. Every query term must match, and `categories` filter rather than rank.

An optional `library.kdl` beside the icons supplies identity and that search metadata; without one, icons are still findable by their filename:

```kdl
library id="@acme/icons" version="1.0.0" {
  license "CC0-1.0"
  icon "rocket-launch" aliases="liftoff" tags="spaceship booster" categories="space"
}
```

A project pack shadows an embedded pack of the same id, in either format.

</details>

## Command surface

<details><summary>Author · render · edit · variants · library · theme · history · agent — every command takes <code>--json</code>.</summary>

Run `zenith <command> --help` for flags (each prints a description and an example). Every command supports `--json` for machine-readable output.

| Group         | Commands                                                                                                  |
| ------------- | --------------------------------------------------------------------------------------------------------- |
| **Author**    | `new` · `validate` · `fmt` · `tokens` · `inspect`                                                         |
| **Render**    | `render` (`--png` · `--svg` · `--pdf` · `--scene` · `--all-pages` · `--all-pages-svg` · `--spread` · `--page`)                                    |
| **Perceive**  | `perceive page` (measured page signals, see [Perception](#perception)) · `perceive vector` (path geometry signals) |
| **Edit**      | `tx` (typed transactions, dry-run by default) · `fix` (machine fixes for diagnostics, dry-run by default) · `edit` (browser editor and agent HTTP API, see [Browser editor](#browser-editor)) |
| **Variants**  | `variant` (one design → many sizes/formats) · `merge` (CSV data mail-merge)                               |
| **Library**   | `library list` · `library search` · `library show` · `library add`                                        |
| **Theme**     | `theme new` (synthesize a token pack from brand colours)                                                  |
| **History**   | `history` · `undo` · `redo` · `version` · `restore` · `sync`                                              |
| **Workspace** | `scratch new/list/show` · `candidate <status>` · `promote --into <page>` · `finalize` · `bundle/unbundle` |
| **Agent**     | `plugin install` · `plugin uninstall` · `plugin list` · `mcp`                                             |

</details>

## Browser editor

<details><summary>Edit a <code>.zen</code> file visually or in Split view — <a href="https://zenitheditor.github.io/zenith/">hosted on GitHub Pages</a> or locally via <code>zenith edit</code>.</summary>

The source pane is the source of truth. The canvas shows the deterministic engine render of that text. Drawing tools (`Text`, `Rectangle`, `Ellipse`, `Line`) and canvas/inspector edits (move, resize, rotate, token-backed fields) become transactions that patch the `.zen` source in place.

<p align="center">
  <img src="assets/editor/editor-canvas.png" alt="Zenith browser editor in Design view with a selected text node, drawing tools, Layers/Pages/Tokens rail, and Inspector" width="900">
</p>
<p align="center">
  <img src="assets/editor/editor-diagnostics.png" alt="Zenith browser editor showing inline error underlines, stale-render indicator, and the floating Problems popover" width="900">
</p>

### `zenith edit`

```bash
zenith edit poster.zen
```

The command serves one document on a local port, prints the URL with a per-run token, and opens the browser. Run `zenith edit --help` for the routes.

| Flag | Meaning |
| --- | --- |
| `--port <N>` | Port. Default: a free port. |
| `--host <ADDR>` | Bind address: an IP address or `localhost`. Default `127.0.0.1`. |
| `--allow-remote` | Allow a non-loopback `--host`. The traffic is plain HTTP, so the token crosses the network in clear. Prefer an SSH tunnel (`ssh -L PORT:127.0.0.1:PORT host`) or a TLS reverse proxy. |
| `--root <DIR>` | Directory the editor may read project files from. Default: the document's directory. |
| `--no-open` | Do not open the browser. |
| `--json` | Print the start line as JSON: `{schema, url, host, port, token, path}`. |

Security model:

- **Bind.** Loopback by default. A non-loopback `--host` needs `--allow-remote` and prints a warning: the traffic is plain HTTP.
- **Token.** 64 hex characters from the OS RNG, new on every run. Every `/api` route needs `Authorization: Bearer <token>`. The server accepts the token nowhere else. A cookie would reach every service on `127.0.0.1`, since cookies ignore the port.
- **Page URL.** `http://127.0.0.1:PORT/#token=<token>`. Browsers never send a fragment to a server or in a `Referer`. The page reads the token, removes it from the address bar and history, and keeps it in memory and in this tab's `sessionStorage` (so a reload works). The page files themselves are public and need no token.
- **Browser launch.** The token never goes on the opener command line, which other local users can read. The server writes a `0600` redirect file with a random name to `$XDG_RUNTIME_DIR` (or the temporary directory), opens that file, and removes it after the first authenticated request. If a sandboxed browser cannot read the file, open the printed URL.
- **Host and Origin.** `Host` must be `localhost`, an IP address, or the `--host` name, with the bound port. Otherwise the server answers 403 `edit.bad_host`. A DNS-rebinding page fails here. When a request has an `Origin`, it must be `http://<Host>`. A cross-site fetch gets 403 `edit.bad_origin`. The server sends no CORS headers. POST bodies must be `application/json`.
- **Limits.** The head and the token are checked before the body is read. A head must arrive within 5 s. One thread serves each connection, at most 64 at once (16 from one remote peer). Idle clients cannot stall a real request.
- **Files.** The server serves only the embedded page files. The engine reads the document, imports, assets, data, and text sources only under the document's directory (or `--root`). `..` and symlinks that leave it are errors. Two reads are not confined. Config files (the nearest `.zenith.kdl` and `$HOME/.config/zenith/config.kdl`) and system fonts are read as every other CLI command reads them.
- **Writes.** A save keeps comments, records history, stamps the `doc-id` as `tx --apply` does, syncs the bytes to disk, and replaces the file atomically. A read-only document opens with a warning. The page turns Save off and says how to make the file writable.

The server runs until Ctrl-C or `POST /api/shutdown`. Shutdown returns 409 while unsaved edits remain, unless `{"force": true}`. Ctrl-C, `SIGTERM`, and `SIGHUP` stop a clean session at once with exit code 0. With unsaved edits, the first signal stops nothing: the terminal names the file, and the page shows a banner with Save. A second signal discards the edits and exits with code 130.

### Using the editor

- **Layout.** Source and canvas sit side by side (stacked on a narrow screen). Drag the divider, or focus it and use the arrow keys, to resize. The fullscreen buttons expand either pane. Escape restores. Toolbar buttons hide the pages and layers panel, the inspector, and the diagnostics panel. The layout and theme (system, light, dark) persist per browser.
- **Canvas view.** `+` and `-` zoom, `0` shows 100%, `1` fits the page. Ctrl or Cmd with the wheel, or a pinch, zooms about the pointer. The wheel, two fingers, Space and drag, or the middle button pan. The canvas renders only the visible region at device resolution.
- **Selection.** Click a node to select it. Shift-click adds to the selection. Drag on empty canvas to select with a band (Alt: only nodes wholly inside, Shift: add). Layers, the source cursor, and the canvas share one selection.
- **Move, resize, rotate.** Drag the node or its handles. Shift keeps one axis, keeps the aspect ratio, or rotates in 15 degree steps. Ctrl or Cmd resizes about the centre and skips snapping while moving. Alt detaches a token-bound value or an anchor. The edit lands on release. A ghost outline and a live preview follow the pointer.
- **Snapping.** The magnet button toggles snapping to other nodes and the page.
- **Keyboard on a selection.** These keys work while the canvas has focus: click the canvas first. Arrows move by 1 px (Shift: 10 px). Ctrl or Cmd with arrows resizes. `[` and `]` rotate by 15 degrees. Delete or Backspace removes. Escape cancels a drag or clears the selection. Without a selection, arrows pan.
- **Inspector.** Shows the selected node and edits its fields, including fill and stroke from the color tokens.
- **Shortcuts.** Ctrl or Cmd with: `S` save, `Z` undo, `Shift+Z` or `Y` redo, `D` duplicate the selection, `O` open a file (static site). Undo and redo cover typing and canvas edits in one history.
- **Diagnostics.** The bottom panel lists errors, warnings, and advisories. A row with a position jumps to it in the source.
- **Save and conflicts.** Save writes the text to disk. If the file changed on disk, a clean session reloads it. A session with unsaved edits shows a conflict notice: Reload takes the disk text (undo brings back yours), Overwrite writes the editor text. The browser asks before closing a tab with unsaved edits.

### Source of truth

- Typing in the source pane is never overwritten. The engine merges other changes (canvas, agents, disk) into the pane without losing keystrokes.
- Canvas and inspector edits patch the text in place. Comments and layout survive. When a patch has no exact form, the engine rewrites the document in canonical form, shows a warning that comments are gone, and undo restores them. This happens when the layout at the edit point has no exact patch, for example a node on the same line as other text, an inline `{ ... }` child block, or a new top-level node. Removing a node also removes the `//` comment lines directly above it, and the page says so.
- The editor starts with the canvas visible and Source and Diagnostics closed. Use **Show source** for a split view. Use **Hide canvas** in the Source header to work without the preview. Use **Hide panels** in the Canvas header to focus on the design. Press Escape to restore the previous view.
- While source errors prevent rendering, the canvas keeps the last valid preview. The Diagnostics control flags errors. Select a diagnostic to open its location in Source.

### Static site

The editor also runs as a static site. The engine runs in a Worker as a WebAssembly module. No server is involved. Documents open from the user's disk and save back to it.

Build the site:

```bash
cargo build --target wasm32-wasip1 -p zenith-editor-wasm --profile release-wasm
node zenith-cli/scripts/build-static-editor.mjs --out dist/editor
```

The script reads the module from `target/wasm32-wasip1/release-wasm/` (or `$CARGO_TARGET_DIR`). Pass `--wasm <file>` to name another. It copies the page, the module, the bundled and fallback fonts, and `samples/` (the examples) into `--out`. Every URL is relative, so the site can live in a subdirectory. Test it locally with any file server, for example `python3 -m http.server -d dist/editor`.

Host requirements:

- Serve over `https://`, or `http://localhost`. The File System Access pickers and `crypto.subtle` need a secure context.
- Serve `.wasm` as `application/wasm`. A wrong type still loads, but without streaming compilation.
- Allow `'wasm-unsafe-eval'` in `script-src`. The browser compiles the module under that source.
- Allow a Worker from the same origin: `worker-src 'self'`. The Worker script is `js/engine/wasm/worker.js`.
- Allow `blob:` and `data:` in `img-src`. The page draws PNGs from blobs.
- Keep `connect-src 'self'`. The page fetches the module, fonts, and samples from the same origin.
- `build-static-editor.mjs` writes a `_headers` file (Netlify and Cloudflare Pages) with this policy: `default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'`. Other hosts need the same headers set by hand.

How it behaves:

- The page picks its host at startup. `<meta name="zenith-host" content="wasm">` (written by the build) selects the wasm engine. Without the meta, the page asks `/api/state` once. `zenith edit` answers and the page uses it.
- Open a `.zen` file or a project folder with the toolbar buttons. A folder gives the document its imports and assets. Chromium writes saves back to the file. Other browsers read through `<input type=file>` and save by download.
- Bundled fonts beyond Noto Sans Regular and Bold load on demand from `fonts/`.
- The fallback fonts (Arabic, Hebrew, CJK, emoji) load on demand from `fonts/` too. The page fetches a file only when the text has a character that only that face covers. The render equals the CLI render.
- The bare URL shows the welcome screen. Open a file, start a blank design, or choose a starter.
- `?doc=starters/poster.zen` opens the featured poster. `?doc=samples/<name>.zen` opens an example directly.
- The featured poster opens with the headline selected. Use **Source** to see the text behind the canvas.
- **Export** downloads `.zen` source or the current page as a PNG. **Copy example link** shares the original starter.
- The browser keeps drafts for blank designs and featured examples. Enable browser drafts explicitly for files you open.
- Resume or download drafts from the welcome screen. Save a `.zen` file for a copy outside browser storage.
- Each engine call sends the session and the project files to the module. Keep large images out of a project folder.
- A save on the static site does not stamp a `doc-id` into the file.

#### Deploy the editor to GitHub Pages

- **Repository setup.** Select **GitHub Actions** under **Settings → Pages**. Protect the `github-pages` environment to allow deployments from `main`.
- **Origin.** Set a dedicated custom domain before inviting people to store browser drafts. Verify domain ownership and enforce HTTPS. Browser storage is scoped to the origin. Paths on an organization’s shared `github.io` host share that origin. Moving to another origin leaves existing drafts on the old one.
- **Release.** Publish the stable tag through the Release workflow. Wait for the Release run to pass and the tagged commit to reach `main`. Dispatch **Deploy Editor Pages** from `main` with that tag. Start a new dispatch to retry a deployment. The workflow records the editor URL, source SHA, and archive checksum.
- **Response headers.** GitHub Pages controls the response headers. The bundle’s `_headers` file targets Netlify and Cloudflare Pages. Check the hosted response for HTTPS, the Wasm MIME type, and any policy that affects Workers or Wasm.
- **Live check.** The workflow checks the deployed source SHA, opens the editor in Chromium, and records both header responses. To repeat the check, set `PAGES_URL`, `SOURCE_SHA`, and `CHROME` to the deployed URL, commit, and Chromium executable.

```bash
node zenith-cli/tests/editor_e2e/pages_smoke.mjs --url "$PAGES_URL" --chromium "$CHROME" --sha "$SOURCE_SHA"
```

- **Rollback.** Download `editor-pages-rollback` from the successful run. Keep `site.tar` and its checksum outside Actions. Actions retains the archive for 30 days. During that window, dispatch with the previous tag. Set `rollback_run_id` and `rollback_sha256` from its summary. The workflow checks the old run and archive, then runs smoke checks and deploys the restored bundle. Check that an existing browser draft opens.

The build job reads repository and workflow metadata. The deploy job alone gets `pages: write` and `id-token: write`. GitHub Pages setup and domain changes need repository access. [Pages workflow setup](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages) · [Custom domains](https://docs.github.com/en/pages/configuring-a-custom-domain-for-your-github-pages-site/about-custom-domains-and-github-pages)

### Agents and MCP

Agents drive the same session the page shows. Over HTTP, `POST /api/cmd` runs an editor command (`{"command":"commands.list"}` lists them). Edits from an agent appear live in the page. Over MCP, six tools expose the engine. They open and save only `.zen` files. The read root is the document's directory (or `root`). `/` is refused as a read root unless the server runs with `zenith mcp --root /`. A server holds at most 16 sessions: a new one evicts the least recently used session without unsaved edits.

| Tool | Purpose |
| --- | --- |
| `zenith_editor_open` | Open a `.zen` file in an editor session. Returns the session id. A dirty session needs `discard=true` to reopen. |
| `zenith_editor_command` | Run one editor command on a session (`select.hit`, `gesture.commit`, `tx.apply`, `history.undo`, `file.save`, and more). Text edits need the session `version`. |
| `zenith_editor_render` | Render a session page to PNG. Renders the last valid text while the text has errors (`stale: true`). |
| `zenith_editor_sessions` | List the sessions: id, kind (local or attached), path, version, dirty, valid, conflict. |
| `zenith_editor_close` | Close a session. Unsaved edits need `discard=true`. Closing an attached session only forgets it. |
| `zenith_editor_attach` | Attach to a running `zenith edit` on this machine, so the person watching the page sees the agent's edits. Pass the URL it printed. |

</details>

## History & versions

<details><summary>Local, per-document edit history (snapshots, undo/redo, durable named versions) — entirely off the render path.</summary>

Zenith keeps a **local edit history per document**, entirely off the render path — it never
changes the pixels. On the first edit, a document is given a stable identity: a ULID `doc-id`
stamped into the file and ignored by the renderer. From then on, every engine edit (`tx --apply`,
`library add`, an `undo`/`redo`/`restore`) is recorded as a full **snapshot** (state, not an
op-log), so history survives even hand-edits.

```bash
zenith tx poster.zen recolor.json --apply   # an edit — recorded automatically
zenith undo poster.zen                       # step back, rewriting the file in place
zenith redo poster.zen                       # step forward again
zenith history poster.zen                    # list the timeline (--json for tooling)

zenith version poster.zen "launch-v1"        # save a NAMED version, kept indefinitely
zenith restore poster.zen launch-v1          # rewrite the doc to that version
zenith restore poster.zen @head~1            # …or to a revspec: v2, @head~1, @latest:named, a name

zenith sync poster.zen                        # capture an out-of-band change (GUI / hand-edit / git checkout)
```

There are two tiers. **Undo/redo** walk an ephemeral session timeline — fast, local, for
in-progress work. **Named versions** are durable, content-addressed checkpoints (SHA-256 +
DEFLATE) retained until you remove them; `restore` can jump to any of them. `sync` is how an edit
made _outside_ the engine gets folded back in so the history stays complete. History recording is
best-effort: if it can't write, your file still saves — the edit is never blocked.

</details>

## Use with your coding agent

<details><summary>Install a skill for Claude Code / Codex / OpenCode / Cursor / … with <code>zenith plugin install</code>, plus an MCP server for remote/CI.</summary>

Zenith ships a skill that teaches AI coding agents how to drive the CLI — the agentic
author → validate → render → edit loop, design recipes, and the token/brand discipline that
`--help` can't carry. Install it for whatever agents you use:

```bash
zenith plugin install                  # auto-detect installed agents, install for your user
zenith plugin install --claude --codex # choose specific agents
zenith plugin install --all            # every supported agent
zenith plugin install --claude --scope project   # into ./ for one repo
zenith plugin list                     # see what's installed where
```

Claude Code, Codex, and OpenCode get the full folder skill (reference packs, templates, and
themes); other agents (Cursor, Windsurf, Aider, Zed, Gemini, Copilot, Continue, Kiro,
Antigravity) get a single self-contained rule file that points back at the self-documenting
CLI. Matching files remain unchanged. Upgrade installed assets with:

```bash
zenith plugin install --force
```

`--force` overwrites differing installed files, including user changes. Without it, differing files remain untouched. Remove installs with `zenith plugin uninstall`.

### AXP server (native protocol + `/mcp` edge)

For protocol-driven, remote, CI, or hosted agents, **`zenith axp`** runs the native AXP 1.0 host
runtime with a built-in `/mcp` Streamable-HTTP edge:

- **6 meta-tools** for progressive discovery and execution over all 20 `zenith.*` capabilities
  (`doc.*`, `render.page` including `html` and `email`, `perceive.page`, `editor.*`, and
  `workspace.{scratch,candidate,promote,finalize}`).
- **Lazy `state://` URIs** with monotonic revisions instead of eagerly stuffing full documents
  into tool replies.
- **Content-addressed `ArtifactStore`** for binary and large outputs (PNG, PDF, SVG, scene JSON,
  HTML decks, and email bundles with separate `text/plain` and CID attachment artifacts — never
  base64-inlined).

### MCP server (deprecated legacy stdio / HTTP)

> **Deprecated:** `zenith mcp` is deprecated in favor of `zenith axp`, which natively serves
> AXP 1.0 and the `/mcp` edge. `zenith mcp` remains available for backwards compatibility.

For agents that discover capabilities through the Model Context Protocol — or for CI and
hosted/SaaS pipelines — Zenith runs as a first-class MCP server. It is **not** a thin CLI
wrapper: tool results are trimmed structured JSON, schema detail is fetched on demand via a
single `zenith_schema` tool (so the model never carries every node/op schema), large or binary
artifacts (renders, big trees, diffs) come back as **resource links** into a content-addressed
store instead of being inlined, and documents are addressable by `doc-id` so agents stop
juggling paths. The full author loop is exposed — `zenith_schema`, `zenith_validate`,
`zenith_inspect`, `zenith_tokens`, `zenith_tx`, `zenith_fix`, `zenith_render`, `zenith_perceive`, `zenith_fmt`, `zenith_merge`,
`zenith_theme_new`, plus the scratch/candidate/promote/finalize workspace tools. Pointer-style editing (hit-test, drag, undo, live render) uses the `zenith_editor_*` tools described under [Browser editor](#agents-and-mcp).

| MCP render parameter | Contract |
| --- | --- |
| `format` | Required: `png`, `svg`, `pdf`, or `scene`. |
| `page` | One-based. Defaults to every PDF page and page 1 for other formats. |
| `raster_scale` | SVG/PDF fallback resolution. Finite `0 < F <= 4`, default 1. |
| `scale` / `contact_sheet` | PNG only. |
| `out` | Optional protected file write alongside the artifact resource link. |
| `diagnostics` | Includes soft diagnostics. Fallback reports remain visible when false. |

MCP `zenith_merge` supports `format: png|svg|pdf`, with PNG as the default. PDF writes one file per row with all its pages. SVG and PDF accept finite `raster_scale` values within `0 < F <= 4`, default 1. With PDF, `combine` also writes one PDF of every successful row's pages. Document, local, and global batch policy apply. Structured responses retain committed paths and partial rows. Manifest write errors retain row counts and mark the tool result as an error. There is no MCP variant tool.

Run it over stdio (the default transport):

```bash
zenith mcp
```

Point any MCP-aware client at it:

```json
{
  "mcpServers": {
    "zenith": { "command": "zenith", "args": ["mcp"] }
  }
}
```

…or, for Claude Code: `claude mcp add zenith -- zenith mcp`.

**Remote / hosted serving.** Build with the optional `http` feature and serve native
Streamable-HTTP at a single `/mcp` endpoint. The transport runs on the same bounded `std::net`
HTTP layer as `zenith edit` and adds no dependency:

```bash
cargo install --path zenith-cli --features http --locked
zenith mcp --http 127.0.0.1:8080     # prints the token to stderr
# test it:
curl -s -XPOST http://127.0.0.1:8080/mcp \
  -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
```

The tools read and write files, so the HTTP transport checks every request before it reads the body:

- **Bind.** Loopback only. `--allow-remote` allows another address. The traffic is plain HTTP: put a TLS reverse proxy in front.
- **Token.** `Authorization: Bearer <token>`. The token is `ZENITH_MCP_TOKEN` (at least 32 characters), else a random one printed to stderr at start.
- **Host and Origin.** `Host` must be `localhost`, an IP address, the `--http` host, or an `--allow-host` name. A browser `Origin` must name the same host.
- **Body.** `Content-Type: application/json`, at most 8 MiB.
- **Root.** Every tool path (documents, outputs, data, bundles) must lie under `--root`, by default the working directory. Over stdio, `--root` is optional. Under a root, every file a document reads (imports, assets, data, the local `.zenith.kdl`) is confined to the root. The user-level global config (`$HOME/.config/zenith/config.kdl`) and system fonts are not confined.

The workspace store (scratch candidates, version history, rendered resource artifacts) lives
under `$XDG_DATA_HOME/zenith` (`~/.local/share/zenith` by default); set `ZENITH_DATA_DIR` to
relocate it for isolated/hosted deployments.

> **Local agents should prefer the CLI + skill**, not MCP. Running `zenith` directly (taught by
> `zenith plugin install`) is the fastest path when the environment can run the binary. Reach
> for the MCP server when it can't — remote hosts, CI, sandboxes, or hosted/production services
> where you want the full read+write surface behind a protocol. The server is first-class there.

The repo ships a [`server.json`](./server.json) (MCP registry manifest). The manual
**Publish MCP** workflow publishes the matching npm launcher and registry entry for a selected
stable tag (via GitHub OIDC — no registry token needed), so Zenith stays discoverable from MCP
directories and can be launched by clients through `npx -y @zenitheditor/zenith-mcp`.

- MCP Registry name: `mcp-name: io.github.zenitheditor/zenith`

</details>

## Workspace

<details><summary>A Rust workspace of one-concern crates; <code>zenith-geometry</code> depends on no other Zenith crate.</summary>

Each crate owns one concern and exposes a stable contract. `zenith-geometry` depends on no other Zenith crate. `zenith-core` depends only on `zenith-geometry` among them.

| Crate                 | Responsibility                                                                                         |
| --------------------- | ------------------------------------------------------------------------------------------------------ |
| `zenith-geometry`     | Pure geometry: paths, contours, booleans                                                               |
| `zenith-core`         | KDL parser adapter, semantic AST, canonical formatter, comment-preserving source patcher, tokens, validation, diagnostics |
| `zenith-layout`       | Text shaping & font metrics (`rustybuzz` + `ttf-parser`); third-party types confined here              |
| `zenith-raster`       | Raster surface, blend modes, adjustments                                                               |
| `zenith-perception`   | Visual QA reports over geometry and raster                                                             |
| `zenith-scene`        | Backend-neutral scene IR + compilation (geometry, text wrap, anchors, opacity/clip, hit data)          |
| `zenith-render`       | CPU PNG backend (tiny-skia), SVG export, and vector PDF backend; determinism enforcement               |
| `zenith-tx`           | Transaction op set, apply/dry-run engine, diffs, and the audit-record contract                         |
| `zenith-session`      | Local-machine doc identity, session DAG, durable versions (content-addressed store)                    |
| `zenith-zpx`          | Packaged design export (manifest + bake)                                                               |
| `zenith-producers`    | Higher-level produce/export helpers (SVG native, ZPX bake)                                             |
| `zenith-pipeline`     | Config policy, imports, fonts, assets, validate, compile, and render over host I/O traits; shared by the CLI and the wasm editor |
| `zenith-editor`       | Editor engine: a stateless command registry over a serializable session; shared by the browser, `zenith edit`, and MCP |
| `zenith-editor-wasm`  | The editor engine as a `wasm32-wasip1` command module for the static site (not published)              |
| `zenith-cli`          | `zenith` command-line tool (crate `zenith-tool`): dispatch, argument parsing, JSON/human output, MCP    |

</details>

## Works in your repo

<details><summary>A `.zen` file is just text — commit it, review it in PRs, render it in CI, roll it back.</summary>

Because a Zenith file is just text, it lives wherever your code lives. Commit it to git. Review design changes in a pull request, side by side with the diff. Render it in CI to catch a broken layout before it ships. Generate variants in a pipeline. Roll back like any other file. Design stops being a separate world you export to and from, and becomes part of the build.

</details>

## Who it's for

<details><summary>AI/agent builders, engineering teams, high-volume producers, and tool builders.</summary>

- **AI and agent builders** who need to generate and edit visuals reliably, not by screenshot-and-pray.
- **Engineering teams** who want design assets in the repo, reviewed in PRs, and built in CI.
- **High-volume producers** — marketing, publishing, localization — who need lots of correct variants.
- **Tool builders** who'd rather build on an open format than a closed cloud API.

</details>

## Showcase

<details><summary>Reusable Zenith examples live in the <code>zenith-showcase</code> submodule.</summary>

The public showcase lives at [`zenitheditor/zenith-showcase`](https://github.com/zenitheditor/zenith-showcase) and is linked here as the [`zenith-showcase`](./zenith-showcase) submodule.

It is the place for reusable Zenith examples: `.zen` source, rendered outputs, visual recipes, actions, filters, backgrounds, posters, flyers, books, magazines, ads, diagrams, presentations, and other generated design work.

Only put files in the showcase if you have the rights to share them and you allow others to reuse the submitted source, outputs, and assets under the declared license. Private, client, portfolio-only, or custom-licensed work should be linked from the showcase's external gallery instead; licensing for external work stays with the owner.

</details>

## Status

Zenith is in its first public release series. The author → validate → edit → render pipeline works end-to-end: parsing, the diagnostic set, the transaction engine, PNG/SVG/PDF rendering, local history, the library subsystem, and variable-data merge are implemented and tested. The format, wire types, and command surface still change. [Stability](#stability) states what a release keeps.

## Stability

Zenith is pre-1.0. Each 0.0.x release keeps three promises:

- A `.zen` document that validates on release N parses and validates without Error on N+1.
- The canonical formatter is idempotent: `zenith fmt` on formatted text changes nothing.
- A CLI `--json` output keeps its shape while its `schema` string (`zenith-validate-v1`, `zenith-schema-v1`, …) stays the same.

Anything else can change in any release. This includes diagnostic codes and messages, tx op names and fields, and render pixels when fonts or text shaping change.

The frozen corpus in `zenith-pipeline/tests/corpus/` holds the first promise. `cargo test` fails when a release breaks a frozen document. An intended break follows this process in one commit:

1. Add a `### Breaking` section to the release in [CHANGELOG.md](CHANGELOG.md), and list the break.
2. Refresh the frozen corpus as its `README.md` states.
3. Bump the `schema` string of every CLI JSON output whose shape changes.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for how to work on the engine, and [AGENTS.md](AGENTS.md) for the binding repository conventions (the source of truth for both human and agent contributors). [CHANGELOG.md](CHANGELOG.md) lists the changes in each release.

## License

Apache-2.0. See [LICENSE](LICENSE). The bundled fonts are under the SIL Open Font License 1.1 (see `zenith-core/assets/fonts/LICENSE.txt` and `zenith-fonts-fallback/OFL.txt`).
