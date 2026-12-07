# Badge

## Purpose

A short count or mark on a tile, from the deck contract's STATE_SET `badge` text, for example unread mail. It is a
layer of the tile, not a separate control.

## Anatomy

Relative to the tile's glyph box (glyph side g, from `tile.md`).

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Body | x = g + 16 - w, y = -8, w = max(24, text width + 8), h 24; corners `radius.badge` | `color.accent` | |
| Text | centred, 4 px padding left and right (`space.1`), line box 24 | `color.on-accent` | `type.mono-s`, tracking 0 |

The body's right edge is 16 px past the glyph's right edge and its top is 8 px above the glyph, so it grows to
the left. Widths: one character 24, two 25, three 34. At 6 x 6 (glyph at 22, 22 in a 68 cell) a three-character
badge spans x 28 to 62 and y 14 to 38 of the cell, inside the tile.

Text: at most 3 characters from the mono glyph set; longer text is cut to 3. The service formats counts above 99
as "99+".

## Tokens used

`color.accent`, `color.on-accent`, `type.mono-s`, `radius.badge`, `space.1`.

## States

| State | What changes | Tokens |
|---|---|---|
| Shown | body and text as above | `color.accent`, `color.on-accent` |
| Hidden | no badge text, or an empty string | |
| Tile pressed, acknowledged or unavailable | badge hidden; it returns with the resting look | |
| Tile on or off | no change | |
| Dimmed | no change | |

## Behaviour

* No touch target of its own; a touch on it is a touch on the tile.
* It appears, changes and disappears with one repaint of its box. It never pulses or animates.

## Variants by theme switch

`radius` changes the corners through `radius.badge` (2, 6, 8). `tile-style`, `bar-style` and `typeface` do not
apply (the text is mono).

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Appear, change, clear | old and new body, at most 34 x 24 = 816 px (0.35 %) | on STATE_SET |

## Do / Don't

* Do keep it to a count or a one-character mark.
* Don't use it for success or failure; that is the acknowledgement flash and the toast.
* Don't colour it with a hue or a status colour.

## Reference

`deck` (Mail), `deck-3x3`, `deck-6x6`.
