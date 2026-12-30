// One continuous shot, driven by scroll: plain Windows -> the glass pours open -> GlassShell comes
// apart into layers -> the lights go out -> a white beam lights the prism and it projects the features.
(() => {
  const $ = id => document.getElementById(id);
  const root = document.documentElement;
  const still = matchMedia('(prefers-reduced-motion:reduce)').matches;
  const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
  const mix = (a, b, t) => a + (b - a) * t;
  // 0..1 between a and b with soft ends
  const seg = (p, a, b) => { const t = clamp((p - a) / (b - a)); return t * t * (3 - 2 * t); };
  root.classList.add('js');
  let on = false, last = 0, ready = false;   // ready: fit() has measured the page

  // Springs of the app: crates/core/src/spring.rs
  const WHEEL = [170, 26], MORPH = [410, 33.5];
  class Spring {
    constructor(x, [k, c]) { this.x = this.t = x; this.v = 0; this.k = k; this.c = c; }
    step(dt) {
      if (still) this.x = this.t;
      const n = Math.ceil(dt / .004), h = dt / n;
      for (let i = 0; i < n; i++) { this.v += ((this.t - this.x) * this.k - this.v * this.c) * h; this.x += this.v * h; }
      if (Math.abs(this.t - this.x) < .0002 && Math.abs(this.v) < .002) { this.x = this.t; this.v = 0; return false; }
      return true;
    }
  }

  // ── The layers, cut from the real recording (2560x1600): x, y, w, h, height above the wallpaper, name
  const LAYERS = [
    [80, 512, 352, 352, 1.5], [80, 136, 352, 352, 1.9], [456, 136, 728, 352, 2.4], [456, 512, 728, 352, 2, 'Widgets'],
    [702, 1436, 1156, 148, 1, 'Dock'], [0, 0, 2560, 56, .7, 'Top Bar']];
  const world = $('world');
  const pieces = LAYERS.map(([x, y, w, h, z, name]) => {
    const d = document.createElement('div'); d.className = 'piece';
    d.style.cssText = `width:${w / 25.6}%;height:${h / 16}%;background-position:${-x / 25.6}cqw ${-y / 25.6}cqw;z-index:${Math.round(z * 100)};${h < 60 ? 'border-radius:0' : ''}`;
    let tag = null;
    if (name) { tag = document.createElement('span'); tag.textContent = name; d.append(tag); }
    world.append(d); return { d, x: x / 1600, y: y / 1600, z, tag };
  });

  // ── The plain desktop under the lens ──────────────────────────────────────
  const pin = $('pin');
  let lensReady = false;
  const load = src => new Promise((ok, no) => { const i = new Image(); i.onload = () => ok(i); i.onerror = () => no(Error('cannot load ' + src)); i.src = src; });
  function taskbar(shell) {
    const c = document.createElement('canvas'); c.width = 2560; c.height = 96;
    const g = c.getContext('2d'); g.fillStyle = '#23262b'; g.fillRect(0, 0, 2560, 96);
    g.fillStyle = '#4cb4f5'; for (const [x, y] of [[0, 0], [25, 0], [0, 25], [25, 25]]) g.fillRect(1062 + x, 24 + y, 22, 22);
    // the icons of the recorded Dock; "lighten" drops its dark background
    g.globalCompositeOperation = 'lighten';
    [1096, 1224, 1344, 1468, 1590].forEach((x, i) => g.drawImage(shell, x, 1446, 120, 120, 1138 + i * 84, 18, 62, 62));
    g.globalCompositeOperation = 'source-over';
    g.fillStyle = '#fff'; g.font = '500 25px "Segoe UI",sans-serif'; g.textAlign = 'right'; g.fillText('7:17 PM', 2400, 42); g.fillText('12/28/2026', 2400, 74);
    return c;
  }
  async function startGlass() {
    if (!shine) return;
    const shell = await load('media/glassshell.webp');
    shine.desktop(shell, taskbar(shell), LAYERS.flatMap(l => l.slice(0, 4).map(v => v / 1600)));
    lensReady = true; wake();
  }

  // ── The light ────────────────────────────────────────────────────────────
  const COLORS = ['#ff3b4e', '#ff9430', '#ffe14d', '#3fe08a', '#37b6ff', '#a565ff'];
  const beams = $('beams'), cap = $('cap'), screen = $('screen');
  let shine = null; try { shine = prismLight(beams); } catch (e) { console.error(e); }
  // no graphics card to draw with: the live blur would run on the processor too
  document.documentElement.classList.toggle('soft', !shine);
  const picks = [...$('picks').children], lit = picks.map(() => new Spring(0, MORPH));
  const stage = glassStage($('stage'), { Spring, still, wake: () => wake(), onOpen: name => pick(picks.findIndex(b => b.dataset.show === name), false) });
  let dwell = 0;
  picks.forEach((b, i) => {
    b.style.setProperty('--c', COLORS[i]);
    b.addEventListener('click', () => { clearTimeout(dwell); pick(i, true, true); });
    // a short stop, so that crossing the names on the way to the screen changes nothing
    b.addEventListener('pointerenter', e => { if (e.pointerType === 'mouse') dwell = setTimeout(() => pick(i), 110); });
    b.addEventListener('pointerleave', () => clearTimeout(dwell));
  });
  let picked = -1, live = false;
  function pick(i, show = true, again = false) {
    if (i === picked && !again) return;
    if (i !== picked) stage.wallpaper(i);
    picked = i;
    picks.forEach((b, j) => { b.setAttribute('aria-pressed', j === i); lit[j].t = +(j === i); });
    screen.style.setProperty('--ray', COLORS[i]); cap.textContent = picks[i].dataset.text;
    if (show) stage.feature(picks[i].dataset.show);
    wake();
  }

  // ── Layout ───────────────────────────────────────────────────────────────
  let V = 0, H = 0, W0 = 0, H0 = 0, dpr = 1, ld = 1, phone = false, cams = {}, rect = null;
  function fit() {
    V = pin.clientWidth; H = pin.clientHeight; dpr = Math.min(devicePixelRatio, 2); phone = V <= 760;
    W0 = phone ? V * 1.95 : Math.max(V, H * 1.6); H0 = W0 / 1.6;
    const cam = $('cam'); cam.style.width = W0 + 'px'; cam.style.height = H0 + 'px';
    const top = 80, s = Math.min((V - (phone ? 0 : 32)) / W0, (H - top - 16) / H0);
    const rs = phone ? .5 * V / (.461 * W0) : .34 * V / (.461 * W0), [px, py] = phone ? [.3 * V, .235 * H] : [.19 * V, .56 * H];
    cams = {
      hero: phone ? [0, H - H0 - 12, 1] : [(V - W0) * .25, 0, 1],
      full: [(V - W0 * s) / 2, top + (H - top - 16 - H0 * s) / 2, s],
      rays: [px - .378 * W0 * rs, py - .56 * H0 * rs, rs]
    };
    sharpen();
    stage.fit();
    const a = pin.getBoundingClientRect(), b = $('stage').getBoundingClientRect();
    ready = true;
    rect = { x: b.left - a.left, y: b.top - a.top, h: b.height };
    onScroll();
  }

  // The light is drawn as sharp as the graphics card can carry without losing frames
  let quality = 1, slow = 0;
  function sharpen() { ld = Math.min(dpr, 1.5) * quality; beams.width = V * ld; beams.height = H * ld; }

  // ── The frame ────────────────────────────────────────────────────────────
  const pos = new Spring(0, WHEEL), lx = new Spring(.8, WHEEL), ly = new Spring(.3, WHEEL), tx = new Spring(0, WHEEL), ty = new Spring(0, WHEEL);
  const show = $('show');

  // Below the pinned scene everything has its own depth: --t runs from 1 (coming in below) through 0 (at reading height) to -1.
  // The movement calms down section by section: at the download it is almost gone
  const drifters = still ? [] : [...document.querySelectorAll('.music h2,.tunebox,.more h2,.shots figure,.plus h2,.folder,dl>div,.ways>div')].map(el => ({ el, mid: 0, t: null, k: el.closest('.music') ? 1 : el.closest('.more') ? .7 : el.closest('.plus') ? .3 : .1 }));
  const deep = new Spring(0, WHEEL);
  function measure() { for (const d of drifters) { let y = d.el.offsetHeight / 2, e = d.el; while (e) { y += e.offsetTop; e = e.offsetParent; } d.mid = y; } onScroll(); }
  function drift() {
    for (const d of drifters) {
      const far = d.mid / H - deep.x - .5, t = Math.sign(far) * clamp((Math.abs(far) - .12) / .5) * d.k;
      if (t !== d.t) { d.t = t; d.el.style.setProperty('--t', t.toFixed(4)); }
    }
  }
  function onScroll() {
    let p = clamp(scrollY / Math.max(1, show.offsetHeight - H)) * .81;
    // Reduced Motion: four still pictures instead of a moving camera
    if (still) p = p < .1 ? 0 : p < .24 ? .2 : p < .62 ? .45 : .9;
    pos.t = p; deep.t = scrollY / Math.max(1, H); wake();
  }
  // Where the camera stands at scroll position p and light time T
  const EYE = [1.975, .70, -6.5];
  function view(p, T) {
    if (p >= .59) return { cam: prismCam(T), eye: EYE, piv: [.77, .53, .1], R: turn(still ? 0 : 16 * clamp((p - .7) / .11, -1, 1), 0, 0) };
    const lift = seg(p, .19, .36), swing = seg(p, .34, .6), [x, y, s] = camera(cams.hero, cams.full, seg(p, .05, .19)), z = H0 * s * (1 + (phone ? .35 : -.24) * lift);
    const mx = tx.x * (1 - lift * .4), my = ty.x * (1 - lift * .4);
    return { cam: [mix(x, V * .5 - (phone ? .66 : .8) * z, lift), mix(y, H * .5 - .5 * z, lift), z],
      eye: camera(EYE, [.8, .5, -2.3], lift), piv: [.8, .5, 0], R: turn(mx + lift * -30 + swing * 64, my + lift * 15 - swing * 5, lift * -5 + swing * 9) };
  }
  function camera(a, b, t) { return [0, 1, 2].map(i => mix(a[i], b[i], t)); }
  function fade(el, o) { el.style.opacity = o; el.style.visibility = o > .01 ? 'visible' : 'hidden'; }

  function render() {
    const p = pos.x, dark = p >= .59, flood = lensReady && shine ? seg(p, .02, .17) : 1, open = seg(p, .19, .36), leave = seg(p, .5, .62);
    const v = view(p, lightT), size = 1.6 / W0, lum = dark ? seg(p, .59, .615) : 1 - seg(p, .52, .585);          // the camera changes its place in the dark
    const lensed = flood < 1;
    for (const { d, x, y, z, tag } of pieces) {
      d.style.visibility = lensed || dark ? 'hidden' : 'visible'; if (lensed || dark) continue;
      d.style.transform = `matrix3d(${place(v, x, y, -z * (.2 * open + .75 * leave), size).map(n => n.toFixed(7))})`;
      d.style.opacity = 1 - clamp(leave * 1.6); if (tag) tag.style.opacity = clamp(open * 3 - 2);
    }
    pin.classList.toggle('drawn', !!shine);
    if (!shine) {                                                      // without WebGL 2 the picture itself stands in for the light
      const m = `matrix3d(${place(v, 0, 0, 0, size)})`, wall = $('wall').style;
      wall.transform = $('dark').style.transform = m; wall.opacity = dark ? prismTime(lightT).page : lum; $('dark').style.opacity = +dark;
    }
    fade($('hero'), 1 - seg(p, .03, .1)); $('hero').style.transform = `translateY(${-p * H * 2.2}px)`;
    fade($('ontop'), seg(p, .34, .42) * (1 - seg(p, .5, .56))); $('ontop').style.transform = `translateY(${(.44 - p) * H * .8}px)`;
    fade($('rays'), dark ? prismTime(lightT).page * lum : 0);
    drawLight(p, v, lum, flood);

    const now = dark && lightT > 1.1 && scrollY < show.offsetHeight;
    if (now !== live) { live = now; if (live && picked < 0) pick(0); }
  }

  let clockT = 0, lightT = 0;
  const mouse = [-999, -999];
  // Close to the point where the light lands, then back until the screen of the demo fits. In wallpaper heights, for light.js
  function prismCam(T) {
    const [x, y, s] = cams.rays, t = prismTime(T).camera, size = H0 * s, near = Math.max(size, .31 * V / .3682);
    const z = near * (size / near) ** t, k = near > size ? (z - size) / (near - size) : 1 - t;
    return [mix(x + .3682 * size, .31 * V, k) - .3682 * z, mix(y + .601 * size, .54 * H, k) - .601 * z, z];
  }
  const NONE = [0, 0, 0, 0, 0, 0], REST = 9;
  function drawLight(p, v, lum, flood) {
    beams.style.visibility = shine && lum > 0 ? 'visible' : 'hidden';
    if (lum <= 0 || !rect) return;
    const q = p - pos.v * .02, dark = p >= .59, same = (q >= .59) === dark;             // the shutter is open for a fiftieth of a second
    const frame = { dpr: ld, t: clockT, mouse, view: v, lum };
    if (!dark) {                                                       // the open rainbow of the wallpaper
      const [x, y, z] = v.cam, gap = .304 * z;
      Object.assign(frame, { T: REST, k: NONE, was: same ? view(q, REST) : v, geo: [x + 6 * z, y + .436 * z, gap], scr: [0, 0, gap * .62, 0],
        lens: flood < 1 ? { box: [mix(lx.x, .5, flood), mix(ly.x, .5, flood), .15 + .6 * flood, .235 + .5 * flood], edge: 1 - flood } : null });
      if (shine && shine(frame) === false) shine = null;
      return;
    }
    const [cx, cy, s] = cams.rays, x0 = cx + .491 * W0 * s, ya = cy + .506 * H0 * s, yb = cy + .5625 * H0 * s;
    const x1 = phone ? V : rect.x, span = phone ? H * .2 : rect.h * .98, mid = phone ? cy + .53 * H0 * s : rect.y + rect.h / 2, gap = span / 6;
    // the far end of the light moves with the camera, as everything else in the picture
    const c = v.cam, z = c[2] / (H0 * s), far = (n, i) => c[i] + (n - cams.rays[i]) * z;
    if (shine && shine(Object.assign(frame, { T: lightT, k: lit.map(l => clamp(l.x)), was: same ? view(q, lightT - .022) : v,
      geo: [far(x1, 0), far(mid, 1), gap * z], scr: [far(rect.y + rect.h / 2, 1), rect.h / 2 * z, gap * .27 * z, phone ? 0 : 1] })) === false) shine = null;
    picks.forEach((b, i) => {
      if (phone) { b.style.transform = ''; return; }
      // names stand on the resting beam, so they do not move under the pointer
      const w = b.offsetWidth, tx0 = x1 - w - 14, along = (x1 - 90 - x0) / (x1 - x0);
      b.style.transform = `translate(${tx0}px,${mix((ya + yb) / 2, mid, along) + (i - 2.5) * Math.max(44, mix((yb - ya) / 6, gap, along)) - 22}px)`;
    });
  }

  // Sleeps when nothing moves
  let calm = false;
  function tick(t) {
    // drifting haze alone needs no more than 60 frames a second
    if (calm && t - last < 15) { requestAnimationFrame(tick); return; }
    const dt = clamp((t - last) / 1000, .001, .033), late = t - last > 22 && t - last < 200; last = t;
    if (shine) { slow = Math.max(0, slow + (late ? 1 : -.5)); if (slow > 8 && quality > .5) { quality *= .8; slow = 0; sharpen(); } }
    const moving = [pos, deep, lx, ly, tx, ty, ...lit].map(s => s.step(dt)).some(Boolean);
    // the light runs on its own clock: scrolling starts it, but cannot stop it halfway
    const runs = pos.x >= .6 && lightT < prismTime.end;
    if (runs) lightT = still ? prismTime.end : lightT + dt; else if (pos.x < .59) lightT = 0;
    const seen = scrollY < show.offsetHeight && !document.hidden;
    if (seen && !still) clockT += dt;
    const acts = pos.x > .6 && stage.step(dt, seen && live);
    drift(); if (scrollY < show.offsetHeight || live) render();
    calm = !moving && !acts && !runs;
    // the haze drifts only while the prism is on screen
    if (moving || acts || runs || (seen && !still)) requestAnimationFrame(tick); else on = false;
  }
  function wake() { if (!on && ready) { on = true; last = performance.now(); requestAnimationFrame(tick); } }

  addEventListener('scroll', onScroll, { passive: true });
  pin.addEventListener('pointermove', e => {
    if (e.pointerType !== 'mouse' || !ready) return;
    const box = pin.getBoundingClientRect(); mouse[0] = e.clientX - box.left; mouse[1] = e.clientY - box.top;
    const [cx, cy, s] = cams.hero;
    lx.t = clamp((e.clientX - cx) / (W0 * s)); ly.t = clamp((e.clientY - cy) / (H0 * s));
    tx.t = (e.clientX / V - .5) * 10; ty.t = (.5 - e.clientY / H) * 8; wake();
  });
  new ResizeObserver(fit).observe(pin);
  new ResizeObserver(() => { if (ready) measure(); }).observe(document.body);
  startGlass().catch(e => { console.error(e); wake(); });
  // The one move on load: the glass slides over the widgets
  lx.t = .27; ly.t = .33;

  // A Windows app cannot be installed from a phone, so offer to send the link
  if (/Android|iPhone|iPad/.test(navigator.userAgent) && navigator.share) {
    $('share').hidden = false;
    $('share').onclick = () => navigator.share({ title: 'GlassShell', url: 'https://leqsiii.github.io/GlassShell/' }).catch(e => { if (e.name !== 'AbortError') console.error(e); });
  }
})();
