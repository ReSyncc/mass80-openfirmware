/*
 * MASS80 keyboard reference screens.
 *
 * One function per screen, each returning { cls, html } for a 480 x 480 .kb root (cls: '' plain theme
 * background, 'img' Home over an image with the on-image set, 'fixed' fixed colours that never read a theme).
 * Layout, colour and type live in kb.css; this file holds the sample data, the theme switch table and markup.
 * Wallpaper and cover art are generated placeholder images: their colours are picture content, not UI tokens.
 */
'use strict';

/* Mirrors the switches in design/tokens/themes/<id>.json. */
const THEMES = {
  graphite: { name: 'Graphite', tile: 'tinted', radius: 'soft', bar: 'segmented', typeface: 'geist' },
  slate: { name: 'Slate', tile: 'glyph', radius: 'round', bar: 'solid', typeface: 'alexandria' },
  midnight: { name: 'Midnight', tile: 'tinted', radius: 'soft', bar: 'segmented', typeface: 'geist' },
  ember: { name: 'Ember', tile: 'tinted', radius: 'soft', bar: 'segmented', typeface: 'geist' },
  paper: { name: 'Paper', tile: 'glyph', radius: 'soft', bar: 'segmented', typeface: 'geist' },
};
const THEME_ORDER = ['graphite', 'slate', 'midnight', 'ember', 'paper'];

const D = {
  time: '10:41',
  dateShort: 'THU 12 NOV',
  dateLong: 'THURSDAY 12 NOVEMBER',
  computer: 'STUDIO MAC',
  fw: '0.4.1',
  media: { title: 'Low Tide at Noon', artist: 'The Paper Lanterns', source: 'MUSIC', elapsed: '1:42', total: '3:58', pos: 102 / 238 },
};

/* Quick Actions sample buttons (hue by name; neutral = hue 0; k: 'folder' marks a folder, the rest are push or
   toggle buttons). */
const DECK = [
  { i: 'micoff', l: 'Mute', h: 'red' }, { i: 'video', l: 'Camera', h: 'green' }, { i: 'shot', l: 'Capture', h: 'teal' }, { i: 'lock', l: 'Lock', h: 'blue' },
  { i: 'play', l: 'Play', h: 'pink' }, { i: 'next', l: 'Next', h: 'pink' }, { i: 'vold', l: 'Vol -', h: 'purple' }, { i: 'volu', l: 'Vol +', h: 'purple' },
  { i: 'term', l: 'Terminal', h: 'neutral' }, { i: 'globe', l: 'Browser', h: 'blue' }, { i: 'code', l: 'Editor', h: 'teal' }, { i: 'mail', l: 'Mail', h: 'orange', badge: 3 },
  { i: 'bulb', l: 'Lights', h: 'yellow', st: 'on' }, { i: 'moon', l: 'Focus', h: 'purple', st: 'off' }, { i: 'deploy', l: 'Deploy', h: 'orange', prog: 0.6 }, { i: 'folder', l: 'More', h: 'neutral', k: 'folder' },
];
const BACK = { i: 'back', l: 'Back', h: 'neutral', st: 'back' };
/* No computer, with this computer's layout (deck-away): push and toggle buttons turn Unavailable, which drops the
   badge, the progress and the on or off look; folder and Back tiles keep their look and still work. */
const away = b => (!b || b.k === 'folder' || b.st === 'back') ? b : { i: b.i, l: b.l, h: b.h, st: 'unavail' };

/* ---------- helpers ---------- */

const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const dot = (kind = 'ok') => `<i class="dot${kind === 'ok' ? '' : ' dot-' + kind}"></i>`;
const chip = (text = D.computer, kind = 'ok', cls = '') => `<span class="chip${cls ? ' ' + cls : ''}">${dot(kind)}${esc(text)}</span>`;
const pages = (cur = 0, n = 5) => `<div class="pages">${Array.from({ length: n }, (_, k) => `<i${k === cur ? ' class="on"' : ''}></i>`).join('')}</div>`;

function attrs(themeId, over = {}) {
  const t = Object.assign({}, THEMES[themeId], over);
  return `data-theme="${themeId}" data-tile="${t.tile}" data-radius="${t.radius}" data-bar="${t.bar}" data-typeface="${t.typeface}"`;
}

/* bar(frac, theme, {n, cls}): segmented bars quantise to whole segments; solid bars fill the exact fraction. */
function bar(frac, t, { n = 24, cls = '' } = {}) {
  if (t.bar === 'solid') return `<div class="bar bar-solid ${cls}"><i style="width:${(frac * 100).toFixed(2)}%"></i></div>`;
  const on = Math.round(frac * n);
  let s = '';
  for (let k = 0; k < n; k++) s += k < on ? '<i class="on"></i>' : '<i></i>';
  return `<div class="bar bar-seg ${cls}">${s}</div>`;
}

/* Placeholder wallpaper: dunes at dusk (generated; the computer darkens the real one). */
let uid = 0;
function dunes(sx = 404, sy = 74) {
  const id = 'sky' + (++uid);
  return `<svg class="pic" viewBox="0 0 480 480" preserveAspectRatio="xMidYMid slice"><defs><linearGradient id="${id}" x1="0" y1="0" x2="0" y2="1">` +
    `<stop offset="0" stop-color="#1c1b52"/><stop offset=".42" stop-color="#7b3a86"/><stop offset=".66" stop-color="#e06a6f"/><stop offset=".8" stop-color="#f6b267"/></linearGradient></defs>` +
    `<rect width="480" height="480" fill="url(#${id})"/><circle cx="${sx}" cy="${sy}" r="42" fill="#ffe2ae"/>` +
    `<path d="M0 300c70-34 130-20 200 6s150 30 280-16v190H0z" fill="#8b3b63"/><path d="M0 348c90-40 170 8 260 4s150-34 220-30v158H0z" fill="#58234f"/>` +
    `<path d="M0 404c80-26 150-30 240-8s170 6 240-20v104H0z" fill="#2a1235"/></svg>`;
}
/* Placeholder cover art (generated). */
const cover = () => `<svg class="pic" viewBox="0 0 480 480" preserveAspectRatio="xMidYMid slice"><rect width="480" height="480" fill="#0f3d47"/>` +
  `<circle cx="300" cy="210" r="190" fill="#ff6b5e"/><circle cx="210" cy="300" r="120" fill="#ffd166"/><path d="M0 330 480 150v90L0 420z" fill="#1b2a6b"/>` +
  `<circle cx="120" cy="120" r="46" fill="#f4eed9"/></svg>`;

/* flatIc(name, size): a glyph drawn as one flat shape in currentColor. The glyph's strokes and closed parts form the
   mask of a single rect, so a translucent on-image colour is applied once and stroke and fill never overlap; the
   keyboard tints one A8 bitmap the same way. The mask's white is mask luminance, not a colour on screen. */
let maskUid = 0;
function flatIc(name, size) {
  const id = 'gm' + (++maskUid);
  const body = ICONS[name].replace(/class="f"/g, 'fill="white"');
  return `<svg class="ic" width="${size}" height="${size}" viewBox="0 0 24 24" aria-hidden="true">` +
    `<mask id="${id}" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24"><g fill="none" stroke="white" stroke-width="2" ` +
    `stroke-linecap="round" stroke-linejoin="round">${body}</g></mask><rect width="24" height="24" fill="currentColor" mask="url(#${id})"/></svg>`;
}

/* ---------- Home parts ---------- */

/* wallBg(sx, sy): the stand-in wallpaper, sun at (sx, sy). The sound screens move the sun to the left: the stand-in
   sun is brighter than the computer's darkening allows, and under the entry point it would misstate the contrast of
   the corner glyphs. */
const wallBg = (sx, sy) => `<div class="pic-wall">${dunes(sx, sy)}</div>`;
const SUN_LEFT = [80, 80];
const artBg = () => `<div class="pic-art">${cover()}</div>`;
const topLine = (text = D.computer, kind = 'ok') => `<div class="clock-s">${D.time}</div><div class="date-s"><span>${D.dateShort}</span>${chip(text, kind)}</div>`;
const idle = (text = D.computer, kind = 'ok') => `<div class="home-chip">${chip(text, kind, kind === 'off' ? 'none' : '')}</div>` +
  `<div class="clock-l">${D.time}</div><div class="date-l">${D.dateLong}</div>`;
/* Time unknown (not set since the keyboard was last unplugged): "--:--" in the clock's own face and size, in muted (a
   placeholder, not a time); the large date line reads "TIME NOT SET" in muted. */
const UNKNOWN = '--:--';
const idleUnknown = (text = D.computer, kind = 'ok') => `<div class="home-chip">${chip(text, kind, kind === 'off' ? 'none' : '')}</div>` +
  `<div class="clock-l unknown">${UNKNOWN}</div><div class="date-l unknown">Time not set</div>`;

/* Hold cue: the toast's body at the top of Home (16, 16, 448 x 56) while a finger is held still on Home in the
   first seconds after start-up; one line of text-m and an 8-segment accent bar (416 x 6). lit: segments lit (1..8). */
const holdCue = (t, lit) => `<div class="hold"><span class="hold-t">Keep holding to restart in safe mode</span>` +
  `${bar(lit / 8, t, { n: 8, cls: 'acc' })}</div>`;

/* Media widget, in the forms the computer chooses:
     full            cover, title, artist, source, progress, transport
     no artwork      the same with the placeholder tile (art: false); a normal case, e.g. browser media
     transport only  placeholder tile, the playing app's name as the single line, transport (app: 'Music')
   Absent media: no widget at all (home-idle).
   can: the commands the player honours now (the media STATE's `can`): any of 'previous', 'play_pause', 'next';
   null (absent) = all three. A button not in `can` is drawn disabled (home-media-limited, home-media-disabled).
   playing: false shows the play glyph (paused). */
function media(t, { art = true, pos = true, app = null, can = null, playing = true } = {}) {
  const m = D.media;
  const cov = art ? `<div class="cover">${cover()}</div>` : `<div class="cover ph">${ic('note', 28)}</div>`;
  const meta = app
    ? `<div class="m-meta"><b class="m-title">${esc(app)}</b></div>`
    : `<div class="m-meta"><b class="m-title">${esc(m.title)}</b><span class="m-artist">${esc(m.artist)}</span><span class="m-src">${esc(m.source)}</span></div>`;
  const prog = pos ? `<div class="m-prog"><span>${m.elapsed}</span>${bar(m.pos, t, { cls: 'acc' })}<span>${m.total}</span></div>` : '';
  const btn = (cmd, g, cls = '') => (!can || can.includes(cmd))
    ? `<i${cls ? ` class="${cls}"` : ''}>${ic(g, 28)}</i>`
    : `<i class="${cls ? cls + ' ' : ''}dis">${flatIc(g, 28)}</i>`;
  const ctl = `<div class="m-ctl">${btn('previous', 'prev')}${btn('play_pause', playing ? 'pause' : 'play', 'pp')}${btn('next', 'next')}</div>`;
  return `<div class="panel media${pos ? '' : ' nopos'}"><div class="m-head">${cov}${meta}</div>${prog}${ctl}</div>`;
}

const strip = () => `<div class="panel strip">` +
  [['blue', 'CPU', '12%'], ['green', 'MEM', '25%'], ['red', 'TEMP', '45°']]
    .map(([h, k, v]) => `<div class="h-${h}"><span class="k"><i class="sq"></i>${k}</span><b class="v">${v}</b></div>`).join('') +
  `</div>`;

/* ---------- Sound: entry point, controls panel, level bar ---------- */

/* Sample state from the computer: output device and volume, screen brightness for the extra row. */
const SOUND = { device: 'Studio Display', vol: 62, fixedDevice: 'HDMI Display', bright: 70 };

/* Entry point at the top right of Home (both layouts). out: 'on' | 'muted'; mic: null (no app uses the microphone:
   nothing drawn) | 'live' | 'muted'; open: the panel is open, so the speaker sits on its filled square. */
function soundEntry({ out = 'on', mic = null, open = false } = {}) {
  const m = mic ? `<i class="se-mic${mic === 'muted' ? ' muted' : ''}">${ic(mic === 'muted' ? 'micoff' : 'mic', 20)}</i>` : '';
  return `<div class="se${open ? ' open' : ''}">${m}<i class="se-out${out === 'muted' ? ' muted' : ''}">${ic(out === 'muted' ? 'volx' : 'volu', 28)}</i></div>`;
}

/* thumbLeft(frac, w, t): left edge of the 12 px drawn thumb on a bar w px wide. Segmented: centred in the gap after
   the last lit segment (24 segments, 4 px gaps); solid: on the fill end. Clamped so the thumb stays on the bar. */
function thumbLeft(frac, w, t) {
  let c;
  if (t.bar === 'solid') c = frac * w;
  else {
    const n = Math.round(frac * 24), seg = (w - 23 * 4) / 24;
    c = n === 0 ? 0 : n * seg + (n - 1) * 4 + 2;
  }
  c = Math.min(Math.max(c, 6), w - 6);
  return (c - 6).toFixed(2);
}
/* bandSlider(frac, w, t, muted): the 56 px touch band with its 20 px bar and thumb; w is the bar width in px. */
const bandSlider = (frac, w, t, muted = false) => `<div class="sl${muted ? ' muted' : ''}">${bar(frac, t, { cls: 'acc' })}` +
  `<i class="sl-thumb" style="left:${thumbLeft(frac, w, t)}px"></i></div>`;

/* Controls panel. o: { muted, fixed } output; mic: 'live' | 'live-muted' | 'idle' | 'idle-muted' | 'none';
   bright: add the Screen brightness row. */
const MIC = {
  live: { g: 'mic', tile: 'live', status: 'In use', cls: 'live', btn: 'Mute' },
  'live-muted': { g: 'micoff', tile: 'muted', status: 'In use, muted', btn: 'Unmute' },
  idle: { g: 'mic', tile: '', status: 'Not in use', btn: 'Mute' },
  'idle-muted': { g: 'micoff', tile: 'muted', status: 'Muted', btn: 'Unmute' },
  none: { g: 'micoff', tile: 'muted', status: 'Not found', btn: null, title: 'No microphone' },
};
function soundPanel(t, { muted = false, fixed = false, mic = 'live', bright = false } = {}) {
  const v = fixed ? `<b class="so-v none">—</b>` : muted ? `<b class="so-v"><small class="w">Muted</small></b>` : `<b class="so-v">${SOUND.vol}%</b>`;
  const head = `<div class="so-head"><span class="so-k">Output</span><span class="so-name">${esc(fixed ? SOUND.fixedDevice : SOUND.device)}</span>${v}</div>`;
  const ctl = `<div class="so-ctl"><i class="sbtn">${ic(muted ? 'volx' : 'volu', 28)}</i>` +
    (fixed ? `<span class="so-fixed">This output has no volume control</span>` : bandSlider(SOUND.vol / 100, 348, t, muted)) + `</div>`;
  const m = MIC[mic];
  const micRow = `<div class="prow"><i class="ptile${m.tile ? ' ' + m.tile : ''}">${ic(m.g, 20)}</i>` +
    `<div class="pt">${m.title || 'Microphone'}<small${m.cls ? ` class="${m.cls}"` : ''}>${m.status}</small></div>` +
    (m.btn ? `<div class="pill">${m.btn}</div>` : '') + `</div>`;
  const brightRow = bright ? `<div class="prow slide"><i class="ptile">${ic('sun', 20)}</i><div class="pt">Screen brightness</div>` +
    `<b class="pv">${SOUND.bright}%</b>${bandSlider(SOUND.bright / 100, 360, t)}</div>` : '';
  return `<div class="panel sound">${head}${ctl}${micRow}${brightRow}</div>`;
}

/* Level bar: the toast's box, shown for a moment when the volume changes from elsewhere. */
const levelBar = (t, { muted = false } = {}) => `<div class="lvl${muted ? ' muted' : ''}">${ic(muted ? 'volx' : 'volu', 20)}` +
  `${bar(SOUND.vol / 100, t, { cls: 'acc' })}<b class="lvl-v${muted ? ' word' : ''}">${muted ? 'Muted' : SOUND.vol + '%'}</b></div>`;

/* ---------- Stats ---------- */

function statRow(r, t) {
  const note = r.note ? `<span class="stat-note">${r.warn ? dot('warn') : ''}${esc(r.note)}</span>` : '';
  const value = r.net
    ? r.net.map(([h, arrow, v, u]) => `<span class="nv h-${h}">${ic(arrow, 28)}${v}<small>${u}</small></span>`).join('')
    : `${r.v}${r.u ? `<small>${r.u}</small>` : ''}`;
  const barHtml = r.net ? '' : bar(r.frac, t);
  return `<div class="stat h-${r.h}"><div class="stat-top"><span class="stat-l"><i class="sq"></i>${r.k}</span>${note}</div>` +
    `<div class="stat-v${r.net ? ' net' : ''}${r.dim ? ' dim' : ''}">${value}</div>${barHtml}</div>`;
}

/* The seven stat cards, by stat id (gaps1 contract "Stat ids"), with live sample values. The computer chooses up
   to four and their order; the keyboard draws them top to bottom. Every card but network has a bar. */
const NET = [['orange', 'arrup', '1.0', 'KB/s'], ['teal', 'arrdn', '1.0', 'MB/s']];
const STAT = {
  cpu: { h: 'blue', k: 'CPU', note: '3.20 GHZ · 45°C', v: '12', u: '%', frac: 0.12 },
  gpu: { h: 'purple', k: 'GPU ACTIVE', note: 'TEMP —', v: '31', u: '%', frac: 0.31 },
  mem: { h: 'green', k: 'MEMORY', note: 'OF 32 GB', v: '7.9', u: 'GB', frac: 7.9 / 32 },
  net: { h: 'orange', k: 'NETWORK', net: NET, note: '' },
  cpu_temp: { h: 'red', k: 'CPU TEMP', v: '45', u: '°C', frac: 45 / 100 },
  gpu_mem: { h: 'purple', k: 'GPU MEMORY', note: 'OF 8 GB', v: '3.1', u: 'GB', frac: 3.1 / 8 },
  gpu_temp: { h: 'red', k: 'GPU TEMP', v: '52', u: '°C', frac: 52 / 100 },
};
/* stats-absent: the GPU is not reported (absent) and network has had no update for 12 s (stale). */
const STAT_ABSENT = {
  gpu: { h: 'purple', k: 'GPU ACTIVE', note: 'NOT AVAILABLE', v: '—', u: '', frac: 0, dim: true },
  net: { h: 'orange', k: 'NETWORK', net: NET, note: 'NO DATA 12 S', warn: true, dim: true },
};

function stats(t, { absent = false, shown = ['cpu', 'gpu', 'mem', 'net'] } = {}) {
  const rows = shown.map(id => (absent && STAT_ABSENT[id]) || STAT[id]);
  return `<div class="hdr"><span class="hdr-label">SYSTEM</span>${chip()}</div><div class="stats">${rows.map(r => statRow(r, t)).join('')}</div>`;
}

/* ---------- Quick Actions ---------- */

const GLYPH = { 3: 48, 4: 36, 6: 24 }; // 0.34 x cell, rounded to even

/* st: rest (idle), on, off, back, unavail (Unavailable: no badge, no progress). */
function tile(b, n) {
  if (!b) return '<div></div>';
  const st = b.st || 'rest';
  const extra = st === 'unavail' ? '' :
    (b.badge ? `<b class="badge">${b.badge}</b>` : '') + (b.prog ? `<i class="prog"><i style="width:${b.prog * 100}%"></i></i>` : '');
  return `<div class="tile ${st} h-${b.h}"><span class="g">${ic(b.i, GLYPH[n])}${extra}</span><span class="lbl">${esc(b.l)}</span></div>`;
}
const grid = (n, items) => `<div class="grid n${n}">${items.map(b => tile(b, n)).join('')}</div>`;
const deck4 = () => grid(4, DECK);
const deckAway = () => grid(4, DECK.map(away));

/* Empty state: hero glyph, one line in text-m, one uppercase mono line. */
const empty = (glyph, title, hint) => `<div class="empty"><div class="hero">${ic(glyph, 28)}</div><div class="empty-t">${esc(title)}</div>` +
  `<div class="empty-s">${esc(hint)}</div></div>`;

/* ---------- Settings ---------- */

const hdr = (label, back = false) => `<div class="hdr"><span class="hdr-label${back ? ' back' : ''}">${back ? ic('back', 20) : ''}${label}</span>${chip()}</div>`;
const chev = () => ic('chevr', 20);

function settingsMain(t, themeId) {
  return hdr('SETTINGS') + `<div class="slist">` +
    `<div class="srow tall h-yellow"><i class="si">${ic('sun', 20)}</i><div class="st">Brightness</div><div class="sv"><b>70%</b></div>${bar(17 / 24, t)}<i class="thumb"></i></div>` +
    `<div class="srow h-purple"><i class="si">${ic('moon', 20)}</i><div class="st">Sleep now</div><div class="pill">Sleep</div></div>` +
    `<div class="srow h-orange"><i class="si">${ic('awake', 20)}</i><div class="st">Keep awake<small>For 1 hour</small></div><div class="tog"><i></i></div></div>` +
    `<div class="srow h-pink"><i class="si">${ic('theme', 20)}</i><div class="st">Theme</div><div class="sv">${THEMES[themeId].name}${chev()}</div></div>` +
    `<div class="srow h-green"><i class="si">${ic('kbd', 20)}</i><div class="st">Keyboard<small>Same on every computer</small></div><div class="sv">${chev()}</div></div>` +
    `</div>`;
}

/* Keyboard (sub-page): the keyboard's own settings, the same with every computer. Three detail rows (the time, the
   clock's state, the zone: from the computer, kept across restarts), the 24-hour switch, Screen off and About.
   k: { time, clock, zone, h24, off, chip }; a value of null is unknown and shows in muted ("—", "NOT SET"). */
const KB = { time: '10:41 · THU 12 NOV', clock: 'SYNCED 10:12', zone: 'MST · UTC-07:00', h24: true, off: '30 MIN' };
const KB_UNSET = { time: null, clock: null, zone: null, h24: false, off: 'NEVER', chip: ['NO COMPUTER', 'off'] };
const dtv = (v, none = '—') => v ? `<b>${esc(v)}</b>` : esc(none);
const hdrChip = (label, c) => `<div class="hdr"><span class="hdr-label back">${ic('back', 20)}${label}</span>${c ? chip(...c) : chip()}</div>`;
const settingsKeyboard = (k = KB) => hdrChip('KEYBOARD', k.chip) + `<div class="slist">` +
  `<div class="srow dt"><div class="st">Time</div><div class="sv">${dtv(k.time)}</div></div>` +
  `<div class="srow dt"><div class="st">Clock</div><div class="sv">${dtv(k.clock, 'NOT SET')}</div></div>` +
  `<div class="srow dt"><div class="st">Time zone</div><div class="sv">${dtv(k.zone)}</div></div>` +
  `<div class="srow h-teal"><i class="si">${ic('clock', 20)}</i><div class="st">24-hour time</div><div class="tog${k.h24 ? ' on' : ''}"><i></i></div></div>` +
  `<div class="srow h-purple"><i class="si">${ic('moon', 20)}</i><div class="st">Screen off<small>Without a computer</small></div><div class="sv">${esc(k.off)}${chev()}</div></div>` +
  `<div class="srow h-blue"><i class="si">${ic('about', 20)}</i><div class="st">About</div><div class="sv">${D.fw}${chev()}</div></div>` +
  `</div>`;

/* Screen off (sub-page): a choice of one among five (choice rows: no icon tile, the check on the one in force). cur:
   the index in force, or -1 when a computer set a value that is not one of the five (the caption then names it). */
const SCREEN_OFF = ['After 5 minutes', 'After 15 minutes', 'After 30 minutes', 'After 1 hour', 'Never'];
const settingsScreenOff = (cur = 2, custom = '') => hdr('SCREEN OFF', true) + `<div class="slist">` +
  SCREEN_OFF.map((l, k) => `<div class="srow ch"><div class="st">${esc(l)}</div>${k === cur ? `<i class="chk">${ic('check', 20)}</i>` : ''}</div>`).join('') +
  `</div><div class="scap">${custom ? `Now ${esc(custom)}, set from a computer.` : 'Applies while no computer is connected.'}</div>`;

/* Sample user themes (from the computer), built from tokens only like the desktop reference's "Tide": a built-in
   base, its switches, and a few --m80-* variables re-pointed at that base's own tokens. No new colour values. */
const USER_THEMES = [
  { base: 'midnight', name: 'Tide', sw: { tile: 'glyph', radius: 'round' },
    over: '--m80-accent: var(--m80-hue-teal); --m80-on-accent: var(--m80-hue-teal-on);' },
  { base: 'ember', name: 'Dawn', sw: {},
    over: '--m80-bg: var(--m80-hue-pink-fill); --m80-line: var(--m80-hue-pink-edge); --m80-accent: var(--m80-hue-pink); --m80-on-accent: var(--m80-hue-pink-on);' },
  { base: 'graphite', name: 'Moss', sw: { tile: 'glyph' },
    over: '--m80-bg: var(--m80-hue-green-fill); --m80-line: var(--m80-hue-green-edge); --m80-accent: var(--m80-hue-green); --m80-on-accent: var(--m80-hue-green-on);' },
  { base: 'graphite', name: 'Clay', sw: { radius: 'sharp' },
    over: '--m80-bg: var(--m80-hue-orange-fill); --m80-line: var(--m80-hue-orange-edge); --m80-accent: var(--m80-hue-orange); --m80-on-accent: var(--m80-hue-orange-on);' },
  { base: 'paper', name: 'Frost', sw: {},
    over: '--m80-bg: var(--m80-hue-blue-fill); --m80-line: var(--m80-hue-blue-edge); --m80-accent: var(--m80-hue-blue); --m80-on-accent: var(--m80-hue-blue-on);' },
];

/* themeCard(def, cur): def is a built-in id, or { base, name, sw, over } for a user theme. */
function themeCard(def, cur) {
  const d = typeof def === 'string' ? { base: def, name: THEMES[def].name, sw: {}, over: '' } : def;
  const t = Object.assign({}, THEMES[d.base], d.sw);
  const sw = ['red', 'yellow', 'green', 'blue'].map(h => `<i class="sw h-${h}"></i>`).join('');
  // The slot carries the card's radius set (so the ring follows the card's corners) but not its colours (the ring
  // is drawn in the screen's text colour, outside the card).
  return `<div class="tslot${cur ? ' cur' : ''}" data-radius="${t.radius}"><div class="tcard" ${attrs(d.base, d.sw)}${d.over ? ` style="${d.over}"` : ''}>` +
    `<div class="tp"><div><b class="tnum">12</b>${bar(0.5, t, { n: 4, cls: 'acc tbar' })}</div><div class="sw4 ${t.tile}">${sw}</div></div>` +
    `<span class="tname">${esc(d.name)}</span>${cur ? `<span class="tcheck">${ic('check', 20)}</span>` : ''}</div></div>`;
}
const moreTile = (page, pages) => `<div class="tslot"><div class="tmore">${ic('chevr', 28)}<span class="tmore-l">More</span>` +
  `<span class="tmore-p">${page} of ${pages}</span></div></div>`;

/* Up to five themes: the themes and the hint card (this screen). See kb.css for six and for paging. */
const settingsTheme = (t, themeId) => hdr('THEME', true) +
  `<div class="tgrid">${THEME_ORDER.map(id => themeCard(id, id === themeId)).join('')}<div class="tslot"><div class="tcard more">Add more themes<br>in the app</div></div></div>`;

/* Five built-ins plus eight user themes = 13 themes, 3 pages of five; page 2 holds the current theme (Tide).
   This screen shows a USER theme being active: like every page, the Theme page wears the active theme, so the
   screen root carries Tide's base, switches and overrides (see SCREENS); each card still previews its own theme.
   It renders into the graphite folder only because that is the folder for screens rendered once. */
const settingsThemeMore = () => hdr('THEME', true) +
  `<div class="tgrid">${USER_THEMES.map((u, k) => themeCard(u, k === 0)).join('')}${moreTile(2, 3)}</div>`;

const settingsAbout = () => hdr('ABOUT', true) + `<div class="slist">` +
  `<div class="srow dt"><div class="st">Firmware</div><div class="sv"><b>m80fw ${D.fw}</b></div></div>` +
  `<div class="srow dt"><div class="st">Build</div><div class="sv"><b>116f812</b></div></div>` +
  `<div class="srow dt"><div class="st">Built</div><div class="sv"><b>14 NOV 2026 09:32</b></div></div>` +
  `<div class="srow dt"><div class="st">Keyboard</div><div class="sv"><b>MASS 80 · 7F3A</b></div></div>` +
  `<div class="srow dt"><div class="st">Storage</div><div class="sv"><b>12.4</b>OF 29.7 GB</div></div>` +
  `<div class="srow dt"><div class="st">Computer</div><div class="sv">${dot()}<b>Studio Mac</b></div></div>` +
  `<div class="srow h-teal"><i class="si">${ic('ghosting', 20)}</i><div class="st">Clear ghosting<small>Takes 2 seconds</small></div><div class="pill">Run</div></div>` +
  `<div class="srow h-red"><i class="si">${ic('restart', 20)}</i><div class="st">Restart</div><div class="sv">${chev()}</div></div>` +
  `<div class="srow h-orange"><i class="si">${ic('download', 20)}</i><div class="st">Enter flash mode<small>To install firmware</small></div><div class="sv">${chev()}</div></div>` +
  `</div>`;

const restart = () => `<div class="cfm"><div class="hero">${ic('restart', 28)}</div><div class="cfm-q">Restart keyboard?</div>` +
  `<div class="cfm-p">The screen goes dark for a few seconds.<br>Your settings are kept.</div>` +
  `<div class="cbtn pri">Restart</div><div class="cbtn sec">Restart in safe mode</div><div class="cbtn quiet">Cancel</div></div>`;

/* Flash mode confirmation: a confirmation page with no secondary button (the space from y 328 to 408 stays empty). */
const flashConfirm = () => `<div class="cfm"><div class="hero">${ic('download', 28)}</div><div class="cfm-q">Enter flash mode?</div>` +
  `<div class="cfm-p">The screen stops so firmware can be installed.<br>To leave, unplug the keyboard and plug it in.</div>` +
  `<div class="cbtn pri">Enter flash mode</div><div class="cbtn quiet">Cancel</div></div>`;

/* Flash mode: the fixed screen shown while the keyboard waits for the flashing tool. `leave` draws the one button. */
const flashMode = (lines, leave) => `<div class="flashm"><div class="safe-label">Flash mode</div><div class="safe-v">m80fw ${D.fw}</div>` +
  `<div class="safe-t">Ready to install firmware</div><div class="safe-s">${lines.map(l => `<span>${esc(l)}</span>`).join('')}</div>` +
  (leave ? `<div class="safe-b b2">Leave flash mode</div>` : '') + `</div>`;

/* Safe mode: the reason varies (firmware decides it); one explanatory idea per line, three lines. `usb`: the USB line
   under the header (where the USB console is, and whether a computer has taken it up). */
const SAFE_L3 = 'Flash mode gets the keyboard ready for the flashing tool.';
const safeMode = (reason, lines, usb) => `<div class="safe-label">Safe mode</div><div class="safe-v">m80fw ${D.fw}</div>` +
  `<div class="safe-usb">${esc(usb)}</div>` +
  `<div class="safe-t">${esc(reason)}</div><div class="safe-s">${lines.map(l => `<span>${esc(l)}</span>`).join('')}</div>` +
  `<div class="safe-b b1">Start normally</div><div class="safe-b b2">Flash mode</div>`;

/* Start-up screen: the gauge ring, the wordmark, an optional stage line, the version. Segments 1..lit are lit
   (accent); `wait` is the next step, shown in its pulse-on look (off); in the long-wait look (`travel`) no
   segment is lit and one travelling segment is muted. Rectangles and compiled-in fonts only. */
function boot({ lit = 0, wait = 0, travel = 0, stage = '', note = '', dim = false, ver = true } = {}) {
  let ring = '';
  for (let n = 1; n <= 12; n++) {
    const st = travel ? (n === travel ? ' travel' : '') : n <= lit ? ' lit' : n === wait ? ' wait' : '';
    ring += `<i class="s${n}${st}"></i>`;
  }
  return `<div class="boot-ring">${ring}</div><div class="boot-mark${dim ? ' dim' : ''}">MASS 80</div>` +
    (stage ? `<div class="boot-stage">${esc(stage)}</div>` : '') + (note ? `<div class="boot-note">${esc(note)}</div>` : '') +
    (ver ? `<div class="boot-ver">m80fw ${D.fw}</div>` : '');
}

/* ---------- Screens ---------- */

/* S(cls, html, root): `root` (optional, { base, sw, over }) makes the screen wear that theme instead of the one it
   is rendered for, e.g. an active user theme. */
const S = (cls, html, root) => ({ cls, html, root });
const SCREENS = {
  'home-idle': t => S('img', wallBg() + idle() + pages()),
  'home-media': t => S('img', artBg() + topLine() + media(t) + pages()),
  'home-two': t => S('img', artBg() + topLine() + media(t) + strip() + pages()),
  'home-noart': t => S('', topLine() + media(t, { art: false }) + strip() + pages()),
  'home-media-noart': t => S('img', wallBg() + topLine() + media(t, { art: false }) + pages()),
  'home-transport': t => S('img', wallBg() + topLine() + media(t, { art: false, pos: false, app: 'Music' }) + pages()),
  'home-media-limited': t => S('img', artBg() + topLine() + media(t, { can: ['play_pause'] }) + pages()),
  'home-media-disabled': t => S('', topLine() + media(t, { art: false, can: [], playing: false }) + pages()),
  'home-none': t => S('', idle('NO COMPUTER', 'off') + pages()),
  /* Time unknown (not set since the keyboard was last unplugged): "--:--" and "TIME NOT SET", both muted. */
  'home-time-unknown': t => S('', idleUnknown('NO COMPUTER', 'off') + pages()),
  'home-time-unknown-image': t => S('img', wallBg() + idleUnknown() + pages()),
  /* The home hold's cue: a finger held still on Home in the first seconds after start-up (4 and 7 of 8 lit). */
  'home-hold-cue': t => S('img', wallBg() + idle() + holdCue(t, 4) + pages()),
  'home-hold-cue-widgets': t => S('img', artBg() + topLine() + media(t) + holdCue(t, 7) + pages()),
  /* Sound: the entry point on Home, the controls panel (Home in its widget layout, the panel instead of the widgets,
     the background unchanged), and the level bar. */
  'home-sound-idle': t => S('img', wallBg(...SUN_LEFT) + idle() + soundEntry({ mic: 'live' }) + pages()),
  'home-sound-widgets': t => S('img', artBg() + topLine() + media(t) + soundEntry({ out: 'muted' }) + pages()),
  'sound-panel': t => S('img', wallBg(...SUN_LEFT) + topLine() + soundPanel(t) + soundEntry({ mic: 'live', open: true }) + pages()),
  'sound-panel-muted': t => S('img', artBg() + topLine() + soundPanel(t, { muted: true, mic: 'live-muted' }) +
    soundEntry({ out: 'muted', mic: 'muted', open: true }) + pages()),
  'sound-panel-rows': t => S('', topLine() + soundPanel(t, { mic: 'idle', bright: true }) + soundEntry({ open: true }) + pages()),
  'sound-panel-fixed': t => S('', topLine() + soundPanel(t, { fixed: true, mic: 'idle-muted' }) + soundEntry({ open: true }) + pages()),
  'level-bar': t => S('', stats(t) + levelBar(t)),
  'syncing': t => S('', idle('SYNCING ' + D.computer) + `<div class="sync-bar">${bar(0.4, t, { n: 10, cls: 'acc' })}</div>` + pages()),
  'stats': t => S('', stats(t)),
  'stats-absent': t => S('', stats(t, { absent: true })),
  'stats-more': t => S('', stats(t, { shown: ['cpu_temp', 'gpu_mem', 'gpu_temp', 'mem'] })),
  'deck': t => S('', deck4()),
  'deck-3x3': t => S('', grid(3, [0, 1, 3, 4, 11, 12, 13, 14, 15].map(k => DECK[k]))),
  'deck-6x6': t => S('', grid(6, Array.from({ length: 36 }, (_, k) => DECK[k % DECK.length]))),
  'deck-folder': t => S('', grid(4, [BACK, ...[4, 5, 6, 7, 0, 1, 2].map(k => DECK[k]), ...Array(8).fill(null)])),
  'deck-away': t => S('', deckAway()),
  'deck-none': t => S('', empty('monitor', 'No computer connected', 'Quick Actions come from the computer')),
  'deck-empty': t => S('', empty('grid', 'No Quick Actions yet', 'Add buttons in the app')),
  'toast-ok': t => S('', deck4() + `<div class="toast ok">${ic('check', 20)}<span>Deploy finished</span></div>`),
  'toast-error': t => S('', deck4() + `<div class="toast error">${ic('x', 20)}<span>Mute failed: no reply</span></div>`),
  'toast-info': t => S('', deckAway() + `<div class="toast info">${ic('about', 20)}<span>Mute needs the computer</span></div>`),
  'nav-strip': t => S('', stats(t) + `<div class="nav">` +
    [['home', 0], ['chart', 1], ['grid', 0], ['plug', 0], ['cog', 0]].map(([g, cur]) => `<i${cur ? ' class="cur"' : ''}><span>${ic(g, 28)}</span></i>`).join('') + `</div>`),
  'settings': (t, id) => S('', settingsMain(t, id)),
  'settings-theme': (t, id) => S('', settingsTheme(t, id)),
  'settings-theme-more': t => S('', settingsThemeMore(), USER_THEMES[0]), // the active theme is the user theme Tide
  'settings-about': t => S('', settingsAbout()),
  'settings-keyboard': t => S('', settingsKeyboard()),
  'settings-keyboard-unset': t => S('', settingsKeyboard(KB_UNSET)),
  'settings-screen-off': t => S('', settingsScreenOff(2)),
  'settings-screen-off-custom': t => S('', settingsScreenOff(-1, '10 MIN')),
  'restart': t => S('', restart()),
  'safe-mode': t => S('fixed', safeMode('The last 3 starts did not finish', [
    'The keyboard stopped trying, so it can still be repaired.',
    'Start normally tries once more.',
    SAFE_L3], 'USB console: on the cable, host connected')),
  'safe-mode-panel': t => S('fixed', safeMode('M-Panel removed', [
    'USB is in flashing mode: the flashing tool can connect.',
    'Start normally restarts once without these checks.',
    SAFE_L3], 'USB console: back on the cable after 1.0 s off, host connected')),
  'safe-mode-home-hold': t => S('fixed', safeMode('A finger was held on the home screen', [
    'USB is in flashing mode: the flashing tool can connect.',
    'Start normally restarts; a finger left on the screen is ignored.',
    SAFE_L3], 'USB console: back on the cable after 1.0 s off, no host yet')),
  'flash-confirm': t => S('', flashConfirm()),
  'flash-mode': t => S('fixed', flashMode([
    'USB is in flashing mode: the flashing tool can connect.',
    'Leave flash mode restarts the keyboard normally.',
    'Unplugging the keyboard and plugging it in does the same.'], true)),
  'flash-mode-plain': t => S('fixed', flashMode([
    'USB is in flashing mode: the flashing tool can connect.',
    'The screen stays like this until the keyboard restarts.',
    'To leave, unplug the keyboard and plug it in again.'], false)),
  'ambient': t => S('fixed', `<div class="amb p1"><b class="amb-c">${D.time}</b></div>`),
  'ambient-2': t => S('fixed', `<div class="amb p2"><b class="amb-c">${D.time}</b></div>`),
  'ambient-unknown': t => S('fixed', `<div class="amb p1"><b class="amb-c">${UNKNOWN}</b></div>`),
  'boot-start': t => S('', boot({ wait: 1 })),
  'boot-progress': t => S('', boot({ lit: 5, wait: 6 })),
  'boot-slow': t => S('', boot({ lit: 2, wait: 3, stage: 'Reading the card' })),  // storage is stage 2 of 5: two segments lit while it runs
  'boot-done': t => S('', boot({ lit: 12 })),
  'boot-long': t => S('', boot({ travel: 9, dim: true, stage: 'Still starting: loading profile',
    note: 'For safe mode: plug in, then hold the screen', ver: false })),
  'boot-restart': t => S('', boot({ stage: 'Restarting' })),
  'boot-restart-flash': t => S('', boot({ stage: 'Restarting in flash mode' })),
};

/* ---------- Review boards: 2 columns (2 x 2 unless stated) ---------- */

const BOARDS = {
  'home': { name: 'Home', items: [
    ['home-idle', 'Nothing playing: wallpaper, clock centred'],
    ['home-media', 'Media playing: artwork behind one large widget'],
    ['home-two', 'Two widgets: media and a stats strip'],
    ['home-noart', 'No wallpaper set: plain background, panels in surface'],
  ] },
  /* 2 x 3 */
  'home-states': { name: 'Home states', items: [
    ['home-transport', 'Media, transport only'],
    ['home-none', 'No computer and no wallpaper'],
    ['syncing', 'Syncing with the computer'],
    ['home-media-noart', 'Media, no artwork: wallpaper stays'],
    ['home-media-limited', 'Player cannot skip: Previous and Next disabled'],
    ['home-media-disabled', 'Player takes no commands: all three disabled'],
  ] },
  'stats-deck': { name: 'Stats and Quick Actions', items: [
    ['stats', 'Stats: CPU, GPU active, memory, network'],
    ['stats-absent', 'GPU not available, network stale'],
    ['deck', 'Quick Actions 4 x 4: badge, on, off, progress, folder'],
    ['deck-folder', 'Folder page: the first tile is Back'],
  ] },
  'grids-overlays': { name: 'Grids and overlays', items: [
    ['deck-3x3', '3 x 3: 141 px cells, 48 px glyphs'],
    ['deck-6x6', '6 x 6: 68 px cells, no labels'],
    ['toast-error', 'Toast: an action failed'],
    ['nav-strip', 'Navigation strip, shown on touch'],
  ] },
  'settings': { name: 'Settings', items: [
    ['settings', 'Settings: the last page of the pager'],
    ['settings-theme', 'Theme: each card drawn in its own theme'],
    ['settings-about', 'About: details, clear ghosting, restart, flash mode'],
    ['restart', 'Restart: a full page, not a pop-up'],
  ] },
  /* 2 x 3 */
  'system': { name: 'System screens', items: [
    ['safe-mode', 'Safe mode: starts kept failing (fixed colours)'],
    ['safe-mode-panel', 'Safe mode: the reason varies (M-Panel removed)'],
    ['safe-mode-home-hold', 'Safe mode: a finger was held on Home'],
    ['flash-mode', 'Flash mode: after the Flash mode button'],
    ['deck-none', 'Quick Actions: no buttons, no computer'],
    ['toast-ok', 'Toast: an action finished'],
  ] },
  /* The keyboard's own settings (Settings → Keyboard), and the clock while the time is not set */
  'clock': { name: 'Keyboard settings', items: [
    ['settings', 'Settings: Keyboard in About\'s place'],
    ['settings-keyboard', 'Keyboard: time, clock, zone, 24-hour, About'],
    ['settings-screen-off', 'Screen off: choose one, the check marks it'],
    ['settings-about', 'About: now under Keyboard'],
  ] },
  'clock-unknown': { name: 'Time not set', items: [
    ['home-time-unknown', 'After unplugging, no computer yet: dashes'],
    ['home-time-unknown-image', 'Over the wallpaper, not synced yet'],
    ['settings-keyboard-unset', 'Keyboard page with nothing set'],
    ['ambient-unknown', 'Ambient clock: dashes, the same dim colour'],
  ] },
  /* The home hold: the cue, the safe-mode screen it leads to, and the restart look into flash mode */
  'safe-hold': { name: 'Home hold and restarts', title: 'Home hold and restarts · Graphite; safe mode in fixed colours', items: [
    ['home-hold-cue', 'Finger held still for 1.75 s: 4 of 8 lit'],
    ['home-hold-cue-widgets', 'With widgets, held 2.5 s: 7 of 8 lit'],
    ['safe-mode-home-hold', 'At 3 s: the restart, then safe mode'],
    ['boot-restart-flash', 'Enter flash mode: the restart look first'],
  ] },
  'flash': { name: 'Flash mode', title: 'Flash mode · Graphite; the last two in fixed colours', items: [
    ['settings-about', 'About: two build rows and Enter flash mode'],
    ['flash-confirm', 'It asks first'],
    ['flash-mode', 'In flash mode: fixed colours, like safe mode'],
    ['flash-mode-plain', 'If the keyboard cannot stay running: no button'],
  ] },
  /* 2 x 3: the wave 3 changes, with the 4 x 4 page as it looks with the computer for comparison */
  'wave3': { name: 'Wave 3 changes', items: [
    ['deck-away', 'No computer: buttons asleep, More still opens'],
    ['toast-info', 'A tap on a sleeping button says why'],
    ['deck-empty', 'Computer attached, no buttons yet'],
    ['stats-more', 'Any four of the seven stats, in any order'],
    ['home-media-limited', 'Cannot skip: Previous and Next disabled'],
    ['deck', 'For comparison: the computer is there'],
  ] },
  /* 2 x 4: volume and microphone on Home; the last cell is Paper */
  'sound': { name: 'Sound controls', title: 'Sound controls · Graphite, last cell Paper', items: [
    ['home-sound-idle', 'Speaker at the top right; the mic is live'],
    ['home-sound-widgets', 'With widgets: output muted, mic not in use'],
    ['sound-panel', 'Panel open: volume, microphone in use'],
    ['sound-panel-muted', 'Output muted, microphone muted'],
    ['sound-panel-rows', 'No wallpaper: a third row, Screen brightness'],
    ['sound-panel-fixed', 'An output with no volume control'],
    ['level-bar', 'Volume changed elsewhere: the level bar'],
    ['sound-panel-rows', 'Paper: three rows', 'paper'],
  ] },
  'boot': { name: 'Start-up', items: [
    ['boot-start', 'Start'],
    ['boot-progress', 'Progress: one segment per step'],
    ['boot-slow', 'A slow stage names itself after 3 s'],
    ['boot-done', 'Done: all lit, then Home'],
    ['boot-long', 'Hung for 20 s: dim and moving'],
    ['boot-restart', 'Restart requested'],
  ] },
  /* items may name their own theme (third element); a board with `title` shows it instead of "name · theme" */
  'boot-themes': { name: 'Start-up themes', title: 'Start-up · in the theme stored on the keyboard', items: [
    ['boot-progress', 'Slate: progress', 'slate'],
    ['boot-done', 'Slate: done', 'slate'],
    ['boot-progress', 'Paper: progress', 'paper'],
    ['boot-done', 'Paper: done', 'paper'],
  ] },
};

/* Render policy for render.py: graphite gets every screen and every board; the other themes get these boards
   and the screens on them, plus allThemesScreens and their own themeScreens. Fixed-colour screens never depend
   on the theme. */
const RENDER = {
  allThemesBoards: ['home', 'stats-deck', 'settings'],
  allThemesScreens: ['home-media-noart'],
  themeScreens: {
    slate: ['boot-progress', 'boot-done', 'sound-panel', 'sound-panel-rows'],
    paper: ['boot-progress', 'boot-done', 'deck-away', 'stats-more', 'sound-panel', 'sound-panel-rows', 'home-media-disabled'],
  },
  fixedScreens: ['safe-mode', 'safe-mode-panel', 'safe-mode-home-hold', 'flash-mode', 'flash-mode-plain', 'ambient', 'ambient-2',
    'ambient-unknown'],
};

/* ---------- Entry points ---------- */

function renderScreen(id, themeId) {
  const fn = SCREENS[id];
  if (!fn) throw new Error('unknown screen ' + id);
  const r = fn(THEMES[themeId], themeId);
  // Fixed-colour screens use the compiled-in face and square corners, whatever the theme says.
  const a = r.cls === 'fixed' ? attrs(themeId, { typeface: 'geist', radius: 'sharp' })
    : r.root ? attrs(r.root.base, r.root.sw) + (r.root.over ? ` style="${r.root.over}"` : '') : attrs(themeId);
  return `<div class="kb${r.cls ? ' ' + r.cls : ''}" data-screen="${id}" ${a}>${r.html}</div>`;
}

function renderBoard(name, themeId) {
  const b = BOARDS[name];
  if (!b) throw new Error('unknown board ' + name);
  const title = b.title || `${b.name} · ${THEMES[themeId].name}`;
  return `<div class="board"><h1>${esc(title)}</h1><div class="board-grid">` +
    b.items.map(([id, cap, th]) => `<figure><div class="frame">${renderScreen(id, th || themeId)}</div><figcaption>${id} · ${esc(cap)}</figcaption></figure>`).join('') +
    `</div></div>`;
}

const MANIFEST = () => ({ themes: THEME_ORDER, screens: Object.keys(SCREENS), boards: Object.fromEntries(Object.entries(BOARDS).map(([k, v]) => [k, v.items.map(i => i[0])])), render: RENDER });
