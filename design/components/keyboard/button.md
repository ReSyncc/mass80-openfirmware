# Button

## Purpose

Plain (text only), pill (small, inside a row), and full-width primary and secondary buttons for confirmation
pages. Quick Actions buttons are tiles, not buttons (`tile.md`).

## Anatomy

| Kind | Size | Body | Label colour | Type |
|---|---|---|---|---|
| Primary | 448 x 64; corners `radius.tile` | `color.accent`, no rim | `color.on-accent` | `type.text-m`, centred |
| Secondary | 448 x 64; corners `radius.tile` | `color.surface-2`, 1 px rim `color.line` | `color.text` | `type.text-m`, centred |
| Plain | 448 x 56; corners `radius.tile` (seen only when pressed) | none | `color.text-2` | `type.text-m`, centred |
| Pill | label width + 32 (16 padding each side), 40 high; corners `radius.control` | `color.surface-2`, 1 px rim `color.line` | `color.text` | `type.mono-s`, uppercase, tracking 1 |

On a confirmation page the full-width buttons sit at x 16: primary y 264, secondary y 336, plain y 408. A pill sits
at the right edge of its row, vertically centred. Labels are one line, verb first ("Restart", "Sleep", "Run").

## Tokens used

`color.accent`, `color.on-accent`, `color.surface`, `color.surface-2`, `color.line`, `color.raise`, `color.text`,
`color.text-2`, `color.off`, `type.text-m`, `type.mono-s`, `radius.tile`, `radius.control`, `space.4`,
`size.touch-min`.

## States

| State | What changes | Tokens |
|---|---|---|
| Idle | as above | |
| Pressed (every kind) | fill raise, no rim, label in text, while held | `color.raise`, `color.text` |
| Disabled, primary | fill surface with a line rim, label in off | `color.surface`, `color.line`, `color.off` |
| Disabled, secondary, plain, pill | label in off; no pressed look | `color.off` |
| Dimmed | no change | |

## Behaviour

* Target: the body. A pill's hit area is 56 high, centred on the pill, and at least 56 wide.
* Acts on release inside; moving off before release cancels.
* One primary button per screen.

## Variants by theme switch

`radius`: `radius.tile` (4, 18, 28) for full-width buttons, `radius.control` (3, 10, 14) for pills. `typeface`:
full-width labels in Geist or Alexandria; pill labels stay mono. `tile-style` and `bar-style` do not apply.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Press or release, primary or secondary | 448 x 64 = 28,672 px (12.4 %) | on touch |
| Press or release, plain | 448 x 56 = 25,088 px (10.9 %) | on touch |
| Press or release, pill | about 80 x 40 = 3,200 px (1.4 %) | on touch |

## Do / Don't

* Do repeat the question's verb on the primary button.
* Don't use "OK" when a verb fits.
* Don't put two primary buttons on one screen.

## Reference

`restart` (primary, secondary, plain); `settings` ("Sleep" pill); `settings-about` ("Run" pill).
