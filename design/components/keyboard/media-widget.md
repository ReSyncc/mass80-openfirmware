# Media widget

## Purpose

What is playing on the computer, with previous, play or pause and next. A large Home widget in one of four forms:
full, no artwork, transport only, or absent. The computer chooses the form and sends it; the keyboard never decides.

## Anatomy

Relative to the panel (screen x 16, y 132; `widget-panel.md`). tw = width of the total time text in
`type.mono-s`; elapsed uses the same pattern (M:SS, MM:SS or H:MM:SS), so both boxes are tw wide for the whole
track.

| Part | Position and size | Colour, no image | Colour on an image | Type |
|---|---|---|---|---|
| Panel | 0, 0, 448, 220 (transport only: 188) | `color.surface`, rim `color.line` | `image.panel`, rim `image.line` | |
| Cover | 16, 16, 84, 84; corners `radius.control` | the 84 x 84 cover image, corners rounded on the keyboard | same | |
| Placeholder tile | 16, 16, 84, 84; corners `radius.control` | `color.surface-2`, 1 px rim `color.line` | `image.control`, no rim | |
| Placeholder glyph | `note` (music note), 28 px, centred on the tile | `color.hue-pink` | `image.hue-pink` | |
| Title | 116, 22, 316, 24 | `color.text` | `image.text` | `type.text-m` |
| Artist | 116, 46, 316, 20 | `color.text-2` | `image.text-2` | `type.text-s` |
| Source | 116, 74, 316, 20 | `color.muted` | `image.muted` | `type.mono-s`, uppercase, tracking 1 |
| App name (transport only) | 116, 30, 316, 24 (centred on the 84 px head) | `color.text` | `image.text` | `type.text-m` |
| Elapsed | 16, 116, tw, 20 | `color.text-2` | `image.text-2` | `type.mono-s`, tracking 1 |
| Progress bar | 16 + tw + 12, 122, 416 - 2 x tw - 24, 8; 24 segments | lit `color.accent`, track `color.track` | lit `color.accent`, track `image.track` | |
| Total | 432 - tw, 116, tw, 20, right-aligned | as elapsed | as elapsed | as elapsed |
| Previous | 52, 148, 84, 56 (transport only: 52, 116); corners `radius.tile` | `color.surface-2`, rim `color.line`; `prev` glyph `color.text` | `image.control`, no rim; glyph `image.text` | |
| Play or pause | 148, 148, 120, 56 (transport only: 148, 116) | `color.accent`, no rim; glyph `color.on-accent` | same | |
| Next | 280, 148, 84, 56 (transport only: 280, 116) | as previous; `next` glyph | as previous | |
| Disabled button (previous, play or pause, next) | same size and place | `color.surface-2`, rim `color.line`; glyph `color.off` | `image.control`, no rim; glyph `image.track` | |

Transport glyphs are 28 px, filled. Title, artist, source and app name are one line each, cut with "..." at 316 px.

**Disabled buttons.** The media state's `can` lists the commands the player honours now (`docs/contracts/media/`,
decision M13): any of previous, play or pause and next. Absent means all three are enabled; an empty list means none.
A button whose command is not listed is disabled, in every form that has buttons, the transport-only one included:
previous and next keep their fill and rim and only the glyph changes; play or pause loses the accent fill and takes
the same look (`color.surface-2` with a `color.line` rim, on an image `image.control` with no rim). The glyph is
`color.off` on a plain background and `image.track` on an image. A disabled play or pause still shows the glyph for
the action it would take: `play` while paused, `pause` while playing. With all three disabled the widget still
shows; nothing in its button row is a target.

**Images from the computer.** The cover is an 84 x 84 RGB565 image; the keyboard rounds its corners with
`radius.control`. The Home background for the full form is a 480 x 480 RGB565 image, already blurred and darkened
(`image-background.md`). The keyboard draws no blur.

## Tokens used

`color.surface`, `color.surface-2`, `color.line`, `color.raise`, `color.text`, `color.text-2`, `color.muted`,
`color.off`, `color.track`, `color.accent`, `color.on-accent`, `color.hue-pink`, `image.panel`, `image.line`, `image.control`,
`image.track`, `image.text`, `image.text-2`, `image.muted`, `image.hue-pink`, `type.text-m`, `type.text-s`,
`type.mono-s`, `radius.frame`, `radius.control`, `radius.tile`, `space.2`, `space.3`, `space.4`.

## States

| State | What changes | Tokens |
|---|---|---|
| Full | title, artist, source, cover, progress row, transport; panel 220 high (screen y 132 to 352). Home's background is the blurred artwork | on-image set |
| No artwork | a normal form, not an error (media in a browser never provides cover art): exactly as full, except the placeholder tile replaces the cover and Home's background stays the wallpaper, or the theme background when none is set | on-image set over a wallpaper; theme tokens on `color.bg` |
| Transport only | placeholder tile, at most the playing app's name in one line beside it, transport; no artist, source or progress row; panel 188 high (screen y 132 to 320), transport row at screen y 248 to 304. Background as for no artwork | as above |
| Transport only, no app name | placeholder tile and transport; the head has no text | as above |
| Absent | no widget, no placeholder, no empty panel; Home is the idle lock screen (or shows only its strips) | |
| Playing or paused | centre glyph `pause` while playing, `play` while paused or unknown | |
| Button pressed, no image | fill raise, no rim, glyph text, while held | `color.raise`, `color.text` |
| Button pressed, on an image | fill on-image track, glyph on-image text, while held (also for play or pause) | `image.track`, `image.text` |
| Disabled, no image (previous, play or pause, next) | not in `can`: fill surface-2 with a line rim (play or pause loses the accent), glyph in off; no pressed look; a tap does nothing, no toast | `color.surface-2`, `color.line`, `color.off` |
| Disabled, on an image (previous, play or pause, next) | not in `can`: fill on-image control, no rim (play or pause loses the accent), glyph in on-image track (`image.muted` is too close to `image.text` to read as disabled); no pressed look; a tap does nothing, no toast | `image.control`, `image.track` |
| All three disabled (`can` empty) | the widget shows as usual (head and progress row); no button is a target | as above |
| Link lost (15 s) | the widget leaves with the other widgets | |
| Dimmed | no change | |

Whether the full form is possible on a given computer and system is the computer's business. On some systems the
widget may only ever be transport only or absent; Home must look complete in either case.

## Behaviour

* Targets: the three buttons only (84 x 56 and 120 x 56, 12 px apart). The rest of the widget is not tappable.
* Down: pressed look. Up inside: the command (previous, play or pause, next) goes to the computer and the button
  returns to rest. The centre glyph changes when the computer reports the new state, not on the press.
* A disabled button is not a target: no pressed look, no command, no toast. Which buttons are enabled comes from the
  media state's `can` and changes only with the next state; a change of `can` repaints only the buttons whose state
  changed. A command the player refuses anyway answers with the failed toast ("Next failed: not supported").
* **Track change.** Artwork can arrive 1 to 2 s after a track starts, so the computer holds a new track for about
  500 ms and then sends it once, with or without artwork. The keyboard applies it as one repaint: background and
  widget together. Artwork never pops in late. If artwork arrives after the track was sent without it, the
  computer may send one more full update, again applied as a single repaint.
* **Between updates** the keyboard advances the elapsed time itself once a second while playing, and repaints only
  the elapsed box and the progress bar. Play or pause repaints only its own button.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `bar-style` | progress bar segmented or solid |
| `radius` | panel `radius.frame`, cover and placeholder `radius.control`, buttons `radius.tile` |
| `typeface` | title, artist and app name in Geist or Alexandria; times and source stay mono |
| `tile-style` | none |

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Elapsed tick | tw x 20, about 40 x 20 = 800 px (0.35 %) | 1 per second while playing |
| Progress step | one segment, about 13 x 8 = 104 px (0.05 %); solid: about 9 x 8 = 72 px | about every 10 s for a 4 minute track (segmented); with the elapsed tick (solid) |
| Play or pause glyph | 120 x 56 = 6,720 px (2.9 %) | on a state change |
| Button press and release | 84 x 56 = 4,704 px (2.0 %) or 6,720 px | on touch |
| A button enabled or disabled (a change of `can`) | each button whose state changed: previous or next 84 x 56 = 4,704 px (2.0 %), play or pause 120 x 56 = 6,720 px (2.9 %); all three 16,128 px (7.0 %) | when the player's abilities change |
| Tap on a disabled button | nothing | on touch |
| Track change, background changes (to, from or between artworks) | 230,400 px (100 %), one full-screen repaint for background and widget together | once per track |
| Track change, background stays (no artwork to no artwork) | head and progress row, 416 x 120 = 49,920 px (21.7 %) | once per track |
| Late artwork (one more full update) | 230,400 px (100 %), one-off | at most once per track |
| Form change (full, no artwork, transport only, absent) | 230,400 px (100 %), one-off | rare |

## Do / Don't

* Do keep the time boxes a fixed width for the whole track so the bar never resizes.
* Do treat no artwork as a normal look; it is as finished as the full form.
* Do draw a button the player cannot honour as disabled, in place, so the row never shifts.
* Don't draw a placeholder or an empty panel when nothing is playing.
* Don't hide a disabled button or the widget when every button is disabled; don't keep the accent on a disabled play
  or pause.
* Don't repaint twice for one track change, and don't change the play or pause glyph before the computer confirms.

## Reference

`home-media`, `home-two` (full); `home-media-limited` (full, previous and next disabled, on an image);
`home-media-disabled` (no artwork, no wallpaper, all three disabled, paused; also Paper);
`home-media-noart` (no artwork, wallpaper); `home-noart` (no artwork, no wallpaper); `home-transport` (transport
only); `home-idle` (absent).
