# Safe mode screen

## Purpose

The one screen of safe mode: why the keyboard started there, whether its USB console is reachable, what each button
does, and the two buttons. It uses fixed colours and the compiled-in face only; it never reads a theme, an image or
an icon (`docs/contracts/safemode/`).

## Anatomy

Screen positions. Everything is left-aligned at x 16. Square corners everywhere, no icons.

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Background | 0, 0, 480, 480 | `fixed.bg` | |
| Label "SAFE MODE" | 16, 16, auto, 24 (line box 24) | `fixed.text` | `type.mono-s`, uppercase, tracking 1, Geist Mono |
| Version | right edge at 464, 16, auto, 24, "M80FW 0.4.1" | `fixed.muted` | `type.mono-s`, uppercase, tracking 1 |
| USB line: the state of the USB console | 16, 48, up to 448, 20 | `fixed.muted` | `type.text-s`, Geist |
| Title: the reason | 16, 196, up to 448, 24 | `fixed.text` | `type.text-m`, Geist |
| Line 1: the state the keyboard is in | 16, 228, up to 448, 20 | `fixed.muted` | `type.text-s`, Geist |
| Line 2: what Start normally does | 16, 248, up to 448, 20 | `fixed.muted` | `type.text-s`, Geist |
| Line 3: what Flash mode does | 16, 268, up to 448, 20 | `fixed.muted` | `type.text-s`, Geist |
| Button "Start normally" | 16, 312, 448, 72; a 2 px outline drawn inside the box; no fill | outline and label `fixed.text` | `type.text-m`; label at x 40 (24 px padding), vertically centred |
| Button "Flash mode" | 16, 392, 448, 72 | as above | as above |

Spacing: 8 px from the header row (ends at 40) to the USB line; 8 px from the title (box ends at 220) to line 1;
the three 20 px line boxes touch; 24 px from line 3 (ends at 288) to the first button. The message block sits
directly above the actions it explains; the USB line sits apart, under the header, because it is a reading for
whoever is repairing the keyboard and not part of the message.

## Copy

The firmware supplies the title and the three lines for each safe-mode cause, and the USB line. Rules:

* The screen must be drawable with no SD card and no theme: only the compiled-in fonts (`type.mono-s`,
  `type.text-s`, `type.text-m` in Geist; never the Alexandria face), the fixed colours and rectangles.
* Copy describes what the keyboard detected and what the two buttons do. It never tells the user how to enter
  safe mode, and never presents removing the M-Panel as a step: on some units a fitted panel cannot be detected.
  "M-Panel removed" appears only as a reason the firmware reports.
* The title states the reason in plain words, sentence case, no full stop.
* One idea per line, in this order: the state the keyboard is in, what Start normally does, what Flash mode does.
* Each string fits on one line in 448 px at its own size and never wraps: about 40 characters for the title in
  `type.text-m`, about 65 for a line in `type.text-s` (estimates; the 448 px width is the rule).
* Latin-1 only (the glyph set of both text tokens).

| Cause | Title | Line 1 | Line 2 |
|---|---|---|---|
| Boot loop, one failed start | "The last start did not finish" | "The keyboard stopped trying, so it can still be repaired." | "Start normally tries once more." |
| Boot loop, more | "The last 3 starts did not finish" (the count as the firmware saw it) | as above | as above |
| M-Panel removed | "M-Panel removed" | "USB is in flashing mode: the flashing tool can connect." | "Start normally restarts once without these checks." |
| Finger on the screen at start-up | "A finger was on the screen at start-up" | as M-Panel removed | "Start normally restarts once without these checks." |
| Finger held on Home (the home hold, [Hold cue](hold-cue.md)) | "A finger was held on the home screen" | as M-Panel removed | "Start normally restarts; a finger left on the screen is ignored." |
| Requested (the app, or Restart in safe mode in Settings) | "Asked to start in safe mode" | as M-Panel removed | "Start normally restarts once without the start-up checks." |
| A cause this firmware does not know | "Started in safe mode" | as M-Panel removed | "Start normally restarts once without the start-up checks." |

Line 3 is the same for every cause: "Flash mode gets the keyboard ready for the flashing tool."

The widest title is 354 px, the widest line 394 px.

**The USB line.** One sentence: where the USB console is and whether a computer has taken it up.

| What the start did | Text |
|---|---|
| Nothing: the console was already on the cable | "USB console: on the cable, host connected" |
| Took the cable back from the link port | "USB console: back on the cable after 1.0 s off, host connected" |
| Came through the full reset | "USB console: on the cable after a full reset, host connected" |

Each ends "host connected" or "no host yet", and the line changes in place when a computer takes the console up.
The time off the cable is in seconds with one decimal and has at most four characters ("1.0", "12.5"); 100 s or
more, which no real start takes, reads ">99". The widest text is 411 px.

**Ways in, for other documents.** The supported deliberate ways into safe mode are: plug the keyboard in, then put
a finger on the screen and keep it there until SAFE MODE appears; hold a finger still on Home for 3 s in the first
seconds after start-up ([Hold cue](hold-cue.md)); "Restart in safe mode" in Settings or in the app. A finger
already resting on the screen before the plug goes in is not seen, so no copy says "hold the screen while plugging
in".

## Tokens used

`fixed.bg`, `fixed.text`, `fixed.muted`, `type.mono-s`, `type.text-m`, `type.text-s`, `space.2`, `space.6`.

## States

| State | What changes | Tokens |
|---|---|---|
| Idle | as above, with the title and lines for the cause | |
| Button pressed | fill `fixed.text`, label `fixed.bg` (inverted), while held | `fixed.text`, `fixed.bg` |
| USB line changes | the line repaints in place when a computer takes the console up | |
| Start normally chosen | the keyboard restarts normally; the start-up screen follows, then Home | |
| Flash mode chosen | the [flash mode screen](flash-mode-screen.md) replaces this one in place: no restart, and the USB console stays as it is | |
| No display or touch | not shown; safe mode still works over USB | |

## Behaviour

* Targets: the two buttons, 448 x 72, 8 px apart. Each acts on release inside.
* Safe mode starts only the minimum, so nothing dims the screen and every touch acts.
* Typeface is always Geist and corners are always square, whatever theme was active before.

## Variants by theme switch

None. Safe mode ignores the theme.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Show | 230,400 px (100 %), one-off at start-up | once |
| Button press or release | 448 x 72 = 32,256 px (14.0 %) | on touch |
| USB line | 448 x 20 = 8,960 px (3.9 %) | when a computer takes the console up |
| To the flash mode screen | 230,400 px (100 %), one-off | on Flash mode |

## Do / Don't

* Do keep the screen readable with no theme, no images and no icon font.
* Do keep each explanation to one line; shorten the words rather than wrap.
* Do keep the USB line to plain facts; register names and reset codes belong in the log.
* Don't add a third action or any setting.

## Reference

`safe-mode` (boot loop), `safe-mode-panel` (M-Panel removed), `safe-mode-home-hold` (the home hold, no host yet).
