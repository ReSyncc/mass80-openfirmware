# Hue square

## Purpose

An 8 x 8 mark in an item's hue, placed before a label, so a stat or value is identified by colour as well as by
name. It is the smallest hue mark in the system.

## Anatomy

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Square | 8 x 8, square corners, vertically centred on its 20 px label line (y + 6); the label starts 8 px after it | see the next table | |

| Background | Hue 1 to 8 | Hue 0 (neutral) |
|---|---|---|
| Theme background | `hue` | `color.hue-neutral` |
| An image (Home) | the on-image hue of the same name: `image.hue-red`, `image.hue-orange`, `image.hue-yellow`, `image.hue-green`, `image.hue-teal`, `image.hue-blue`, `image.hue-purple`, `image.hue-pink` | `image.text-2` |

Where it appears: the stat row label (`glyph` style only; the `tinted` card colours its label instead), the stats
strip labels, and the mark inside each theme-card swatch.

## Tokens used

`hue`, `color.hue-neutral`, `image.hue-red`, `image.hue-orange`, `image.hue-yellow`, `image.hue-green`,
`image.hue-teal`, `image.hue-blue`, `image.hue-purple`, `image.hue-pink`, `image.text-2`, `space.2`.

## States

| State | What changes | Tokens |
|---|---|---|
| Live, stale, absent | no change: the mark identifies the item, not its data state | |
| On an image | on-image hue | `image.hue-red` to `image.hue-pink` |
| Dimmed | no change | |

## Behaviour

Not a control. It changes only with a theme change or when the item's hue index changes.

## Variants by theme switch

`tile-style`: shown in `glyph` stat rows, hidden in `tinted` stat cards. Other switches do not apply.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Hue change | 8 x 8 = 64 px | when the user changes the item's hue |

## Do / Don't

* Do use the same hue for the same measure everywhere (CPU blue on Stats and on the strip).
* Don't use a status colour as a hue square.
* Don't round it; the chip dot is the round mark.

## Reference

`stats` (Slate board, `glyph`), `home-two`, `home-noart`, `settings-theme`.
