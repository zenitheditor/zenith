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
