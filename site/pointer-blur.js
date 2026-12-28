// Motion blur of the pointer. A port of crates/powertools/src/cursor_blur.rs, with a longer, denser
// and softer trail than the app's default. The real pointer is never hidden or delayed; the copies lie behind it.
const blurCore = (() => {
  const MAX_COPIES = 900, COPY_GAP_PX = .7, PATH_STEPS = 160, MAX_REACH_DIP = 480, JUMP_DIP_PER_S = 40000, REST = 120;
  const SET = { length: 95, strength: .92, minCmPerS: 14 };
  const clamp = (v, a, b) => Math.min(b, Math.max(a, v));

  // Where the pointer was at `t`: Catmull-Rom that stays inside each step
  function positionAt(s, t) {
    let next = 0;
    while (next < s.length && s[next].at <= t) next++;
    const last = s.length - 1;
    if (last < 0) return null;
    if (next === 0 || next > last) { const p = s[Math.min(next, last)]; return [p.x, p.y]; }
    const a = s[next - 1], b = s[next], before = s[Math.max(next - 2, 0)], after = s[Math.min(next + 1, last)];
    const u = (t - a.at) / (b.at - a.at);
    const curve = (p0, p1, p2, p3) => clamp(
      p1 + .5 * u * (p2 - p0 + u * (2 * p0 - 5 * p1 + 4 * p2 - p3 + u * (3 * (p1 - p2) + p3 - p0))),
      Math.min(p1, p2), Math.max(p1, p2));
    return [curve(before.x, a.x, b.x, after.x), curve(before.y, a.y, b.y, after.y)];
  }

  function distanceSince(s, from) {
    let prev = positionAt(s, from), sum = 0;
    if (!prev) return 0;
    for (const p of s) if (p.at > from) { sum += Math.hypot(p.x - prev[0], p.y - prev[1]); prev = [p.x, p.y]; }
    return sum;
  }

  // The copies to paint now, oldest first. Empty while the mouse is slow. Lengths in device pixels, times in ms.
  function ghosts(s, now, set, scale, shapePx) {
    const out = [];
    const way = distanceSince(s, now - set.length);
    if (way < 1 || set.length <= 0) return out;
    const min = set.minCmPerS * scale * 96 / 2.54;
    const ramp = clamp((way / (set.length / 1000) - min) / Math.max(min * .5, 1), 0, 1);
    if (ramp <= 0) return out;
    let reach = set.length;
    const maxWay = MAX_REACH_DIP * scale;
    if (way > maxWay) reach *= maxWay / way;
    // Even steps along the path, not in time: a mouse reports unevenly, and that would leave clumps in the trail
    const path = [];
    for (let i = 0, sum = 0, p = null; i <= PATH_STEPS; i++) {
      const q = positionAt(s, now - reach * (1 - i / PATH_STEPS));
      if (p) sum += Math.hypot(q[0] - p[0], q[1] - p[1]);
      path.push([q[0], q[1], sum]); p = q;
    }
    const long = path[PATH_STEPS][2], count = clamp(Math.ceil(long / COPY_GAP_PX), 2, MAX_COPIES);
    if (long < 1) return out;
    const overlap = clamp(shapePx * .5 * count / long, 1, count);
    for (let i = count, k = 1; i >= 1; i--) {
      const back = i / (count + 1), want = long * (1 - back);
      while (path[k][2] < want) k++;
      const a = path[k - 1], b = path[k], f = (want - a[2]) / (b[2] - a[2]);
      const wanted = clamp(set.strength * ramp * (1 - back) ** 1.4, 0, .98);
      out.push({ x: a[0] + (b[0] - a[0]) * f, y: a[1] + (b[1] - a[1]) * f, alpha: 1 - (1 - wanted) ** (1 / overlap) });
    }
    return out;
  }
  return { ghosts, positionAt, SET, JUMP_DIP_PER_S, REST };
})();

if (typeof document !== 'undefined') (() => {
  const { ghosts, SET, JUMP_DIP_PER_S, REST } = blurCore;
  const still = matchMedia('(prefers-reduced-motion:reduce)'), mouse = matchMedia('(hover:hover) and (pointer:fine)');
  const cv = document.getElementById('blur'), g = cv.getContext('2d'), box = document.getElementById('blurOn');
  if (!mouse.matches || !g) return;
  document.getElementById('blurRow').hidden = still.matches;

  // A page cannot read the picture of the real pointer, so the two Windows shapes are drawn here
  const SHAPES = {
    arrow: { w: 12, h: 19, hx: 0, hy: 0, d: 'M.5.6V16.6L4.2 13.1 6.6 18.6 9 17.6 6.7 12.2H11.6Z' },
    hand: { w: 17, h: 22, hx: 6, hy: 0, d: 'M4.6 13.4V2.1a1.6 1.6 0 0 1 3.2 0V7.6a1.5 1.5 0 0 1 2.9.3 1.5 1.5 0 0 1 2.9.5 1.5 1.5 0 0 1 2.8.8V14.5c0 4-2 6.9-5.4 6.9H9.6c-2.3 0-3.6-1-4.7-2.9L1 12.6c-.9-1.6 1.1-2.8 2.2-1.5Z' }
  };
  let scale = 1, pics = {}, samples = [], at = null, kind = 'arrow', lastMove = 0, on = false, dirty = false;
  function fit() {
    scale = devicePixelRatio; cv.width = innerWidth * scale; cv.height = innerHeight * scale; samples = [];
    for (const k in SHAPES) {
      const s = SHAPES[k], c = document.createElement('canvas'); c.width = Math.ceil((s.w + 1) * scale); c.height = Math.ceil((s.h + 1) * scale);
      const q = c.getContext('2d'), p = new Path2D(s.d); q.filter = `blur(${.6 * scale}px)`; q.scale(scale, scale); q.lineJoin = 'round';
      q.fillStyle = '#fff'; q.fill(p); q.lineWidth = .6; q.strokeStyle = 'rgba(0,0,0,.5)'; q.stroke(p); pics[k] = c;
    }
  }
  function clear() { if (dirty) { g.clearRect(0, 0, cv.width, cv.height); dirty = false; } }
  function frame() {
    const now = performance.now();
    clear();
    if (!at || !box.checked || still.matches) { on = false; samples = []; return; }
    const prev = samples[samples.length - 1], [x, y] = at;
    if (prev) {
      const step = Math.hypot(x - prev.x, y - prev.y);
      if (step > 0) lastMove = now;
      if (step > JUMP_DIP_PER_S * scale * (now - prev.at) / 1000) samples = [];
    }
    if (!prev || now > prev.at + .5) samples.push({ at: now, x, y });
    while (samples[1] && now - samples[1].at >= SET.length) samples.shift();
    const s = SHAPES[kind], list = ghosts(samples, now, SET, scale, Math.min(s.w, s.h) * scale);
    for (const c of list) { g.globalAlpha = c.alpha; g.drawImage(pics[kind], c.x - s.hx * scale, c.y - s.hy * scale); }
    dirty = list.length > 0;
    if (!dirty && now - lastMove >= REST) { on = false; samples = []; return; }
    requestAnimationFrame(frame);
  }
  addEventListener('pointermove', e => {
    if (e.pointerType !== 'mouse') return;
    // every point the mouse sent since the last frame, so a quick turn is a curve and not a corner
    if (on) for (const p of e.getCoalescedEvents?.() || []) {
      const last = samples[samples.length - 1];
      if (!last || p.timeStamp > last.at) samples.push({ at: p.timeStamp, x: p.clientX * scale, y: p.clientY * scale });
      lastMove = performance.now();
    }
    at = [e.clientX * scale, e.clientY * scale];
    kind = e.target.closest?.('a,button,summary,label,input') ? 'hand' : 'arrow';
    if (!on) { on = true; lastMove = performance.now(); requestAnimationFrame(frame); }
  }, { passive: true });
  document.documentElement.addEventListener('pointerleave', () => { at = null; });
  addEventListener('resize', fit); fit();
})();
if (typeof module !== 'undefined') module.exports = blurCore;
