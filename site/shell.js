// A small working GlassShell for the page. Sizes, springs and the Dock wave come from the app:
// crates/dock/src/model.rs, crates/topbar/src/notch_island, crates/core/src/{spring,design}.rs
'use strict';

// Dock: size an icon wants when the pointer is `dist` away from its middle
function dockSize(dist, base, max, range, env) {
  return dist < range ? base + (max - base) * .5 * (1 + Math.cos(Math.PI * dist / range)) * env : base;
}
// Island header: widths of the tabs while the lit part stands at `at` (header.rs, tab_layout)
function tabLayout(strip, at, need) {
  const n = need.length, from = Math.min(n - 1, Math.max(0, Math.floor(at))), to = Math.min(n - 1, from + 1), part = at - from;
  const lit = Math.max(strip / n, Math.min(strip - 32 * (n - 1), need[from] + (need[to] - need[from]) * part));
  const closed = (strip - lit) / (n - 1), open = need.map((_, i) => Math.max(0, 1 - Math.abs(i - at)));
  return { lit, x: at * closed, open, widths: open.map(o => closed + (lit - closed) * o) };
}
// Search does math: + - * / ^ ( ) and decimals. Returns null for anything else.
function calc(text) {
  const t = text.replace(/\s+/g, '').replace(/×/g, '*').replace(/÷/g, '/').replace(/,/g, '.');
  if (!/^[\d.+\-*/^()]+$/.test(t) || !/\d[+\-*/^]/.test(t)) return null;
  let i = 0;
  const unit = () => {
    if (t[i] === '-') { i++; return -power(); }
    if (t[i] === '(') { i++; const v = sum(); if (t[i++] !== ')') throw 0; return v; }
    const m = /^(\d+\.?\d*|\.\d+)/.exec(t.slice(i)); if (!m) throw 0; i += m[0].length; return +m[0];
  };
  const power = () => { const a = unit(); if (t[i] === '^') { i++; return a ** power(); } return a; };
  const term = () => { let a = power(); while (t[i] === '*' || t[i] === '/') a = t[i++] === '*' ? a * power() : a / power(); return a; };
  const sum = () => { let a = term(); while (t[i] === '+' || t[i] === '-') a = t[i++] === '+' ? a + term() : a - term(); return a; };
  try { const v = sum(); return i === t.length && Number.isFinite(v) ? +v.toPrecision(12) : null; } catch { return null; }
}

// Icons of both live scenes
const GLYPHS = {
  home: '<path d="M2.5 7.5 8 3l5.5 4.5M4 6.8V13h8V6.8"/>', shelf: '<path d="M2 9h3.5l1 2h3l1-2H14M2 9l2-6h8l2 6v4H2z"/>',
  ears: '<path d="M2.5 11V8.5a5.5 5.5 0 0 1 11 0V11"/><rect x="2" y="9.5" width="3" height="4.5" rx="1.4"/><rect x="11" y="9.5" width="3" height="4.5" rx="1.4"/>',
  bell: '<path d="M4 11V7a4 4 0 0 1 8 0v4l1 1.2H3zM6.7 14h2.6"/>', sound: '<path d="M2 6v4h2.5L8 13V3L4.5 6z" fill="currentColor"/><path d="M10.3 5.8a3 3 0 0 1 0 4.4M12.2 4a5.6 5.6 0 0 1 0 8"/>',
  timer: '<circle cx="8" cy="9" r="5"/><path d="M8 9V6.4M6.4 1.8h3.2"/>', mic: '<rect x="6" y="2" width="4" height="7.5" rx="2"/><path d="M3.8 7.8a4.2 4.2 0 0 0 8.4 0M8 12v2"/>',
  search: '<circle cx="7" cy="7" r="4.3"/><path d="m10.3 10.3 3.4 3.4"/>', cc: '<rect x="2" y="2.6" width="12" height="4.6" rx="2.3"/><rect x="2" y="8.8" width="12" height="4.6" rx="2.3"/><circle cx="11.4" cy="4.9" r="1"/><circle cx="4.6" cy="11.1" r="1"/>',
  grid: '<g fill="currentColor" stroke="none"><rect x="2.5" y="2.5" width="4.8" height="4.8" rx="1.3"/><rect x="8.7" y="2.5" width="4.8" height="4.8" rx="1.3"/><rect x="2.5" y="8.7" width="4.8" height="4.8" rx="1.3"/><rect x="8.7" y="8.7" width="4.8" height="4.8" rx="1.3"/></g>',
  gear: '<circle cx="8" cy="8" r="2"/><circle cx="8" cy="8" r="4.6"/><path d="M8 1.8v1.6M8 12.6v1.6M1.8 8h1.6M12.6 8h1.6M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M12.4 3.6l-1.1 1.1M4.7 11.3l-1.1 1.1"/>',
  wifi: '<path d="M2 6.6a8.6 8.6 0 0 1 12 0M4.1 8.9a5.6 5.6 0 0 1 7.8 0M6.1 11a2.8 2.8 0 0 1 3.8 0"/><circle cx="8" cy="12.8" r=".6" fill="currentColor"/>', bt: '<path d="m4.6 5 6.6 6L8 13.8V2.2L11.200 5l-6.600 6"/>',
  moon: '<path d="M12.600 9.800A5.400 5.400 0 1 1 6.600 2.900a4.400 4.400 0 0 0 6 6.900z" fill="currentColor"/>', sun: '<circle cx="8" cy="8" r="2.600" fill="currentColor"/><path d="M8 1.800v1.500M8 12.700v1.500M1.800 8h1.500M12.700 8h1.500M3.600 3.600l1 1M11.400 11.400l1 1M12.400 3.600l-1 1M4.600 11.400l-1 1"/>',
  leaf: '<path d="M3 13c.500-6 4-10 10.500-10 0 6.500-3 9.500-7 9.500-3 0-3.500-3-1.500-5M3 13l5-5.500"/>', dark: '<circle cx="8" cy="8" r="5.200"/><path d="M8 2.800a5.200 5.200 0 0 1 0 10.400z" fill="currentColor"/>',
  power: '<path d="M8 2v5.500M4.800 4.200a5 5 0 1 0 6.400 0"/>', pc: '<rect x="2" y="3" width="12" height="8" rx="1.500"/><path d="M6 13.500h4"/>',
  play: '<path d="M5 3v10l8-5z" fill="currentColor"/>', pause: '<path d="M5.500 3.500v9M10.500 3.500v9" stroke-width="2.600"/>', prev: '<path d="M12.500 3.500v9L6 8z" fill="currentColor"/><path d="M4 3.500v9"/>', next: '<path d="M3.500 3.500v9L10 8z" fill="currentColor"/><path d="M12 3.500v9"/>',
  shuffle: '<path d="M2 4.500h2.500L10.500 11.500H14M2 11.500h2.500l2-2.300M8.500 6.800l2-2.300H14M12.300 2.800 14 4.500l-1.700 1.700M12.300 9.800 14 11.500l-1.700 1.700"/>', repeat: '<path d="M2.500 8V6.500a2 2 0 0 1 2-2H13M11.300 2.800 13 4.500l-1.700 1.700M13.500 8v1.500a2 2 0 0 1-2 2H3M4.700 13.200 3 11.500l1.700-1.700"/>',
  swap: '<path d="M2 5h12M11.4 2.4 14 5l-2.6 2.6M14 11H2M4.6 8.4 2 11l2.6 2.6"/>'
};
const glyph = (n, s = 16) => `<svg viewBox="0 0 16 16" width="${s}" height="${s}" aria-hidden="true">${GLYPHS[n]}</svg>`;

function glassStage(box, { Spring, still, onOpen, wake }) {
  const APPS = [['explorer', 'File Explorer'], ['edge', 'Microsoft Edge'], ['code', 'Visual Studio Code'], ['paint', 'Paint'], ['calc', 'Calculator'], ['notepad', 'Notepad'], ['clock', 'Clock'], ['settings', 'Settings'],
    ['store', 'Microsoft Store'], ['camera', 'Camera'], ['snip', 'Snipping Tool'], ['terminal', 'Terminal'], ['word', 'Word'], ['excel', 'Excel'], ['powerpoint', 'PowerPoint']];
  const NAME = Object.fromEntries(APPS);
  const g = glyph;
  const icon = id => `<i class="ico" style="background-position:${APPS.findIndex(a => a[0] === id) / 14 * 100}% 0"></i>`;

  // ── Markup ───────────────────────────────────────────────────────────────
  const TILES = [['wifi', 'Home', 1], ['bt', 'AirPods Pro', 1], ['moon', 'Focus / DND', 0], ['sun', 'Night Light', 0], ['leaf', 'Energy saver', 0], ['dark', 'Dark Mode', 1]];
  const TABS = [['home', 'Home'], ['shelf', 'Shelf'], ['ears', 'Devices'], ['bell', 'Notifications'], ['sound', 'Sound']];
  const player = '<img class="art" src="media/art.webp" width="56" height="56" alt=""><div class="song"><b>Flow State</b><span>Punch Deck</span></div>';
  const slider = (id, label, glyph) => `<div class="slider" id="${id}" role="slider" tabindex="0" aria-label="${label}" aria-valuemin="0" aria-valuemax="100"><i></i>${glyph ? g(glyph, 18) : ''}</div>`;
  box.innerHTML = `<div class="desk dark-ui"><img class="wp" alt=""><img class="wp" alt="">
  <div class="clockw glass" aria-hidden="true"><i></i><i></i><i></i></div>
  <div class="win"><header><span></span><button aria-label="Close window">✕</button></header><div class="body"></div></div>
  <div class="bar"><b><img src="icon.svg" width="16" height="16" alt="">GlassShell</b>
    <div class="mid"><time></time><span class="deg">${g('sun', 15)}22°</span><button class="pill" data-open="island" aria-label="Glass Island"><i></i><i></i><i></i><i></i><i></i></button></div>
    <div class="end">${g('bt')}${g('wifi')}${g('sound')}<button data-open="control" aria-label="Control Center">${g('cc', 18)}</button></div></div>
  <div class="tip glass" aria-hidden="true"></div>
  <div class="dock glass">
    <button data-open="start" aria-label="Start menu" data-tip="Start"><i class="ico tile start">${g('grid', 26)}</i></button><button data-open="search" aria-label="Search" data-tip="Search"><i class="ico tile find">${g('search', 26)}</i></button>
    ${APPS.slice(0, 8).map(([id, n]) => `<button data-app="${id}" aria-label="${n}" data-tip="${n}">${icon(id)}<u></u></button>`).join('')}</div>

  <div class="panel glass" data-p="start" role="group" aria-label="Start menu"><div class="st-main"><button class="field" data-open="search">${g('search')}Search apps, settings and files</button>
    <div class="row"><b>Pinned</b><button class="chip" data-do="all">All apps</button></div><div class="pins"></div></div>
    <div class="side"><span class="me">A</span><b>Alex</b>${['Documents', 'Downloads', 'Music', 'Pictures'].map(n => `<button data-folder="${n}">${icon('explorer')}${n}</button>`).join('')}<button class="chip" data-do="sleep">Power</button></div></div>

  <div class="panel glass" data-p="search" role="group" aria-label="Search"><label class="ask">${g('search', 20)}<input type="text" autocomplete="off" spellcheck="false" aria-label="Search apps or do math" placeholder="Search or calculate"><kbd>Alt+Space</kbd></label><div class="found" aria-live="polite"></div></div>

  <div class="panel glass" data-p="control" role="group" aria-label="Control Center"><div class="media">${player}<button class="round" data-do="play" aria-label="Play or pause"></button></div>
    <div class="tiles">${TILES.map(([gl, n, on]) => `<div><button data-tile="${gl}" aria-pressed="${!!on}" aria-label="${n}">${g(gl, 18)}</button><span>${n}</span></div>`).join('')}</div>
    <div class="line">${slider('bright', 'Brightness', 'sun')}<output></output></div><div class="line">${slider('vol', 'Volume', 'sound')}<output></output></div>
    <div class="foot"><span class="chip">80%</span><button class="round" data-do="sleep" aria-label="Turn the screen off">${g('power')}</button><button class="round" data-app="settings" aria-label="Settings">${g('gear')}</button></div></div>

  <div class="panel glass" data-p="switch" role="group" aria-label="Window switcher"></div>

  <div class="island glass" role="group" aria-label="Glass Island"><div class="in">
    <div class="head"><div class="tabs"><i class="lit"></i>${TABS.map(([gl, n], i) => `<button data-tab="${i}" aria-label="${n}">${g(gl, 14)}<span>${n}</span></button>`).join('')}</div>
      <button class="sw" data-do="focus" aria-pressed="false" aria-label="Focus timer">${g('timer', 14)}</button><button class="sw" data-do="mic" aria-pressed="false" aria-label="Mute the microphone">${g('mic', 14)}</button></div>
    <div class="page"><div class="media">${player.replace('Punch Deck', 'Punch Deck · Microsoft Edge')}</div><div class="wave">${'<i></i>'.repeat(28)}</div><div class="times"><span></span>${slider('seek', 'Song position')}<span></span></div>
      <div class="keys">${g('shuffle')}<button data-do="prev" aria-label="Previous">${g('prev')}</button><button class="round" data-do="play" aria-label="Play or pause"></button><button data-do="next" aria-label="Next">${g('next')}</button>${g('repeat')}</div>
      <div class="quick"><button data-open="search">${g('search')}Search</button><button data-open="control">${g('cc')}Control Center</button><button data-do="widgets">${g('grid')}Widgets</button><button data-app="settings">${g('gear')}Settings</button></div></div>
    <div class="page list"></div></div></div>
  <div class="night"></div><div class="dim"></div><button class="off" hidden>Click to wake the screen</button></div>`;

  const $ = s => box.querySelector(s), $$ = s => [...box.querySelectorAll(s)];
  const desk = $('.desk'), dock = $('.dock'), tip = $('.tip'), island = $('.island'), win = $('.win'), pill = $('.pill'), ask = $('.ask input'), found = $('.found');
  let W = 800, H = 500, S = 1, small = false;

  // ── Windows ──────────────────────────────────────────────────────────────
  const line = (n, ...c) => `<p style="padding-left:${n * 14}px">${c.map(([w, k]) => `<s style="width:${w}px;background:${k}"></s>`).join('')}</p>`;
  const BODY = {
    code: `<div class="b-code">${line(0, [34, '#ff7b9c'], [90, '#7cc7ff'], [40, '#d6deeb'])}${line(0)}${line(0, [150, '#7e92ad'])}${line(0, [22, '#ff7b9c'], [48, '#7cc7ff'], [96, '#d6deeb'])}${line(1, [30, '#ff7b9c'], [70, '#d6deeb'], [120, '#ffcb6b'])}${line(1, [60, '#7cc7ff'], [140, '#c3e88d'])}${line(2, [40, '#ff7b9c'], [90, '#d6deeb'], [54, '#ffcb6b'])}${line(2, [170, '#7cc7ff'])}${line(1, [80, '#d6deeb'])}${line(0, [10, '#d6deeb'])}</div>`,
    edge: '<div class="b-web"><h4>GlassShell</h4><p>A glass desktop for Windows. One folder, one file.</p><div></div></div>',
    notepad: '<div class="b-note">Weekend<br><br>Water the plants<br>Back up the photos<br>Long walk by the sea<br>Try the new bakery</div>'
  };
  const body = id => BODY[id] || `<div class="b-app">${icon(id)}</div>`;
  const title = { code: 'main.rs', edge: 'New tab', notepad: 'notes.txt' };
  let wins = ['code', 'edge', 'notepad'], active = null, folder = '';
  const winS = new Spring(0, [341.5, 28.8]);
  const label = id => id === 'explorer' && folder ? folder : title[id] || NAME[id];
  function launch(id) {
    const at = used = dockItems.find(d => d.id === id);
    if (active === id && !panel) { active = null; winS.t = 0; mark(); wake(); return; }
    if (at && !still) at.hop.v = -680;
    wins = [id, ...wins.filter(w => w !== id)]; active = id;
    win.querySelector('.body').innerHTML = body(id); win.querySelector('header span').textContent = label(id);
    winS.x = Math.min(winS.x, .6); winS.t = 1; open(null); mark();
  }
  win.querySelector('button').onclick = () => { wins = wins.filter(w => w !== active); active = null; winS.t = 0; mark(); wake(); };
  function mark() { for (const d of dockItems) if (d.id) d.el.dataset.on = active === d.id ? 2 : wins.includes(d.id) ? 1 : 0; }

  // ── Dock ─────────────────────────────────────────────────────────────────
  const MAG = [430, 41], SNAP = [986.96, 56.55], SPACE = [273.4, 30.42], BOUNCE = [320, 12];
  const dockItems = [...dock.children].map(el => ({ el, id: el.dataset.app, size: new Spring(54, MAG), hop: new Spring(0, BOUNCE), cx: 0 }));
  const env = new Spring(0, SPACE);
  let mx = null, wave = null, sweep = 0, hot = null, used = null;
  const inDesk = e => { const r = desk.getBoundingClientRect(); return [(e.clientX - r.left) / S, (e.clientY - r.top) / S]; };
  dock.addEventListener('pointermove', e => { sweep = 0; mx = inDesk(e)[0]; wake(); });
  dock.addEventListener('pointerleave', () => { if (!sweep) mx = null; wake(); });
  dock.addEventListener('pointercancel', () => { mx = null; wake(); });
  function stepDock(dt) {
    const base = small ? 50 : 54, max = still ? base + 10 : small ? 74 : 90, gap = 8, list = dockItems.filter(d => d.el.offsetParent);
    if (sweep) {                                        // shows the wave once, until a real pointer comes
      sweep = Math.max(0, sweep - dt); const t = 1 - sweep / 1.8, half = list.length * (base + gap) / 2;
      mx = sweep ? W / 2 - half + half * 2 * (t * t * (3 - 2 * t)) * .8 : null;
    }
    wave = mx === null ? null : wave === null || still ? mx : wave + (mx - wave) * (1 - Math.exp(-dt / .022));
    env.t = mx === null ? 0 : 1; [env.k, env.c] = mx === null ? SNAP : SPACE;
    let busy = env.step(dt) || sweep > 0 || (wave !== null && Math.abs(mx - wave) > .02);
    const e = Math.min(1, Math.max(0, env.x)), rest = list.length * base + gap * (list.length - 1);
    let x = (W - rest) / 2;
    for (const d of list) {
      const mid = x + base / 2, ref = d.cx ? mid * .55 + d.cx * .45 : mid; x += base + gap;
      d.size.t = wave === null ? base : dockSize(Math.abs(wave - ref), base, max, 170, e);
      const before = d.size.x; busy = d.size.step(dt) || busy;
      if (wave !== null) { const f = e * e; d.size.x += (d.size.t - d.size.x) * f; d.size.v *= 1 - f; }
      busy = d.hop.step(dt) || Math.abs(d.size.x - before) > .01 || busy;
    }
    x = (W - list.reduce((s, d) => s + d.size.x, 0) - gap * (list.length - 1)) / 2;
    dock.style.width = W - x * 2 + 28 + 'px'; dock.style.height = base + 20 + 'px';
    let near = null;
    for (const d of list) {
      d.cx = x + d.size.x / 2; x += d.size.x + gap;
      d.el.style.width = d.el.style.height = d.size.x + 'px'; d.el.style.transform = `translateY(${Math.min(0, d.hop.x)}px)`;
      if (wave !== null && Math.abs(wave - d.cx) <= d.size.x / 2 + 4) near = d;
    }
    if (near !== used) used = null;                     // a clicked icon shows no preview until the pointer leaves it
    showTip(near && near !== used && e > .5 && !panel ? near : null);
    return busy;
  }
  function showTip(d) {
    if (d !== hot) {
      hot = d;
      if (d) {
        const thumb = d.id && wins.includes(d.id);
        tip.className = 'tip glass on' + (thumb ? ' pre' : '');
        tip.innerHTML = thumb ? `<b>${label(d.id)}</b><div class="thumb"><div>${body(d.id)}</div></div>` : d.el.dataset.tip;
      } else tip.classList.remove('on');
    }
    if (d) { const w = tip.offsetWidth; tip.style.left = Math.min(W - w - 6, Math.max(6, d.cx - w / 2)) + 'px'; tip.style.bottom = 20 + d.size.x + 14 + 'px'; }
  }

  // ── Panels: one open at a time ───────────────────────────────────────────
  const POP = [541.5, 39.56], POPX = [1366, 72.44], MORPH = [410, 33.5];
  const panels = $$('.panel').map(el => ({ el, name: el.dataset.p, s: new Spring(0, POP), fit: 1 }));
  const isl = new Spring(0, MORPH), tabS = new Spring(0, MORPH);
  let panel = null, tab = 0, typing = null;
  function open(name, tell = true) {
    clearInterval(typing);
    panel = name;
    if (name === 'switch') drawSwitch();
    if (name === 'search') { ask.value = ''; find(); }
    for (const p of panels) { p.s.t = +(p.name === name); if (p.s.t) p.el.style.visibility = 'visible'; /* so that it can take the focus now */ [p.s.k, p.s.c] = p.s.t ? POP : POPX; }
    isl.t = +(name === 'island');
    if (tell) onOpen(name || 'dock');
    wake();
  }
  // The page asks for a feature: show it, and let it demonstrate itself once
  function feature(name) {
    if (name === 'dock') { open(null, false); active = null; winS.t = 0; mark(); if (!still) sweep = 1.8; }
    else {
      sweep = 0; mx = null; open(name, false);
      if (name === 'island' && !still) playing = true;
      if (name === 'search') {
        const word = '12*8'; let n = 0;
        if (still) { ask.value = word; find(); } else typing = setInterval(() => { ask.value = word.slice(0, ++n); find(); if (n >= word.length) clearInterval(typing); }, 140);
      }
    }
    glyphs();
  }

  // ── Search and Start ─────────────────────────────────────────────────────
  let hits = [], sel = 0;
  function find() {
    const q = ask.value.trim(), low = q.toLowerCase(), v = calc(q);
    hits = [];
    if (v !== null) hits.push([`<em>=</em><b>${v}</b>`, 'Calculator', () => { ask.value = String(v); find(); }]);
    if (q) for (const [id, n] of APPS) if (hits.length < 4 && n.toLowerCase().split(' ').some(w => w.startsWith(low)) | n.toLowerCase().startsWith(low)) hits.push([icon(id) + n, 'App', () => launch(id)]);
    if (q && 'dark mode'.startsWith(low)) hits.push([g('dark', 18) + 'Dark Mode', 'Setting', () => toggle('dark')]);
    if (!q) for (const id of ['edge', 'paint', 'calc']) hits.push([icon(id) + NAME[id], 'App', () => launch(id)]);
    sel = 0; found.textContent = '';
    if (!hits.length) found.innerHTML = '<p>Nothing here. On your PC it also finds files and the web.</p>';
    hits.forEach(([html, kind, run], i) => { const b = document.createElement('button'); b.innerHTML = `${html}<small>${kind}</small>`; b.onclick = run; b.onpointerenter = () => { sel = i; lightRow(); }; found.append(b); });
    lightRow();
  }
  const lightRow = () => [...found.children].forEach((b, i) => b.classList.toggle('sel', i === sel));
  ask.addEventListener('input', () => { clearInterval(typing); find(); });
  ask.addEventListener('pointerdown', () => { if (/^12/.test(ask.value)) { clearInterval(typing); ask.value = ''; find(); } });
  ask.addEventListener('keydown', e => {
    const d = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (d && hits.length) { e.preventDefault(); sel = (sel + d + hits.length) % hits.length; lightRow(); }
    if (e.key === 'Enter' && hits[sel]) hits[sel][2]();
  });
  let all = false;
  function pins() {
    const list = all ? [...APPS].sort((a, b) => a[1].localeCompare(b[1])) : [1, 2, 3, 4, 6, 5, 10, 9, 8, 7, 11, 0, 12, 13, 14].map(i => APPS[i]);
    $('.pins').innerHTML = list.map(([id, n]) => `<button data-app="${id}">${icon(id)}<span>${n.replace('Visual Studio Code', 'VS Code')}</span></button>`).join('');
    $('.st-main .row b').textContent = all ? 'All apps' : 'Pinned'; $('[data-do=all]').textContent = all ? 'Pinned' : 'All apps';
  }

  // ── Window switcher ──────────────────────────────────────────────────────
  function drawSwitch() {
    const el = $('[data-p=switch]'), list = [...wins.slice(0, small ? 3 : 5), null];
    el.style.gridTemplateColumns = `repeat(${list.length > 4 ? 3 : 2},216px)`; el.textContent = '';
    list.forEach((id, i) => {
      const b = document.createElement('button'); b.className = 'card' + (i === Math.min(1, list.length - 1) ? ' sel' : '');
      b.innerHTML = id ? `<span>${icon(id)}${label(id)}</span><div class="thumb"><div>${body(id)}</div></div>` : `<span>${g('pc', 18)}Desktop</span><div class="thumb pc">${g('pc', 34)}</div>`;
      const light = () => el.querySelectorAll('.card').forEach(c => c.classList.toggle('sel', c === b));
      b.onpointerenter = b.onfocus = light;
      b.onclick = () => { if (id) { active = null; launch(id); } else { active = null; winS.t = 0; open(null); mark(); } };
      el.append(b);
    });
    measure();
  }
  $('[data-p=switch]').addEventListener('keydown', e => {
    const d = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key]; if (!d) return;
    e.preventDefault(); const c = [...e.currentTarget.children]; c[(c.indexOf(document.activeElement) + d + c.length) % c.length].focus();
  });

  // ── Player, timer, switches ──────────────────────────────────────────────
  const SONG = 196;
  let playing = false, pos = 60, focus = 0, beat = 0, shown = '';
  const bars = $$('.wave i'), dots = [...pill.children].map(e => e), tabsEl = $('.tabs'), tabB = $$('.tabs button');
  const mmss = s => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
  const val = {};
  function bind(id, start, on) {
    const el = $('#' + id), set = v => { v = val[id] = Math.min(100, Math.max(0, v)); el.style.setProperty('--v', v + '%'); el.setAttribute('aria-valuenow', Math.round(v)); const o = el.parentNode.querySelector('output'); if (o) o.textContent = Math.round(v) + '%'; on(v); };
    const drag = e => { const r = el.getBoundingClientRect(); set((e.clientX - r.left) / r.width * 100); wake(); };
    el.addEventListener('pointerdown', e => { el.setPointerCapture(e.pointerId); drag(e); });
    el.addEventListener('pointermove', e => { if (el.hasPointerCapture(e.pointerId)) drag(e); });
    el.addEventListener('keydown', e => { const d = { ArrowRight: 5, ArrowUp: 5, ArrowLeft: -5, ArrowDown: -5, Home: -100, End: 100 }[e.key]; if (d) { e.preventDefault(); set(val[id] + d); wake(); } });
    set(start); return set;
  }
  const vols = { 'Microsoft Edge': 70, GlassShell: 45 };
  const seek = bind('seek', pos / SONG * 100, v => { pos = v / 100 * SONG; const [a, , b] = $('.times').children; a.textContent = mmss(pos); b.textContent = mmss(SONG); });
  bind('bright', 82, v => { $('.dim').style.opacity = (1 - v / 100) * .72; });
  bind('vol', 60, () => {});
  function glyphs() { for (const b of $$('[data-do=play]')) { b.innerHTML = g(playing ? 'pause' : 'play', 18); } }
  function toggle(name) {
    const b = $(`[data-tile=${name}]`), on = b.getAttribute('aria-pressed') !== 'true'; b.setAttribute('aria-pressed', on);
    if (name === 'dark') desk.classList.toggle('dark-ui', on);
    if (name === 'sun') $('.night').style.opacity = +on;
    const i = { bt: 0, wifi: 1 }[name]; if (i !== undefined) $$('.bar .end > svg')[i].style.opacity = on ? 1 : .3;
  }
  const LISTS = [null,
    [['photo.jpg', '2.4 MB'], ['report.pdf', '310 KB'], ['song.mp3', '4.9 MB']],
    [['AirPods Pro', '50%'], ['Mouse', '80%']],
    [['Mail', 'Two new letters'], ['Calendar', 'Dinner at 19:00']]];
  const EMPTY = ['', 'The shelf is empty. On your PC, drop any file here.', 'No devices', 'No new notifications'];
  function showTab(i) {
    tab = i; tabS.t = i;
    tabB.forEach((b, j) => b.setAttribute('aria-pressed', i === j));
    const [home, list] = $$('.island .page'); home.hidden = i !== 0; list.hidden = i === 0; list.textContent = '';
    if (i === 4) for (const n in vols) {
      const id = 'v' + n.length; list.insertAdjacentHTML('beforeend', `<div class="mix"><span>${n}</span>${slider(id, n + ' volume')}</div>`); bind(id, vols[n], v => { vols[n] = v; });
    } else if (i) {
      if (!LISTS[i].length) list.innerHTML = `<p>${EMPTY[i]}</p>`;
      LISTS[i].forEach((it, k) => {
        const d = document.createElement('div'); d.innerHTML = `<b>${it[0]}</b><span>${it[1]}</span>`;
        if (i !== 2) { const x = document.createElement('button'); x.textContent = '✕'; x.setAttribute('aria-label', 'Remove ' + it[0]); x.onclick = () => { LISTS[i].splice(k, 1); showTab(i); }; d.append(x); }
        list.append(d);
      });
    }
    wake();
  }
  const DO = {
    play() { playing = !playing; glyphs(); }, prev() { seek(0); }, next() { seek(0); playing = true; glyphs(); },
    focus(b) { focus = focus ? 0 : 25 * 60; b.setAttribute('aria-pressed', !!focus); }, mic(b) { b.setAttribute('aria-pressed', b.getAttribute('aria-pressed') !== 'true'); },
    widgets() { $('.clockw').classList.toggle('on'); },
    all() { all = !all; pins(); }, sleep() { $('.off').hidden = false; $('.off').focus({ preventScroll: true }); open(null); }
  };
  $('.off').onclick = e => { e.target.hidden = true; };
  desk.addEventListener('click', e => {
    const b = e.target.closest('button');
    if (!b) { if (panel && !e.target.closest('.panel,.island')) open(null); return; }
    const { open: o, app, tile, tab: t, folder: f } = b.dataset;
    if (o) { open(panel === o ? null : o); if (o === 'search' && e.pointerType === 'mouse') ask.focus({ preventScroll: true }); }
    else if (app) { folder = ''; launch(app); } else if (f) { folder = f; active = null; launch('explorer'); }
    else if (tile) toggle(tile); else if (t) showTab(+t); else if (b.dataset.do) DO[b.dataset.do](b);
    wake();
  });
  box.addEventListener('keydown', e => { if (e.key === 'Escape' && panel) { open(null); $('.dock button').focus({ preventScroll: true }); } });
  // The light under the pointer, as on the glass of the app
  desk.addEventListener('pointermove', e => {
    const el = e.target.closest('.glass'); if (!el || e.pointerType !== 'mouse') return;
    const r = el.getBoundingClientRect(); el.style.setProperty('--mx', (e.clientX - r.left) / S + 'px'); el.style.setProperty('--my', (e.clientY - r.top) / S + 'px');
  });

  // ── Frame ────────────────────────────────────────────────────────────────
  const hands = $$('.clockw i'), clock = $('.bar time'), date = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric' }), day = new Intl.DateTimeFormat('en-US', { weekday: 'short' });
  let need = [], pillX = 0;
  function measure() { for (const p of panels) p.fit = Math.min(1, (H - 44) / p.el.offsetHeight, (W - 16) / p.el.offsetWidth); }
  function fit() {
    small = box.clientWidth < 480; W = small ? 440 : 800; S = box.clientWidth / W; H = box.clientHeight / S;
    desk.classList.toggle('small', small); desk.style.cssText = `width:${W}px;height:${H}px;transform:scale(${S})`;
    need = tabB.map(b => 31 + b.lastChild.offsetWidth + 14);
    pillX = pill.offsetLeft + pill.offsetParent.offsetLeft + pill.offsetWidth / 2;
    dockItems.forEach(d => { d.cx = 0; }); measure();
  }
  function step(dt, live) {
    let busy = stepDock(dt);
    for (const p of panels) {
      busy = p.s.step(dt) || busy; const v = p.s.x;
      p.el.style.visibility = v > .01 ? 'visible' : 'hidden'; p.el.style.opacity = Math.min(1, v * 1.3);
      p.el.style.transform = `translateX(-50%) scale(${(.92 + .08 * v) * p.fit})`;
    }
    busy = isl.step(dt) || busy; busy = tabS.step(dt) || busy; busy = winS.step(dt) || busy;
    const v = isl.x, k = Math.min(1, (H - 44) / 292), mix = (a, b) => a + (b - a) * v;
    island.style.visibility = v > .01 ? 'visible' : 'hidden'; pill.style.opacity = v > .01 ? 0 : 1;
    island.style.cssText += `;width:${mix(38, 404)}px;height:${mix(20, 292)}px;left:${mix(pillX, W / 2)}px;top:${mix(4, 34)}px;border-radius:${mix(10, 28)}px;transform:translateX(-50%) scale(${mix(1, k)})`;
    island.firstChild.style.opacity = Math.max(0, v * 2 - 1);
    const L = tabLayout(tabsEl.clientWidth - 4, Math.min(4, Math.max(0, tabS.x)), need), lit = tabsEl.firstChild;
    lit.style.width = L.lit + 'px'; lit.style.transform = `translateX(${L.x}px)`;
    tabB.forEach((b, i) => { b.style.width = L.widths[i] + 'px'; b.lastChild.style.opacity = Math.max(0, L.open[i] * 2 - 1); b.firstChild.style.transform = `translateX(${(18 - L.widths[i] / 2) * L.open[i]}px)`; });
    const at = dockItems.find(d => d.id === (active || wins[0])), w = Math.min(1, (W - 24) / 560, (H - 130) / 330), t = winS.x;
    win.style.visibility = t > .02 ? 'visible' : 'hidden'; win.style.opacity = Math.min(1, t * 1.6);
    win.style.transform = `translate(${((at && at.cx || W / 2) - W / 2) * (1 - t)}px,${(H * .55) * (1 - t)}px) translateX(-50%) scale(${w * (.15 + .85 * t)})`;

    const now = new Date(), text = `${date.format(now)} ${day.format(now)} ${now.toTimeString().slice(0, 5)}`;
    if (text !== shown) clock.textContent = shown = text;
    const sec = now.getSeconds(), min = now.getMinutes() + sec / 60; [(now.getHours() + min / 60) * 30, min * 6, sec * 6].forEach((a, i) => { hands[i].style.transform = `rotate(${a}deg)`; });
    if (focus) { focus = Math.max(0, focus - dt); pill.dataset.t = mmss(focus); } else delete pill.dataset.t;
    if (playing && live) { beat += dt; if ((pos += dt) >= SONG) pos = 0; if (!$('#seek').matches(':active')) seek(pos / SONG * 100); }
    const amp = playing ? .25 + val.vol / 100 * .75 : 0;
    const sung = beatAt(beat, bars.length), mid = bars.length / 2;
    desk.style.setProperty('--beat', (amp * sung.beat ** .85).toFixed(3));
    dots.forEach((d, i) => { d.style.transform = `scaleY(${1 + amp * sung.bars[Math.round(mid + (i - 2) * 3)] * 3.4})`; });
    if (v > .3) bars.forEach((d, i) => { d.style.transform = `scaleY(${1 + amp * sung.bars[i] * 9})`; });
    return busy || (live && (playing || focus > 0));
  }

  const wp = $$('.wp'); let front = 0;
  function wallpaper(i) { front ^= 1; const im = wp[front]; im.src = `media/desk-${i}.webp`; const go = () => { if (wp[front] === im) { im.classList.add('on'); wp[front ^ 1].classList.remove('on'); } }; im.decode().then(go, go); }
  pins(); showTab(0); glyphs(); mark(); find();
  return { step, fit, feature, wallpaper };
}
if (typeof module !== 'undefined') module.exports = { dockSize, tabLayout, calc };
