# Chip

## Purpose

Shows which computer the keyboard is linked to and the state of the link. It sits in every header row, at the top
centre of Home with no widget, and in the Home date line when widgets show.

## Anatomy

Relative to the chip's top-left. Height is 24 in the header and on Home idle, 20 in the Home date line.

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Dot | 0, 8, 8, 8, a circle (date line: 0, 6) | `color.ok` linked, `color.off` no computer | |
| Gap | 8 (`space.2`) | | |
| Text | 16, 0, text width, 24 (date line: 20) | see the next table | `type.mono-s`, uppercase, tracking 1 |

| Place | Screen position | Text, no image | Text on an image |
|---|---|---|---|
| Header row | right edge at x 464, y 16, h 24 | `color.muted` | never on an image |
| Home, no widget | centred on x 240, y 16, h 24 | `color.text-2` | `image.text-2` |
| Home date line | after the date with a 16 px gap, the pair centred on x 240, y 100, h 20 | `color.text-2` | `image.text-2` |
| Any place, no computer | as above | `color.muted` | not possible: with no computer Home has no image |

Text is the computer's name as the service sends it, shown uppercase. Maximum width: header, 448 minus the label
width minus 16; Home idle, 448; date line, 448 minus the date width minus 16. A longer name is cut and ends with
"..." (three full stops; the mono glyph set has no ellipsis character).

**Sync bar** (Home with no widget only): 160 x 6 at screen x 160, y 48, 8 px under the chip. A 10-segment bar
(`bar.md`), lit `color.accent`, track `color.track` (on an image `image.track`).

## Tokens used

`color.ok`, `color.off`, `color.muted`, `color.text-2`, `color.accent`, `color.track`, `image.text-2`, `image.track`,
`type.mono-s`, `space.2`, `space.4`.

## States

| State | What changes | Tokens |
|---|---|---|
| Linked | dot ok, computer name | `color.ok`, text colour per place |
| Syncing | text "SYNCING <NAME>", dot stays ok; on Home with no widget the sync bar shows under the chip | `color.accent`, `color.track` |
| Link silent, 3 to 15 s | no change; screens mark their values stale | |
| No computer (15 s of silence, or never linked) | dot off, text "NO COMPUTER" | `color.off`, `color.muted` |
| Dimmed | no change | |

## Behaviour

* Not a control: no touch target, no pressed state.
* The sync bar fills with transferred bytes over total, quantised to 10 segments. With an unknown total it is not
  drawn (nothing on the keyboard loops).
* The sync bar exists only on Home with no widget. In a header the content starts at y 48, where the bar would
  sit, and on Home with widgets the bar would cross the widget area at y 132; there only the text changes.

## Variants by theme switch

`bar-style` draws the sync bar segmented or solid. No other switch changes the chip.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Text change (link, sync start or end) | old and new chip box, at most 220 x 24 = 5,280 px (2.3 %) | on a link event |
| Sync bar step | one segment, about 13 x 6 = 78 px (0.03 %) | at most 10 times per sync |
| Dot colour | 8 x 8 = 64 px | with the text change |

## Do / Don't

* Do keep the chip at the same place on every header page.
* Do say "NO COMPUTER" rather than an error: losing the link is a state, not a failure.
* Don't use `color.error` for the dot.
* Don't make the chip tappable.

## Reference

`stats`, `settings`, `settings-about` (header); `home-idle`, `home-none`, `syncing` (Home idle); `home-media`,
`home-two`, `home-noart` (date line).
