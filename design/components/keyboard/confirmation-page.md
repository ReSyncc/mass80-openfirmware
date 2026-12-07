# Confirmation page

## Purpose

A full page that asks before an action that cannot be undone or interrupts the keyboard, such as Restart. It
replaces the screen; a pop-up over a dimmed screen would need a full-screen scrim, which costs too much.

## Anatomy

Screen positions. No header, no chip, no page indicator.

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Background | 0, 0, 480, 480 | `color.bg` | |
| Hero tile | 204, 64, 72, 72; corners `radius.tile` | `color.surface`, 1 px rim `color.line` | |
| Hero glyph | 28 px, centred on the tile | `color.text` | |
| Question | 16, 152, 448, 24, centred | `color.text` | `type.text-m` |
| Consequence | 16, 184, 448, 40 (two lines of 20), centred | `color.muted` | `type.mono-s`, uppercase, tracking 1 |
| Primary | 16, 264, 448, 64 (`button.md`) | `color.accent`, label `color.on-accent` | `type.text-m` |
| Secondary (optional) | 16, 336, 448, 64 | `color.surface-2`, rim `color.line`, label `color.text` | `type.text-m` |
| Cancel | 16, 408, 448, 56 (plain) | label `color.text-2` | `type.text-m` |

Without a secondary button the space from y 328 to 408 stays empty; Cancel never moves.

Example: `restart` glyph; "Restart keyboard?"; "THE SCREEN GOES DARK FOR A FEW SECONDS." / "YOUR SETTINGS ARE
KEPT."; "Restart"; "Restart in safe mode"; "Cancel". With one action: `download` glyph; "Enter flash mode?"; "THE
SCREEN STOPS SO FIRMWARE CAN BE INSTALLED." / "TO LEAVE, UNPLUG THE KEYBOARD AND PLUG IT IN."; "Enter flash mode";
"Cancel". Glyph names are the reference names in `assets/icons/map.json`.

Each consequence line fits the 448 px box on one line (47 characters at most in `type.mono-s`); a consequence is
two lines at most.

## Tokens used

`color.bg`, `color.surface`, `color.surface-2`, `color.line`, `color.raise`, `color.text`, `color.text-2`,
`color.muted`, `color.accent`, `color.on-accent`, `type.text-m`, `type.mono-s`, `radius.tile`, `space.2`,
`space.4`.

## States

| State | What changes | Tokens |
|---|---|---|
| Idle | as above | |
| Button pressed | the button's pressed look (`button.md`) | `color.raise`, `color.text` |
| Acting | after the primary: the action runs (Restart: the screen goes dark) | |
| Cancelled | back to the page it came from, unchanged | |
| No computer | no change: confirmations work without a computer | |
| Dimmed | no change; the first touch only wakes | |

## Behaviour

* Opened from a row with a chevron; it is a sub-page: a swipe does nothing, and Cancel is the way back.
* Each button acts on release inside.
* The question names the verb and ends with "?"; the primary button repeats the verb.

## Variants by theme switch

`radius` changes the hero and button corners; `typeface` the question and button labels. `tile-style` and
`bar-style` do not apply.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Open, cancel | 230,400 px (100 %), one-off full repaint | on tap |
| Button press or release | 448 x 64 = 28,672 px (12.4 %) or 448 x 56 = 25,088 px (10.9 %) | on touch |

## Do / Don't

* Do keep Cancel at the bottom, in the same place on every confirmation.
* Don't use a confirmation for something that can be undone.
* Don't add a third full-width button. A further choice gets its own row and its own confirmation (Enter flash
  mode on About).

## Reference

`restart` (two actions), `flash-confirm` (one action).
