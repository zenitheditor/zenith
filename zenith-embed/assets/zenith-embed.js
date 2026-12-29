/* zenith-embed module 01: i18n, registries, protocol clients, WASM loader, helpers.
 * No dynamic code evaluation, no raw HTML sinks, no external URLs, no .zen grammar.
 */
(() => {
  "use strict";

  const DEFAULT_I18N = Object.freeze({
    tabVisual: "Visual",
    tabCode: "Code",
    tabPreview: "Preview",
    tabText: "Text",
    undo: "Undo",
    redo: "Redo",
    save: "Save",
    addBlock: "Add block",
    presets: "Preset",
    moveUp: "Move up",
    moveDown: "Move down",
    deleteBlock: "Delete",
    assignId: "Assign id",
    lockedBadge: "Locked",
    readonlyBanner: "Read-only mode — editing is disabled.",
    contentOnlyBanner: "Content-only mode — text, links, data bindings, and images only.",
    reformatPrompt: "This edit requires reformatting the document (comments/spacing may change). Apply anyway?",
    reformatRefused: "Content-only mode refuses edits that would reformat the document.",
    applyReformat: "Apply with reformat",
    cancel: "Cancel",
    jumpToLine: "Jump to line",
    brandTokensTitle: "Brand tokens (locked)",
    textLabel: "Text",
    dataRefLabel: "Data field (data-ref)",
    linkRefLabel: "Link field (link-ref)",
    linkLabel: "Link URL (fallback)",
    imageAssetLabel: "Image asset id",
    imageAltLabel: "Image alt text",
    repeatBadge: "Repeats",
    previewBtn: "Refresh preview",
    previewLight: "Light",
    previewDark: "Dark",
    sampleDataLabel: "Sample data (JSON)",
    noEngine: "No Zenith engine attached (call setEngine or load zenith-core-wasm).",
    variablePicker: "Insert field binding",
    apply: "Apply",
    clear: "Clear",
    clipOk: "Size OK",
    clipWarn: "Approaching Gmail clip limit",
    clipOver: "Exceeds Gmail clip limit",
    parseErrorBanner: "Source has errors — Visual tab shows the last valid outline until fixed.",
    formatShowAs: "Show as",
    formatPlain: "Plain text",
    formatMoney: "Money",
    formatNumber: "Number",
    formatPercent: "Percent",
    formatDate: "Date",
    formatTime: "Time",
    formatNumbers: "Digits",
    formatAuto: "Language default",
    formatLatn: "Western (0-9)",
    formatNative: "Local digits",
    formatCurrency: "Currency",
    formatSymbol: "Symbol",
    formatCode: "Code",
  });

  const blockRegistry = new Map();
  const presetRegistry = new Map();

  function warn(...args) {
    if (typeof console !== "undefined" && typeof console.warn === "function") {
      console.warn(...args);
    }
  }

  function registerBlock(def) {
    if (!def || typeof def.type !== "string" || !def.type || typeof def.label !== "string" || !Array.isArray(def.fields)) {
      warn("ZenithEmbed.registerBlock: invalid", def);
      return false;
    }
    blockRegistry.set(def.type, Object.freeze({ ...def }));
    return true;
  }

  function registerPreset(preset) {
    if (!preset || typeof preset.id !== "string" || !preset.id || typeof preset.label !== "string" || typeof preset.source !== "string") {
      warn("ZenithEmbed.registerPreset: invalid", preset);
      return false;
    }
    presetRegistry.set(preset.id, Object.freeze({ ...preset }));
    return true;
  }

  function getBlocks() { return Array.from(blockRegistry.values()); }
  function getPresets() { return Array.from(presetRegistry.values()); }

  /**
   * Build a protocol client wrapping a host transport function.
   * Both client WASM and server endpoints speak the exact same JSON envelope:
   *   request:  { id, method: "ping"|"parse"|"validate"|"apply", params }
   *   response: { ok: true, id, result } | { ok: false, id, error: { code, message } }
   */
  function createEngineClient(transport) {
    if (typeof transport !== "function") {
      throw new TypeError("createEngineClient requires a transport function");
    }
    let nextId = 1;
    async function call(method, params) {
      const req = { id: nextId++, method, params: params || {} };
      try {
        const res = await transport(req);
        if (!res || typeof res !== "object") {
          return { ok: false, id: req.id, error: { code: "protocol.invalid_response", message: "empty response" } };
        }
        return res;
      } catch (err) {
        return {
          ok: false,
          id: req.id,
          error: { code: "protocol.transport_error", message: err && err.message ? err.message : String(err) },
        };
      }
    }
    return Object.freeze({
      ping: () => call("ping", {}),
      parse: (source) => call("parse", { source }),
      validate: (source) => call("validate", { source }),
      apply: (source, ops, opts = {}) =>
        call("apply", {
          source,
          ops,
          permission: opts.permission || "full",
          allow_reformat: Boolean(opts.allowReformat),
          locked_brand_tokens: Array.isArray(opts.lockedBrandTokens) ? opts.lockedBrandTokens : [],
        }),
    });
  }

  /** Build a `createEngineClient` calling a host HTTP JSON endpoint. */
  function createHttpEngine(endpoint, fetchImpl) {
    const f = fetchImpl || globalThis.fetch;
    return createEngineClient(async (req) => {
      const headers = { "content-type": "application/json" };
      const csrf = typeof document !== "undefined" ? document.querySelector('meta[name="csrf-token"]') : null;
      if (csrf && csrf.getAttribute("content")) {
        headers["x-csrf-token"] = csrf.getAttribute("content");
      }
      const resp = await f(endpoint, {
        method: "POST",
        credentials: "same-origin",
        headers,
        body: JSON.stringify(req),
      });
      return resp.json();
    });
  }

  /** Convert an ArrayBuffer to lowercase hex string. */
  function toHex(buf) {
    const view = new Uint8Array(buf);
    let out = "";
    for (let i = 0; i < view.length; i++) {
      out += view[i].toString(16).padStart(2, "0");
    }
    return out;
  }

  /**
   * Fetch, verify SHA-256 integrity, and compile `zenith-core-wasm.wasm` for
   * browser use. Hosts using strict CSP must allow `wasm-unsafe-eval` in
   * `script-src` (or use `createHttpEngine` against `zenith_embed::handle_engine_request`).
   *
   * `runWasi(module, reqJson)` executes one WASI preview1 stdin/stdout call.
   */
  async function loadWasmEngine(wasmUrl, opts = {}) {
    const f = opts.fetchImpl || globalThis.fetch;
    const cryptoImpl = opts.cryptoImpl || (globalThis.crypto && globalThis.crypto.subtle ? globalThis.crypto : null);
    const resp = await f(wasmUrl, { credentials: "same-origin" });
    if (!resp || !resp.ok) {
      throw new Error(`Failed to fetch WASM engine from ${wasmUrl}`);
    }
    const bytes = await resp.arrayBuffer();
    if (opts.expectedSha256) {
      if (!cryptoImpl || !cryptoImpl.subtle) {
        throw new Error("WebCrypto subtle.digest is required to verify expectedSha256");
      }
      const digest = toHex(await cryptoImpl.subtle.digest("SHA-256", bytes));
      const want = String(opts.expectedSha256).toLowerCase().trim();
      if (digest !== want) {
        throw new Error(`WASM SHA-256 mismatch: expected ${want}, got ${digest}`);
      }
    }
    const compiled = await WebAssembly.compile(bytes);
    if (typeof opts.runWasi !== "function") {
      throw new TypeError("loadWasmEngine requires opts.runWasi(compiledModule, requestJson)");
    }
    return createEngineClient(async (req) => {
      const replyText = await opts.runWasi(compiled, JSON.stringify(req));
      return JSON.parse(replyText);
    });
  }

  /** Compute 0-based offset of 1-based `line` inside `source` for jump-to-line. */
  function lineStartOffset(source, line) {
    const target = Math.max(1, line | 0);
    if (target === 1) return 0;
    let cur = 1;
    for (let i = 0; i < source.length; i++) {
      if (source.charCodeAt(i) === 10) {
        cur++;
        if (cur === target) return i + 1;
      }
    }
    return source.length;
  }

  /** Extract bindable field names from a JSON Schema object recursively. */
  function extractSchemaFields(schema, prefix = "") {
    if (!schema || typeof schema !== "object") return [];
    const props = schema.properties;
    if (!props || typeof props !== "object") return [];
    const out = [];
    for (const key of Object.keys(props).sort()) {
      const path = prefix ? `${prefix}.${key}` : key;
      const spec = props[key] || {};
      const type = Array.isArray(spec.type) ? spec.type.find((t) => t !== "null") || "string" : spec.type || "string";
      out.push({ path, type, required: Array.isArray(schema.required) && schema.required.includes(key) });
      if (type === "object" && spec.properties) {
        out.push(...extractSchemaFields(spec, path));
      }
    }
    return out;
  }

  /** Index diagnostics by `node_id` so the UI renders them on the affected block. */
  function indexDiagnosticsByNode(diagnostics) {
    const map = new Map();
    if (!Array.isArray(diagnostics)) return map;
    for (const d of diagnostics) {
      if (!d || !d.node_id) continue;
      const list = map.get(d.node_id) || [];
      list.push(d);
      map.set(d.node_id, list);
    }
    return map;
  }

  /** Normalize a preview response from either host preview fn or legacy endpoint. */
  function normalizePreviewResponse(raw) {
    if (!raw || typeof raw !== "object") {
      return { ok: false, html: "", text: "", html_bytes: 0, diagnostics: [], error: "invalid preview response" };
    }
    const html = typeof raw.html === "string" ? raw.html : "";
    const text = typeof raw.text === "string" ? raw.text : "";
    const diagnostics = Array.isArray(raw.diagnostics)
      ? raw.diagnostics
      : Array.isArray(raw.warnings)
        ? raw.warnings.map((w) => (typeof w === "string" ? { code: "preview.warning", severity: "warning", message: w, line: null, column: null, node_id: null } : w))
        : [];
    const htmlBytes = typeof raw.html_bytes === "number" ? raw.html_bytes : html.length;
    return {
      ok: raw.ok !== false && !raw.error,
      html,
      text,
      html_bytes: htmlBytes,
      diagnostics,
      error: raw.error || null,
    };
  }

  /** Strip HTML/control chars for plain-text paste into text fields. */
  function cleanPasteText(raw) {
    return String(raw || "").replace(/\r\n/g, "\n").replace(/\r/g, "\n").replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g, "");
  }
  /* zenith-embed module 02: serialized EditorState controller (DOM-free). */
  class EditorState {
    constructor(opts = {}) {
      this.source = typeof opts.source === "string" ? opts.source : "";
      this.engine = opts.engine || null;
      this.previewFn = opts.previewFn || null;
      this.permission = opts.permission || "full";
      this.schema = opts.schema || null;
      this.sampleSets = opts.sampleSets || {};
      this.sampleDataText = typeof opts.sampleDataText === "string" ? opts.sampleDataText : "";
      this.brandTokens = Array.isArray(opts.brandTokens) ? opts.brandTokens : [];
      this.lockedBrandTokens = Array.isArray(opts.lockedBrandTokens) ? opts.lockedBrandTokens : [];
      this.variables = Array.isArray(opts.variables) ? opts.variables : [];
      this.requiredVariables = Array.isArray(opts.requiredVariables) ? opts.requiredVariables : [];
      this.clipLimit = typeof opts.clipLimit === "number" ? opts.clipLimit : 102400;
      this.previewTheme = opts.previewTheme || "light";
      this.previewWidth = typeof opts.previewWidth === "number" ? opts.previewWidth : 600;
      this.i18n = { ...DEFAULT_I18N, ...(opts.i18n || {}) };

      this.blocks = [];
      this.tokens = [];
      this.engineDiagnostics = [];
      this.previewDiagnostics = [];
      this.blockErrors = new Map();
      this.pendingReformat = null;
      this.parseFailed = false;
      this.dirty = false;
      this.history = [this.source];
      this.historyIndex = 0;
      this.lastHistoryAt = 0;
      this.previewSeq = 0;
      this.lastPreview = null;
      this.onChange = opts.onChange || null;
      this._queue = Promise.resolve();
      this._codeCheckSeq = 0;
      this._codeCheckTimer = null;
      this._codeCheckDelayMs = typeof opts.codeCheckDelayMs === "number" ? opts.codeCheckDelayMs : 150;
    }

    /** Serialize load/apply/undo/redo so rapid edits never overwrite each other. */
    _enqueue(fn) {
      const next = this._queue.then(fn, fn);
      this._queue = next.catch(() => {});
      return next;
    }

    get diagnostics() {
      return this.engineDiagnostics.concat(this.previewDiagnostics);
    }

    load(source, opts = {}) {
      return this._enqueue(() => this._loadNow(source, opts));
    }

    async _loadNow(source, opts = {}) {
      this.source = source;
      if (opts.recordHistory) {
        this._pushHistory(source, Boolean(opts.coalesce));
      }
      if (!this.engine) {
        this.parseFailed = true;
        this.engineDiagnostics = [{ code: "engine.missing", severity: "error", message: this.i18n.noEngine, line: null, column: null, node_id: null }];
        this._emitChange();
        return { ok: false, error: { code: "engine.missing", message: this.i18n.noEngine } };
      }
      const res = await this.engine.parse(source);
      if (!res.ok) {
        this.parseFailed = true;
        this.engineDiagnostics = [{ code: res.error.code, severity: "error", message: res.error.message, line: null, column: null, node_id: null }];
        this._emitChange();
        return res;
      }
      this.parseFailed = false;
      this.blocks = res.result.blocks || [];
      this.tokens = res.result.tokens || [];
      this.engineDiagnostics = res.result.diagnostics || [];
      this.pendingReformat = null;
      this._emitChange();
      return res;
    }

    /** Wait for all queued ops and any pending debounced code check. */
    async waitIdle() {
      if (this._codeCheckTimer !== null) {
        clearTimeout(this._codeCheckTimer);
        this._codeCheckTimer = null;
        await this._checkCodeNow(this.source);
      }
      await this._queue;
    }

    _checkCodeNow(text) {
      const seq = ++this._codeCheckSeq;
      return this._enqueue(async () => {
        if (seq !== this._codeCheckSeq) return { ok: true, stale: true };
        if (!this.engine) {
          this.parseFailed = true;
          this.engineDiagnostics = [{ code: "engine.missing", severity: "error", message: this.i18n.noEngine, line: null, column: null, node_id: null }];
          this._emitChange();
          return { ok: false, error: { code: "engine.missing", message: this.i18n.noEngine } };
        }
        const res = await this.engine.parse(text);
        if (seq !== this._codeCheckSeq) return { ok: true, stale: true };
        if (!res.ok) {
          this.parseFailed = true;
          this.engineDiagnostics = [{ code: res.error.code, severity: "error", message: res.error.message, line: null, column: null, node_id: null }];
          this._emitChange();
          return res;
        }
        this.parseFailed = false;
        this.blocks = res.result.blocks || [];
        this.tokens = res.result.tokens || [];
        this.engineDiagnostics = res.result.diagnostics || [];
        this.pendingReformat = null;
        this._emitChange();
        return res;
      });
    }

    /**
     * Live Code-tab edit: updates `this.source` IMMEDIATELY (so Save, Ctrl+S,
     * and tab switches never see stale text), records undo history immediately,
     * and debounces parsing/validation of ONLY the newest text (~150 ms).
     */
    setCodeSource(source, opts = {}) {
      const text = String(source);
      this.source = text;
      this.dirty = true;
      this._pushHistory(text, opts.coalesce !== false);
      this._emitChange();
      clearTimeout(this._codeCheckTimer);
      this._codeCheckTimer = null;
      const delay = typeof opts.debounceMs === "number" ? opts.debounceMs : this._codeCheckDelayMs;
      if (delay <= 0) {
        return this._checkCodeNow(text);
      }
      return new Promise((resolve) => {
        this._codeCheckTimer = setTimeout(() => {
          this._codeCheckTimer = null;
          this._checkCodeNow(this.source).then(resolve);
        }, delay);
      });
    }

    applyOps(ops, opts = {}) {
      return this._enqueue(() => this._applyNow(ops, opts));
    }

    async _applyNow(ops, opts = {}) {
      if (!this.engine) {
        return { ok: false, error: { code: "engine.missing", message: this.i18n.noEngine } };
      }
      if (this.parseFailed) {
        return { ok: false, error: { code: "parse.locked", message: this.i18n.parseErrorBanner } };
      }
      const targetIds = ops.map((o) => o.node || o.node_id || o.parent).filter(Boolean);
      const res = await this.engine.apply(this.source, ops, {
        permission: this.permission,
        allowReformat: Boolean(opts.allowReformat),
        lockedBrandTokens: this.lockedBrandTokens,
      });
      if (!res.ok) {
        if (res.error && res.error.code === "patch.would_reformat") {
          this.pendingReformat = { ops, message: this.i18n.reformatPrompt };
        }
        const msg = res.error ? `[${res.error.code}] ${res.error.message}` : "Edit refused";
        for (const nid of targetIds) {
          this.blockErrors.set(nid, msg);
        }
        if (targetIds.length === 0) {
          this.engineDiagnostics = [{ code: res.error ? res.error.code : "tx.error", severity: "error", message: res.error ? res.error.message : "Edit refused", line: null, column: null, node_id: null }];
        }
        return res;
      }
      for (const nid of targetIds) this.blockErrors.delete(nid);
      this.pendingReformat = null;
      this.parseFailed = false;
      this.source = res.result.source;
      this.blocks = res.result.blocks || [];
      this.engineDiagnostics = res.result.diagnostics || [];
      this.dirty = true;
      this._pushHistory(this.source, false);
      this._emitChange();
      return res;
    }

    setSpanText(nodeId, spanIndex, text) {
      return this.applyOps([{ op: "set_span_text", node: nodeId, span: spanIndex, text }]);
    }

    setSpanDataRef(nodeId, spanIndex, dataRef) {
      return this.applyOps([{ op: "set_span_data_ref", node: nodeId, span: spanIndex, data_ref: dataRef || null }]);
    }

    setSpanFormat(nodeId, spanIndex, format, locale, precision) {
      return this.applyOps([{
        op: "set_span_format",
        node: nodeId,
        span: spanIndex,
        format: format || null,
        locale: locale || null,
        precision: typeof precision === "number" ? precision : null,
      }]);
    }

    setSpanLink(nodeId, spanIndex, link, linkRef) {
      const op = { op: "set_span_link", node: nodeId, span: spanIndex };
      if (link !== undefined) op.link = link === "" ? null : link;
      if (linkRef !== undefined) op.link_ref = linkRef === "" ? null : linkRef;
      return this.applyOps([op]);
    }

    setImageAsset(nodeId, assetId) {
      return this.applyOps([{ op: "set_asset", node_id: nodeId, asset_id: assetId }]);
    }

    moveNode(nodeId, dir) {
      const opName = dir === "up" ? "move_backward" : "move_forward";
      return this.applyOps([{ op: opName, node: nodeId }]);
    }

    removeNode(nodeId) {
      return this.applyOps([{ op: "remove_node", node: nodeId }]);
    }

    addNode(parentId, kdlFragment) {
      return this.applyOps([{ op: "add_node", parent: parentId, kdl: kdlFragment }]);
    }

    confirmPendingReformat() {
      if (!this.pendingReformat) return Promise.resolve(null);
      const ops = this.pendingReformat.ops;
      return this.applyOps(ops, { allowReformat: true });
    }

    cancelPendingReformat() {
      this.pendingReformat = null;
    }

    undo() {
      return this._enqueue(async () => {
        if (this.historyIndex <= 0) return false;
        this.historyIndex--;
        this.blockErrors.clear();
        await this._loadNow(this.history[this.historyIndex]);
        return true;
      });
    }

    redo() {
      return this._enqueue(async () => {
        if (this.historyIndex >= this.history.length - 1) return false;
        this.historyIndex++;
        this.blockErrors.clear();
        await this._loadNow(this.history[this.historyIndex]);
        return true;
      });
    }

    async requestPreview(ctx = {}) {
      if (!this.previewFn) return null;
      const seq = ++this.previewSeq;
      let raw;
      try {
        raw = await this.previewFn({
          source: this.source,
          data: ctx.data !== undefined ? ctx.data : this._parseSampleData(),
          locale: ctx.locale || null,
          mode: ctx.mode || "preview",
          tenant: ctx.tenant || null,
          channel: ctx.channel || "email",
        });
      } catch (err) {
        if (seq !== this.previewSeq) return null;
        const msg = err && err.message ? err.message : String(err);
        const failed = {
          ok: false,
          html: "",
          text: "",
          html_bytes: 0,
          diagnostics: [{ code: "preview.error", severity: "error", message: msg, line: null, column: null, node_id: null }],
          error: msg,
        };
        this.lastPreview = failed;
        this.previewDiagnostics = failed.diagnostics;
        return failed;
      }
      if (seq !== this.previewSeq) return null;
      const normalized = normalizePreviewResponse(raw);
      this.lastPreview = normalized;
      this.previewDiagnostics = normalized.diagnostics;
      return normalized;
    }

    _parseSampleData() {
      if (!this.sampleDataText || !this.sampleDataText.trim()) return null;
      try {
        return JSON.parse(this.sampleDataText);
      } catch (_) {
        return null;
      }
    }

    getClipStatus(bytes) {
      if (!this.clipLimit || this.clipLimit <= 0) return { level: "off", bytes, label: "" };
      if (bytes > this.clipLimit) return { level: "error", bytes, label: this.i18n.clipOver };
      if (bytes > this.clipLimit * 0.88) return { level: "warn", bytes, label: this.i18n.clipWarn };
      return { level: "ok", bytes, label: this.i18n.clipOk };
    }

    getSchemaFields() {
      const fromSchema = extractSchemaFields(this.schema);
      const seen = new Set(fromSchema.map((f) => f.path));
      for (const name of this.variables) {
        if (name && !seen.has(name)) {
          seen.add(name);
          fromSchema.push({ path: name, type: "string", required: this.requiredVariables.includes(name) });
        }
      }
      for (const name of this.requiredVariables) {
        if (name && !seen.has(name)) {
          seen.add(name);
          fromSchema.push({ path: name, type: "string", required: true });
        }
      }
      return fromSchema.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
    }

    getDiagnosticsByNode() {
      return indexDiagnosticsByNode(this.diagnostics);
    }

    _pushHistory(src, coalesce) {
      if (this.history[this.historyIndex] === src) return;
      const now = typeof performance !== "undefined" && performance.now ? performance.now() : Date.now();
      if (coalesce && now - this.lastHistoryAt < 400 && this.historyIndex > 0) {
        this.history[this.historyIndex] = src;
        this.lastHistoryAt = now;
        return;
      }
      this.history = this.history.slice(0, this.historyIndex + 1);
      this.history.push(src);
      if (this.history.length > 100) this.history.shift();
      this.historyIndex = this.history.length - 1;
      this.lastHistoryAt = now;
    }

    _emitChange() {
      if (typeof this.onChange === "function") {
        this.onChange({ source: this.source, blocks: this.blocks, dirty: this.dirty });
      }
    }
  }

  const ZenithEmbed = {
    registerBlock,
    registerPreset,
    getBlocks,
    getPresets,
    createEngineClient,
    createHttpEngine,
    loadWasmEngine,
    extractSchemaFields,
    indexDiagnosticsByNode,
    normalizePreviewResponse,
    lineStartOffset,
    cleanPasteText,
    EditorState,
    DEFAULT_I18N,
  };

  globalThis.ZenithEmbed = ZenithEmbed;
  globalThis.__ZenithEmbedCore = ZenithEmbed;
  /* zenith-embed module 03: visual block tree renderer (DOM helper). */
  function zeEl(tag, attrs = {}, text = null) {
    const node = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) {
      if (v === null || v === undefined || v === false) continue;
      node.setAttribute(k, v === true ? "" : String(v));
    }
    if (text !== null) node.textContent = text;
    return node;
  }

  function zeBindDraftInput(editor, inp, key, initialValue, onCommit) {
    const draft = editor._drafts.get(key);
    inp.value = draft !== undefined ? draft.value : initialValue;
    inp.addEventListener("input", () => {
      editor._drafts.set(key, {
        value: inp.value,
        start: typeof inp.selectionStart === "number" ? inp.selectionStart : inp.value.length,
        end: typeof inp.selectionEnd === "number" ? inp.selectionEnd : inp.value.length,
      });
    });
    inp.addEventListener("change", () => {
      const val = inp.value;
      editor._drafts.delete(key);
      Promise.resolve(onCommit(val)).then((r) => {
        if (r && !r.ok) {
          inp.value = initialValue;
        }
        editor._render();
        editor._schedulePreview();
      });
    });
    editor._committers.set(key, () => {
      const d = editor._drafts.get(key);
      const val = d !== undefined ? d.value : inp.value;
      editor._drafts.delete(key);
      if (val !== initialValue) {
        return onCommit(val);
      }
      return null;
    });
  }

  function zeRenderVisual(editor, panel, t) {
    if (editor.state.parseFailed) {
      panel.appendChild(zeEl("div", { class: "ze-banner ze-warn", role: "alert" }, t.parseErrorBanner));
      return;
    }
    if (editor.state.brandTokens.length > 0) {
      const brandBox = zeEl("section", { class: "ze-brand", "aria-label": t.brandTokensTitle });
      brandBox.appendChild(zeEl("div", { class: "ze-brand-title" }, t.brandTokensTitle));
      for (const tok of editor.state.brandTokens) {
        brandBox.appendChild(zeEl("span", { class: "ze-token-chip", "aria-readonly": "true" }, `${tok.id}: ${tok.value}`));
      }
      panel.appendChild(brandBox);
    }
    const diagMap = editor.state.getDiagnosticsByNode();
    const fields = editor.state.getSchemaFields();
    const list = zeEl("div", { class: "ze-blocks", role: "list" });
    for (const blk of editor.state.blocks) {
      list.appendChild(zeRenderBlock(editor, blk, diagMap, fields, t, 0));
    }
    panel.appendChild(list);
  }

  function zeRenderBlock(editor, blk, diagMap, fields, t, depth) {
    const canEdit = blk.editable && editor.state.permission !== "readonly";
    const labelBase = `${blk.kind}${blk.id ? " " + blk.id : ""}`;
    const card = zeEl("div", {
      class: blk.editable ? "ze-block" : "ze-block ze-block-locked",
      role: "listitem",
      "data-node-id": blk.id,
      "data-depth": String(depth),
      "aria-disabled": blk.editable ? null : "true",
    });
    const header = zeEl("div", { class: "ze-block-head" }, labelBase);
    if (blk.repeat) header.appendChild(zeEl("span", { class: "ze-badge" }, `${t.repeatBadge}: ${blk.repeat}`));
    if (!blk.editable) header.appendChild(zeEl("span", { class: "ze-badge ze-badge-lock" }, blk.locked_reason || t.lockedBadge));
    if (editor.state.permission === "full" && blk.id && blk.editable) {
      const up = zeEl("button", { type: "button", class: "ze-btn ze-btn-sm", "aria-label": `${t.moveUp} ${labelBase}` }, "↑");
      up.addEventListener("click", () => editor.state.moveNode(blk.id, "up").then(() => editor._render()));
      const down = zeEl("button", { type: "button", class: "ze-btn ze-btn-sm", "aria-label": `${t.moveDown} ${labelBase}` }, "↓");
      down.addEventListener("click", () => editor.state.moveNode(blk.id, "down").then(() => editor._render()));
      const del = zeEl("button", { type: "button", class: "ze-btn ze-btn-sm", "aria-label": `${t.deleteBlock} ${labelBase}` }, "×");
      del.addEventListener("click", () => editor.state.removeNode(blk.id).then(() => editor._render()));
      header.appendChild(up);
      header.appendChild(down);
      header.appendChild(del);
    }
    card.appendChild(header);

    const blockErr = blk.id ? editor.state.blockErrors.get(blk.id) : null;
    if (blockErr) {
      card.appendChild(zeEl("div", { class: "ze-diag ze-diag-error", role: "alert" }, blockErr));
    }

    const nodeDiags = blk.id ? (diagMap.get(blk.id) || []) : [];
    for (const d of nodeDiags) {
      const row = zeEl("div", { class: `ze-diag ze-diag-${d.severity}`, role: "alert" }, `[${d.code}] ${d.message}`);
      if (d.line) {
        const jump = zeEl("button", { type: "button", class: "ze-jump" }, `${t.jumpToLine} ${d.line}`);
        jump.addEventListener("click", () => editor.jumpToLine(d.line));
        row.appendChild(jump);
      }
      card.appendChild(row);
    }

    if (canEdit && Array.isArray(blk.spans)) {
      for (const sp of blk.spans) {
        const wrap = zeEl("div", { class: "ze-span-edit" });
        const textKey = `text:${blk.id}:${sp.index}`;
        const textInp = zeEl("input", {
          type: "text",
          class: "ze-input",
          value: sp.text,
          "aria-label": `${labelBase} — ${t.textLabel}`,
          "data-focus-key": textKey,
        });
        textInp.addEventListener("paste", (ev) => {
          if (ev.clipboardData && typeof ev.clipboardData.getData === "function") {
            ev.preventDefault();
            const clean = cleanPasteText(ev.clipboardData.getData("text/plain"));
            const start = typeof textInp.selectionStart === "number" ? textInp.selectionStart : textInp.value.length;
            const end = typeof textInp.selectionEnd === "number" ? textInp.selectionEnd : start;
            const nextVal = textInp.value.slice(0, start) + clean + textInp.value.slice(end);
            textInp.value = nextVal;
            const caret = start + clean.length;
            if (typeof textInp.setSelectionRange === "function") {
              textInp.setSelectionRange(caret, caret);
            }
            editor._drafts.delete(textKey);
            editor.state.setSpanText(blk.id, sp.index, nextVal).then((r) => {
              if (r && !r.ok) textInp.value = sp.text;
              editor._render();
              editor._schedulePreview();
            });
          }
        });
        zeBindDraftInput(editor, textInp, textKey, sp.text, (v) => editor.state.setSpanText(blk.id, sp.index, v));
        wrap.appendChild(textInp);

        const dataKey = `dataref:${blk.id}:${sp.index}`;
        const dataInp = zeEl("input", {
          type: "text",
          class: "ze-input ze-input-sm",
          value: sp.data_ref || "",
          placeholder: t.dataRefLabel,
          "aria-label": `${labelBase} — ${t.dataRefLabel}`,
          "data-focus-key": dataKey,
        });
        zeBindDraftInput(editor, dataInp, dataKey, sp.data_ref || "", (v) => editor.state.setSpanDataRef(blk.id, sp.index, v));
        wrap.appendChild(dataInp);

        if (sp.data_ref) {
          const fmtWrap = zeEl("span", { class: "ze-format-picker" });
          const fmtLabel = zeEl("label", {}, t.formatShowAs);
          const fmtSel = zeEl("select", {
            class: "ze-select ze-select-sm",
            "aria-label": `${labelBase}: ${t.formatShowAs}`,
            "data-focus-key": `fmt:${blk.id}:${sp.index}`,
          });
          for (const [val, lbl] of [
            ["", t.formatPlain],
            ["currency", t.formatMoney],
            ["number", t.formatNumber],
            ["percent", t.formatPercent],
            ["date", t.formatDate],
            ["time", t.formatTime],
          ]) {
            const opt = zeEl("option", { value: val }, lbl);
            if ((sp.format || "") === val) opt.setAttribute("selected", "");
            fmtSel.appendChild(opt);
          }
          fmtSel.addEventListener("change", () => {
            const nextFmt = fmtSel.value || null;
            editor.state.setSpanFormat(blk.id, sp.index, nextFmt, sp.locale || null, null).then((r) => {
              if (r && !r.ok) fmtSel.value = sp.format || "";
              editor._render();
              editor._schedulePreview();
            });
          });
          fmtLabel.appendChild(fmtSel);
          fmtWrap.appendChild(fmtLabel);
          wrap.appendChild(fmtWrap);
        }

        if (fields.length > 0) {
          const picker = zeEl("select", { class: "ze-select ze-select-sm", "aria-label": `${labelBase} — ${t.variablePicker}` });
          picker.appendChild(zeEl("option", { value: "" }, t.variablePicker));
          for (const f of fields) picker.appendChild(zeEl("option", { value: f.path }, f.path));
          picker.addEventListener("change", () => {
            if (picker.value) editor.state.setSpanDataRef(blk.id, sp.index, picker.value).then(() => editor._render());
          });
          wrap.appendChild(picker);
        }

        const linkKey = `link:${blk.id}:${sp.index}`;
        const linkInp = zeEl("input", {
          type: "text",
          class: "ze-input ze-input-sm",
          value: sp.link || "",
          placeholder: t.linkLabel,
          "aria-label": `${labelBase} — ${t.linkLabel}`,
          "data-focus-key": linkKey,
        });
        zeBindDraftInput(editor, linkInp, linkKey, sp.link || "", (v) => editor.state.setSpanLink(blk.id, sp.index, v, undefined));
        wrap.appendChild(linkInp);

        const linkRefKey = `linkref:${blk.id}:${sp.index}`;
        const linkRefInp = zeEl("input", {
          type: "text",
          class: "ze-input ze-input-sm",
          value: sp.link_ref || "",
          placeholder: t.linkRefLabel,
          "aria-label": `${labelBase} — ${t.linkRefLabel}`,
          "data-focus-key": linkRefKey,
        });
        zeBindDraftInput(editor, linkRefInp, linkRefKey, sp.link_ref || "", (v) => editor.state.setSpanLink(blk.id, sp.index, undefined, v));
        wrap.appendChild(linkRefInp);
        card.appendChild(wrap);
      }
    }

    if (canEdit && blk.kind === "image") {
      const assetKey = `asset:${blk.id}`;
      const assetInp = zeEl("input", {
        type: "text",
        class: "ze-input",
        value: blk.asset || "",
        placeholder: t.imageAssetLabel,
        "aria-label": `${labelBase} — ${t.imageAssetLabel}`,
        "data-focus-key": assetKey,
      });
      zeBindDraftInput(editor, assetInp, assetKey, blk.asset || "", (v) => editor.state.setImageAsset(blk.id, v));
      card.appendChild(assetInp);
    }

    if (canEdit && editor.state.permission === "full" && blk.id) {
      card.addEventListener("keydown", (ev) => {
        if (ev.altKey && ev.key === "ArrowUp") {
          ev.preventDefault();
          editor.state.moveNode(blk.id, "up").then(() => editor._render());
        } else if (ev.altKey && ev.key === "ArrowDown") {
          ev.preventDefault();
          editor.state.moveNode(blk.id, "down").then(() => editor._render());
        }
      });
    }

    if (Array.isArray(blk.children)) {
      for (const child of blk.children) {
        card.appendChild(zeRenderBlock(editor, child, diagMap, fields, t, depth + 1));
      }
    }
    return card;
  }
  /* zenith-embed module 04: sandboxed preview pane renderer. */
  function zeParseCsv(val) {
    return val ? String(val).split(",").map((s) => s.trim()).filter(Boolean) : [];
  }

  function zeParseWidths(val) {
    const parsed = zeParseCsv(val).map((n) => parseInt(n, 10)).filter((n) => Number.isFinite(n) && n > 0);
    return parsed.length > 0 ? parsed : [600, 375];
  }

  function zeRenderPreview(editor, panel, t) {
    const bar = zeEl("div", { class: "ze-preview-bar" });
    const widths = zeParseWidths(editor.getAttribute("preview-widths"));
    for (const w of widths) {
      const b = zeEl("button", { type: "button", class: "ze-btn" }, `${w}px`);
      b.addEventListener("click", () => { editor.state.previewWidth = w; editor._render(); });
      bar.appendChild(b);
    }
    const themeBtn = zeEl("button", { type: "button", class: "ze-btn" }, editor.state.previewTheme === "dark" ? t.previewLight : t.previewDark);
    themeBtn.addEventListener("click", () => {
      editor.state.previewTheme = editor.state.previewTheme === "dark" ? "light" : "dark";
      editor._render();
    });
    bar.appendChild(themeBtn);
    const refreshBtn = zeEl("button", { type: "button", class: "ze-btn" }, t.previewBtn);
    refreshBtn.addEventListener("click", () => editor.refreshPreview());
    bar.appendChild(refreshBtn);
    panel.appendChild(bar);

    const frame = zeEl("iframe", {
      class: "ze-preview",
      sandbox: "",
      title: "Email preview",
      width: String(editor.state.previewWidth),
      "data-preview-theme": editor.state.previewTheme,
    });
    if (editor.state.lastPreview) frame.setAttribute("srcdoc", editor.state.lastPreview.html);
    editor._previewFrame = frame;
    panel.appendChild(frame);
  }
  /* zenith-embed module 05: <zenith-editor> Web Component shell. */
  if (typeof customElements === "undefined" || typeof HTMLElement === "undefined") {
    return;
  }

  let nextEditorInstanceId = 0;

  class ZenithEditorElement extends HTMLElement {
    static get observedAttributes() {
      return [
        "mode",
        "tabs",
        "theme",
        "variables",
        "required-variables",
        "preview-endpoint",
        "gmail-clip-limit",
        "preview-widths",
        "permission",
      ];
    }

    constructor() {
      super();
      this._uid = `ze-${++nextEditorInstanceId}`;
      this._drafts = new Map();
      this._committers = new Map();
      this.state = new EditorState({
        permission: "full",
        onChange: (detail) => {
          this._syncTextarea(detail.source);
          this._fire("zenith-change", detail);
        },
      });
      this._activeTab = "visual";
      this._root = null;
      this._codeArea = null;
      this._previewFrame = null;
      this._previewTextEl = null;
      this._initialized = false;
      this._previewTimer = null;
    }

    connectedCallback() {
      if (this._initialized) return;
      this._initialized = true;
      this._applyAllAttributes();
      const target = this._targetTextarea();
      if (target) this.state.source = target.value || "";
      this._buildShell();
      if (this.state.engine && this.state.source) {
        this.state.load(this.state.source).then(() => {
          this._render();
          this._schedulePreview();
        });
      } else {
        this._render();
      }
    }

    attributeChangedCallback(name, _old, next) {
      if (!this._initialized) return;
      this._applyAttr(name, next);
      this._render();
    }

    _applyAllAttributes() {
      for (const name of ZenithEditorElement.observedAttributes) {
        const val = this.getAttribute(name);
        if (val !== null) this._applyAttr(name, val);
      }
    }

    _applyAttr(name, val) {
      if (name === "permission" && val) this.state.permission = val;
      if (name === "variables") this.state.variables = zeParseCsv(val);
      if (name === "required-variables") this.state.requiredVariables = zeParseCsv(val);
      if (name === "gmail-clip-limit") {
        const n = parseInt(val, 10);
        if (Number.isFinite(n)) this.state.clipLimit = n;
      }
      if (name === "preview-widths") {
        const widths = zeParseWidths(val);
        this.state.previewWidth = widths[0];
      }
      if (name === "theme" && val && this._root) {
        this._root.setAttribute("data-theme", val);
      }
      if (name === "preview-endpoint" && val && !this.state.previewFn) {
        this.state.previewFn = (ctx) => this._fetchLegacyPreview(val, ctx);
      }
    }

    async _fetchLegacyPreview(endpoint, ctx) {
      const sampleEl = this.getAttribute("sample-email-input") ? document.querySelector(this.getAttribute("sample-email-input")) : null;
      const resp = await globalThis.fetch(endpoint, {
        method: "POST",
        credentials: "same-origin",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          zenith_source: ctx.source,
          sample_email: sampleEl ? sampleEl.value : "",
        }),
      });
      return resp.json();
    }

    setEngine(client) {
      this.state.engine = client;
      if (this.state.source) {
        return this.state.load(this.state.source).then((r) => {
          this._render();
          this._schedulePreview();
          return r;
        });
      }
      this._render();
      return Promise.resolve({ ok: true });
    }

    setPreviewFn(fn) {
      this.state.previewFn = fn;
    }

    setSchema(schema, sampleSets) {
      this.state.schema = schema || null;
      this.state.sampleSets = sampleSets || {};
      this._render();
    }

    setBrandTokens(tokens) {
      this.state.brandTokens = Array.isArray(tokens) ? tokens : [];
      this.state.lockedBrandTokens = this.state.brandTokens.map((t) => t.id).filter(Boolean);
      this._render();
    }

    setI18n(strings) {
      this.state.i18n = { ...DEFAULT_I18N, ...(strings || {}) };
      this._render();
    }

    jumpToLine(line) {
      this._activeTab = "code";
      this._render();
      if (this._codeArea) {
        const offset = lineStartOffset(this.state.source, line);
        this._codeArea.focus();
        if (typeof this._codeArea.setSelectionRange === "function") {
          this._codeArea.setSelectionRange(offset, offset);
        }
      }
    }

    _schedulePreview() {
      if (!this.state.previewFn) return;
      clearTimeout(this._previewTimer);
      this._previewTimer = setTimeout(() => { this.refreshPreview(); }, 180);
    }

    async refreshPreview(ctx = {}) {
      const res = await this.state.requestPreview(ctx);
      if (res) {
        const hostFrame = this.getAttribute("preview-iframe") ? document.querySelector(this.getAttribute("preview-iframe")) : null;
        const targetFrame = this._previewFrame || hostFrame;
        if (targetFrame) {
          targetFrame.setAttribute("sandbox", "");
          targetFrame.setAttribute("srcdoc", res.html);
        }
        const hostText = this.getAttribute("preview-text-el") ? document.querySelector(this.getAttribute("preview-text-el")) : null;
        const targetText = this._previewTextEl || hostText;
        if (targetText) targetText.textContent = res.text;
        const clipEl = this.getAttribute("clip-badge-el") ? document.querySelector(this.getAttribute("clip-badge-el")) : null;
        if (clipEl) {
          const clip = this.state.getClipStatus(res.html_bytes);
          clipEl.textContent = `${res.html_bytes} B — ${clip.label}`;
          clipEl.setAttribute("data-clip-level", clip.level);
        }
        this._fire("zenith-preview", { ok: res.ok, htmlBytes: res.html_bytes, warnings: res.diagnostics });
        this._render();
      }
      return res;
    }

    _targetTextarea() {
      const sel = this.getAttribute("target-textarea");
      return sel ? document.querySelector(sel) : null;
    }

    _syncTextarea(source) {
      const target = this._targetTextarea();
      if (target && target.value !== source) {
        target.value = source;
        if (typeof target.dispatchEvent === "function" && typeof Event === "function") {
          target.dispatchEvent(new Event("input", { bubbles: true }));
        }
      }
    }

    _fire(name, detail, cancelable = false) {
      this.dispatchEvent(new CustomEvent(name, { bubbles: true, cancelable, detail }));
    }

    /** Commit any active/uncommitted visual field draft before saving. */
    async _flushDrafts() {
      const pending = [];
      for (const commit of this._committers.values()) {
        const res = commit();
        if (res) pending.push(res);
      }
      if (pending.length > 0) await Promise.all(pending);
    }

    async save() {
      await this._flushDrafts();
      await this.state.waitIdle();
      this._fire("zenith-save", { source: this.state.source }, true);
      return this.state.source;
    }

    _handleGlobalKey(ev) {
      if (ev.isComposing) return;
      const mod = ev.ctrlKey || ev.metaKey;
      const key = (ev.key || "").toLowerCase();
      if (mod && key === "s") {
        ev.preventDefault();
        this.save();
      } else if (mod && key === "z" && ev.shiftKey) {
        ev.preventDefault();
        this.state.redo().then(() => this._render());
      } else if (mod && key === "y") {
        ev.preventDefault();
        this.state.redo().then(() => this._render());
      } else if (mod && key === "z") {
        // Unified undo history works identically in Visual and Code tabs.
        ev.preventDefault();
        this.state.undo().then(() => this._render());
      }
    }

    _captureFocus() {
      const ae = typeof document !== "undefined" ? document.activeElement : null;
      if (!ae || !ae.getAttribute) return null;
      const key = ae.getAttribute("data-focus-key");
      if (!key) return null;
      return {
        key,
        start: typeof ae.selectionStart === "number" ? ae.selectionStart : null,
        end: typeof ae.selectionEnd === "number" ? ae.selectionEnd : null,
      };
    }

    _restoreFocus(snap) {
      if (!snap || !this._root || typeof this._root.querySelector !== "function") return;
      const target = this._root.querySelector(`[data-focus-key="${snap.key}"]`);
      if (target && typeof target.focus === "function") {
        target.focus();
        const draft = this._drafts.get(snap.key);
        const start = draft ? draft.start : snap.start;
        const end = draft ? draft.end : snap.end;
        if (start !== null && typeof target.setSelectionRange === "function") {
          target.setSelectionRange(start, end !== null ? end : start);
        }
      }
    }

    _buildShell() {
      const theme = this.getAttribute("theme") || "auto";
      this._root = zeEl("div", { class: "ze-shell", role: "region", "aria-label": "Zenith template editor", "data-theme": theme });
      this._root.addEventListener("keydown", (ev) => this._handleGlobalKey(ev));
      this.appendChild(this._root);
    }

    _render() {
      if (!this._root) return;
      const focusSnap = this._captureFocus();
      const prevCode = this._codeArea;
      this._committers.clear();
      while (this._root.firstChild) this._root.removeChild(this._root.firstChild);
      const t = this.state.i18n;
      const tabsAttr = zeParseCsv(this.getAttribute("tabs") || "visual,code,preview,text");

      const toolbar = zeEl("div", { class: "ze-toolbar" });
      const bar = zeEl("div", { class: "ze-tabs", role: "tablist" });
      const labels = { visual: t.tabVisual, code: t.tabCode, preview: t.tabPreview, text: t.tabText };
      tabsAttr.forEach((tab, idx) => {
        const active = tab === this._activeTab;
        const btn = zeEl("button", {
          type: "button",
          role: "tab",
          id: `${this._uid}-tab-${tab}`,
          "aria-controls": `${this._uid}-panel-${tab}`,
          "aria-selected": active ? "true" : "false",
          tabindex: active ? "0" : "-1",
          class: active ? "ze-tab ze-tab-active" : "ze-tab",
          "data-focus-key": `tab:${tab}`,
        }, labels[tab] || tab);
        btn.addEventListener("click", () => { this._activeTab = tab; this._render(); });
        btn.addEventListener("keydown", (ev) => {
          let nextIdx = -1;
          if (ev.key === "ArrowRight") nextIdx = (idx + 1) % tabsAttr.length;
          else if (ev.key === "ArrowLeft") nextIdx = (idx - 1 + tabsAttr.length) % tabsAttr.length;
          else if (ev.key === "Home") nextIdx = 0;
          else if (ev.key === "End") nextIdx = tabsAttr.length - 1;
          if (nextIdx >= 0) {
            ev.preventDefault();
            this._activeTab = tabsAttr[nextIdx];
            this._render();
            const nt = this._root.querySelector(`[data-focus-key="tab:${this._activeTab}"]`);
            if (nt && typeof nt.focus === "function") nt.focus();
          }
        });
        bar.appendChild(btn);
      });
      toolbar.appendChild(bar);

      const actions = zeEl("div", { class: "ze-actions" });
      const undoBtn = zeEl("button", { type: "button", class: "ze-btn", "data-focus-key": "btn:undo", disabled: this.state.historyIndex <= 0 }, t.undo);
      undoBtn.addEventListener("click", () => this.state.undo().then(() => this._render()));
      const redoBtn = zeEl("button", { type: "button", class: "ze-btn", "data-focus-key": "btn:redo", disabled: this.state.historyIndex >= this.state.history.length - 1 }, t.redo);
      redoBtn.addEventListener("click", () => this.state.redo().then(() => this._render()));
      const saveBtn = zeEl("button", { type: "button", class: "ze-btn ze-btn-primary", "data-focus-key": "btn:save" }, t.save);
      saveBtn.addEventListener("click", () => this.save());
      actions.appendChild(undoBtn);
      actions.appendChild(redoBtn);
      actions.appendChild(saveBtn);

      const presets = getPresets();
      if (presets.length > 0 && this.state.permission === "full") {
        const sel = zeEl("select", { class: "ze-select", "aria-label": t.presets, "data-focus-key": "select:preset" });
        sel.appendChild(zeEl("option", { value: "" }, t.presets));
        for (const p of presets) sel.appendChild(zeEl("option", { value: p.id }, p.label));
        sel.addEventListener("change", () => {
          const picked = presets.find((p) => p.id === sel.value);
          if (picked) this.state.load(picked.source, { recordHistory: true }).then(() => this._render());
        });
        actions.appendChild(sel);
      }
      toolbar.appendChild(actions);
      this._root.appendChild(toolbar);

      if (this.state.permission === "readonly") {
        this._root.appendChild(zeEl("div", { class: "ze-banner ze-readonly", role: "status" }, t.readonlyBanner));
      } else if (this.state.permission === "content-only") {
        this._root.appendChild(zeEl("div", { class: "ze-banner ze-info", role: "status" }, t.contentOnlyBanner));
      }
      if (this.state.parseFailed && this._activeTab !== "visual") {
        this._root.appendChild(zeEl("div", { class: "ze-banner ze-warn", role: "alert" }, t.parseErrorBanner));
      }
      if (this.state.pendingReformat) {
        const banner = zeEl("div", { class: "ze-banner ze-warn", role: "alert" }, t.reformatPrompt);
        const confirmBtn = zeEl("button", { type: "button", class: "ze-btn" }, t.applyReformat);
        confirmBtn.addEventListener("click", () => this.state.confirmPendingReformat().then(() => this._render()));
        const cancelBtn = zeEl("button", { type: "button", class: "ze-btn" }, t.cancel);
        cancelBtn.addEventListener("click", () => { this.state.cancelPendingReformat(); this._render(); });
        banner.appendChild(confirmBtn);
        banner.appendChild(cancelBtn);
        this._root.appendChild(banner);
      }

      const panel = zeEl("div", {
        id: `${this._uid}-panel-${this._activeTab}`,
        role: "tabpanel",
        "aria-labelledby": `${this._uid}-tab-${this._activeTab}`,
        class: "ze-panel",
      });

      if (this._activeTab === "visual") {
        zeRenderVisual(this, panel, t);
      } else if (this._activeTab === "code") {
        let area = prevCode;
        if (!area) {
          area = zeEl("textarea", {
            class: "ze-code",
            "aria-label": "Zenith source code",
            spellcheck: "false",
            "data-focus-key": "code:textarea",
          });
          area.addEventListener("input", () => {
            this.state.setCodeSource(area.value).then(() => {
              this._schedulePreview();
            });
          });
        }
        if (area.value !== this.state.source) area.value = this.state.source;
        if (this.state.permission === "readonly") area.setAttribute("readonly", "readonly");
        else area.removeAttribute("readonly");
        this._codeArea = area;
        panel.appendChild(area);
      } else if (this._activeTab === "preview") {
        zeRenderPreview(this, panel, t);
      } else if (this._activeTab === "text") {
        const pre = zeEl("pre", { class: "ze-text", "aria-label": "Plain text preview" }, this.state.lastPreview ? this.state.lastPreview.text : "");
        this._previewTextEl = pre;
        panel.appendChild(pre);
      }
      this._root.appendChild(panel);
      this._restoreFocus(focusSnap);
    }
  }

  customElements.define("zenith-editor", ZenithEditorElement);
})();
