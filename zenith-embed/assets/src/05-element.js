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
