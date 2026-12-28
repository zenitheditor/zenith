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
