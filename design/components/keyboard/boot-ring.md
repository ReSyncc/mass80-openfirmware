# Boot ring

## Purpose

The mark of the start-up screen: a square ring of twelve segments that fills as start-up stages really finish. It is
drawn with rectangles only, before the SD card, images or icons are available.

## Anatomy

Twelve 32 px segments (`size.boot-segment`) on a 4 x 4 grid with 8 px gaps (`size.boot-gap`); the middle 2 x 2 is
empty. Ring box 152 x 152 (`size.boot-ring`) at screen x 164 to 316, y 136 to 288, centred on x 240. Columns start
at x 164, 204, 244, 284; rows at y 136, 176, 216, 256.

Segments are numbered clockwise from the top-left corner:

| Segment | x, y (screen) | Segment | x, y (screen) |
|---|---|---|---|
| 1 | 164, 136 | 7 | 284, 256 |
| 2 | 204, 136 | 8 | 244, 256 |
| 3 | 244, 136 | 9 | 204, 256 |
| 4 | 284, 136 | 10 | 164, 256 |
| 5 | 284, 176 | 11 | 164, 216 |
| 6 | 284, 216 | 12 | 164, 176 |

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Segment | 32 x 32 at the position above; corners `radius.badge` | per state | |

Colours come from the built-in theme whose id is stored on the keyboard (Graphite if none is stored or the id is
not a built-in), with its radius set. Never a user theme, never the fixed colours.

## Tokens used

`color.track`, `color.accent`, `color.off`, `color.muted`, `radius.badge`, `size.boot-segment`, `size.boot-gap`,
`size.boot-ring`, `motion.boot-pulse`, `motion.boot-travel`.

## States

| State | Segment colours | Tokens |
|---|---|---|
| Start | all unlit; segment 1 is the waiting segment | `color.track`, `color.off` |
| Progress | segments 1 to n lit; segment n + 1 is the waiting segment; the rest unlit | `color.accent`, `color.track`, `color.off` |
| Waiting segment | alternates unlit and off, switching every `motion.boot-pulse` (500 ms), a step change | `color.track`, `color.off` |
| Done | all twelve lit, no waiting segment | `color.accent` |
| Long wait | no segment in accent: all unlit except one travelling segment, which advances one position clockwise every `motion.boot-travel` (1 s) | `color.track`, `color.muted` |
| Restart requested | all unlit, no waiting segment | `color.track` |

**Fill rule.** With S stages in the start-up sequence, when stage k completes, segments 1 to round(12 x k / S) are
lit (halves rounded up). With the five standard stages that is 2, 5, 7, 10 and 12. Segments only ever go from
unlit to lit during a start. The waiting segment is always the one after the last lit segment.

## Behaviour

* Not a control. Touch does nothing.
* Progress is real: the ring shows completed stages reported by the firmware, never a timer.
* The pulse and the travelling segment are step changes, no easing. They are the only repeating changes on the
  start-up screen.
* Leaving the long-wait look (the stage completes after all): the ring returns to its progress look with the real
  lit count.

## Variants by theme switch

`radius`: segment corners `radius.badge` (2, 6, 8) of the stored built-in theme. `tile-style`, `bar-style` and
`typeface` do not apply.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| One segment lit | 32 x 32 = 1,024 px (0.44 %); a stage that lights three segments: 3,072 px (1.3 %) | on a stage completing |
| Pulse | the waiting segment, 1,024 px (0.44 %) | every 500 ms |
| Travelling step | the old and new segment, 2,048 px (0.89 %) | every 1 s in the long-wait look |
| Switch to or from the long-wait look | the ring box, 152 x 152 = 23,104 px (10.0 %) | once |

## Do / Don't

* Do light segments only when a stage really completes.
* Don't run a fake timer or move a segment backwards.
* Don't use a hue, a status colour or a fixed colour on the ring.

## Reference

`boot-start`, `boot-progress`, `boot-slow`, `boot-done`, `boot-long`, `boot-restart`; `boot-progress` and
`boot-done` also in Slate and Paper.
