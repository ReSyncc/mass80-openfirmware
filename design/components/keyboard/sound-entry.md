# Sound entry point

## Purpose

The way into the sound controls from Home: a speaker glyph at the top right that shows whether the computer's output
is muted, with a microphone glyph beside it while an app is using the microphone. A tap opens the
[Sound panel](sound-panel.md). Home only; the same place in the idle and the with-widgets layouts.

## Anatomy

Screen positions, in both Home layouts.

| Part | Position and size | Colour, no image | Colour on an image | Type |
|---|---|---|---|---|
| Touch target (not drawn) | 392, 10, 72, 56 | | | |
| Open box (panel open only) | 420, 16, 44, 44; corners `radius.control` | `color.surface-2` | `image.control` | |
| Speaker glyph | 428, 24, 28, 28 (centred on the box) | `volu` in `color.text-2`; muted: `volx` in `color.muted` | `volu` in `image.text`; muted: `volx` in `image.muted` | |
| Microphone glyph (only while an app uses the microphone) | 392, 28, 20, 20 (centred on the speaker, 8 px left of the box) | in use: `mic` in `color.warn`; in use and muted: `micoff` in `color.muted` | in use: `mic` in `image.hue-orange`; in use and muted: `micoff` in `image.muted` | |

* The box's top and right edges sit on the 16 px margin, so the open look stays inside the usable area. The speaker
  is therefore centred on y 38, 10 px below the centre of the idle chip row (y 16 to 40).
* The microphone glyph is part of the entry point, not a target of its own. It is not drawn when no app uses the
  microphone, whatever its mute state.
* Nothing else may enter x 384 to 464, y 10 to 66 (the target plus an 8 px gap). In the idle layout the chip is cut
  with "..." at 288 px wide (centred on x 240, it then ends at x 384). In the widget layout the compact clock's run
  ends before x 350 even for the widest time ("00:00": x 340 in Geist, 349 in Alexandria), 42 px clear of the
  target, and the date line starts at y 100.

## Tokens used

`color.text-2`, `color.muted`, `color.warn`, `color.surface-2`, `color.raise`, `color.text`, `image.text`,
`image.muted`, `image.hue-orange`, `image.control`, `image.track`, `radius.control`, `size.touch-min`.

## States

| State | What changes | Tokens |
|---|---|---|
| Output on | `volu` | `color.text-2` or `image.text` |
| Output muted | `volx` | `color.muted` or `image.muted` |
| Output with no volume control | as output on or muted; the glyph never shows a level | |
| Microphone in use | `mic` glyph appears | `color.warn` or `image.hue-orange` |
| Microphone in use and muted | `micoff` glyph | `color.muted` or `image.muted` |
| Microphone not in use, or no microphone | no microphone glyph | |
| Pressed (touch down on the target) | the box fills with the pressed fill and the speaker turns to text while held | `color.raise`, `color.text`; on an image `image.track`, `image.text` |
| Panel open | the box is filled; the glyphs keep their colours | `color.surface-2` or `image.control` |
| No computer (15 s, or never linked) | not drawn; Home shows its no-computer state | |
| Feature off for this computer, or the computer sends no sound state | not drawn | |
| Dimmed | no change; the first touch only wakes | |

## Behaviour

* The open box is part of the 72 x 56 target, not a target of its own. The pressed fill covers only the box
  (420, 16, 44 x 44); the microphone glyph left of it is not repainted and keeps its colour.
* Everything the entry point draws lies between y 16 and y 60, inside the Home text band the wallpaper darkening
  check covers; only the undrawn part of the target reaches y 10 and y 66. Nothing may be drawn above y 16 here.
* A tap (release inside the target) opens the sound panel; with the panel open, a tap closes it.
* Every glyph follows the computer's state, never the tap: the speaker changes when the computer reports the new mute
  state, the microphone glyph when it reports the microphone.
* The entry point is drawn over the Home background like the clock and the chip; it has no panel of its own.
* Home only: no other page shows it. The level bar (`level-bar.md`) reports changes on the other pages.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | the open box's corners through `radius.control` (3, 10, 14) |
| `tile-style`, `bar-style`, `typeface` | none |

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Speaker glyph (mute change) | the open box, 44 x 44 = 1,936 px (0.8 %) | when the computer reports a mute change |
| Microphone glyph appears, changes or leaves | 20 x 20 = 400 px (0.2 %) | when an app starts or stops using the microphone, or its mute changes |
| Press and release | the open box, 1,936 px (0.8 %) | on touch |
| Panel opens or closes | 230,400 px (100 %), one-off full repaint (`sound-panel.md`) | on tap |
| Entry point appears or leaves | 1,936 + 400 px, or part of Home's full repaint on a link change | rare |

## Do / Don't

* Do keep the entry point quiet: a glyph on the background, no fill unless the panel is open.
* Do show the microphone glyph only while it is in use, so its appearance means something.
* Don't draw a volume level in the entry point; the level lives in the panel and the level bar.
* Don't put anything else in the top right corner of Home.

## Reference

`home-sound-idle` (idle, microphone in use), `home-sound-widgets` (with the media widget, output muted), `sound-panel`,
`sound-panel-muted`, `sound-panel-rows`, `sound-panel-fixed` (the open box).
