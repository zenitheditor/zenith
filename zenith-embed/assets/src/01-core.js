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
