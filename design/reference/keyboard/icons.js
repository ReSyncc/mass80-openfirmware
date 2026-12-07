/* SUPERSEDED: index.html loads design/assets/icons/lucide-icons.js instead; this file is unused (kept for the lead to remove). */
/*
 * PLACEHOLDER GLYPHS. Not the icon set.
 *
 * Hand-drawn placeholders in the Lucide style (24 px grid, 2 px stroke, round caps and joins), copied from the
 * approved explorations (design/explorations/directions.html) plus three drawn here (x, cog, alert). They stand
 * in for the real Lucide set until it is vendored under design/assets/icons/ (PLAN Task 7). Do not copy these
 * shapes into firmware or the app: take the real Lucide glyph with the same meaning.
 *
 * Paths with class "f" are the parts a filled variant fills (kb.css fills them only on the media transport
 * buttons); everywhere else every glyph is drawn as a stroke in currentColor.
 */
'use strict';

const ICONS = {
  home: '<path class="f" d="M4 11.2 12 4l8 7.2V19a1 1 0 0 1-1 1h-4.2v-5.5H9.2V20H5a1 1 0 0 1-1-1z"/>',
  chart: '<path d="M3 12h3.6l2.7-7 4.4 14 2.7-7H21"/>',
  grid: '<rect x="4" y="4" width="6.5" height="6.5" rx="1.8"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.8"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.8"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.8"/>',
  plug: '<path d="M9 3v5M15 3v5M12 16.5V21"/><path class="f" d="M6.5 8h11v3a5.5 5.5 0 0 1-11 0z"/>',
  cog: '<circle cx="12" cy="12" r="6.6"/><circle cx="12" cy="12" r="2.6"/><path d="M12 2.6v2.8M12 18.6v2.8M2.6 12h2.8M18.6 12h2.8M5.4 5.4l2 2M16.6 16.6l2 2M5.4 18.6l2-2M16.6 7.4l2-2"/>',
  image: '<rect x="3" y="5" width="18" height="14" rx="2.6"/><circle cx="15.5" cy="9.5" r="1.6"/><path d="m3.5 16.5 5-5 4 4 2.5-2.5 5.5 5"/>',
  moon: '<path class="f" d="M20 14.2A8 8 0 1 1 9.8 4 6.4 6.4 0 0 0 20 14.2z"/>',
  folder: '<path class="f" d="M3 7.5A2.5 2.5 0 0 1 5.5 5h3.6l2 2h7.4A2.5 2.5 0 0 1 21 9.5v7a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 16.5z"/>',
  monitor: '<rect x="3" y="4.5" width="18" height="12" rx="2.3"/><path d="M8.5 20h7M12 16.5V20"/>',
  chip: '<rect x="6.5" y="6.5" width="11" height="11" rx="2.3"/><path d="M10 3.5v3M14 3.5v3M10 17.5v3M14 17.5v3M3.5 10h3M3.5 14h3M17.5 10h3M17.5 14h3"/>',
  micoff: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M6 11.5a6 6 0 0 0 12 0" fill="none"/><path d="M12 17.5V21M4 4l16 16"/>',
  video: '<rect x="3" y="6.5" width="12" height="11" rx="2.6"/><path class="f" d="m15 10.5 6-3v9l-6-3z"/>',
  shot: '<path d="M4 9V6.5A2.5 2.5 0 0 1 6.5 4H9M15 4h2.5A2.5 2.5 0 0 1 20 6.5V9M20 15v2.5a2.5 2.5 0 0 1-2.5 2.5H15M9 20H6.5A2.5 2.5 0 0 1 4 17.5V15"/><circle cx="12" cy="12" r="2.7"/>',
  lock: '<rect x="5" y="10.5" width="14" height="9.5" rx="2.5"/><path d="M8.2 10.5V8a3.8 3.8 0 0 1 7.6 0v2.5"/>',
  play: '<path class="f" d="M8 5.2v13.6a.6.6 0 0 0 .9.5l10.4-6.8a.6.6 0 0 0 0-1L8.9 4.7a.6.6 0 0 0-.9.5z"/>',
  next: '<path class="f" d="M5.5 5.6v12.8a.6.6 0 0 0 1 .5l8.6-6.4a.6.6 0 0 0 0-1L6.5 5.1a.6.6 0 0 0-1 .5z"/><path d="M18.5 5v14"/>',
  prev: '<path class="f" d="M18.5 5.6v12.8a.6.6 0 0 1-1 .5l-8.6-6.4a.6.6 0 0 1 0-1l8.6-6.4a.6.6 0 0 1 1 .5z"/><path d="M5.5 5v14"/>',
  pause: '<rect class="f" x="6.5" y="5" width="4" height="14" rx="1.2"/><rect class="f" x="13.5" y="5" width="4" height="14" rx="1.2"/>',
  vold: '<path class="f" d="M4 10v4h3l5 4V6l-5 4z"/><path d="M16 9.5a3.6 3.6 0 0 1 0 5"/>',
  volu: '<path class="f" d="M4 10v4h3l5 4V6l-5 4z"/><path d="M16 9.5a3.6 3.6 0 0 1 0 5M18.6 7a7.2 7.2 0 0 1 0 10"/>',
  term: '<rect x="3" y="4.5" width="18" height="15" rx="2.7"/><path d="m7 10 3 2.4L7 14.8M12.5 15H16"/>',
  globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c3 3.2 3 14.8 0 18M12 3c-3 3.2-3 14.8 0 18"/>',
  code: '<path d="m9 7.5-4.5 4.5L9 16.5M15 7.5l4.5 4.5-4.5 4.5"/>',
  mail: '<rect x="3" y="5.5" width="18" height="13" rx="2.7"/><path d="m3.8 7.6 8.2 6 8.2-6"/>',
  bulb: '<path d="M9.2 18h5.6M10.2 21h3.6"/><path class="f" d="M12 3a6 6 0 0 0-3.9 10.6c.7.6 1.1 1.5 1.1 2.4h5.6c0-.9.4-1.8 1.1-2.4A6 6 0 0 0 12 3z"/>',
  up: '<path d="M12 16V5M7.5 9.5 12 5l4.5 4.5M5 19.5h14"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  x: '<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>',
  alert: '<circle cx="12" cy="12" r="9"/><path d="M12 7.5v5.5M12 16.5h.01"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2.5V5M12 19v2.5M2.5 12H5M19 12h2.5M5.3 5.3l1.8 1.8M16.9 16.9l1.8 1.8M5.3 18.7l1.8-1.8M16.9 7.1l1.8-1.8"/>',
  eye: '<path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z"/><circle cx="12" cy="12" r="3"/>',
  refresh: '<path d="M4 12a8 8 0 0 1 13.7-5.6L20 8.5M20 4v4.5h-4.5M20 12a8 8 0 0 1-13.7 5.6L4 15.5M4 20v-4.5h4.5"/>',
  power: '<path d="M12 3v8M6.3 6.8a8 8 0 1 0 11.4 0"/>',
  back: '<path d="M19 12H5M11 6l-6 6 6 6"/>',
  note: '<path d="M9 18V5.5l10-2V16"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="16.5" cy="16" r="2.5"/>',
  chevr: '<path d="m9.5 6 6 6-6 6"/>',
  arrup: '<path d="M12 19V5M6.5 10.5 12 5l5.5 5.5"/>',
  arrdn: '<path d="M12 5v14M6.5 13.5 12 19l5.5-5.5"/>',
};

/* ic(name, size): an inline SVG glyph at `size` px, stroked in currentColor. Keyboard glyph sizes: chrome icons
   20 and 28; Quick Actions glyphs 0.34 x the cell side rounded to even (24, 36, 48 for 6, 4, 3 per side). */
function ic(name, size) {
  const body = ICONS[name];
  if (!body) throw new Error('no placeholder glyph named ' + name);
  return `<svg class="ic" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" ` +
    `stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
}
