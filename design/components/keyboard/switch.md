# Switch

## Purpose

An on or off setting inside a list row, for example Keep awake. The whole row is its target.

## Anatomy

Relative to the switch; it sits at the right edge of its row, vertically centred (y 18 in a 72 px row).

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Track | 0, 0, 64, 36; corners `radius.control` | per state | |
| Track rim | 1 px inside the edge, off only | `color.line` | |
| Knob, off | 4, 4, 28, 28; corners `radius.control` minus 4 (never below 0) | `color.off` | |
| Knob, on | 32, 4, 28, 28 | `color.on-accent` | |

Knob corners: 0 (sharp), 6 (soft), 10 (round).

## Tokens used

`color.surface`, `color.surface-2`, `color.line`, `color.off`, `color.accent`, `color.on-accent`, `color.raise`,
`radius.control`, `space.1`.

## States

| State | Track | Knob | Tokens |
|---|---|---|---|
| Off | `color.surface-2`, 1 px rim `color.line` | left, `color.off` | |
| On | `color.accent`, no rim | right, `color.on-accent` | |
| Pressed | unchanged; the row shows its pressed fill (`list-row.md`) | unchanged | `color.raise` |
| Disabled | `color.surface`, rim `color.line` | left or right, `color.off` | |
| Dimmed | no change | | |

## Behaviour

* Target: the whole row. Toggles on release; the knob jumps, no slide.
* The change is sent to the computer at once (Keep awake is a power override). If the computer refuses it, the
  switch returns to its previous state and a toast says why.
* Keep awake turns itself off when its hour ends; the switch follows.

## Variants by theme switch

`radius` changes the track and knob corners. `tile-style`, `bar-style` and `typeface` do not apply.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Toggle | 64 x 36 = 2,304 px (1.0 %) | on release, or when the override ends |

## Do / Don't

* Do use a switch only for an immediate on or off.
* Don't use it for an action (use a pill) or a choice of more than two (use a sub-page).

## Reference

`settings` (Keep awake, off).
