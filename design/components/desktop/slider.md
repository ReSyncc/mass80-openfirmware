# Slider

## Purpose

A level set by dragging: Brightness and Dim level. It is the keyboard's slider at desktop size: an accent bar in
the theme's bar style with a bar-shaped thumb and an exact readout.

## Anatomy

Relative to the slider row, 32 high (`size.desktop-control`); gap 12 (`space.3`) between track and readout.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Track area | 0, 12, width - 52, 8 (Brightness 348 wide in a 400 px panel body) | | |
| Bar | the track area: 24 segments, 3 px gaps (`size.desktop-segment-gap`), or one solid bar ([Bar and storage bar](storage-bar.md)); Dim level: 12 segments, 180 px row | lit `color.accent`, unlit `color.track` | |
| Thumb | 12 x 26 at y 3 (9 above the bar top): a 6 x 20 bar inside a 3 px ring; corners min(`radius.badge`, 5): 2/5/5 | bar `color.text`, ring `color.surface` (the panel colour) | |
| Thumb position | centred on the fill end: segmented, the boundary after the last lit segment (round(value x n) / n of the track); solid, the exact fraction | | |
| Readout | right-aligned, at least 40 wide, vertically centred, "70%" | `color.text` | `type.desktop-body`, Geist Mono |

## Tokens used

`color.accent`, `color.track`, `color.text`, `color.surface`, `color.muted`, `color.off`, `radius.badge`,
`size.desktop-control`, `size.desktop-segment-gap`, `space.3`, `type.desktop-body`, `motion.desktop-hover`,
`motion.desktop-ease-enter`, `motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above | |
| Hover (track or thumb) | no fill change: the thumb is already the strongest colour; the pointer becomes a hand over the 32 px row | |
| Focus-visible | 2 px accent ring, 2 px gap, around the 12 x 26 thumb; corners thumb radius + 2 | `color.accent` |
| Dragging | bar, thumb and readout follow the pointer; the bar quantises, the readout stays exact | |
| Disabled | lit segments and thumb bar off; readout muted (it must stay readable); no target | `color.off`, `color.muted` |
| Loading (value not read yet) | thumb hidden, bar all unlit, readout "—" in muted | `color.track`, `color.muted` |
| Error (the service refused) | thumb and readout return to the last confirmed value; a toast says why | |

## Behaviour

* Keyboard: one tab stop on the thumb. Left or Down -1, Right or Up +1, Page Down and Page Up -10 and +10, Home
  and End the minimum and maximum. Values are whole percent within the setting's range (Brightness 0 to 100, Dim
  level 1 to 100).
* Pointer: a press anywhere on the 32 px row sets the value at that x and starts a drag; the drag continues
  outside the row until release.
* Sending: while dragging, the value is sent 250 ms after the last change (Brightness, as `settings.set` does
  today) and once more on release; policy values (Dim level) go through the page's debounced save (500 ms).
* The thumb never animates to a new position; it jumps with the value, as on the keyboard.
* No transitions apply; reduced motion changes nothing.

## Accessibility

* `role="slider"` (a native range input) with `aria-valuemin`, `aria-valuemax`, `aria-valuenow` and
  `aria-valuetext` "70 percent"; named by its panel or row label ("Brightness", "Dim level").
* Heard: "Brightness, 70 percent, slider".
* The readout is `aria-hidden`; the value text carries it.
* Contrast: the thumb bar is `color.text` on its `color.surface` ring; the lit bar is a large shape (3:1 class).

## Variants by theme switch

| Switch | Effect |
|---|---|
| `bar-style` | segmented bar or one solid bar; with solid the thumb sits on the exact fill end and the bar ends round to min(`radius.badge`, 4) |
| `radius` | thumb corners 2/5/5 and solid bar ends |
| `tile-style`, `typeface` | none (the readout is mono) |

## Do / Don't

* Do let the bar quantise while the readout stays exact.
* Do draw the thumb ring in the colour of the surface it sits on.
* Don't animate the thumb or the fill.
* Don't use a slider for a duration; use a [Stepper](stepper.md).

## Reference

`display-sleep` (Brightness 55 %, Dim level 15 % with 12 segments), `display-sleep-scope` (Brightness 70 %).
