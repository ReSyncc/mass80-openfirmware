# Settings

## Purpose

What is worth changing without the computer: brightness, sleep now, keep awake, theme, and the keyboard's own
settings, the same with every computer. Always the last page of the pager. The sub-pages are Theme and Keyboard;
under Keyboard, Screen off and About; under About, the two confirmations (Restart, Enter flash mode). Everything else
is on the desktop.

## Layout

**Settings (main).**

| Region | x | y | w | h |
|---|---|---|---|---|
| Header: "SETTINGS", chip | 16 | 16 | 448 | 24 |
| Brightness (slider row) | 16 | 48 | 448 | 104 |
| Sleep now ("Sleep" pill) | 16 | 152 | 448 | 72 |
| Keep awake ("FOR 1 HOUR", switch) | 16 | 224 | 448 | 72 |
| Theme (value, chevron) | 16 | 296 | 448 | 72 |
| Keyboard ("SAME ON EVERY COMPUTER", chevron) | 16 | 368 | 448 | 72 |
| Page indicator (when visible) | 196 | 460 | 88 | 4 |

The main page holds five rows and does not scroll. Keyboard has no value: what it holds does not fit one value.

**Theme (sub-page).**

| Region | x | y | w | h |
|---|---|---|---|---|
| Header: back "THEME", chip | 16 | 16 | 448 | 24 |
| Grid box (six slots, 2 x 3, gap 12) | 16 | 56 | 448 | 396 |
| Theme cards, two columns | 16 and 246 | 56, 192, 328 | 218 | 124 |
| Slot 6: hint card (up to five themes), sixth theme (exactly six) or More tile (more than six) | 246 | 328 | 218 | 124 |

Order: built-ins first in their fixed order (Graphite, Slate, Midnight, Ember, Paper), then user themes in the order
the computer sends them; at most 13 themes. Up to five themes: the themes, then the hint card "ADD MORE THEMES IN
THE APP". Exactly six: six cards, no hint card. More than six: five theme cards per page and the More tile in slot
6 ("MORE", "<page> OF <pages>"); the page with the current theme opens first; More shows the next page as a cut
and wraps from the last page to the first. No scrolling.

The ring goes on the card whose theme id equals the active theme's id. Only when no card has that id (for example an
older profile) does it fall back to the first card whose colours and switches equal the active table; if none
match, no card is ringed. Two themes can look identical, and a user who picks one must see that one ringed.

The page wears the active theme, like every other page: when a user theme is active, the background, header, ring
colour, More tile, hint card and radius set are drawn in that user theme's colours and switches. Each card still
previews its own theme. Details: [Theme card](../../components/keyboard/theme-card.md).

**Keyboard (sub-page).** The keyboard's own settings and its clock: the same with every computer, and they work with
none.

| Region | x | y | w | h |
|---|---|---|---|---|
| Header: back "KEYBOARD", chip | 16 | 16 | 448 | 24 |
| Time (detail: "10:41 · THU 12 NOV") | 16 | 48 | 448 | 32 |
| Clock (detail: "SYNCED 10:12") | 16 | 80 | 448 | 32 |
| Time zone (detail: "MST · UTC-07:00") | 16 | 112 | 448 | 32 |
| 24-hour time (switch; on = 24-hour) | 16 | 144 | 448 | 72 |
| Screen off ("WITHOUT A COMPUTER", value "30 MIN", chevron) | 16 | 216 | 448 | 72 |
| About (firmware version, chevron) | 16 | 288 | 448 | 72 |

The last row ends at y 360: one more 72 px row fits before the page is full.

| Row | Values |
|---|---|
| Time | 24-hour "10:41 · THU 12 NOV"; 12-hour "9:41 AM · THU 12 NOV"; time unknown "—" |
| Clock | "SYNCED 10:12" (the time of the last sync from a computer, in the 12 or 24 hour form: "SYNCED 9:12 AM"); "SYNCED 12 NOV" when the sync was not today; "KEPT SINCE RESTART" (the keyboard kept the time across a restart and no computer has synced it since); "NOT SET" |
| Time zone | "MST · UTC-07:00" (the zone's name only when the computer gives one of 3 to 6 letters); "UTC+05:30"; "UTC"; unknown "—" |
| Screen off | "5 MIN", "15 MIN", "30 MIN", "1 HOUR", "NEVER", or another value a computer set ("10 MIN") |

A detail value that is known is in `color.text`; "—" and "NOT SET" are in `color.muted`. The three details take no
touches. The time zone is read only: it is the computer's.

**Screen off (sub-page).** How long the screen stays on while no computer is connected: a choice of one among five.

| Region | x | y | w | h |
|---|---|---|---|---|
| Header: back "SCREEN OFF", chip | 16 | 16 | 448 | 24 |
| "After 5 minutes" (choice row) | 16 | 48 | 448 | 72 |
| "After 15 minutes" | 16 | 120 | 448 | 72 |
| "After 30 minutes" (the default) | 16 | 192 | 448 | 72 |
| "After 1 hour" | 16 | 264 | 448 | 72 |
| "Never" | 16 | 336 | 448 | 72 |
| Caption | 16 | 424 | 448 | 20 |

Choice rows ([List row](../../components/keyboard/list-row.md), kind Choice): the row in force shows the `check`
glyph at the right in `color.accent`; a tap on another row picks it on release and moves the check; a tap on the
row in force does nothing. Exactly one row is marked, or none. The caption is `type.mono-s`, uppercase, tracking 1,
`color.muted`: "APPLIES WHILE NO COMPUTER IS CONNECTED." (367 px). When a computer set a value that is not one of
the five, no row is marked and the caption names it, as the Keyboard row's value does: "NOW 10 MIN, SET FROM A
COMPUTER." (301 px; the longest the contract allows, "NOW 23 H 59 MIN, SET FROM A COMPUTER.", is 348 px).

These choice rows replace the firmware's interim five switch rows, one of them on.

**About (sub-page).** Under Keyboard; its back control returns to the Keyboard page.

| Region | x | y | w | h |
|---|---|---|---|---|
| Header: back "ABOUT", chip | 16 | 16 | 448 | 24 |
| Firmware ("m80fw 0.4.1") | 16 | 48 | 448 | 32 |
| Build (the build id, "116f812") | 16 | 80 | 448 | 32 |
| Built (the build date, "14 NOV 2026 09:32") | 16 | 112 | 448 | 32 |
| Keyboard ("MASS 80 · 7F3A") | 16 | 144 | 448 | 32 |
| Storage ("12.4 OF 29.7 GB") | 16 | 176 | 448 | 32 |
| Computer (dot and name) | 16 | 208 | 448 | 32 |
| Clear ghosting ("TAKES 2 SECONDS", "Run" pill) | 16 | 240 | 448 | 72 |
| Restart (chevron) | 16 | 312 | 448 | 72 |
| Enter flash mode ("TO INSTALL FIRMWARE", chevron) | 16 | 384 | 448 | 72 |

The six facts are detail rows ([List row](../../components/keyboard/list-row.md)): the key in small capitals, the
value at the right. They take no touches. The three rows that can be tapped keep the standard 72 px. The page is
full: the last row ends at y 456, and a further row needs a second page or a change to this layout.

**Restart (confirmation page).** Hero 204, 64, 72, 72 with the 28 px `restart` glyph; question y 152; consequence
y 184; "Restart" y 264; "Restart in safe mode" y 336; "Cancel" y 408 (all from x 16, 448 wide). See
[Confirmation page](../../components/keyboard/confirmation-page.md).

**Enter flash mode (confirmation page).** The same page with one action. Hero with the 28 px `download` glyph;
question "Enter flash mode?"; consequence "THE SCREEN STOPS SO FIRMWARE CAN BE INSTALLED." / "TO LEAVE, UNPLUG THE
KEYBOARD AND PLUG IT IN." (433 and 423 px of the 448 px box); primary "Enter flash mode" y 264; no secondary button
(y 328 to 408 stays empty); "Cancel" y 408. Flash mode is not a third button on the Restart page: a confirmation
page holds at most two actions and Cancel, and an action this rare should not sit one slip of the finger from
Restart. After the primary the keyboard shows the restart look ([boot.md](boot.md)) and restarts into the flash mode
screen ([system.md](system.md)).

Row icons (20 px, reference names from `assets/icons/map.json`) and hues:

| Row | Glyph | Hue |
|---|---|---|
| Brightness | `sun` | yellow |
| Sleep now | `moon` | purple |
| Keep awake | `awake` | orange |
| Theme | `theme` | pink |
| Keyboard | `kbd` | green |
| 24-hour time (Keyboard) | `clock` | teal |
| Screen off (Keyboard) | `moon` | purple |
| About (Keyboard) | `about` | blue |
| Clear ghosting (About) | `ghosting` | teal |
| Restart (About) | `restart` | red |
| Enter flash mode (About) | `download` | orange |

Chevrons are `chevr`; every sub-page header uses `back`. The check on a choice row is `check`. Screen off shares
`moon` with Sleep now: both turn the screen off, and they never sit on the same page.

## Components used

* [Screen scaffold](../../components/keyboard/screen-scaffold.md), [Chip](../../components/keyboard/chip.md)
* [List row](../../components/keyboard/list-row.md), [Slider](../../components/keyboard/slider.md),
  [Switch](../../components/keyboard/switch.md), [Button](../../components/keyboard/button.md)
* [Theme card](../../components/keyboard/theme-card.md)
* [Confirmation page](../../components/keyboard/confirmation-page.md)
* [Toast](../../components/keyboard/toast.md), [Page indicator](../../components/keyboard/page-indicator.md)

## Data shown and its source

| Data | Source; where a change goes |
|---|---|
| Brightness | the `brightness` setting on the keyboard; a change is reported to the computer for the active scope (`patterns/scope.md`) |
| Sleep now | sends the power override `sleep`; the display goes off |
| Keep awake | the power override `awake` for 1 hour; reported to the computer |
| Theme name, theme list | the resolved themes stored on the keyboard; a pick applies at once and is reported for the active scope; the computer's service stays the source of truth |
| Time, Clock, Time zone | the time and the zone come from the computer and are kept by the keyboard across restarts, not across unplugging; Clock says where the time stands (synced, kept since a restart, not set) |
| 24-hour time | the keyboard's own setting, the same with every computer; a change applies at once and is reported to a linked computer |
| Screen off | the keyboard's own setting (how long the screen stays on while no computer is connected), the same with every computer; a pick is reported to a linked computer, and a computer may set another value |
| Firmware | the running firmware version |
| Build | the build id of the running firmware, as the firmware reports it |
| Built | the build date and time of the running firmware: day, month in three capitals, year, 24-hour time |
| Keyboard | model name and keyboard id |
| Storage | SD card used and total |
| Computer | the link: name and state |
| Clear ghosting | runs the display refresh pass (12 full-screen phases of 125 ms) |
| Restart, Restart in safe mode | REBOOT, normal or `safe` |
| Enter flash mode | the keyboard enters flash mode by itself; no computer is needed and none is told first |

## States

| State | What shows | Reference |
|---|---|---|
| Main | as above | `settings` |
| Theme sub-page, up to five themes: cards and the hint card; the active theme's card ringed | Graphite active | `settings-theme` |
| Theme sub-page, exactly six themes: six cards, no hint card | | |
| Theme sub-page, more than six themes: five cards and the More tile; the page with the current theme first | Tide (a user theme) active: the page in Tide's colours and switches; page 2 of 3, five user themes, Tide ringed with its own round corners | `settings-theme-more` |
| Theme sub-page, active id matches no card | ring on the first card whose colours and switches equal the active table; none if no card matches | |
| More pressed | raise fill, content in text, while held | not rendered |
| Keyboard | the time synced today, 24-hour on, Screen off 30 minutes | `settings-keyboard` |
| Keyboard, nothing set (after unplugging, no computer since) | Time "—", Clock "NOT SET", Time zone "—", all three in muted; 24-hour off; Screen off "NEVER"; chip "NO COMPUTER" | `settings-keyboard-unset` |
| Keyboard, time kept across a restart | Clock "KEPT SINCE RESTART"; Time and Time zone as before the restart | |
| Screen off | "After 30 minutes" checked; the caption | `settings-screen-off` |
| Screen off, a value a computer set that is not one of the five | no row checked; caption "NOW 10 MIN, SET FROM A COMPUTER." | `settings-screen-off-custom` |
| Choice picked | the check moves to the picked row on release; the Keyboard row's value follows | not rendered |
| About | | `settings-about` |
| Restart confirmation | | `restart` |
| Enter flash mode confirmation | one action and Cancel | `flash-confirm` |
| Enter flash mode chosen | the restart look with "RESTARTING IN FLASH MODE" (`boot.md`), then the flash mode screen after the restart (`system.md`) | `boot-restart-flash`, `flash-mode` |
| Keep awake on | switch on; it turns off by itself after the hour | |
| Row pressed | raise fill on chevron, switch and choice rows | not rendered |
| No computer | chip "NO COMPUTER"; About, Computer reads "NO COMPUTER" with the off dot; brightness, sleep, keep awake, theme, restart and flash mode still work locally and are reported when a computer links; 24-hour time and Screen off work too and are the keyboard's own, so nothing is reported later (a computer reads them); Time zone shows the zone the last computer gave | |
| No SD card | About, Storage reads "NO CARD" | |
| Clear ghosting running | the refresh pass covers the screen for about 1.5 s, then the page returns | |
| Dimmed | unchanged at 15 % backlight | `settings-dim` |

## Repaint budget

| What changes | How often | Area px | % of 230,400 |
|---|---|---|---|
| Brightness drag step | about 30 per second while dragging | about 2,000 | 0.9 |
| Keep awake toggle | on release, at the end of the hour | 2,304 | 1.0 |
| 24-hour time toggle | on release | 2,304 | 1.0 |
| Time row (Keyboard) | 1 per minute | 14,336 | 6.2 |
| Choice picked (Screen off): the two check boxes | on release | 800 | 0.35 |
| Row press and release | on touch | 31,808 | 13.8 |
| Pill press and release | on touch | about 3,200 | 1.4 |
| Theme card press ring | on touch | about 4,248 | 1.8 |
| More tile press and release | on touch | 27,032 | 11.7 |
| Theme page change (More): the grid box with its 6 px ring margin, 460 x 408 | on release of More | 187,680 | 81.5, one cut |
| Theme applied | on release | 230,400 | 100, one-off full repaint |
| Sub-page or confirmation open, Back, Cancel | on tap | 230,400 | 100, one-off full repaint |
| Clear ghosting | on Run | 12 x 230,400 in 1.5 s | 100 per phase, a deliberate one-off sequence |
| Pixel-shift step | every 60 s | 230,400 | 100, one-off full repaint (`system.md`) |

## Open points

* A theme picked with no computer linked applies locally; which scope it lands in when a computer links is not
  decided (the rule that a keyboard pick goes to the active scope assumes a connected computer).
* "NO CARD" for a missing SD card is a proposal.
* The Build and Built values are examples; the firmware owns their format. A value is one line and is cut with
  "..." at its end when it is wider than 320 px (34 characters).
* The About page is full. A further fact or action needs a second About page or a new layout.
* The main page is full with its five rows; a further setting goes on the Keyboard page, which has room for one
  more 72 px row (y 360 to 432).
