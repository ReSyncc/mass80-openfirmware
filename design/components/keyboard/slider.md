# Slider

## Purpose

A level set by dragging: a bar with a thumb. Two forms: the tall list row on Settings (Brightness), and the 56 px
touch band in the [Sound panel](sound-panel.md) (the output volume beside its mute button, and further slider rows
such as Screen brightness).

## Anatomy

**Settings row**, relative to the row, 448 x 104 (screen y 48 to 152 on Settings):

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Hairline | 0, 0, 448, 1 | `color.line` | |
| Icon tile | 0, 16, 40, 40 (`list-row.md`) | per `tile-style` | |
| Title | 56, 16, auto, 40 (line box 40) | `color.text` | `type.text-m` |
| Readout | right edge at 448, 16, auto, 40 (line box 40), "70%" | `color.text` | `type.mono-s`, tracking 1 |
| Bar | 0, 66, 448, 20; 24 segments (`bar.md`) | lit `hue` of the row, track `color.track` | |
| Thumb | drawn 12 x 36 at y 58: a 6 x 30 bar with a 3 px ring; corners `radius.badge` | bar `color.text`, ring `color.bg` | |

Thumb centre: segmented, the middle of the gap after the last lit segment (that segment's x1 + 2); solid, the fill
end. Clamped to x 6 to 442. At 70 % (17 segments) the centre is 318, so the thumb spans x 312 to 324.

**Touch band** (sound panel), relative to the band, w x 56: w is 348 beside the mute button (screen x 100 to 448,
y 188 to 244) and 360 in a slider row (row x 56 to 416).

| Part | Position and size | Colour, no image | Colour on an image | Type |
|---|---|---|---|---|
| Band (the touch area) | 0, 0, w, 56 | | | |
| Bar | 0, 18, w, 20, vertically centred (in a slider row 0, 22, so the thumb clears the title above); 24 segments or solid | lit `color.accent`, track `color.track`; muted: lit `color.off` | lit `color.accent`, track `image.track`; muted: lit `image.muted` | |
| Thumb | drawn 12 x 36, 8 above the bar's top (y 10; in a slider row y 14): a 6 x 30 bar with a 3 px ring | bar `color.text`, ring `color.surface` (the panel's fill) | bar `image.text`, ring `image.panel` | |

The thumb centre follows the same rule as on Settings, clamped to 6 px from each end of the bar. At 62 % on the
348 px bar the thumb spans band x 212 to 224 (screen 312 to 324).

## Tokens used

`color.line`, `color.text`, `color.track`, `color.bg`, `color.off`, `color.accent`, `color.surface`, `hue`,
`hue.fill`, `hue.edge`, `image.text`, `image.track`, `image.muted`, `image.panel`, `type.text-m`, `type.mono-s`,
`radius.badge`, `radius.control`, `space.4`, `size.touch-min`.

## States

| State | What changes | Tokens |
|---|---|---|
| Idle | as above | |
| Dragging | bar, thumb and readout follow the finger; no pressed fill | |
| Muted (volume only) | lit segments in off (on an image `image.muted`); the thumb stays at the remembered level | `color.off`, `image.muted` |
| Waiting for the computer (sound panel) | the dragged level stays shown up to 1 s after the last request; then the computer's echo places the thumb, or the thumb returns to the computer's value with the failed toast | |
| Disabled | lit segments and thumb in off; no target | `color.off` |
| Dimmed | not reachable: the screen wakes first | |

## Behaviour

* Settings: the target is the band from y 48 to 104 of the row (56 high), full width. Sound panel: the whole band,
  56 high, the bar's width.
* Touch down sets the value at the touch x; dragging updates it live: value = round((x - bar left) / bar width x
  100) percent, limited to the range of the setting. The bar quantises to 24 segments; the readout shows the exact
  percent.
* Settings Brightness: the backlight follows while dragging; on release the value is sent to the computer
  (`patterns/scope.md`).
* Sound panel: requests go to the computer at most every 100 ms while dragging and once on release; each is
  confirmed by the computer's echo (`sound-panel.md`).

## Variants by theme switch

| Switch | Effect |
|---|---|
| `bar-style` | segmented or solid; with solid the thumb sits on the fill end |
| `radius` | thumb corners and solid bar ends through `radius.badge` |
| `tile-style` | the Settings icon tile only |
| `typeface` | title only |

## Repaint cost

| Change | Area | How often |
|---|---|---|
| One drag step, Settings | changed segments (300 px each), old and new thumb (2 x 12 x 36 = 864 px), readout (about 40 x 20 = 800 px): about 2,000 px (0.9 %) | at the touch rate while dragging, about 30 per second |
| One drag step, sound panel | changed segments (about 220 px each), old and new thumb (864 px), value (64 x 36 = 2,304 px in `type.num-m`; 40 x 20 = 800 px in a slider row): about 3,400 px (1.5 %) | at the touch rate while dragging |
| Mute on or off | the bar, 348 x 20 = 6,960 px (3.0 %) | on the echo |
| At rest | nothing | |

## Do / Don't

* Do let the bar quantise while the readout stays exact.
* Do keep the thumb at the remembered level while muted.
* Don't animate the thumb to a new position.
* Don't use the 8 px stat bar for a control; a slider's bar is 20 px.

## Reference

`settings` (Brightness); `sound-panel`, `sound-panel-muted`, `sound-panel-rows` (volume and Screen brightness).
