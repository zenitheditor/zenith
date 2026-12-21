// zenith-embed.js (v0.2) - zero-dep CSP-safe <zenith-editor>
const DEFAULTS = { mode: "email", tabs: ["visual", "code", "preview", "text"], widths: [600, 375], clipLimit: 102400, debounceMs: 350, accent: "#2563eb" };
const TAB_LABELS = { visual: "Visual", code: "Code", preview: "Preview", text: "Text" };
const VAR_RE = /^\{\{[a-zA-Z0-9_]+\}\}$/;
const CTRL_RE = /[\x00-\x1f\x7f-\x9f]/;

const escapeKdl = (v) => String(v ?? "").replaceAll("\0", "").replaceAll("\\", "\\\\").replaceAll('"', '\\"').replaceAll("\r", "").replaceAll("\n", "\\n").replaceAll("\t", "\\t").replace(/[\x01-\x08\x0b\x0c\x0e-\x1f\x7f]/g, "");
const ESC_MAP = { n: "\n", r: "\r", t: "\t", b: "\b", f: "\f", "/": "/" };
const unescapeKdl = (v) => {
 const s = String(v ?? ""); let o = "";
 for (let i = 0; i < s.length; i++) {
  if (s[i] === "\\" && i + 1 < s.length) {
   const n = s[++i];
   if (n === "u" && s[i + 1] === "{") {
    const cl = s.indexOf("}", i + 2), hx = cl > i + 2 ? s.slice(i + 2, cl) : "";
    if (/^[0-9a-fA-F]{1,6}$/.test(hx) && parseInt(hx, 16) <= 0x10ffff) { o += String.fromCodePoint(parseInt(hx, 16)); i = cl; continue; }
   }
   o += ESC_MAP[n] || n;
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
 if (VAR_RE.test(s) || /^https:\/\/.+/i.test(s) || /^cid:.+/i.test(s) || (allowMailto && /^mailto:.+/i.test(s))) return s;
 return null;
};
const isValidLinkUrl = (r) => checkUrl(r, true) !== null;
const isValidImageUrl = (r) => checkUrl(r, false) !== null;
const safeLinkUrl = (r) => { const ok = checkUrl(r, true); return ok === null ? "" : escapeKdl(ok); };
const safeImageUrl = (r) => { const ok = checkUrl(r, false); return ok === null ? "" : escapeKdl(ok); };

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
const skipStr = (s, i, e) => (s[i] === '"' ? scanQuoted(s, i, e) : s[i] === "#" ? scanRaw(s, i, e) : null);
function matchBrace(src, openIdx, end) {
 let i = openIdx + 1, d = 1;
 while (i < end) {
  const ws = skipWs(src, i, end); if (ws.error) return ws; i = ws.i;
  if (i >= end) break;
  const st = skipStr(src, i, end);
  if (st) { if (st.error) return st; i = st.end; continue; }
  if (src[i] === "{") d++; else if (src[i] === "}" && --d === 0) return { close: i };
  i++;
 }
 const line = lineAt(src, openIdx); return { error: `Unbalanced '{' near line ${line}`, line };
}
function validateKdl(src) {
 let i = 0; const end = src.length, stack = [];
 while (i < end) {
  const ws = skipWs(src, i, end); if (ws.error) return { ok: false, error: ws.error, line: ws.line }; i = ws.i;
  if (i >= end) break;
  const st = skipStr(src, i, end);
  if (st) { if (st.error) return { ok: false, error: st.error, line: st.line }; i = st.end; continue; }
  if (src[i] === "{") stack.push(i);
  else if (src[i] === "}") {
   if (!stack.length) { const line = lineAt(src, i); return { ok: false, error: `Unexpected '}' near line ${line}`, line }; }
   stack.pop();
  }
  i++;
 }
 if (stack.length) { const line = lineAt(src, stack[stack.length - 1]); return { ok: false, error: `Unbalanced '{' near line ${line}`, line }; }
 return { ok: true };
}
function findCardBody(src) {
 let i = 0; const end = src.length;
 while (i < end) {
  const ws = skipWs(src, i, end); if (ws.error) return ws; i = ws.i;
  if (i >= end) break;
  const st = skipStr(src, i, end);
  if (st) { if (st.error) return st; i = st.end; continue; }
  if (src[i] === "/" && src[i + 1] === "-") {
   i += 2;
   while (i < end) {
    const w = skipWs(src, i, end); if (w.error) return w; i = w.i;
    if (i >= end || src[i] === ";" || src[i] === "\n") { i++; break; }
    const q = skipStr(src, i, end);
    if (q) { if (q.error) return q; i = q.end; }
    else if (src[i] === "{") { const m = matchBrace(src, i, end); if (m.error) return m; i = m.close + 1; break; }
    else i++;
   }
   continue;
  }
  if (src.startsWith("frame", i) && (i === 0 || /[\s{;}]/.test(src[i - 1])) && /\s/.test(src[i + 5] || "")) {
   let j = i + 5;
   while (j < end && src[j] !== "{" && src[j] !== ";") {
    if (src[j] === "/" && (src[j + 1] === "/" || src[j + 1] === "*")) { const w = skipWs(src, j, end); if (w.error) return w; j = w.i; continue; }
    const q = skipStr(src, j, end);
    if (q) { if (q.error) return q; j = q.end; } else j++;
   }
   if (/(?:^|\s)id\s*=\s*"card"(?=\s|$)/.test(src.slice(i, j)) && src[j] === "{") {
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
   const c = src[i], q = skipStr(src, i, end);
   if (q) { if (q.error) return q; i = q.end; }
   else if (c === "/" && src[i + 1] === "/") { i += 2; while (i < end && src[i] !== "\n") i++; break; }
   else if (c === "/" && src[i + 1] === "*") { const w = skipWs(src, i, end); if (w.error) return w; i = w.i; }
   else if (c === "{") { const m = matchBrace(src, i, end); if (m.error) return m; i = m.close + 1; break; }
   else if (c === ";" || c === "\n") { i++; break; }
   else i++;
  }
  let ls = ns, ne = i;
  while (ls > start && (src[ls - 1] === " " || src[ls - 1] === "\t")) ls--;
  while (ne > ns && /[\r\n \t]/.test(src[ne - 1])) ne--;
  if (ne > ns) spans.push({ start: ls, end: ne, source: src.slice(ls, ne), slashdash: sd });
 }
 return { spans };
}
function parseNode(str) {
 const s = str.trim(), n = s.length, nm = s.match(/^([A-Za-z_][\w.-]*)/); if (!nm) return null;
 let i = nm[1].length; const a = [], p = Object.create(null); let inn = null;
 while (i < n) {
  while (i < n && /\s/.test(s[i])) i++;
  if (i >= n) break;
  if (s[i] === "{") {
   const m = matchBrace(s, i, n); if (m.error) return null;
   inn = s.slice(i + 1, m.close).trim();
   return s.slice(m.close + 1).trim() ? null : { name: nm[1], a, p, inn };
  }
  if (s[i] === '"') {
   if (s.startsWith('"""', i)) return null;
   const q = scanQuoted(s, i, n); if (q.error) return null;
   a.push(unescapeKdl(s.slice(i + 1, q.end - 1))); i = q.end; continue;
  }
  const pm = s.slice(i).match(/^([A-Za-z_][\w.-]*)=/); if (!pm || pm[1] in p) return null;
  i += pm[0].length;
  if (s[i] === '"' && !s.startsWith('"""', i)) {
   const q = scanQuoted(s, i, n); if (q.error) return null;
   p[pm[1]] = { r: s.slice(i, q.end), s: unescapeKdl(s.slice(i + 1, q.end - 1)) }; i = q.end;
  } else if (s[i] === "(") {
   const tm = s.slice(i).match(/^\([\w-]+\)(?:"((?:\\.|[^"\\])*)"|(\d+))/); if (!tm) return null;
   p[pm[1]] = { r: tm[0], s: tm[1] !== undefined ? unescapeKdl(tm[1]) : tm[2] }; i += tm[0].length;
  } else return null;
 }
 return { name: nm[1], a, p, inn };
}
const okK = (p, ks) => Object.keys(p).every((k) => ks.includes(k));
const spn = (inn, lnk) => {
 const x = parseNode(inn || "");
 if (!x || x.name !== "span" || x.inn !== null || x.a.length !== 1 || !okK(x.p, lnk ? ["link"] : [])) return null;
 return { text: x.a[0], link: x.p.link ? x.p.link.s : "" };
};
const TX_K = ["id", "font-size", "fill"], H_K = [...TX_K, "font-weight"];
const BT_K = ["id", "role", "layout", "fill", "radius", "padding-top", "padding-right", "padding-bottom", "padding-left"];
function classifyNode(span) {
 const raw = { type: "raw", source: span.source };
 if (span.slashdash) return raw;
 const n = parseNode(span.source); if (!n || n.a.length) return raw;
 const { name: nm, p, inn } = n, id = p.id ? p.id.s : ""; let x, lm;
 if (nm === "text" && id.startsWith("h_") && okK(p, H_K) && (lm = p["font-size"]?.r.match(/^\(token\)"type\.h([123])"$/)) && (x = spn(inn, 0))) return { type: "heading", level: lm[1], text: x.text };
 if (nm === "text" && id.startsWith("p_") && okK(p, TX_K) && (x = spn(inn, 0))) return { type: "paragraph", text: x.text };
 if (nm === "frame" && id.startsWith("btn_") && p.role?.s === "cta" && okK(p, BT_K)) {
  const t = parseNode(inn || "");
  if (t && t.name === "text" && !t.a.length && okK(t.p, H_K) && (x = spn(t.inn, 1))) return { type: "button", label: x.text, href: x.link };
 }
 if (nm === "image" && id.startsWith("img_") && inn === null && okK(p, ["id", "asset", "name"])) return { type: "image", asset: p.asset ? p.asset.s : "", name: p.name ? p.name.s : "" };
 if (nm === "rect" && id.startsWith("div_") && inn === null && okK(p, ["id", "h", "fill"]) && p.h?.r === "(px)1" && p.fill?.r === '(token)"color.border"') return { type: "divider" };
 if (nm === "frame" && id.startsWith("sp_") && inn === "" && okK(p, ["id", "h"]) && /^\(px\)\d+$/.test(p.h?.r || "")) return { type: "spacer", height: Math.max(8, Math.min(64, Number(p.h.s) || 16)) };
 if (nm === "text" && id.startsWith("ft_") && okK(p, TX_K) && (x = spn(inn, 1))) return { type: "footer", label: x.text, href: x.link };
 return raw;
}
function defaultEnvelope(accent, mode, body) {
 const m = ["email", "document", "card"].includes(mode) ? mode : "email", h = m === "card" ? 420 : m === "document" ? 900 : 640;
 const tok = (id, ty, v) => `    token id="${id}" type="${ty}" value=${v}`;
 const cs = [["bg", "#f8fafc"], ["card", "#ffffff"], ["ink", "#0f172a"], ["muted", "#475569"], ["border", "#e2e8f0"], ["accent", normalizeHex(accent)], ["accent_fg", "#ffffff"]].map(([k, v]) => tok(`color.${k}`, "color", `"${v}"`));
 const ts = [["h1", 24], ["h2", 20], ["h3", 16], ["body", 14], ["small", 12]].map(([k, v]) => tok(`type.${k}`, "dimension", `(px)${v}`));
 return `zenith version=1 {\n  project id="proj_1" name="Document" mode="${escapeKdl(m)}"\n  tokens format="zenith-token-v1" {\n${cs.concat(ts).join("\n")}\n${tok("radius.md", "dimension", "(px)8")}\n${tok("weight.bold", "fontWeight", 700)}\n  }\n  styles {}\n  document id="doc" {\n    page id="page_1" w=(px)600 h=(px)${h} background=(token)"color.bg" {\n      frame id="card" x=(px)0 y=(px)0 w=(px)600 layout="column" fill=(token)"color.card" radius=(token)"radius.md" padding-top=(px)24 padding-right=(px)24 padding-bottom=(px)24 padding-left=(px)24 {\n${body}\n      }\n    }\n  }\n}\n`;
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
const isStr = (v) => typeof v === "string" && v.trim().length > 0;
function registerBlock(d) {
 if (!d || !isStr(d.type) || typeof d.label !== "string" || typeof d.toZen !== "function" || !Array.isArray(d.fields)) { warn("ZenithEmbed.registerBlock: invalid", d); return false; }
 const t = d.type.trim(); _blocks.set(t, { type: t, label: d.label, keywords: Array.isArray(d.keywords) ? d.keywords.map(String) : [], fields: d.fields, toZen: d.toZen }); return true;
}
function registerPreset(p) {
 if (!p || !isStr(p.id) || typeof p.label !== "string" || typeof p.source !== "string") { warn("ZenithEmbed.registerPreset: invalid", p); return false; }
 const id = p.id.trim(); _presets.set(id, { id, label: p.label, source: p.source });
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
 ["blank", "Blank", [{ type: "heading", level: "1", text: "Untitled" }, { type: "paragraph", text: "Start writing here..." }]],
 ["announcement", "Announcement", [{ type: "heading", level: "1", text: "Something new is ready" }, { type: "paragraph", text: "We just shipped a new update." }, { type: "button", label: "Read more", href: "{{cta_url}}" }, { type: "divider" }, { type: "footer", label: "Unsubscribe", href: "{{unsubscribe_url}}" }]],
 ["product-update", "Product Update", [{ type: "heading", level: "1", text: "Monthly update" }, { type: "paragraph", text: "Highlights and what is coming next." }, { type: "spacer", height: 16 }, { type: "button", label: "Release notes", href: "{{cta_url}}" }, { type: "divider" }, { type: "footer", label: "Unsubscribe", href: "{{unsubscribe_url}}" }]],
].map(([id, label, b]) => ({ id, label, source: emitZen(b) }));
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

if (typeof HTMLElement !== "undefined" && typeof customElements !== "undefined") {
 const parseList = (r, fb) => { const o = r ? r.split(",").map((s) => s.trim()).filter(Boolean) : []; return o.length ? o : fb; };
 const parseWidths = (r) => { const o = parseList(r, []).map((v) => parseInt(v, 10)).filter((n) => n >= 240 && n <= 1440); return o.length ? o : DEFAULTS.widths; };
 const parseClip = (v) => { const n = v === null ? NaN : parseInt(v, 10); return Number.isNaN(n) ? DEFAULTS.clipLimit : Math.max(0, n); };
 const el = (tag, cls, attrs) => {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (attrs) for (const [k, v] of Object.entries(attrs)) if (v != null) n.setAttribute(k, String(v));
  return n;
 };
 const btn = (cls, text, fn, attrs) => { const b = el("button", cls, { type: "button", ...attrs }); b.textContent = text; b.addEventListener("click", fn); return b; };

 class ZenithEditorElement extends HTMLElement {
  static get observedAttributes() { return ["theme", "variables", "required-variables", "preview-endpoint", "gmail-clip-limit", "preview-widths"]; }
  constructor() {
   super();
   this._init = false; this._tab = "visual"; this._width = DEFAULTS.widths[0]; this._inboxTheme = "light";
   this._source = ""; this._meta = {}; this._blocks = []; this._syntaxError = null; this._previewError = null; this._dirty = false;
   this._lastHtml = ""; this._lastHtmlBytes = 0; this._timer = null; this._abort = null; this._seq = 0;
   this._lastFocused = null; this._dragIdx = -1; this._history = new HistoryStack(100, 400);
   this._slash = null; this._slashCleanup = null; this._varMenu = null; this._varCleanup = null; this._onKey = null; this._onSample = null;
  }
  _applyTheme(t) { this._cfg.theme = t || "auto"; t === "dark" || t === "light" ? this.setAttribute("data-theme", t) : this.removeAttribute("data-theme"); }
  connectedCallback() {
   if (this._init) return; this._init = true;
   const a = (k) => this.getAttribute(k) || "", q = (k) => (a(k) ? document.querySelector(a(k)) : null);
   this._cfg = { mode: a("mode") || DEFAULTS.mode, tabs: parseList(a("tabs"), DEFAULTS.tabs).filter((t) => TAB_LABELS[t]), widths: parseWidths(a("preview-widths")), variables: parseList(a("variables"), []), requiredVariables: parseList(a("required-variables"), []), endpoint: a("preview-endpoint"), clipLimit: parseClip(this.getAttribute("gmail-clip-limit")), theme: "auto" };
   if (!this._cfg.tabs.length) this._cfg.tabs = DEFAULTS.tabs;
   this._tab = this._cfg.tabs[0]; this._width = this._cfg.widths[0]; this._applyTheme(a("theme"));
   this._hostTa = q("target-textarea"); this._hostSample = q("sample-email-input");
   this._hostIframe = q("preview-iframe"); this._hostText = q("preview-text-el"); this._hostBadge = q("clip-badge-el");
   if (this._hostIframe) this._hostIframe.setAttribute("sandbox", "");
   if (this._hostSample) { this._onSample = () => this._schedulePreview(); this._hostSample.addEventListener("input", this._onSample); }
   this._buildDom();
   this._source = this._hostTa && this._hostTa.value.trim() ? this._hostTa.value : getPresets()[0].source;
   this._syncTa(); this._code.value = this._source; this._parse(); this._renderBlocks(); this._bindKeys(); this._lint();
   if (this._cfg.endpoint) this._schedulePreview(50);
  }
  attributeChangedCallback(name, oldVal, newVal) {
   if (!this._init || oldVal === newVal) return;
   const v = newVal || "";
   if (name === "theme") this._applyTheme(v);
   else if (name === "variables") { this._cfg.variables = parseList(v, []); this._renderVars(); }
   else if (name === "required-variables") { this._cfg.requiredVariables = parseList(v, []); this._lint(); }
   else if (name === "preview-endpoint") { this._cfg.endpoint = v; if (v) this._schedulePreview(50); }
   else if (name === "gmail-clip-limit") { this._cfg.clipLimit = parseClip(newVal); this._lint(); }
   else if (name === "preview-widths") { this._cfg.widths = parseWidths(v); this._renderWidths(); }
  }
  disconnectedCallback() {
   clearTimeout(this._timer); this._timer = null;
   if (this._abort) { this._abort.abort(); this._abort = null; }
   if (this._onKey) { this.removeEventListener("keydown", this._onKey); this._onKey = null; }
   if (this._hostSample && this._onSample) { this._hostSample.removeEventListener("input", this._onSample); this._onSample = null; }
   this._lastFocused = null; this._closeSlash(); this._closeVarMenu(); this._init = false;
  }
  _renderVars() {
   const r = this._varsRow, vs = this._cfg.variables; if (!r) return;
   r.textContent = ""; r.hidden = !vs.length; if (!vs.length) return;
   const vl = el("span", "ze-vars-label"); vl.textContent = "Variables:"; r.appendChild(vl);
   for (const v of vs) r.appendChild(btn("ze-var-pill", `{{${v}}}`, () => this._insertVar(`{{${v}}}`)));
  }
  _renderWidths() {
   const r = this._widthsRow, ws = this._cfg.widths; if (!r) return;
   r.textContent = ""; this._wBtns = {}; if (!ws.includes(this._width)) this._width = ws[0];
   for (const w of ws) r.appendChild(this._wBtns[w] = btn("ze-width-btn", w >= 560 ? `${w}px Desktop` : w <= 420 ? `${w}px Mobile` : `${w}px`, () => this._setWidth(w), { "aria-pressed": String(w === this._width) }));
   r.appendChild(this._themeBtn); if (this._iframe) this._setWidth(this._width);
  }
  _renderErrors() {
   const b = this._errBanner; if (!b) return;
   const m = [];
   if (this._syntaxError) m.push(`KDL syntax error: ${this._syntaxError} — fix in Code tab before editing visually.`);
   if (this._previewError) m.push(this._previewError);
   b.textContent = m.join(" | "); b.hidden = !m.length;
  }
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
   this._widthsRow = el("div", "ze-widths");
   this._themeBtn = btn("ze-width-btn", "Light", () => {
    this._inboxTheme = this._inboxTheme === "light" ? "dark" : "light";
    this._themeBtn.textContent = this._inboxTheme === "light" ? "Light" : "Dark";
    this._renderPreview(this._lastHtml);
   });
   this._renderWidths(); bar.append(tabs, act, this._widthsRow); this.appendChild(bar);
   this._varsRow = el("div", "ze-vars", { hidden: "" }); this.appendChild(this._varsRow); this._renderVars();
   this._errBanner = el("div", "ze-syntax-banner", { role: "alert", hidden: "" }); this.appendChild(this._errBanner);
   const body = el("div", "ze-body"); this._panels = {};
   const vis = el("div", "ze-panel"); this._list = el("div", "ze-block-list");
   const addRow = el("div", "ze-add-row"); this._addBtn = btn("ze-btn-add", "+ Add block", () => this._openSlash(this._addBtn, null));
   addRow.appendChild(this._addBtn); vis.append(this._list, addRow); this._panels.visual = vis; body.appendChild(vis);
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
   if (!r.ok) { this._syntaxError = r.error; }
   else { this._syntaxError = null; this._blocks = r.blocks; this._meta = { prefix: r.prefix, suffix: r.suffix, accent: r.accent, noCard: r.noCard, empty: r.empty }; }
   const ro = Boolean(this._syntaxError);
   if (this._list) this._list.toggleAttribute("inert", ro);
   if (this._addBtn) this._addBtn.disabled = ro;
   this._renderErrors();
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
       if (blk.type === "paragraph" && f.key === "text") {
        if (inp.value.startsWith("/")) { this._openSlash(inp, idx, inp.value.slice(1).trim().toLowerCase()); return; }
        else if (this._slash) this._closeSlash();
       }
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
  _openSlash(anchor, replaceIdx, query = "") {
   this._closeSlash();
   const q = String(query || "").toLowerCase();
   const defs = q ? getBlocks().filter((d) => d.label.toLowerCase().includes(q) || (d.keywords || []).some((k) => k.toLowerCase().includes(q))) : getBlocks();
   const items = defs.map((d) => btn("ze-popover-item", d.label, () => {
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
  _fire(name, detail, cancelable = false) { this.dispatchEvent(new CustomEvent(name, { bubbles: true, cancelable, detail })); }
  _bindKeys() {
   if (this._onKey) this.removeEventListener("keydown", this._onKey);
   this._onKey = (ev) => {
    if (ev.isComposing || !(ev.ctrlKey || ev.metaKey)) return;
    const k = ev.key.toLowerCase(), ed = this._tab === "visual" || ev.target === this._code;
    if (k === "s") { ev.preventDefault(); this._fire("zenith-save", { source: this._source, blocks: this._blocks }, true); }
    else if (ed && k === "z" && !ev.shiftKey) { ev.preventDefault(); this._undo(); }
    else if (ed && ((k === "z" && ev.shiftKey) || k === "y")) { ev.preventDefault(); this._redo(); }
   };
   this.addEventListener("keydown", this._onKey);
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
  _showPanel() { for (const [k, p] of Object.entries(this._panels)) p.hidden = k !== this._tab; }
  _setWidth(px) { this._width = px; for (const [k, b] of Object.entries(this._wBtns)) b.setAttribute("aria-pressed", String(Number(k) === px)); this._iframe.style.width = `${px}px`; if (this._hostIframe) this._hostIframe.style.width = `${px}px`; }
  _syncTa() { if (this._hostTa && this._hostTa.value !== this._source) this._hostTa.value = this._source; }
  _emit() { this._fire("zenith-change", { source: this._source, blocks: this._blocks, dirty: this._dirty }); }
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
   const doc = html || "", css = "<style>:root{color-scheme:dark}body{filter:invert(0.92) hue-rotate(180deg);background:#111827}img{filter:invert(1) hue-rotate(180deg)}</style>";
   let srcdoc = doc;
   if (this._inboxTheme === "dark") {
    if (/<head[^>]*>/i.test(doc)) srcdoc = doc.replace(/<head[^>]*>/i, (m) => m + css);
    else if (/<!doctype[^>]*>/i.test(doc)) srcdoc = doc.replace(/<!doctype[^>]*>/i, (m) => m + css);
    else srcdoc = css + doc;
   }
   if (this._pWrap) this._pWrap.classList.toggle("ze-preview-dark", this._inboxTheme === "dark");
   this._iframe.setAttribute("srcdoc", srcdoc); if (this._hostIframe) this._hostIframe.setAttribute("srcdoc", srcdoc);
  }
  _schedulePreview(delay) { if (!this._cfg.endpoint || this._syntaxError) return; clearTimeout(this._timer); this._timer = setTimeout(() => this._fetchPreview(), delay ?? DEFAULTS.debounceMs); }
  async _fetchPreview() {
   if (this._syntaxError) return;
   const seq = ++this._seq; if (this._abort) this._abort.abort(); this._abort = new AbortController();
   const headers = { "content-type": "application/json", accept: "application/json" };
   const csrf = document.querySelector('meta[name="csrf-token"]'); if (csrf && csrf.content) headers["X-CSRF-Token"] = csrf.content;
   const showErr = (msg) => { this._previewError = msg; this._renderErrors(); this._fire("zenith-preview", { ok: false, error: msg }); };
   try {
    const res = await fetch(this._cfg.endpoint, { method: "POST", credentials: "same-origin", headers, body: JSON.stringify({ zenith_source: this._source, sample_email: this._hostSample ? this._hostSample.value : "" }), signal: this._abort.signal });
    if (seq !== this._seq) return;
    if (!res.ok) return showErr(`Preview failed (HTTP ${res.status})`);
    const data = await res.json(); if (seq !== this._seq) return;
    if (data && data.ok) {
     this._lastHtml = data.html || "";
     this._lastHtmlBytes = Number(data.html_bytes) || (typeof TextEncoder !== "undefined" ? new TextEncoder().encode(this._lastHtml).length : this._lastHtml.length);
     this._renderPreview(this._lastHtml); this._textEl.textContent = data.text || ""; if (this._hostText) this._hostText.textContent = data.text || "";
     this._previewError = null; this._renderErrors(); this._lint();
     this._fire("zenith-preview", { ok: true, htmlBytes: this._lastHtmlBytes, warnings: data.warnings || [] });
    } else { this._lint(); showErr(`Preview error: ${(data && data.error) || "invalid response"}`); }
   } catch (err) {
    if (seq !== this._seq || (err && err.name === "AbortError")) return;
    showErr(`Preview request failed: ${(err && err.message) || String(err)}`);
   }
  }
 }
 if (!customElements.get("zenith-editor")) customElements.define("zenith-editor", ZenithEditorElement);
}
