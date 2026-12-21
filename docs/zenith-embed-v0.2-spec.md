# `zenith-embed` v0.2 — Configurable Lightweight `.zen` Editor Spec

**Status:** Revised after Round 1 adversarial grill  
**Target crate:** `zenith-embed` (`/data/Projects/zenith-embed/zenith-embed`, workspace v0.4.0)  
**First consumer:** `nodedb-engage` (`Email Studio`), reusable by `oxidoc`, `gliderun`, `nodedb-studio`, and third-party web apps.

---

## 1. Product Goal & Non-Negotiable Constraints

Ship a **zero-dependency, CSP-safe, configurable `<zenith-editor>` Web Component** that delivers TipTap/Loops/Resend-grade email & document authoring while staying lightweight and 100% faithful to Zenith's real KDL `.zen` compiler grammar (`zenith-core` + `zenith-scene/src/email/`).

| Constraint | Hard Budget / Rule |
| --- | --- |
| **Bundle size** | `<= 55 KB` uncompressed (`zenith-embed.js` + `zenith-embed.css`, currently 25.1 KB), `<= 16 KB` brotli/gzip. Zero npm runtime dependencies. |
| **Security / CSP** | `zenith-embed.js` uses zero `eval`, zero `new Function`, zero `innerHTML`/`outerHTML`/`insertAdjacentHTML`, and zero external CDN fetches (compatible with strict `script-src 'self'`). Preview renders exclusively inside `<iframe sandbox="">` with `srcdoc`. |
| **Progressive enhancement** | Always syncs bidirectionally with the host `<textarea>` (`target-textarea` CSS selector) so native HTML `<form>` submission works even if JS is disabled. |
| **Lossless KDL round-trip** | Every unrecognized KDL node, comment, token, or nested container inside `frame id="card"` MUST survive `Code → Visual → Code` byte-for-byte via preserved `[start, end)` source spans as opaque `raw` blocks — NEVER silently dropped. |
| **Host neutrality** | `zenith-embed` core has ZERO Engage/Browsr/Oxidoc-specific strings, routes, or hardcoded variables. Domain presets, blocks, and required variables are injected by the host via attributes or `window.ZenithEmbed`. |

---

## 2. Architecture & Steal-List Integration

Steals the 5 highest-leverage patterns from **TipTap, Lexical, Slate, TinyMCE, and Loops/Resend** using real Zenith KDL nodes:

### 2.1 Dynamic Reorderable Block List (Real Zenith KDL Grammar)
All generated `.zen` output conforms strictly to `zenith-core/src/parse/transform/node.rs` (`dispatch_node`) and `zenith-scene/src/email/`:
- Document envelope: `zenith version=1 { project ... tokens { ... } styles {} document ... { page ... { frame id="card" ... { <blocks...> } } } }` (matching `zenith-embed/assets/zenith-embed.js:29-64`).
- KDL property syntax uses `key=value` (never CSS `key: value`).

| Built-in Block Type | Fields | Exact KDL Emitted Inside `frame id="card"` (all props verified against `zenith-core` `*_KNOWN_PROPS`) |
| --- | --- | --- |
| `heading` | `text`, `level` (`1\|2\|3`) | `text id="h_<n>" font-size=(token)"type.h1" font-weight=(token)"weight.bold" fill=(token)"color.ink" { span "<esc>" }` |
| `paragraph` | `text` | `text id="p_<n>" font-size=(token)"type.body" fill=(token)"color.muted" { span "<esc>" }` |
| `button` | `label`, `href` | `frame id="btn_<n>" role="cta" fill=(token)"color.accent" radius=(px)8 padding-top=(px)12 padding-right=(px)20 padding-bottom=(px)12 padding-left=(px)20 { text id="btn_lbl_<n>" font-size=(token)"type.body" font-weight=(token)"weight.bold" fill=(token)"color.accent_fg" { span "<esc>" link="<safeLink>" } }` |
| `image` | `asset`, `name` (alt text) | `image id="img_<n>" asset="<safeImage>" name="<esc>"` (matches `IMAGE_KNOWN_PROPS` in `zenith-core/src/parse/transform/leaf/shapes.rs:187-252` and `zenith-scene/src/email/html.rs:738`, which reads `img.name` as HTML `alt`) |
| `divider` | *(uses `color.border` token)* | `rect id="div_<n>" h=(px)1 fill=(token)"color.border"` (matches `RECT_KNOWN_PROPS` `"h"`) |
| `spacer` | `height` (`8..64`) | `frame id="sp_<n>" h=(px)<px> {}` (matches `FRAME_KNOWN_PROPS` `"h"`) |
| `footer` | `label`, `href` | `text id="ft_<n>" font-size=(token)"type.small" fill=(token)"color.muted" { span "<esc>" link="<safeLink>" }` |
| `raw` | `source` (exact `[start, end)` slice) | Emitted verbatim — guarantees lossless round-trip for hand-edited KDL |

- **Per-block actions:** Move Up (`Alt+↑`), Move Down (`Alt+↓`), Duplicate (`Ctrl+D`), Delete, plus native HTML5 drag-and-drop handle (with full keyboard fallback for accessibility).
- **Slash command menu (`/`):** Typing `/` at the start of an empty `paragraph` block (or clicking `+ Add block`) opens a keyboard-navigable (`↑`/`↓`/`Enter`/`Esc`) floating menu of registered blocks.

### 2.2 KDL-Aware Lossless Block Codec (`parseZenBlocks` / `emitZen`)
- **KDL-aware lexer (not naive brace-counting):**
  - Properly skips braces inside KDL quoted strings (`"..."` with `\"` / `\\` escapes), KDL raw strings (`#"..."#` / `##"..."##`), KDL multiline strings (`"""..."""`), `//` line comments, **nested** `/* ... */` block comments, and `/-` slashdash comments.
  - Locates the `frame id="card" { ... }` body span `[bodyStart, bodyEnd)` and splits its top-level children into exact `[start, end)` byte slices.
  - Recognizes `heading`, `paragraph`, `button`, `image`, `divider`, `spacer`, and `footer` nodes; preserves every other child node (including custom `row`, `column`, `frame`, or commented nodes) verbatim as `{ type: "raw", source }`.
  - When re-emitting, splices updated blocks cleanly back into the original document prefix (`src.slice(0, bodyStart)`) and suffix (`src.slice(bodyEnd)`) — preserving all top-level `tokens`, `styles`, `project`, and comments outside `frame id="card"`.
- **Syntax-error guard:** If the KDL lexer detects an unterminated string, unterminated block comment, or unbalanced brace, Visual tab stays read-only with a non-destructive banner (`KDL syntax error near line N — fix in Code tab before editing visually`) and NEVER overwrites user code.

### 2.3 Undo/Redo History, `{{` Variable Autocomplete & Clean Paste
- **History stack (`maxDepth = 100`, 400ms coalescing window):**
  - Covers Visual block mutations (add/remove/reorder/duplicate/field edits) and preset applications.
  - Respects `event.isComposing` (never hijacks IME composition).
  - Inside the `.zen` Code `<textarea>`, stores & restores `{ selectionStart, selectionEnd }` on undo/redo snapshots (or delegates to native textarea undo when no cross-tab edit occurred since focus).
  - Shortcuts: `Ctrl/Cmd+Z` (undo), `Ctrl/Cmd+Shift+Z` / `Ctrl+Y` (redo), `Ctrl/Cmd+S` (fires cancelable `zenith-save` CustomEvent).
- **`{{` Variable Autocomplete Popover:**
  - Typing `{{` in any block text field or `.zen` code textarea opens a filtered popup of host-configured `variables`; `↑`/`↓`/`Enter` inserts `{{var_name}}` at caret.
- **Clean Paste:**
  - On Visual `heading`/`paragraph` inputs, intercepts `paste` to strip Word/Notion/Google Docs HTML formatting into plain text (splitting multi-paragraph pastes into separate `paragraph` blocks when pasting into an empty paragraph).

### 2.4 Inbox Preview, Dark-Mode Simulation, Email Linter & Starter Presets
- **Preview Race Protection (mandatory):**
  - `_fetchPreview` MUST retain `AbortController` + a monotonic `requestSeq` counter so slow earlier responses are discarded and never overwrite newer previews.
- **Viewport × Inbox Theme Preview:**
  - Width toggles from `preview-widths` (e.g. `600,375` for Desktop / Mobile).
  - Inbox `Light` / `Dark` simulation toggle: **preview-only** — when `Dark` is active, wraps the preview iframe container in a dark surface and appends a preview-only `<style>` override (`color-scheme: dark; filter: invert(0.92) hue-rotate(180deg)` on `body`, counter-inverting `img`) inside the **ephemeral preview `srcdoc` only** — NEVER mutates saved `.zen` source or compiled outbound email HTML.
- **Real-Time Client-Side Email Linter Bar:**
  - Non-blocking diagnostic badges updated live on every edit/preview:
    1. **Gmail clip risk:** amber `> 90 KB`, red `> gmail-clip-limit` (default `102,400 B`).
    2. **Unsafe URL scheme:** hard error on disallowed URL schemes (see Section 5.2).
    3. **Missing `alt` text** on `image` blocks.
    4. **Missing required variables** from `required-variables` attribute (e.g. `unsubscribe_url`).
- **Starter Presets:**
  - Registered via `ZenithEmbed.registerPreset({ id, label, source })` (NOT via HTML attributes, avoiding SSR HTML bloat and attribute escaping).
  - Ships 3 neutral built-in presets (`Blank`, `Announcement`, `Product Update`) when `mode="email"` and no custom presets are registered; applying a preset pushes onto Undo history.

### 2.5 Pluggable Extension API (`window.ZenithEmbed`)
Host-developer (trusted first-party) extension registry:

```js
ZenithEmbed.registerBlock({
  type: "waitlist-cta",
  label: "Waitlist CTA",
  keywords: ["beta", "invite", "cta"],
  fields: [
    { key: "label", label: "Button text", kind: "text", default: "Claim your seat" },
    { key: "href", label: "Destination URL", kind: "link_url", default: "{{invite_url}}" },
  ],
  toZen: (data, { escapeKdl, safeLinkUrl }) =>
    `frame id="btn_${data._id}" role="cta" fill=(token)"color.accent" radius=(px)8 padding-top=(px)12 padding-right=(px)20 padding-bottom=(px)12 padding-left=(px)20 {\n` +
    `  text id="btn_lbl_${data._id}" font-size=(token)"type.body" font-weight=(token)"weight.bold" fill=(token)"color.accent_fg" {\n` +
    `    span "${escapeKdl(data.label)}" link="${safeLinkUrl(data.href)}"\n` +
    `  }\n}`,
});
```

- **Declarative `fields` descriptor (default, safe):** `zenith-embed` builds all form inputs itself via `document.createElement` (no arbitrary DOM injection needed by plugins).
- **Explicit helpers:** `toZen(data, helpers)` receives `{ escapeKdl, safeLinkUrl, safeImageUrl }` directly — zero bare globals.
- Malformed plugin registrations are rejected with `console.warn` without breaking the editor.

---

## 3. Public HTML Attributes & DOM Events Contract (100% Backwards-Compatible)

### Attributes
All existing v0.1 selector attributes remain supported verbatim:

| Attribute | Default | Format / Purpose |
| --- | --- | --- |
| `mode` | `"email"` | `"email" \| "document" \| "card"` |
| `tabs` | `"visual,code,preview,text"` | Visible tabs in order |
| `preview-widths` | `"600,375"` | Comma-separated preview widths (`px`) |
| `variables` | `""` | Comma-separated template variable names |
| `required-variables` | `""` | Comma-separated variable names checked by linter |
| `preview-endpoint` | `""` | POST endpoint returning `{ ok, html, text, html_bytes, error? }` |
| `gmail-clip-limit` | `"102400"` | Byte threshold for Gmail clip meter (`0` disables) |
| `target-textarea` | `""` | CSS selector for host `<textarea>` (e.g. `#zenith_source`) |
| `sample-email-input` | `""` | CSS selector for sample email input (e.g. `#sample_email`) |
| `preview-iframe` | `""` | CSS selector for host preview `<iframe>` (e.g. `#zenith_preview_iframe`) |
| `preview-text-el` | `""` | CSS selector for plain-text preview element (e.g. `#zenith_preview_text`) |
| `clip-badge-el` | `""` | CSS selector for Gmail clip badge element (e.g. `#zenith_clip_badge`) |
| `theme` | `"auto"` | `"auto" \| "light" \| "dark"` |

### Events
- `zenith-change` (`{ source, blocks, dirty }`)
- `zenith-save` (cancelable, triggered by `Ctrl/Cmd+S`)
- `zenith-preview` (`{ ok, htmlBytes, warnings }`)

---

## 4. Rust Crate Contract (`zenith-embed`, Zero Breaking Changes)

Preserves the exact existing public API in `zenith-embed/src/lib.rs`:
- Zero runtime dependencies (`Cargo.toml` `[dependencies]` empty).
- Existing exports preserved:
  - `pub const EMBED_JS: &str`
  - `pub const EMBED_CSS: &str`
  - `pub fn asset(name: &str) -> Option<(&'static str, &'static [u8])>`
- Additive export for deterministic cache busting:
  - `pub const ASSET_HASH: &str` — compile-time hex digest of `EMBED_JS` + `EMBED_CSS` (computed in `build.rs` with std-only SHA-256 or FNV-1a-128 so any JS/CSS edit automatically changes `?v=<ASSET_HASH>`).
- Unit tests (`cargo test -p zenith-embed`):
  - Non-empty assets + `ASSET_HASH.len() >= 16`.
  - Byte budget: `EMBED_JS.len() + EMBED_CSS.len() <= 55_000`.
  - Static XSS/CSP ban: zero `eval(`, `new Function`, `innerHTML`, `outerHTML`, `insertAdjacentHTML`, and zero external CDN URLs (`src="http`, `href="http`, `fetch("http`, `url("http`) in `EMBED_JS` / `EMBED_CSS`.
  - `asset()` path traversal & unknown filename rejection.

---

## 5. Security, URL Policy & Verification Plan

### 5.1 Security Invariants
1. **Zero `innerHTML` / `outerHTML` / `insertAdjacentHTML` / `eval` / `new Function`** in `EMBED_JS` (enforced by Rust unit test).
2. **URL policy matching `zenith-scene/src/email/validate.rs` exactly:**
   - Reject any URL containing ASCII control chars (`\x00-\x1f`, `\x7f`), leading/trailing whitespace tricks (trim first, reject internal control chars), percent-encoded or entity-encoded schemes, or protocol-relative `//`.
   - **`safeLinkUrl(raw)`** (buttons, footer links): allows ONLY `https:`, `mailto:`, `cid:`, or strictly anchored template variables `/^\{\{[a-zA-Z0-9_]+\}\}$/`. Rejects `http:`, `javascript:`, `data:`, `vbscript:`.
   - **`safeImageUrl(raw)`** (images): allows ONLY `https:`, `cid:`, or strictly anchored `/^\{\{[a-zA-Z0-9_]+\}\}$/`. Rejects `http:`, `mailto:`, `javascript:`, `data:`, `vbscript:`.
3. **KDL string escaping (`escapeKdl`):** escapes `\`, `"`, `\n`, `\r`, `\t`, and strips NUL (`\0`) and control chars so user input can never break out of a KDL string literal or inject nodes.
4. **Iframe isolation:** preview `<iframe>` strictly enforces `sandbox=""` (no scripts, no same-origin, no top navigation).
5. **CSRF & auth neutrality:** preview `fetch()` uses `credentials: "same-origin"` (browsers automatically attach `Origin` for hosts using Origin-based CSRF like Engage) and optionally attaches `X-CSRF-Token` if `<meta name="csrf-token">` is present; never stores tokens in `localStorage`.

### 5.2 Automated Verification
- **Rust unit tests (`cargo test -p zenith-embed`):** byte budget (`<= 55 KB`), static XSS/CSP ban, `ASSET_HASH`, `asset()` traversal rejection.
- **Compiler round-trip test (in `nodedb-engage` / `zenith-pipeline`):** EVERY generated block type (`heading`, `paragraph`, `button`, `image`, `divider`, `spacer`, `footer`) compiles cleanly through `zenith_pipeline::render_email()` with zero parse errors and zero `Unknown` nodes!
- **Node.js unit tests (`node --test zenith-embed/tests/codec.test.mjs`):**
  1. KDL lexer handles strings with `{}` braces, `\"` escapes, `#"..."#` raw strings, `"""..."""` multiline strings, `//` and nested `/* ... */` comments, and `/-` slashdash.
  2. Lossless round-trip (`parseZenBlocks` → `emitZen`) preserves `raw` blocks byte-for-byte; syntax errors fail safely without overwriting.
  3. `safeLinkUrl` / `safeImageUrl` reject `http://`, `javascript:`, `java\tscript:`, `{{a}}javascript:alert(1)`, `data:`, `//evil.com`.
  4. Undo/Redo stack coalescing, `maxDepth = 100`, and IME `isComposing` guard.
  5. Linter catches disallowed URLs, missing `alt`, missing `required-variables`, and Gmail clip threshold.
  6. `registerBlock` / `registerPreset` valid + malformed plugin isolation.
- **Headless Chromium E2E test against Engage `/templates`:** add/reorder/duplicate/delete blocks, `/` slash command, `{{` variable autocomplete, `Ctrl+Z` undo, Desktop/Mobile + Light/Dark preview toggle, and form submit round-trip.
