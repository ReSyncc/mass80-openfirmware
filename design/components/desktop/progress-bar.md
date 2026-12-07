# Progress bar

## Purpose

The firmware update's progress: a line with the amount and the percentage over a 6 px bar, in the
[firmware update](../../screens/desktop/firmware-update.md) flow while the job reports `progress` (the installed
firmware read back in `checking`, then `writing` and `verifying`). The bar is the app's meter
([Bar and storage bar](storage-bar.md)) drawn in `color.accent`; unlike a meter it only ever moves forward.

## Anatomy

Width from its container: 472 in the flow's body.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Progress line | full width, one line: the amount at the left, the percentage at the right | | |
| Amount | "1.1 of 2.6 MB": `done` and `total` in MB (10^6 bytes, one decimal: a file size, so decimal, [Wording](../../foundations/wording.md)) | `color.muted` | Geist Mono `type.desktop-caption` |
| Percentage | "43%": floor(`done` / `total` x 100), no space before "%" | `color.text` | Geist Mono `type.desktop-body` |
| Bar | 8 under the line, full width, 6 high | track `color.track` | |
| Segmented form | 24 segments, gap `size.desktop-segment-gap` (3); at 472 wide a segment is 16.79; lit: the first round(fraction x 24) | lit `color.accent`; unlit `color.track` | |
| Solid form | one bar; corners `radius.badge` capped at half the height (6 high: 2, 3, 3); the fill from the left, width = the exact fraction, same corners | fill `color.accent`; track `color.track` | |

The fraction is `done` / `total` of `FwJob.progress` (bytes). The bar follows the theme's `bar-style`: segmented in
Graphite, as the storage bar is, solid in the solid themes. In the flow the line and the bar are pinned to the bottom
of the box, above the buttons when the state has any ([Firmware update](../../screens/desktop/firmware-update.md),
Layout).

## Tokens used

`color.accent`, `color.track`, `color.muted`, `color.text`, `radius.badge`, `size.desktop-segment-gap`,
`type.desktop-caption`, `type.desktop-body`, `space.2`.

## States

| State | What changes | Tokens |
|---|---|---|
| Running | as above | `color.accent` |
| A lower `done` within a stage | ignored: the bar and the numbers keep the highest value shown | |
| A new stage that reports progress (`checking`, `writing`, `verifying`) | the bar and the numbers start again at 0 | |
| Complete (`done` equals `total`) | every segment lit (solid: the full fill); "100%" | |
| No total (`total` 0) | track only; no percentage | `color.track` |
| No progress (`progress` null) | the line and the bar are not shown | |
| Hover, focus-visible, pressed, disabled | none: a progress bar is not a control | |

## Behaviour

* Not focusable, no pointer target.
* It follows the topic `fw`, which sends progress at most every 100 ms.
* It only ever moves forward within a stage. The segmented form quantises (round(fraction x 24)), so a small change
  often repaints nothing; the numbers in the line keep the exact value.
* No animation in either form: lit segments repaint, the solid fill jumps. `prefers-reduced-motion` changes nothing.

## Accessibility

* The bar is `role="progressbar"` with `aria-valuemin` 0, `aria-valuemax` 100, `aria-valuenow` the percentage and the
  percentage as its value text (`aria-valuetext` "43%"); it is named by the dialog's title ("Writing the firmware…").
  It is not announced on every change, as in a [transfer row](transfer-row.md).
* The line is plain text; the colour of the bar carries nothing the numbers do not say. `color.track` has no contrast
  rule; lit segments are large shapes.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `bar-style` | segmented (24 segments, gap 3) or solid (the exact fraction) |
| `radius` | the solid bar's corners through `radius.badge`, capped at 3 (half the height); segments stay square |
| `typeface` | none: the line is mono |
| `tile-style` | none |

## Do / Don't

* Do keep the exact numbers in the line beside the quantised bar.
* Do start again at 0 for a new stage rather than carry one stage's bar into the next.
* Don't move the bar backward within a stage.
* Don't animate between values, and don't add a spinner.
* Don't show a percentage before the total is known.

## Reference

`fw-writing` (43%, "1.1 of 2.6 MB", segmented, Graphite). The solid form is not rendered.
