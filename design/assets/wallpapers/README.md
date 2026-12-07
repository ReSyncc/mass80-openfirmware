# Wallpapers

The starter set for the Home screen (SPEC 6.7): six original 480 x 480 wallpapers, one paired with each built-in
theme plus one free choice. Each `<id>.svg` is the source and `<id>.png` a straight render of it. `wallpapers.json`
lists them for the app (`id`, `name`, `file`, `suits`). `wallpapers-sheet.png` shows every wallpaper raw and, below
it, as Home would show it: darkened 40 %, snapped to RGB565 with a 4 x 4 dither, with the idle clock, date, chip
and page indicator drawn over it.

| Wallpaper | Suits | Idea |
|---|---|---|
| Contour | Graphite | A topographic sheet: stepped elevation tints, contour hairlines with a heavier index line every fifth level, the summit ring in amber. |
| Phase | Slate, Graphite | A moon in halftone: silver dots in seven fixed sizes shade a gibbous moon lit from the upper right. |
| Orbit | Midnight | A planet's limb lit in stepped rings, a faint dot grid of sky with a few stars on it, one blue moon on a hairline orbit. |
| Tide | Ember | A coral sun on the horizon over a dark sea beside a low headland; its reflection is a column of segmented dashes. |
| Fold | Paper | Graph paper folded into pleated peaks, flat grey faces swapping light and shade at each fold; the tallest tip is folded down to show the orange underside. |
| Lanes | Graphite, Midnight, Slate, Ember | The eight named hues as parallel lanes that run level under the date and bend away off the bottom edge. |

## Rules the set follows

* **No smooth gradients.** Every fill is flat; tone changes are visible steps (sky bands that narrow toward the
  horizon, stepped rings around a limb or a sun, hypsometric tints) or hard-edged halftone dots. Nothing can band
  on the 16-bit panel, and the computer's dither has nothing to do.
* **A calm field behind the text.** Structure sits in the lower third and at the edges. The clock box (y 140 to
  276), the date (y 288 to 308) and the chip (y 16 to 40) sit on flat or near-flat colour with no high-contrast
  edge, so there is nothing busy behind the digits and no hard shape where the static clock could leave a trace.
  The small clock and date of the widget layout (y 16 to 120) sit on the same calm field.
* **Designed brighter than they will look.** The computer darkens a wallpaper by about 40 % before sending it.
  After that processing, white text measures at least 9:1 against the brightest 2 % of the clock, date and chip
  boxes: Fold 9.6:1 (the lightest of the set), the other five 18:1 to 19:1. The text rule is 7:1.
* **One accent body each**, in the paired theme's accent: the amber summit ring, the silver moon, the blue moon,
  the coral sun, the orange fold. Lanes is the exception by design: it is the eight hues.
* **Line work is 1 px** (Contour's index lines 1.75 px, Lanes 3 px); no detail finer than that, so nothing turns
  to noise at 480 px.

Paper is a light theme, but Home over an image always uses the on-image set (white text), so Fold is the lightest
wallpaper of the set rather than a light one: Paper's cool greys and orange, kept dark enough for white text.

## Regenerating

The SVGs, PNGs, JSON and contact sheet are written by `design/tools/artwork.py` (geometry is computed; the one
pseudo-random choice, Tide's dash lengths, uses a fixed seed, so a re-run reproduces the same files). Rendering needs headless Chrome.

    .venv/bin/python design/tools/artwork.py --only wallpapers
