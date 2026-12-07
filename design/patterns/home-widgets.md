# Home and widgets

Home is a **lock screen**: a clock over a wallpaper, with optional widgets. Home is complete with no widget at
all. It is the first page of the pager. Screen spec: `screens/keyboard/home.md`.

## Idle layout (no widget)

* The computer chip is centred at the top, y 16 to 40.
* The clock is centred in a 448 px box (x 16 to 464), set in `type.clock-l` (136 px) with proportional figures,
  y 140 to 276.
* The date sits under the clock, y 288 to 308, in uppercase mono ("THURSDAY 12 NOVEMBER").
* The page indicator is at y 460 to 464 when visible.
* The background is the user's wallpaper. Text uses the on-image set: `image.text` (clock), `image.text-2` (date,
  chip).

## Widget layout (one or more widgets)

* The clock moves to the top and shrinks to `type.clock-s` (78 px), in the same 448 px box, y 16 to 94.
* The date and the computer chip sit together on **one line** under the clock, y 100 to 120.
* The area from **y = 132 down** belongs to widgets: 448 px wide (x = 16 to 464), stacked, **12 px** apart.
* Order: media first, then strips in the order the computer sends them.

| Widget size | Height px | Width px | Padding |
|---|---|---|---|
| Large (media) | 220; 188 transport only | 448 | 16 |
| Strip | 84, whatever the content | 448 | 12 top and bottom, 16 left and right |

Stacking: media plus one strip fit (132 to 352, 364 to 448). Three strips fit (to y 408). Two large do not fit; a
widget that would end below y 464 is not shown. The computer chooses what to send.

Further widgets (timer, next event, a row of quick actions) use these two sizes. Which exist is a product
decision outside this design.

## Sound controls (entry point and panel)

Home's top right corner holds the sound entry point in both layouts: a 28 px speaker glyph (muted: the crossed
speaker) with a 20 px microphone glyph beside it while an app uses the microphone; touch target x 392 to 464,
y 10 to 66. Nothing else is placed there. Spec: `components/keyboard/sound-entry.md`.

A tap opens the **sound panel** (`components/keyboard/sound-panel.md`). It is not a widget the computer sends and it
does not stack with widgets:

* While it is open Home uses the widget layout (an idle Home switches to it), the panel takes the widget area from
  y 132, and media and strips are hidden. The background stays: artwork stays artwork, a wallpaper stays.
* It looks like a widget panel (`image.panel` with `image.line` on an image, `color.surface` with `color.line`
  without) and keeps the widget rules: it never fades, and inner changes repaint only their own boxes.
* Opening and closing are each one full repaint. Closing (a tap on the entry point or outside the panel,
  `motion.sound-close` without a touch, the display dimming) restores the widgets exactly as they were.

**Rows from other features.** The panel is a column of rows: the output block first (it counts as one row), the
microphone row second, then rows other features add. Every added row is 72 px high with a hairline at its top, a
40 px icon tile at the left, and one of two bodies: a title with a status line and at most one pill button, or a
title with a value and a slider (`slider.md`). At most three rows in all, so the panel ends by y 404, above the
toast. One action per row; a row never scrolls or opens a sub-page.

## Stats strip (strip widget)

Three small values in one strip, chosen by the computer from six: CPU, GPU, MEM, TEMP, GPU MEM and GPU TEMP (the
reference shows CPU, MEM and TEMP). Each is an 8 px hue square, an uppercase mono label (`type.mono-s`) and a value
in `type.num-m`, with the Stats page's hues. On an image the squares use the fixed on-image hues (`image.hue-blue`,
`image.hue-purple`, `image.hue-green`, `image.hue-red`). Network rates are not offered in a strip: `type.num-m` has
no letters for their units. Spec: `components/keyboard/stats-strip.md`.

## Media widget (large)

Spec: `components/keyboard/media-widget.md`. In short:

1. **Cover art**, 84 px square (an 84 x 84 RGB565 image from the computer; the keyboard rounds its corners with
   `radius.control`), at the left. Title (`type.text-m`), artist (`type.text-s`) and source (uppercase
   `type.mono-s`, for example "MUSIC") to its right.
2. **Progress row**: elapsed time, the progress bar in the theme's bar style, total time. Times in `type.mono-s`.
   Bar lit in `color.accent`; track `image.track` on an image, `color.track` without.
3. **Transport row**: previous (84 x 56), play or pause (120 x 56), next (84 x 56), 12 px apart, centred. Previous
   and next: `image.control` with `image.text` glyphs (no image: `color.surface-2` with a `color.line` rim and
   `color.text` glyphs). Play or pause: `color.accent` with a `color.on-accent` glyph. A button whose command the
   player does not honour now (not in the media state's `can`) stays in place, disabled: glyph `image.track` (no
   image: `color.off`); play or pause also loses the accent and takes the fill of the other two. No pressed look; a
   tap does nothing. With all three disabled the widget still shows.

In the full form the Home background is the artwork: a 480 x 480 RGB565 image the computer has already blurred and
darkened. The keyboard draws no blur.

### Forms

The computer chooses one of four forms and sends it; the keyboard never decides.

| Form | What is shown | Reference |
|---|---|---|
| Full | Cover, title, artist, source, progress row, transport. Background: the blurred artwork | `home-media`, `home-two`, `home-media-limited` (previous and next disabled) |
| No artwork | A normal form, not an error: media playing in a browser never provides cover art. Identical to full, except the cover is the placeholder tile with the music-note glyph (`image.hue-pink` on an image, `color.hue-pink` on a plain background) and Home's background stays the wallpaper, or `color.bg` when none is set | `home-media-noart`, `home-noart` |
| Transport only | Previous, play or pause, next, and at most the playing app's name as one `type.text-m` line beside the placeholder tile. No artist, source or progress row. The shorter panel, y 132 to 320, transport row y 248 to 304 | `home-transport` |
| Absent | No widget. Home is the idle lock screen. Some players never report anything, so "nothing playing" must look intentional: no placeholder, no empty panel | `home-idle` |

Whether the full form is possible on a given computer and system is the computer's business; on some systems the
widget may only ever be transport only or absent.

**Timing.** Artwork can arrive 1 to 2 s after a track starts, so the computer holds a new track for about 500 ms and
then sends it once, with or without artwork. A track change is therefore one repaint, background and widget
together; the design never shows artwork popping in late. If artwork arrives after the track was sent without it,
the computer may send one more full update, still a single repaint. Between updates the keyboard advances the
elapsed time itself once a second and repaints only the elapsed box and the progress bar; play or pause repaints
only its own button.

When the player stops, the widget leaves; with no other widget Home returns to the idle layout. Either is one full
repaint.

## Image backgrounds

* Only Home shows an image. Two kinds: **wallpaper** (the user's picture, cropped to 480 x 480 and darkened by
  the computer) and **artwork** (cover art, blurred and darkened by the computer).
* The keyboard never blurs, scales or darkens. It receives a finished 480 x 480 RGB565 image, dithered, dark
  enough that `image.text` passes the 7:1 rule against it. The computer checks the processed image.
* On an image, text and controls use the **on-image set**, not theme neutrals or theme hues: `image.text`,
  `image.text-2`, `image.muted`, `image.panel`, `image.control`, `image.line`, `image.track` and the fixed hues
  `image.hue-red` to `image.hue-pink`. The theme supplies only the accent and the bar style.
* Changing the background repaints the whole screen once, on track change or wallpaper rotation. Never
  continuously.
* No image (no wallpaper, no artwork, no computer): Home uses `color.bg` and normal theme tokens; panels use
  `color.surface` with a `color.line` hairline.

## Panel rules

* A panel on an image is one **flat dark fill** (`image.panel`, its fixed opacity) with a 1 px light rim
  (`image.line`). Over a blurred image it reads as glass and needs no blur. Corners `radius.frame`.
* A panel is drawn **when the widget appears**. It **never animates its opacity**.
* A panel is **not redrawn each second**. After it appears, inner updates (elapsed time, progress, a stats
  value, the play or pause glyph) repaint **only their own boxes**.
* Where the layout is known in advance, the computer may paint the panels into the background image instead.
  The look is the same; the keyboard then draws only the content.
* Clock: repaints its whole box once a minute. It uses proportional figures, so its ink shifts a few px inside the
  fixed 448 px box (x 16 to 464) as the time changes.

## Repaint budget

| Update | Region | About px | Rate |
|---|---|---|---|
| Elapsed time (advanced by the keyboard) | one time box | 800 | 1 per second while playing |
| Progress bar | changed segment | 104 | when the lit count changes, about every 10 s |
| Play or pause | one button | 6,720 | on a state change |
| Stats values | three value boxes | 3 x 2,304 | up to 1 per second |
| Clock | the whole clock box | 34,944 (448 x 78) or 60,928 (448 x 136) | 1 per minute |
| Track change, background changes | full screen, background and widget in one repaint | 230,400 | once per track |
| Track change, background stays (no artwork to no artwork) | head and progress row | 49,920 | once per track |
| Late artwork | full screen | 230,400 | at most once per track |
| Wallpaper rotation | full screen | 230,400 | per rotation interval |

## Do and don't

* Do keep Home usable with no computer: clock and date still show.
* Don't place a widget above y = 132 or let it cross the 16 px margin.
* Don't draw the clock in a theme colour over an image.

## Open points

* Which widgets exist beyond media and the stats strip is a product decision (SPEC section 14).
* Pressed controls on an image borrow `image.track` as their fill; a dedicated on-image pressed token may be
  wanted.
