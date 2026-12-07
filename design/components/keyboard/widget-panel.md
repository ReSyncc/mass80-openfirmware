# Widget panel

## Purpose

The container for Home widgets, in two sizes: large (220 high, the media widget) and strip (84 high). Panels stack
from y 132, 12 px apart, 448 wide.

## Anatomy

| Part | Position and size | Colour, no image | Colour on an image | Type |
|---|---|---|---|---|
| Large panel | x 16, w 448, h 220 (188 for media in the transport-only form); padding 16 on every side | `color.surface` | `image.panel` | |
| Strip panel | x 16, w 448, h 84; padding 12 top and bottom, 16 left and right | `color.surface` | `image.panel` | |
| Rim | 1 px inside the edge | `color.line` | `image.line` | |
| Corners | `radius.frame` | | | |

Order: media first, then strips in the order the computer sends them.

| Widgets | Screen y ranges |
|---|---|
| Media | 132-352 |
| Media, transport only | 132-320 |
| Media and a strip | 132-352, 364-448 |
| Media, transport only, and a strip | 132-320, 332-416 |
| One strip | 132-216 |
| Two strips | 132-216, 228-312 |
| Three strips | 132-216, 228-312, 324-408 |

A widget that would end below y 464 is not shown. The computer decides what to send.

The [Sound panel](sound-panel.md) is drawn with this anatomy (from y 132, 200 or 272 high) but is not a widget: while
it is open it replaces every widget, and they return when it closes.

## Tokens used

`color.surface`, `color.line`, `image.panel`, `image.line`, `radius.frame`, `space.3`, `space.4`.

## States

| State | What changes | Tokens |
|---|---|---|
| No image | flat surface panel with a hairline | `color.surface`, `color.line` |
| On an image | flat dark fill at fixed opacity with a light rim; reads as glass over the blurred image, needs no blur | `image.panel`, `image.line` |
| Appear or leave | Home switches between its idle and widget layouts | |
| Content update | only the content box changes; the panel is not redrawn | |
| Dimmed | no change | |

## Behaviour

* The panel is not a control; its content may contain controls (`media-widget.md`).
* It is drawn once when the widget appears. It never animates its opacity and is not redrawn each second.
* Where the layout is known in advance the computer may paint the panels into the image instead; the keyboard
  then draws only the content. The look is the same.

## Variants by theme switch

`radius`: `radius.frame` (4, 22, 30). `tile-style`, `bar-style` and `typeface` do not change the panel.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| First widget appears, last widget leaves, widget set changes | 230,400 px (100 %), one-off full repaint | on a media start or stop, a widget change |
| Content update | the content box only (see each widget) | per widget |

## Do / Don't

* Do keep strips at 84 whatever their content.
* Don't place a panel above y 132 or across the 16 px margins.
* Don't fade a panel in or out.

## Reference

`home-media`, `home-two`, `home-noart`, `home-transport`.
