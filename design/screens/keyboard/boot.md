# Start-up screen

## Purpose

Replaces the dark gap between power-on and Home. It shows for as long as start-up really takes, with no artificial
delay beyond a short minimum, and its ring shows the work actually done. It is not a page of the pager.

## Layout

Rectangles and the compiled-in fonts only. No SD card, images, icons or wallpaper; no header row, chip or page
indicator.

| Region | x | y | w | h |
|---|---|---|---|---|
| Background, `color.bg` | 0 | 0 | 480 | 480 |
| Boot ring (twelve 32 px segments) | 164 | 136 | 152 | 152 |
| Wordmark "MASS 80", centred | 16 | 316 | 448 | 24 |
| Stage line, centred (only when shown) | 16 | 404 | 448 | 20 |
| Second line, centred (long wait only) | 16 | 424 | 448 | 20 |
| Version "M80FW <version>", centred (not in the long-wait look) | 16 | 440 | 448 | 20 |

| Text | Colour | Type |
|---|---|---|
| Wordmark | `color.text`; `color.off` in the long-wait look | `type.mono-m`, uppercase, 4 px tracking (a literal used only by the wordmark); the run is centred on x 240 with no tracking after the last letter |
| Stage line | `color.muted` | `type.mono-s`, uppercase, tracking 1 |
| Second line | `color.off` | `type.mono-s`, uppercase, tracking 1 |
| Version | `color.off` | `type.mono-s`, uppercase, tracking 1 |

Colours are the tokens of the built-in theme whose id is stored on the keyboard, with its radius set; Graphite when
no id is stored or the id is not a built-in (a user theme is never used). Never the fixed colours: those are safe
mode's look, and the two screens must stay distinct.

## Components used

* [Boot ring](../../components/keyboard/boot-ring.md)

## Data shown and its source

| Data | Source |
|---|---|
| Stage started, stage completed, stage name | the firmware's start-up sequence |
| Theme | the stored built-in theme id, read before the SD card |
| Version | the firmware version string |

**Stages**, in order, each with the name shown when it is slow:

| Order | Id | Stage line |
|---|---|---|
| 1 | `display` | "STARTING THE SCREEN" |
| 2 | `storage` | "READING THE CARD" |
| 3 | `settings` | "LOADING SETTINGS" |
| 4 | `profile` | "LOADING PROFILE" |
| 5 | `screens` | "DRAWING THE SCREENS" |

The firmware may add stages; each needs a name of at most 30 characters, so "STILL STARTING: <name>" stays on one line
within 448 px.

## States

| State | What shows | Reference |
|---|---|---|
| Start | all segments unlit, segment 1 waiting; wordmark; version | `boot-start` |
| Progress | completed stages lit (`boot-ring.md`), the next segment waiting | `boot-progress` |
| Slow stage | after the current stage has run `motion.boot-stage-hint` (3 s), its name on the stage line; the line goes when the stage completes | `boot-slow` |
| Done | all twelve lit for `motion.boot-hold` (150 ms), then Home as a cut | `boot-done` |
| Long wait | total time past `motion.boot-long` (20 s): no segment in accent, one travelling segment in muted moving clockwise every `motion.boot-travel` (1 s); wordmark in off; stage line "STILL STARTING: <stage name>"; second line "FOR SAFE MODE: PLUG IN, THEN HOLD THE SCREEN"; no version | `boot-long` |
| Long wait ends | the stage completes after all: the ring returns to its progress look, the wordmark to text, the version returns; start-up continues | |
| Restart requested | after Restart is confirmed: all unlit, no waiting segment, stage line "RESTARTING" until the reset; the next start begins at `boot-start` | `boot-restart` |
| Restart in safe mode requested | as above with "RESTARTING IN SAFE MODE"; also when the home hold fires ([Hold cue](../../components/keyboard/hold-cue.md)) | |
| Flash mode requested | as above with "RESTARTING IN FLASH MODE", after "Enter flash mode" is confirmed or the app's "Restart in flash mode"; the flash mode screen follows the restart | `boot-restart-flash` |
| Start ends in safe mode | never announced here: decided before this screen is drawn, the safe-mode screen is shown first and this one is skipped; decided later, a cut to the safe-mode screen | `safe-mode` |

The sample stage in `boot-slow` ("READING THE CARD" with seven lit segments) is illustrative; with the five standard
stages the storage stage runs with two segments lit.

## Sequence and timing

1. The keyboard draws this screen first and turns the backlight on only once it is drawn.
2. Stages report as they start and complete; each completion lights segments by the fill rule.
3. The screen stays up at least `motion.boot-min` (500 ms) from the moment the backlight turns on, so it never
   flashes past.
4. When the last stage completes, all twelve segments stay lit for `motion.boot-hold` (150 ms); then Home appears
   as a cut, one full repaint, no fade, no slide. If the hold would end before the minimum time, the minimum wins.
5. The firmware's boot-loop protection (safe mode after failed starts) is separate and unchanged by this screen.

**Sleep and protection.** The start-up screen is exempt from pixel shift and from the page indicator. Touch does
nothing on it. The display does not dim or sleep while it shows. The long-wait look, with nothing bright held still,
is its protection against image retention.

## Repaint budget

| What changes | How often | Area px | % of 230,400 |
|---|---|---|---|
| First draw | once, before the backlight turns on | 230,400 | 100, one-off |
| One segment lit | on a stage completing | 1,024 per segment | 0.44 |
| Pulse of the waiting segment | every 500 ms | 1,024 | 0.44 |
| Stage line appears, changes or goes | on a slow stage, on completion | 448 x 20 = 8,960 | 3.9 |
| Switch to or from the long-wait look | once | ring 23,104 + wordmark run about 110 x 24 = 2,640 + lines y 404 to 460, 448 x 56 = 25,088: about 50,832 | 22.1 |
| Travelling step | every 1 s in the long-wait look | 2,048 | 0.89 |
| Restart look | once, from a confirmation page, the app or the home hold | 230,400 | 100, one-off |
| Hand-over to Home or to safe mode | once | 230,400 | 100, one-off full repaint |

## What the firmware must expose

* The ordered stage list with ids and names (table above), and a stage-started and a stage-completed signal to the
  screen for each.
* The stored built-in theme id, readable before the SD card (Graphite when absent or unknown).
* The firmware version string.
* The timings as the `UI_MOTION_BOOT_*` macros (`UI_MOTION_BOOT_MIN_MS`, `UI_MOTION_BOOT_HOLD_MS`,
  `UI_MOTION_BOOT_PULSE_MS`, `UI_MOTION_BOOT_STAGE_HINT_MS`, `UI_MOTION_BOOT_LONG_MS`, `UI_MOTION_BOOT_TRAVEL_MS`) and
  the sizes as the `UI_SIZE_BOOT_*` macros (`UI_SIZE_BOOT_SEGMENT`, `UI_SIZE_BOOT_GAP`, `UI_SIZE_BOOT_RING`) in
  `ui_tokens.h`.
* Backlight on only after this screen is drawn.

The long-wait line says "plug in, then hold": the touch controller does not report a finger that was already on
the glass when power arrived, only one put down just after.

## Open points

* Real start-up duration is unmeasured, so every timing above is provisional.
* Whether the profile stage waits for a computer: it should not. It loads a cached profile or the neutral profile
  and never waits on the link.
