# Flash mode screen

## Purpose

The one screen of flash mode: it says the keyboard is waiting for the flashing tool and how to get back. It is
shown after "Enter flash mode" is confirmed in Settings → Keyboard → About, after "Flash mode" on the safe-mode
screen (in place, with no restart), and after the app's "Restart in flash mode". It speaks the safe-mode screen's
language: fixed colours and the compiled-in face only; it never reads a theme, an image or an icon.

## Anatomy

Screen positions. Everything is left-aligned at x 16. Square corners everywhere, no icons.

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Background | 0, 0, 480, 480 | `fixed.bg` | |
| Label "FLASH MODE" | 16, 16, auto, 24 (line box 24) | `fixed.text` | `type.mono-s`, uppercase, tracking 1, Geist Mono |
| Version | right edge at 464, 16, auto, 24, "M80FW 0.4.1" | `fixed.muted` | `type.mono-s`, uppercase, tracking 1 |
| Title | 16, 276, up to 448, 24 | `fixed.text` | `type.text-m`, Geist |
| Line 1: the state the keyboard is in | 16, 308, up to 448, 20 | `fixed.muted` | `type.text-s`, Geist |
| Line 2 | 16, 328, up to 448, 20 | `fixed.muted` | `type.text-s`, Geist |
| Line 3 | 16, 348, up to 448, 20 | `fixed.muted` | `type.text-s`, Geist |
| Button "Leave flash mode" (only in the form with a button) | 16, 392, 448, 72; a 2 px outline drawn inside the box; no fill | outline and label `fixed.text` | `type.text-m`; label at x 40 (24 px padding), vertically centred |

Spacing as on the safe-mode screen: 8 px from the title (box ends at 300) to line 1; the three 20 px line boxes
touch; 24 px from line 3 (ends at 368) to the button. The button's box is the lower safe-mode button's box. In the
form without a button nothing moves: y 392 to 464 stays empty.

## Forms

The firmware hands the USB connector to the chip's own console and keeps running, showing this screen. It picks
one of two forms when it enters flash mode:

| Form | When | Reference |
|---|---|---|
| With the button | touch works | `flash-mode` |
| Without the button | touch does not work (for example in safe mode with no touch controller found) | `flash-mode-plain` |

When the flashing tool then takes the chip, the firmware stops and the display is no longer driven: the screen
goes dark or keeps its last picture until the tool finishes and restarts the keyboard, or until the keyboard is
unplugged and plugged in again. The confirmation page's consequence line ("THE SCREEN STOPS SO FIRMWARE CAN BE
INSTALLED.") covers both.

## Copy

| Part | With the button | Without the button |
|---|---|---|
| Title | "Ready to install firmware" | the same |
| Line 1 | "USB is in flashing mode: the flashing tool can connect." | the same |
| Line 2 | "Leave flash mode restarts the keyboard normally." | "The screen stays like this until the keyboard restarts." |
| Line 3 | "Unplugging the keyboard and plugging it in does the same." | "To leave, unplug the keyboard and plug it in again." |

Rules, as for safe mode:

* Drawable with no SD card and no theme: only the compiled-in fonts (`type.mono-s`, `type.text-s`, `type.text-m`
  in Geist; never the Alexandria face), the fixed colours and rectangles.
* One idea per line; each string fits on one line in 448 px and never wraps. Measured in Geist at weight 500: the
  lines in `type.text-s` (14 px) are Line 1 357.3 px; with the button Line 2 321.5 and Line 3 383.2 (the longest);
  without it Line 2 343.9 and Line 3 324.5. In `type.text-m` (20 px) the title is 233.3 px and the button's label
  164.6 (it starts at x 40, so it has 400).
* Latin-1 only.
* The copy says what the keyboard is doing and how to leave. It never tells the user to remove the M-Panel.
* Line 1 is the same sentence the safe-mode screen uses for a USB port in flashing mode.

## Tokens used

`fixed.bg`, `fixed.text`, `fixed.muted`, `type.mono-s`, `type.text-m`, `type.text-s`, `space.2`, `space.6`.

## States

| State | What changes | Tokens |
|---|---|---|
| Idle | as above | |
| Button pressed | fill `fixed.text`, label `fixed.bg` (inverted), while held | `fixed.text`, `fixed.bg` |
| Leave flash mode chosen | the keyboard restarts normally; the start-up screen follows | |
| The flashing tool takes the chip | the firmware no longer runs: the screen goes dark or keeps its last picture until the tool restarts the keyboard | |
| No computer | no change: flash mode does not need the service or a linked computer | |
| No display or touch | not shown; flash mode still works over USB | |

## Behaviour

* Target: the button, 448 x 72. It acts on release inside. Nothing else on the screen takes a touch.
* The screen never dims, sleeps or shows the ambient clock, like safe mode: a dark screen here would read as a
  keyboard that has hung.
* No pager, navigation strip, toast, chip or level bar is drawn over it.
* Typeface is always Geist and corners are always square, whatever theme was active before.

## Variants by theme switch

None. Flash mode ignores the theme.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Show | 230,400 px (100 %), one-off | once |
| Button press or release | 448 x 72 = 32,256 px (14.0 %) | on touch |

## Do / Don't

* Do keep the screen readable with no theme, no images and no icon font.
* Do keep each line to one line; shorten the words rather than wrap.
* Don't draw the button unless a touch on it really restarts the keyboard.
* Don't add a second action, a progress display or any setting: the firmware cannot see the flashing tool's
  progress.

## Reference

`flash-mode` (with the button), `flash-mode-plain` (without).

## Open points

* For later, when the firmware next changes this screen (the app's firmware update changes nothing on the keyboard
  in its first version): one more line, "Keep the keyboard plugged in while the computer writes." It is 371.6 px in
  `type.text-s` (Geist 14, weight 500), so it fits the 448 px on one line, and it is Latin-1. While the computer
  writes, the firmware no longer drives the display, so the line must be on the screen before the flashing tool
  takes the chip; the app carries the progress ([Firmware update](../../screens/desktop/firmware-update.md)). Which
  line it joins or replaces is not decided: lines 1 to 3 fill y 308 to 368, and the form with the button has no
  free line above the button.
