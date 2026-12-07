# Ambient clock

## Purpose

A dim, drifting time on black when the display is in its ambient state instead of off. It uses fixed colours and
never reads a theme. It is an overlay drawn by the power feature, not a pager page.

## Anatomy

Screen positions.

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Background | 0, 0, 480, 480 | `fixed.bg` | |
| Block | 208 x 78; samples at (56, 132) and (216, 268) | | |
| Time | centred in the block, line 78 | `fixed.ambient-clock` | `type.clock-s` (Geist 600, tracking -3), proportional figures |

Time only, no date. Like the Home clock it uses proportional figures, so the ink shifts a few px inside the fixed
208 px block as the digits change (`clock.md`). While the time is unknown it reads "--:--" (142 px) in the same
block, colour and movement.

## Tokens used

`fixed.bg`, `fixed.ambient-clock`, `type.clock-s`.

## States

| State | What changes | Tokens |
|---|---|---|
| Shown | display state ambient, backlight at the dim level | |
| Minute change | the whole block repaints once | |
| Move | the block jumps to a new position every 30 s | |
| Touch | the first touch wakes the keyboard and is not delivered; the UI returns | |
| 12 or 24 hour | the keyboard's own setting (`clock.md`) | |
| Time unknown (not set since the keyboard was last unplugged) | "--:--" in `fixed.ambient-clock`, same block and movement; it changes to the time when a computer sets it | `fixed.ambient-clock` |

## Behaviour

* Not a control.
* Every 30 s the block moves to a new position inside x 16 to 256 and y 16 to 386 (the block stays inside the
  16 px margins), at least 48 px from the previous position on each axis.
* The typeface is always Geist, whatever the theme says.

## Variants by theme switch

None. The ambient clock ignores the theme.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Minute change | the whole block, 208 x 78 = 16,224 px (7.0 %) | 1 per minute |
| Move | old and new block, 2 x 208 x 78 = 32,448 px (14.1 %) | every 30 s |
| Enter or leave ambient | 230,400 px (100 %), one-off | on the display state change |

## Do / Don't

* Do keep it dim: `fixed.ambient-clock`, never `fixed.text`.
* Don't show the date, the chip or any value.

## Reference

`ambient`, `ambient-2` (time only, no date), `ambient-unknown` (time unknown).
