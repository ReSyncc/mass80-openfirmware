# Stat row and stat card

## Purpose

One measured value with its label, a sub-label and a bar. The theme switch `tile-style` decides the form: `glyph`
draws a stat row between hairlines, `tinted` draws a stat card filled with the stat's hue.

## Anatomy

**Stat row** (`glyph`), 448 x 102, relative to the row:

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Hairline | 0, 0, 448, 1 | `color.line` | |
| Hue square | 0, 18, 8, 8 (`hue-square.md`) | `hue` | |
| Label | 16, 12, auto, 20 | `color.muted` | `type.mono-s`, uppercase, tracking 1 |
| Note (sub-label) | right edge at 448, y 12, auto, 20 | `color.muted` | `type.mono-s`, uppercase, tracking 1 |
| Value | 0, 36, auto, 44 | `color.text` | `type.num-l` (line 44, tracking -2) |
| Unit | 4 after the value, same baseline, line box 24 | `color.muted` | `type.mono-m` (tracking 0) |
| Bar | 0, 80, 448, 8, 24 segments (`bar.md`) | lit `hue`, track `color.track` | |

**Stat card** (`tinted`), 448 x 96, relative to the card:

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Card | 0, 0, 448, 96, corners `radius.card`, no rim | `hue.fill` | |
| Label (no hue square) | 16, 12, auto, 20 | `hue` | `type.mono-s`, uppercase, tracking 1 |
| Note | right edge at 432, y 12, auto, 20 | `color.muted` | `type.mono-s`, uppercase, tracking 1 |
| Value | 16, 32, auto, 44 | `color.text` | `type.num-l` |
| Unit | 4 after the value, same baseline | `color.muted` | `type.mono-m` |
| Bar | 16, 76, 416, 8, 24 segments | lit `hue`, track `hue.edge` | |

**Network** (two values, no bar): the value line is 44 high at y 44 in both forms, so it ends at y 88 and the
navigation strip (from screen y 400) covers whole glyphs, never a sliver. Each value block
is a 28 px glyph (`arrup` for up, `arrdn` for down) in that value's own hue, vertically centred on the value box,
8 px gap, value, 4 px gap, unit. The first block starts at the left content edge; the second starts at screen
x 240 in both forms, so a change in the first value never moves the second. Default hues: up orange, down teal.

Values have at most 4 characters ("12", "7.9", "31.5", "100"). Network values switch unit (B/s, KB/s, MB/s, GB/s)
to stay within 4. Units are written as standard ("%", "GB", "°C", "MB/s"); like "%", "°C" is the unit box 4 px
after the value.

The seven stat cards (CPU, GPU ACTIVE, MEMORY, NETWORK, CPU TEMP, GPU MEMORY, GPU TEMP) all use this anatomy; their
labels, values, notes, bars and hues are in [Stats](../../screens/keyboard/stats.md). Network is the only card
without a bar. A card's parts keep the same offsets in every position, so cards line up whatever the computer chooses.

## Tokens used

`color.line`, `color.muted`, `color.text`, `color.track`, `color.warn`, `hue`, `hue.fill`, `hue.edge`,
`color.hue-neutral` (hue 0), `type.mono-s`, `type.mono-m`, `type.num-l`, `radius.card`, `space.1`, `space.2`,
`space.3`, `space.4`, `space.8`.

## States

| State | What changes | Tokens |
|---|---|---|
| Live | as in the anatomy | |
| Stale (no update for 3 s) | value, unit and arrows in muted; bar keeps its last lit count, lit segments in muted; the note becomes an 8 px warn dot, 8 px gap, "NO DATA <n> S" (n = whole seconds since the last update) | `color.muted`, `color.warn` |
| Absent (the computer reports the value does not exist) | value "—" (U+2014) in `type.num-l`, muted; unit hidden; bar shows only its track; note "NOT AVAILABLE" | `color.muted`, `color.track` or `hue.edge` |
| Part of the note absent | the missing part reads "—", for example "TEMP —" | `color.muted` |
| No computer (15 s of silence) | the stat is not drawn; the screen shows its no-computer state (`empty-state.md`) | |
| Pressed | none: a stat is not a control | |
| Dimmed | no change | |

## Behaviour

* No touch target.
* An update repaints only the boxes that changed. Values and bars never animate.
* The stale counter updates once a second. At 15 s the screen leaves for its no-computer state.
* Recovery is automatic: the next update returns the stat to live.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `tile-style` | `glyph`: stat row; `tinted`: stat card (label in `hue`, track in `hue.edge`, no hue square) |
| `bar-style` | segmented or solid bar (`bar.md`) |
| `radius` | card corners through `radius.card` (4, 16, 24) |
| `typeface` | none: every part is mono |

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Value change | value and unit box, about 130 x 44 = 5,720 px (2.5 %) | up to 1 per second |
| Bar lit count change | changed segments only, about 15 x 8 = 120 px each (0.05 %); whole bar 448 x 8 = 3,584 px (1.6 %) | when the count changes |
| Network value | one block, 208 x 44 = 9,152 px (4.0 %) | up to 1 per second |
| Stale counter | note box, about 140 x 20 = 2,800 px (1.2 %) | 1 per second while stale |
| Live to stale, stale or absent to live | note, value line and bar, 448 x 88 = 39,424 px (17.1 %) | once per change |

## Do / Don't

* Do keep the label, the row height and the bar track in every state.
* Do show "—" for a value the computer says does not exist; never 0.
* Don't hide a row because its value is absent.
* Don't use `color.error` or `color.warn` for the value; the warn dot belongs to the stale note only.

## Reference

`stats`, `stats-absent`, `nav-strip` (Graphite, tinted); the same screens on the Slate board for `glyph` and solid
bars; `stats-more` (CPU TEMP, GPU MEMORY, GPU TEMP, MEMORY; Graphite `tinted`, Paper `glyph`).
