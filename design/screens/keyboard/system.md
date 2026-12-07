# System screens

## Purpose

Screens that the system shows outside the normal pages: safe mode, flash mode, the ambient clock and the dimmed
state. Safe mode, flash mode and the ambient clock use fixed colours and never read a theme. Burn-in protection and its repaint cost are here too.
The start-up screen, which comes before Home and can hand over to safe mode, has its own spec: [boot.md](boot.md).

## Layout

**Safe mode.**

| Region | x | y | w | h |
|---|---|---|---|---|
| Background, `fixed.bg` | 0 | 0 | 480 | 480 |
| "SAFE MODE" label, version at the right | 16 | 16 | 448 | 24 |
| USB line: the state of the USB console | 16 | 48 | 448 | 20 |
| Title: the reason (varies by cause) | 16 | 196 | 448 | 24 |
| Line 1: the state the keyboard is in | 16 | 228 | 448 | 20 |
| Line 2: what Start normally does | 16 | 248 | 448 | 20 |
| Line 3: what Flash mode does | 16 | 268 | 448 | 20 |
| "Start normally" | 16 | 312 | 448 | 72 |
| "Flash mode" | 16 | 392 | 448 | 72 |

All left-aligned at x 16: 8 px from the title to line 1, 24 px from line 3 to the first button. The firmware
supplies the USB line and, for each cause, the title and the three lines, each on one line within 448 px; the copy
rules and the text for every cause are in [Safe mode screen](../../components/keyboard/safe-mode-screen.md).

**Flash mode.**

| Region | x | y | w | h |
|---|---|---|---|---|
| Background, `fixed.bg` | 0 | 0 | 480 | 480 |
| "FLASH MODE" label, version at the right | 16 | 16 | 448 | 24 |
| Title "Ready to install firmware" | 16 | 276 | 448 | 24 |
| Line 1: the state the keyboard is in | 16 | 308 | 448 | 20 |
| Line 2 | 16 | 328 | 448 | 20 |
| Line 3 | 16 | 348 | 448 | 20 |
| "Leave flash mode" (only when a touch can restart the keyboard) | 16 | 392 | 448 | 72 |

The safe-mode screen with one button: the same label row, type, spacing and button, the text block moved down to
sit above the one button, and no USB line. Shown after "Enter flash mode" is confirmed in Settings, Keyboard, About
([settings.md](settings.md)), after "Flash mode" on the safe-mode screen (in place) and after the app's "Restart in
flash mode". Forms and copy: [Flash mode screen](../../components/keyboard/flash-mode-screen.md).

**Ambient clock.**

| Region | x | y | w | h |
|---|---|---|---|---|
| Background, `fixed.bg` | 0 | 0 | 480 | 480 |
| Time block (moves every 30 s) | 16 to 256 | 16 to 386 | 208 | 78 |

**Dimmed.** The current page, unchanged, at 15 % backlight.

## Components used

* [Safe mode screen](../../components/keyboard/safe-mode-screen.md)
* [Flash mode screen](../../components/keyboard/flash-mode-screen.md)
* [Ambient clock](../../components/keyboard/ambient-clock.md)
* every page component, for the dimmed state

## Data shown and its source

| Data | Source |
|---|---|
| Safe mode title, three explanation lines, version | the firmware, per safe-mode cause, from the decision at start-up (`docs/contracts/safemode/`) |
| Safe mode USB line | the firmware: what this start did to put the USB console on the cable, and whether a computer has taken it up |
| Flash mode title, three lines, version | fixed strings in the firmware; the form with the button when touch works, the plain form when it does not |
| Display state (on, dim, ambient, off) | the power feature (`docs/contracts/power/`) |
| Ambient time | the keyboard's clock, set by the computer and kept across restarts; "--:--" until it is set |
| Pixel-shift offset | the protect component: 1 px every 60 s along a 7 x 7 spiral (plus or minus 3 px) |

## States

| State | What shows | Reference |
|---|---|---|
| Safe mode, boot loop | "The last 3 starts did not finish", the USB line, three lines, version, two buttons; never dims | `safe-mode` |
| Safe mode, M-Panel removed | "M-Panel removed", its three lines, the same buttons | `safe-mode-panel` |
| Safe mode, the home hold | "A finger was held on the home screen"; here no computer has taken the console up yet | `safe-mode-home-hold` |
| Safe mode, button pressed | button filled with `fixed.text`, label in `fixed.bg` | not rendered |
| Safe mode, Flash mode chosen | the flash mode screen in place, with no restart | `flash-mode` |
| Flash mode, with the button | "Ready to install firmware", three lines, "Leave flash mode"; never dims | `flash-mode` |
| Flash mode, without the button | the same screen, other lines 2 and 3, no button | `flash-mode-plain` |
| Flash mode, the flashing tool has the chip | dark, or the last picture, until the tool restarts the keyboard | not rendered |
| Ambient | dim time on black, moving every 30 s, time only | `ambient`, `ambient-2` (the date line shown there is removed) |
| Ambient, time unknown | "--:--" in the same block | `ambient-unknown` |
| Dimmed | the page as it was at 15 % backlight; layout and colours do not change; reduced motion applies (no toast slide) | every `-dim` render |
| Waking | the first touch while dimmed, ambient or off wakes and is not delivered | |
| Off | nothing drawn; rendering is paused | |

**Reduced motion.** While the display is dimmed, or while the keyboard is busy (a sync or file transfer is
running), every animation uses its instant form. Today that is only the toast slide.

## Repaint budget

| What changes | How often | Area px | % of 230,400 |
|---|---|---|---|
| Safe mode shown | once at start-up | 230,400 | 100, one-off |
| Safe mode button press or release | on touch | 32,256 | 14.0 |
| Safe mode USB line | when a computer takes the console up | 8,960 | 3.9 |
| Flash mode shown | once, after the confirmation or the safe-mode button | 230,400 | 100, one-off |
| Flash mode button press or release | on touch | 32,256 | 14.0 |
| Ambient minute change, the whole 208 x 78 block (proportional figures) | 1 per minute | 16,224 | 7.0 |
| Ambient move | every 30 s | 32,448 | 14.1 |
| Enter or leave ambient | on the display state change | 230,400 | 100, one-off |
| Dim or undim | on the display state change | 0 (backlight only) | 0 |
| Pixel-shift step | every 60 s while lit | 230,400 | 100, one-off full repaint |
| Clear ghosting (refresh pass) | on request, or before the display turns off | 12 phases of 230,400 in 1.5 s | 100 per phase |

The pixel-shift step is the only regular full repaint: once a minute on every page.

## Open points

* Flash mode: a keyboard left in flash mode for hours shows the same picture throughout; Clear ghosting removes
  any trace afterwards.
* The ambient drift rule (at least 48 px on each axis between positions) is a proposal; the power feature owns
  the move.
