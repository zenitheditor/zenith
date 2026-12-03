// Full-viewport Present Mode overlay: renders the exact HTML deck returned by
// `doc.export { format: "html" }` inside a sandboxed iframe so editor preview
// and `zenith render --html` share one deterministic runtime.

import { byId } from "../util/dom.js";

function decodeUtf8Base64(b64) {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return new TextDecoder("utf-8").decode(bytes);
}

export class PresentDialog {
  constructor(app) {
    this.app = app;
    this.dlg = byId("present-dlg");
    this.frame = byId("present-frame");
    this.busy = false;
    this.bind();
  }

  bind() {
    if (!this.dlg) return;
    byId("present-close")?.addEventListener("click", () => this.close());
    this.dlg.addEventListener("close", () => {
      if (this.frame) this.frame.srcdoc = "";
    });
    window.addEventListener("message", (ev) => {
      if (this.dlg?.open && ev.source === this.frame?.contentWindow && ev.data?.type === "zenith-present-exit") {
        this.close();
      }
    });
  }

  close() {
    if (this.dlg?.open) this.dlg.close();
  }

  async open() {
    if (!this.dlg || !this.frame || this.busy) return;
    if (!this.app.valid || this.app.stale) {
      this.app.notices.toast("Fix document errors before presenting.", "warning");
      return;
    }
    this.busy = true;
    try {
      let html = null;
      await this.app.intents.run(() =>
        this.app.sync.exclusive(async () => {
          if (!(await this.app.sync.flushNow())) {
            throw new Error("Sync editor text before presenting.");
          }
          const env = await this.app.engine.run("doc.export", { format: "html" });
          if (!env.ok) throw new Error(env.error?.message || "HTML export failed.");
          html = decodeUtf8Base64(env.result.base64);
        }),
      );
      if (html === null) return;
      this.frame.srcdoc = html;
      if (!this.dlg.open) this.dlg.showModal();
      this.frame.addEventListener(
        "load",
        () => {
          this.frame.contentWindow?.focus();
        },
        { once: true },
      );
    } catch (err) {
      this.app.notices.error("doc.export", { code: "present.failed", message: err.message });
    } finally {
      this.busy = false;
    }
  }
}
