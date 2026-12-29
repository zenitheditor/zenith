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
