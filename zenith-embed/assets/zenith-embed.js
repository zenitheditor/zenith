// zenith-embed.js - Lightweight configurable <zenith-editor> Web Component (v0.2).
// Zero deps, strict CSP-safe DOM construction (createElement / textContent only).
const DEFAULTS = { mode: "email", tabs: ["visual", "code", "preview", "text"], widths: [600, 375], clipLimit: 102400, debounceMs: 350, accent: "#2563eb" };
const TAB_LABELS = { visual: "Visual", code: "Code", preview: "Preview", text: "Text" };
const VAR_RE = /^\{\{[a-zA-Z0-9_]+\}\}$/;
const CTRL_RE = /[\x00-\x1f\x7f]/;

const escapeKdl = (v) => String(v ?? "").replaceAll("\0", "").replaceAll("\\", "\\\\").replaceAll('"', '\\"').replaceAll("\r", "").replaceAll("\n", "\\n").replaceAll("\t", "\\t").replace(/[\x01-\x08\x0b\x0c\x0e-\x1f\x7f]/g, "");
const unescapeKdl = (v) => {
  const s = String(v ?? ""); let o = "";
  for (let i = 0; i < s.length; i++) {
    if (s[i] === "\\" && i + 1 < s.length) {
      const n = s[++i];
      o += n === "n" ? "\n" : n === "r" ? "\r" : n === "t" ? "\t" : n;
    } else o += s[i];
  }
  return o;
};
const normalizeHex = (c) => {
  const s = String(c ?? "").trim();
  if (/^#[0-9a-fA-F]{6}$/.test(s)) return s.toLowerCase();
  if (/^#[0-9a-fA-F]{3}$/.test(s)) return `#${s[1]}${s[1]}${s[2]}${s[2]}${s[3]}${s[3]}`.toLowerCase();
  return DEFAULTS.accent;
};
const checkUrl = (raw, allowMailto) => {
  const s = String(raw ?? "").trim();
  if (!s) return "";
  if (CTRL_RE.test(s) || s.startsWith("//")) return null;
  if (VAR_RE.test(s) || /^https:\/\//i.test(s) || /^cid:/i.test(s) || (allowMailto && /^mailto:/i.test(s))) return s;
  return null;
};
const isValidLinkUrl = (r) => checkUrl(r, true) !== null;
const isValidImageUrl = (r) => checkUrl(r, false) !== null;
const safeLinkUrl = (r) => { const ok = checkUrl(r, true); return ok === null ? "" : escapeKdl(ok); };
const safeImageUrl = (r) => { const ok = checkUrl(r, false); return ok === null ? "" : escapeKdl(ok); };

// KDL-aware lexer & lossless block codec
const lineAt = (src, idx) => { let l = 1; for (let i = 0; i < idx && i < src.length; i++) if (src[i] === "\n") l++; return l; };

function skipWs(src, i, end) {
  while (i < end) {
    const c = src[i];
    if (c === " " || c === "\t" || c === "\r" || c === "\n") { i++; continue; }
    if (c === "/" && src[i + 1] === "/") { i += 2; while (i < end && src[i] !== "\n") i++; continue; }
    if (c === "/" && src[i + 1] === "*") {
      const st = i; i += 2; let d = 1;
      while (i < end && d > 0) {
        if (src[i] === "/" && src[i + 1] === "*") { d++; i += 2; }
        else if (src[i] === "*" && src[i + 1] === "/") { d--; i += 2; }
        else i++;
      }
      if (d > 0) { const line = lineAt(src, st); return { error: `Unterminated block comment near line ${line}`, line }; }
      continue;
    }
    break;
  }
  return { i };
}
function scanQuoted(src, i, end) {
  const st = i;
  if (src.startsWith('"""', i)) {
    i += 3;
    while (i < end) {
      if (src[i] === "\\") { i += 2; continue; }
      if (src.startsWith('"""', i)) return { end: i + 3 };
      i++;
    }
    const line = lineAt(src, st); return { error: `Unterminated multiline string near line ${line}`, line };
  }
  i++;
  while (i < end) {
    if (src[i] === "\\") { i += 2; continue; }
    if (src[i] === '"') return { end: i + 1 };
    if (src[i] === "\n") break;
    i++;
  }
  const line = lineAt(src, st); return { error: `Unterminated string near line ${line}`, line };
}
function scanRaw(src, i, end) {
  const st = i; let h = 0;
  while (i < end && src[i] === "#") { h++; i++; }
  if (src[i] !== '"') return { end: st + 1 };
  const close = '"' + "#".repeat(h); i++;
  while (i < end) { if (src.startsWith(close, i)) return { end: i + close.length }; i++; }
  const line = lineAt(src, st); return { error: `Unterminated raw string near line ${line}`, line };
}
function matchBrace(src, openIdx, end) {
  let i = openIdx + 1, d = 1;
  while (i < end) {
    const ws = skipWs(src, i, end); if (ws.error) return ws; i = ws.i;
    if (i >= end) break;
    const c = src[i];
    if (c === '"') { const q = scanQuoted(src, i, end); if (q.error) return q; i = q.end; }
    else if (c === "#") { const r = scanRaw(src, i, end); if (r.error) return r; i = r.end; }
    else if (c === "{") { d++; i++; }
    else if (c === "}") { if (--d === 0) return { close: i }; i++; }
    else i++;
  }
  const line = lineAt(src, openIdx); return { error: `Unbalanced '{' near line ${line}`, line };
}
function validateKdl(src) {
  let i = 0; const end = src.length, stack = [];
  while (i < end) {
    const ws = skipWs(src, i, end); if (ws.error) return { ok: false, error: ws.error, line: ws.line }; i = ws.i;
    if (i >= end) break;
    const c = src[i];
    if (c === '"') { const q = scanQuoted(src, i, end); if (q.error) return { ok: false, error: q.error, line: q.line }; i = q.end; }
    else if (c === "#") { const r = scanRaw(src, i, end); if (r.error) return { ok: false, error: r.error, line: r.line }; i = r.end; }
    else if (c === "{") { stack.push(i); i++; }
    else if (c === "}") {
      if (!stack.length) { const line = lineAt(src, i); return { ok: false, error: `Unexpected '}' near line ${line}`, line }; }
      stack.pop(); i++;
    } else i++;
  }
  if (stack.length) { const line = lineAt(src, stack[stack.length - 1]); return { ok: false, error: `Unbalanced '{' near line ${line}`, line }; }
  return { ok: true };
}
function findCardBody(src) {
  let i = 0; const end = src.length;
  while (i < end) {
    const ws = skipWs(src, i, end); if (ws.error) return ws; i = ws.i;
    if (i >= end) break;
    const c = src[i];
    if (c === '"') { const q = scanQuoted(src, i, end); if (q.error) return q; i = q.end; continue; }
    if (c === "#") { const r = scanRaw(src, i, end); if (r.error) return r; i = r.end; continue; }
    if (c === "/" && src[i + 1] === "-") {
      // Skip slashdashed node/body completely
      i += 2;
      while (i < end) {
        const w = skipWs(src, i, end); if (w.error) return w; i = w.i;
        if (i >= end || src[i] === ";" || src[i] === "\n") { i++; break; }
        if (src[i] === '"') { const q = scanQuoted(src, i, end); if (q.error) return q; i = q.end; }
        else if (src[i] === "#") { const r = scanRaw(src, i, end); if (r.error) return r; i = r.end; }
        else if (src[i] === "{") { const m = matchBrace(src, i, end); if (m.error) return m; i = m.close + 1; break; }
        else i++;
      }
      continue;
    }
    if (src.startsWith("frame", i) && (i === 0 || /[\s{;}]/.test(src[i - 1])) && /\s/.test(src[i + 5] || "")) {
      let j = i + 5;
      while (j < end && src[j] !== "{" && src[j] !== "\n") {
        if (src[j] === '"') { const q = scanQuoted(src, j, end); if (q.error) return q; j = q.end; }
        else if (src[j] === "#") { const r = scanRaw(src, j, end); if (r.error) return r; j = r.end; }
        else j++;
      }
      if (/id\s*=\s*"card"/.test(src.slice(i, j)) && src[j] === "{") {
        const m = matchBrace(src, j, end); if (m.error) return m;
        return { bodyStart: j + 1, bodyEnd: m.close };
      }
    }
    i++;
  }
  return null;
}
function splitNodes(src, start, end) {
  const spans = []; let i = start;
  while (i < end) {
    const ws = skipWs(src, i, end); if (ws.error) return ws; i = ws.i;
    if (i >= end) break;
    if (src[i] === ";") { i++; continue; }
    const ns = i; let sd = false;
    if (src[i] === "/" && src[i + 1] === "-") { sd = true; i += 2; const w = skipWs(src, i, end); if (w.error) return w; i = w.i; }
    while (i < end) {
      const c = src[i];
      if (c === '"') { const q = scanQuoted(src, i, end); if (q.error) return q; i = q.end; }
      else if (c === "#") { const r = scanRaw(src, i, end); if (r.error) return r; i = r.end; }
      else if (c === "/" && src[i + 1] === "/") { i += 2; while (i < end && src[i] !== "\n") i++; break; }
      else if (c === "/" && src[i + 1] === "*") { const w = skipWs(src, i, end); if (w.error) return w; i = w.i; }
      else if (c === "{") { const m = matchBrace(src, i, end); if (m.error) return m; i = m.close + 1; break; }
      else if (c === ";" || c === "\n") { i++; break; }
      else i++;
    }
    let ne = i;
    while (ne > ns && /[\r\n \t]/.test(src[ne - 1])) ne--;
    if (ne > ns) spans.push({ start: ns, end: ne, source: src.slice(ns, ne), slashdash: sd });
  }
  return { spans };
}
function classifyNode(span) {
  if (span.slashdash) return { type: "raw", source: span.source };
  const s = span.source; let m;
  if ((m = s.match(/^text\s+id="h_[^"]*"[\s\S]*?font-size=\(token\)"type\.h([123])"[\s\S]*?span\s+"((?:\\.|[^"\\])*)"/))) return { type: "heading", level: m[1], text: unescapeKdl(m[2]) };
  if ((m = s.match(/^text\s+id="p_[^"]*"[\s\S]*?span\s+"((?:\\.|[^"\\])*)"/))) return { type: "paragraph", text: unescapeKdl(m[1]) };
  if ((m = s.match(/^frame\s+id="btn_[^"]*"\s+role="cta"[\s\S]*?span\s+"((?:\\.|[^"\\])*)"(?:\s+link="((?:\\.|[^"\\])*)")?/))) return { type: "button", label: unescapeKdl(m[1]), href: m[2] !== undefined ? unescapeKdl(m[2]) : "" };
  if ((m = s.match(/^image\s+id="img_[^"]*"(?:\s+asset="((?:\\.|[^"\\])*)")?(?:\s+name="((?:\\.|[^"\\])*)")?/))) return { type: "image", asset: m[1] !== undefined ? unescapeKdl(m[1]) : "", name: m[2] !== undefined ? unescapeKdl(m[2]) : "" };
  if (/^rect\s+id="div_[^"]*"\s+h=\(px\)1\s+fill=\(token\)"color\.border"/.test(s)) return { type: "divider" };
  if ((m = s.match(/^frame\s+id="sp_[^"]*"\s+h=\(px\)(\d+)\s*\{\s*\}/))) return { type: "spacer", height: Math.max(8, Math.min(64, Number(m[1]) || 16)) };
  if ((m = s.match(/^text\s+id="ft_[^"]*"[\s\S]*?span\s+"((?:\\.|[^"\\])*)"(?:\s+link="((?:\\.|[^"\\])*)")?/))) return { type: "footer", label: unescapeKdl(m[1]), href: m[2] !== undefined ? unescapeKdl(m[2]) : "" };
  return { type: "raw", source: s };
}
function defaultEnvelope(accent, mode, body) {
  const h = mode === "card" ? 420 : mode === "document" ? 900 : 640;
  return `zenith version=1 {\n  project name="Document" mode="${mode || "email"}"\n  tokens {\n    token id="color.bg" value="#f8fafc"\n    token id="color.card" value="#ffffff"\n    token id="color.ink" value="#0f172a"\n    token id="color.muted" value="#475569"\n    token id="color.border" value="#e2e8f0"\n    token id="color.accent" value="${normalizeHex(accent)}"\n    token id="color.accent_fg" value="#ffffff"\n    token id="type.h1" value="24px"\n    token id="type.h2" value="20px"\n    token id="type.h3" value="16px"\n    token id="type.body" value="14px"\n    token id="type.small" value="12px"\n    token id="radius.md" type="dimension" value=(px)8\n    token id="weight.bold" type="fontWeight" value=700\n  }\n  styles {}\n  document id="doc" {\n    page id="page_1" w=(px)600 h=(px)${h} background=(token)"color.bg" {\n      frame id="card" x=(px)0 y=(px)0 w=(px)600 layout="column" fill=(token)"color.card" radius=(token)"radius.md" padding-top=(px)24 padding-right=(px)24 padding-bottom=(px)24 padding-left=(px)24 {\n${body}\n      }\n    }\n  }\n}\n`;
}
function parseZenBlocks(source) {
  const src = String(source ?? "");
  if (!src.trim()) return { ok: true, blocks: [], prefix: "", suffix: "", accent: DEFAULTS.accent, empty: true };
  const valid = validateKdl(src);
  if (!valid.ok) return { ok: false, error: valid.error, line: valid.line, blocks: [] };
  const card = findCardBody(src);
  if (card && card.error) return { ok: false, error: card.error, line: card.line, blocks: [] };
  if (!card) return { ok: true, blocks: [{ type: "raw", source: src }], prefix: "", suffix: "", accent: DEFAULTS.accent, noCard: true };
  const sp = splitNodes(src, card.bodyStart, card.bodyEnd);
  if (sp.error) return { ok: false, error: sp.error, line: sp.line, blocks: [] };
  const am = src.match(/token\s+id="color\.accent"[^>]*value="([^"]*)"/);
  return { ok: true, blocks: sp.spans.map(classifyNode), prefix: src.slice(0, card.bodyStart), suffix: src.slice(card.bodyEnd), accent: am ? normalizeHex(unescapeKdl(am[1])) : DEFAULTS.accent };
}

// Block & preset registry
const _blocks = new Map();
const _presets = new Map();
const _helpers = { escapeKdl, safeLinkUrl, safeImageUrl };
const ctaKdl = (id, label, href, h) => `frame id="btn_${id}" role="cta" layout="column" fill=(token)"color.accent" radius=(token)"radius.md" padding-top=(px)12 padding-right=(px)20 padding-bottom=(px)12 padding-left=(px)20 {\n  text id="btn_lbl_${id}" font-size=(token)"type.body" font-weight=(token)"weight.bold" fill=(token)"color.accent_fg" {\n    span "${h.escapeKdl(label)}" link="${h.safeLinkUrl(href)}"\n  }\n}`;

for (const b of [
  { type: "heading", label: "Heading", keywords: ["title", "h1", "h2", "h3"], fields: [{ key: "text", label: "Heading text", kind: "text", default: "Heading" }, { key: "level", label: "Level", kind: "select", options: ["1", "2", "3"], default: "1" }], toZen: (d, h) => `text id="h_${d._id}" font-size=(token)"type.h${["1", "2", "3"].includes(String(d.level)) ? d.level : "1"}" font-weight=(token)"weight.bold" fill=(token)"color.ink" { span "${h.escapeKdl(d.text)}" }` },
  { type: "paragraph", label: "Paragraph", keywords: ["text", "body", "p"], fields: [{ key: "text", label: "Body copy", kind: "textarea", default: "" }], toZen: (d, h) => `text id="p_${d._id}" font-size=(token)"type.body" fill=(token)"color.muted" { span "${h.escapeKdl(d.text)}" }` },
  { type: "button", label: "Button", keywords: ["cta", "link"], fields: [{ key: "label", label: "Button label", kind: "text", default: "Learn more" }, { key: "href", label: "Destination URL", kind: "link_url", default: "" }], toZen: (d, h) => ctaKdl(d._id, d.label, d.href, h) },
  { type: "image", label: "Image", keywords: ["img", "photo", "banner"], fields: [{ key: "asset", label: "Image URL", kind: "image_url", default: "" }, { key: "name", label: "Alt text", kind: "text", default: "" }], toZen: (d, h) => `image id="img_${d._id}" asset="${h.safeImageUrl(d.asset)}" name="${h.escapeKdl(d.name)}"` },
  { type: "divider", label: "Divider", keywords: ["hr", "line"], fields: [], toZen: (d) => `rect id="div_${d._id}" h=(px)1 fill=(token)"color.border"` },
  { type: "spacer", label: "Spacer", keywords: ["gap", "space"], fields: [{ key: "height", label: "Height (8-64px)", kind: "number", min: 8, max: 64, default: 16 }], toZen: (d) => `frame id="sp_${d._id}" h=(px)${Math.max(8, Math.min(64, Number(d.height) || 16))} {}` },
  { type: "footer", label: "Footer Link", keywords: ["unsubscribe", "legal"], fields: [{ key: "label", label: "Link text", kind: "text", default: "Unsubscribe" }, { key: "href", label: "Destination URL", kind: "link_url", default: "{{unsubscribe_url}}" }], toZen: (d, h) => `text id="ft_${d._id}" font-size=(token)"type.small" fill=(token)"color.muted" { span "${h.escapeKdl(d.label)}" link="${h.safeLinkUrl(d.href)}" }` },
]) _blocks.set(b.type, b);

const warn = (m, v) => { if (typeof console !== "undefined" && console.warn) console.warn(m, v); };
function registerBlock(def) {
  if (!def || typeof def.type !== "string" || !def.type.trim() || typeof def.label !== "string" || typeof def.toZen !== "function" || !Array.isArray(def.fields)) {
    warn("ZenithEmbed.registerBlock: invalid definition", def); return false;
  }
  _blocks.set(def.type.trim(), { type: def.type.trim(), label: def.label, keywords: Array.isArray(def.keywords) ? def.keywords.map(String) : [], fields: def.fields, toZen: def.toZen });
  return true;
}
function registerPreset(p) {
  if (!p || typeof p.id !== "string" || !p.id.trim() || typeof p.label !== "string" || typeof p.source !== "string") {
    warn("ZenithEmbed.registerPreset: invalid preset", p); return false;
  }
  _presets.set(p.id.trim(), { id: p.id.trim(), label: p.label, source: p.source });
  if (typeof document !== "undefined") document.querySelectorAll("zenith-editor").forEach((n) => n._refreshPresets && n._refreshPresets());
  return true;
}
function emitZen(blocks, opts = {}) {
  const indent = "        ", lines = [];
  blocks.forEach((blk, idx) => {
    if (!blk) return;
    if (blk.type === "raw") { if (blk.source !== undefined) lines.push(String(blk.source)); return; }
    const def = _blocks.get(blk.type);
    if (!def) { if (blk.source !== undefined) lines.push(String(blk.source)); return; }
    let kdl = "";
    try { kdl = def.toZen({ ...blk, _id: idx + 1 }, _helpers); } catch (e) { warn("ZenithEmbed: block toZen failed", e); return; }
    if (kdl) lines.push(String(kdl).split("\n").map((l) => indent + l).join("\n"));
  });
  if (opts.prefix !== undefined && opts.suffix !== undefined && !opts.noCard && !opts.empty) {
    let prefix = opts.prefix;
    if (opts.accent) prefix = prefix.replace(/(token\s+id="color\.accent"[^>]*value=")[^"]*(")/, `$1${normalizeHex(opts.accent)}$2`);
    return prefix + (lines.length ? "\n" + lines.join("\n") + "\n      " : "\n      ") + opts.suffix;
  }
  return defaultEnvelope(opts.accent || DEFAULTS.accent, opts.mode || "email", lines.join("\n"));
}
const builtinPresets = () => [
  { id: "blank", label: "Blank", source: emitZen([{ type: "heading", level: "1", text: "Untitled" }, { type: "paragraph", text: "Start writing here..." }]) },
  { id: "announcement", label: "Announcement", source: emitZen([{ type: "heading", level: "1", text: "Something new is ready" }, { type: "paragraph", text: "We just shipped a new update." }, { type: "button", label: "Read more", href: "{{cta_url}}" }, { type: "divider" }, { type: "footer", label: "Unsubscribe", href: "{{unsubscribe_url}}" }]) },
  { id: "product-update", label: "Product Update", source: emitZen([{ type: "heading", level: "1", text: "Monthly update" }, { type: "paragraph", text: "Highlights and what is coming next." }, { type: "spacer", height: 16 }, { type: "button", label: "Release notes", href: "{{cta_url}}" }, { type: "divider" }, { type: "footer", label: "Unsubscribe", href: "{{unsubscribe_url}}" }]) },
];
const getPresets = () => (_presets.size ? Array.from(_presets.values()) : builtinPresets());
const getBlocks = () => Array.from(_blocks.values());

class HistoryStack {
  constructor(maxDepth = 100, coalesceMs = 400) {
    this.maxDepth = maxDepth; this.coalesceMs = coalesceMs;
    this.undoStack = []; this.redoStack = []; this._lastTs = 0; this._lastKey = "";
  }
  push(snap, opts = {}) {
    if (opts.isComposing) return false;
    const now = typeof opts.now === "number" ? opts.now : Date.now(), key = opts.key || "";
    const top = this.undoStack[this.undoStack.length - 1];
    if (top && top.source === snap.source) return false;
    if (top && key && key === this._lastKey && now - this._lastTs < this.coalesceMs) {
      this._lastTs = now; this.redoStack.length = 0; return true;
    }
    this.undoStack.push(snap); if (this.undoStack.length > this.maxDepth) this.undoStack.shift();
    this._lastTs = now; this._lastKey = key; this.redoStack.length = 0; return true;
  }
  undo(cur) { if (!this.undoStack.length) return null; const p = this.undoStack.pop(); if (cur) this.redoStack.push(cur); this._lastKey = ""; return p; }
  redo(cur) { if (!this.redoStack.length) return null; const n = this.redoStack.pop(); if (cur) this.undoStack.push(cur); this._lastKey = ""; return n; }
}

function lintDocument({ source = "", blocks = [], htmlBytes = 0, clipLimit = 102400, requiredVariables = [] } = {}) {
  const issues = [];
  if (clipLimit > 0 && htmlBytes > clipLimit) issues.push({ level: "error", code: "gmail_clip", message: `HTML ${(htmlBytes / 1024).toFixed(1)} KB exceeds ${(clipLimit / 1024).toFixed(0)} KB clip limit` });
  else if (clipLimit > 0 && htmlBytes > 90 * 1024) issues.push({ level: "warn", code: "gmail_clip_warn", message: `HTML ${(htmlBytes / 1024).toFixed(1)} KB nearing clip limit` });
  for (const b of blocks) {
    if ((b.type === "button" || b.type === "footer") && b.href && !isValidLinkUrl(b.href)) issues.push({ level: "error", code: "unsafe_url", message: `Unsafe ${b.type} URL: ${b.href}` });
    else if (b.type === "image") {
      if (b.asset && !isValidImageUrl(b.asset)) issues.push({ level: "error", code: "unsafe_image_url", message: `Unsafe image URL: ${b.asset}` });
      if (!String(b.name ?? "").trim()) issues.push({ level: "warn", code: "missing_alt", message: "Image missing alt text (name)" });
    }
  }
  for (const v of requiredVariables) if (!source.includes(`{{${v}}}`)) issues.push({ level: "warn", code: "missing_var", message: `Missing required variable {{${v}}}` });
  return issues;
}

const ZenithEmbed = { registerBlock, registerPreset, getBlocks, getPresets, escapeKdl, safeLinkUrl, safeImageUrl };
if (typeof globalThis !== "undefined") {
  globalThis.ZenithEmbed = ZenithEmbed;
  globalThis.__ZenithEmbedCore = { escapeKdl, unescapeKdl, safeLinkUrl, safeImageUrl, isValidLinkUrl, isValidImageUrl, validateKdl, parseZenBlocks, emitZen, HistoryStack, lintDocument, registerBlock, registerPreset, getBlocks, getPresets };
}

// Web Component
if (typeof HTMLElement !== "undefined" && typeof customElements !== "undefined") {
  const parseList = (r, fb) => { const o = r ? r.split(",").map((s) => s.trim()).filter(Boolean) : []; return o.length ? o : fb; };
  const parseWidths = (r) => { const o = parseList(r, []).map((v) => parseInt(v, 10)).filter((n) => n >= 240 && n <= 1440); return o.length ? o : DEFAULTS.widths; };
  const el = (tag, cls, attrs) => {
    const n = document.createElement(tag);
    if (cls) n.className = cls;
    if (attrs) for (const [k, v] of Object.entries(attrs)) if (v != null) n.setAttribute(k, String(v));
    return n;
  };
  const btn = (cls, text, fn, attrs) => { const b = el("button", cls, { type: "button", ...attrs }); b.textContent = text; b.addEventListener("click", fn); return b; };

  class ZenithEditorElement extends HTMLElement {
    constructor() {
      super();
      this._init = false; this._tab = "visual"; this._width = DEFAULTS.widths[0]; this._inboxTheme = "light";
      this._source = ""; this._meta = {}; this._blocks = []; this._syntaxError = null; this._dirty = false;
      this._lastHtml = ""; this._lastHtmlBytes = 0; this._timer = null; this._abort = null; this._seq = 0;
      this._lastFocused = null; this._dragIdx = -1; this._history = new HistoryStack(100, 400);
      this._slash = null; this._slashCleanup = null; this._varMenu = null; this._varCleanup = null;
    }
    connectedCallback() {
      if (this._init) return; this._init = true;
      const a = (k) => this.getAttribute(k) || "";
      this._cfg = {
        mode: a("mode") || DEFAULTS.mode,
        tabs: parseList(a("tabs"), DEFAULTS.tabs).filter((t) => TAB_LABELS[t]),
        widths: parseWidths(a("preview-widths")),
        variables: parseList(a("variables"), []),
        requiredVariables: parseList(a("required-variables"), []),
        endpoint: a("preview-endpoint"),
        clipLimit: parseInt(a("gmail-clip-limit") || DEFAULTS.clipLimit, 10) || 0,
        theme: a("theme") || "auto",
      };
      if (!this._cfg.tabs.length) this._cfg.tabs = DEFAULTS.tabs;
      this._tab = this._cfg.tabs[0]; this._width = this._cfg.widths[0];
      if (this._cfg.theme === "dark" || this._cfg.theme === "light") this.setAttribute("data-theme", this._cfg.theme);
      const q = (k) => (a(k) ? document.querySelector(a(k)) : null);
      this._hostTa = q("target-textarea"); this._hostSample = q("sample-email-input");
      this._hostIframe = q("preview-iframe"); this._hostText = q("preview-text-el"); this._hostBadge = q("clip-badge-el");
      if (this._hostIframe) this._hostIframe.setAttribute("sandbox", "");
      this._buildDom();
      this._source = this._hostTa && this._hostTa.value.trim() ? this._hostTa.value : getPresets()[0].source;
      this._syncTa(); this._code.value = this._source; this._parse(); this._renderBlocks(); this._bindKeys(); this._lint();
      if (this._cfg.endpoint) this._schedulePreview(50);
    }
    disconnectedCallback() { clearTimeout(this._timer); if (this._abort) this._abort.abort(); this._closeSlash(); this._closeVarMenu(); }
    _buildDom() {
      this.textContent = "";
      const bar = el("div", "ze-toolbar"), tabs = el("div", "ze-tabs", { role: "tablist" });
      this._tabBtns = {};
      for (const t of this._cfg.tabs) tabs.appendChild(this._tabBtns[t] = btn("ze-tab", TAB_LABELS[t], () => this._switchTab(t), { role: "tab", "aria-selected": String(t === this._tab) }));
      const act = el("div", "ze-toolbar-actions");
      act.append(btn("ze-btn-sm", "Undo", () => this._undo(), { title: "Undo (Ctrl+Z)" }), btn("ze-btn-sm", "Redo", () => this._redo(), { title: "Redo (Ctrl+Shift+Z)" }));
      if (this._cfg.mode === "email") {
        this._presetSel = el("select", "ze-preset-select", { "aria-label": "Starter preset" });
        this._refreshPresets();
        this._presetSel.addEventListener("change", () => { const p = getPresets().find((x) => x.id === this._presetSel.value); if (p) this._applyPreset(p); this._presetSel.value = ""; });
        act.appendChild(this._presetSel);
      }
      const widths = el("div", "ze-widths"); this._wBtns = {};
      for (const w of this._cfg.widths) widths.appendChild(this._wBtns[w] = btn("ze-width-btn", w >= 560 ? `${w}px Desktop` : w <= 420 ? `${w}px Mobile` : `${w}px`, () => this._setWidth(w), { "aria-pressed": String(w === this._width) }));
      this._themeBtn = btn("ze-width-btn", "Light", () => {
        this._inboxTheme = this._inboxTheme === "light" ? "dark" : "light";
        this._themeBtn.textContent = this._inboxTheme === "light" ? "Light" : "Dark";
        this._renderPreview(this._lastHtml);
      });
      widths.appendChild(this._themeBtn); bar.append(tabs, act, widths); this.appendChild(bar);
      if (this._cfg.variables.length) {
        const vr = el("div", "ze-vars"), vl = el("span", "ze-vars-label"); vl.textContent = "Variables:"; vr.appendChild(vl);
        for (const v of this._cfg.variables) vr.appendChild(btn("ze-var-pill", `{{${v}}}`, () => this._insertVar(`{{${v}}}`)));
        this.appendChild(vr);
      }
      this._errBanner = el("div", "ze-syntax-banner", { role: "alert", hidden: "" }); this.appendChild(this._errBanner);
      const body = el("div", "ze-body"); this._panels = {};
      const vis = el("div", "ze-panel"); this._list = el("div", "ze-block-list");
      const addRow = el("div", "ze-add-row"), addBtn = btn("ze-btn-add", "+ Add block", () => this._openSlash(addBtn, null));
      addRow.appendChild(addBtn); vis.append(this._list, addRow); this._panels.visual = vis; body.appendChild(vis);
      const code = el("div", "ze-panel"); this._code = el("textarea", "ze-code", { spellcheck: "false", "aria-label": "Zenith KDL source" });
      this._code.addEventListener("focus", () => { this._lastFocused = this._code; });
      this._code.addEventListener("input", (ev) => {
        if (ev.isComposing) return;
        this._history.push({ source: this._source, s: this._code.selectionStart, e: this._code.selectionEnd }, { key: "code" });
        this._source = this._code.value; this._dirty = true; this._syncTa(); this._parse(); this._checkVar(this._code); this._emit(); this._lint(); this._schedulePreview();
      });
      code.appendChild(this._code); this._panels.code = code; body.appendChild(code);
      const prev = el("div", "ze-panel"); this._pWrap = el("div", "ze-preview-wrap");
      this._iframe = el("iframe", "ze-preview-iframe", { sandbox: "", title: "Email preview" }); this._iframe.style.width = `${this._width}px`;
      this._pWrap.appendChild(this._iframe); prev.appendChild(this._pWrap); this._panels.preview = prev; body.appendChild(prev);
      const txt = el("div", "ze-panel"); this._textEl = el("pre", "ze-text-preview"); this._textEl.textContent = "Plain-text preview will appear here.";
      txt.appendChild(this._textEl); this._panels.text = txt; body.appendChild(txt); this.appendChild(body);
      const st = el("div", "ze-status"); this._linter = el("div", "ze-diagnostics"); this._badge = el("span", "ze-clip-badge");
      st.append(this._linter, this._badge); this.appendChild(st); this._showPanel();
    }
    _parse() {
      const r = parseZenBlocks(this._source);
      if (!r.ok) { this._syntaxError = r.error; this._errBanner.textContent = `KDL syntax error: ${r.error} — fix in Code tab before editing visually.`; this._errBanner.removeAttribute("hidden"); return; }
      this._syntaxError = null; this._errBanner.setAttribute("hidden", ""); this._blocks = r.blocks;
      this._meta = { prefix: r.prefix, suffix: r.suffix, accent: r.accent, noCard: r.noCard, empty: r.empty };
    }
    _commit(key) {
      if (this._syntaxError) return;
      this._history.push({ source: this._source }, { key: key || "" });
      this._source = emitZen(this._blocks, { ...this._meta, mode: this._cfg.mode });
      this._code.value = this._source; this._dirty = true; this._syncTa(); this._emit(); this._lint(); this._schedulePreview();
    }
    _renderBlocks() {
      this._closeSlash(); this._closeVarMenu();
      this._list.textContent = "";
      if (!this._blocks.length) { const e = el("div", "ze-empty"); e.textContent = "No blocks yet. Click + Add block to start."; this._list.appendChild(e); return; }
      this._blocks.forEach((blk, idx) => {
        const card = el("div", "ze-block-card", { draggable: "true" });
        card.addEventListener("dragstart", () => { this._dragIdx = idx; card.classList.add("ze-dragging"); });
        card.addEventListener("dragend", () => { this._dragIdx = -1; card.classList.remove("ze-dragging"); });
        card.addEventListener("dragover", (e) => e.preventDefault());
        card.addEventListener("drop", (e) => { e.preventDefault(); if (this._dragIdx >= 0 && this._dragIdx !== idx) this._move(this._dragIdx, idx); });
        const hdr = el("div", "ze-block-hdr"), hnd = el("span", "ze-drag-handle"); hnd.textContent = "⋮⋮";
        const def = _blocks.get(blk.type), tl = el("span", "ze-block-type"); tl.textContent = def ? def.label : blk.type === "raw" ? "Raw KDL" : blk.type;
        const ctrl = el("div", "ze-block-actions");
        const up = btn("ze-icon-btn", "↑", () => this._move(idx, idx - 1), { title: "Move up (Alt+↑)" }); if (idx === 0) up.disabled = true;
        const dn = btn("ze-icon-btn", "↓", () => this._move(idx, idx + 1), { title: "Move down (Alt+↓)" }); if (idx === this._blocks.length - 1) dn.disabled = true;
        ctrl.append(up, dn, btn("ze-icon-btn", "⧉", () => this._dup(idx), { title: "Duplicate (Ctrl+D)" }), btn("ze-icon-btn", "×", () => { this._blocks.splice(idx, 1); this._commit(); this._renderBlocks(); }, { title: "Delete" }));
        hdr.append(hnd, tl, ctrl); card.appendChild(hdr);
        if (blk.type === "raw") { const pre = el("pre", "ze-raw-kdl"); pre.textContent = blk.source || ""; card.appendChild(pre); }
        else if (def && def.fields.length) {
          const fw = el("div", "ze-block-fields");
          for (const f of def.fields) {
            const row = el("label", "ze-field"), fl = el("span", "ze-label"); fl.textContent = f.label;
            let inp;
            if (f.kind === "textarea") inp = el("textarea", "ze-textarea", { rows: "2" });
            else if (f.kind === "select") { inp = el("select", "ze-input"); for (const ov of f.options || []) { const o = el("option", "", { value: ov }); o.textContent = ov; inp.appendChild(o); } }
            else if (f.kind === "number") inp = el("input", "ze-input", { type: "number", min: f.min ?? 0, max: f.max ?? 999 });
            else inp = el("input", "ze-input", { type: "text" });
            inp.value = blk[f.key] ?? f.default ?? "";
            inp.addEventListener("focus", () => { this._lastFocused = inp; });
            inp.addEventListener("input", (ev) => {
              if (ev.isComposing) return;
              blk[f.key] = f.kind === "number" ? Number(inp.value) : inp.value;
              if (blk.type === "paragraph" && f.key === "text" && inp.value === "/") { this._openSlash(inp, idx); return; }
              this._checkVar(inp); this._commit(`b:${idx}:${f.key}`);
            });
            inp.addEventListener("keydown", (ev) => {
              if (ev.altKey && ev.key === "ArrowUp") { ev.preventDefault(); this._move(idx, idx - 1); }
              else if (ev.altKey && ev.key === "ArrowDown") { ev.preventDefault(); this._move(idx, idx + 1); }
              else if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "d") { ev.preventDefault(); this._dup(idx); }
            });
            if (blk.type === "heading" || blk.type === "paragraph") inp.addEventListener("paste", (ev) => this._cleanPaste(ev, blk, idx, f.key, inp));
            row.append(fl, inp); fw.appendChild(row);
          }
          card.appendChild(fw);
        }
        this._list.appendChild(card);
      });
    }
    _cleanPaste(ev, blk, idx, key, inp) {
      const text = ev.clipboardData && ev.clipboardData.getData("text/plain"); if (text == null) return;
      ev.preventDefault();
      const parts = text.replace(/\r\n/g, "\n").split(/\n{2,}/).map((p) => p.trim()).filter(Boolean);
      if (blk.type === "paragraph" && !String(blk.text || "").trim() && parts.length > 1) {
        this._blocks.splice(idx, 1, ...parts.map((t) => ({ type: "paragraph", text: t }))); this._commit(); this._renderBlocks(); return;
      }
      const s = inp.selectionStart ?? inp.value.length, e = inp.selectionEnd ?? s;
      inp.value = inp.value.slice(0, s) + text + inp.value.slice(e); blk[key] = inp.value; this._commit(`p:${idx}`);
    }
    _move(f, t) { if (t < 0 || t >= this._blocks.length || f === t) return; const [it] = this._blocks.splice(f, 1); this._blocks.splice(t, 0, it); this._commit(); this._renderBlocks(); }
    _dup(i) { this._blocks.splice(i + 1, 0, JSON.parse(JSON.stringify(this._blocks[i]))); this._commit(); this._renderBlocks(); }
    _applyPreset(p) { this._history.push({ source: this._source }); this._source = p.source; this._code.value = p.source; this._dirty = true; this._syncTa(); this._parse(); this._renderBlocks(); this._emit(); this._lint(); this._schedulePreview(50); }
    _closeSlash() {
      if (this._slashCleanup) { this._slashCleanup(); this._slashCleanup = null; }
      if (this._slash) { this._slash.remove(); this._slash = null; }
    }
    _closeVarMenu() {
      if (this._varCleanup) { this._varCleanup(); this._varCleanup = null; }
      if (this._varMenu) { this._varMenu.remove(); this._varMenu = null; }
    }
    _mountPopover(anchor, gap, items, onClose) {
      const menu = el("div", "ze-popover", { role: "listbox" });
      let idx = 0;
      const setActive = (next) => {
        idx = (next + items.length) % items.length;
        items.forEach((it, i) => it.setAttribute("aria-selected", String(i === idx)));
        if (items[idx].scrollIntoView) items[idx].scrollIntoView({ block: "nearest" });
      };
      for (const it of items) menu.appendChild(it);
      setActive(0);
      const r = anchor.getBoundingClientRect();
      menu.style.top = `${r.bottom + gap}px`; menu.style.left = `${r.left}px`;
      this.appendChild(menu);
      const mr = menu.getBoundingClientRect();
      const top = Math.max(0, Math.min(r.bottom + gap, window.innerHeight - mr.height));
      const left = Math.max(0, Math.min(r.left, window.innerWidth - mr.width));
      menu.style.top = `${top}px`; menu.style.left = `${left}px`;
      const onDown = (ev) => { if (!menu.contains(ev.target) && ev.target !== anchor) onClose(); };
      const onKey = (ev) => {
        if (!anchor.isConnected) { onClose(); return; }
        if (ev.isComposing) return;
        if (ev.key === "ArrowDown") { ev.preventDefault(); setActive(idx + 1); }
        else if (ev.key === "ArrowUp") { ev.preventDefault(); setActive(idx - 1); }
        else if (ev.key === "Enter") { ev.preventDefault(); items[idx].click(); }
        else if (ev.key === "Escape") { ev.preventDefault(); onClose(); if (anchor.isConnected) anchor.focus(); }
        else if (ev.key === "Tab") { onClose(); }
      };
      document.addEventListener("mousedown", onDown);
      document.addEventListener("keydown", onKey);
      window.addEventListener("scroll", onClose, true);
      window.addEventListener("resize", onClose);
      return { menu, cleanup: () => { document.removeEventListener("mousedown", onDown); document.removeEventListener("keydown", onKey); window.removeEventListener("scroll", onClose, true); window.removeEventListener("resize", onClose); } };
    }
    _openSlash(anchor, replaceIdx) {
      this._closeSlash();
      const items = getBlocks().map((d) => btn("ze-popover-item", d.label, () => {
        const blk = { type: d.type }; for (const f of d.fields) blk[f.key] = f.default ?? "";
        if (replaceIdx != null) this._blocks.splice(replaceIdx, 1, blk); else this._blocks.push(blk);
        this._closeSlash(); this._commit(); this._renderBlocks();
      }, { role: "option", "aria-selected": "false" }));
      if (!items.length) return;
      const p = this._mountPopover(anchor, 4, items, () => this._closeSlash());
      this._slash = p.menu; this._slashCleanup = p.cleanup;
    }
    _checkVar(t) {
      if (!this._cfg.variables.length) return;
      const pos = t.selectionStart ?? t.value.length, m = t.value.slice(0, pos).match(/\{\{([a-zA-Z0-9_]*)$/);
      if (!m) { this._closeVarMenu(); return; }
      const hits = this._cfg.variables.filter((v) => v.toLowerCase().startsWith(m[1].toLowerCase()));
      if (!hits.length) { this._closeVarMenu(); return; }
      this._closeVarMenu();
      const items = hits.map((v) => btn("ze-popover-item", `{{${v}}}`, () => {
        const st = pos - m[0].length, tok = `{{${v}}}`, caret = st + tok.length;
        t.value = t.value.slice(0, st) + tok + t.value.slice(pos);
        this._closeVarMenu(); t.focus(); t.setSelectionRange(caret, caret);
        t.dispatchEvent(new Event("input", { bubbles: true }));
      }, { role: "option", "aria-selected": "false" }));
      const p = this._mountPopover(t, 2, items, () => this._closeVarMenu());
      this._varMenu = p.menu; this._varCleanup = p.cleanup;
    }
    _insertVar(tok) {
      const t = this._lastFocused || this._code; if (!t) return;
      const s = t.selectionStart ?? t.value.length, e = t.selectionEnd ?? s;
      t.value = t.value.slice(0, s) + tok + t.value.slice(e); t.focus(); t.setSelectionRange(s + tok.length, s + tok.length);
      t.dispatchEvent(new Event("input", { bubbles: true }));
    }
    _bindKeys() {
      this.addEventListener("keydown", (ev) => {
        if (ev.isComposing || !(ev.ctrlKey || ev.metaKey)) return;
        const k = ev.key.toLowerCase();
        if (k === "s") { ev.preventDefault(); this.dispatchEvent(new CustomEvent("zenith-save", { bubbles: true, cancelable: true, detail: { source: this._source, blocks: this._blocks } })); }
        else if (k === "z" && !ev.shiftKey && (this._tab === "visual" || ev.target === this._code)) { ev.preventDefault(); this._undo(); }
        else if (((k === "z" && ev.shiftKey) || k === "y") && (this._tab === "visual" || ev.target === this._code)) { ev.preventDefault(); this._redo(); }
      });
    }
    _restore(snap) {
      if (!snap) return;
      this._source = snap.source; this._code.value = this._source;
      if (typeof snap.s === "number") this._code.setSelectionRange(snap.s, snap.e ?? snap.s);
      this._syncTa(); this._parse(); this._renderBlocks(); this._emit(); this._lint(); this._schedulePreview();
    }
    _undo() { this._restore(this._history.undo({ source: this._source, s: this._code.selectionStart, e: this._code.selectionEnd })); }
    _redo() { this._restore(this._history.redo({ source: this._source, s: this._code.selectionStart, e: this._code.selectionEnd })); }
    _switchTab(t) {
      this._closeSlash(); this._closeVarMenu();
      this._tab = t; for (const [k, b] of Object.entries(this._tabBtns)) b.setAttribute("aria-selected", String(k === t));
      if (t === "visual") { this._parse(); this._renderBlocks(); } else if (t === "code") this._code.value = this._source; else this._schedulePreview(20);
      this._showPanel();
    }
    _showPanel() { for (const [k, p] of Object.entries(this._panels)) k === this._tab ? p.removeAttribute("hidden") : p.setAttribute("hidden", ""); }
    _setWidth(px) { this._width = px; for (const [k, b] of Object.entries(this._wBtns)) b.setAttribute("aria-pressed", String(Number(k) === px)); this._iframe.style.width = `${px}px`; if (this._hostIframe) this._hostIframe.style.width = `${px}px`; }
    _syncTa() { if (this._hostTa && this._hostTa.value !== this._source) this._hostTa.value = this._source; }
    _emit() { this.dispatchEvent(new CustomEvent("zenith-change", { bubbles: true, detail: { source: this._source, blocks: this._blocks, dirty: this._dirty } })); }
    _lint() {
      const issues = lintDocument({ source: this._source, blocks: this._blocks, htmlBytes: this._lastHtmlBytes, clipLimit: this._cfg.clipLimit, requiredVariables: this._cfg.requiredVariables });
      this._linter.textContent = "";
      if (!issues.length) { const ok = el("span", "ze-diag-ok"); ok.textContent = "No issues"; this._linter.appendChild(ok); }
      else for (const i of issues) { const sp = el("span", i.level === "error" ? "ze-diag-error" : "ze-diag-warn"); sp.textContent = i.message; this._linter.appendChild(sp); }
      const txt = this._lastHtmlBytes > 0 ? `${(this._lastHtmlBytes / 1024).toFixed(1)} KB` : "—";
      for (const n of [this._badge, this._hostBadge]) {
        if (!n) continue; n.textContent = txt; n.classList.remove("ze-clip-badge--warn", "ze-clip-badge--over");
        if (this._cfg.clipLimit > 0 && this._lastHtmlBytes > this._cfg.clipLimit) n.classList.add("ze-clip-badge--over");
        else if (this._cfg.clipLimit > 0 && this._lastHtmlBytes > 90 * 1024) n.classList.add("ze-clip-badge--warn");
      }
    }
    _refreshPresets() {
      if (!this._presetSel) return;
      this._presetSel.replaceChildren();
      const ph = el("option", "", { value: "" }); ph.textContent = "Preset…"; this._presetSel.appendChild(ph);
      for (const p of getPresets()) { const o = el("option", "", { value: p.id }); o.textContent = p.label; this._presetSel.appendChild(o); }
    }
    _renderPreview(html) {
      const doc = html || "";
      const srcdoc = this._inboxTheme === "dark" ? `<style>:root{color-scheme:dark}body{filter:invert(0.92) hue-rotate(180deg);background:#111827}img{filter:invert(1) hue-rotate(180deg)}</style>${doc}` : doc;
      if (this._pWrap) this._pWrap.classList.toggle("ze-preview-dark", this._inboxTheme === "dark");
      this._iframe.setAttribute("srcdoc", srcdoc); if (this._hostIframe) this._hostIframe.setAttribute("srcdoc", srcdoc);
    }
    _schedulePreview(delay) { if (!this._cfg.endpoint) return; clearTimeout(this._timer); this._timer = setTimeout(() => this._fetchPreview(), delay ?? DEFAULTS.debounceMs); }
    async _fetchPreview() {
      const seq = ++this._seq; if (this._abort) this._abort.abort(); this._abort = new AbortController();
      const headers = { "content-type": "application/json", accept: "application/json" };
      const csrf = document.querySelector('meta[name="csrf-token"]'); if (csrf && csrf.content) headers["X-CSRF-Token"] = csrf.content;
      const showErr = (msg) => {
        if (this._errBanner) { this._errBanner.textContent = msg; this._errBanner.removeAttribute("hidden"); }
        this.dispatchEvent(new CustomEvent("zenith-preview", { bubbles: true, detail: { ok: false, error: msg } }));
      };
      try {
        const res = await fetch(this._cfg.endpoint, { method: "POST", credentials: "same-origin", headers, body: JSON.stringify({ zenith_source: this._source, sample_email: this._hostSample ? this._hostSample.value : "" }), signal: this._abort.signal });
        if (seq !== this._seq) return;
        if (!res.ok) { showErr(`Preview failed (HTTP ${res.status})`); return; }
        const data = await res.json(); if (seq !== this._seq) return;
        if (data && data.ok) {
          this._lastHtml = data.html || ""; this._lastHtmlBytes = Number(data.html_bytes) || this._lastHtml.length;
          this._renderPreview(this._lastHtml); this._textEl.textContent = data.text || ""; if (this._hostText) this._hostText.textContent = data.text || "";
          if (!this._syntaxError && this._errBanner) { this._errBanner.textContent = ""; this._errBanner.setAttribute("hidden", ""); }
          this._lint();
          this.dispatchEvent(new CustomEvent("zenith-preview", { bubbles: true, detail: { ok: true, htmlBytes: this._lastHtmlBytes, warnings: (data && data.warnings) || [] } }));
        } else {
          this._lint();
          showErr(`Preview error: ${(data && data.error) || "invalid response"}`);
        }
      } catch (err) {
        if (err && err.name === "AbortError") return;
        showErr(`Preview request failed: ${(err && err.message) || String(err)}`);
      }
    }
  }
  if (!customElements.get("zenith-editor")) customElements.define("zenith-editor", ZenithEditorElement);
}
