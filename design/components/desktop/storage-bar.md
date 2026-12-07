# Bar and storage bar

## Purpose

The desktop bar: the keyboard's 24-segment bar (or one solid bar, per `bar-style`) at desktop sizes, used by
storage, transfers, the slider and stat cards. The storage bar adds a label and "12.4 of 29.7 GB".

## Anatomy

**Bar.** Width from its container; segments share the width equally.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Segmented bar | 8 high (stat cards 6, thin 4); 24 segments, gap `size.desktop-segment-gap` (3); at 514 wide a segment is 18.54 | | |
| Track segment | each unlit segment | `color.track` (in a `tinted` stat card `hue.edge`) | |
| Lit segment | the first round(fraction x 24) segments | the owner's `hue`, or `color.accent` (accent bars: transfers, slider) | |
| Solid bar | one bar, same height; corners `radius.badge` capped at half the height (8 high: 2, 4, 4; 4 high: 2) | track `color.track` | |
| Solid fill | from the left, width = the exact fraction, same corners | `hue` or `color.accent` | |
| Idle form | as above with lit parts in muted (queued, waiting) | `color.muted` | |

**Storage bar.** Two placements.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Overview: head line | full width, 16 high: "STORAGE" left, value right, baseline-aligned | label `color.muted` | label: Geist Mono `type.desktop-caption`, `weight.medium`, uppercase, tracking 1 (the tracking of `type.mono-s`) |
| Value | "12.4" then " of 29.7 GB" | "12.4" `color.text`; the rest `color.muted` | Geist Mono `type.desktop-caption` |
| Overview: bar | 8 under the head line, full width, 8 high; 20 under the key-value grid | lit `color.hue-teal` | |
| Files header: stack | right end of the page header, right-aligned, gap 8, padding 4 top: value line, then a 200 x 8 bar | as above, value "12.4 of 29.7 GB used" | Geist Mono `type.desktop-caption` |

Sizes: used = `sd_total` - `sd_free` (bytes, from `status.link.device.status`), shown in GB as bytes / 10^9 with one
decimal, total likewise. The storage hue is teal, the Files section's hue.

## Tokens used

`color.track`, `color.accent`, `color.muted`, `color.text`, `color.warn`, `color.hue-teal`, `hue`, `hue.edge`,
`radius.badge`, `size.desktop-segment-gap`, `type.desktop-caption`, `type.mono-s` (tracking only), `weight.medium`,
`space.1`, `space.2`, `space.5`.

## States

| State | What changes | Tokens |
|---|---|---|
| Live | as above | |
| Value changes | segmented: only changed segments repaint, no tween; solid: the fill width jumps | |
| Idle (queued, waiting for the keyboard) | lit parts in muted | `color.muted` |
| Stale (stat cards) | lit parts in muted, as in [Stat card](stat-card.md) | `color.muted` |
| Absent or unknown (the keyboard sent no status) | track only; value "—" (U+2014) | `color.muted` |
| No SD card (`sd_total` 0) | track only; value "No SD card" | `color.muted` |
| Almost full (under 5 % free) | the value line adds an 8 px warn dot and "almost full" after the value | `color.warn` |
| No keyboard | the storage bar is not shown (its panel shows the page's no-keyboard state) | |
| Hover, focus-visible, pressed, disabled | none: a bar is not a control (the slider adds a thumb, `slider.md`) | |

## Behaviour

* Not focusable, no pointer target.
* Segmented bars quantise: round(fraction x 24), so a small change often repaints nothing. Readouts beside a bar keep
  the exact value.
* Storage updates with `status` (the service refreshes it about every 10 s; the app polls every 5 s).
* No animation in any form; `prefers-reduced-motion` changes nothing.

## Accessibility

* A bar is `role="meter"` (`role="progressbar"` in a transfer row) with `aria-valuemin` 0, `aria-valuemax` 100 and
  `aria-valuenow`; the storage bar's `aria-valuetext` is "12.4 of 29.7 GB used". Bars inside a component that already
  says the value in words are `aria-hidden`.
* Lit segments are large shapes; every hue passes 3:1 on `color.surface` by theme validation. `color.track` has no
  contrast rule; the value text carries the meaning.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `bar-style` | segmented (24 segments, gap 3) or solid (exact fraction) |
| `radius` | solid bar and fill corners through `radius.badge`, capped at half the height; segments stay square |
| `tile-style` | inside a stat card only: track `hue.edge` (`tinted`) or `color.track` (`glyph`) |
| `typeface` | none: labels and values are mono |

## Do / Don't

* Do use 24 segments at every width; segments stretch, their count does not change.
* Do keep the exact number in text beside a quantised bar.
* Don't animate a bar between values.
* Don't colour a bar with a status colour to mean "nearly full"; add the word.

## Reference

`overview` (storage, teal, segmented), `files` (header storage stack, accent transfer bars, idle queued bar), `stats`
(6 px bars), `display-sleep` (slider bars). Slate renders show the solid form (`overview`).
