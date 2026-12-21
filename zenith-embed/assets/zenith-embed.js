// zenith-embed.js - Lightweight configurable <zenith-editor> Web Component.
// Zero deps, zero eval/Function, zero innerHTML with untrusted data.

const DEFAULTS = { mode: "email", tabs: ["visual", "code", "preview", "text"], widths: [600, 375], clipLimit: 102400, debounceMs: 350 };
const TAB_LABELS = { visual: "Visual", code: "Code", preview: "Preview", text: "Text" };
const DEFAULT_MODEL = {
  heading: "Welcome to {{project_name}}",
  body: "You have been invited to collaborate. Use the button below to accept your invitation.",
  ctaLabel: "Accept Invite",
  ctaUrl: "{{invite_url}}",
  accent: "#2563eb",
  footerLabel: "Unsubscribe",
  footerUrl: "{{unsubscribe_url}}",
};

const escapeKdl = (v) => String(v ?? "").replaceAll("\\", "\\\\").replaceAll('"', '\\"').replaceAll("\r", "").replaceAll("\n", "\\n");
const unescapeKdl = (v) => String(v ?? "").replaceAll("\\n", "\n").replaceAll('\\"', '"').replaceAll("\\\\", "\\");

function normalizeHex(color) {
  const s = String(color ?? "").trim();
  if (/^#[0-9a-fA-F]{6}$/.test(s)) return s.toLowerCase();
  if (/^#[0-9a-fA-F]{3}$/.test(s)) return ("#" + s[1] + s[1] + s[2] + s[2] + s[3] + s[3]).toLowerCase();
  return DEFAULT_MODEL.accent;
}

function generateZenSource(model, mode) {
  const accent = normalizeHex(model.accent);
  const docTitle = escapeKdl(model.heading || "Untitled");
  const pageH = mode === "card" ? 420 : mode === "document" ? 900 : 640;
  return `zenith version=1 {
  project id="proj.${mode}" name="${docTitle}"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#f8fafc"
    token id="color.surface" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#0f172a"
    token id="color.muted" type="color" value="#64748b"
    token id="color.accent" type="color" value="${accent}"
    token id="color.accent_fg" type="color" value="#ffffff"
    token id="type.h1" type="dimension" value=(px)24
    token id="type.body" type="dimension" value=(px)15
    token id="type.small" type="dimension" value=(px)12
    token id="weight.bold" type="fontWeight" value=700
    token id="space.pad" type="dimension" value=(px)24
    token id="space.gap" type="dimension" value=(px)16
    token id="radius.card" type="dimension" value=(px)8
  }
  styles {}
  document id="doc.${mode}" title="${docTitle}" {
    page id="page.1" w=(px)600 h=(px)${pageH} background=(token)"color.bg" {
      frame id="card" layout="column" padding=(token)"space.pad" gap=(token)"space.gap" fill=(token)"color.surface" radius=(token)"radius.card" {
        text id="heading" font-size=(token)"type.h1" font-weight=(token)"weight.bold" fill=(token)"color.ink" {
          span "${escapeKdl(model.heading)}"
        }
        text id="body" font-size=(token)"type.body" fill=(token)"color.ink" {
          span "${escapeKdl(model.body)}"
        }
        frame id="cta" role="cta" w=(px)200 h=(px)44 fill=(token)"color.accent" radius=(token)"radius.card" {
          text id="cta.label" font-size=(token)"type.body" font-weight=(token)"weight.bold" fill=(token)"color.accent_fg" {
            span "${escapeKdl(model.ctaLabel)}" link="${escapeKdl(model.ctaUrl)}"
          }
        }
        text id="footer" font-size=(token)"type.small" fill=(token)"color.muted" {
          span "${escapeKdl(model.footerLabel)}" link="${escapeKdl(model.footerUrl)}"
        }
      }
    }
  }
}
`;
}

function extractModelFromZen(source) {
  if (!source || !source.trim()) return { ...DEFAULT_MODEL };
  const model = { ...DEFAULT_MODEL };
  const str = String(source);
  const grab = (re) => { const m = str.match(re); return m ? unescapeKdl(m[1]) : null; };
  const accent = grab(/token\s+id="color\.accent"[^>]*value="([^"]*)"/);
  if (accent) model.accent = normalizeHex(accent);
  const heading = grab(/text\s+id="heading"[\s\S]*?span\s+"((?:\\.|[^"\\])*)"/);
  if (heading !== null) model.heading = heading;
  const body = grab(/text\s+id="body"[\s\S]*?span\s+"((?:\\.|[^"\\])*)"/);
  if (body !== null) model.body = body;
  const cta = str.match(/text\s+id="cta\.label"[\s\S]*?span\s+"((?:\\.|[^"\\])*)"(?:\s+link="((?:\\.|[^"\\])*)")?/);
  if (cta) { model.ctaLabel = unescapeKdl(cta[1]); if (cta[2] !== undefined) model.ctaUrl = unescapeKdl(cta[2]); }
  const footer = str.match(/text\s+id="footer"[\s\S]*?span\s+"((?:\\.|[^"\\])*)"(?:\s+link="((?:\\.|[^"\\])*)")?/);
  if (footer) { model.footerLabel = unescapeKdl(footer[1]); if (footer[2] !== undefined) model.footerUrl = unescapeKdl(footer[2]); }
  return model;
}

const widthLabel = (px) => (px >= 560 ? `${px}px Desktop` : px <= 420 ? `${px}px Mobile` : `${px}px`);
const parseList = (raw, fb) => { const out = raw ? raw.split(",").map((s) => s.trim()).filter(Boolean) : []; return out.length ? out : fb; };
const parseWidths = (raw) => {
  const out = parseList(raw, []).map((s) => Number.parseInt(s, 10)).filter((n) => Number.isFinite(n) && n >= 200 && n <= 2000);
  return out.length ? out : DEFAULTS.widths;
};

function el(tag, className, attrs) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (attrs) for (const [k, v] of Object.entries(attrs)) if (v !== null && v !== undefined) node.setAttribute(k, String(v));
  return node;
}

class ZenithEditorElement extends HTMLElement {
  constructor() {
    super();
    this._built = false;
    this._syncing = false;
    this._activeTab = "visual";
    this._activeWidth = DEFAULTS.widths[0];
    this._lastFocusEl = null;
    this._previewTimer = null;
    this._abortCtrl = null;
    this._model = { ...DEFAULT_MODEL };
    this._fields = {};
    this._panels = {};
    this._tabBtns = {};
    this._widthBtns = {};
  }

  connectedCallback() {
    if (this._built) return;
    this._built = true;
    this._readConfig();
    this._buildDom();
    this._bindHostElements();
    this._loadInitialSource();
    this._selectTab(this._tabs.includes("visual") ? "visual" : this._tabs[0]);
    this._applyWidth(this._widths[0]);
    if (this._previewEndpoint) this._schedulePreview(50);
  }

  disconnectedCallback() {
    clearTimeout(this._previewTimer);
    this._previewTimer = null;
    if (this._abortCtrl) { this._abortCtrl.abort(); this._abortCtrl = null; }
  }

  _readConfig() {
    const mode = (this.getAttribute("mode") || DEFAULTS.mode).toLowerCase();
    this._mode = ["email", "document", "card"].includes(mode) ? mode : "email";
    this._tabs = parseList(this.getAttribute("tabs"), DEFAULTS.tabs).filter((t) => Object.prototype.hasOwnProperty.call(TAB_LABELS, t));
    if (!this._tabs.length) this._tabs = [...DEFAULTS.tabs];
    this._widths = parseWidths(this.getAttribute("preview-widths"));
    this._variables = parseList(this.getAttribute("variables"), []);
    this._previewEndpoint = this.getAttribute("preview-endpoint") || "";
    const clip = Number.parseInt(this.getAttribute("gmail-clip-limit") || "", 10);
    this._clipLimit = Number.isFinite(clip) && clip > 0 ? clip : DEFAULTS.clipLimit;
  }

  _queryHost(attr) {
    const sel = this.getAttribute(attr);
    if (!sel) return null;
    try { return document.querySelector(sel); } catch { return null; }
  }

  _buildDom() {
    this.textContent = "";
    const toolbar = el("div", "ze-toolbar");
    const tabGroup = el("div", "ze-tabs", { role: "tablist" });
    for (const tab of this._tabs) {
      const btn = el("button", "ze-tab", { type: "button", role: "tab", "aria-selected": "false" });
      btn.textContent = TAB_LABELS[tab];
      btn.addEventListener("click", () => this._selectTab(tab));
      this._tabBtns[tab] = btn;
      tabGroup.appendChild(btn);
    }
    const widthGroup = el("div", "ze-widths");
    for (const w of this._widths) {
      const btn = el("button", "ze-width-btn", { type: "button", "aria-pressed": "false" });
      btn.textContent = widthLabel(w);
      btn.addEventListener("click", () => this._applyWidth(w));
      this._widthBtns[w] = btn;
      widthGroup.appendChild(btn);
    }
    toolbar.append(tabGroup, widthGroup);
    this.appendChild(toolbar);

    if (this._variables.length) {
      const bar = el("div", "ze-vars");
      const lbl = el("span", "ze-vars-label");
      lbl.textContent = "Variables";
      bar.appendChild(lbl);
      for (const name of this._variables) {
        const pill = el("button", "ze-var-pill", { type: "button" });
        pill.textContent = `{{${name}}}`;
        pill.addEventListener("click", () => this._insertVariable(name));
        bar.appendChild(pill);
      }
      this.appendChild(bar);
    }

    const body = el("div", "ze-body");
    body.append(this._buildVisualPanel(), this._buildCodePanel(), this._buildPreviewPanel(), this._buildTextPanel());
    this.appendChild(body);

    const status = el("div", "ze-status");
    this._diagEl = el("div", "ze-diagnostics");
    this._clipEl = el("span", "ze-clip-badge");
    this._clipEl.textContent = `0 / ${this._clipLimit} B`;
    status.append(this._diagEl, this._clipEl);
    this.appendChild(status);
  }

  _buildVisualPanel() {
    const panel = el("div", "ze-panel", { role: "tabpanel" });
    const form = el("div", "ze-form");
    const addField = (key, label, tag, full = false) => {
      const wrap = el("label", full ? "ze-field ze-field--full" : "ze-field");
      const lbl = el("span", "ze-label");
      lbl.textContent = label;
      const input = el(tag, tag === "textarea" ? "ze-textarea" : "ze-input", { type: tag === "input" ? "text" : null });
      input.addEventListener("focus", () => { this._lastFocusEl = input; });
      input.addEventListener("input", () => this._onVisualInput(key, input.value));
      this._fields[key] = input;
      wrap.append(lbl, input);
      form.appendChild(wrap);
    };
    addField("heading", "Heading", "input", true);
    addField("body", "Body", "textarea", true);
    addField("ctaLabel", "CTA Label", "input");
    addField("ctaUrl", "CTA URL", "input");

    const colorWrap = el("label", "ze-field ze-field--full");
    const colorLbl = el("span", "ze-label");
    colorLbl.textContent = "Accent Color";
    const colorRow = el("div", "ze-color-row");
    const picker = el("input", "ze-color-picker", { type: "color" });
    const hex = el("input", "ze-input", { type: "text", maxlength: "7" });
    picker.addEventListener("input", () => { hex.value = picker.value; this._onVisualInput("accent", picker.value); });
    hex.addEventListener("focus", () => { this._lastFocusEl = hex; });
    hex.addEventListener("input", () => { const n = normalizeHex(hex.value); picker.value = n; this._onVisualInput("accent", n); });
    this._fields.accent = hex;
    this._colorPicker = picker;
    colorRow.append(picker, hex);
    colorWrap.append(colorLbl, colorRow);
    form.appendChild(colorWrap);

    addField("footerLabel", "Footer Label", "input");
    addField("footerUrl", "Footer URL", "input");
    panel.appendChild(form);
    this._panels.visual = panel;
    return panel;
  }

  _buildCodePanel() {
    const panel = el("div", "ze-panel", { role: "tabpanel" });
    const area = el("textarea", "ze-code", { spellcheck: "false", "aria-label": "Zenith source" });
    area.addEventListener("focus", () => { this._lastFocusEl = area; });
    area.addEventListener("input", () => {
      if (this._syncing) return;
      this._syncToHost(area.value);
      this._schedulePreview();
    });
    this._codeEl = area;
    panel.appendChild(area);
    this._panels.code = panel;
    return panel;
  }

  _buildPreviewPanel() {
    const panel = el("div", "ze-panel", { role: "tabpanel" });
    const wrap = el("div", "ze-preview-wrap");
    const frame = el("iframe", "ze-preview-iframe", { sandbox: "", title: "Zenith Preview" });
    wrap.appendChild(frame);
    panel.appendChild(wrap);
    this._ownIframe = frame;
    this._panels.preview = panel;
    return panel;
  }

  _buildTextPanel() {
    const panel = el("div", "ze-panel", { role: "tabpanel" });
    const pre = el("pre", "ze-text-preview");
    panel.appendChild(pre);
    this._ownTextEl = pre;
    this._panels.text = panel;
    return panel;
  }

  _bindHostElements() {
    this._targetTextarea = this._queryHost("target-textarea");
    this._sampleEmailInput = this._queryHost("sample-email-input");
    this._hostIframe = this._queryHost("preview-iframe");
    this._hostTextEl = this._queryHost("preview-text-el");
    this._hostClipBadge = this._queryHost("clip-badge-el");
    if (this._targetTextarea) {
      this._targetTextarea.addEventListener("input", () => {
        if (this._syncing) return;
        this._codeEl.value = this._targetTextarea.value;
        if (this._activeTab === "visual") {
          this._model = extractModelFromZen(this._targetTextarea.value);
          this._applyModelToFields();
        }
        this._schedulePreview();
      });
    }
    if (this._sampleEmailInput) {
      this._sampleEmailInput.addEventListener("input", () => this._schedulePreview());
    }
  }

  _loadInitialSource() {
    const existing = this._targetTextarea ? this._targetTextarea.value : "";
    if (existing && existing.trim()) {
      this._codeEl.value = existing;
      this._model = extractModelFromZen(existing);
    } else {
      this._model = { ...DEFAULT_MODEL };
      const generated = generateZenSource(this._model, this._mode);
      this._codeEl.value = generated;
      this._syncToHost(generated);
    }
    this._applyModelToFields();
  }

  _applyModelToFields() {
    for (const [k, input] of Object.entries(this._fields)) {
      if (input && input.value !== this._model[k]) input.value = this._model[k] ?? "";
    }
    if (this._colorPicker) this._colorPicker.value = normalizeHex(this._model.accent);
  }

  _onVisualInput(key, value) {
    this._model[key] = value;
    const generated = generateZenSource(this._model, this._mode);
    this._codeEl.value = generated;
    this._syncToHost(generated);
    this._schedulePreview();
  }

  _syncToHost(source) {
    if (!this._targetTextarea) return;
    this._syncing = true;
    try {
      this._targetTextarea.value = source;
      this._targetTextarea.dispatchEvent(new Event("input", { bubbles: true }));
    } finally {
      this._syncing = false;
    }
  }

  _selectTab(tab) {
    if (tab === "visual" && this._activeTab === "code") {
      this._model = extractModelFromZen(this._codeEl.value);
      this._applyModelToFields();
    }
    this._activeTab = tab;
    for (const [name, btn] of Object.entries(this._tabBtns)) btn.setAttribute("aria-selected", name === tab ? "true" : "false");
    for (const [name, panel] of Object.entries(this._panels)) panel.hidden = name !== tab;
    if (tab === "code") this._lastFocusEl = this._codeEl;
  }

  _applyWidth(px) {
    this._activeWidth = px;
    for (const [w, btn] of Object.entries(this._widthBtns)) btn.setAttribute("aria-pressed", Number(w) === px ? "true" : "false");
    for (const frame of [this._hostIframe, this._ownIframe]) {
      if (frame) { frame.style.maxWidth = `${px}px`; frame.style.margin = "0 auto"; }
    }
  }

  _insertVariable(name) {
    const token = `{{${name}}}`;
    const target = this._lastFocusEl && this.contains(this._lastFocusEl) ? this._lastFocusEl : this._activeTab === "code" ? this._codeEl : this._fields.body;
    if (!target || typeof target.value !== "string") return;
    const start = typeof target.selectionStart === "number" ? target.selectionStart : target.value.length;
    const end = typeof target.selectionEnd === "number" ? target.selectionEnd : start;
    target.value = target.value.slice(0, start) + token + target.value.slice(end);
    target.focus();
    const caret = start + token.length;
    if (typeof target.setSelectionRange === "function") target.setSelectionRange(caret, caret);
    target.dispatchEvent(new Event("input", { bubbles: true }));
  }

  _schedulePreview(delay = DEFAULTS.debounceMs) {
    if (!this._previewEndpoint) return;
    clearTimeout(this._previewTimer);
    this._previewTimer = setTimeout(() => { this._previewTimer = null; this._fetchPreview(); }, delay);
  }

  async _fetchPreview() {
    if (this._abortCtrl) this._abortCtrl.abort();
    const ctrl = new AbortController();
    this._abortCtrl = ctrl;
    const body = new URLSearchParams();
    body.set("zenith_source", this._codeEl.value);
    if (this._sampleEmailInput) body.set("sample_email", this._sampleEmailInput.value);
    try {
      const res = await fetch(this._previewEndpoint, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/x-www-form-urlencoded;charset=UTF-8" },
        credentials: "same-origin",
        body: body.toString(),
        signal: ctrl.signal,
      });
      if (!res.ok) { this._renderDiagnostics([{ severity: "error", message: `Preview failed (HTTP ${res.status})` }]); return; }
      this._applyPreviewResponse(await res.json());
    } catch (err) {
      if (err && err.name === "AbortError") return;
      this._renderDiagnostics([{ severity: "error", message: "Preview request failed" }]);
    }
  }

  _applyPreviewResponse(data) {
    const html = typeof data.html === "string" ? data.html : "";
    const text = typeof data.text === "string" ? data.text : "";
    const bytes = typeof data.html_bytes === "number"
      ? data.html_bytes
      : typeof data.bytes === "number"
        ? data.bytes
        : new TextEncoder().encode(html).length;
    for (const iframe of [this._hostIframe, this._ownIframe]) {
      if (!iframe) continue;
      iframe.setAttribute("sandbox", "");
      iframe.srcdoc = html;
      iframe.style.maxWidth = `${this._activeWidth}px`;
      iframe.style.margin = "0 auto";
    }
    for (const pre of [this._hostTextEl, this._ownTextEl]) if (pre) pre.textContent = text;
    this._updateClipBadge(bytes);
    const diags = Array.isArray(data.diagnostics) ? [...data.diagnostics] : [];
    if (typeof data.error === "string" && data.error.trim()) {
      diags.unshift({ severity: "error", message: data.error });
    }
    this._renderDiagnostics(diags);
  }

  _updateClipBadge(bytes) {
    const ratio = bytes / this._clipLimit;
    const label = `${bytes.toLocaleString()} / ${this._clipLimit.toLocaleString()} B`;
    const cls = ratio >= 1 ? "ze-clip-badge ze-clip-badge--over" : ratio >= 0.85 ? "ze-clip-badge ze-clip-badge--warn" : "ze-clip-badge";
    if (this._clipEl) { this._clipEl.textContent = label; this._clipEl.className = cls; }
    if (this._hostClipBadge) this._hostClipBadge.textContent = label;
  }

  _renderDiagnostics(diags) {
    this._diagEl.textContent = "";
    if (!diags || !diags.length) {
      const ok = el("span", "ze-diag-ok");
      ok.textContent = "No diagnostics";
      this._diagEl.appendChild(ok);
      return;
    }
    for (const d of diags) {
      const sev = typeof d === "string" ? "warn" : String(d.severity || "warn").toLowerCase();
      const msg = typeof d === "string" ? d : String(d.message || d.code || "");
      const row = el("span", sev === "error" ? "ze-diag-error" : "ze-diag-warn");
      row.textContent = msg;
      this._diagEl.appendChild(row);
    }
  }
}

if (!customElements.get("zenith-editor")) customElements.define("zenith-editor", ZenithEditorElement);
export { ZenithEditorElement, generateZenSource, extractModelFromZen };
