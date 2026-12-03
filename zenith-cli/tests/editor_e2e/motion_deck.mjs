// Headless Chromium E2E test for Zenith's zero-dependency offline HTML motion
// deck (`--html`) and Browser Editor Present Mode (`zenith edit`).
//
// Run:
//   ZENITH_E2E_ZENITH=<path/to/zenith> \
//   ZENITH_E2E_CHROMIUM=<path/to/chrome> \
//   ZENITH_E2E_NO_SANDBOX=1 \
//   node zenith-cli/tests/editor_e2e/motion_deck.mjs

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdtempSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { Browser } from "./cdp.js";
import { ready } from "./helpers.js";
import { startServer } from "./native_host.js";

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, "../../..");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function onPath(names) {
  for (const dir of (process.env.PATH ?? "").split(path.delimiter).filter(Boolean)) {
    for (const name of names) {
      const file = path.join(dir, name);
      if (existsSync(file) && statSync(file).isFile()) return file;
    }
  }
  return null;
}

function findChromium() {
  const found =
    process.env.ZENITH_E2E_CHROMIUM ||
    onPath(["chromium", "chromium-browser", "google-chrome", "google-chrome-stable"]);
  if (!found) {
    throw new Error("no Chromium found: set ZENITH_E2E_CHROMIUM or put chromium on PATH");
  }
  return found;
}

function findZenith() {
  const env = process.env.ZENITH_E2E_ZENITH;
  if (env) {
    if (!existsSync(env)) throw new Error(`ZENITH_E2E_ZENITH does not exist: ${env}`);
    return env;
  }
  const found = [
    path.join(repo, "target/release/zenith"),
    path.join(repo, "target/debug/zenith"),
  ].find((c) => existsSync(c));
  if (!found) {
    throw new Error("no zenith binary found: build zenith or set ZENITH_E2E_ZENITH");
  }
  return found;
}

async function main() {
  const zenith = findZenith();
  const chromium = findChromium();
  const showcase = path.join(repo, "examples/motion_showcase.zen");
  assert.ok(existsSync(showcase), `missing ${showcase}`);

  const work = mkdtempSync(path.join(tmpdir(), "zenith-motion-e2e-"));
  const deckHtml = path.join(work, "deck.html");
  const copyDoc = path.join(work, "motion_showcase.zen");
  copyFileSync(showcase, copyDoc);

  let browser;
  let server;
  try {
    // 1. Export standalone offline HTML deck via CLI.
    execFileSync(zenith, ["render", showcase, "--html", deckHtml], {
      stdio: ["ignore", "pipe", "pipe"],
    });
    assert.ok(existsSync(deckHtml), "zenith render --html did not write deck.html");

    browser = await Browser.launch(chromium);

    // 2. Test standalone offline deck.html in headless Chromium.
    const page = await browser.newPage();
    await page.viewport(1280, 720);

    const externalRequests = [];
    await page.send("Network.enable");
    browser.on(page.sessionId, "Network.requestWillBeSent", (params) => {
      const url = params.request?.url ?? "";
      if (/^https?:/i.test(url)) externalRequests.push(url);
    });

    await page.goto(pathToFileURL(deckHtml).href);
    await page.waitFor("!!document.querySelector('#zen-counter')", "#zen-counter");

    const initialCounter = await page.eval("document.querySelector('#zen-counter').textContent.trim()");
    assert.ok(initialCounter.startsWith("1 /"), `unexpected initial counter: ${initialCounter}`);

    // Step forward through slide 1 build steps and cross into slide 2 (morph transition).
    for (let i = 0; i < 4; i++) {
      await page.key("ArrowRight");
      await sleep(80);
    }

    const slide2Index = await page.eval(`(() => {
      const slides = [...document.querySelectorAll('.zen-slide')];
      return slides.findIndex((s) => s.classList.contains('is-active'));
    })()`);
    assert.ok(slide2Index >= 1, `expected to advance to slide 2, got index ${slide2Index}`);

    // Rapid double-click spring interruption check.
    await page.key("ArrowRight");
    await sleep(30);
    await page.key("ArrowRight");
    await sleep(120);

    // Reverse step all the way back to slide 1 step 0.
    for (let i = 0; i < 8; i++) {
      await page.key("ArrowLeft");
      await sleep(40);
    }

    const backSlideIndex = await page.eval(`(() => {
      const slides = [...document.querySelectorAll('.zen-slide')];
      return slides.findIndex((s) => s.classList.contains('is-active'));
    })()`);
    assert.equal(backSlideIndex, 0, "reverse stepping must return to slide 1");
    assert.deepEqual(externalRequests, [], `offline deck made external requests: ${externalRequests}`);
    assert.deepEqual(page.errors, [], `deck.html console/runtime errors: ${page.errors.join("; ")}`);

    // 3. Test Browser Editor Present Mode (`zenith edit`).
    server = await startServer(zenith, copyDoc);
    const editorPage = await browser.newPage();
    await editorPage.viewport(1440, 900);
    await editorPage.goto(server.url);
    await ready(editorPage);

    await editorPage.waitFor("!!document.querySelector('#present-btn')", "#present-btn");
    const presentBtn = await editorPage.center("#present-btn");
    await editorPage.click(presentBtn.x, presentBtn.y);

    await editorPage.waitFor(
      "document.querySelector('#present-dlg')?.hasAttribute('open') && (document.querySelector('#present-frame')?.srcdoc?.length ?? 0) > 100",
      "Present Mode dialog open with srcdoc",
    );

    const sandboxAttr = await editorPage.eval("document.querySelector('#present-frame').getAttribute('sandbox')");
    assert.equal(sandboxAttr, "allow-scripts", "Present Mode iframe must be sandboxed to allow-scripts");

    // Wait for sandboxed iframe load, focus it, and press Escape to exercise
    // the deck.html -> postMessage({ type: 'zenith-present-exit' }) -> dialog close path.
    await sleep(350);
    const frameCenter = await editorPage.center("#present-frame");
    await editorPage.click(frameCenter.x, frameCenter.y);
    await sleep(100);
    await editorPage.key("Escape");
    await editorPage.waitFor(
      "!document.querySelector('#present-dlg')?.hasAttribute('open')",
      "Present Mode dialog closed on Escape",
      5000,
    );
    assert.deepEqual(editorPage.errors, [], `editor Present Mode errors: ${editorPage.errors.join("; ")}`);

    console.log("PASS: offline HTML motion deck + Present Mode E2E checks green.");
  } finally {
    if (server) await server.stop().catch(() => {});
    if (browser) await browser.close().catch(() => {});
    rmSync(work, { recursive: true, force: true });
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
