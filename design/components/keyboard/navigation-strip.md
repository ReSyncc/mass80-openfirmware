# Navigation strip

## Purpose

The expanded form of the page indicator: one glyph per pager page, tap to jump. It appears on demand over the
bottom of the page and hides again by itself.

## Anatomy

Screen positions. N pager pages (2 to 8).

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Body | 16, 400, 448, 64; corners `radius.card` | `color.surface-2`, 1 px rim `color.line` | |
| Target k (from 0) | x from 16 + floor(k x 448 / N) to 16 + floor((k + 1) x 448 / N), y 400 to 464 | | |
| Glyph | 28 x 28, centred in its target | `color.text-2` | |
| Current pill | w = min(72, target width - 8), h 48, centred in its target (y 408 to 456); corners `radius.control` | `color.raise` | |
| Current glyph | centred on the pill | `color.accent` | |

With five pages each target is 89 or 90 px wide and the pill is 72; with eight, targets are 56 and the pill 48.

Glyphs (from the chrome set): Home `home`, Stats `chart`, Quick Actions `grid`, each plugin page `plug`, Settings
`cog`.

## Tokens used

`color.surface-2`, `color.line`, `color.raise`, `color.text-2`, `color.text`, `color.accent`, `radius.card`,
`radius.control`, `size.touch-min`.

## States

| State | What changes | Tokens |
|---|---|---|
| Hidden (default) | not drawn; the page indicator may show | |
| Open | body, glyphs, current pill | as above |
| Target pressed (not the current page) | a pill in raise under the glyph, glyph in text, while held | `color.raise`, `color.text` |
| On Home over an image | unchanged: the strip is opaque and keeps theme tokens | |
| Dimmed | the strip is closed before the screen dims | |

## Behaviour

* Opens with a swipe up from the bottom edge (start at y 440 or below, at least 24 px of travel) on any pager page,
  or with a tap on the page indicator band (x 16 to 464, y 424 to 480) on Home, where nothing else in that band
  is tappable.
* A tap on a target changes page on release (a cut) and closes the strip. A tap on the current page's target
  only closes it.
* Closes 10 s after the last touch, at once after a selection, and on a tap outside it (that tap is not delivered
  to the page).
* A swipe while it is open changes page and keeps it open; the pill moves to the new current target.
* It is never shown on sub-pages, folder pages or the confirmation page. A toast closes it first.
* Targets are contiguous: 448 / N wide and 64 high, so 56 px at eight pages, the touch floor.

## Variants by theme switch

`radius`: body `radius.card` (4, 16, 24), pill `radius.control` (3, 10, 14). No other switch applies.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Open | 448 x 64 = 28,672 px (12.4 %) | on the gesture |
| Close | 448 x 64 = 28,672 px (12.4 %); the page underneath redraws | 10 s after the last touch or on a selection |
| Current pill moves (swipe while open) | old and new pill, 2 x 72 x 48 = 6,912 px (3.0 %) | on a swipe |
| Target pressed | 72 x 48 = 3,456 px (1.5 %) | on touch |
| Selection | full repaint of the new page, 230,400 px (100 %), one-off | on release |

## Do / Don't

* Do keep the same glyph for the same page everywhere.
* Don't draw a scrim over the page while the strip is open.
* Don't let the strip open by itself.

## Reference

`nav-strip`.
