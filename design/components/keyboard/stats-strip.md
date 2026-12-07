# Stats strip

## Purpose

A strip widget on Home with three small values the computer chooses (the reference shows CPU, memory and
temperature), so Home shows the computer's state without the Stats page.

## Anatomy

Relative to the strip panel, 448 x 84 (`widget-panel.md`, padding 12 top and bottom, 16 left and right).
Column k (k = 0, 1, 2) starts at x = 16 + floor(k x 416 / 3): x 16, 154 and 293, widths 138, 139 and 139.

| Part | Position and size | Colour, no image | Colour on an image | Type |
|---|---|---|---|---|
| Hue square | column x, 18, 8, 8 (`hue-square.md`) | `hue` | the on-image hue of the same name | |
| Label | column x + 16, 12, auto, 20 | `color.muted` | `image.muted` | `type.mono-s`, uppercase, tracking 1 |
| Value | column x, 36, auto, 36 | `color.text` | `image.text` | `type.num-m` (line 36, tracking -1) |

**Values offered.** Each column shows one of six stat ids (`docs/contracts/gaps1/` "Stat ids"; the computer
chooses, `docs/contracts/home/` "Stats strip"). Label and hue are fixed per id, with the Stats page's hues. Values
have at most 4 characters, and the unit is part of the value, in `type.num-m`.

| Id | Label | Hue | Value | Example |
|---|---|---|---|---|
| `cpu` | "CPU" | blue | whole percent, 0 to 100 | "12%" |
| `gpu` | "GPU" | purple | whole percent, 0 to 100 | "31%" |
| `mem` | "MEM" | green | memory used as a whole percent of the total | "25%" |
| `cpu_temp` | "TEMP" | red | whole degrees Celsius with the degree sign, no "C" | "45°" |
| `gpu_mem` | "GPU MEM" | purple | GPU memory used as a whole percent of the total | "39%" |
| `gpu_temp` | "GPU TEMP" | red | whole degrees Celsius with the degree sign, no "C" | "52°" |

A percent of a total is absent ("—") when the total is missing or 0. Temperatures run from "-99°" to "999°".

**Network rates are not offered in a strip in v1.** `type.num-m` stays numeric: its glyph set has no letters for
"KB/s" or "MB/s", and moving the unit into the label would leave a bare number that changes scale under the eye.
`net` keeps its card on the Stats page; a strip that names it leaves that column empty.

## Tokens used

`hue`, `color.muted`, `color.text`, `image.muted`, `image.text`, `image.hue-blue`, `image.hue-purple`,
`image.hue-green`, `image.hue-red`, `type.mono-s`, `type.num-m`, `space.1`, `space.2`, `space.3`, `space.4`.

## States

| State | What changes | Tokens |
|---|---|---|
| Live | as above | |
| Stale (no update for the Stats page's stale time, at least 3 s) | value in muted; there is no room for a note | `color.muted` or `image.muted` |
| Absent | value "—" (U+2014) in muted | `color.muted` or `image.muted` |
| Column naming `net` | empty: no square, label or value | |
| No computer (15 s) | the strip leaves with the other widgets | |
| Dimmed | no change | |

## Behaviour

* Not a control.
* Values update at most once a second and repaint only their own box.

## Variants by theme switch

None: all text is mono and the panel follows `widget-panel.md`. `radius` reaches it only through the panel.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| One value | about 64 x 36 = 2,304 px (1.0 %) | up to 1 per second |
| All three values | 6,912 px (3.0 %) | up to 1 per second |
| Live to stale or back | the three value boxes, 6,912 px (3.0 %) | once per change |

## Do / Don't

* Do use the same hues as the Stats page for the same measures.
* Don't add a fourth column or a bar.
* Don't offer a network rate in a strip, and don't add letters to `type.num-m` for one.
* Don't let a long value push into the next column; format it to 4 characters.

## Reference

`home-two`, `home-noart`.
