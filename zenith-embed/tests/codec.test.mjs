import test from "node:test";
import assert from "node:assert/strict";
import "../assets/zenith-embed.js";

const core = globalThis.__ZenithEmbedCore;
const api = globalThis.ZenithEmbed;

function wrapCard(body) {
  return `zenith version=1 {\n  project id="proj_1" name="T" mode="email"\n  tokens format="zenith-token-v1" {\n    token id="color.accent" type="color" value="#2563eb"\n    token id="color.border" type="color" value="#e2e8f0"\n  }\n  styles {}\n  document id="d" {\n    page id="p" w=(px)600 h=(px)640 {\n      frame id="card" {\n${body}\n      }\n    }\n  }\n}\n`;
}

test("KDL lexer handles braces in strings, escapes, raw strings, multiline, comments, and slashdash", () => {
  const rawNode = [
    'text id="p_1" { span "braces { } and \\"quote\\"\\\\" }',
    'text id="custom_raw" { span #"raw { "}"# }',
    'text id="custom_ml" { span """\nline { 1 }\nline } 2\n""" }',
    '/* outer /* nested { comment } */ still comment */',
    '/- frame id="disabled" { text id="x" { span "ignored" } }',
    '// trailing line comment with {',
  ].join("\n");
  const parsed = core.parseZenBlocks(wrapCard(rawNode));
  assert.equal(parsed.ok, true);
  assert.equal(parsed.blocks[0].type, "paragraph");
  assert.equal(parsed.blocks[0].text, 'braces { } and "quote"\\');
  assert.equal(parsed.blocks[1].type, "raw");
  assert.match(parsed.blocks[1].source, /#"raw \{ "\}"#/);
  assert.equal(parsed.blocks[2].type, "raw");
  assert.match(parsed.blocks[2].source, /"""/);
  assert.equal(parsed.blocks[3].type, "raw");
  assert.ok(parsed.blocks[3].source.startsWith("/-"));
});

test("lossless round-trip preserves raw blocks byte-for-byte", () => {
  const custom = '        custom_widget id="w1" flag=true { nested "keep { me }" }';
  const src = wrapCard(`        text id="h_1" font-size=(token)"type.h1" font-weight=(token)"weight.bold" fill=(token)"color.ink" { span "Hello" }\n${custom}`);
  const parsed = core.parseZenBlocks(src);
  assert.equal(parsed.ok, true);
  assert.equal(parsed.blocks.length, 2);
  assert.equal(parsed.blocks[1].type, "raw");
  const out = core.emitZen(parsed.blocks, { prefix: parsed.prefix, suffix: parsed.suffix, accent: parsed.accent });
  assert.ok(out.includes(custom.trim()));
});

test("syntax error guard rejects unterminated string, comment, and unbalanced braces", () => {
  assert.equal(core.parseZenBlocks('zenith version=1 { frame id="card" {').ok, false);
  assert.equal(core.parseZenBlocks('zenith version=1 { span "oops }').ok, false);
  assert.equal(core.parseZenBlocks('zenith version=1 { /* outer /* inner */ }').ok, false);
});

test("safeLinkUrl and safeImageUrl enforce strict URL policy", () => {
  assert.equal(core.safeLinkUrl("https://example.com/a"), "https://example.com/a");
  assert.equal(core.safeLinkUrl("mailto:hi@example.com"), "mailto:hi@example.com");
  assert.equal(core.safeLinkUrl("cid:logo"), "cid:logo");
  assert.equal(core.safeLinkUrl("{{cta_url}}"), "{{cta_url}}");
  for (const bad of [
    "http://example.com",
    "javascript:alert(1)",
    "java\tscript:alert(1)",
    "{{a}}javascript:alert(1)",
    "data:text/html,<script>",
    "//evil.com/x",
  ]) {
    assert.equal(core.isValidLinkUrl(bad), false, `link should reject ${JSON.stringify(bad)}`);
    assert.equal(core.safeLinkUrl(bad), "");
    assert.equal(core.isValidImageUrl(bad), false, `image should reject ${JSON.stringify(bad)}`);
    assert.equal(core.safeImageUrl(bad), "");
  }
  assert.equal(core.isValidImageUrl("mailto:hi@example.com"), false);
  assert.equal(core.safeImageUrl("https://cdn.example.com/a.png"), "https://cdn.example.com/a.png");
});

test("HistoryStack coalesces within 400ms, respects maxDepth=100, and guards isComposing", () => {
  const h = new core.HistoryStack(100, 400);
  assert.equal(h.push({ source: "a" }, { key: "k", now: 1000, isComposing: true }), false);
  h.push({ source: "v0" }, { key: "k", now: 1000 });
  h.push({ source: "v1" }, { key: "k", now: 1200 });
  assert.equal(h.undoStack.length, 1);
  assert.equal(h.undoStack[0].source, "v0");
  h.push({ source: "v3" }, { key: "k", now: 1700 });
  assert.equal(h.undoStack.length, 2);
  const undone = h.undo({ source: "v4" });
  assert.equal(undone.source, "v3");
  const redone = h.redo({ source: "v3" });
  assert.equal(redone.source, "v4");

  for (let i = 0; i < 150; i++) h.push({ source: `s${i}` }, { now: 2000 + i * 500 });
  assert.equal(h.undoStack.length, 100);
});

test("lintDocument reports clip limit, unsafe URLs, missing alt, and required variables", () => {
  const issues = core.lintDocument({
    source: 'text id="p_1" { span "hi" }',
    blocks: [
      { type: "button", label: "Go", href: "javascript:alert(1)" },
      { type: "image", asset: "https://example.com/a.png", name: "" },
    ],
    htmlBytes: 110_000,
    clipLimit: 102_400,
    requiredVariables: ["unsubscribe_url"],
  });
  const codes = new Set(issues.map((i) => i.code));
  assert.ok(codes.has("gmail_clip"));
  assert.ok(codes.has("unsafe_url"));
  assert.ok(codes.has("missing_alt"));
  assert.ok(codes.has("missing_var"));
});

test("registerBlock and registerPreset validate plugins safely", () => {
  assert.equal(api.registerBlock(null), false);
  assert.equal(api.registerBlock({ type: "bad" }), false);
  assert.equal(
    api.registerBlock({
      type: "custom-cta",
      label: "Custom CTA",
      fields: [{ key: "label", label: "Label", kind: "text", default: "Go" }],
      toZen: (d, h) => `text id="c_${d._id}" { span "${h.escapeKdl(d.label)}" }`,
    }),
    true,
  );
  const emitted = core.emitZen([{ type: "custom-cta", label: "Try it" }]);
  assert.ok(emitted.includes('text id="c_1" { span "Try it" }'));

  assert.equal(api.registerPreset({ id: "" }), false);
  assert.equal(api.registerPreset({ id: "p1", label: "P1", source: wrapCard("") }), true);
  assert.ok(api.getPresets().some((p) => p.id === "p1"));
});

test("classifyNode handles order-independent image attrs and falls back to raw on extra attrs", () => {
  const img = '        image id="img_1" name="Banner" asset="https://cdn.example.com/b.png"';
  const extra = '        text id="p_1" font-size=(token)"type.body" fill=(token)"color.muted" { span "Click" link="https://example.com" }';
  const extraProp = '        image id="img_2" asset="https://cdn.example.com/a.png" width=(px)100';
  const parsed = core.parseZenBlocks(wrapCard(`${img}\n${extra}\n${extraProp}`));
  assert.equal(parsed.ok, true);
  assert.deepEqual(parsed.blocks[0], { type: "image", asset: "https://cdn.example.com/b.png", name: "Banner" });
  assert.equal(parsed.blocks[1].type, "raw");
  assert.equal(parsed.blocks[1].source, extra);
  assert.equal(parsed.blocks[2].type, "raw");
  assert.equal(parsed.blocks[2].source, extraProp);
});

test("defaultEnvelope allowlists and escapes mode and emits typed tokens", () => {
  const injected = core.emitZen([], { mode: 'email" bad=1' });
  assert.ok(injected.includes('project id="proj_1" name="Document" mode="email"'));
  assert.ok(injected.includes('tokens format="zenith-token-v1"'));
  assert.ok(injected.includes('type="color"'));
  assert.ok(injected.includes('token id="type.h1" type="dimension" value=(px)24'));
});

test("checkUrl rejects empty payloads and C1 controls; unescapeKdl decodes unicode/b/f/slash", () => {
  for (const bad of ["https://", "cid:", "mailto:", "https://example.com/\x80x", "https://example.com/\x9f"]) {
    assert.equal(core.isValidLinkUrl(bad), false, `should reject ${JSON.stringify(bad)}`);
    assert.equal(core.safeLinkUrl(bad), "");
  }
  assert.equal(core.isValidImageUrl("https://"), false);
  assert.equal(core.isValidImageUrl("cid:"), false);
  assert.equal(core.unescapeKdl("a\\u{41}\\u{1F600}\\b\\f\\/b"), "aA\u{1F600}\b\f/b");
});
