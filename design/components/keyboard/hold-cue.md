# Hold cue

## Purpose

Shows that a finger held still on Home, in the first seconds after start-up, is about to restart the keyboard in
safe mode (the home hold, `docs/contracts/safemode/` trigger 5). It lets a person who wants safe mode see that the
hold is working, and a person whose hand is only resting on the screen see what is about to happen and lift it.
It is an overlay on Home and never takes touches.

## Anatomy

Screen positions. The toast's body (`toast.md`), at the top of the screen instead of the bottom: the hand that is
holding covers the bottom.

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Body | 16, 16, 448, 56; corners `radius.control`; opaque | `color.surface-2`, 1 px rim `color.line` | |
| Text "Keep holding to restart in safe mode" | 32, 24, up to 416, 24 (339 px wide) | `color.text` | `type.text-m` |
| Bar | 32, 56, 416, 6; 8 segments or solid (`bar.md`) | lit `color.accent`, track `color.track` | |

Padding 16 px at the sides, 8 px above the text, 8 px from the text to the bar, 10 px under the bar. No glyph.

## Timing

Times are from the moment the finger went down. The hold itself (3 s, 8 px, the 10 s window) is the firmware's
rule; the cue only shows it.

| Time held | What shows |
|---|---|
| 0 to 1 s | nothing: taps, swipes and ordinary presses never show the cue |
| 1 s (`motion.hold-cue`) | the cue appears in one frame, 1 segment lit |
| every 250 ms after | one more segment (solid: one more eighth of the bar) |
| 2.75 s | all 8 lit |
| 3 s | the restart look "RESTARTING IN SAFE MODE" replaces the screen (`boot.md`); the safe-mode screen follows with the title "A finger was held on the home screen" |

## Tokens used

`color.surface-2`, `color.line`, `color.text`, `color.accent`, `color.track`, `type.text-m`, `radius.control`,
`radius.badge`, `space.2`, `space.4`, `motion.hold-cue`.

## States

| State | What changes | Tokens |
|---|---|---|
| Not shown | the hold is not counting: before 1 s, after the window, on any other page | |
| Shown | as above; the bar steps every 250 ms | `motion.hold-cue` |
| Finger lifted, moved more than 8 px, or Home left | removed in one frame; Home is as it was | |
| Hold complete | the restart look replaces the screen | |
| On Home over an image | unchanged: opaque, theme tokens | |
| Dimmed, ambient or off | never shown: a touch on a dimmed or dark screen only wakes it and is not a hold | |

## Behaviour

* Shown only while the firmware is counting a hold: the finger went down on Home within about 10 s of Home first
  appearing after a start-up, and has stayed within 8 px. A press that began inside those 10 s is counted to its end,
  so the cue can still be showing a little after them. Outside that time nothing on Home hints at the hold.
* Not shown when the firmware does not count the press: while a full-screen page covers Home, while the sound panel
  is open, during a refresh pass, and for the first press after "Start normally" out of a home-hold safe mode.
* It covers the chip, the sync bar, the sound entry point and the top of the compact clock while it shows. It never
  takes a touch; the finger that is down stays with Home, and nothing on Home acts on that press.
* A toast or the level bar may show at the bottom at the same time; they do not overlap the cue.
* The copy is the one exception to the safe-mode rule that no screen says how to enter safe mode: it appears only
  to a person who is already doing it, and it is how a resting hand learns to lift.

## Variants by theme switch

`radius`: `radius.control` (3, 10, 14). `typeface`: the text uses Geist or Alexandria. `bar-style`: segmented or
solid bar. `tile-style` does not apply.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Appear | 448 x 56 = 25,088 px (10.9 %) | once per counted hold of 1 s or more |
| Bar step | 416 x 6 = 2,496 px (1.1 %) | 4 per second, for at most 2 s |
| Leave | 448 x 56 = 25,088 px (10.9 %); Home underneath redraws | once |

## Do / Don't

* Do remove it the moment the hold stops counting.
* Don't show it before 1 s, and don't animate it in: it must never flicker on an ordinary press.
* Don't add a countdown number or a second line.
* Don't mention the hold anywhere else on Home.

## Reference

`home-hold-cue` (idle Home, 4 of 8 lit), `home-hold-cue-widgets` (with the media widget, 7 of 8 lit).
