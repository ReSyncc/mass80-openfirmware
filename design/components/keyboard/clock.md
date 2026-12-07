# Clock

## Purpose

The Home time and date. Large when Home has no widget, compact at the top when widgets show. The ambient clock is a
separate component with fixed colours (`ambient-clock.md`).

## Anatomy

Screen positions. Each time sits in a fixed box between the margins, x 16 to 464 (448 wide, centre 240); the run is
centred in the box, and the trailing tracking after the last character is not part of the run's width.

| Part | Position and size | Colour, no image | Colour on an image | Type |
|---|---|---|---|---|
| Large time box | 16, 140, 448, 136 | `color.text` | `image.text` | `type.clock-l` (line 136, tracking -6), proportional figures |
| Large date | y 288, h 20, centred, "THURSDAY 12 NOVEMBER" | `color.text-2` | `image.text-2` | `type.mono-s`, uppercase, tracking 1 |
| Compact time box | 16, 16, 448, 78 | `color.text` | `image.text` | `type.clock-s` (line 78, tracking -3), proportional figures |
| Compact date line | y 100, h 20: date "THU 12 NOV", 16 px gap, chip; the pair centred | `color.text-2` | `image.text-2` | `type.mono-s`, uppercase, tracking 1 |
| Time unknown: time | "--:--" in the time box of the layout, centred, same type | `color.muted` | `image.muted` | `type.clock-l` or `type.clock-s` |
| Time unknown: large date line | y 288, h 20, centred, "TIME NOT SET" | `color.muted` | `image.text-2` | `type.mono-s`, uppercase, tracking 1 |
| Time unknown: compact date line | y 100, h 20: the chip alone, centred, no date | as the chip | as the chip | `type.mono-s` |

The chip above the large clock sits at y 16 (`chip.md`).

**Time unknown.** "--:--" is a placeholder, not a time, so it is drawn in muted, not in the time's colour. It
is "--:--" in both the 12 and the 24 hour form. Measured as the firmware centres a run (advances plus the tracking
between characters, Geist 600): "--:--" is 245 px at `type.clock-l` and 142 px at `type.clock-s` ("10:41",
measured the same way, is 307 and 178); in Alexandria 210 and 122. In Geist the hyphens sit about level with the
middle of the colon, so the run reads as one line of dashes with the colon in it.

**Figures.** The clock (large, compact and ambient) uses **proportional figures**, as the owner approved: tabular
digits open visible gaps around the 1s. Because digits have different widths, the ink shifts a few px inside the
box as the time changes. Every other numeral on the keyboard, including digits in `type.text-s` and
`type.text-m`, uses tabular figures. "10:41" at `type.clock-l` is about 301 px wide in Geist and 287 px in
Alexandria, so the two faces take about the same room.

## Tokens used

`color.text`, `color.text-2`, `color.muted`, `image.text`, `image.text-2`, `image.muted`, `type.clock-l`, `type.clock-s`,
`type.mono-s`, `space.4`, `size.margin`.

## States

| State | What changes | Tokens |
|---|---|---|
| Large (no widget) | large time and date | as above |
| Compact (one or more widgets) | compact time and date line | as above |
| On an image | on-image text colours | `image.text`, `image.text-2` |
| 24-hour setting | two-digit hour, "09:41" | |
| 12-hour setting | no leading zero, "9:41"; no AM or PM (the clock glyph set has digits, the colon and the hyphen only) | |
| Time unknown (not set since the keyboard was last unplugged) | "--:--" in the time box, in muted (on an image `image.muted`); large: "TIME NOT SET" in place of the date (on an image `image.text-2`); compact: the chip alone on the date line; the chip still shows | `color.muted`, `image.muted`, `image.text-2` |
| Dimmed | no change | |

## Behaviour

* Not a control.
* The time comes from the computer and the keyboard keeps it across restarts; 12 or 24 hour is the keyboard's own
  setting (Settings → Keyboard), the same with every computer. The keyboard keeps time between updates.
* The time is unknown after a power loss (unplugging) until a computer sets it; the dashes then give way to the
  time in one repaint of the time box and the date line.
* The minute changes on the minute; the firmware then repaints the whole time box once. The date changes at
  midnight.

## Variants by theme switch

`typeface`: the time uses Geist or Alexandria at weight 600, with the same size, tracking and box. The date is mono
in both. `radius`, `tile-style` and `bar-style` do not apply.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Minute change (large) | the whole time box, 448 x 136 = 60,928 px (26.4 %) | 1 per minute |
| Minute change (compact) | the whole time box, 448 x 78 = 34,944 px (15.2 %) | 1 per minute |
| Date | date box, 448 x 20 = 8,960 px (3.9 %) | once a day |
| Time set after "--:--" | the time box and the date line, as a minute change plus a date change | once, when a computer sets the time |
| Large to compact or back | full screen, 230,400 px (100 %), one-off | when the first widget appears or the last leaves |

Over an image the repainted box redraws the image under it; the area is the same.

## Do / Don't

* Do repaint the whole box each minute: with proportional figures the ink moves.
* Don't draw the clock in a theme or hue colour over an image.
* Don't add seconds.

## Reference

`home-idle`, `home-none`, `syncing` (large); `home-media`, `home-two`, `home-noart`, `home-media-noart`,
`home-transport` (compact); `home-time-unknown`, `home-time-unknown-image` (time unknown, large).
