# Switch and checkbox

## Purpose

The switch turns a setting on or off at once (Start at login, Wake on touch, Pixel shift, a plugin). The checkbox
is an option attached to an action that has not run yet (Plugins "Enable after install").

## Anatomy

**Switch**, at the right of its row, vertically centred.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Track | 0, 0, 36, 20; padding 2; corners min(`radius.desktop-control`, 10): 3/8/10 | per state | |
| Rim | 1 px inside the track edge | per state | |
| Knob | 14 x 14; off at x 3, on at x 19 (inside the rim and padding); corners 1/5/7 | per state | |
| Hit area | 44 x 32, centred on the track; the row's label also toggles it | none | |

**Checkbox**, before its label.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Box | 16 x 16; corners `radius.desktop-control` minus 4 (0/4/8) | per state | |
| Check glyph (`check`) | 12 px, centred | `color.on-accent` | |
| Label | 8 after the box (`space.2`), one line | `color.text-2` | `type.desktop-body`, `weight.regular` |
| Hit area | box and label together, at least 28 high | none | |

## Tokens used

`color.surface`, `color.surface-2`, `color.raise`, `color.line`, `color.off`, `color.accent`, `color.on-accent`,
`color.text`, `color.text-2`, `radius.desktop-control`, `size.desktop-control`, `size.desktop-control-s`, `space.2`,
`type.desktop-body`, `weight.regular`, `motion.desktop-hover`, `motion.desktop-ease-enter`,
`motion.desktop-ease-leave`.

## States

| State | Switch | Checkbox | Tokens |
|---|---|---|---|
| Off / unchecked | track surface-2, rim line, knob off at the left | box surface-2, rim line, no glyph | `color.surface-2`, `color.line`, `color.off` |
| On / checked | track and rim accent, knob on-accent at the right | box accent, no rim, check on-accent | `color.accent`, `color.on-accent` |
| Hover, off | track raise | box raise; label text | `color.raise`, `color.text` |
| Hover, on | no change (the accent has no step above) | no change; label text | `color.text` |
| Focus-visible | 2 px accent ring, 2 px gap, corners track radius + 2 | ring around the box | `color.accent` |
| Pressed | off: track raise; on: no change | box raise | `color.raise` |
| Disabled | track surface, rim line, knob off at its side (left off, right on) | box surface, rim line, check and label off | `color.surface`, `color.line`, `color.off` |
| Saving | no change; the page's save pill reports it | n/a | |
| Error (refused) | returns to the previous state; a toast or the field's error says why | n/a | |

## Behaviour

* Keyboard: one tab stop each; Space toggles (Enter also toggles a switch). Focus ring as above.
* Pointer: a click on the track, the knob or the row's label toggles on release.
* Switch: the change is sent at once (or through the page's debounced save) and the knob shows the requested state
  immediately; if the service refuses, it moves back and the reason is shown. The knob slides over
  `motion.desktop-hover` with `motion.desktop-ease-enter`; with reduced motion it jumps.
* Checkbox: changes nothing by itself; its value is read when its action runs.
* Colours change over `motion.desktop-hover` (`motion.desktop-ease-leave` when leaving hover); instant with reduced
  motion.

## Accessibility

* Switch: `role="switch"` with `aria-checked`, named by the row label, described by its caption. Heard: "Wake on
  touch, switch, on, The first touch only wakes the screen".
* Checkbox: a native checkbox. Heard: "Enable after install, checkbox, checked".
* State is shown by knob position and fill, not colour alone.
* Contrast: `color.on-accent` on `color.accent` is validated (4.5:1). The off knob is `color.off`, a mark, not text.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | track 3/8/10, knob 1/5/7, checkbox 0/4/8 |
| `typeface` | checkbox label only |
| `tile-style`, `bar-style` | none |

## Do / Don't

* Do use a switch for a setting that takes effect at once, a checkbox for an option of a pending action.
* Do label every switch through its row; never a bare switch.
* Don't use a switch for an action (use a [Button](button.md)) or for more than two values (use a
  [Segmented control](segmented-control.md)).
* Don't put two switches in one row.

## Reference

`overview` (Start at login), `display-sleep` (Wake on touch on, Always-on clock off), `stats` (shown on the
keyboard), `plugins` (enabled and disabled plugins; checkbox "Enable after install"). The reference CSS draws a
disabled knob in `color.line`; the spec is `color.off` (no page renders a disabled switch).
