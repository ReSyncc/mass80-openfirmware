# List row

## Purpose

One line of a settings-style list: plain, with a value, with a chevron to a sub-page, with a control, a key and
value, a compact detail, or one choice among several. Rows stack from y 48 across the 448 px content width.

## Anatomy

Relative to the row (screen x 16 to 464). Standard rows are 72 high; key-value rows 56; detail rows 32; the slider
row 104 (`slider.md`).

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Hairline | 0, 0, 448, 1 (every row has one at its top; none under the last) | `color.line` | |
| Icon tile (optional) | 0, 16, 40, 40; corners `radius.control` | `tinted`: `hue.fill`, rim `hue.edge`; `glyph`: `color.surface`, rim `color.line` | |
| Icon glyph | 20 px, centred on the tile | `hue` | |
| Title | 56 (0 without an icon tile), y 24, line 24; with a sub-label y 14 | `color.text` | `type.text-m` |
| Sub-label (optional) | under the title, y 38, line 20 | `color.muted` | `type.mono-s`, uppercase, tracking 1 |
| Value (optional) | right edge at 448 (or 8 left of the chevron), vertically centred, line 20 | `color.muted`; the strong part `color.text` | `type.mono-s`, tracking 1, case as given |
| Chevron (optional) | `chevr`, 20 x 20, right edge at 448, vertically centred | `color.muted` | |
| Control (optional) | right edge at 448, vertically centred | `switch.md`, `button.md` (pill) | |
| Check (choice rows, the row in force only) | `check`, 20 x 20, right edge at 448, vertically centred (y 26) | `color.accent` | |

| Kind | Content | Example |
|---|---|---|
| Plain | icon, title | |
| With value | icon, title, value | |
| With chevron | icon, title, optional sub-label, value, chevron | `theme` icon, "Theme  Graphite >"; `download` icon, "Enter flash mode / TO INSTALL FIRMWARE >" |
| With control | icon, title, optional sub-label, switch or pill | `awake` icon, "Keep awake / FOR 1 HOUR" with a switch; `moon` icon, "Sleep now" with a "Sleep" pill |
| Key-value | 56 high; title at y 16, no icon; value at y 18 | "Storage  12.4 OF 29.7 GB" |
| Detail | 32 high; no icon; the key at y 6 in `type.mono-s`, uppercase, tracking 1, `color.muted`; the value at y 6, right edge at 448, as the value part above | "FIRMWARE  m80fw 0.4.1" |
| Choice | 72 high; no icon tile; title at x 0 (screen x 16), y 24; the check at the right on the row in force, nothing on the others | "After 30 minutes" with the check (Screen off) |

Detail rows are for a block of facts that are read, not tapped (About). The key is small so the block reads as
one table and the rows that act stay the largest things on the page. Use key-value rows when a page has few facts
and room for them.

Choice rows are for picking one value among a few, on a sub-page of their own (Screen off). The rows of one list
form one choice: exactly one is marked, or none when the value in force is not among them. The check is the only
mark; the title does not change colour. A caption may follow the list (Screen off: under the last row, at y 424).

The title is one line, cut with "..." 16 px before the value or control. Glyph names are the reference names in
`assets/icons/map.json`.

## Tokens used

`color.line`, `color.text`, `color.muted`, `color.raise`, `color.off`, `color.surface`, `color.accent`, `hue`,
`hue.fill`, `hue.edge`, `color.hue-neutral`, `color.hue-neutral-fill`, `color.hue-neutral-edge`, `type.text-m`, `type.mono-s`,
`radius.control`, `space.2`, `space.4`.

## States

| State | What changes | Tokens |
|---|---|---|
| Idle | as above | |
| Pressed (rows whose whole area is the target) | fill raise from y 1 to the row bottom; title in text; the rest unchanged | `color.raise`, `color.text` |
| Chosen (choice rows) | the check at the right; title unchanged | `color.accent` |
| Not chosen (choice rows) | nothing at the right | |
| Disabled | icon glyph, title, value and chevron in off; no pressed look; a tap does nothing | `color.off` |
| No computer | rows that need the computer show their value as "NO COMPUTER" with the off dot (About: Computer) | `color.off`, `color.muted` |
| Dimmed | no change | |

## Behaviour

* Chevron rows, switch rows and choice rows: the whole row (448 x 71 under the hairline) is the target. A chevron
  row opens its sub-page on release (a cut); a switch row toggles on release.
* Choice rows: a row picks its value on release; the check leaves the row that had it and appears on this one. A tap
  on the row already chosen does nothing (it still shows the pressed look while held).
* Pill rows: only the pill is a target (56 px hit area, `button.md`); the row has no pressed look.
* Plain, value, key-value and detail rows have no target.
* No scrolling: a list page holds what fits between y 48 and 464.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `tile-style` | icon tile, as in the anatomy |
| `radius` | icon tile corners `radius.control` (3, 10, 14) |
| `typeface` | title in Geist or Alexandria; sub-label and value stay mono |
| `bar-style` | none (see `slider.md` for the slider row) |

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Press and release | 448 x 71 = 31,808 px (13.8 %) | on touch |
| Value change | value box, about 160 x 20 = 3,200 px (1.4 %) | when the value changes |
| Choice picked | the two check boxes, 2 x 20 x 20 = 800 px (0.35 %) | on release |

## Do / Don't

* Do keep one action per row.
* Do keep destructive actions behind a chevron and a confirmation page.
* Don't wrap a title to two lines.
* Don't put two controls in one row.
* Don't use choice rows for something that is on or off; that is a switch row.

## Reference

`settings`, `settings-about` (detail rows, a chevron row with a sub-label), `settings-keyboard` (detail rows, a
switch row, chevron rows with a value), `settings-screen-off` and `settings-screen-off-custom` (choice rows).
