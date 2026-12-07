# Stat card and core strip

## Purpose

The desktop form of the keyboard's stat: one measured value with its label, note and bar, in the same tile style and
bar style as the keyboard. The core strip shows per-core CPU load as small vertical bars.

## Anatomy

**Stat row** (`tile-style` `glyph`): rows between hairlines; padding 12 top and bottom (none above the first), 1 px
top hairline in `color.line` except on the first. 85 high (72 for the first). Positions relative to the content box.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Hue square | 0, 4, 8, 8 ([Icon tile](icon-tile.md)) | `hue` | |
| Label | 16, 0, auto, 16 | `color.muted` | Geist Mono `type.desktop-caption`, `weight.medium`, uppercase, tracking 1 (the tracking of `type.mono-s`) |
| Note | right edge, 0, auto, 16, for example "3.20 GHZ · 45°C" | `color.muted` | as the label |
| Value | 0, 20, auto, 28 | `color.text` | Geist Mono at the size of `type.desktop-title` (25), line box 28, tracking -0.5, `weight.medium` |
| Unit | 4 after the value (`space.1`), same baseline | `color.muted` | Geist Mono `type.desktop-body`, `weight.medium`, tracking 0 |
| Bar | 0, 54, full width, 6; 24 segments, gap `size.desktop-segment-gap` ([Storage bar](storage-bar.md)) | lit `hue`, track `color.track` | |

**Stat card** (`tile-style` `tinted`): cards 8 apart (`space.2`), padding 10 top and bottom, 16 left and right, no
rim, corners `radius.card` (4, 16, 24); 80 high. Same inner layout with these changes:

| Part | Change | Colour |
|---|---|---|
| Card | fill | `hue.fill` |
| Hue square | not drawn | |
| Label | starts at 0 | `hue` |
| Bar track | | `hue.edge` |

**Network** (two values, no bar): the value line is 12 below the top line and the bottom padding is 14, so the card
stays 80 high. Each block: a 20 px arrow glyph (`arrup`, `arrdn`) in that value's hue (up `color.hue-orange`, down
`color.hue-teal`), gap 8, value, unit. The first block starts at 0; the second starts at a fixed 144 from the
content's left edge, so a change in the first value never moves it.

**Core strip**: one column per core, equal widths, gap 12 (`space.3`); up to 16 per row, more wrap to a second row 12
below. Each column centred, gap 8 between parts.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Percent | 16 high, "31%" | `color.text` | Geist Mono `type.desktop-caption`, `weight.medium` |
| Vertical bar | 20 x 48: 10 segments of 3, gap 2, filled from the bottom; solid form one bar, fill height = fraction, corners `radius.badge` capped at 4 | lit: the CPU stat's hue (default `color.hue-blue`); track `color.track` | |
| Core number | 16 high, 1 to n | `color.muted` | Geist Mono `type.desktop-caption`, `weight.regular` |

Values have at most 4 characters ("12", "7.9", "100"). Units: percent from protocol tenths, memory in GB from MiB
(one decimal), network in B/s, KB/s, MB/s or GB/s, switched to stay within 4 characters.

## Tokens used

`color.line`, `color.text`, `color.muted`, `color.track`, `color.warn`, `color.hue-orange`, `color.hue-teal`,
`color.hue-blue`, `color.hue-neutral`, `hue`, `hue.fill`, `hue.edge`, `radius.card`, `radius.badge`,
`type.desktop-title`, `type.desktop-body`, `type.desktop-caption`, `type.mono-s` (tracking only), `weight.regular`,
`weight.medium`, `size.desktop-segment-gap`, `space.1`, `space.2`, `space.3`, `space.4`, `space.8`.

## States

| State | What changes | Tokens |
|---|---|---|
| Live | as in the anatomy | |
| Waiting for the first sample | value "—" (U+2014), unit hidden, track only, note "WAITING FOR DATA" | `color.muted`, `color.track` or `hue.edge` |
| Stale (no sample for 3 s) | last value, unit and arrows in muted; the bar keeps its lit count, lit in muted; the note becomes an 8 px warn dot, gap 8, "NO DATA <n> S" | `color.muted`, `color.warn` |
| Absent (a requested key missing from a fresh sample) | value "—" in muted, unit hidden, track only, note "NOT AVAILABLE"; the label stays | `color.muted` |
| Part of the note absent | the missing part reads "—": "TEMP —" | `color.muted` |
| No keyboard | stats flow only while a keyboard is linked; the page shows its no-keyboard state instead of the cards | |
| Hover, focus-visible, pressed, disabled | none: a stat is not a control | |

The core strip follows the same rules: stale bars and percents in muted, an absent `cpu_cores` replaces the strip with
"Per-core values are not available on this computer." in `color.muted`.

## Behaviour

* Not focusable, no pointer target.
* Values come from the `stats` notification (protocol units: percent and temperature x10, MiB, bytes/s); a key the
  keyboard did not request (`stats_stream.keys`) is not shown at all, which is different from absent.
* An update repaints the value and the changed segments only; nothing tweens. The stale counter ticks once a second.
* Recovery is automatic with the next sample.

## Accessibility

* Each card is a `group` named by its label; it reads "CPU, 12 percent, 3.20 gigahertz, 45 degrees". Values are not a
  live region (one update per second is too chatty); the page offers the numbers on demand.
* Stale reads "CPU, no data for 12 seconds, last 12 percent"; absent reads "GPU temperature, not available".
* The core strip is a `list` of "Core 1, 31 percent".
* `color.text` passes 7:1 on `color.surface`; the tinted label (`hue` on `hue.fill`) is checked only at the 3:1 hue
  rule, as on the keyboard (`foundations/colour.md`, open point).

## Variants by theme switch

| Switch | Effect |
|---|---|
| `tile-style` | `glyph`: rows with hue squares and `color.track`; `tinted`: cards in `hue.fill`, label `hue`, track `hue.edge` |
| `bar-style` | segmented (24, gap 3) or one solid bar of the exact fraction; core bars likewise |
| `radius` | card corners `radius.card`; solid bar ends `radius.badge` capped at half the bar height |
| `typeface` | none: every part is mono |

## Do / Don't

* Do keep the label, the height and the track in every state.
* Do show "—" for a value the computer says does not exist; never 0.
* Don't use `color.warn` or `color.error` for a value; the warn dot belongs to the stale note.
* Don't let the second network value move when the first changes.

## Reference

`stats` (Graphite, `tinted` cards, segmented bars, core strip). `glyph` rows and solid bars appear when the page is
rendered in Slate (not in the committed renders). Stale, absent and waiting states are not rendered.
