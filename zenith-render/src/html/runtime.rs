//! Embedded CSS and vanilla JS presenter runtime for single-file HTML decks.
//!
//! Supports deterministic forward/reverse click-step builds, Rust-baked CSS
//! `linear(...)` spring easing with Safari < 17.2 fallback, exact analytical
//! spring interruption (underdamped, critical, and overdamped), viewBox-space
//! camera transforms, delta `Follow` paths, `<defs>`-synced `GeometryMorph`,
//! and iframe `Escape` handoff for Present Mode.

/// Base stylesheet for aspect-fit slide presentation, overview grid, HUD, and reduced motion.
pub(super) const PRESENTER_CSS: &str = r#"*,*::before,*::after{box-sizing:border-box}
html,body{margin:0;padding:0;width:100%;height:100%;background:#0b0d12;color:#e5e7eb;font-family:system-ui,-apple-system,sans-serif;overflow:hidden;user-select:none}
#zen-stage{position:relative;width:100vw;height:100vh;display:flex;align-items:center;justify-content:center}
.zen-slide{position:absolute;inset:0;display:none;align-items:center;justify-content:center;padding:0}
.zen-slide.is-active{display:flex}
.zen-slide svg{max-width:100vw;max-height:100vh;width:auto;height:auto;display:block;overflow:hidden;box-shadow:0 12px 48px rgba(0,0,0,.45)}
.zen-slide g[data-zen-id]{transform-box:fill-box;transform-origin:center}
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

/// Zero-dependency vanilla JS presenter controller.
pub const PRESENTER_JS: &str = r#"(function(){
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
  let channel = null;
  try {
    if (typeof BroadcastChannel === 'function') channel = new BroadcastChannel('zenith-presenter');
  } catch (_) { channel = null; }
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

  function ensureCameraGroup(slideEl) {
    const svg = slideEl.querySelector('svg');
    if (!svg) return null;
    let camG = svg.querySelector('g[data-zen-camera]');
    if (!camG) {
      camG = document.createElementNS('http://www.w3.org/2000/svg', 'g');
      camG.setAttribute('data-zen-camera', '1');
      const kids = Array.from(svg.childNodes);
      kids.forEach(function(ch) {
        if (ch.nodeType === 1 && ch.tagName.toLowerCase() === 'defs') return;
        camG.appendChild(ch);
      });
      svg.appendChild(camG);
    }
    return { svg: svg, g: camG };
  }

  // Analytical damped harmonic oscillator (underdamped, critical, and overdamped).
  function evalSpringPair(sp, tSec, y0, v0) {
    const k = sp.stiffness, c = sp.damping, m = sp.mass;
    const w0 = Math.sqrt(k / m), z = c / (2 * Math.sqrt(k * m));
    const b = v0 + z * w0 * y0;
    const dv = z * w0 * v0 + w0 * w0 * y0;
    if (z < 1 - 1e-4) {
      const wd = w0 * Math.sqrt((1 - z) * (1 + z)), d = Math.exp(-z * w0 * tSec);
      const co = Math.cos(wd * tSec), si = Math.sin(wd * tSec) / wd;
      return { y: d * (y0 * co + b * si), dy: d * (v0 * co - dv * si), w0: w0 };
    } else if (z > 1 + 1e-4) {
      const s = Math.sqrt((z - 1) * (z + 1)), wh = w0 * s;
      const r1 = -w0 * (z + s), r2 = -w0 / (z + s);
      const e1 = Math.exp(r1 * tSec), e2 = Math.exp(r2 * tSec);
      const ch = 0.5 * (e1 + e2), sh = 0.5 * (e2 - e1) / wh;
      return { y: y0 * ch + b * sh, dy: v0 * ch - dv * sh, w0: w0 };
    } else {
      const d = Math.exp(-w0 * tSec);
      return { y: d * (y0 + b * tSec), dy: d * (v0 - dv * tSec), w0: w0 };
    }
  }

  function cancelNodeAnim(el) {
    const prev = activeAnims.get(el);
    if (prev) {
      if (prev.raf) cancelAnimationFrame(prev.raf);
      if (prev.waapi) {
        if (prev.spring && typeof prev.waapi.currentTime === 'number') {
          const tSec = Math.max(0, prev.waapi.currentTime / 1000);
          const st = evalSpringPair(prev.spring, tSec, -1, prev.spring.velocity || 0);
          prev.prog = 1 + st.y;
          prev.vel = st.dy;
        }
        prev.waapi.cancel();
      }
      if (Array.isArray(prev.waapis)) {
        prev.waapis.forEach(function(w){ try { w.cancel(); } catch(_){} });
      }
      activeAnims.delete(el);
      return prev;
    }
    return null;
  }

  function runSpringInterrupt(el, sp, fromPose, toPose, initProg, initVel) {
    const y0 = initProg - 1, v0 = initVel;
    const t0 = performance.now();
    const rec = { raf: 0, prog: initProg, vel: initVel, from: fromPose, to: toPose, spring: sp };
    function tick(now) {
      const t = Math.max(0, (now - t0) / 1000);
      const st = evalSpringPair(sp, t, y0, v0);
      const p = 1 + st.y;
      rec.prog = p; rec.vel = st.dy;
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
      if (Math.abs(st.y) < 1e-3 && Math.abs(st.dy) / st.w0 < 1e-3) {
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
    cancelNodeAnim(el);
    const shapes = Array.from(el.querySelectorAll('path,line,polyline,polygon,rect,ellipse,circle'));
    if (!shapes.length) {
      el.style.visibility = revealed ? 'visible' : 'hidden';
      return;
    }
    const hasStroke = shapes.some(function(sh) {
      const st = sh.getAttribute('stroke');
      return st && st !== 'none';
    });
    // Outlined text glyphs are fill-only <path>s: use sequential glyph reveal
    // instead of no-op strokeDashoffset.
    if (!hasStroke && cue.write) {
      el.style.visibility = revealed || animate ? 'visible' : 'hidden';
      const waapis = [];
      const dur = Math.max(1, cue.duration_ms || 320);
      const per = dur / Math.max(1, shapes.length);
      shapes.forEach(function(sh, idx) {
        if (!revealed && !animate) {
          sh.style.opacity = '0';
          sh.style.visibility = 'hidden';
        } else if (animate && !reducedMotion && typeof sh.animate === 'function') {
          sh.style.opacity = '1';
          sh.style.visibility = 'visible';
          waapis.push(sh.animate(
            [{ opacity: 0, visibility: 'visible' }, { opacity: 1, visibility: 'visible' }],
            { duration: Math.max(40, per * 2), delay: Math.max(0, cue.delay_ms) + idx * per * 0.7, easing: pickEasing(cue), fill: 'both' }
          ));
        } else {
          sh.style.opacity = '1';
          sh.style.visibility = 'visible';
        }
      });
      if (waapis.length) activeAnims.set(el, { waapis: waapis });
      return;
    }

    el.style.visibility = revealed || animate ? 'visible' : 'hidden';
    const waapis = [];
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
        waapis.push(sh.animate(
          [{ strokeDashoffset: len, visibility: 'visible' }, { strokeDashoffset: 0, visibility: 'visible' }],
          { duration: Math.max(1, cue.duration_ms), delay: Math.max(0, cue.delay_ms), easing: pickEasing(cue), fill: 'both' }
        ));
      } else {
        sh.style.strokeDasharray = '';
        sh.style.strokeDashoffset = '';
        sh.style.visibility = 'visible';
      }
    });
    if (waapis.length) activeAnims.set(el, { waapis: waapis });
  }

  // An opacity transition for a `lines` or `series` cue that animates now,
  // else none: a jump to a settled step changes at once.
  function fadeTransition(cue, animate) {
    if (!animate) return 'none';
    return 'opacity ' + Math.max(1, cue.duration_ms) + 'ms ' + pickEasing(cue) + ' ' + Math.max(0, cue.delay_ms) + 'ms';
  }

  function applyCodeLines(el, linesSpec, transition) {
    const explicit = Array.from(el.querySelectorAll('[data-zen-line]'));
    if (explicit.length) {
      const keep = parseLineSet(linesSpec);
      explicit.forEach(function(row) {
        const n = parseInt(row.getAttribute('data-zen-line'), 10);
        row.style.transition = transition;
        row.style.opacity = !linesSpec || keep.has(n) ? '1' : '0.28';
      });
      return;
    }
    // Outlined SVG fallback: cluster glyph <path>s by vertical baseline bands.
    const paths = Array.from(el.querySelectorAll('path')).filter(function(p) {
      try { const b = p.getBBox(); return b.width > 0 && b.height > 0 && b.height < 48; } catch(_) { return false; }
    });
    if (!paths.length) return;
    if (!linesSpec) {
      paths.forEach(function(p){ p.style.transition = transition; p.style.opacity = ''; });
      return;
    }
    const items = paths.map(function(p){ const b = p.getBBox(); return { p: p, cy: b.y + 0.5 * b.height }; });
    items.sort(function(a, b){ return a.cy - b.cy; });
    const bands = [];
    items.forEach(function(it) {
      if (!bands.length || Math.abs(it.cy - bands[bands.length - 1].cy) > 10) {
        bands.push({ cy: it.cy, els: [it.p] });
      } else {
        bands[bands.length - 1].els.push(it.p);
      }
    });
    const keep = parseLineSet(linesSpec);
    bands.forEach(function(band, idx) {
      const op = keep.has(idx + 1) ? '1' : '0.28';
      band.els.forEach(function(p){ p.style.transition = transition; p.style.opacity = op; });
    });
  }

  // Series groups are tagged `<chart>#series/<index>/<label>`; a spec names
  // `all`, an index, or a label. Every pass of one series toggles together.
  function applyChartSeries(el, seriesSpec, revealed, transition) {
    if (!seriesSpec) return;
    const spec = String(seriesSpec);
    const prefix = (el.getAttribute('data-zen-id') || '') + '#series/';
    Array.from(el.querySelectorAll('[data-zen-id]')).forEach(function(g) {
      const id = g.getAttribute('data-zen-id') || '';
      if (id.indexOf(prefix) !== 0) return;
      const rest = id.slice(prefix.length);
      const cut = rest.indexOf('/');
      const index = cut < 0 ? rest : rest.slice(0, cut);
      const label = cut < 0 ? '' : rest.slice(cut + 1);
      if (spec === 'all' || spec === index || (label && spec === label)) {
        g.style.transition = transition;
        g.style.opacity = revealed ? '1' : '0';
      }
    });
  }

  function applyCamera(slideEl, m, targetStep, animateStep) {
    const cams = m && Array.isArray(m.cameras) ? m.cameras : [];
    const cam = ensureCameraGroup(slideEl);
    if (!cam) return;
    cancelNodeAnim(cam.g);
    if (!cams.length) {
      cam.g.style.transform = '';
      cam.g.style.transformOrigin = '';
      return;
    }
    const vb = cam.svg.viewBox && cam.svg.viewBox.baseVal;
    const vw = vb && vb.width ? vb.width : 1280;
    const vh = vb && vb.height ? vb.height : 720;
    cam.g.style.transformOrigin = (0.5 * vw) + 'px ' + (0.5 * vh) + 'px';

    let activeCam = null;
    cams.forEach(function(c) { if (c.step <= targetStep) activeCam = c; });
    const targetT = activeCam
      ? ('scale(' + activeCam.zoom + ') translate(' + activeCam.tx + 'px,' + activeCam.ty + 'px)')
      : 'none';
    if (animateStep > 0 && activeCam && activeCam.step === animateStep && !reducedMotion && typeof cam.g.animate === 'function') {
      const prevT = cam.g.style.transform || 'none';
      cam.g.style.transform = targetT;
      const wa = cam.g.animate([{ transform: prevT }, { transform: targetT }], {
        duration: Math.max(1, activeCam.duration_ms || 450),
        easing: pickEasing(activeCam),
        fill: 'none'
      });
      wa.onfinish = function(){ activeAnims.delete(cam.g); };
      activeAnims.set(cam.g, { waapi: wa });
    } else {
      cam.g.style.transform = targetT === 'none' ? '' : targetT;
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

  function collectLinkedDefPaths(slideEl, paths) {
    const linked = [];
    const svg = slideEl.querySelector('svg');
    if (!svg) return linked;
    paths.forEach(function(p) {
      ['clip-path', 'mask'].forEach(function(attr) {
        const ref = p.getAttribute(attr) || '';
        const m = /url\(#([^)]+)\)/.exec(ref);
        if (!m) return;
        const defEl = svg.querySelector('#' + CSS.escape(m[1]));
        if (!defEl) return;
        defEl.querySelectorAll('path').forEach(function(dp){ linked.push(dp); });
      });
    });
    return linked;
  }

  function runGeometryMorph(slideEl, gm) {
    const el = findNode(slideEl, gm.to_node_id);
    if (!el || !Array.isArray(gm.contours) || !gm.contours.length) return;
    cancelNodeAnim(el);
    const paths = Array.from(el.querySelectorAll('path'));
    if (!paths.length) return;
    const allPaths = paths.concat(collectLinkedDefPaths(slideEl, paths));
    const dur = Math.max(1, gm.duration_ms || 450);
    const t0 = performance.now();
    const rec = { raf: 0 };
    function tick(now) {
      const elapsedSec = Math.max(0, (now - t0) / 1000);
      const raw = Math.min(1, Math.max(0, (now - t0) / dur));
      const eased = gm.spring
        ? (1 + evalSpringPair(gm.spring, elapsedSec, -1, gm.spring.velocity || 0).y)
        : (1 - Math.pow(1 - raw, 3));
      const d = evalMorphPathD(gm.contours, raw >= 1 ? 1 : eased);
      allPaths.forEach(function(p){ p.setAttribute('d', d); });
      if (raw < 1) {
        rec.raf = requestAnimationFrame(tick);
      } else {
        activeAnims.delete(el);
      }
    }
    activeAnims.set(el, rec);
    rec.raf = requestAnimationFrame(tick);
  }

  function applyStepState(slideEl, m, targetStep, animateStep) {
    applyCamera(slideEl, m, targetStep, animateStep);
    if (!m || !Array.isArray(m.cues) || !m.cues.length) return;
    const animatingIds = new Set();
    if (animateStep > 0 && !reducedMotion) {
      m.cues.forEach(function(c){ if (c.step === animateStep) animatingIds.add(c.node_id); });
    }
    const settled = new Map();
    const settledFollow = new Map();
    m.cues.forEach(function(cue) {
      if (cue.draw || cue.write) {
        const el = findNode(slideEl, cue.node_id);
        if (el) applyDrawState(el, cue.step <= targetStep && cue.step !== animateStep, false, cue);
      }
      if (cue.lines) {
        const el = findNode(slideEl, cue.node_id);
        if (el) applyCodeLines(el, cue.step <= targetStep ? cue.lines : null, fadeTransition(cue, animatingIds.has(cue.node_id) && cue.step === animateStep));
      }
      if (cue.series) {
        const el = findNode(slideEl, cue.node_id);
        if (el) applyChartSeries(el, cue.series, cue.step <= targetStep, fadeTransition(cue, animatingIds.has(cue.node_id) && cue.step === animateStep));
      }
      if (cue.is_entrance && !cue.draw && !cue.write && !settled.has(cue.node_id)) {
        settled.set(cue.node_id, cue.from);
      }
    });
    m.cues.forEach(function(cue) {
      if (!cue.draw && !cue.write && cue.step <= targetStep && cue.step !== animateStep) {
        settled.set(cue.node_id, cue.to);
        if (Array.isArray(cue.follow_samples) && cue.follow_samples.length) {
          settledFollow.set(cue.node_id, cue.follow_samples[cue.follow_samples.length - 1]);
        }
      }
    });
    settled.forEach(function(pose, nodeId) {
      if (animatingIds.has(nodeId)) return;
      const el = findNode(slideEl, nodeId);
      if (!el) return;
      cancelNodeAnim(el);
      const fp = settledFollow.get(nodeId);
      el.style.transform = fp
        ? ('translate(' + fp[0] + 'px,' + fp[1] + 'px) rotate(' + fp[2] + 'deg)')
        : poseTransform(pose);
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
          cancelNodeAnim(el);
          const frames = cue.follow_samples.map(function(pt) {
            return { transform: 'translate(' + pt[0] + 'px,' + pt[1] + 'px) rotate(' + pt[2] + 'deg)', opacity: 1 };
          });
          const last = frames[frames.length - 1];
          el.style.transform = last.transform;
          el.style.opacity = '1';
          const wa = el.animate(frames, { duration: Math.max(1, cue.duration_ms), delay: Math.max(0, cue.delay_ms), easing: pickEasing(cue), fill: 'both' });
          wa.onfinish = function(){ activeAnims.delete(el); };
          activeAnims.set(el, { waapi: wa });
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
          const rec = { waapi: wa, spring: cue.spring || null, prog: 0, vel: 0 };
          wa.onfinish = function(){ activeAnims.delete(el); };
          activeAnims.set(el, rec);
        }
      });
    }
  }

  function runSlideTransition(slideEl, m, dir, prevIndex) {
    if (reducedMotion || !m || !m.transition) return;
    const tr = m.transition;
    const dur = Math.max(1, tr.duration_ms || 320);
    const easing = pickEasing(tr);
    if (tr.kind === 'morph') {
      const isForwardAdjacent = dir > 0 && prevIndex === index - 1;
      if (!isForwardAdjacent) return;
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
          el.animate([{ transform: fromT, transformOrigin: '0 0' }, { transform: 'none', transformOrigin: '0 0' }], { duration: dur, easing: easing, fill: 'none' });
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
    const autoMs = parseInt(slides[index].getAttribute('data-auto-advance') || '0', 10);
    if (autoMs > 0 && !document.body.classList.contains('is-grid')) {
      timer = setTimeout(function(){ nextAction(true); }, autoMs);
    }
  }

  function render(broadcast, animateStep, slideChanged, dir, prevIndex) {
    slides.forEach(function(el, i) {
      el.classList.toggle('is-active', i === index);
      el.setAttribute('aria-hidden', i === index ? 'false' : 'true');
    });
    const m = slideMotion(index);
    const ms = maxStep(index);
    if (counter) counter.textContent = ms > 0 ? ((index + 1) + ' / ' + total + ' · ' + step + '/' + ms) : ((index + 1) + ' / ' + total);
    updateNotes();
    applyStepState(slides[index], m, step, animateStep);
    if (slideChanged) runSlideTransition(slides[index], m, dir, prevIndex);
    const nextHash = ms > 0 ? ('#p' + (index + 1) + '/s' + step) : ('#p' + (index + 1));
    if (location.hash !== nextHash) {
      try { history.replaceState(null, '', nextHash); } catch (_) {}
    }
    if (broadcast && channel) channel.postMessage({ type: 'goto', index: index, step: step });
    scheduleAutoAdvance();
  }

  function gotoState(nextIndex, nextStep, broadcast, animateStep) {
    const targetI = clampSlide(nextIndex);
    const targetS = Math.max(0, Math.min(maxStep(targetI), nextStep));
    const prevIndex = index;
    const slideChanged = targetI !== index;
    const dir = targetI >= index ? 1 : -1;
    if (!slideChanged && targetS === step && slides[index].classList.contains('is-active')) return;
    index = targetI;
    step = targetS;
    render(broadcast, animateStep, slideChanged, dir, prevIndex);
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
    } else if (index > 0 || meta.loop) {
      const prevI = clampSlide(index - 1);
      gotoState(prevI, maxStep(prevI), broadcast, 0);
    }
  }

  document.getElementById('zen-prev')?.addEventListener('click', function(){ prevAction(true); });
  document.getElementById('zen-next')?.addEventListener('click', function(){ nextAction(true); });
  document.getElementById('zen-grid')?.addEventListener('click', function(){
    document.body.classList.toggle('is-grid');
    scheduleAutoAdvance();
  });
  document.getElementById('zen-notes-btn')?.addEventListener('click', function(){
    document.body.classList.toggle('show-notes');
  });
  document.getElementById('zen-fs')?.addEventListener('click', function(){
    if (!document.fullscreenElement) document.documentElement.requestFullscreen?.();
    else document.exitFullscreen?.();
  });
  slides.forEach(function(el, i) {
    el.addEventListener('click', function() {
      if (document.body.classList.contains('is-grid')) {
        document.body.classList.remove('is-grid');
        gotoState(i, 0, true, 0);
      }
    });
  });

  window.addEventListener('keydown', function(e) {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const k = e.key;
    if (k === 'ArrowRight' || k === ' ' || k === 'PageDown' || k === 'Enter') { e.preventDefault(); nextAction(true); }
    else if (k === 'ArrowLeft' || k === 'Backspace' || k === 'PageUp') { e.preventDefault(); prevAction(true); }
    else if (k === 'Home') { e.preventDefault(); gotoState(0, 0, true, 0); }
    else if (k === 'End') { e.preventDefault(); gotoState(total - 1, maxStep(total - 1), true, 0); }
    else if (k === 'g' || k === 'G') { e.preventDefault(); document.body.classList.toggle('is-grid'); scheduleAutoAdvance(); }
    else if (k === 's' || k === 'S') { e.preventDefault(); document.body.classList.toggle('show-notes'); }
    else if (k === 'f' || k === 'F') { e.preventDefault(); if (!document.fullscreenElement) document.documentElement.requestFullscreen?.(); else document.exitFullscreen?.(); }
    else if (k === 'Escape') {
      if (document.body.classList.contains('is-grid')) {
        document.body.classList.remove('is-grid');
        scheduleAutoAdvance();
      } else if (!document.fullscreenElement && window.parent && window.parent !== window) {
        window.parent.postMessage({ type: 'zenith-present-exit' }, '*');
      }
    }
  });

  let touchX = null;
  window.addEventListener('touchstart', function(e){ if (e.touches.length === 1) touchX = e.touches[0].clientX; }, { passive: true });
  window.addEventListener('touchend', function(e){
    if (touchX === null || !e.changedTouches.length) return;
    const dx = e.changedTouches[0].clientX - touchX;
    touchX = null;
    if (Math.abs(dx) > 48) { if (dx < 0) nextAction(true); else prevAction(true); }
  }, { passive: true });

  window.addEventListener('hashchange', function(){
    const h = parseHash();
    gotoState(h.i, h.s, false, 0);
  });
  if (channel) {
    channel.onmessage = function(ev) {
      if (ev.data && ev.data.type === 'goto' && typeof ev.data.index === 'number') {
        gotoState(ev.data.index, typeof ev.data.step === 'number' ? ev.data.step : 0, false, 0);
      }
    };
  }

  const init = parseHash();
  index = init.i;
  step = init.s;
  render(false, 0, false, 1, -1);
})();"#;
