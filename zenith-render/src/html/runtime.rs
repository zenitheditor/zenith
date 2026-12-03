//! Embedded CSS and vanilla JS presenter runtime for single-file HTML decks.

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

/// Zero-dependency vanilla JS presenter controller.
pub(super) const PRESENTER_JS: &str = r#"(function(){
  const slides = Array.from(document.querySelectorAll('.zen-slide'));
  const total = slides.length;
  if (!total) return;
  const counter = document.getElementById('zen-counter');
  const notesEl = document.getElementById('zen-notes-drawer');
  const metaEl = document.getElementById('zen-deck-meta');
  const meta = metaEl ? JSON.parse(metaEl.textContent || '{}') : {};
  const channel = typeof BroadcastChannel === 'function' ? new BroadcastChannel('zenith-presenter') : null;
  let index = 0;
  let timer = null;

  function clamp(i) {
    if (meta.loop) return ((i % total) + total) % total;
    return Math.max(0, Math.min(total - 1, i));
  }

  function parseHash() {
    const m = /^#p(\d+)/.exec(location.hash || '');
    return m ? clamp(parseInt(m[1], 10) - 1) : 0;
  }

  function updateNotes() {
    if (!notesEl) return;
    const text = slides[index].getAttribute('data-notes') || '';
    notesEl.textContent = text || '(No speaker notes for this slide)';
  }

  function scheduleAutoAdvance() {
    if (timer) { clearTimeout(timer); timer = null; }
    if (meta.autoAdvanceMs && meta.autoAdvanceMs > 0 && !document.body.classList.contains('is-grid')) {
      timer = setTimeout(function(){ go(index + 1, true); }, meta.autoAdvanceMs);
    }
  }

  function render(broadcast) {
    slides.forEach(function(el, i) {
      el.classList.toggle('is-active', i === index);
      el.setAttribute('aria-hidden', i === index ? 'false' : 'true');
    });
    if (counter) counter.textContent = (index + 1) + ' / ' + total;
    updateNotes();
    const nextHash = '#p' + (index + 1);
    if (location.hash !== nextHash) history.replaceState(null, '', nextHash);
    if (broadcast && channel) channel.postMessage({ type: 'goto', index: index });
    scheduleAutoAdvance();
  }

  function go(next, broadcast) {
    const target = clamp(next);
    if (target === index && slides[index].classList.contains('is-active')) return;
    index = target;
    render(broadcast);
  }

  function toggleGrid() {
    document.body.classList.toggle('is-grid');
    scheduleAutoAdvance();
  }

  function toggleNotes() {
    document.body.classList.toggle('show-notes');
    updateNotes();
  }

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
      case 'ArrowRight': case ' ': case 'PageDown': e.preventDefault(); go(index + 1, true); break;
      case 'ArrowLeft': case 'Backspace': case 'PageUp': e.preventDefault(); go(index - 1, true); break;
      case 'Home': e.preventDefault(); go(0, true); break;
      case 'End': e.preventDefault(); go(total - 1, true); break;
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
        go(i, true);
      } else {
        go(index + 1, true);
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
    if (Math.abs(dx) > 40) go(dx < 0 ? index + 1 : index - 1, true);
  }, { passive: true });

  window.addEventListener('hashchange', function() { go(parseHash(), false); });
  if (channel) {
    channel.onmessage = function(ev) {
      if (ev.data && ev.data.type === 'goto' && typeof ev.data.index === 'number') {
        go(ev.data.index, false);
      }
    };
  }

  const prevBtn = document.getElementById('zen-prev');
  const nextBtn = document.getElementById('zen-next');
  const gridBtn = document.getElementById('zen-grid');
  const notesBtn = document.getElementById('zen-notes');
  const fsBtn = document.getElementById('zen-fs');
  if (prevBtn) prevBtn.addEventListener('click', function(e){ e.stopPropagation(); go(index - 1, true); });
  if (nextBtn) nextBtn.addEventListener('click', function(e){ e.stopPropagation(); go(index + 1, true); });
  if (gridBtn) gridBtn.addEventListener('click', function(e){ e.stopPropagation(); toggleGrid(); });
  if (notesBtn) notesBtn.addEventListener('click', function(e){ e.stopPropagation(); toggleNotes(); });
  if (fsBtn) fsBtn.addEventListener('click', function(e){ e.stopPropagation(); toggleFullscreen(); });

  index = parseHash();
  render(false);
})();"#;
