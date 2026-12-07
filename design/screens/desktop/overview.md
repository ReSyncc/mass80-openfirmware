# Overview

## Purpose

Answers "is everything working?" at a glance: the keyboard, the MASS80 service, what the keyboard screen shows now
and what happened recently. The first page of the sidebar and the page the app opens on.

## Layout

Reference window 1200 x 760; window coordinates. Shell, header and resize rules: [App shell](../../components/desktop/app-shell.md).

| Region | x | y | w | h | When the window is resized |
|---|---|---|---|---|---|
| Sidebar | 0 | 0 | 236 | 760 | fixed width, full height |
| Page header | 268 | 24 | 900 | 56 | full content width; the description is cut with an ellipsis |
| Keyboard panel | 268 | 104 | 556 | 242 | left column, `1fr`; height from content (row 1 is `auto`) |
| Service panel | 840 | 104 | 328 | 242 | right column, fixed 328; same row height as Keyboard |
| Showing now panel | 268 | 362 | 556 | 374 | left column; row 2 fills the rest of the body when the window is taller |
| Device preview (Home) | 289 | 423 | 280 | 280 | fixed 280; see the panel rule below |
| Recent panel | 840 | 362 | 328 | 374 | right column; same row as Showing now |
| Banner stack (when there is one) | 268 | 104 | 900 | auto | full content width; the panels start 16 under it and keep their sizes, so the body scrolls by the stack's height + 16 (`overview-notices`: the stack runs 104 to 338, the panels start at 354; `overview-incident`: 104 to 170, panels at 186) |

* Grid: two columns (`1fr` and 328), two rows (`auto`, then the rest), gaps 16 (`space.4`).
* Below a 1040 px window the grid becomes one column in the order Keyboard, Service, Showing now, Recent; every panel
  takes the full content width and its content height.
* Showing now: preview and text sit side by side while the panel's inner width is at least 514 (280 preview, 24 gap,
  210 text). Narrower (windows from 1040 to 1199) the text block moves under the preview, left-aligned, 24 below.
* When the body is shorter than the content (a window under 760 high, or stacked columns) the content area scrolls;
  row 2 then takes its content height.

## Components used

[App shell](../../components/desktop/app-shell.md), [Sidebar](../../components/desktop/sidebar.md),
[Page header](../../components/desktop/page-header.md), [Panel](../../components/desktop/panel.md),
[List and table](../../components/desktop/list-and-table.md) (key-value grid, compact setting rows, list rows),
[Bar and storage bar](../../components/desktop/storage-bar.md), [Status pill](../../components/desktop/status-pill.md),
[Switch](../../components/desktop/switch.md), [Button](../../components/desktop/button.md) (secondary, link),
[Device preview](../../components/desktop/device-preview.md), [Icon tile](../../components/desktop/icon-tile.md),
[Empty state](../../components/desktop/empty-state.md), [Banner](../../components/desktop/banner.md) (problem
banners, notices, the inline note under a row), [Dialog](../../components/desktop/dialog.md) (Details),
[Tooltip](../../components/desktop/tooltip.md), [Toast](../../components/desktop/toast.md).

## Data and actions

| Shown or done | Service method or notification | Notes |
|---|---|---|
| Keyboard "Connected" pill | `status` `link.state`, topic `link` | "Connected" with an ok dot only while `linked` |
| Name | none | the product name "MASS 80"; no contract carries a keyboard name |
| ID | `status` `link.device.device_id` | last four hex digits, uppercase ("7F3A"); the full id is the value's tooltip |
| Firmware | `link.device.fw`, `fw_ver` | "m80fw 0.4.1", Geist Mono. Until the Device page is built, this panel's head also carries Device's firmware status (caption, button and More menu, from `fw.status`; [Device](device.md)), which opens the [firmware update](firmware-update.md) |
| Uptime, Brightness | `link.device.status.uptime_ms`, `brightness` | refreshed every 5 s (`status` poll); "2 d 3 h", "70%" |
| Computer | `profile.get` `name` | as written |
| Storage | `link.device.status.sd_total`, `sd_free` | used = total minus free; "12.4 of 29.7 GB"; teal bar |
| Service pill | Tauri event `m80:service` (`ServiceLifecycle`, lifecycle `ipc.md` §3) `state`, `stopping` | the panel exists only while `state` is `running`: "Running" (ok dot); while a stop runs (`stopping`, after Stop on Device) "Stopping…" (off dot). A Restart never shows in the pill: the state is `restarting` at once and the restarting body replaces the page. Every other state replaces the body with its service body ([App states](states.md)) |
| Version | `ServiceLifecycle.service.version` | Geist Mono; with `update` true: the version of the running service and the update note under the row (below) |
| Started by | `ServiceLifecycle.managed` | `login_item` "Start at login", `app` "This app", `elsewhere` "Outside the app" with the running program's path (`service.exe`) as the value's tooltip |
| Running for | `ServiceLifecycle.service.uptime_ms` (or `status` `service.uptime_ms`) | "3 h 12 min"; under a minute "<n> s" |
| Start at login | Tauri app command `login_item` → `LoginItem` (`health`); the switch sends `set_login_item {"enabled"}` | on while `enabled`; takes effect at the next login (nothing is started or stopped now); the notes under the row by `health` are [Device](device.md)'s; `unsupported`: switch off and disabled, label in `color.muted`, tooltip "Not available on this system" (the compact row has no caption); an error: toast "Could not change Start at login: <message>" and the switch returns |
| Update note | `ServiceLifecycle.update` | an inline note under the Version row: "This app carries <version>. Restart the service to use it." (`app.m80d_version`) with the small secondary button "Restart" (`restart_service`); Overview has no other Restart. When the login item starts another copy (`LoginItem.health` `other_program`), Restart would bring that copy back, so the note reads "This app carries <version>, but Start at login starts another copy. Restart keeps using that copy." and its control is the link "Use this app’s copy" (`use_this_copy`: it points Start at login at this app's copy and restarts into it) in place of "Restart" |
| Problem banners | `status.problems`, topic `problems` | every problem, above the panels ([Banner](../../components/desktop/banner.md)) |
| Notices | `ServiceLifecycle.notice`, `incident`; app commands `ack_notice`, `dismiss_incident`, `set_login_item` | the first-run, repaired and incident notices in the same stack ([Banner](../../components/desktop/banner.md)) |
| Showing now: state line and sentence | `power.get` `display`, `user`, `override`, `policy`; topic `power` | see "Display wording" below |
| Since | `power.get` `display.since_ms` | local time "09:12" |
| Showing (which keyboard page) | `status` `link.device.page`; topic `link` | "Home", "Stats", "Settings", another page name with a capital first letter; the row is hidden while `page` is absent |
| Brightness (Showing now) | `link.device.status.brightness` | |
| Sleep now (`moon` glyph) | `power.override` `{"mode": "sleep"}` | |
| Keep awake for 1 hour (`awake` glyph) | `power.override` `{"mode": "awake", "for_s": 3600}` | while an override runs the buttons change (below) |
| "Display & Sleep" link | none | opens Display & Sleep |
| Preview | drawn by the app from `imaging.image`, `home.get`, `media.get`, `media.artwork` | a live Home in the current theme and time with the wallpaper and the widgets Home shows (open point: the reference draws the media widget sample) |
| Recent | `activity.recent {"limit": 5}`; topic `activity` (merged by `id`) | newest first, five rows; the app words each kind from its `data` (below); an unknown kind shows its `title` and `detail` |
| "Activity" link | none | opens Quick Actions with the Activity panel open |

Display wording (state line, `type.desktop-emphasis`, `weight.semibold`, with an 8 px dot):

| `display.state` | Dot | State line | Sentence (from `policy`) |
|---|---|---|---|
| `on` | `color.ok` | "On: you are active" (`why` `host_active`), "On: the screen was touched" (`touch`), else "On" | "The screen dims after <dim> without activity and turns off after <off>." With `always_on_clock`: "...and shows the clock after <off>." |
| `dim` | `color.off` | "Dimmed: no activity" | "It turns off after <off> without activity." |
| `off` | `color.off` | "Off: <reason>" from the `why` wording in `host/ui/src/features/power/policy.ts`, lower case, no full stop | "A touch or activity on the computer wakes it." |
| `ambient` | `color.off` | "Ambient clock" | "The dim clock moves every 30 seconds to protect the screen." |
| null (no keyboard, safe mode) | `color.off` | "Not connected", whatever the last state was; the preview shows its placeholder, never a Home screen the app cannot know | none |

Recent rows by activity kind: `deck_run` "<Button> ran" / "Quick Actions · finished in <n> ms" (`data.ms`; failed:
"Quick Actions · failed", refused: "Quick Actions · refused"); `profile_sync` "Synced with <computer>" / the synced
sections; `transfer` to the keyboard "<file> received" / "<size> into <folder>", from the keyboard "<file>
downloaded" / "<size> from <folder>" (sizes decimal); `display` "Screen woke" / the `why` sentence without its full
stop (no detail line in Recent ends with one); `link`
"Keyboard connected" / "USB · <fw> <fw_ver>"; `keyboard_setting` its `title` / `detail`; `problem` (lifecycle "Problems
and activity") with `data.event` `set`: the problem's `title` / `detail`, and with `cleared`: the same title (a
cleared entry keeps the problem's own title) / "Resolved". Icon tiles (32 px) by kind:
`deck_run` orange `grid`, `profile_sync` blue `refresh`, `transfer` teal `dir`, `display` yellow `sun`, `link` green
`kbd`, `keyboard_setting` neutral `kbd`, unknown neutral `about`; `problem`: a neutral tile whose glyph carries the
state, `alert` in `color.error` (`data.severity` `error`), `warn` in `color.warn` (`warning`), and `check` in
`color.ok` once cleared. A problem's title is usually cut in the 196 px the row's text has; the two rows of one
problem then read alike and differ in their glyph and sub-line (`overview-incident`).

## States

| State | What shows |
|---|---|
| Loading | panels keep their heads; values appear as they arrive; "Loading…" after 300 ms in a panel with nothing yet |
| Service not running (any state but running) | the whole body is the service body of that state ([App states](states.md): `state-service-starting`, `state-service-stopped`, `state-service-failed`, `state-service-wrong-version`) |
| Connecting | one line "Connecting to the MASS80 service" after 300 ms |
| First run (`notice` `login_item_enabled`) | `overview-notices`: the first-run notice in the banner stack above the panels, here with a warning and an info |
| Problems | the banner stack above the panels, most severe first (`overview-notices`) |
| Recovered from an unexpected end (`incident`) | `overview-incident`: the incident banner; Recent shows a problem that was set and then resolved |
| No keyboard | the whole body is the no-keyboard empty state (`state-no-keyboard`), under the problem banners when there are any (`state-port-busy`) |
| Safe mode (link down, a `chip_port` listed) | the [safe-mode banner](../../components/desktop/banner.md) replaces the Keyboard panel; the other panels show their no-keyboard forms |
| Device did not answer INFO (`status` absent) | Uptime, Brightness and Storage show "—" in `color.muted` with the tooltip "The keyboard did not report this." |
| No SD card (`sd_total` 0) | Storage reads "No card" in `color.muted`, track only |
| `power` unavailable | Showing now keeps the preview; the state line reads "Screen state not reported" in `color.muted`; buttons disabled |
| Recent empty | compact empty line "Nothing has happened yet." |
| Error on a call | the panel's error line ("Could not load <what>: <reason>.") with "Try again" |

## Further states not rendered in the reference

* **Override running.** The state line follows the display; the sentence becomes "Kept awake for another <n> min."
  (or "until you cancel" when `until_ms` is null) or "Asleep until the next touch or activity.". The two buttons are
  replaced by one secondary button "Cancel" (`power.override {"mode": "none"}`), full width, no glyph. The countdown updates once a minute, in Geist Mono.
* **Stale stats** do not apply here; Overview shows no live values beyond `status`, refreshed every 5 s.
* **Keyboard restarting** (after Restart on Device): the Connected pill reads "Restarting" with an off dot until
  `link.generation` increases, then "Connected".
* **Service not running with the window open**: the body switches to the service body of the new state at once; the
  header stays.
* **Update ready** (`update` true): the Version row shows the running service's version ("0.4.0") and the inline note
  under it "This app carries 0.4.1. Restart the service to use it." with the small secondary "Restart" at its right;
  the panel grows by the note (about 44 px), so the body scrolls by that much.
* **Started outside the app** (`managed` `elsewhere`): Started by "Outside the app", its tooltip the program path
  ("/Users/me/.cargo/bin/m80d"). The Update note never shows for it.
* **Stopping**: after Stop on Device the body switches to the stopped body as soon as the stop has finished; until
  then the pill reads "Stopping…".
* **Start at login notes**: the notes of [Device](device.md) under the compact row, in the 288 px column (they wrap to
  two or three lines and the panel grows).
* **Repaired notice**: "Start at login was updated" / "This app was moved, so Start at login now starts the service
  from its new place." with "Dismiss".
* **Many problems**: Overview shows every one; the body scrolls.

## Copy

"Overview"; "The keyboard, the MASS80 service and what the screen shows right now."; "Keyboard"; "Connected";
"NAME", "ID", "FIRMWARE", "UPTIME", "BRIGHTNESS", "COMPUTER", "STORAGE"; "12.4 of 29.7 GB"; "Service"; "Running";
"Version", "Started by", "Running for", "Start at login"; "Start at login", "This app", "Outside the app";
"Stopping…"; "This app carries <version>. Restart the service to use it."; "Restart"; "Showing now";
"Display & Sleep"; "DISPLAY"; "On: you are active"; "The screen dims after 2 min without activity and turns off after
5 min."; "Since", "Showing", "Brightness"; "Sleep now"; "Keep awake for 1 hour"; "Cancel"; "Recent"; "Activity";
"Nothing has happened yet."; "Resolved"; "No card"; "Restarting"; "Not connected"; "Not available on this system";
"Could not change Start at login: <message>"; the notices and problem wording of [Banner](../../components/desktop/banner.md).

## Open points

* A keyboard display name has no contract.
* The Service panel here is a summary: the state, Version, Started by, Running for and Start at login. Restart, Stop,
  Open logs and Copy details are on Device's Service panel (Overview's would need a row the 760 px window has no room
  for). Until Device's new panel is built, the implementation adds Device's actions row to the end of this panel. In
  the panel's 288 px the four actions wrap to two lines, 8 apart, Copy details at the right of its line; the panel
  is not widened for them, and the body scrolls a little. While that row is here the update note has no "Restart"
  of its own, as on Device: a panel never shows two Restart buttons. The reference does not draw that interim state.
* The live preview with the wallpaper, the strips and the sound button is not drawn in the reference (the reference
  shows the media widget sample); its data exists.
* The first-run notice's small primary "Keep it on" can show together with a firmware primary (the no-keyboard
  body's "Write the firmware again…" in recovery, or the Keyboard panel head's "Write it again"): two primaries on
  one page, against the one-primary rule. Left as it is.
