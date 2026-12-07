# Tile

## Purpose

A Quick Actions button (contract kind `push`, `toggle` or `folder`), plus the Back tile on folder pages. Tiles sit in
a grid of 1 to 6 cells per side that owns the 448 x 448 area inside the margins.

## Grid

Per axis, with n cells on that axis:

* gap = 12 (`size.tile-gap`) when n is 4 or fewer, 8 (`space.2`) when n is 5 or 6;
* cell = floor((448 - (n - 1) x gap) / n);
* spare = 448 - (n x cell + (n - 1) x gap); offset = 16 + ceil(spare / 2), so an odd spare pixel goes to the
  top-left;
* cell c (from 0) starts at offset + c x (cell + gap).

| n | Gap | Cell | Grid | Offset | Glyph | Label | Glyph top, left in cell | Label top |
|---|---|---|---|---|---|---|---|---|
| 1 | 12 | 448 | 448 | 16 | 152 | yes | 134, 148 | 294 |
| 2 | 12 | 218 | 448 | 16 | 74 | yes | 58, 72 | 140 |
| 3 | 12 | 141 | 447 | 17 | 48 | yes | 33, 47 | 89 |
| 4 | 12 | 103 | 448 | 16 | 36 | yes | 20, 34 | 64 |
| 5 | 8 | 83 | 447 | 17 | 28 | yes | 14, 28 | 50 |
| 6 | 8 | 68 | 448 | 16 | 24 | no | 22, 22 | |

* Glyph side = 0.34 x cell, rounded to the nearest even number.
* The glyph and label form one block (glyph, 8 px gap, 20 px label) centred in the cell; an odd spare pixel goes
  above and to the left. Without a label the glyph alone is centred.
* A label shows when the cell is 80 px or more on both sides. Its width is at most cell - 16; a longer label is
  cut and ends with "...". That is about 45, 21, 13, 9 and 7 characters at 1 to 5 per side (estimate at 9.4 px
  per character; confirm with the real font).
* Pages with different column and row counts (the deck contract allows 1 to 6 each): compute each axis on its
  own; the glyph follows the shorter cell side; the label needs both sides at 80 or more.
* A button spanning w x h cells is w x cell + (w - 1) x gap wide (same for height); its glyph and label keep the
  single-cell sizes, centred in the span.
* An empty cell draws nothing (`color.bg` shows).

## Anatomy

Relative to the cell; glyph side g and positions from the grid table.

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Body | 0, 0, cell, cell, corners `radius.tile` | per state | |
| Rim | 1 px inside the body edge | per state | |
| Glyph | from the grid table, g x g | per state | |
| Label | centred, label top, auto, 20 | per state | `type.mono-s`, uppercase, tracking 1 |
| Badge | anchored to the glyph box (`badge.md`) | `color.accent` | `type.mono-s` |
| Progress | glyph left - 8, glyph top + g + 2, g + 16, 4; square ends | track and fill per state | |

Hue 0 (neutral) uses `color.hue-neutral`, `color.hue-neutral-fill`, `color.hue-neutral-edge` and
`color.hue-neutral-on` in place of `hue`, `hue.fill`, `hue.edge` and `hue.on`.

## Tokens used

`hue`, `hue.fill`, `hue.edge`, `hue.on`, `color.hue-neutral`, `color.hue-neutral-fill`, `color.hue-neutral-edge`,
`color.hue-neutral-on`, `color.surface`, `color.surface-2`, `color.raise`, `color.line`, `color.track`, `color.text`,
`color.text-2`, `color.muted`, `color.off`, `color.ok`, `color.error`, `color.accent`, `color.on-accent`,
`type.mono-s`, `radius.tile`, `radius.badge`, `size.tile-gap`, `size.ring`, `size.ring-gap`, `space.2`,
`motion.flash`.

## States

| State | Body | Rim | Glyph | Label |
|---|---|---|---|---|
| Idle, `tinted` | `hue.fill` | `hue.edge` | `hue` | `color.text-2` |
| Idle, `glyph` | `color.surface` | `color.line` | `hue` | `color.text-2` |
| Pressed (any kind) | `color.raise` | none | `color.text` | `color.text` |
| Long press (held 500 ms) | as pressed, plus a 3 px ring in `color.text`, 3 px outside the body | none | `color.text` | `color.text` |
| On (toggle) | `hue` | none | `hue.on` | `hue.on` |
| Off (toggle), both styles | `color.surface` | `color.line` | `color.off` | `color.muted` |
| Back (folder pages), both styles | `color.surface-2` | `color.line` | `back` glyph, `color.text-2` | "BACK", `color.text-2` |
| Acknowledged ok | `color.surface-2` | `color.line` | `check` glyph at size g, `color.ok` | `color.text-2` |
| Acknowledged failed | `color.surface-2` | `color.line` | `x` glyph at size g, `color.error` | `color.text-2` |
| Unavailable (push and toggle tiles, no computer), both styles | `color.surface` | `color.line` | `color.off` | `color.muted` |
| Explicit `bg` and `fg` (idle; on, for a toggle) | `bg` | none | `fg` | `fg` |

* **Back** is the first tile of every folder page, including a page opened by a `page` action: the `back` glyph
  (arrow), hue 0 (neutral), the label "BACK". Its look is fixed and the same in both tile styles; it has no badge,
  progress, own colours or Unavailable look.
* **Unavailable** shows no hue anywhere, no badge, no progress, and on a toggle neither the on nor the off colour.
  Folder and Back tiles never take it.
* **Explicit `bg` and `fg`** replace the idle look, and on a toggle the on look; a toggle with own colours shows them
  when on and the standard Off look when off. With `bg` only, glyph and label are `color.text`; with `fg` only, the
  body keeps the idle look of the tile style (`hue.fill` and `hue.edge` in `tinted`, `color.surface` and
  `color.line` in `glyph`) and glyph and label are `fg`. Pressed, long press, acknowledged and unavailable keep their
  standard looks.

Layers on top of a state:

| Layer | Look |
|---|---|
| Badge | `badge.md`; hidden while pressed, acknowledged or unavailable |
| Progress (push tiles only) | track `color.track` (`tinted` idle: `hue.edge`), fill `hue`, width round(progress / 100 x (g + 16)); hidden while pressed, acknowledged or unavailable |
| Full-colour image | replaces the glyph at size g, not tinted; a full-tile image fills the body (clipped to `radius.tile`) and no label is drawn. Pressed and acknowledged looks replace it while they last |

## Behaviour

* Target: the whole cell. Gaps are dead space.
* Down: pressed look at once, INPUT `down` with a new press id. Up inside: resting look, INPUT `up`. Moving off
  before release, or the pager starting to scroll: resting look, INPUT `cancel`.
* Held 500 ms: INPUT `long` and the long-press look until release. The computer runs the button's action then, and
  not again at release.
* ACK from the computer: the acknowledged look for `motion.flash` (300 ms) as a step on and off, no easing, then
  the resting look for the current state. A flash while the finger is still down returns to the pressed or
  long-press look.
* A run of 2 s or less is acknowledged once: the ok or failed flash, and no toast when it went well. A run longer
  than 2 s is acknowledged twice: a flash when the computer takes it, and at its end the flash with the toast
  "<Label> finished" or the failed toast. The finished toast appears only for such a run.
* A failed run: the failed flash and the toast "<Label> failed: <reason>", or "<Label> failed" when no reason is
  given. No acknowledgement within 5 s of the press (counted from the release, or from the long press): the failed
  flash and "<Label> failed: no reply"; a later acknowledgement of that press is ignored. A press while the computer
  is locked is refused: "<Label> failed: computer locked".
* `<Label>` is the label as shown (live or from the layout), or "Button" when the tile has none.
* The on and off looks follow STATE_SET from the computer, never the press itself.
* Folder: on release, opens the folder page (a sub-page whose first tile is Back). Back returns to the page it was
  opened from. A `page` action run on the computer opens its page the same way, with Back.
* Unavailable: no pressed look and no INPUT; a tap raises the information toast "<Label> needs the computer".
* The first touch on a dark or dimmed screen only wakes.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `tile-style` | idle look only (table above); on, off, Back, pressed, acknowledged and unavailable are the same in both |
| `radius` | `radius.tile`: 4, 18, 28 |
| `bar-style` | none: the 4 px progress bar is always one solid bar with square ends |
| `typeface` | none: labels are mono |

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Any state change (press, release, on, off, flash on, flash off) | one cell: 4 x 4: 103 x 103 = 10,609 px (4.6 %); 3 x 3: 19,881 (8.6 %); 6 x 6: 4,624 (2.0 %); 5 x 5: 6,889 (3.0 %); 2 x 2: 47,524 (20.6 %); 1 x 1: 200,704 (87.1 %) | on touch, STATE_SET, ACK (flash: twice in 300 ms) |
| Long-press ring | ring around one cell, about 2,600 px (1.1 %) at 4 x 4 | once per long press |
| Progress change | (g + 16) x 4, 208 px at 4 x 4 (0.09 %) | when the fill width changes |
| Badge change | `badge.md` | on STATE_SET |
| Folder open or close | 230,400 px (100 %), one-off full repaint | on tap, on a `page` action |
| To or from Unavailable | the grid area, 448 x 448 = 200,704 px (87.1 %), one-off | 15 s after the link drops, and when it returns |
| Tap on an Unavailable tile | none on the tile; the toast only (`toast.md`) | on touch |

## Do / Don't

* Do keep the grid formula; never shrink a cell below 68 px to fit more.
* Do show on and off from the computer's state, so a failed toggle never looks done.
* Don't add a label under 80 px cells.
* Don't tint a user's full-colour image.

## Reference

`deck`, `deck-3x3`, `deck-6x6`, `deck-folder`, `toast-ok`, `toast-error`; `deck-away` and `toast-info` (Unavailable,
Graphite and Paper); the Slate and Paper boards for `glyph`.
