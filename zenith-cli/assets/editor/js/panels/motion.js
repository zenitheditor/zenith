// Motion Inspector sections (page transition, speaker notes, clickable Step
// Strip, and per-node preset/step controls). Uses named easing presets only.

import { h } from "../util/dom.js";

const TRANSITIONS = [
  ["", "None"],
  ["fade", "Fade"],
  ["slide", "Slide"],
  ["morph", "Morph"],
];

const EASINGS = [
  ["ease-out", "Ease out"],
  ["snappy", "Snappy spring"],
  ["gentle", "Gentle spring"],
  ["bouncy", "Bouncy spring"],
  ["linear", "Linear"],
];

const PRESETS = [
  ["fade", "Fade in"],
  ["fade-up", "Fade up"],
  ["fade-down", "Fade down"],
  ["fade-left", "Fade left"],
  ["fade-right", "Fade right"],
  ["scale-in", "Scale in"],
  ["pop", "Pop"],
  ["draw", "Draw path"],
  ["write", "Write text"],
  ["fade-out", "Fade out"],
  ["scale-out", "Scale out"],
  ["pulse", "Pulse"],
];

function inferEasingName(item) {
  if (!item) return "ease-out";
  if (item.spring) {
    const k = item.spring.stiffness;
    const d = item.spring.damping;
    if (k >= 250 && d >= 24) return "snappy";
    if (d <= 16) return "bouncy";
    return "gentle";
  }
  if (item.css_easing === "linear") return "linear";
  return "ease-out";
}

function inferPresetName(cue) {
  if (!cue) return "fade-up";
  if (cue.is_exit) return cue.to?.scale < 0.99 ? "scale-out" : "fade-out";
  if (!cue.is_entrance) return "pulse";
  if (cue.from?.ty > 1) return "fade-up";
  if (cue.from?.ty < -1) return "fade-down";
  if (cue.from?.tx > 1) return "fade-left";
  if (cue.from?.tx < -1) return "fade-right";
  if (cue.from?.scale < 0.85) return "pop";
  if (cue.from?.scale < 0.99) return "scale-in";
  return "fade";
}

/** Page-level Motion section: transition, duration, easing, speaker notes, and Step Strip. */
export function renderPageMotionSection(motionInfo, pageId, hooks) {
  if (!hooks.setPageTransition && !hooks.setPageNotes) return null;
  const tr = motionInfo?.transition ?? null;
  const curKind = tr?.kind ?? "";
  const curDur = tr?.duration_ms ? Math.round(tr.duration_ms) : 450;
  const curEase = inferEasingName(tr);

  const kindSel = h(
    "select",
    {
      class: "edit-input",
      "aria-label": "Slide transition",
      dataset: { field: "motion-transition" },
    },
    ...TRANSITIONS.map(([v, label]) => h("option", { value: v, text: label, selected: v === curKind })),
  );

  const easeSel = h(
    "select",
    {
      class: "edit-input",
      "aria-label": "Transition easing preset",
      dataset: { field: "motion-tr-easing" },
    },
    ...EASINGS.map(([v, label]) => h("option", { value: v, text: label, selected: v === curEase })),
  );

  const durIn = h("input", {
    class: "edit-input",
    type: "number",
    min: "50",
    max: "5000",
    step: "50",
    value: String(curDur),
    "aria-label": "Transition duration in ms",
    dataset: { field: "motion-tr-dur" },
  });

  const commitTransition = () => {
    const kind = kindSel.value;
    if (!kind) {
      hooks.setPageTransition?.(pageId, { kind: null });
      return;
    }
    const ms = Math.max(50, Math.min(5000, Math.round(Number(durIn.value) || 450)));
    durIn.value = String(ms);
    hooks.setPageTransition?.(pageId, { kind, duration_ms: ms, easing: easeSel.value });
  };

  kindSel.addEventListener("change", commitTransition);
  easeSel.addEventListener("change", () => {
    if (kindSel.value) commitTransition();
  });
  durIn.addEventListener("change", () => {
    if (kindSel.value) commitTransition();
  });

  const notesArea = h("textarea", {
    class: "edit-text motion-notes",
    rows: "3",
    placeholder: "Speaker notes for this slide…",
    "aria-label": "Slide speaker notes",
    dataset: { field: "motion-notes" },
    value: motionInfo?.notes ?? "",
    onchange: () => {
      const val = notesArea.value.trim();
      hooks.setPageNotes?.(pageId, val ? notesArea.value : null);
    },
  });
  notesArea.value = motionInfo?.notes ?? "";

  const cues = motionInfo?.cues ?? [];
  const byStep = new Map();
  for (const cue of cues) {
    const list = byStep.get(cue.step) ?? [];
    list.push(cue);
    byStep.set(cue.step, list);
  }
  const steps = [...byStep.keys()].sort((a, b) => a - b);

  const stepStrip = steps.length
    ? h(
        "div",
        { class: "step-strip", role: "list", "aria-label": "Build steps" },
        steps.map((step) =>
          h(
            "div",
            { class: "step-row", role: "listitem" },
            h("span", { class: "step-badge", text: `Step ${step}` }),
            h(
              "div",
              { class: "step-chips" },
              byStep.get(step).map((cue) =>
                h("button", {
                  type: "button",
                  class: "step-chip",
                  text: cue.node_id,
                  title: `Select ${cue.node_id} (step ${step})`,
                  onclick: () => hooks.selectNode?.(cue.node_id),
                }),
              ),
            ),
          ),
        ),
      )
    : h("p", { class: "insp-note", text: "No build steps yet. Select a layer to animate it." });

  return h(
    "section",
    { class: "insp-sec" },
    h("h3", { text: "Motion" }),
    h("div", { class: "shared-row" }, h("span", { class: "edit-label", text: "Transition" }), kindSel),
    curKind
      ? [
          h("div", { class: "shared-row" }, h("span", { class: "edit-label", text: "Duration" }), durIn),
          h("div", { class: "shared-row" }, h("span", { class: "edit-label", text: "Easing" }), easeSel),
        ]
      : null,
    h("div", { class: "motion-block" }, h("span", { class: "edit-label", text: "Notes" }), notesArea),
    h("div", { class: "motion-block" }, h("span", { class: "edit-label", text: "Steps" }), stepStrip),
  );
}

/** Node-level Motion section: step, preset, easing preset, morph key, and Clear button. */
export function renderNodeMotionSection(motionInfo, nodeId, hooks) {
  if (!hooks.setNodeMotion) return null;
  const cue = (motionInfo?.cues ?? []).find((c) => c.node_id === nodeId) ?? null;
  const authored = (motionInfo?.authored_cues?.[nodeId] ?? [])[0] ?? null;
  const curStep = cue ? String(cue.step) : "";
  const curPreset = authored?.preset || (cue?.draw ? "draw" : cue?.write ? "write" : inferPresetName(cue));
  const curEase = inferEasingName(cue);

  const stepSel = h(
    "select",
    {
      class: "edit-input",
      "aria-label": "Build step",
      dataset: { field: "motion-step" },
    },
    h("option", { value: "", text: "None", selected: curStep === "" }),
    ...[1, 2, 3, 4, 5, 6, 7, 8].map((n) =>
      h("option", { value: String(n), text: `Step ${n}`, selected: curStep === String(n) }),
    ),
  );

  const presetSel = h(
    "select",
    {
      class: "edit-input",
      "aria-label": "Motion preset",
      dataset: { field: "motion-preset" },
    },
    ...PRESETS.map(([v, label]) => h("option", { value: v, text: label, selected: v === curPreset })),
  );

  const easeSel = h(
    "select",
    {
      class: "edit-input",
      "aria-label": "Motion easing preset",
      dataset: { field: "motion-easing" },
    },
    ...EASINGS.map(([v, label]) => h("option", { value: v, text: label, selected: v === curEase })),
  );

  const curMorphKey = motionInfo?.morph_keys?.[nodeId] ?? "";
  const morphIn = h("input", {
    class: "edit-input",
    type: "text",
    value: curMorphKey,
    placeholder: "shared-key",
    "aria-label": "Morph key",
    dataset: { field: "motion-morph" },
  });

  stepSel.addEventListener("change", () => {
    const stepVal = Number(stepSel.value);
    if (!stepVal) {
      hooks.clearNodeMotion?.(nodeId);
      return;
    }
    const patch = { step: stepVal };
    if (!cue) {
      patch.preset = presetSel.value;
      patch.easing = easeSel.value;
    }
    hooks.setNodeMotion(nodeId, patch);
  });
  presetSel.addEventListener("change", () => {
    const stepVal = Number(stepSel.value);
    if (stepVal) hooks.setNodeMotion(nodeId, { step: stepVal, preset: presetSel.value });
  });
  easeSel.addEventListener("change", () => {
    const stepVal = Number(stepSel.value);
    if (stepVal) hooks.setNodeMotion(nodeId, { step: stepVal, easing: easeSel.value });
  });
  morphIn.addEventListener("change", () => {
    hooks.setNodeMotion(nodeId, { morph_key: morphIn.value.trim() });
  });

  return h(
    "section",
    { class: "insp-sec" },
    h("h3", { text: "Motion" }),
    h("div", { class: "shared-row" }, h("span", { class: "edit-label", text: "Step" }), stepSel),
    curStep
      ? [
          h("div", { class: "shared-row" }, h("span", { class: "edit-label", text: "Preset" }), presetSel),
          h("div", { class: "shared-row" }, h("span", { class: "edit-label", text: "Easing" }), easeSel),
        ]
      : null,
    h("div", { class: "shared-row" }, h("span", { class: "edit-label", text: "Morph" }), morphIn),
    cue && hooks.clearNodeMotion
      ? h("button", {
          type: "button",
          class: "align-btn motion-clear-btn",
          text: "Clear motion",
          onclick: () => hooks.clearNodeMotion(nodeId),
        })
      : null,
  );
}
