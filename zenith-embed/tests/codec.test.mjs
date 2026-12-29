import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import crypto from "node:crypto";
import { fileURLToPath } from "node:url";

const TEST_DIR = path.dirname(fileURLToPath(import.meta.url));
const SRC_DIR = path.resolve(TEST_DIR, "../assets/src");
const jsSource = ["01-core.js", "02-state.js", "03-blocks.js", "04-preview.js", "05-element.js"]
  .map((f) => fs.readFileSync(path.join(SRC_DIR, f), "utf8"))
  .join("\n");

const plain = (v) => JSON.parse(JSON.stringify(v));

class FakeEvent {
  constructor(type, init = {}) {
    this.type = type;
    this.bubbles = Boolean(init.bubbles);
    this.cancelable = Boolean(init.cancelable);
    this.detail = init.detail;
    this.defaultPrevented = false;
    this.key = init.key || "";
    this.ctrlKey = Boolean(init.ctrlKey);
    this.metaKey = Boolean(init.metaKey);
    this.shiftKey = Boolean(init.shiftKey);
    this.altKey = Boolean(init.altKey);
    this.isComposing = Boolean(init.isComposing);
  }
  preventDefault() { this.defaultPrevented = true; }
}

class FakeElement {
  constructor(tag = "zenith-editor", doc = null) {
    this.tagName = String(tag).toUpperCase();
    this._doc = doc;
    this.attrs = {};
    this.children = [];
    this.listeners = {};
    this.textContent = "";
    this.value = "";
    this.selectionStart = 0;
    this.selectionEnd = 0;
    this.parentNode = null;
  }
  setAttribute(k, v) {
    const old = this.attrs[k] ?? null;
    this.attrs[k] = String(v);
    if (k === "value") this.value = String(v);
    if (typeof this.attributeChangedCallback === "function" && old !== String(v)) {
      this.attributeChangedCallback(k, old, String(v));
    }
  }
  getAttribute(k) { return Object.prototype.hasOwnProperty.call(this.attrs, k) ? this.attrs[k] : null; }
  removeAttribute(k) { delete this.attrs[k]; }
  appendChild(child) {
    child.parentNode = this;
    this.children.push(child);
    return child;
  }
  get firstChild() { return this.children[0] || null; }
  removeChild(child) {
    const idx = this.children.indexOf(child);
    if (idx >= 0) this.children.splice(idx, 1);
    return child;
  }
  addEventListener(type, fn) {
    this.listeners[type] = this.listeners[type] || [];
    this.listeners[type].push(fn);
  }
  dispatchEvent(ev) {
    for (const fn of this.listeners[ev.type] || []) fn(ev);
    if (ev.bubbles && this.parentNode) this.parentNode.dispatchEvent(ev);
    return !ev.defaultPrevented;
  }
  focus() { this._doc.activeElement = this; }
  setSelectionRange(s, e) { this.selectionStart = s; this.selectionEnd = e; }
  querySelector(sel) {
    for (const c of this.children) {
      if (matches(c, sel)) return c;
      const found = c.querySelector(sel);
      if (found) return found;
    }
    return null;
  }
  querySelectorAll(sel, out = []) {
    for (const c of this.children) {
      if (matches(c, sel)) out.push(c);
      c.querySelectorAll(sel, out);
    }
    return out;
  }
}

function matches(el, sel) {
  if (sel.startsWith("#")) return el.getAttribute("id") === sel.slice(1);
  if (sel.startsWith("[")) {
    const m = sel.match(/^\[([^=\]]+)="([^"]*)"\]$/);
    if (m) return el.getAttribute(m[1]) === m[2];
  }
  return el.tagName.toLowerCase() === sel.toLowerCase();
}

function loadEnv() {
  const registered = new Map();
  const doc = {
    activeElement: null,
    _roots: [],
    createElement: (tag) => new FakeElement(tag, doc),
    querySelector: (sel) => {
      for (const r of doc._roots) {
        if (matches(r, sel)) return r;
        const found = r.querySelector(sel);
        if (found) return found;
      }
      return null;
    },
  };
  const ctx = {
    console,
    setTimeout,
    clearTimeout,
    performance,
    crypto: crypto.webcrypto,
    Event: FakeEvent,
    CustomEvent: FakeEvent,
    HTMLElement: FakeElement,
    document: doc,
    customElements: { define: (name, cls) => registered.set(name, cls) },
    globalThis: null,
  };
  ctx.globalThis = ctx;
  vm.runInNewContext(jsSource, ctx);
  const EditorCls = registered.get("zenith-editor");
  return { ZenithEmbed: ctx.ZenithEmbed, EditorCls, doc };
}

function makeEngine(opts = {}) {
  const calls = [];
  const delayMs = opts.delayMs || 0;
  const transport = async (req) => {
    calls.push(plain(req));
    if (delayMs > 0) await new Promise((r) => setTimeout(r, delayMs));
    if (req.method === "ping") {
      return { ok: true, id: req.id, result: { engine: "mock", protocol: 1, version: "0.4.0" } };
    }
    if (req.method === "parse") {
      if (String(req.params.source).includes("BROKEN")) {
        return { ok: false, id: req.id, error: { code: "parse.error", message: "unexpected token" } };
      }
      return {
        ok: true,
        id: req.id,
        result: {
          pages: 1,
          title: "Doc",
          tokens: [{ id: "color.accent", type: "color", value: "#2563eb" }],
          blocks: [
            {
              id: "hero.title",
              kind: "text",
              editable: true,
              line: 5,
              spans: [{ index: 0, text: "Hello", data_ref: "user.name", link: "https://example.com", link_ref: "cta.url" }],
            },
            {
              id: "ext.chart",
              kind: "chart",
              editable: false,
              locked_reason: "chart nodes are edited in raw code",
              line: 12,
            },
          ],
          diagnostics: [
            { code: "lint.doc", severity: "warning", message: "Doc warning", line: 5, column: 2, node_id: "hero.title" },
          ],
        },
      };
    }
    if (req.method === "apply") {
      const { ops, permission, allow_reformat } = req.params;
      if (permission === "readonly") {
        return { ok: false, id: req.id, error: { code: "permission.readonly", message: "readonly" } };
      }
      if (ops.some((o) => o.op === "refuse_me")) {
        return { ok: false, id: req.id, error: { code: "tx.rejected", message: "refused by engine" } };
      }
      if (ops.some((o) => o.op === "needs_reformat") && !allow_reformat) {
        return {
          ok: false,
          id: req.id,
          error: {
            code: permission === "content-only" ? "patch.reformat_refused" : "patch.would_reformat",
            message: "would reformat",
          },
        };
      }
      const nextSrc = `${req.params.source}\n// ${ops.map((o) => o.op + ":" + (o.text || o.data_ref || o.link_ref || "")).join(",")}`;
      return {
        ok: true,
        id: req.id,
        result: {
          source: nextSrc,
          reformatted: Boolean(allow_reformat),
          affected_node_ids: ops.map((o) => o.node || o.node_id).filter(Boolean),
          blocks: [
            {
              id: "hero.title",
              kind: "text",
              editable: true,
              line: 5,
              spans: [{ index: 0, text: ops[0].text || "Hello", data_ref: ops[0].data_ref || "user.name" }],
            },
          ],
          diagnostics: [
            { code: "lint.doc", severity: "warning", message: "Doc warning", line: 5, column: 2, node_id: "hero.title" },
          ],
        },
      };
    }
    return { ok: false, id: req.id, error: { code: "protocol.unknown_method", message: req.method } };
  };
  return { calls, transport };
}

test("JS shell keeps zero .zen grammar and zero client URL safety claim", () => {
  const { ZenithEmbed } = loadEnv();
  assert.equal(ZenithEmbed.parseZenBlocks, undefined);
  assert.equal(ZenithEmbed.emitZen, undefined);
  assert.equal(ZenithEmbed.validateKdl, undefined);
  assert.equal(ZenithEmbed.safeLinkUrl, undefined);
  assert.equal(ZenithEmbed.safeImageUrl, undefined);
});

test("10 simultaneous edits on slow engine are serialized and never lose one", async () => {
  const { ZenithEmbed } = loadEnv();
  const { transport, calls } = makeEngine({ delayMs: 8 });
  const state = new ZenithEmbed.EditorState({ engine: ZenithEmbed.createEngineClient(transport) });
  await state.load("zenith version=1 {}");

  await Promise.all(
    Array.from({ length: 10 }, (_, i) => state.setSpanText("hero.title", 0, `v${i}`)),
  );
  const applies = calls.filter((c) => c.method === "apply");
  assert.equal(applies.length, 10);
  for (let i = 0; i < 10; i++) {
    assert.ok(state.source.includes(`set_span_text:v${i}`), `lost edit v${i} in: ${state.source}`);
  }
});

test("dual diagnostics preserved and preview throw surfaces error", async () => {
  const { ZenithEmbed } = loadEnv();
  const { transport } = makeEngine();
  const state = new ZenithEmbed.EditorState({
    engine: ZenithEmbed.createEngineClient(transport),
    previewFn: async () => { throw new Error("network down"); },
  });
  await state.load("zenith version=1 {}");
  assert.equal(state.engineDiagnostics.length, 1);

  const failed = await state.requestPreview();
  assert.equal(failed.ok, false);
  assert.equal(state.engineDiagnostics.length, 1, "engine diagnostics must not be overwritten");
  assert.equal(state.previewDiagnostics[0].code, "preview.error");
  assert.equal(state.diagnostics.length, 2);
});

test("loadWasmEngine rejects SHA-256 mismatch before compiling", async () => {
  const { ZenithEmbed } = loadEnv();
  const fakeBytes = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]);
  await assert.rejects(
    () => ZenithEmbed.loadWasmEngine("/zcw.wasm", {
      expectedSha256: "00".repeat(32),
      fetchImpl: async () => ({ ok: true, arrayBuffer: async () => fakeBytes.buffer }),
      runWasi: async () => "{}",
    }),
    /SHA-256 mismatch/,
  );
});

test("ELEMENT: type in code tab keeps broken text, saves typed source, and syncs target textarea", async () => {
  const { ZenithEmbed, EditorCls, doc } = loadEnv();
  const { transport } = makeEngine();
  const textarea = new FakeElement("textarea", doc);
  textarea.setAttribute("id", "src");
  textarea.value = "zenith version=1 {}";
  let inputEvents = 0;
  textarea.addEventListener("input", () => { inputEvents++; });
  doc._roots.push(textarea);

  const editor = new EditorCls("zenith-editor", doc);
  editor.setAttribute("target-textarea", "#src");
  let saved = null;
  editor.addEventListener("zenith-save", (ev) => { saved = ev.detail.source; });
  doc._roots.push(editor);
  editor.connectedCallback();
  await editor.setEngine(ZenithEmbed.createEngineClient(transport));

  // Switch to Code tab via ArrowRight from Visual tab.
  const visualTab = editor.querySelector('[data-focus-key="tab:visual"]');
  visualTab.dispatchEvent(new FakeEvent("keydown", { key: "ArrowRight", bubbles: true }));
  assert.equal(editor._activeTab, "code");

  const codeArea = editor.querySelector('[data-focus-key="code:textarea"]');
  assert.ok(codeArea);
  codeArea.value = "BROKEN KDL";
  codeArea.dispatchEvent(new FakeEvent("input", { bubbles: true }));
  assert.equal(editor.state.source, "BROKEN KDL", "typed text must be in source immediately");
  await editor.state.waitIdle();
  assert.equal(editor.state.parseFailed, true);
  assert.equal(textarea.value, "BROKEN KDL");
  assert.ok(inputEvents >= 1, "target textarea must receive input event");

  // Fix and press Ctrl+S anywhere inside editor.
  codeArea.value = "zenith version=1 { // typed }";
  codeArea.dispatchEvent(new FakeEvent("input", { bubbles: true }));
  await new Promise((r) => setTimeout(r, 10));
  editor._root.dispatchEvent(new FakeEvent("keydown", { key: "s", ctrlKey: true, bubbles: true }));
  await new Promise((r) => setTimeout(r, 20));
  assert.equal(saved, "zenith version=1 { // typed }");
});

test("ELEMENT: edit text, bind data-ref, undo by key, refused edit error, and readonly mode", async () => {
  const { ZenithEmbed, EditorCls, doc } = loadEnv();
  const { transport, calls } = makeEngine();
  const editor = new EditorCls("zenith-editor", doc);
  doc._roots.push(editor);
  editor.state.source = "zenith version=1 {}";
  editor.connectedCallback();
  await editor.setEngine(ZenithEmbed.createEngineClient(transport));

  const textInp = editor.querySelector('[data-focus-key="text:hero.title:0"]');
  assert.ok(textInp);
  textInp.value = "Edited!";
  textInp.dispatchEvent(new FakeEvent("change", { bubbles: true }));
  await new Promise((r) => setTimeout(r, 10));
  assert.ok(editor.state.source.includes("set_span_text:Edited!"));

  const dataRefInp = editor.querySelector('[data-focus-key="dataref:hero.title:0"]');
  assert.ok(dataRefInp);
  dataRefInp.value = "subscriber.first";
  dataRefInp.dispatchEvent(new FakeEvent("change", { bubbles: true }));
  await new Promise((r) => setTimeout(r, 10));
  assert.ok(calls.some((c) => c.method === "apply" && c.params.ops[0].op === "set_span_data_ref"));

  // Undo by Ctrl+Z key.
  editor._root.dispatchEvent(new FakeEvent("keydown", { key: "z", ctrlKey: true, bubbles: true }));
  await new Promise((r) => setTimeout(r, 10));
  assert.ok(editor.state.source.includes("set_span_text:Edited!"));

  // Refused edit surfaces error on the block.
  const refused = await editor.state.applyOps([{ op: "refuse_me", node: "hero.title" }]);
  assert.equal(refused.ok, false);
  editor._render();
  assert.ok(editor.state.blockErrors.get("hero.title").includes("refused by engine"));

  // Readonly mode hides editable inputs and makes Code tab readonly.
  editor.setAttribute("permission", "readonly");
  assert.equal(editor.querySelector('[data-focus-key="text:hero.title:0"]'), null);
  editor._activeTab = "code";
  editor._render();
  const roCode = editor.querySelector('[data-focus-key="code:textarea"]');
  assert.equal(roCode.getAttribute("readonly"), "readonly");
});

test("Review 2 (Points 2-5, 10, 12): slow code debounce, flush on save, paste at caret, draft preservation, parse lock, unified undo, unique instance ids", async () => {
  const { ZenithEmbed, EditorCls, doc } = loadEnv();
  let parseCount = 0;
  let lastSaved = null;
  let currentSource = "initial";
  const engine = ZenithEmbed.createEngineClient(async (req) => {
    if (req.method === "parse") {
      parseCount++;
      await new Promise((r) => setTimeout(r, 40));
      if (String(req.params.source).includes("BROKEN")) {
        return { ok: false, id: req.id, error: { code: "parse.error", message: "syntax error" } };
      }
      return {
        ok: true,
        id: req.id,
        result: {
          blocks: [
            { id: "h1", kind: "text", editable: true, spans: [{ index: 0, text: "Hello world", data_ref: null, link: null, link_ref: null }], children: [] },
          ],
          tokens: [],
          diagnostics: [],
        },
      };
    }
    if (req.method === "apply") {
      const op = req.params.ops[0];
      currentSource = op.text || currentSource;
      return {
        ok: true,
        id: req.id,
        result: {
          source: currentSource,
          reformatted: false,
          blocks: [
            { id: "h1", kind: "text", editable: true, spans: [{ index: 0, text: currentSource, data_ref: null, link: null, link_ref: null }], children: [] },
          ],
          diagnostics: [],
        },
      };
    }
    return { ok: true, id: req.id, result: {} };
  });

  const ed1 = new EditorCls("zenith-editor", doc);
  const ed2 = new EditorCls("zenith-editor", doc);
  ed1.addEventListener("zenith-save", (ev) => { lastSaved = ev.detail.source; });
  ed1.connectedCallback();
  ed2.connectedCallback();
  ed1.state.source = "initial";
  ed1.state.history = ["initial"];
  ed2.state.source = "initial";
  ed2.state.history = ["initial"];
  await ed1.setEngine(engine);
  await ed2.setEngine(engine);

  // Point 12: two editors on the same page must have unique tab & panel ids.
  const t1 = ed1.querySelector('[role="tab"]');
  const t2 = ed2.querySelector('[role="tab"]');
  assert.ok(t1.getAttribute("id") && t2.getAttribute("id"));
  assert.notEqual(t1.getAttribute("id"), t2.getAttribute("id"));

  // Point 2: type 3x in Code tab, immediate state.source + only 1 debounced parse on save.
  ed1._activeTab = "code";
  ed1._render();
  parseCount = 0;
  const codeArea = ed1.querySelector('[data-focus-key="code:textarea"]');
  codeArea.value = "step-1";
  codeArea.dispatchEvent(new FakeEvent("input", { bubbles: true }));
  codeArea.value = "step-2";
  codeArea.dispatchEvent(new FakeEvent("input", { bubbles: true }));
  codeArea.value = "step-3-final";
  codeArea.dispatchEvent(new FakeEvent("input", { bubbles: true }));
  assert.equal(ed1.state.source, "step-3-final");
  await ed1.save();
  assert.equal(lastSaved, "step-3-final");
  assert.equal(parseCount, 1);

  // Point 10: unified Ctrl+Z in Code tab restores prior source across renders.
  ed1._root.dispatchEvent(new FakeEvent("keydown", { key: "z", ctrlKey: true, bubbles: true }));
  await new Promise((r) => setTimeout(r, 15));
  assert.equal(ed1.state.source, "initial");

  // Point 5: broken source locks visual tab and refuses visual ops.
  await ed1.state.setCodeSource("BROKEN {{", { debounceMs: 0 });
  assert.equal(ed1.state.parseFailed, true);
  ed1._activeTab = "visual";
  ed1._render();
  assert.equal(ed1.querySelector('[data-focus-key="text:h1:0"]'), null);
  const lockedRes = await ed1.state.setSpanText("h1", 0, "nope");
  assert.equal(lockedRes.ok, false);
  assert.equal(lockedRes.error.code, "parse.locked");

  // Restore valid doc for Points 3 & 4.
  await ed1.state.setCodeSource("valid", { debounceMs: 0 });
  ed1._render();

  // Point 4: uncommitted visual draft survives re-render / arriving preview.
  const inp = ed1.querySelector('[data-focus-key="text:h1:0"]');
  inp.value = "half-typed";
  inp.selectionStart = 4;
  inp.selectionEnd = 4;
  inp.dispatchEvent(new FakeEvent("input", { bubbles: true }));
  ed1._render();
  const inpAfter = ed1.querySelector('[data-focus-key="text:h1:0"]');
  assert.equal(inpAfter.value, "half-typed");

  // Point 3: paste inserts at caret (not replacing whole field) and commits.
  inpAfter.value = "Hello world";
  inpAfter.selectionStart = 6;
  inpAfter.selectionEnd = 6;
  const pasteEv = new FakeEvent("paste", { bubbles: true, cancelable: true });
  pasteEv.clipboardData = { getData: () => "dear " };
  inpAfter.dispatchEvent(pasteEv);
  await new Promise((r) => setTimeout(r, 15));
  assert.equal(ed1.state.source, "Hello dear world");

  // Point 3: save flushes uncommitted visual draft without requiring blur/change.
  const inpSave = ed1.querySelector('[data-focus-key="text:h1:0"]');
  inpSave.value = "flushed-on-save";
  inpSave.dispatchEvent(new FakeEvent("input", { bubbles: true }));
  await ed1.save();
  assert.equal(lastSaved, "flushed-on-save");
});
