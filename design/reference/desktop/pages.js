/*
 * MASS80 desktop reference pages.
 *
 * One function per page, all drawn in one shared shell (sidebar + page header + body) at 1200 x 760. Layout,
 * colour and type live in desktop.css; this file holds the sample data, the component markup helpers and the
 * page list. Keyboard screens shown in the app (device previews, theme cards) are drawn by the keyboard
 * reference (../keyboard/screens.js, kb.css) inside a shadow root and scaled from 480 px, so they are exactly
 * the approved keyboard pixels.
 *
 * Exposes one global, DESKTOP = { PAGES, render(page, theme, board), manifest() }; everything else is private,
 * because screens.js and icons.js already own many top-level names.
 *
 * Glyphs are the real Lucide icons from design/assets/icons/lucide-icons.js; fonts are the vendored files
 * declared in desktop.css. The user's wallpaper thumbnails are generated placeholder pictures and the media cover
 * is the keyboard reference's generated cover: their colours are picture content, not UI tokens. The starter
 * wallpapers are the real artwork (design/assets/wallpapers/<id>.png), linked, not copied.
 * The sample user theme "Tide" is built from tokens only (Midnight's neutrals and hues, Teal as the accent).
 */
(function () {
'use strict';

const TOKENS_HREF = '../../../host/ui/src/styles/tokens.css';
const KB_CSS_HREF = '../keyboard/kb.css';

/* ---------- Sample data ---------- */

const X = {
  kb: 'MASS 80', id: '7F3A', fw: 'm80fw 0.4.1', me: 'Studio Mac', other: 'Work Laptop', svc: '0.4.1',
  port: '/dev/cu.usbmodem1101',
};
const HUES = ['neutral', 'red', 'orange', 'yellow', 'green', 'teal', 'blue', 'purple', 'pink'];

/* Sample user theme: Midnight neutrals and hues, Teal accent, glyph tiles, round corners. TIDE_BAD is the state
   being edited, with Muted set to a colour that is too faint (Midnight's Off): one validation problem. */
const TIDE = { base: 'midnight', attrs: { tile: 'glyph', radius: 'round' }, over: '--m80-accent: var(--m80-hue-teal); --m80-on-accent: var(--m80-hue-teal-on);' };
const TIDE_BAD = TIDE.over + ' --m80-muted: var(--m80-off);';

let CUR = 'graphite'; // theme of the page being rendered

/* ---------- Glyphs ---------- */

/* Glyphs come only from the generated Lucide module (design/assets/icons/lucide-icons.js, loaded by index.html):
   ICONS maps each reference glyph name to a real Lucide icon (design/assets/icons/map.json). A missing name is an
   error, never a stand-in. */
function I(name, size = 16, cls = '') {
  const body = ICONS[name];
  if (!body) throw new Error('no Lucide icon mapped for ' + name + ' (design/assets/icons/map.json)');
  return `<svg class="i${cls ? ' ' + cls : ''}" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" ` +
    `stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
}

/* ---------- Component helpers (markup only; every look is in desktop.css) ---------- */

const h = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const dot = (k = 'ok') => `<i class="dot${k === 'ok' ? '' : ' ' + k}"></i>`;
const pill = (text, k, cls = '') => `<span class="pill${cls ? ' ' + cls : ''}">${k ? dot(k) : ''}${text}</span>`;
const btn = (label, kind = 'sec', o = {}) => `<span class="btn btn-${kind}${o.sm ? ' btn-sm' : ''}${o.dis ? ' dis' : ''}${o.cls ? ' ' + o.cls : ''}">` +
  `${o.icon ? I(o.icon, o.sm ? 14 : 16) : ''}${label}</span>`;
const ibtn = (icon, kind = 'quiet', o = {}) => `<span class="btn btn-${kind} btn-icon${o.sm ? ' btn-sm' : ''}${o.dis ? ' dis' : ''}${o.cls ? ' ' + o.cls : ''}">${I(icon, o.size || 16)}</span>`;
const sw = (on, dis) => `<span class="switch${on ? ' on' : ''}${dis ? ' dis' : ''}"><i></i></span>`;
const seg = (opts, on, cls = '') => `<span class="seg${cls ? ' ' + cls : ''}">${opts.map((o, k) => `<span${k === on ? ' class="on"' : ''}>${o}</span>`).join('')}</span>`;
const field = (text, o = {}) => `<span class="field${o.ph ? ' placeholder' : ''}${o.mono ? ' mono' : ''}${o.cls ? ' ' + o.cls : ''}"${o.w ? ` style="width:${o.w}px"` : ''}>` +
  `${o.icon ? I(o.icon, 16) : ''}<span>${text}</span>${o.end ? `<span class="end">${o.end}</span>` : ''}</span>`;
const select = (text, o = {}) => field(text, Object.assign({}, o, { end: (o.end || '') + I('chev', 14) }));
const stepper = v => `<span class="stepper"><i>${I('minus', 14)}</i><b>${v}</b><i>${I('plus', 14)}</i></span>`;
const kbd = k => `<span class="kbd">${k}</span>`;
const lbl = (t, cls = '') => `<span class="lbl${cls ? ' ' + cls : ''}">${t}</span>`;
const link = t => `<span class="link">${t}</span>`;
const itile = (hue, icon, size = 32) => `<i class="itile${size === 40 ? ' s40' : size === 24 ? ' s24' : ''} h-${hue}">${I(icon, size === 40 ? 20 : 16)}</i>`;

/* meter(frac, {acc, thin, n}): segmented bars quantise to whole segments; solid bars (data-bar solid) fill the
   exact fraction. Fill is the element's hue (set h-<hue> on a parent), or the accent with acc. */
function meter(frac, o = {}) {
  const solid = THEMES[CUR].bar === 'solid';
  const cls = `meter${solid ? ' solid' : ''}${o.acc ? ' acc' : ''}${o.thin ? ' thin' : ''}${o.idle ? ' idle' : ''}${o.cls ? ' ' + o.cls : ''}`;
  if (solid) return `<div class="${cls}"><i style="width:${(frac * 100).toFixed(1)}%"></i></div>`;
  const n = o.n || 24, on = Math.round(frac * n);
  return `<div class="${cls}">${Array.from({ length: n }, (_, k) => `<i${k < on ? ' class="on"' : ''}></i>`).join('')}</div>`;
}
/* slider: the meter plus the keyboard's bar thumb, centred on the edge of the fill */
function slider(frac, v, n = 24) {
  const at = THEMES[CUR].bar === 'solid' ? frac : Math.round(frac * n) / n;
  return `<div class="slider"><div class="slider-t">${meter(frac, { acc: 1, n })}<i class="slider-thumb" style="left:${(at * 100).toFixed(2)}%"></i></div><span class="slider-v">${v}</span></div>`;
}
function vbar(frac) {
  if (THEMES[CUR].bar === 'solid') return `<div class="vbar solid"><i style="height:${(frac * 100).toFixed(1)}%"></i></div>`;
  const on = Math.round(frac * 10);
  return `<div class="vbar">${Array.from({ length: 10 }, (_, k) => `<i${k < on ? ' class="on"' : ''}></i>`).join('')}</div>`;
}

const panel = (title, body, o = {}) => `<section class="panel${o.cls ? ' ' + o.cls : ''}">` +
  (title !== null ? `<div class="panel-h">${title ? `<h2>${title}</h2>` : ''}${o.right ? `<div class="panel-r">${o.right}</div>` : ''}</div>` : '') +
  `${o.desc ? `<p class="panel-d">${o.desc}</p>` : ''}${body}</section>`;
const set = (label, ctl, o = {}) => `<div class="set${o.cls ? ' ' + o.cls : ''}"><div class="set-l"><b>${label}</b>${o.sub ? `<small>${o.sub}</small>` : ''}</div>` +
  `<div class="set-c${o.mono ? ' mono' : ''}">${ctl}</div></div>`;
const li = (tile, title, sub, end) => `<div class="li">${tile}<div class="li-t"><b>${title}</b>${sub ? `<small>${sub}</small>` : ''}</div>${end ? `<div class="li-e">${end}</div>` : ''}</div>`;
const mt = (hue, icon, o = {}) => `<span class="mt${o.s28 ? ' s28' : ''}${o.cur ? ' cur' : ''}${o.on ? ' on' : ''} h-${hue}">${I(icon, o.s28 ? 16 : 20)}</span>`;

/* Keyboard screen preview: drawn by the keyboard reference in a shadow root, scaled from 480 px to `size`.
   o.attrs overrides switches on the screen root; o.over adds token overrides (a user theme); o.extra adds CSS. */
const EXTRA = {
  sel1: '.grid .tile:first-child { outline: 3px solid var(--m80-text); outline-offset: 3px; }',
};
function kbp(screen, theme, size, o = {}) {
  return `<div class="kbp" style="width:${size}px;height:${size}px" data-screen="${screen}" data-tid="${theme}" data-size="${size}"` +
    `${o.over ? ` data-over="${h(o.over)}"` : ''}${o.attrs ? ` data-attrs="${h(JSON.stringify(o.attrs))}"` : ''}${o.extra ? ` data-extra="${o.extra}"` : ''}></div>`;
}
const frame = inner => `<div class="frame">${inner}</div>`;
/* Home as the Appearance page's settings make it, which the keyboard reference has no single screen for: media on
   and playing (artwork behind), the first of two strips (the only one that fits under media), sound controls on (the
   speaker at the top right). Built only from the keyboard reference's own parts (home-two plus soundEntry) and added
   to its screen table in this document alone, under a desktop- id. */
SCREENS['desktop-home-appearance'] = t => S('img', artBg() + topLine() + media(t) + strip() + soundEntry() + pages());
function mountPreviews() {
  for (const el of document.querySelectorAll('.kbp')) {
    const root = el.attachShadow({ mode: 'open' });
    const s = (+el.dataset.size / 480).toFixed(5);
    root.innerHTML = `<link rel="stylesheet" href="${TOKENS_HREF}"><link rel="stylesheet" href="${KB_CSS_HREF}">` +
      `<style>:host { display: block; overflow: hidden; } .kb { transform: scale(${s}); transform-origin: 0 0; } ${EXTRA[el.dataset.extra] || ''}</style>` +
      renderScreen(el.dataset.screen, el.dataset.tid);
    const kb = root.querySelector('.kb');
    if (el.dataset.attrs) for (const [k, v] of Object.entries(JSON.parse(el.dataset.attrs))) kb.setAttribute('data-' + k, v);
    if (el.dataset.over) kb.style.cssText += el.dataset.over;
  }
}

/* Placeholder wallpapers (generated pictures; colours are content, not tokens). Dunes is the keyboard
   reference's own wallpaper placeholder. */
const WALL = {
  Dunes: () => dunes(),
  Harbour: () => `<svg viewBox="0 0 480 480" preserveAspectRatio="xMidYMid slice"><rect width="480" height="480" fill="#0d1f3c"/><circle cx="350" cy="120" r="38" fill="#efe9cf"/>` +
    `<path d="M0 300h480v180H0z" fill="#081530"/><path d="M40 300h40v-70h30v70h30v-40h40v40h60v-90h34v90h50v-56h40v56h76v-30h40v30" fill="#132a4f"/>` +
    `<path d="M70 330h80M200 352h120M330 330h90M40 380h140M260 400h150" stroke="#f3c56a" stroke-width="5" stroke-linecap="round" opacity=".7"/></svg>`,
  Fog: () => `<svg viewBox="0 0 480 480" preserveAspectRatio="xMidYMid slice"><rect width="480" height="480" fill="#c7d1cd"/>` +
    `<path d="M0 250 90 170l80 60 90-100 110 90 110-70v330H0z" fill="#93a8a1"/><path d="M0 330 120 250l100 70 120-90 140 100v150H0z" fill="#61807a"/>` +
    `<path d="M0 400 140 340l110 50 120-60 110 50v100H0z" fill="#365650"/></svg>`,
  Lanterns: () => `<svg viewBox="0 0 480 480" preserveAspectRatio="xMidYMid slice"><rect width="480" height="480" fill="#2b1332"/>` +
    `<circle cx="140" cy="170" r="70" fill="#ff9a3c"/><circle cx="330" cy="120" r="50" fill="#ffcf6b"/><circle cx="300" cy="320" r="90" fill="#e8613c"/>` +
    `<circle cx="110" cy="380" r="40" fill="#ffcf6b"/><path d="M140 0v100M330 0v70M300 0v230M110 0v340" stroke="#5a2d55" stroke-width="4"/></svg>`,
  Aurora: () => `<svg viewBox="0 0 480 480" preserveAspectRatio="xMidYMid slice"><rect width="480" height="480" fill="#071a26"/>` +
    `<path d="M-20 260C80 120 200 220 300 110s160-40 220-90" stroke="#2fd4a3" stroke-width="60" fill="none" opacity=".75"/>` +
    `<path d="M-20 330C100 220 220 300 330 200s140-60 190-100" stroke="#7b5cff" stroke-width="44" fill="none" opacity=".6"/>` +
    `<path d="M0 420 120 380l120 30 120-40 120 30v60H0z" fill="#03101a"/></svg>`,
  Paper: () => `<svg viewBox="0 0 480 480" preserveAspectRatio="xMidYMid slice"><rect width="480" height="480" fill="#efe6d4"/>` +
    `<path d="M0 120h480M0 200h480M0 280h480M0 360h480" stroke="#d8c9ad" stroke-width="3"/><circle cx="360" cy="150" r="60" fill="#e0794f"/></svg>`,
};

/* ---------- Shell ---------- */

const NAV = [
  ['overview', 'home', 'Overview', 'blue'],
  'Screen',
  ['appearance', 'theme', 'Appearance', 'pink'],
  ['stats', 'chart', 'Stats', 'green'],
  ['quick-actions', 'grid', 'Quick Actions', 'orange'],
  ['plugins', 'plug', 'Plugins', 'purple'],
  'Keyboard',
  ['display-sleep', 'moon', 'Display & Sleep', 'yellow'],
  ['files', 'dir', 'Files', 'teal'],
  ['computers', 'monitor', 'Computers', 'neutral'],
  ['device', 'chip', 'Device', 'red'],
];

/* The service row in the sidebar foot, one per ServiceLifecycle state (sidebar.md "States"): dot, words, and the
   version while running. wrong-own: the app's own service speaks another protocol; wrong-other: one started outside
   the app does. */
const SVC_ROW = {
  running: ['ok', 'Service running', 1],
  checking: ['off', 'Connecting to the service'],
  starting: ['off', 'Starting the service'],
  restarting: ['off', 'Restarting the service'],
  stopping: ['off', 'Stopping the service'],
  'not-responding': ['warn', 'Service not responding'],
  stopped: ['off', 'Service stopped'],
  failed: ['err', 'Service did not start'],
  crashed: ['err', 'Service quit unexpectedly'],
  'wrong-own': ['warn', 'Service needs a restart'],
  'wrong-other': ['warn', 'Service cannot be used'],
};

function sidebar(cur, o) {
  const dev = { ok: ['ok', 'Connected'], none: ['off', 'Not connected'], unknown: ['off', 'Unknown'], safe: ['warn', 'Safe mode'] }[o.dev || 'ok'];
  const nav = NAV.map(n => typeof n === 'string'
    ? `<div class="nav-sec">${lbl(n)}</div>`
    : `<div class="nav-item${n[0] === cur ? ' cur' : ''}">${itile(n[3], n[1], 24)}${n[2]}</div>`).join('');
  const s = SVC_ROW[o.svc || 'running'];
  const svc = `${dot(s[0])}<span>${s[1]}</span>${s[2] ? `<span class="mono">${o.ver || X.svc}</span>` : ''}`;
  return `<aside class="side"><div class="lights"><i></i><i></i><i></i></div>` +
    `<div class="devcard">${I('kbd', 24)}<div class="devcard-t"><b>${X.kb}</b><span>${dot(dev[0])}${dev[1]}</span></div></div>` +
    `<nav class="nav">${nav}</nav><div class="svc">${svc}</div></aside>`;
}

function head(title, desc, right = '', o = {}) {
  return `<header class="page-h">${o.back ? `<span class="btn btn-quiet btn-icon page-h-back">${I('chevl', 20)}</span>` : ''}` +
    `<div class="page-h-t"><h1>${title}</h1><p>${desc}</p></div>${right ? `<div class="page-h-r">${right}</div>` : ''}</header>`;
}

/* scope control: 'all' or 'me'; open shows the menu state; fixed = always this computer (no menu) */
const scope = (which = 'all', o = {}) => `<span class="scope${o.open ? ' open' : ''}${o.fixed ? ' fixed' : ''}">${I('monitor', 16)}` +
  `<span>${which === 'all' ? 'All computers' : X.me + ' only'}</span>${o.fixed ? '' : I('chev', 14)}</span>`;

function win(cur, header, body, o = {}) {
  return `<div class="win">${sidebar(cur, o)}<main class="main">${header}<div class="body">${body}</div>${o.toast || ''}${o.float || ''}</main>${o.overlay || ''}</div>`;
}

/* Problem banner and notice (banner.md): the severity's glyph in a neutral 32 px icon tile, the title, the detail (at
   most two lines), an end slot (time, small buttons). One stack under the page header, most severe first. */
const SEV_GLYPH = { err: 'alert', warn: 'warn', info: 'about' };
const pban = (sev, title, detail, end = '') => `<div class="pban"><i class="itile h-neutral sev-${sev}">${I(SEV_GLYPH[sev], 16)}</i>` +
  `<div class="pban-t"><b>${title}</b>${detail ? `<p>${detail}</p>` : ''}</div>${end ? `<div class="pban-e">${end}</div>` : ''}</div>`;
const pbans = list => `<div class="pbans">${list.join('')}</div>`;

/* Sample problems and notices (lifecycle fixtures problems_examples.json, in the wording of banner.md). */
const CFG = '/Users/me/Library/Application Support/dev.m80.m80d/config.toml';
const PROB = {
  portBusy: () => pban('err', 'Another program is using the keyboard’s port',
    `${X.port} is open in another program, such as a serial monitor or a flashing tool. Close that program and the keyboard connects by itself.`),
  cardFull: () => pban('warn', 'The keyboard’s SD card is almost full', '12.0 MB free of 29.7 GB. Delete files you no longer need.',
    btn('Open Files', 'sec', { sm: 1 })),
  statsOff: () => pban('info', 'Stats are turned off', `[stats] enabled = false in ${CFG}, so the keyboard shows no live stats.`),
  firstRun: () => pban('info', 'The MASS80 service now starts when you log in',
    'So the keyboard keeps its clock, stats and Quick Actions even when this app is closed. You can change this under Start at login.',
    btn('Turn off', 'sec', { sm: 1 }) + btn('Keep it on', 'pri', { sm: 1 })),
  incident: () => pban('info', 'The MASS80 service quit unexpectedly and was restarted', 'The service crashed.',
    `<span class="li-time">09:47</span>${btn('Show details', 'sec', { sm: 1 })}${btn('Dismiss', 'quiet', { sm: 1 })}`),
};

/* The service body (states.md): the page body in every service state but running. o: glyph, sev (err | warn), title,
   text, mono (the service's own message), acts (buttons), links, foot, login (the Start at login line: stopped, did not
   start, quit unexpectedly and cannot be used; it is the only way to turn Start at login off while no service runs). */
const FOOT = `Or start it from a terminal with <span class="mono">m80d run</span>. This window reconnects by itself.`;
function svcBody(o) {
  return `<div class="pg-empty"><div class="empty svcb"><div class="empty-hero${o.sev ? ' ' + o.sev : ''}">${I(o.glyph, 28)}</div><h2>${o.title}</h2>` +
    (o.text ? `<p>${o.text}</p>` : '') +
    (o.mono ? `<pre class="monoblk">${h(o.mono)}</pre>` : '') +
    (o.acts ? `<div class="empty-acts">${o.acts}</div>` : '') +
    (o.links ? `<div class="empty-links">${o.links.map(link).join('')}</div>` : '') +
    (o.foot ? `<p class="cap muted es-foot">${o.foot}</p>` : '') +
    (o.login ? `<p class="cap muted es-login">Start at login is on. ${link('Turn off')}</p>` : '') + `</div></div>`;
}
const OV_HEAD = () => head('Overview', 'The keyboard, the MASS80 service and what the screen shows right now.');
const CFG_MSG = `invalid config ${CFG}: TOML parse error at line 3, column 9\n  |\n3 | level = \n  |         ^\nstring values must be quoted, expected literal string`;
const SVC_STATES = {
  starting: () => win('overview', OV_HEAD(), svcBody({ glyph: 'power', title: 'Starting the MASS80 service…', text: 'This takes a few seconds.' }),
    { dev: 'unknown', svc: 'starting' }),
  stopped: () => win('overview', OV_HEAD(), svcBody({ glyph: 'power', title: 'The MASS80 service is stopped.',
    text: 'You stopped the service. The keyboard keeps working, but stats, Quick Actions, time sync and file transfers need the service.',
    acts: btn('Start the service', 'pri', { icon: 'playo' }) + btn('Open logs', 'sec', { icon: 'file' }),
    links: ['Show details', 'Copy details'], foot: FOOT, login: 1 }), { dev: 'unknown', svc: 'stopped' }),
  failed: o => win('overview', OV_HEAD(), svcBody({ glyph: 'alert', sev: 'err', title: 'The MASS80 service did not start.',
    text: 'The service’s configuration file has a mistake on line 3.', mono: CFG_MSG,
    acts: btn('Try again', 'pri', { icon: 'restart' }) + btn('Show the configuration file') + btn('Open logs', 'sec', { icon: 'file' }),
    links: ['Show details', 'Copy details'], foot: FOOT, login: 1 }), { dev: 'unknown', svc: 'failed', overlay: o && o.dialog ? detailsDialog() : '' }),
  crashed: () => win('device', head('Device', 'Firmware, restarts and the MASS80 service on this computer.'), svcBody({ glyph: 'alert', sev: 'err',
    title: 'The MASS80 service quit unexpectedly.',
    text: 'The service crashed. It stopped 3 times within a minute, so the app stopped restarting it.',
    acts: btn('Try again', 'pri', { icon: 'restart' }) + btn('Open logs', 'sec', { icon: 'file' }),
    links: ['Show details', 'Copy details'], foot: FOOT, login: 1 }), { dev: 'unknown', svc: 'crashed' }),
  wrong: () => win('overview', OV_HEAD(), svcBody({ glyph: 'warn', sev: 'warn', title: 'This app cannot use the running MASS80 service.',
    text: `The running service (version <span class="mono">0.9.0</span>) is newer than this app works with. Restart it to use this app’s version, <span class="mono">${X.svc}</span>.`,
    acts: btn('Restart the service', 'pri', { icon: 'restart' }) + btn('Open logs', 'sec', { icon: 'file' }),
    links: ['Show details', 'Copy details'], login: 1 }), { dev: 'unknown', svc: 'wrong-own' }),
};

/* The details dialog, "What happened" (dialog.md, Details): the reason, when and how it ended, the service's message,
   the last lines of the log (scrolling inside, newest at the bottom, opened at the bottom). */
const LOG_TAIL = [
  '2026-11-14T09:11:58.204Z  INFO m80d: m80d starting version="0.4.1"',
  '2026-11-14T09:11:58.311Z  INFO m80d::service: listening path="/Users/me/Library/Application Support/dev.m80.m80d/m80d.sock"',
  '2026-11-14T09:11:58.640Z  INFO m80_link::supervisor: linked generation=1',
  '2026-11-14T09:12:00.015Z  INFO m80d::features::time: clock set on the keyboard',
  '2026-11-14T10:11:40.002Z  INFO m80d: stopping reason="stopped on request (service.stop)"',
  '2026-11-14T10:11:40.118Z  INFO m80d: stopped code=0',
  '2026-11-14T10:12:01.507Z  INFO m80d: m80d starting version="0.4.1"',
  `m80d: ${CFG_MSG}`,
  '2026-11-14T10:12:11.533Z  INFO m80d: m80d starting version="0.4.1"',
  `m80d: ${CFG_MSG}`,
].join('\n');
function detailsDialog() {
  return `<div class="scrim"><div class="dialog details"><h3>What happened</h3>` +
    `<p>The service’s configuration file has a mistake on line 3.</p>` +
    `<div class="dkv"><div>${lbl('When')}<span class="mono">10:12</span></div><div>${lbl('Exit')}<span class="mono">code 4</span></div></div>` +
    `<div class="dsec">${lbl('Service message')}</div><pre class="monoblk">${h(CFG_MSG)}</pre>` +
    `<div class="dsec">${lbl('Last lines of the log')}<span class="mono cap muted">~/Library/Logs/m80d.log</span></div>` +
    `<pre class="logbox">${h(LOG_TAIL)}</pre>` +
    `<div class="dialog-acts">${btn('Copy details')}${btn('Open logs', 'sec', { icon: 'file' })}<span class="sp"></span>${btn('Close')}</div></div></div>`;
}

/* ---------- Pages ---------- */

/* Overview. o.notices: the first run, with an almost full SD card and stats turned off (banners above the panels);
   o.incident: the service crashed at 09:47 and launchd restarted it (incident banner; problem rows in Recent). */
function overview(o = {}) {
  const kv = (k, v, mono) => `<div><dt class="lbl">${k}</dt><dd${mono ? ' class="mono"' : ''}>${v}</dd></div>`;
  const used = o.notices ? 29.69 : 12.4;
  const kb = panel('Keyboard',
    `<dl class="kv">${kv('Name', X.kb)}${kv('ID', X.id, 1)}${kv('Firmware', X.fw, 1)}${kv('Uptime', '2 d 3 h', 1)}${kv('Brightness', '70%', 1)}${kv('Computer', X.me)}</dl>` +
    `<div class="store"><div class="store-h">${lbl('Storage')}<span class="mono cap">${used.toFixed(1)} <span class="muted">of 29.7 GB</span></span></div><div class="h-teal">${meter(used / 29.7)}</div></div>`,
    { right: pill('Connected', 'ok') });
  const svc = panel('Service',
    set('Version', X.svc, { cls: 'compact', mono: 1 }) + set('Started by', 'Start at login', { cls: 'compact' }) +
    set('Running for', o.notices ? '1 min' : o.incident ? '52 min' : '3 h 12 min', { cls: 'compact', mono: 1 }) + set('Start at login', sw(true), { cls: 'compact' }),
    { right: pill('Running', 'ok') });
  const now = panel('Showing now',
    `<div class="now">${frame(kbp('home-media', CUR, 280))}<div class="now-t">${lbl('Display')}` +
    `<div class="now-state">${dot()}On: you are active</div>` +
    `<p>The screen dims after 2 min without activity and turns off after 5 min.</p>` +
    `<div class="now-meta"><div><span>Since</span><span class="mono">09:12</span></div><div><span>Showing</span><span class="mono">Home</span></div>` +
    `<div><span>Brightness</span><span class="mono">70%</span></div></div>` +
    `<div class="now-acts">${btn('Sleep now', 'sec', { icon: 'moon' })}${btn('Keep awake for 1 hour', 'sec', { icon: 'awake' })}</div></div></div>`,
    { right: link('Display & Sleep') });
  const rec = o.incident ? [
    ['orange', 'grid', 'Mute ran', 'Quick Actions · finished in 12 ms', '10:39'],
    ['neutral', 'check', 'The keyboard’s SD card is almost full', 'Resolved', '10:31', 'ok'],
    ['neutral', 'warn', 'The keyboard’s SD card is almost full', '12.0 MB free of 29.7 GB. Delete files you no longer need.', '10:20', 'warn'],
    ['blue', 'refresh', 'Synced with Studio Mac', 'Theme, Quick Actions and sleep', '10:12'],
    ['teal', 'dir', 'lanterns.jpg received', '1.2 MB into /pictures', '09:58'],
  ] : [
    ['orange', 'grid', 'Mute ran', 'Quick Actions · finished in 12 ms', '10:39'],
    ['blue', 'refresh', 'Synced with Studio Mac', 'Theme, Quick Actions and sleep', '10:12'],
    ['teal', 'dir', 'lanterns.jpg received', '1.2 MB into /pictures', '09:58'],
    ['yellow', 'sun', 'Screen woke', 'The screen was touched', '09:12'],
    ['green', 'kbd', 'Keyboard connected', 'USB · m80fw 0.4.1', '09:11'],
  ];
  /* rows of kind problem: a neutral tile with the state's glyph in its status colour (ok, warn, err) */
  const rtile = r => r[5] ? `<i class="itile h-neutral sev-${r[5]}">${I(r[1], 16)}</i>` : itile(r[0], r[1]);
  const recent = panel('Recent', rec.map(r => li(rtile(r), r[2], r[3], `<span class="li-time">${r[4]}</span>`)).join(''),
    { right: link('Activity') });
  const top = o.notices ? pbans([PROB.cardFull(), PROB.firstRun(), PROB.statsOff()]) : o.incident ? pbans([PROB.incident()]) : '';
  return win('overview', OV_HEAD(), `${top}<div class="pg-ov">${kb}${svc}${now}${recent}</div>`);
}

/* Starter wallpapers (design/assets/wallpapers/wallpapers.json order); the real artwork, linked from the page. */
const STARTERS = [['contour', 'Contour'], ['phase', 'Phase'], ['orbit', 'Orbit'], ['tide', 'Tide'], ['fold', 'Fold'], ['lanes', 'Lanes']];
const starterImg = id => `<img src="../../assets/wallpapers/${id}.png" alt="">`;

/* Appearance. o.add: the Add image menu open. The page scrolls (Theme, Wallpaper, Home screen, Media, Sound);
   appearance-home and appearance-sound are the same page scrolled (PAGES scroll). */
function appearance(o = {}) {
  const tcard = (tid, name, scheme, o = {}) => `<div class="tc${o.cur ? ' cur' : ''}">${frame(kbp('deck', tid, 106, o.kb || {}))}` +
    `<div class="tc-f"><b>${name}</b>${o.edit ? link('Edit') : o.cur ? `<span class="tc-check">${I('check', 14)}</span>` : `<small>${scheme}</small>`}</div></div>`;
  const cards = THEME_ORDER.map(id => tcard(id, THEMES[id].name, id === 'paper' ? 'Light' : 'Dark', { cur: id === CUR })).join('') +
    tcard(TIDE.base, 'Tide', 'Dark', { kb: TIDE, edit: 1 }) +
    `<div class="tc new">${I('plus', 20)}New theme</div>`;
  const themes = panel('Theme', `<div class="tcs">${cards}</div>`, { right: btn('Import theme', 'quiet', { sm: 1, icon: 'download' }) });
  /* This slot's list, in rotation order: the person's pictures and two starters; Dunes is shown (rotation off). */
  const LIST = [WALL.Dunes(), starterImg('contour'), WALL.Harbour(), starterImg('lanes'), WALL.Lanterns(), WALL.Aurora()];
  const listed = ['contour', 'lanes'];
  const thumbs = LIST.map((pic, n) => `<div class="wp${n === 0 ? ' cur' : ''}">${pic}${n === 0 ? `<span class="tc-check">${I('check', 12)}</span>` : ''}</div>`).join('') +
    `<div class="wp add${o.add ? ' open' : ''}">${I('plus', 16)}Add image</div>`;
  const walls = panel('Wallpaper', `<div class="wps">${thumbs}</div><p class="fhint">PNG or JPEG. Pictures are cropped to 480 × 480 and darkened so the clock stays readable.</p>`,
    { right: `<span class="t2">Rotate</span>${select('Off', { w: 176 })}` });
  /* Home screen: per computer (fixed pill in the head), except the Clock row: 12 or 24 hour time is the keyboard's own
     (clock.h12), marked by the plain status pill "This keyboard" before its control. Two strips; Home has room for three. */
  const STRIPS = [['CPU', 'Memory', 'CPU temperature'], ['GPU active', 'Memory', 'GPU memory']];
  const strips = STRIPS.map((s, k) => s.map(n => select(n)).join('') +
    `<span class="hs-acts">${ibtn('arrup', 'quiet', { sm: 1, size: 14, dis: k === 0 })}${ibtn('arrdn', 'quiet', { sm: 1, size: 14, dis: k === STRIPS.length - 1 })}` +
    `${ibtn('x', 'quiet', { sm: 1, size: 14 })}</span>`).join('');
  const home = panel('Home screen',
    set('Clock', pill('This keyboard') + seg(['24-hour', '12-hour'], 0), { sub: 'Kept on the keyboard, the same with every computer.' }) +
    set('Media on Home', sw(true), { sub: 'What plays on this computer shows on Home. Track titles go only to the keyboard.' }) +
    `<div class="hs-sec"><b>Stats strips</b><div class="hs-strips">${strips}</div>` +
    `<div class="hs-add">${btn('Add strip', 'sec', { sm: 1, icon: 'plus' })}<span>While media plays, only the first strip shows.</span></div></div>`,
    { right: scope('me', { fixed: 1 }), cls: 'ap-home' });
  /* Media: capability full, something playing (the keyboard reference's sample track and generated cover). */
  const media = panel('Media',
    `<div class="md-status">${pill('Works here', 'ok')}<span>Now playing works on this computer.</span></div>` +
    `<div class="md-now"><span class="md-cover">${cover()}</span><div class="li-t"><b>Low Tide at Noon</b><small>The Paper Lanterns</small></div>` +
    `<span class="md-ctl">${ibtn('prev', 'sec')}${ibtn('pause', 'sec')}${ibtn('next', 'sec')}</span></div>` +
    `<p class="fhint">These buttons test the controls without the keyboard.</p>` +
    `<p class="note md-note">${I('shield', 16)}<span>Track titles and covers go only to the keyboard, over USB.</span></p>`,
    { right: scope('me', { fixed: 1 }), cls: 'ap-media' });
  /* Sound: per computer, like Media. Both switches on; this computer has volume, mute and a microphone. */
  const sound = panel('Sound',
    set('Show sound controls on Home', sw(true), { sub: 'A speaker button at the top right of Home opens volume and microphone controls.' }) +
    set('Show the level when volume changes', sw(true), { sub: 'A bar appears briefly on the keyboard when you change volume from keys or the computer.' }) +
    set('This computer', `<span class="sd-cap">${I('volu', 16)}${I('mic', 16)}<span>Volume, mute, microphone</span></span>`),
    { right: scope('me', { fixed: 1 }), cls: 'ap-sound', desc: 'Volume and microphone controls on the keyboard’s Home screen.' });
  /* Add image menu: a picture from the computer, or a starter (one already in the list is disabled: Added). */
  const menu = o.add ? `<div class="menu ap-add-menu">` +
    `<div class="menu-i">${I('image', 16, 'ig')}<div><b>Choose a picture…</b><small>PNG or JPEG</small></div></div>` +
    `<div class="menu-sep"></div>${lbl('Starters', 'menu-lbl')}` +
    STARTERS.map(([id, name]) => listed.includes(id)
      ? `<div class="menu-i pic dis"><span class="menu-thumb">${starterImg(id)}</span><b>${name}</b><span class="menu-end">${I('check', 14)}Added</span></div>`
      : `<div class="menu-i pic${id === 'phase' ? ' hover' : ''}"><span class="menu-thumb">${starterImg(id)}</span><b>${name}</b></div>`).join('') +
    `</div>` : '';
  const prev = panel('Preview',
    `<div class="tabs ap-tabs"><span class="tab on">Home</span><span class="tab">Stats</span><span class="tab">Quick Actions</span></div>` +
    `${frame(kbp('desktop-home-appearance', CUR, 270))}` +
    `<div class="ap-rows">${set('Theme', THEMES[CUR].name, { cls: 'compact' })}${set('Wallpaper', 'Dunes', { cls: 'compact' })}${set('Rotate', 'Off', { cls: 'compact' })}` +
    `${set('Applies to', 'All computers', { cls: 'compact' })}</div>` +
    `<p class="note ap-note">${I('about', 16)}<span>Home shows the wallpaper, or the cover while media plays. Stats, Quick Actions and this app wear the theme\u2019s colours.</span></p>`,
    { cls: 'ap-prev' });
  return win('appearance', head('Appearance', 'Theme and wallpaper for the keyboard screen. This app wears the same theme.', scope('all')),
    `<div class="pg-ap"><div class="col">${themes}${walls}${home}${media}${sound}</div>${prev}</div>`, { float: menu });
}

function themeEditor() {
  const prev = panel(null,
    `<div class="tabs te-tabs"><span class="tab">Home</span><span class="tab on">Stats</span><span class="tab">Quick Actions</span></div>` +
    frame(kbp('stats', TIDE.base, 300, { attrs: TIDE.attrs, over: TIDE_BAD })), { cls: 'te-prev' });
  const checks = panel(null,
    `<div class="checks-h"><i class="err">${I('x', 16)}</i><b class="t-emph">1 problem</b><span class="muted">· 43 of 46 checks pass</span></div>` +
    `<div class="check"><span class="check-sw" data-theme="midnight"><i class="sw-muted"></i><i class="sw-surface"></i></span>` +
    `<div class="check-t"><b>Muted text on Surface is 3.4:1; it needs 4.5:1.</b><small>Set in Advanced. Also too faint on Background and Surface 2.</small></div>` +
    `<span class="check-a">${btn('Brighten muted', 'sec', { sm: 1 })}</span></div>`, { cls: 'te-checks' });
  const hp = (cur, kind) => `<div class="hp${kind ? ' ' + kind : ''}">${HUES.map(x => `<i class="h-${x}${x === cur ? ' cur' : ''}"></i>`).join('')}` +
    `<span class="hp-name">${cur[0].toUpperCase() + cur.slice(1)}</span></div>`;
  const palette = `<span class="palette">${HUES.slice(1).map(x => `<i class="h-${x}"></i>`).join('')}</span>`;
  const form = `<div class="form">` +
    `<span class="flabel">Name</span>${field('Tide')}` +
    `<span class="flabel">Scheme</span><span>${seg([I('moon', 14) + 'Dark', I('sun', 14) + 'Light'], 0)}</span>` +
    `<span class="flabel">Background tint</span>${hp('blue', 'tint')}` +
    `<span class="flabel">Accent</span>${hp('teal')}` +
    `<span class="flabel">Hue palette</span>${select('Vivid', { end: palette })}` +
    `</div><p class="fhint te-hint">Simple mode works out the twelve neutral colours from the tint, so text stays readable.</p>`;
  const character = `<div class="te-char">${lbl('Switches')}<div class="grid2">` +
    `<div><span class="flabel">Tile style</span>${seg(['Tinted', 'Glyph'], 1)}</div>` +
    `<div><span class="flabel">Corners</span>${seg(['Sharp', 'Soft', 'Round'], 2)}</div>` +
    `<div><span class="flabel">Bar style</span>${seg(['Segmented', 'Solid'], 0)}</div>` +
    `<div><span class="flabel">Typeface</span>${seg(['Geist', 'Alexandria'], 0)}</div></div></div>`;
  const footer = `<div class="footer">${btn('Save', 'pri', { dis: 1 })}<span class="muted cap">Fix 1 problem to save</span><span class="sp"></span>` +
    `${btn('Export', 'sec', { icon: 'upload' })}${btn('Delete', 'danger', { cls: 'btn-quiet', icon: 'trash' })}</div>`;
  const edit = panel('Colours', form + character + footer, { right: seg(['Simple', 'Advanced'], 0), cls: 'te-edit' });
  return win('appearance', head('Tide', 'Your theme. The preview follows every change; the keyboard gets it when you save.', pill('Not saved'), { back: 1 }),
    `<div class="pg-te-cols"><div class="col">${prev}${checks}</div>${edit}</div>`);
}

function statsPage() {
  const rows = [
    { h: 'blue', k: 'CPU', note: '3.20 GHZ · 45°C', v: '12', u: '%', frac: 0.12 },
    { h: 'purple', k: 'GPU active', note: 'TEMP —', v: '31', u: '%', frac: 0.31 },
    { h: 'green', k: 'Memory', note: 'OF 32 GB', v: '7.9', u: 'GB', frac: 7.9 / 32 },
    { h: 'orange', k: 'Network', net: 1 },
  ];
  const dstat = r => `<div class="dstat h-${r.h}${r.net ? ' net' : ''}"><div class="dstat-top">${lbl(`<i class="sq"></i>${r.k}`)}${r.note ? lbl(r.note) : ''}</div>` +
    `<div class="dstat-v">${r.net
      ? `<span class="nv h-orange">${I('arrup', 20)}1.0<small>KB/s</small></span><span class="nv h-teal">${I('arrdn', 20)}1.0<small>MB/s</small></span>`
      : `${r.v}<small>${r.u}</small>`}</div>${r.net ? '' : meter(r.frac)}</div>`;
  const live = panel('Live from Studio Mac', `<div class="stats-d">${rows.map(dstat).join('')}</div>`, { right: pill('Updating every 1 s', 'ok') });
  const CORES = [31, 22, 18, 9, 6, 4, 12, 8, 3, 7];
  const cores = panel('CPU cores', `<div class="cores">${CORES.map((v, k) => `<div class="core"><b>${v}%</b>${vbar(v / 100)}<small>${k + 1}</small></div>`).join('')}</div>`,
    { right: `<span class="muted cap">10 cores · same scale as CPU</span>` });
  const ord = (n, hue, name, on, o = {}) => `<div class="ord${on ? '' : ' off'} h-${hue}"><span class="ord-n">${n || ''}</span><span class="grip">${I('grip', 16)}</span>` +
    `<i class="sq"></i><b>${name}</b>${o.na ? `<span class="na">Not available</span>` : sw(on)}</div>`;
  const shown = panel('Shown on the keyboard',
    `<div class="ord-list">${ord(1, 'blue', 'CPU', 1)}${ord(2, 'purple', 'GPU active', 1)}${ord(3, 'green', 'Memory', 1)}${ord(4, 'orange', 'Network', 1)}` +
    `<div class="ord-sep">${lbl('Not shown')}</div>${ord(0, 'red', 'CPU temperature', 0)}${ord(0, 'purple', 'GPU memory', 0)}` +
    `${ord(0, 'red', 'GPU temperature', 0, { na: 1 })}</div>` +
    `<div class="st-rate"><span class="t2">Update every</span>${seg(['1 s', '2 s', '5 s'], 0)}</div>` +
    `<div class="note st-note">${I('about', 16)}<span><b>GPU active</b> is the share of time the GPU was busy. It is not load and not memory use. ` +
    `This Mac reports no GPU temperature, so the note reads TEMP&nbsp;—.</span></div>`,
    { desc: 'The Stats screen has room for four. Drag to change the order.' });
  return win('stats', head('Stats', 'Live values from this computer, in the order the keyboard’s Stats screen shows them.'),
    `<div class="pg-st"><div class="col">${live}${cores}</div>${shown}</div>`);
}

/* Quick Actions. mode: 'edit' (inspector), 'log' (Activity panel), 'imported' (a button from an imported profile,
   not tested yet, while the keyboard receives the imported layout). */
function quickActions(mode = 'edit') {
  const withLog = mode === 'log', imported = mode === 'imported';
  const tabs = `<div class="toolbar"><div class="tabs"><span class="tab on">Main</span><span class="tab">Media</span><span class="tab">Dev tools</span>` +
    `<span class="tab add">${I('plus', 16)}</span><span class="tab opt">${I('cog', 16)}</span></div><span class="sp"></span><span class="t2">Grid</span>${select('4 × 4', { w: 96, mono: 1 })}</div>`;
  const grid = `<section class="panel qa-grid">${frame(kbp('deck', CUR, 408, { extra: 'sel1' }))}` +
    `<div class="frame-cap"><span>${imported ? 'Sending to the keyboard…' : 'Drag to rearrange. This is exactly what the keyboard shows.'}</span><span class="mono">4 × 4</span></div><div class="grow"></div>` +
    `<div class="lastrun"><i class="ok">${I('check', 16)}</i><b>Mute</b><span class="t2">ran at 10:39, finished in 12 ms</span>` +
    `<span class="r">${withLog ? `<span class="link cur">Activity</span>` : link('Activity')}</span></div></section>`;
  /* Before a query: the current icon, then six suggestions, then Show all (with a query: up to 15 results). */
  const picks = ['micoff', 'video', 'shot', 'lock', 'bulb', 'term', 'code'];
  const insp = `<section class="panel qa-side">` +
    `<div class="insp-h">${mt('red', 'micoff')}<div><b>Mute</b><small>Row 1, column 1 · Main</small></div>` +
    `${imported ? pill('Imported', 'warn', 'insp-pill') : ''}${btn('Test', 'sec', { icon: 'playo' })}</div>` +
    (imported ? `<p class="insp-imp">From an imported profile. Test it once before it runs from the keyboard.</p>` : '') +
    `<div class="fgroup"><span class="flabel">Label</span>${field('Mute')}</div>` +
    `<div class="fgroup"><span class="flabel">Icon</span>${field('Search 2,356 icons or drop an image', { ph: 1, icon: 'search' })}` +
    `<div class="ip">${picks.map((p, k) => mt('red', p, { cur: k === 0 })).join('')}<span class="link ip-all">Show all</span></div></div>` +
    `<div class="fgroup"><span class="flabel">Colour</span><div class="hp">${HUES.map(x => `<i class="h-${x}${x === 'red' ? ' cur' : ''}"></i>`).join('')}<span class="hp-name">Red</span></div></div>` +
    `<div class="fgroup"><span class="flabel">Kind</span>${seg(['Push', 'Toggle', 'Folder'], 0, 'wide')}</div>` +
    `<div class="fgroup"><span class="flabel">Action</span>${select('Press a hotkey')}` +
    `<div class="keys qa-keys">${kbd('⇧')}${kbd('⌘')}${kbd('M')}<span class="sp"></span>${btn('Record shortcut', 'quiet', { sm: 1 })}</div></div>` +
    `<div class="note fgroup">${I('shield', 16)}<span>Presses <b>⇧⌘M</b> on Studio Mac, as you. The keyboard stores only the label and icon; nothing about the action.</span></div>` +
    `<div class="insp-acts">${btn('Save', 'pri')}${btn('Duplicate')}<span class="sp"></span>${btn('Remove', 'danger', { cls: 'btn-quiet' })}</div></section>`;
  const LOG = [
    ['red', 'micoff', 'Mute', 'Hotkey ⇧⌘M', 'ok', 'Finished in 12 ms', '10:39'],
    ['orange', 'deploy', 'Deploy', 'Command ./deploy.sh staging', 'err', 'Failed: exit code 1', '10:31'],
    ['yellow', 'bulb', 'Lights', 'Command lightctl toggle desk', 'ok', 'Finished in 240 ms', '10:12'],
    ['blue', 'globe', 'Browser', 'Open https://news.example.org', 'ok', 'Finished in 80 ms', '09:58'],
    ['orange', 'mail', 'Mail', 'Open Mail', 'ok', 'Finished in 95 ms', '09:47'],
    ['neutral', 'term', 'Terminal', 'Open Terminal', 'err', 'Failed: no reply', '09:31'],
    ['teal', 'shot', 'Capture', 'Hotkey ⇧⌘5', 'off', 'Refused: computer locked', '09:02'],
    ['purple', 'volu', 'Vol +', 'Media key Volume up', 'ok', 'Finished in 4 ms', '08:47'],
    ['green', 'video', 'Camera', 'Hotkey ⌥⌘C', 'ok', 'Finished in 9 ms', '08:41'],
  ];
  const res = (k, t) => `<span class="res"><i class="${k}">${I(k === 'ok' ? 'check' : k === 'err' ? 'x' : 'refused', 14)}</i>${t}</span>`;
  const log = `<section class="panel flush qa-log qa-side"><div class="panel-h"><h2>Activity</h2><div class="panel-r">${btn('Clear log', 'quiet', { sm: 1 })}${ibtn('x', 'quiet', { sm: 1 })}</div></div>` +
    `<p class="panel-d qa-log-d">Every run on Studio Mac, newest first.</p>` +
    `<div class="qa-log-l">${LOG.map(r => `<div class="logrow">${mt(r[0], r[1], { s28: 1 })}<div class="li-t"><b>${r[2]}</b><small class="mono">${h(r[3])}</small></div>` +
    `<div class="logrow-e">${res(r[4], r[5])}<span class="li-time">${r[6]}</span></div></div>`).join('')}</div></section>`;
  return win('quick-actions', head('Quick Actions', 'Buttons on the keyboard screen. Each one runs an action on this computer.',
    scope('me', { fixed: 1 }) + btn('Add button', 'sec', { icon: 'plus' })),
  `<div class="pg-qa">${tabs}${grid}${withLog ? log : insp}</div>`);
}

function plugins(empty) {
  const P = [
    { h: 'blue', i: 'cloud', n: 'Weather', v: '1.2.0', id: 'com.example.weather', d: 'Current conditions and a three-day forecast as a keyboard page.',
      kb: ['Keyboard part running', 'ok'], pc: ['Computer part running', 'ok'], on: 1 },
    { h: 'orange', i: 'timer', n: 'Focus Timer', v: '0.3.1', id: 'dev.focustimer', d: 'A countdown on the keyboard with start and pause buttons.',
      kb: ['Keyboard part running', 'ok'], pc: ['Computer part stopped', 'warn'], on: 1, tip: 1 },
    { h: 'green', i: 'cal', n: 'Calendar', v: '2.0.0', id: 'org.example.calendar', d: 'Your next three events, read from this computer’s calendar.',
      kb: ['Keyboard part stopped', 'off'], pc: ['Computer part not installed', 'off'], on: 0, needs: 1 },
  ];
  const tip = `<span class="tip plug-tip">The service does not run computer parts yet. The keyboard part works on its own; its page shows no data from Studio Mac.</span>`;
  const row = p => `<div class="plug">${itile(p.h, p.i, 40)}<div class="plug-t"><div class="plug-n"><b>${p.n}</b><span class="mono t2">${p.v}</span>` +
    `<span class="mono muted cap">${p.id}</span></div>${p.needs ? `<span class="plug-hint">${I('about', 14)}Needs its computer part on ${X.me}</span>` : ''}<small>${p.d}</small>` +
    `<div class="plug-pills">${pill(p.kb[0], p.kb[1])}<span class="tipwrap">${pill(p.pc[0], p.pc[1])}${p.tip ? tip : ''}</span></div></div>` +
    `<div class="plug-e">${sw(p.on, p.needs)}${p.needs ? btn('Install computer part', 'sec', { sm: 1 }) : ''}${btn('Settings', 'sec', { sm: 1 })}` +
    `${btn('Uninstall', 'danger', { sm: 1, cls: 'btn-quiet' })}</div></div>`;
  const drop = `<div class="drop">${itile('purple', 'fplus', 40)}<div class="drop-t"><b>Drop a plugin folder here</b>` +
    `<small>The folder must contain a manifest.json. Installing a plugin you already have upgrades it.</small></div>` +
    `<span class="check-box"><i>${I('check', 12)}</i>Enable after install</span></div>`;
  const how = `<div class="how">` +
    `<div class="how-i">${itile('neutral', 'kbd')}<div><b>Keyboard part</b><small>Installed on the keyboard, so every computer shares it. It draws the plugin\u2019s page on the keyboard screen.</small></div></div>` +
    `<div class="how-i">${itile('neutral', 'monitor')}<div><b>Computer part</b><small>Optional, installed on each computer. It gets data there, such as your calendar, and sends it to the keyboard page.</small></div></div></div>`;
  const list = empty
    ? panel(null, `<div class="empty pl-empty"><div class="empty-hero hued h-purple">${I('plug', 28)}</div><h2>No plugins installed</h2>` +
      `<p>Plugins add pages to the keyboard, like a weather forecast or a timer. Some also run a part on this computer.</p></div>`, { cls: 'pl-emptyp' })
    : panel('Installed on this keyboard', P.map(row).join(''), { right: `<span class="muted cap">3 plugins · 2 enabled</span>`,
      desc: `Turning a plugin on, and its settings, apply to ${X.me} only.` });
  return win('plugins', head('Plugins', 'Pages from other people for the keyboard screen, with an optional part on this computer.',
    scope('me', { fixed: 1 }) + btn('Install from folder', 'pri', { icon: 'fplus' })), `<div class="col">${list}${drop}${how}</div>`);
}

function displaySleep(scoped) {
  const own = scoped
    ? `${pill('Overrides all computers', '', 'acc')}${btn('Use all computers', 'quiet', { sm: 1 })}`
    : `${pill(X.me + ' differs', '', 'up')}${link('Show')}`;
  /* Brightness, Sleep and Screen protection are one power policy with one scope (brightness is a policy key), so
     the three panel heads carry the same pill; the action (Show, Use all computers) sits once, on the first. */
  const same = scoped ? pill('Overrides all computers', '', 'acc') : pill(X.me + ' differs', '', 'up');
  const bright = panel('Brightness', slider(scoped ? 0.7 : 0.55, scoped ? '70%' : '55%'), { right: own });
  const sleep = panel('Sleep',
    set('Dim after', stepper('2 min'), { sub: 'No activity on the computer or the screen' }) +
    set('Turn off after', stepper('5 min'), { sub: 'Never shorter than the dim time' }) +
    set('Dim level', `<span class="ds-slider">${slider(0.15, '15%', 12)}</span>`) +
    set('When the computer locks', seg(['Turn off', 'Dim', 'Stay on'], 0)) +
    set('Wake on touch', sw(true), { sub: 'The first touch only wakes the screen' }) +
    set('Stay awake after a touch', stepper('30 s')) +
    set('Always-on clock', sw(false), { sub: 'A dim clock that moves, instead of turning off' }),
    { right: same });
  const hist = [['09:12', 'On', 'The screen was touched.'], ['08:55', 'Off', 'The computer is locked.'],
    ['08:51', 'Dimmed', 'The idle timer ran out.'], ['08:12', 'On', 'You are using the computer.']];
  const now = panel('Now',
    `<div class="dnow"><div class="now-state">${dot()}On</div><span class="mono muted cap">since 09:12 · 1 h 29 min</span></div>` +
    `<p class="t2 dnow-r">You are using the computer. No override is on.</p>` +
    `<div class="btnrow">${btn('Sleep now', 'sec', { icon: 'moon' })}${btn('Keep awake for 1 hour', 'sec', { icon: 'awake' })}</div>` +
    `<div class="sub-h">Why did it sleep?</div>` +
    hist.map(r => `<div class="hist"><span class="mono muted">${r[0]}</span><b>${r[1]}</b><span class="t2">${r[2]}</span></div>`).join(''));
  const prot = panel('Screen protection',
    set('Pixel shift', sw(true), { sub: 'Moves the picture a few pixels now and then' }) +
    set('Static content limit', stepper('10 min'), { sub: 'Then the ambient clock takes over' }) +
    set('Ghosting', btn('Clear ghosting', 'sec', { sm: 1, icon: 'ghosting' }), { sub: 'Clears faint leftover images in 2 seconds' }),
    { right: same });
  /* Without a computer: the keyboard's own timer (power.unlinked_off_s), outside the page's scope, so its head
     carries the plain status pill "This keyboard" instead of a scope note. After Sleep, before Screen protection. */
  const unlinked = panel('Without a computer',
    set('Turn off the screen after', stepper('30 min'), { sub: 'While no computer with the MASS80 service is connected. Touch still wakes it.' }),
    { right: pill('This keyboard'), cls: 'ds-unlinked' });
  const menu = scoped ? `<div class="menu ds-menu">` +
    `<div class="menu-i hover"><span class="blank"></span><div><b>All computers</b><small>The shared value, for every computer without its own</small></div></div>` +
    `<div class="menu-i">${I('check', 16)}<div><b>${X.me} only</b><small>Only while the keyboard is connected to ${X.me}</small></div></div></div>` : '';
  return win('display-sleep', head('Display & Sleep', 'Brightness, when the screen dims and sleeps, and how it avoids burn-in.', scope(scoped ? 'me' : 'all', { open: scoped })),
    `<div class="pg-2 pg-ds"><div class="col">${bright}${sleep}${unlinked}</div><div class="col">${now}${prot}</div></div>`, { float: menu });
}

function files(withDialog) {
  const F = [
    ['dir', 'originals', '—', '10 Nov 2026, 18:02'],
    ['fimg', 'dunes-at-dusk.png', '412 KB', '12 Nov 2026, 10:38'],
    ['fimg', 'harbour-night.png', '388 KB', '12 Nov 2026, 10:36'],
    ['fimg', 'lanterns.jpg', '1.2 MB', '12 Nov 2026, 09:58', 1],
    ['fimg', 'mountain-fog.png', '455 KB', '11 Nov 2026, 21:14'],
    ['fimg', 'paper-texture.png', '96 KB', '9 Nov 2026, 08:40'],
    ['file', 'readme.txt', '2 KB', '2 Nov 2026, 12:00'],
  ];
  const toolbar = `<div class="toolbar"><div class="crumbs">${I('sd', 16)}<span>SD card</span>${I('chevr', 14)}<b>pictures</b></div><span class="sp"></span>` +
    `${ibtn('refresh', 'sec')}${btn('New folder', 'sec', { icon: 'fplus' })}${btn('Upload files', 'pri', { icon: 'upload' })}</div>`;
  const rows = F.map(f => `<div class="tr${f[4] ? ' sel' : ''}"><span class="nm">${I(f[0], 16, f[0] === 'dir' ? 'dir' : '')}${f[1]}</span>` +
    `<span class="mono r">${f[2]}</span><span class="mono">${f[3]}</span>` +
    `<span class="acts">${f[4] ? btn('Download', 'sec', { sm: 1, icon: 'download' }) + btn('Delete', 'danger', { sm: 1, icon: 'trash' }) : ''}</span></div>`).join('');
  const table = `<section class="panel flush tbl fi-tbl"><div class="tr th"><span class="sorted">Name ↑</span><span class="r">Size</span><span>Modified</span><span></span></div>${rows}</section>`;
  const xfer = (dir, name, frac, meta, end, o = {}) => `<div class="xfer">${itile(o.done ? 'neutral' : 'teal', dir)}<div class="xfer-t"><b>${name}</b>` +
    `${o.done ? '' : meter(frac, { acc: 1, thin: 1, idle: o.queued })}<small>${meta}</small></div><div class="xfer-e">${end}</div></div>`;
  const xfers = panel('Transfers',
    xfer('upload', 'studio-desk.jpg', 0.62, 'Upload to /pictures · 1.5 of 2.4 MB · 1.1 MB/s', `<span class="xfer-pc">62%</span>${btn('Cancel', 'sec', { sm: 1 })}`) +
    xfer('upload', 'aurora.png', 0, 'Upload to /pictures · starts after studio-desk.jpg', `${pill('Queued')}${btn('Cancel', 'sec', { sm: 1 })}`, { queued: 1 }) +
    xfer('download', 'readme.txt', 1, 'Downloaded to ~/Downloads · 2 KB · 10:38', `<span class="res"><i class="ok">${I('check', 14)}</i>Done</span>`, { done: 1 }),
    { right: btn('Clear finished', 'quiet', { sm: 1 }), cls: 'fi-xfers' });
  const store = `<div class="fstore"><span class="mono cap">12.4 <span class="muted">of 29.7 GB used</span></span><div class="h-teal fstore-m">${meter(12.4 / 29.7)}</div></div>`;
  const dialog = withDialog ? `<div class="scrim"><div class="dialog"><h3>Delete “lanterns.jpg”?</h3>` +
    `<p>The file “lanterns.jpg” will be deleted from the keyboard’s SD card. This cannot be undone.</p>` +
    `<div class="dialog-acts">${btn('Cancel', 'sec')}${btn('Delete', 'danger', { cls: 'solid' })}</div></div></div>` : '';
  return win('files', head('Files', 'The keyboard’s SD card: pictures, icons and plugin files.', store),
    `<div class="pg-fi">${toolbar}${table}${xfers}</div>`, { overlay: dialog });
}

function computers() {
  const me = panel('This computer',
    `<span class="flabel">Name</span>${field(X.me, { end: I('pencil', 14) })}<p class="fhint">The keyboard shows this name in its header.</p>` +
    `<div class="co-rows">${set('Sync', pill('In sync', 'ok'), { cls: 'compact' })}${set('Last synced', 'Today, 10:12', { cls: 'compact', mono: 1 })}` +
    `${set('Profile ID', '3c9a 51f0 7b2e', { cls: 'compact', mono: 1 })}</div>` +
    `<div class="co-acts">${btn('Export profile', 'sec', { icon: 'upload' })}${btn('Import profile', 'sec', { icon: 'download' })}</div>`,
    { right: pill('Connected now', 'ok') });
  const kb = panel('On the keyboard',
    li(itile('neutral', 'monitor'), X.me, 'This computer · used now · 1.4 MB', pill('In use')) +
    li(itile('neutral', 'monitor'), X.other, 'Last used yesterday, 18:40 · 2.1 MB', btn('Forget', 'sec', { sm: 1 })),
    { desc: 'The keyboard keeps one profile per computer. A forgotten one comes back when that computer connects.' });
  /* Two scopes: the theme's (the wallpaper follows it) and the power policy's (brightness, sleep and screen
     protection, named after their page). Studio Mac uses its own Display & Sleep settings. */
  const ROWS = [['Theme', seg(['All computers', 'This computer'], 0)], ['Wallpaper', `<span class="always">Same as the theme</span>`],
    ['Display &amp; Sleep', seg(['All computers', 'This computer'], 1)]];
  const shared = panel('What is shared',
    `<div class="tbl co-tbl"><div class="tr th"><span>Setting</span><span>Applies to</span></div>` +
    ROWS.map(([s, c]) => `<div class="tr"><span class="t">${s}</span><span>${c}</span></div>`).join('') +
    [['Quick Actions', 'Always per computer'], ['Plugins', 'Turned on per computer']].map(([s, w]) => `<div class="tr"><span class="t">${s}</span><span class="always">${I('lock', 14)}${w}</span></div>`).join('') + `</div>` +
    `<p class="note co-note">${I('about', 16)}<span>Each computer makes these choices for itself. Choosing This computer starts from the shared value.</span></p>`,
    { desc: 'A shared setting has one value on every computer. Choose This computer to give Studio Mac its own.' });
  const toast = `<div class="toast"><i class="ok">${I('check', 16)}</i><span>Exported the Studio Mac profile to Downloads</span>${btn('Show in Finder', 'quiet', { sm: 1 })}</div>`;
  return win('computers', head('Computers', 'Each computer keeps its own Quick Actions and plugins. Choose what else they share.'),
    `<div class="pg-2"><div class="col">${me}${kb}</div><div class="col">${shared}</div></div>`, { toast });
}

/* Device. safe: the keyboard in safe mode. o.notes: the app was updated in place while its old service (0.4.0, a
   session job the app started) keeps running, and Start at login is turned off in System Settings.
   o.fw: the Keyboard panel head's firmware status (fwStatus: 'update' or 'recovery') with the firmware update sample
   (FW); o.nokb: the link is down (no keyboard: values "—", the Restart panel held, Port in use "—"); o.top: problem
   banners above the panels; o.overlay: a dialog over the window. */
function devicePage(safe, o = {}) {
  const off = safe || o.nokb;
  const restart = panel('Restart',
    set('Restart', btn('Restart', 'sec', { sm: 1, icon: 'restart', dis: off }), { sub: 'Dark for a few seconds. Settings are kept.', cls: off ? 'dis' : '' }) +
    set('Safe mode', btn('Restart in safe mode', 'sec', { sm: 1, dis: off }), { sub: 'Only the basics run. Or plug the keyboard in, then hold a finger on the screen.', cls: off ? 'dis' : '' }) +
    set('Flash mode', btn('Restart in flash mode', 'danger', { sm: 1, dis: off }), { sub: 'For writing firmware with a flashing tool.', cls: off ? 'dis' : '' }) +
    `<div class="set-warn">${I('warn', 16)}<span>In flash mode the keyboard does nothing else until you leave it on its screen, write new firmware or unplug it.</span></div>`,
    { right: safe ? `<span class="same">Not available in safe mode</span>` : o.nokb ? `<span class="same">Connect the keyboard to restart it</span>` : '' });
  const kv = (k, v, mono) => `<div><dt class="lbl">${k}</dt><dd${mono ? ' class="mono"' : ''}>${o.nokb ? '<span class="muted">—</span>' : v}</dd></div>`;
  /* Clock: status link.device.status.extra.clock (state synced, set_ms today; skew_ms 1840 over span_s 259200, so the
     drift sub-line shows). It takes the wide middle column beside Last start; Free memory moves to the third row.
     Not drawn when the firmware reports no clock (Free memory then closes the second row). */
  const kb = panel('Keyboard',
    `<dl class="kv">${kv('Firmware', o.fw ? 'm80fw ' + FW.cur : X.fw, 1)}${kv('Features', 'files, deck, profile, power, theme', 1)}` +
    `${kv('Name and ID', `${X.kb} · <span class="mono">${o.fw ? FW.id : X.id}</span>`)}` +
    `${kv('Protocol', 'v1 · frames up to 4096 B', 1)}${kv('Clock', 'Synced 10:12<small>Drifted 1.8 s in 3 days</small>')}${kv('Last start', 'Power on, 2 d 3 h ago')}` +
    `${kv('Free memory', 'heap 182 KB · PSRAM 6.1 MB', 1)}</dl>`,
    { right: o.fw ? fwStatus(o.fw) : `<span class="same">Updates from the app are not available yet.</span>`, cls: 'dv-kb' });
  const note = (glyph, text, end = '') => `<div class="set-note${glyph === 'warn' ? ' warn' : ''}">${I(glyph, 16)}<span>${text}</span>${end}</div>`;
  const svc = panel('Service',
    set('Start at login', sw(true), { sub: 'Start the MASS80 service when you log in' }) +
    (o.notes ? note('warn', 'Turned off in System Settings → General → Login Items.') : '') +
    set('Version', o.notes ? '0.4.0' : X.svc, { mono: 1 }) +
    (o.notes ? note('about', `This app carries <span class="mono">${X.svc}</span>. Restart the service to use it.`) : '') +
    set('Port in use', off ? '<span class="muted">—</span>' : X.port, { mono: 1 }) +
    set('Keyboard clock', `<span class="mono muted cap">set 10:12</span>${btn('Sync time now', 'sec', { sm: 1, dis: off })}`, { sub: 'Set when the keyboard connects and every hour' }) +
    `<div class="pacts">${btn('Restart', 'sec', { sm: 1, icon: 'restart' })}${btn('Stop', 'sec', { sm: 1 })}${btn('Open logs', 'sec', { sm: 1, icon: 'file' })}` +
    `<span class="sp"></span>${link('Copy details')}</div>`,
    { right: pill('Running', 'ok') });
  const restore = `<section class="panel linkrow">${itile('neutral', 'book')}<div class="li-t"><b>Restore the original firmware</b>` +
    `<small>Step by step: back up the keyboard, then write the stock image.</small></div>${I('ext', 16)}</section>`;
  const banner = safe ? `<div class="banner">${itile('neutral', 'warn', 40)}<div class="banner-t"><h2>The keyboard is in safe mode</h2>` +
    `<p>The last 3 starts did not finish, so it started with only the basics. Quick Actions, stats, files and plugins are paused, and this app cannot change anything until the keyboard starts normally.</p>` +
    `<div class="ways"><div class="way"><span class="way-n">1</span><div><b>Start normally</b><small>Tap Start normally on the keyboard screen. If the next two starts also fail, safe mode comes back.</small></div></div>` +
    `<div class="way"><span class="way-n">2</span><div><b>Write other firmware</b><small>Tap Flash mode on the keyboard, then use a flashing tool. See Restore the original firmware below.</small></div></div></div></div></div>` : '';
  return win('device', head('Device', 'Firmware, restarts and the MASS80 service on this computer.'),
    `${o.top ? pbans(o.top) : ''}<div class="pg-dv${safe ? ' safe' : ''}">${safe ? banner : kb}<div class="pg-2"><div class="col">${restart}</div><div class="col">${svc}</div></div>${restore}</div>`,
    { dev: safe ? 'safe' : o.nokb ? 'none' : 'ok', ver: o.notes ? '0.4.0' : '', overlay: o.overlay || '' });
}

/* ---------- Firmware update (fw-update contract; the design's FU-D1 to FU-D3) ---------- */

/* Sample: the keyboard MASS 80 · E5F6 on m80fw 0.2.0; the app carries m80fw 0.3.0, a 2.6 MB image. */
const FW = { id: 'E5F6', cur: '0.2.0', curBuild: 'e82efec3-hw', next: '0.3.0', nextBuild: '1a2b3c4d-hw' };
const mv = v => `<span class="mono">${v}</span>`; // a version or build: Geist Mono wherever it appears
const fwv = v => mv('m80fw ' + v);

/* Keyboard panel head, right side (FU-D1): the caption (type.desktop-caption; a 16 px glyph 8 before its words), at
   most one small button, then the small quiet More (chev; opens a Menu), 12 apart, centred on the title. */
function fwStatus(kind) {
  const more = `<span class="btn btn-quiet btn-sm">More${I('chev', 14)}</span>`;
  if (kind === 'recovery') {
    return `<span class="fwst"><span class="fwst-c rec">${I('alert', 16)}<span>The firmware needs to be written again</span></span>` +
      `${btn('Write it again', 'pri', { sm: 1 })}${more}</span>`;
  }
  return `<span class="fwst"><span class="fwst-c"><span>${fwv(FW.next)} is available</span></span>${btn('Update…', 'sec', { sm: 1, icon: 'download' })}${more}</span>`;
}

/* The fw.recovery problem (FU-D6). On Device itself its "Open Device" action is left out: it would open the page it is on. */
const fwRecoveryBanner = onDevice => pban('err', 'The keyboard’s firmware needs to be written again',
  'An update was interrupted while writing. The keyboard cannot start until the firmware is written again. Nothing else on it was changed.',
  onDevice ? '' : btn('Open Device', 'sec', { sm: 1 }));

/* The flow (FU-D2), dialog kind Flow: 520 wide, at least 264 high, anchored by its top edge (where a 348 high box would
   be centred), so the head and title never move between states; a box taller than 348 is centred. The slot around it
   is the 348 high place the box hangs from. o: glyph and sev (its colour: ok, err, warn, off; none = text-2), title,
   body, acts (left to right, the primary last), copy (Copy details at the left: the state's reason has a detail). */
function flow(o) {
  return `<div class="scrim"><div class="flow-slot"><div class="dialog flow" role="${o.alert ? 'alertdialog' : 'dialog'}" aria-modal="true">` +
    `<div class="flow-h"><i class="itile s40 h-neutral${o.sev ? ' sev-' + o.sev : ''}">${I(o.glyph, 20)}</i><h3><span>${o.title}</span></h3></div>` +
    (o.body ? `<div class="flow-b">${o.body}</div>` : '') +
    (o.acts ? `<div class="dialog-acts">${o.copy ? link('Copy details') + '<span class="sp"></span>' : ''}${o.acts}</div>` : '') +
    `</div></div></div>`;
}

/* Versions and builds are Geist Mono in body text, facts, notes and captions (mv, fwv); in a title or a button's
   label they keep that text's own face, so titles and buttons carry them as plain words. */

/* Review: the facts (the Details dialog's: label over a Geist Mono value, the build under it), then the notes, each
   shown only when it applies, in this order (FU-D2 "Review notes"). */
const fact = (label, value, build) => `<div>${lbl(label)}<span class="mono">${value}${build ? `<small>${build}</small>` : ''}</span></div>`;
const FW_NOTE = {
  time: ['clock', 'Takes about a minute. The keyboard does nothing else meanwhile, and its screen may go dark.'],
  catch: ['usb', 'You will unplug the keyboard and plug it back in once, when this asks.'],
  keep: ['plug', 'Keep the keyboard plugged in until this says Done.'],
  same: ['info', `The keyboard already runs ${mv(FW.next)}. This is another build of it.`],
  file: ['warn', 'This file did not come with the app.', 1],
  older: ['warn', `${fwv(FW.cur)} is older than the installed ${mv(FW.next)}. The keyboard’s settings may return to their defaults.`, 1],
  xfer: ['warn', 'A file transfer to the keyboard will stop.', 1],
};
const fwNotes = keys => `<div class="flow-notes">${keys.map(k => {
  const [glyph, text, caution] = FW_NOTE[k];
  return `<div class="flow-note${caution ? ' caution' : ''}">${I(glyph, 16)}<span>${text}</span></div>`;
}).join('')}</div>`;
/* older: an older file (m80fw.bin, m80fw 0.2.0 over the installed 0.3.0) by the catch; else the bundled 0.3.0 by command.
   The second fact is NEW for an update (or another build of the same version), TO INSTALL for an older version. */
function fwReview(older) {
  const [inst, nw] = older ? [[FW.next, FW.nextBuild], [FW.cur, FW.curBuild]] : [[FW.cur, FW.curBuild], [FW.next, FW.nextBuild]];
  const facts = `<div class="dkv flow-facts">${fact('Installed', 'm80fw ' + inst[0], inst[1])}${fact(older ? 'To install' : 'New', 'm80fw ' + nw[0], nw[1])}` +
    `${fact('Keyboard', `${X.kb} · ${FW.id}`)}</div>`;
  return flow({ glyph: 'download', title: older ? 'Install an older firmware?' : 'Update the keyboard’s firmware?',
    body: facts + (older ? `<div class="flow-file mono cap muted">m80fw.bin</div>` : '') + fwNotes(older ? ['catch', 'keep', 'file', 'older'] : ['time', 'keep']),
    acts: btn('Cancel') + btn(older ? 'Install the older version' : 'Update', 'pri') });
}

/* Progress (when the job reports it), pinned to the bottom of the box: the amount at the left, the percentage at the
   right, 8 under them the bar, which ends 24 above the box bottom (no buttons) or 24 above the buttons (Progress bar:
   the app's meter in the accent on the track, segmented in Graphite; role progressbar). */
const fwProgress = (frac, amount, pct) => `<div class="flow-prog"><div class="flow-prog-l"><span class="mono cap muted">${amount}</span>` +
  `<span class="xfer-pc">${pct}</span></div><div role="progressbar" aria-valuetext="${pct}">${meter(frac, { acc: 1 })}</div></div>`;

/* The catch's two pictures (FU-D3): the same drawings as design/assets/illustrations/usb-unplug.svg and
   usb-plug-in.svg, inline so desktop.css colours the three classes from tokens. 472 x 120 on a surface-2 panel. */
const ILL = {
  unplug: `<path class="ill-body ill-line" d="M-8 32H172A12 12 0 0 1 184 44V76A12 12 0 0 1 172 88H-8Z"/>` +
    `<rect class="ill-line" x="154" y="53" width="24" height="14" rx="7"/>` +
    `<path class="ill-line" d="M262 55H245A5 5 0 0 0 245 65H262"/>` +
    `<rect class="ill-line" x="262" y="45" width="56" height="30" rx="8"/>` +
    `<path class="ill-line" d="M318 60H480"/>` +
    `<path class="ill-accent" d="M196 60H228M221 53L228 60L221 67"/>`,
  'plug-in': `<path class="ill-body ill-line" d="M-8 32H172A12 12 0 0 1 184 44V76A12 12 0 0 1 172 88H-8Z"/>` +
    `<rect class="ill-line" x="154" y="53" width="24" height="14" rx="7"/>` +
    `<path class="ill-line" d="M226 55H209A5 5 0 0 0 209 65H226"/>` +
    `<rect class="ill-line" x="226" y="45" width="56" height="30" rx="8"/>` +
    `<path class="ill-line" d="M282 60H480"/>` +
    `<path class="ill-accent" d="M264 27H204M211 20L204 27L211 34"/>`,
};
const ill = k => `<div class="flow-pic"><svg width="472" height="120" viewBox="0 0 472 120" fill="none" stroke-width="2" ` +
  `stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ILL[k]}</svg></div>`;

/* The flow's states drawn in the reference (FU-D2 "States and final copy"). */
const FW_FLOW = {
  review: () => fwReview(false),
  'review-older': () => fwReview(true),
  writing: () => flow({ glyph: 'download', title: 'Writing the firmware…',
    body: `<p>Keep the keyboard plugged in and the computer awake. The update goes on if you close the app.</p>${fwProgress(0.43, '1.1 of 2.6 MB', '43%')}` }),
  unplug: () => flow({ glyph: 'usb', title: 'Unplug the keyboard',
    body: `${ill('unplug')}<p>Pull the USB cable out of the keyboard and leave it out until this changes.</p>`, acts: btn('Cancel') }),
  'plug-in': () => flow({ glyph: 'usb', title: 'Plug the keyboard in',
    body: `${ill('plug-in')}<p>Plug the cable back in now. The app takes over the moment the keyboard appears.</p>`, acts: btn('Cancel') }),
  'lost-race': () => flow({ glyph: 'usb', title: 'The keyboard started too quickly',
    body: `<p>Nothing was changed. Try again. A cable straight into the computer, without a hub or dock, helps.</p>`, acts: btn('Cancel') + btn('Try again', 'pri') }),
  interrupted: () => flow({ glyph: 'alert', sev: 'err', alert: 1, title: 'The firmware was not fully written',
    body: `<p>The keyboard cannot start until it is written again. Nothing else on it was changed, and writing it again always works.</p>`,
    copy: 1, acts: btn('Close') + btn('Write it again', 'pri') }),
  unconfirmed: () => flow({ glyph: 'warn', sev: 'warn', alert: 1, title: 'The new firmware restarted by itself',
    body: `<p>${fwv(FW.next)} did not finish starting. You can put back ${fwv(FW.cur)}.</p>`,
    acts: btn(`Keep ${FW.next}`) + btn(`Put back m80fw ${FW.cur}`, 'pri') }),
  done: () => flow({ glyph: 'check', sev: 'ok', title: `Updated to m80fw ${FW.next}`,
    body: `<p>The keyboard is running the new firmware.</p>`, acts: btn('Done', 'pri') }),
};
/* every flow state sits over Device as device-fw-update shows it, dimmed by the scrim */
const fwPage = state => devicePage(false, { fw: 'update', overlay: FW_FLOW[state]() });

/* No keyboard. two: two keyboards on USB, the port list open (devices.list ipc fixture): the chosen one (selected) is
   "In use" but its port is held by another program, so the link waits; the other offers "Use this one".
   busy: one keyboard whose port another program holds; the problem banners (an error and an info) sit above the
   empty state. */
function noKeyboard(two, busy) {
  const PORTS = [
    ['/dev/cu.usbmodem1101', 'ok', 'MASS80 keyboard', `ID <span class="mono">${X.id}</span>`, pill('In use')],
    ['/dev/cu.usbmodem2101', 'ok', 'MASS80 keyboard', 'ID <span class="mono">2C91</span>', btn('Use this one', 'sec', { sm: 1 })],
    ['/dev/cu.usbmodem3101', 'warn', 'Keyboard in safe mode or flash mode', 'USB JTAG/serial debug unit', ''],
    ['/dev/cu.Bluetooth-Incoming-Port', 'off', 'Other device', '', ''],
  ];
  const ports = two ? `<div class="ports">${PORTS.map(p => `<div class="port"><div class="port-t"><b>${p[0]}</b>` +
    `<small>${dot(p[1])}<span>${p[2]}${p[3] ? ` <span class="muted">· ${p[3]}</span>` : ''}</span></small></div>` +
    `${p[4] ? `<div class="port-e">${p[4]}</div>` : ''}</div>`).join('')}</div>` +
    `<p class="cap muted ports-cap">Looking for USB ID 303a:4001 named “MASS80 Screen (m80fw)”.</p>` : '';
  const empty = `<div class="pg-empty"><div class="empty"><div class="empty-hero">${I('usb', 28)}</div><h2>No keyboard found</h2>` +
    `<p>The MASS80 service is running but cannot see the keyboard. Check these, in order:</p>` +
    `<div class="steps nk-steps"><div class="step"><span class="way-n">1</span><span>Plug the keyboard in with a USB cable that carries data. Some cables only charge.</span></div>` +
    `<div class="step"><span class="way-n">2</span><span>Use a port on the computer itself, not a hub or a display.</span></div>` +
    `<div class="step"><span class="way-n">3</span><span>If the keyboard screen says Safe mode, open Device to see what to do.</span></div></div>` +
    `<div class="empty-acts">${btn('Check USB ports', 'sec', { icon: 'usb' })}</div>` +
    `<p class="mono cap">Looking for the keyboard on USB · next try in 4 s (attempt 3)</p>` +
    (two || busy ? `<p class="mono cap nk-err">Last try: could not open ${X.port}: resource busy</p>` : '') + ports + `</div></div>`;
  return win('overview', OV_HEAD(),
    busy ? `<div class="pg-col">${pbans([PROB.portBusy(), PROB.statsOff()])}${empty}</div>` : empty,
    { dev: 'none' });
}

/* ---------- Page list, render policy, entry points ---------- */

const PAGES = {
  'overview': { cap: 'Overview: is everything working, at a glance', fn: () => overview() },
  'overview-notices': { cap: 'Overview on the first run: the Start at login notice and two problems above the panels', fn: () => overview({ notices: 1 }) },
  'overview-incident': { cap: 'Overview: the service quit unexpectedly and was restarted; a problem and its end in Recent', fn: () => overview({ incident: 1 }) },
  'appearance': { cap: 'Appearance: themes and wallpaper, with a live Home preview', fn: () => appearance() },
  'appearance-home': { cap: 'Appearance scrolled to the Home screen and Media panels; the Preview stays in place', fn: () => appearance(), scroll: '.ap-home' },
  'appearance-sound': { cap: 'Appearance scrolled to the end: the last row of Home screen, then Media and Sound', fn: () => appearance(), scroll: '.ap-home .hs-add' },
  'appearance-add': { cap: 'Appearance: the Add image menu, a picture from this computer or a starter', fn: () => appearance({ add: 1 }) },
  'theme-editor': { cap: 'Theme editor: Simple mode, one validation problem, Save held back', fn: themeEditor },
  'stats': { cap: 'Stats: live values, per-core strip, what the keyboard shows', fn: statsPage },
  'quick-actions': { cap: 'Quick Actions editor: grid preview and button inspector', fn: () => quickActions('edit') },
  'quick-actions-log': { cap: 'Quick Actions with the Activity panel open', fn: () => quickActions('log') },
  'quick-actions-imported': { cap: 'Quick Actions: a button from an imported profile, not tested yet; the layout is on its way to the keyboard', fn: () => quickActions('imported') },
  'plugins': { cap: 'Plugins: three plugins in different states, tooltip on a stopped part', fn: () => plugins(false) },
  'plugins-empty': { cap: 'Plugins: none installed', fn: () => plugins(true) },
  'display-sleep': { cap: 'Display & Sleep: all computers, Studio Mac differs', fn: () => displaySleep(false) },
  'display-sleep-scope': { cap: 'Display & Sleep: scope menu open, Studio Mac only', fn: () => displaySleep(true) },
  'display-sleep-unlinked': { cap: 'Display & Sleep scrolled to the end: Without a computer, the keyboard’s own timer', fn: () => displaySleep(false), scroll: '.ds-unlinked' },
  'files': { cap: 'Files: SD card browser, a selected file, transfers', fn: () => files(false) },
  'files-delete': { cap: 'Files: delete confirmation', fn: () => files(true) },
  'computers': { cap: 'Computers: this computer, profiles on the keyboard, what is shared; a toast', fn: computers },
  'device': { cap: 'Device: firmware, restarts, the service', fn: () => devicePage(false) },
  'device-service-notes': { cap: 'Device: an older service still running after an update, and Start at login turned off in System Settings', fn: () => devicePage(false, { notes: 1 }) },
  'device-fw-update': { cap: 'Device: the Keyboard panel head offers m80fw 0.3.0, with Update… and More', fn: () => devicePage(false, { fw: 'update' }) },
  'device-fw-recovery': { cap: 'Device: an update was interrupted while writing; the fw.recovery problem, and Write it again in the Keyboard panel head', fn: () => devicePage(false, { fw: 'recovery', nokb: 1, top: [fwRecoveryBanner(true)] }) },
  'fw-review': { cap: 'Firmware update, the review: the bundled m80fw 0.3.0 over m80fw 0.2.0, by command', fn: () => fwPage('review') },
  'fw-review-older': { cap: 'Firmware update, the review of an older file: the catch, the file and the older version noted; Install the older version', fn: () => fwPage('review-older') },
  'fw-writing': { cap: 'Firmware update: writing, 43%, 1.1 of 2.6 MB; nothing closes the dialog', fn: () => fwPage('writing') },
  'fw-unplug': { cap: 'Firmware update, the catch: unplug the keyboard', fn: () => fwPage('unplug') },
  'fw-plug-in': { cap: 'Firmware update, the catch: plug the keyboard in', fn: () => fwPage('plug-in') },
  'fw-lost-race': { cap: 'Firmware update, the catch: the keyboard started too quickly; Try again', fn: () => fwPage('lost-race') },
  'fw-interrupted': { cap: 'Firmware update: the firmware was not fully written; Write it again', fn: () => fwPage('interrupted') },
  'fw-unconfirmed': { cap: 'Firmware update: the new firmware restarted by itself; Keep 0.3.0 or Put back m80fw 0.2.0', fn: () => fwPage('unconfirmed') },
  'fw-done': { cap: 'Firmware update: updated to m80fw 0.3.0', fn: () => fwPage('done') },
  'state-service-starting': { cap: 'Service starting: the app starts the MASS80 service', fn: () => SVC_STATES.starting() },
  'state-service-stopped': { cap: 'Service stopped: you stopped the MASS80 service', fn: () => SVC_STATES.stopped() },
  'state-service-failed': { cap: 'Service did not start: a mistake in its configuration file', fn: () => SVC_STATES.failed() },
  'state-service-details': { cap: 'Service did not start: the details dialog, What happened', fn: () => SVC_STATES.failed({ dialog: 1 }) },
  'state-service-crashed': { cap: 'Service quit unexpectedly: it stopped 3 times within a minute and the app stopped restarting it', fn: () => SVC_STATES.crashed() },
  'state-service-wrong-version': { cap: 'Service needs a restart: the running service is a version this app cannot use', fn: () => SVC_STATES.wrong() },
  'state-no-keyboard': { cap: 'State: service running, no keyboard found', fn: () => noKeyboard(false) },
  'state-port-busy': { cap: 'State: no keyboard, its port held by another program; problem banners above the empty state', fn: () => noKeyboard(false, true) },
  'state-two-keyboards': { cap: 'State: no keyboard linked, two keyboards on USB; choose the one to use', fn: () => noKeyboard(true), scroll: '.empty h2' },
  'state-safe-mode': { cap: 'State: the keyboard is in safe mode', fn: () => devicePage(true) },
};

/* render.py: every page in graphite; these pages also in the extra themes. */
const RENDER_POLICY = { allPagesTheme: 'graphite', extraThemes: ['slate', 'paper'], extraPages: ['overview', 'appearance', 'appearance-home', 'appearance-sound', 'quick-actions'] };

/* A page that shows the body scrolled (PAGES scroll: a selector): the body's scroll position puts that element's top
   at the body's top edge, once the fonts have loaded (text decides the heights above it). */
function scrollBody(sel) {
  const b = document.querySelector('.body'), t = document.querySelector(sel);
  if (b && t) b.scrollTop += t.getBoundingClientRect().top - b.getBoundingClientRect().top;
}

function render(page, theme, board) {
  const p = PAGES[page];
  if (!p) throw new Error('unknown page ' + page);
  CUR = theme;
  const t = THEMES[theme];
  const root = document.documentElement;
  root.setAttribute('data-theme', theme);
  root.setAttribute('data-tile', t.tile);
  root.setAttribute('data-radius', t.radius);
  root.setAttribute('data-bar', t.bar);
  root.setAttribute('data-typeface', t.typeface);
  const html = p.fn();
  if (board) {
    root.classList.add('board-page');
    document.body.className = 'board-page';
    document.body.innerHTML = `<figure class="dboard">${html}<figcaption><b>${page}</b> · ${h(p.cap)} · ${t.name}</figcaption></figure>`;
  } else {
    document.body.innerHTML = html;
  }
  mountPreviews();
  if (p.scroll) { scrollBody(p.scroll); document.fonts.ready.then(() => scrollBody(p.scroll)); }
  /* a log box opens at its end: the newest line at the bottom */
  const logEnd = () => { for (const el of document.querySelectorAll('.logbox')) el.scrollTop = el.scrollHeight; };
  logEnd(); document.fonts.ready.then(logEnd);
}

const manifest = () => ({ themes: THEME_ORDER, pages: Object.keys(PAGES), captions: Object.fromEntries(Object.entries(PAGES).map(([k, v]) => [k, v.cap])), render: RENDER_POLICY });

window.DESKTOP = { PAGES, render, manifest };
})();
