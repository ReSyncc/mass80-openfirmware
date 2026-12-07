# Home

## Purpose

The first page of the pager and the keyboard's lock screen: the time over the wallpaper, with optional widgets
(media, stats strips), and the way into the sound controls. Home is complete with no widget and with no computer.

## Layout

**Idle (no widget).**

| Region | x | y | w | h |
|---|---|---|---|---|
| Background (image or `color.bg`) | 0 | 0 | 480 | 480 |
| Chip, centred (at most 288 wide while the sound entry point shows) | 16 | 16 | 448 | 24 |
| Sync bar (syncing only) | 160 | 48 | 160 | 6 |
| Sound entry point: touch target | 392 | 10 | 72 | 56 |
| Sound entry point: speaker glyph (in the 44 x 44 box at 420, 16) | 428 | 24 | 28 | 28 |
| Sound entry point: microphone glyph (only while in use) | 392 | 28 | 20 | 20 |
| Large time box (run centred, proportional figures) | 16 | 140 | 448 | 136 |
| Large date | 16 | 288 | 448 | 20 |
| Page indicator (five pages) | 196 | 460 | 88 | 4 |
| Hold cue, while a finger is held still in the first seconds after start-up (over the chip, the sync bar and the sound entry point) | 16 | 16 | 448 | 56 |

**With widgets.**

| Region | x | y | w | h |
|---|---|---|---|---|
| Background | 0 | 0 | 480 | 480 |
| Compact time box (run centred, proportional figures) | 16 | 16 | 448 | 78 |
| Sound entry point (as in the idle layout; the clock's run ends before x 350) | 392 | 10 | 72 | 56 |
| Date line (date and chip) | 16 | 100 | 448 | 20 |
| Widget area | 16 | 132 | 448 | 332 |
| Media widget | 16 | 132 | 448 | 220 (188 transport only) |
| Stats strip under media | 16 | 364 (332 under transport only) | 448 | 84 |
| Sound panel, while open (in place of every widget) | 16 | 132 | 448 | 200 (272 with a third row) |
| Page indicator | 196 | 460 | 88 | 4 |
| Hold cue (as in the idle layout; over the sound entry point and the top of the compact time) | 16 | 16 | 448 | 56 |

The hold cue is the toast's body at the top of the screen, where the holding hand does not cover it: text at 32, 24
(one line, 24 high) and a 416 x 6 bar at 32, 56 ([Hold cue](../../components/keyboard/hold-cue.md)).

Stacking rules and the three-strip layout: [Widget panel](../../components/keyboard/widget-panel.md). The sound
panel opens over this layout: an idle Home switches to it while the panel is open
([Sound panel](../../components/keyboard/sound-panel.md)).

## Components used

* [Image background](../../components/keyboard/image-background.md)
* [Clock](../../components/keyboard/clock.md)
* [Chip](../../components/keyboard/chip.md)
* [Widget panel](../../components/keyboard/widget-panel.md)
* [Media widget](../../components/keyboard/media-widget.md)
* [Stats strip](../../components/keyboard/stats-strip.md)
* [Sound entry point](../../components/keyboard/sound-entry.md), [Sound panel](../../components/keyboard/sound-panel.md),
  [Slider](../../components/keyboard/slider.md), [Level bar](../../components/keyboard/level-bar.md)
* [Bar](../../components/keyboard/bar.md), [Hue square](../../components/keyboard/hue-square.md)
* [Page indicator](../../components/keyboard/page-indicator.md),
  [Navigation strip](../../components/keyboard/navigation-strip.md)
* [Toast](../../components/keyboard/toast.md)
* [Hold cue](../../components/keyboard/hold-cue.md)

## Data shown and its source

| Data | Source |
|---|---|
| Time, date | the computer; the keyboard keeps the time between updates and across restarts, not across unplugging |
| 12 or 24 hour | the keyboard's own setting (Settings → Keyboard), the same with every computer |
| Hold cue | the firmware's count of a finger held still on Home within about 10 s of Home first appearing (the home hold, `docs/contracts/safemode/`) |
| Computer name, link state | the link (HELLO, heartbeat) |
| Syncing progress | the profiles and files transfer |
| Wallpaper list and rotation interval | the theme profile section (`docs/contracts/theme/`) |
| Media form (full, no artwork, transport only, absent), track, position, playing, the commands the player honours (`can`) | the computer, which chooses the form (`docs/contracts/media/`) |
| Cover (84 x 84) and artwork background (480 x 480, blurred and darkened), both RGB565 | the computer, sent with the track |
| Stats strip values | STATS, for the three stat ids the strip names: any of `cpu`, `gpu`, `mem`, `cpu_temp`, `gpu_mem`, `gpu_temp` ([Stats strip](../../components/keyboard/stats-strip.md)) |
| Which widgets show | the computer: the profile section `home` (`docs/contracts/home/`) |
| Output volume or no volume control, output muted, mute supported, device name; microphone present, muted, in use; the feature on for this computer | the computer, over the sound channel (sound contract, `docs/contracts/sound/channel.md`; `sound-panel.md` "What the firmware and the computer must provide") |

## States

| State | What shows | Reference |
|---|---|---|
| Idle, wallpaper | wallpaper, chip, large time and date | `home-idle` |
| Idle, no wallpaper | `color.bg`, theme tokens | `home-none` without the no-computer chip |
| Media, full | blurred artwork background, compact time, full media widget | `home-media` |
| Media, full, and a stats strip | as above plus the strip | `home-two` |
| Media, a player that cannot skip | as full; previous and next disabled in place (glyph `image.track` on an image, `color.off` on `color.bg`), no pressed look, a tap does nothing | `home-media-limited` |
| Media, a player that takes no commands (`can` empty) | the widget still shows; all three buttons disabled, play or pause without the accent (here paused, so the `play` glyph); nothing in the button row is a target | `home-media-disabled` |
| Media, no artwork, wallpaper set | the wallpaper stays; full widget with the placeholder tile; on-image set | `home-media-noart` |
| Media, no artwork, no wallpaper | `color.bg`; full widget with the placeholder tile; panels in `color.surface` | `home-noart` |
| Media, transport only | wallpaper or `color.bg`; placeholder tile, at most the app's name, transport; widget 188 high | `home-transport` |
| Media absent | no media widget, no placeholder: the idle lock screen, or strips only | `home-idle` |
| Sound entry point, idle | speaker at the top right (output on); microphone glyph beside it while an app uses it | `home-sound-idle` |
| Sound entry point, with widgets | the same place; here output muted (`volx` in muted), microphone not in use (no glyph) | `home-sound-widgets` |
| Sound panel open | the with-widgets layout (switched to from idle), the panel from y 132 in place of every widget, the background unchanged for as long as the panel is open (a new track's artwork or a rotated wallpaper shows when it closes), the entry point on its filled box; closes on a tap on the entry point or outside the panel, after `motion.sound-close` without a touch, or when the display dims | `sound-panel`, `sound-panel-muted`, `sound-panel-rows`, `sound-panel-fixed` |
| Volume changed from elsewhere, panel closed | the level bar over the bottom for `motion.hud` (on any page) | `level-bar` |
| Sound feature off for this computer, or no sound state from the computer | no entry point; Home as above | |
| Syncing | chip "SYNCING <NAME>"; sync bar under the chip when idle | `syncing` |
| Link silent, 3 to 15 s | stats strip values in muted; the media elapsed time keeps advancing locally | |
| No computer (15 s, or never linked) | `color.bg`, chip "NO COMPUTER" with the off dot, large time and date; no widgets, no image, no sound entry point (an open panel closes) | `home-none` |
| Time unknown (not set since the keyboard was last unplugged) | "--:--" in the time box, in `color.muted` (on an image `image.muted`); large: "TIME NOT SET" in place of the date; compact: the chip alone on the date line; chip, widgets and indicator as usual | `home-time-unknown` (no computer, no wallpaper), `home-time-unknown-image` (over the wallpaper, a computer linked) |
| Finger held still in the first 10 s after start-up | the hold cue from 1 s (`motion.hold-cue`), one more of 8 segments every 250 ms; at 3 s the keyboard restarts in safe mode (the restart look, `boot.md`) | `home-hold-cue` (4 of 8 lit), `home-hold-cue-widgets` (with media, 7 of 8 lit) |
| Dimmed | unchanged layout and colours at 15 % backlight; the first touch only wakes | `home-idle-dim` |

## Repaint budget

| What changes | How often | Area px | % of 230,400 |
|---|---|---|---|
| Large time, the whole clock box (the ink shifts with proportional figures) | 1 per minute | 60,928 | 26.4 |
| Compact time, the whole clock box | 1 per minute | 34,944 | 15.2 |
| Date | once a day | 8,960 | 3.9 |
| Media elapsed (advanced by the keyboard) | 1 per second while playing | about 800 | 0.35 |
| Media progress step | about every 10 s (segmented) | about 104 | 0.05 |
| Play or pause, button press | on touch or state change | 4,704 to 6,720 | 2.0 to 2.9 |
| A transport button enabled or disabled (a change of `can`) | when the player's abilities change | 4,704 (previous, next) or 6,720 (play or pause) per changed button | 2.0 or 2.9 |
| Track change, background unchanged (no artwork to no artwork) | once per track | 49,920 | 21.7 |
| Late artwork (one more full update) | at most once per track | 230,400 | 100, one-off full repaint |
| Stats strip values | up to 1 per second | up to 6,912 | 3.0 |
| Chip text | on link or sync events | up to 5,280 | 2.3 |
| Page indicator show or hide | on touch, 10 s later | 352 | 0.15 |
| Track change that changes the background, wallpaper rotation | once per track (background and widget in one repaint), per rotation interval | 230,400 | 100, one-off full repaint |
| Idle to widgets or back, widget set change | on media start or stop | 230,400 | 100, one-off full repaint |
| Sound panel opens or closes | on tap, timeout or dimming | 230,400 | 100, one-off full repaint |
| Volume drag step in the panel | at the touch rate while dragging | about 3,400; at most 21,792 | 1.5; at most 9.5 |
| Output or microphone mute change in the panel | on the computer's echo | 14,336 / about 11,000 | 6.2 / 4.8 |
| Entry point glyph change (mute, microphone in use) | on the computer's report | 1,936 / 400 | 0.8 / 0.2 |
| Level bar appears or leaves | per burst of volume changes | 25,088 | 10.9 |
| Hold cue appears or leaves | once per counted hold of 1 s or more | 25,088 | 10.9 |
| Hold cue bar step | 4 per second, for at most 2 s | 2,496 | 1.1 |
| No computer to linked or back | on link change | 230,400 | 100, one-off full repaint |
| Pixel-shift step | every 60 s | 230,400 | 100, one-off full repaint (`system.md`) |

Worst steady second while playing with a strip: about 800 + 6,912 + 104 = 7,816 px (3.4 %). The computer holds a
new track for about 500 ms and sends it once, so a track change is never more than one full repaint; artwork never
pops in after the track appears.

## Open points

* Time unknown: the keyboard keeps the time across restarts, so "--:--" shows only after a power loss (unplugging)
  until a computer sets the time. The keyboard may later get a time source of its own (it has no clock battery),
  which would remove the dashes.
* AM and PM for the 12-hour clock: the clock glyph set has no letters, so none is shown (proposal).
* Which widgets exist beyond media and the stats strip is a product decision outside this spec (SPEC section 14).
