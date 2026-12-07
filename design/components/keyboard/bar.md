# Bar

## Purpose

The segmented bar is the system's signature gauge; the solid bar is the alternative the theme switch `bar-style`
selects. Stats, media progress, the brightness slider, the sync indicator and theme-card previews use it.

## Anatomy

| Use | Width | Height | Segments | Lit | Track |
|---|---|---|---|---|---|
| Stat row (`glyph`) | 448 | 8 | 24 | `hue` | `color.track` |
| Stat card (`tinted`) | 416 | 8 | 24 | `hue` | `hue.edge` |
| Media progress | between the time boxes, about 317 | 8 | 24 | `color.accent` | `color.track`; on an image `image.track` |
| Brightness slider | 448 | 20 | 24 | `hue` of the row | `color.track` |
| Hold cue (`hold-cue.md`) | 416 | 6 | 8 | `color.accent` | `color.track` |
| Sync indicator | 160 | 6 | 10 | `color.accent` | `color.track`; on an image `image.track` |
| Theme-card preview | 72 | 6 | 4 | the card theme's `color.accent` | the card theme's `color.track` |

**Segmented.** Gap 4 (`space.1`), square ends. Segment k (from 0) of N in a bar W wide spans
x0 = floor(k x (W + 4) / N) to x1 = floor((k + 1) x (W + 4) / N) - 4, x0 included, x1 excluded. Widths differ by at
most 1 px and the last segment ends exactly at W. For W 448 and N 24, segments are 14 or 15 px.

**Solid.** A track the full width and a fill from x 0 to round(f x W). Both have corners `radius.badge`, capped at
half the height. A fill above 0 is at least as wide as the bar is high. f = 0 draws no fill.

## The 24-segment quantisation rule

f is the value over its full scale (CPU percent over 100, memory used over total, elapsed over duration,
brightness over 100).

1. lit = round(f x N), halves rounded up.
2. If f > 0, lit is at least 1. If f < 1, lit is at most N - 1.
3. Repaint only when lit changes.

Examples at N 24: 12 % lights 3; 31 % lights 7; 7.9 of 32 GB lights 6; 1:42 of 3:58 lights 10; 70 % lights 17.

## Tokens used

`hue`, `hue.edge`, `color.accent`, `color.track`, `color.muted`, `image.track`, `radius.badge`, `space.1`.

## States

| State | What changes | Tokens |
|---|---|---|
| Live | as above | |
| Stale | lit segments (solid: the fill) in muted; track unchanged | `color.muted` |
| Absent | no lit segment, no fill; the track stays | track token of the use |
| Unknown total (sync) | the bar is not drawn | |
| Dimmed | no change | |

## Behaviour

* Not a control. The slider adds touch (`slider.md`).
* A new value jumps to its quantised count. No tween, no glide, no loop.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `bar-style` | `segmented` or `solid`, as above. The component reads it; the caller never chooses |
| `radius` | solid ends only: `radius.badge` (2, 6, 8) capped at half the height, so an 8 px bar rounds at most 4. Segments stay square |
| `tile-style` | the stat track: `color.track` (`glyph`) or `hue.edge` (`tinted`) |
| `typeface` | none |

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Segmented step | each changed segment, at most 15 x h: 120 px at 8 high, 300 px at 20 high | when lit changes |
| Solid step | the span between old and new fill end plus h for the rounded end: (change + h) x h | when the fill px changes |
| Full redraw | W x h, for example 448 x 8 = 3,584 px (1.6 %) | state change (live, stale, absent) |

## Do / Don't

* Do quantise first, then decide whether anything needs repainting.
* Don't draw part of a segment, and don't round segment ends.
* Don't fill with a status colour; stale uses `color.muted`.
* Don't animate between values.

## Reference

`stats`, `stats-absent`, `home-media`, `home-two`, `settings`, `syncing`, `settings-theme`; the Slate boards for
the solid style.
