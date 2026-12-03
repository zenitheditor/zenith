//! Embedded CSS and vanilla JS presenter runtime for single-file HTML decks.
//!
//! Supports deterministic forward/reverse click-step builds, Rust-baked CSS
//! `linear(...)` spring easing with Safari < 17.2 fallback, ~350-byte JS
//! analytical spring interruption on rapid clicks, and `CompiledBox` SVG
//! viewBox FLIP `TransformMorph` transitions.

/// Base stylesheet for aspect-fit slide presentation, overview grid, HUD, and reduced motion.
pub(super) const PRESENTER_CSS: &str = r#"*,*::before,*::after{box-sizing:border-box}
html,body{margin:0;padding:0;width:100%;height:100%;background:#0b0d12;color:#e5e7eb;font-family:system-ui,-apple-system,sans-serif;overflow:hidden;user-select:none}
#zen-stage{position:relative;width:100vw;height:100vh;display:flex;align-items:center;justify-content:center}
.zen-slide{position:absolute;inset:0;display:none;align-items:center;justify-content:center;padding:0}
.zen-slide.is-active{display:flex}
.zen-slide svg{max-width:100vw;max-height:100vh;width:auto;height:auto;display:block;box-shadow:0 12px 48px rgba(0,0,0,.45)}
#zen-hud{position:fixed;right:16px;bottom:14px;display:flex;gap:8px;align-items:center;padding:6px 10px;border-radius:8px;background:rgba(15,18,26,.78);backdrop-filter:blur(8px);font-size:12px;letter-spacing:.02em;opacity:.75;transition:opacity .2s ease;z-index:20}
#zen-hud:hover{opacity:1}
#zen-hud button{appearance:none;border:1px solid rgba(255,255,255,.16);background:rgba(255,255,255,.06);color:#f3f4f6;border-radius:5px;padding:3px 8px;font-size:12px;cursor:pointer}
#zen-hud button:hover{background:rgba(255,255,255,.14)}
body.is-grid #zen-stage{display:grid;grid-template-columns:repeat(auto-fill,minmax(280px,1fr));gap:18px;padding:28px 28px 64px;align-content:start;overflow:auto}
body.is-grid .zen-slide{position:relative;display:flex;border:2px solid transparent;border-radius:8px;overflow:hidden;cursor:pointer;background:#11151e}
body.is-grid .zen-slide.is-active{border-color:#38bdf8}
body.is-grid .zen-slide svg{max-width:100%;max-height:220px;box-shadow:none}
#zen-notes-drawer{position:fixed;left:16px;bottom:56px;max-width:520px;max-height:32vh;overflow:auto;padding:12px 14px;border-radius:8px;background:rgba(15,18,26,.92);border:1px solid rgba(255,255,255,.14);font-size:13px;line-height:1.45;white-space:pre-wrap;display:none;z-index:25}
body.show-notes #zen-notes-drawer{display:block}
@media (prefers-reduced-motion:reduce){*{animation-duration:0.001ms!important;transition-duration:0.001ms!important}}"#;

/// Zero-dependency vanilla JS presenter controller with deterministic reverse-step,
/// baked CSS `linear(...)` springs, mid-flight JS spring interruption, and viewBox FLIP Morph.
pub(super) const PRESENTER_JS: &str = r#"(function(){
  const slides = Array.from(document.querySelectorAll('.zen-slide'));
  const total = slides.length;
  if (!total) return;
  const counter = document.getElementById('zen-counter');
  const notesEl = document.getElementById('zen-notes-drawer');
  const metaEl = document.getElementById('zen-deck-meta');
  const meta = metaEl ? JSON.parse(metaEl.textContent || '{}') : {};
  const motions = Array.isArray(meta.motion) ? meta.motion : [];
  const reducedMotion = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const supportsLinear = typeof CSS !== 'undefined' && CSS.supports && CSS.supports('animation-timing-function', 'linear(0, 1)');
  const channel = typeof BroadcastChannel === 'function' ? new BroadcastChannel('zenith-presenter') : null;
  let index = 0;
  let step = 0;
  let timer = null;
  const activeAnims = new Map();

  function slideMotion(i) { return motions[i] || null; }
  function maxStep(i) { const m = slideMotion(i); return m && typeof m.max_step === 'number' ? m.max_step : 0; }
  function pickEasing(item) { return supportsLinear ? item.css_easing : item.fallback_easing; }

  function poseTransform(p) {
    if (!p) return 'none';
    const parts = [];
    if (p.tx || p.ty) parts.push('translate(' + (p.tx || 0) + 'px,' + (p.ty || 0) + 'px)');
    if (p.rotate_deg) parts.push('rotate(' + p.rotate_deg + 'deg)');
    if (p.scale !== undefined && p.scale !== 1) parts.push('scale(' + p.scale + ')');
    return parts.length ? parts.join(' ') : 'none';
  }

  function findNode(slideEl, id) {
    const groups = slideEl.querySelectorAll('[data-zen-id]');
    for (let i = 0; i < groups.length; i++) {
      if (groups[i].getAttribute('data-zen-id') === id) return groups[i];
    }
    return null;
  }

  function cancelNodeAnim(el) {
    const prev = activeAnims.get(el);
    if (prev) {
      if (prev.raf) cancelAnimationFrame(prev.raf);
      if (prev.waapi) prev.waapi.cancel();
      activeAnims.delete(el);
      return prev;
    }
    return null;
  }

  // Analytical damped spring evaluator for mid-flight click interruption (inherits x, v).
  function runSpringInterrupt(el, sp, fromPose, toPose, initProg, initVel) {
    const k = sp.stiffness, c = sp.damping, m = sp.mass;
    const w0 = Math.sqrt(k / m), z = c / (2 * Math.sqrt(k * m));
    const y0 = initProg - 1, v0 = initVel;
    const t0 = performance.now();
    const rec = { raf: 0, prog: initProg, vel: initVel, from: fromPose, to: toPose };
    function tick(now) {
      const t = Math.max(0, (now - t0) / 1000);
      let y, dy;
      if (z < 1) {
        const wd = w0 * Math.sqrt(1 - z * z), d = Math.exp(-z * w0 * t);
        const co = Math.cos(wd * t), si = Math.sin(wd * t) / wd;
        y = d * (y0 * co + (v0 + z * w0 * y0) * si);
        dy = d * (v0 * co - (z * w0 * v0 + w0 * w0 * y0) * si);
      } else {
        const d = Math.exp(-w0 * t);
        y = d * (y0 + (v0 + w0 * y0) * t);
        dy = d * (v0 - (w0 * v0 + w0 * w0 * y0) * t);
      }
      const p = 1 + y;
      rec.prog = p; rec.vel = dy;
      const lerp = function(a, b){ return a + (b - a) * p; };
      const cur = {
        tx: lerp(fromPose.tx, toPose.tx),
        ty: lerp(fromPose.ty, toPose.ty),
        scale: Math.max(0.01, lerp(fromPose.scale, toPose.scale)),
        rotate_deg: lerp(fromPose.rotate_deg, toPose.rotate_deg),
        opacity: Math.max(0, Math.min(1, lerp(fromPose.opacity, toPose.opacity)))
      };
      el.style.transform = poseTransform(cur);
      el.style.opacity = String(cur.opacity);
      if (Math.abs(y) < 1e-3 && Math.abs(dy) / w0 < 1e-3) {
        el.style.transform = poseTransform(toPose);
        el.style.opacity = String(Math.max(0, Math.min(1, toPose.opacity)));
        activeAnims.delete(el);
      } else {
        rec.raf = requestAnimationFrame(tick);
      }
    }
    activeAnims.set(el, rec);
    rec.raf = requestAnimationFrame(tick);
  }

  function parseLineSet(spec) {
    const out = new Set();
    if (!spec) return out;
    String(spec).split(',').forEach(function(part) {
      const m = /^(\d+)(?:-(\d+))?$/.exec(part.trim());
      if (!m) return;
      const a = parseInt(m[1], 10);
      const b = m[2] ? parseInt(m[2], 10) : a;
      for (let k = Math.min(a, b); k <= Math.max(a, b); k++) out.add(k);
    });
    return out;
  }

  function applyDrawState(el, revealed, animate, cue) {
    const shapes = el.querySelectorAll('path,line,polyline,polygon,rect,ellipse,circle');
    if (!shapes.length) {
      el.style.visibility = revealed ? 'visible' : 'hidden';
      return;
    }
    el.style.visibility = revealed || animate ? 'visible' : 'hidden';
    shapes.forEach(function(sh) {
      let len = 0;
      try { len = typeof sh.getTotalLength === 'function' ? sh.getTotalLength() : 0; } catch(_) { len = 0; }
      if (!(len > 0)) return;
      if (!revealed && !animate) {
        sh.style.strokeDasharray = String(len);
        sh.style.strokeDashoffset = String(len);
        sh.style.visibility = 'hidden';
      } else if (animate && !reducedMotion && typeof sh.animate === 'function') {
        sh.style.strokeDasharray = String(len);
        sh.style.strokeDashoffset = '0';
        sh.style.visibility = 'visible';
        sh.animate(
          [{ strokeDashoffset: len, visibility: 'visible' }, { strokeDashoffset: 0, visibility: 'visible' }],
          { duration: Math.max(1, cue.duration_ms), delay: Math.max(0, cue.delay_ms), easing: pickEasing(cue), fill: 'both' }
        );
      } else {
        sh.style.strokeDasharray = '';
        sh.style.strokeDashoffset = '';
        sh.style.visibility = 'visible';
      }
    });
  }

  function applyCodeLines(el, linesSpec) {
    const rows = Array.from(el.querySelectorAll('text'));
    if (!rows.length) return;
    if (!linesSpec) {
      rows.forEach(function(r){ r.style.opacity = ''; });
      return;
    }
    const keep = parseLineSet(linesSpec);
    rows.forEach(function(r, idx) {
      r.style.opacity = keep.has(idx + 1) ? '1' : '0.28';
    });
  }

  function applyChartSeries(el, seriesSpec, revealed) {
    if (!seriesSpec) return;
    const kids = Array.from(el.children);
    kids.forEach(function(ch, idx) {
      if (seriesSpec === 'all' || String(idx) === String(seriesSpec)) {
        ch.style.opacity = revealed ? '1' : '0';
      }
    });
  }

  function applyCamera(slideEl, m, targetStep, animateStep) {
    const svg = slideEl.querySelector('svg');
    if (!svg) return;
    const cams = m && Array.isArray(m.cameras) ? m.cameras : [];
    if (!cams.length) {
      svg.style.transform = '';
      svg.style.transformOrigin = '';
      return;
    }
    let activeCam = null;
    cams.forEach(function(c) { if (c.step <= targetStep) activeCam = c; });
    const targetT = activeCam
      ? ('scale(' + activeCam.zoom + ') translate(' + activeCam.tx + 'px,' + activeCam.ty + 'px)')
      : 'none';
    svg.style.transformOrigin = '50% 50%';
    if (animateStep > 0 && activeCam && activeCam.step === animateStep && !reducedMotion && typeof svg.animate === 'function') {
      const prevT = svg.style.transform || 'none';
      svg.style.transform = targetT;
      svg.animate([{ transform: prevT }, { transform: targetT }], {
        duration: Math.max(1, activeCam.duration_ms || 450),
        easing: pickEasing(activeCam),
        fill: 'none'
      });
    } else {
      svg.style.transform = targetT === 'none' ? '' : targetT;
    }
  }

  function evalMorphPathD(contours, t) {
    let d = '';
    for (let ci = 0; ci < contours.length; ci++) {
      const c = contours[ci];
      const cx = c.centroid_from[0] + (c.centroid_to[0] - c.centroid_from[0]) * t;
      const cy = c.centroid_from[1] + (c.centroid_to[1] - c.centroid_from[1]) * t;
      const ang = c.rotation_rad * t;
      const sf = c.scale_from !== undefined ? c.scale_from : 1;
      const st = c.scale_to !== undefined ? c.scale_to : 1;
      const sc = Math.max(0, sf + (st - sf) * t);
      const co = Math.cos(ang), si = Math.sin(ang);
      const a = c.from_local, b = c.to_local_aligned;
      const n = Math.floor(Math.min(a.length, b.length) / 8);
      for (let i = 0; i < n; i++) {
        const o = i * 8;
        const pts = [];
        for (let k = 0; k < 4; k++) {
          const lx = a[o + k * 2] + (b[o + k * 2] - a[o + k * 2]) * t;
          const ly = a[o + k * 2 + 1] + (b[o + k * 2 + 1] - a[o + k * 2 + 1]) * t;
          pts.push(cx + sc * (lx * co - ly * si), cy + sc * (lx * si + ly * co));
        }
        if (i === 0) d += 'M' + pts[0].toFixed(2) + ' ' + pts[1].toFixed(2);
        d += 'C' + pts[2].toFixed(2) + ' ' + pts[3].toFixed(2) + ' ' + pts[4].toFixed(2) + ' ' + pts[5].toFixed(2) + ' ' + pts[6].toFixed(2) + ' ' + pts[7].toFixed(2);
      }
      if (c.closed) d += 'Z';
    }
    return d;
  }

  function runGeometryMorph(slideEl, gm) {
    const el = findNode(slideEl, gm.to_node_id);
    if (!el || !Array.isArray(gm.contours) || !gm.contours.length) return;
    const paths = Array.from(el.querySelectorAll('path'));
    if (!paths.length) return;
    const dur = Math.max(1, gm.duration_ms || 450);
    const t0 = performance.now();
    function tick(now) {
      const raw = Math.min(1, Math.max(0, (now - t0) / dur));
      const eased = 1 - Math.pow(1 - raw, 3);
      const d = evalMorphPathD(gm.contours, eased);
      paths.forEach(function(p){ p.setAttribute('d', d); });
      if (raw < 1) requestAnimationFrame(tick);
    }
    requestAnimationFrame(tick);
  }

  function applyStepState(slideEl, m, targetStep, animateStep) {
    applyCamera(slideEl, m, targetStep, animateStep);
    if (!m || !Array.isArray(m.cues) || !m.cues.length) return;
    const settled = new Map();
    m.cues.forEach(function(cue) {
      if (cue.draw || cue.write) {
        const el = findNode(slideEl, cue.node_id);
        if (el) applyDrawState(el, cue.step <= targetStep && cue.step !== animateStep, false, cue);
      }
      if (cue.lines) {
        const el = findNode(slideEl, cue.node_id);
        if (el) applyCodeLines(el, cue.step <= targetStep ? cue.lines : null);
      }
      if (cue.series) {
        const el = findNode(slideEl, cue.node_id);
        if (el) applyChartSeries(el, cue.series, cue.step <= targetStep);
      }
      if (cue.is_entrance && !cue.draw && !cue.write && !settled.has(cue.node_id)) {
        settled.set(cue.node_id, cue.from);
      }
    });
    m.cues.forEach(function(cue) {
      if (!cue.draw && !cue.write && cue.step <= targetStep && cue.step !== animateStep) {
        settled.set(cue.node_id, cue.to);
      }
    });
    settled.forEach(function(pose, nodeId) {
      const el = findNode(slideEl, nodeId);
      if (!el) return;
      cancelNodeAnim(el);
      el.style.transform = poseTransform(pose);
      el.style.opacity = String(Math.max(0, Math.min(1, pose.opacity)));
    });
    if (animateStep > 0 && !reducedMotion) {
      m.cues.forEach(function(cue) {
        if (cue.step !== animateStep) return;
        const el = findNode(slideEl, cue.node_id);
        if (!el) return;
        if (cue.draw || cue.write) {
          applyDrawState(el, true, true, cue);
          return;
        }
        if (Array.isArray(cue.follow_samples) && cue.follow_samples.length >= 2 && typeof el.animate === 'function') {
          const frames = cue.follow_samples.map(function(pt) {
            return { transform: 'translate(' + pt[0] + 'px,' + pt[1] + 'px) rotate(' + pt[2] + 'deg)' };
          });
          const last = frames[frames.length - 1];
          el.style.transform = last.transform;
          el.animate(frames, { duration: Math.max(1, cue.duration_ms), delay: Math.max(0, cue.delay_ms), easing: pickEasing(cue), fill: 'both' });
          return;
        }
        const prev = cancelNodeAnim(el);
        if (prev && cue.spring) {
          runSpringInterrupt(el, cue.spring, cue.from, cue.to, prev.prog || 0, prev.vel || 0);
          return;
        }
        el.style.transform = poseTransform(cue.to);
        el.style.opacity = String(Math.max(0, Math.min(1, cue.to.opacity)));
        if (typeof el.animate === 'function') {
          const wa = el.animate(
            [
              { transform: poseTransform(cue.from), opacity: Math.max(0, Math.min(1, cue.from.opacity)) },
              { transform: poseTransform(cue.to), opacity: Math.max(0, Math.min(1, cue.to.opacity)) }
            ],
            { duration: Math.max(1, cue.duration_ms), delay: Math.max(0, cue.delay_ms), easing: pickEasing(cue), fill: 'both' }
          );
          const rec = { waapi: wa, prog: 0.5, vel: 0 };
          wa.onfinish = function(){ activeAnims.delete(el); };
          activeAnims.set(el, rec);
        }
      });
    }
  }

  function runSlideTransition(slideEl, m, dir) {
    if (reducedMotion || !m || !m.transition) return;
    const tr = m.transition;
    const dur = Math.max(1, tr.duration_ms || 320);
    const easing = pickEasing(tr);
    if (tr.kind === 'morph') {
      if (Array.isArray(m.geometry_morphs) && m.geometry_morphs.length) {
        m.geometry_morphs.forEach(function(gm) { runGeometryMorph(slideEl, gm); });
      }
      if (Array.isArray(m.morphs) && m.morphs.length) {
        const geomIds = new Set((m.geometry_morphs || []).map(function(g){ return g.to_node_id; }));
        m.morphs.forEach(function(mp) {
          if (geomIds.has(mp.to_id)) return;
          const el = findNode(slideEl, mp.to_id);
          if (!el || typeof el.animate !== 'function') return;
          const fromT = 'translate(' + mp.cx + 'px,' + mp.cy + 'px) translate(' + mp.dx + 'px,' + mp.dy + 'px) scale(' + mp.sx + ',' + mp.sy + ') translate(' + (-mp.cx) + 'px,' + (-mp.cy) + 'px)';
          el.animate([{ transform: fromT }, { transform: 'none' }], { duration: dur, easing: easing, fill: 'none' });
        });
      }
    } else if (tr.kind === 'fade' && typeof slideEl.animate === 'function') {
      slideEl.animate([{ opacity: 0 }, { opacity: 1 }], { duration: dur, easing: easing });
    } else if (tr.kind === 'slide' && typeof slideEl.animate === 'function') {
      const fromX = dir < 0 ? '-6vw' : '6vw';
      slideEl.animate([{ transform: 'translateX(' + fromX + ')', opacity: 0.2 }, { transform: 'none', opacity: 1 }], { duration: dur, easing: easing });
    }
  }

  function clampSlide(i) {
    if (meta.loop) return ((i % total) + total) % total;
    return Math.max(0, Math.min(total - 1, i));
  }

  function parseHash() {
    const m = /^#p(\d+)(?:\/s(\d+))?/.exec(location.hash || '');
    if (!m) return { i: 0, s: 0 };
    const i = clampSlide(parseInt(m[1], 10) - 1);
    const s = m[2] ? Math.max(0, Math.min(maxStep(i), parseInt(m[2], 10))) : 0;
    return { i: i, s: s };
  }

  function updateNotes() {
    if (!notesEl) return;
    const text = slides[index].getAttribute('data-notes') || '';
    notesEl.textContent = text || '(No speaker notes for this slide)';
  }

  function scheduleAutoAdvance() {
    if (timer) { clearTimeout(timer); timer = null; }
    if (meta.autoAdvanceMs && meta.autoAdvanceMs > 0 && !document.body.classList.contains('is-grid')) {
      timer = setTimeout(function(){ nextAction(true); }, meta.autoAdvanceMs);
    }
  }

  function render(broadcast, animateStep, slideChanged, dir) {
    slides.forEach(function(el, i) {
      el.classList.toggle('is-active', i === index);
      el.setAttribute('aria-hidden', i === index ? 'false' : 'true');
    });
    const m = slideMotion(index);
    const ms = maxStep(index);
    if (counter) counter.textContent = ms > 0 ? ((index + 1) + ' / ' + total + ' · ' + step + '/' + ms) : ((index + 1) + ' / ' + total);
    updateNotes();
    applyStepState(slides[index], m, step, animateStep);
    if (slideChanged) runSlideTransition(slides[index], m, dir);
    const nextHash = ms > 0 ? ('#p' + (index + 1) + '/s' + step) : ('#p' + (index + 1));
    if (location.hash !== nextHash) history.replaceState(null, '', nextHash);
    if (broadcast && channel) channel.postMessage({ type: 'goto', index: index, step: step });
    scheduleAutoAdvance();
  }

  function gotoState(nextIndex, nextStep, broadcast, animateStep) {
    const targetI = clampSlide(nextIndex);
    const targetS = Math.max(0, Math.min(maxStep(targetI), nextStep));
    const slideChanged = targetI !== index;
    const dir = targetI >= index ? 1 : -1;
    if (!slideChanged && targetS === step && slides[index].classList.contains('is-active')) return;
    index = targetI;
    step = targetS;
    render(broadcast, animateStep, slideChanged, dir);
  }

  function nextAction(broadcast) {
    if (step < maxStep(index)) {
      gotoState(index, step + 1, broadcast, step + 1);
    } else {
      gotoState(index + 1, 0, broadcast, 0);
    }
  }

  function prevAction(broadcast) {
    if (step > 0) {
      gotoState(index, step - 1, broadcast, 0);
    } else {
      const prevI = clampSlide(index - 1);
      gotoState(prevI, maxStep(prevI), broadcast, 0);
    }
  }

  function toggleGrid() { document.body.classList.toggle('is-grid'); scheduleAutoAdvance(); }
  function toggleNotes() { document.body.classList.toggle('show-notes'); updateNotes(); }
  function toggleFullscreen() {
    if (!document.fullscreenElement) {
      document.documentElement.requestFullscreen && document.documentElement.requestFullscreen();
    } else {
      document.exitFullscreen && document.exitFullscreen();
    }
  }

  document.addEventListener('keydown', function(e) {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    switch (e.key) {
      case 'ArrowRight': case ' ': case 'PageDown': e.preventDefault(); nextAction(true); break;
      case 'ArrowLeft': case 'Backspace': case 'PageUp': e.preventDefault(); prevAction(true); break;
      case 'Home': e.preventDefault(); gotoState(0, 0, true, 0); break;
      case 'End': e.preventDefault(); gotoState(total - 1, maxStep(total - 1), true, 0); break;
      case 'g': case 'G': e.preventDefault(); toggleGrid(); break;
      case 'n': case 'N': e.preventDefault(); toggleNotes(); break;
      case 'f': case 'F': e.preventDefault(); toggleFullscreen(); break;
      case 'Escape': document.body.classList.remove('is-grid'); break;
    }
  });

  slides.forEach(function(el, i) {
    el.addEventListener('click', function() {
      if (document.body.classList.contains('is-grid')) {
        document.body.classList.remove('is-grid');
        gotoState(i, 0, true, 0);
      } else {
        nextAction(true);
      }
    });
  });

  let touchStartX = null;
  document.addEventListener('touchstart', function(e) {
    if (e.touches.length === 1) touchStartX = e.touches[0].clientX;
  }, { passive: true });
  document.addEventListener('touchend', function(e) {
    if (touchStartX === null || !e.changedTouches.length) return;
    const dx = e.changedTouches[0].clientX - touchStartX;
    touchStartX = null;
    if (Math.abs(dx) > 40) { if (dx < 0) nextAction(true); else prevAction(true); }
  }, { passive: true });

  window.addEventListener('hashchange', function() { const st = parseHash(); gotoState(st.i, st.s, false, 0); });
  if (channel) {
    channel.onmessage = function(ev) {
      if (ev.data && ev.data.type === 'goto' && typeof ev.data.index === 'number') {
        gotoState(ev.data.index, ev.data.step || 0, false, 0);
      }
    };
  }

  const prevBtn = document.getElementById('zen-prev');
  const nextBtn = document.getElementById('zen-next');
  const gridBtn = document.getElementById('zen-grid');
  const notesBtn = document.getElementById('zen-notes');
  const fsBtn = document.getElementById('zen-fs');
  if (prevBtn) prevBtn.addEventListener('click', function(e){ e.stopPropagation(); prevAction(true); });
  if (nextBtn) nextBtn.addEventListener('click', function(e){ e.stopPropagation(); nextAction(true); });
  if (gridBtn) gridBtn.addEventListener('click', function(e){ e.stopPropagation(); toggleGrid(); });
  if (notesBtn) notesBtn.addEventListener('click', function(e){ e.stopPropagation(); toggleNotes(); });
  if (fsBtn) fsBtn.addEventListener('click', function(e){ e.stopPropagation(); toggleFullscreen(); });

  const init = parseHash();
  index = init.i;
  step = init.s;
  render(false, 0, false, 1);
})();"#;
