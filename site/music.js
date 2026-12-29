// The beat of a real song, shown the way the app shows it. Levels: beat.js. Bars: expand_spectrum_bars() in
// crates/win_shell/src/audio_viz.rs, bell shape: draw_media_bars(), rim: compute_beat_rim_geometry().
function beatAt(t, n = 28) {
  const raw = beatAt.raw ||= Uint8Array.from(atob(BEAT.rows), c => c.charCodeAt(0)), count = raw.length / 9;
  const p = ((t % BEAT.len) + BEAT.len) % BEAT.len / BEAT.len * count, a = Math.floor(p) % count, b = (a + 1) % count, f = p - Math.floor(p);
  const at = i => (raw[a * 9 + i] * (1 - f) + raw[b * 9 + i] * f) / 255, beat = at(8);
  return { beat, bars: Array.from({ length: n }, (_, i) => {
    const u = i / (n - 1), dist = Math.abs(u - .5) * 2, skew = (u < .5 ? -.28 : .28) * (1 - dist * .5);
    const band = Math.min(7, Math.max(0, dist * 6.8 + skew + .15)), k = Math.floor(band), g = band - k;
    const e = at(k) * (1 - g) + at(Math.min(7, k + 1)) * g, bell = .14 + .86 * (.5 - .5 * Math.cos(2 * Math.PI * u));
    return Math.min(1, (e + beat * (1 - dist) ** 2 * .38) * (.86 + .14 * Math.sin(Math.PI * u))) * bell;
  }) };
}

if (typeof document !== 'undefined') (() => {
  const stage = document.getElementById('tune'), sound = document.getElementById('sound'), section = document.getElementById('music');
  const still = matchMedia('(prefers-reduced-motion:reduce)').matches;
  // Every place and size below is measured on the app itself, in its own units: at(x, y) is the middle of the left edge
  const at = (x, y, w, h) => `style="--x:${x};--y:${y}${w ? ';--w:' + w : ''}${h ? ';--h:' + h : ''}"`, ic = (n, x, y, dim) => `<span class="t-ic${dim ? ' faint' : ''}" ${at(x, y)}>${glyph(n)}</span>`;
  const text = (x, y, cls, t) => `<span class="t-tx ${cls}" ${at(x, y)}>${t}</span>`, right = (x, y, cls, t) => `<span class="t-tx r ${cls}" ${at(x, y)}>${t}</span>`;
  const art = (x, y, s) => `<img src="media/art.webp" alt="" ${at(x, y, s, s)}>`, line = (x, y, w) => `<i class="t-line" ${at(x, y, w, 4)}><u></u></i>`, wave = (x, y, w, h, n) => `<canvas data-n="${n}" ${at(x, y, w, h)}></canvas>`;
  const playKey = (x, y, s) => `<button data-play class="${s ? '' : 'bare'}" ${at(x, y, s || 36, s || 36)}></button>`, rim = '<div class="rim soft"></div><div class="rim"></div>', cut = (x, y, w) => `<hr ${at(x, y, w, 1)}>`;
  stage.innerHTML = `<div class="t-bar"><b>GlassShell</b><canvas class="t-pill" data-n="5"></canvas><div class="t-now">Flow State — Punch Deck ${glyph('prev')}<span class="t-state"></span>${glyph('next')}</div></div>
    <div class="t-card t-widget" role="group" aria-label="Media widget">${rim}${art(16, 52, 72)}${text(102, 43, 'big', 'Flow State')}${text(102, 64.5, 'mid', 'Punch Deck')}${wave(317, 53, 27, 16, 5)}
      ${line(16, 103, 332)}${text(16, 117.5, 'num now', '')}${right(16, 117.5, 'num left', '')}${ic('prev', 132, 149, 1)}${playKey(182, 149)}${ic('next', 232, 149, 1)}</div>
    <div class="t-card t-island" role="group" aria-label="Glass Island">${rim}<div class="t-tabs" ${at(15, 29.5, 296, 28)}></div><div class="t-tab" ${at(17, 29.5, 76, 24)}></div>
      ${ic('home', 35, 29.5)}${text(48, 29.5, 'tab', 'Home')}${ic('shelf', 120, 29.5)}${ic('ears', 174, 29.5)}${ic('bell', 228, 29.5)}${ic('sound', 282, 29.5)}${ic('timer', 337, 29.5)}${ic('mic', 373, 29.5)}
      ${art(15, 83.5, 56)}${text(85, 65, 't-src', 'Microsoft Edge ‹ ›')}${text(85, 86, 'big', 'Flow State')}${text(85, 104, 'mid faint', 'Punch Deck')}${wave(15, 129.5, 372, 32, 28)}
      ${text(15, 156, 'num now', '')}${line(55, 156, 292)}${right(15, 156, 'num all', '')}${ic('shuffle', 103, 188.5, 1)}${ic('prev', 151, 188.5, 1)}${playKey(183, 188.5, 36)}${ic('next', 251, 188.5, 1)}${ic('repeat', 299, 188.5, 1)}${cut(15, 214.5, 372)}
      ${[['search', 'Search', 58], ['cc', 'Control Center', 153], ['grid', 'Widgets', 248], ['gear', 'Settings', 343]].map(([n, t, x]) => ic(n, x, 240) + text(x, 258.5, 'mid c', t)).join('')}</div>
    <div class="t-card t-player" role="group" aria-label="Media player">${rim}<div class="t-tabs" ${at(11.5, 22, 320, 24)}></div><div class="t-tab on" ${at(14, 22, 156, 19)}></div>${text(92, 22, 'tab c', '● Microsoft Edge')}${text(250, 22, 'tab c', 'Spotify')}
      ${art(15.5, 78, 56)}${text(85.5, 59.5, 't-src', 'Microsoft Edge ↗')}${text(85.5, 79.5, 'big less', 'Flow State')}${text(85.5, 98.5, 'mid', 'Punch Deck')}${wave(15.5, 133, 312, 34, 28)}
      ${text(15.5, 162.5, 'num now', '')}${line(55.5, 162.5, 232)}${right(15.5, 162.5, 'num all', '')}${ic('prev', 121.5, 194, 1)}${playKey(155.5, 194, 32)}${ic('next', 221.5, 194, 1)}${cut(15.5, 218.5, 312)}
      ${text(15.5, 231, 'mid', 'Microsoft Edge • Stream')}${ic('sound', 27.5, 252)}<input type="range" min="0" max="100" value="40" aria-label="Song volume" ${at(47.5, 252, 244, 28)}>${right(15.5, 252, 'num vol', '')}</div>`;
  const all = s => [...stage.querySelectorAll(s)], waves = all('canvas').map(c => ({ c, g: c.getContext('2d'), n: +c.dataset.n }));
  const buttons = all('[data-play]'), fills = all('.t-line u'), now = all('.now'), left = all('.left'), state = stage.querySelector('.t-state'), volume = stage.querySelector('input'), volText = stage.querySelector('.vol');
  const loud = () => volume.value / 100 * .7, put = (els, s) => els.forEach(e => { if (e.textContent !== s) e.textContent = s; });
  let moving = true, seen = false, asked = 0, pos = 0, last = 0, ctx, gain, clip, source, begun = 0, level = 1;

  function fit() { for (const w of waves) { const r = w.c.getBoundingClientRect(); w.c.width = r.width * devicePixelRatio; w.c.height = r.height * devicePixelRatio; } draw(); }
  function draw() {
    const { beat, bars } = beatAt(pos), pulse = beat * level, kick = pulse ** .85;
    stage.style.setProperty('--kick', kick.toFixed(3)); stage.style.setProperty('--soft', (pulse ** .8).toFixed(3));
    for (const { c, g, n } of waves) {
      const W = c.width, H = c.height, small = n === 5, side = c.className ? W * .22 : 0, step = (W - side * 2) / (n - 1 + .4), wide = Math.max(1, step * (small ? .5 : .32)), dot = Math.min(H, wide * (small ? 1.3 : 1));
      g.clearRect(0, 0, W, H);
      const ink = g.createLinearGradient(side, 0, W - side, 0); ink.addColorStop(0, '#a855f7'); ink.addColorStop(1, '#38bdf8'); g.fillStyle = ink;
      for (let i = 0; i < n; i++) {
        const v = bars[small ? 6 + i * 4 : i] * level, h = dot + ((c.className ? H * .7 : H) - dot) * v;
        g.globalAlpha = .45 + .55 * Math.min(1, v * 1.6); g.beginPath(); g.roundRect(side + i * step, (H - h) / 2, wide, h, wide / 2); g.fill();
      }
    }
    const sec = BEAT.start + pos % BEAT.len, mmss = s => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
    fills.forEach(f => { f.style.transform = `scaleX(${sec / BEAT.song})`; });
    put(now, mmss(sec)); put(left, '−' + mmss(BEAT.song - sec));
  }
  function tick(now) {
    const dt = Math.min(.05, (now - last) / 1000); last = now;
    // with sound on, the clock is the sound itself, minus what is still on its way to the speakers
    if (source) pos = Math.max(0, ctx.currentTime - begun - (ctx.outputLatency || 0)); else if (moving) pos += dt;
    level += ((moving ? 1 : 0) - level) * (1 - Math.exp(-dt / .13)); if (level < .004) level = 0;
    draw();
    if (seen && (moving || level)) asked = requestAnimationFrame(tick); else asked = 0;
  }
  function wake() { if (!still && seen && !asked) { last = performance.now(); asked = requestAnimationFrame(tick); } }
  function label() {
    sound.textContent = source ? 'Pause the song' : 'Play with sound';
    state.innerHTML = glyph(moving ? 'pause' : 'play');
    for (const b of buttons) { b.innerHTML = state.innerHTML; b.setAttribute('aria-label', moving ? 'Pause' : 'Play with sound'); }
  }
  function hush() {
    if (!source) return;
    const s = source; source = null; gain.gain.setTargetAtTime(0, ctx.currentTime, .06); s.stop(ctx.currentTime + .4);
  }
  async function play() {
    sound.disabled = true;
    try {
      ctx ||= new AudioContext(); await ctx.resume();
      if (!clip) { const r = await fetch('media/flow-state.mp3'); if (!r.ok) throw Error('song: ' + r.status); clip = await ctx.decodeAudioData(await r.arrayBuffer()); }
      hush();
      pos %= BEAT.len; begun = ctx.currentTime + .03 - pos;
      gain = ctx.createGain(); const soft = ctx.createBiquadFilter(); soft.type = 'lowpass'; soft.frequency.value = 1400; soft.Q.value = .5; gain.connect(soft).connect(ctx.destination); // quiet and muffled, the kick stays
      gain.gain.setValueAtTime(0, ctx.currentTime); gain.gain.setTargetAtTime(loud(), ctx.currentTime, .25);
      source = ctx.createBufferSource(); source.buffer = clip; source.loop = true; source.loopStart = BEAT.lead; source.loopEnd = BEAT.lead + BEAT.len;
      source.connect(gain); source.start(ctx.currentTime + .03, BEAT.lead + pos); moving = true;
    } catch (e) { console.warn(e); moving = true; }
    sound.disabled = false; label(); wake();
  }
  sound.onclick = () => { if (source) { hush(); moving = false; label(); } else play(); };
  buttons.forEach(b => { b.onclick = () => { if (moving) { hush(); moving = false; label(); wake(); } else play(); }; });
  volume.oninput = () => {
    volText.textContent = volume.value + '%'; volume.style.setProperty('--v', volume.value + '%');
    if (source) gain.gain.setTargetAtTime(loud(), ctx.currentTime, .04);
  };
  volume.oninput(); put(all('.all'), '3:16');
  new IntersectionObserver(([e]) => {
    seen = e.isIntersecting;
    if (!seen && source) { hush(); label(); }
    wake();
  }).observe(section);
  document.addEventListener('visibilitychange', () => { if (document.hidden) { hush(); label(); } });
  if (still) { let best = 0; for (let t = 0; t < BEAT.len; t += .1) if (beatAt(t).beat > beatAt(best).beat) best = t; pos = best; sound.hidden = true; }
  new ResizeObserver(fit).observe(stage); label();
})();
if (typeof module !== 'undefined') module.exports = { beatAt };
