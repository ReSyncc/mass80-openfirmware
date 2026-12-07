# Device

## Purpose

Firmware facts and updates (the [firmware update](firmware-update.md) starts here), restarts (normal, safe mode,
flash mode), the MASS80 service on this computer, and the way back to the original firmware. In safe mode it explains
what happened and the two ways out.

## Layout

Reference window 1200 x 760; window coordinates.

| Region | x | y | w | h | When the window is resized |
|---|---|---|---|---|---|
| Page header | 268 | 24 | 900 | 56 | full content width; no right-hand controls |
| Keyboard panel | 268 | 104 | 900 | 250 | full width; key-value grid of three columns (1, 1.3, 1) in three rows: Firmware, Features, Name and ID; Protocol, Clock, Last start; Free memory. The head's right group is the firmware status (below) |
| Key-value rows | 289 | 165, 221, 293 | 858 | 40, 56, 40 | 16 apart; a fact is the label (16), 4, the value (20); the second row is 56 because Clock has its drift line (16) under the value |
| Restart panel | 268 | 370 | 442 | 332 | half the width; height from content (the Safe mode caption wraps to three lines) |
| Service panel | 726 | 370 | 442 | 340 | half the width; height from content: the pill in the head, four setting rows, the actions row |
| Restore link panel | 268 | 726 | 900 | 70 | full width; 16 under the taller column (the Service panel). The page ends 24 under it, so at 760 high the body scrolls by 84 px; unscrolled, Restore's top 10 px show at the body's bottom edge |
| Safe mode: banner (replaces the Keyboard panel) | 268 | 104 | 900 | 204 | full width; Restart and Service move to y 324, Restore to y 680, so at 760 high the body scrolls by 38 px (the Restore panel's last 14 px sit under the body's bottom edge until it is scrolled) |
| Keyboard panel with a small button in its head (`device-fw-update`, `device-fw-recovery`) | 268 | 104 | 900 | 254 | the head row is 28 high (the small button), so the panel is 4 taller and the Restart and Service panels start at y 374 |
| Service panel with notes (`device-service-notes`) | 726 | 370 | 442 | 396 | an inline warning under Start at login and the update note under Version add 28 each; Restore moves to y 782 and the body scrolls by 140 px |

* Rows: Keyboard (or the banner), the two columns, then Restore, gaps 16; the page ends 24 under Restore when it is
  taller than the body ([App shell](../../components/desktop/app-shell.md)). Below a 1040 px window the columns
  stack: Restart, then Service. The banner's two ways stack into one column below 1040 too.
* The key-value grid keeps three columns down to the 960 minimum (660 content: 190, 247, 190); values are cut with
  an ellipsis and carry the full text as a tooltip. Clock sits in the wide middle column beside Last start, so its
  longest value ("Kept by the keyboard since its restart", 230 in Geist, 249 in Alexandria) fits at the reference
  width in both typefaces.
* Without a Clock fact (a firmware that does not report the clock) Free memory closes the second row: two rows, the
  panel 178 high, Restart and Service at y 298, Restore at y 654 (the body scrolls by 12 px).
* The firmware status in the head (`device-fw-update`) ends at the content edge, 1147, with the panel head's gap of
  8 ([Panel](../../components/desktop/panel.md)): the caption at x 804 (143 wide), "Update…" at x 954.5 (103.5 wide),
  "More" at x 1066 (81 wide).

## Components used

[Page header](../../components/desktop/page-header.md), [Panel](../../components/desktop/panel.md) (with the link
panel), [List and table](../../components/desktop/list-and-table.md) (key-value grid, setting rows),
[Status pill](../../components/desktop/status-pill.md), [Button](../../components/desktop/button.md),
[Switch](../../components/desktop/switch.md), [Banner](../../components/desktop/banner.md) (safe-mode banner, problem
banners, inline warning, inline note under a row), [Icon tile](../../components/desktop/icon-tile.md),
[Menu](../../components/desktop/menu.md) (More), [Dialog](../../components/desktop/dialog.md) (the flash mode
confirmation; the Flow of the [firmware update](firmware-update.md)), [Toast](../../components/desktop/toast.md),
[Tooltip](../../components/desktop/tooltip.md).

## Data and actions

| Shown or done | Service method or notification | Notes |
|---|---|---|
| Firmware | `status` `link.device.fw`, `fw_ver` | "m80fw 0.4.1" |
| Features | `link.device.caps` | joined with ", " in Geist Mono |
| Name and ID | product name and `link.device.device_id` | "MASS 80 · 7F3A"; the full id is the tooltip and is copied on click |
| Protocol | `link.device.proto`, `max_frame` | "v1 · frames up to 4096 B" |
| Free memory | `link.device.status.heap_free`, `psram_free` | "heap 182 KB · PSRAM 6.1 MB" |
| Last start | `link.device.status.reset_reason`, `uptime_ms` | "<reason>, <uptime> ago": `poweron` "Power on", `sw` "Restarted", `panic` "Crashed", `task_wdt`, `int_wdt`, `wdt` "Stopped responding", `brownout` "Power dipped", `usb` "USB reset"; unknown: the raw word |
| Clock | `status` `link.device.status.extra.clock` (`state`, `set_ms`, `skew_ms`, `span_s`: the firmware's INFO `clock`, clock contract `channel.md`) | by `state`: `synced` "Synced 10:12" (the local time of `set_ms` when it is today) or "Synced 12 Nov" (its date otherwise); `kept` "Kept by the keyboard since its restart"; `none` "Not set" in `color.muted`. The fact is not drawn when `extra.clock` is absent (a firmware before the clock contract) |
| Clock drift (a caption line under the Clock value) | the same `skew_ms` (ms, signed) and `span_s` (s) | "Drifted <x.x> s in <n> days": <x.x> is abs(`skew_ms`) / 1000 to one decimal, <n> is `span_s` / 86400 rounded to a whole day ("1 day"); `type.desktop-caption`, `color.muted`, cut with an ellipsis. Only while both are not null and `span_s` is 86400 or more (a shorter span says little); the measurement is the one taken at the last sync, so it also shows while `state` is `kept`. The direction (positive `skew_ms`: the keyboard was ahead) is not shown. Reference: `skew_ms` 1840, `span_s` 259200: "Drifted 1.8 s in 3 days" |
| Firmware status (the Keyboard panel head's right side) | `fw.status` (app command `fw_status`) and the event `m80:fw` (`FwStatus`: `offer`, `bundled`, `previous`, `recovery`, `job`, `keyboard`) | a caption, then at most one small button, then a small quiet "More" button with the `chev` glyph after its label that opens a [Menu](../../components/desktop/menu.md); 8 apart (the panel head's gap), all vertically centred on the head's title; by state in the table under States. The old caption "Updates from the app are not available yet." (`type.desktop-caption`, `color.muted`) stays only when the service has no `fw` namespace (`fw.status` answers `-32601`) |
| Update…, Write it again | `fw.check` (`bundled`, `recovery`), then the review | the [firmware update](firmware-update.md) flow opens over the page |
| Show progress (while a job runs) | none | reopens the flow in the job's state |
| Show (a finished job not dismissed) | none | opens the flow at that result |
| More: Install from a file…, Put back m80fw 0.2.0 | the system's open dialog, then `fw.check` (`file`); `fw.check` (`previous`) | each opens the review; "Put back" only while `FwStatus.previous` is not null, its version `previous.version`. The menu is hidden when it would be empty and never shown while a job runs |
| Restart (small secondary, `restart` glyph) | `devices.reboot` `{"mode": "normal"}` | no confirmation |
| Restart in safe mode | `devices.reboot` `{"mode": "safe"}` | no confirmation; the link stays down until the keyboard starts normally. The row caption also gives the way in without the app: "Only the basics run. Or plug the keyboard in, then hold a finger on the screen." (a finger already resting on the screen before the plug goes in is not seen, so the caption never says "while plugging in") |
| Restart in flash mode | `devices.reboot` `{"mode": "bootloader"}` after the confirmation "Restart in flash mode?" | confirm "Restart in flash mode" (danger) |
| Service pill | Tauri event `m80:service` (`ServiceLifecycle`, lifecycle `ipc.md` §3) `state`, `stopping` | as Overview's: "Running" (ok dot); "Stopping…" (off dot) while a Stop runs. The panel exists only while `state` is `running` |
| Start at login | Tauri app command `login_item` → `LoginItem` (`supported`, `enabled`, `path`, `program`, `health`); the switch sends `set_login_item {"enabled"}` | on while `enabled`; takes effect at the next login (nothing is started or stopped now); `path` is the label's tooltip; the note under the row by `health` (below); an error: toast "Could not change Start at login: <message>" and the switch returns |
| Version | `ServiceLifecycle.service.version` | Geist Mono; with `update` true the update note under the row (below) |
| Port in use | `status` `link.endpoint` | the path part of `serial://...`; "—" when not linked |
| Keyboard clock | `status` `service.last_time_sync_ms`; `time.sync` → `unix_ms`, `tz_min`, `tz` | "set 10:12" from the service's last clock sync (any sync, its own hourly ones included); before one: "every hour" |
| Sync time now | `time.sync` | toast "Time sent to the keyboard" |
| Restart (small secondary, `restart` glyph; actions row) | app command `restart_service` (action `restart`) | no confirmation; the restarting body replaces the page at once (the state is `restarting` as soon as the app takes the command), and the page comes back by itself. The button has no "-ing" label |
| Stop (small secondary; actions row) | app command `stop_service` (action `stop`) | no confirmation (nothing is lost; Start brings it back); "Stopping…" as above; the body then shows the stopped body |
| Open logs (small secondary, `file` glyph; actions row) | app command `reveal {"what": "log"}` (action `open_logs`) | shows the log file in Finder or Explorer; without a log file (`open_logs` not offered): disabled with the tooltip "The service writes no log file" |
| Copy details (link; actions row, at the right) | app command `service_details` (action `copy_details`) | the text on the clipboard; toast "Details copied", or the failed toast "Could not copy the details: <message>" |
| A service started outside the app (`managed` `elsewhere`) | `ServiceLifecycle.actions` without `restart`, `stop` | Restart and Stop disabled, with the tooltip "Started outside this app. Stop it where it was started." on both |
| A firmware job running (`FwStatus.job` without a `result`) | `ServiceLifecycle.actions` without `restart`, `stop` (fw-update `ipc.md` §3) | Restart and Stop disabled, with the tooltip "Not while the firmware is being updated" on both |
| Restore the original firmware (link panel, `book` tile, `ext` at the right) | none | opens the restore guide in the system browser |

## States

| State | What shows |
|---|---|
| Linked | as the reference (`device`) |
| Loading | key-value values appear as `status` arrives; "Loading…" after 300 ms |
| A value not reported (`status` absent) | Free memory and Last start show "—" in `color.muted`; Clock is not drawn while `extra.clock` is absent |
| Clock kept, or not set | "Kept by the keyboard since its restart" (with the drift line when the last sync measured a day or more), or "Not set" in `color.muted` with no drift line (the keyboard lost the time when it was unplugged) |
| Restarting | after `devices.reboot` returns: the Restart panel head shows "Restarting" (status pill, no dot), every restart button is disabled, the sidebar card reads "Restarting"; normal restart ends when `link.generation` increases |
| Restart failed | toast (error) "Could not restart the keyboard: <reason>" |
| Restarted into safe mode or flash mode | the link stays down: the app shows the no-keyboard state; its port list labels the chip's port "Keyboard in safe mode or flash mode" |
| No keyboard | Keyboard panel values "—" (Clock too, with no drift line), head pill "Not connected" (off dot); Restart panel controls disabled with the head caption "Connect the keyboard to restart it"; Sync time now disabled; Port in use "—" |
| Update available (`device-fw-update`) | the head's firmware status "m80fw 0.3.0 is available", "Update…", "More" (the table below) |
| Recovery (`fw.status.recovery` set; `device-fw-recovery`) | recovery is not safe mode: although the chip's own port is on the bus, the safe-mode banner is not shown. The `fw.recovery` problem banner above the panels, without its "Open Device" (a problem's `open` action is not drawn on the page it opens, [Banner](../../components/desktop/banner.md)); the Keyboard panel head in its recovery form. The keyboard cannot start, so the page underneath is in its no-keyboard form (values "—", restarts disabled) and the sidebar card reads "Not connected"; "More" still shows, because "Install from a file…" is always an item |
| An update running (`FwStatus.job` without a `result`) | the head reads "Updating the firmware…" with "Show progress"; no "More"; the Service panel's Restart and Stop disabled with the tooltip "Not while the firmware is being updated" |
| Safe mode (link down, a `chip_port` listed, `fw.status.recovery` not set) | `state-safe-mode`: the banner replaces the Keyboard panel, with "Update the firmware…" under its ways when this computer knows the keyboard ([Banner](../../components/desktop/banner.md)); the Restart panel's rows are disabled (labels `color.muted`, buttons disabled) and its head caption reads "Not available in safe mode"; Port in use "—"; Sync time now disabled; Restore stays |
| Service not running (any state but running) | the body is the service body of that state ([App states](states.md); `state-service-crashed` is drawn on this page) |
| Syncing time | Sync time now reads "Syncing…" |
| Update ready, Start at login turned off in System Settings | `device-service-notes`: the update note under Version, the inline warning under Start at login |
| Problems | error banners and those of `devices`, `time`, `service`, `fw` above the Keyboard panel ([Banner](../../components/desktop/banner.md)); not `devices.safe_mode` while the safe-mode banner shows; `fw.recovery` and `fw.unconfirmed` without "Open Device" |

The Keyboard panel head's firmware status, by `fw.status` (a caption in `type.desktop-caption`, then at most one
small button, then "More"; versions in the caption in Geist Mono, in a button's label in its own face). The first
row that applies, highest first: a running job; recovery; a finished job that needs attention; the offer.

| `fw.status` | Caption | Button |
|---|---|---|
| a job is running | "Updating the firmware…" in `color.text-2` | small secondary "Show progress" (reopens the flow) |
| `recovery` set (wins over every offer) | a 16 px `alert` in `color.error`, then "The firmware needs to be written again" in `color.text` | small primary "Write it again" |
| a finished job that needs attention (`job` with a `result`, not dismissed, other than `updated` or `rehearsed`) | the result's title in `color.text` ("The keyboard did not start the new firmware") | small secondary "Show" (opens the flow at that result) |
| `offer` `update` | "m80fw 0.3.0 is available" in `color.text-2`, the version in Geist Mono `color.text` | small secondary "Update…" with the `download` glyph |
| `up_to_date` | a 16 px `check` in `color.ok`, then "Up to date" in `color.muted` | none |
| `same_version` | "This app carries another build of 0.3.0" in `color.text-2` | small secondary "Update…" with the `download` glyph |
| `older` | "Newer than the 0.3.0 this app carries" in `color.muted` | none |
| `none` (no bundled image) | "This copy of the app carries no firmware." in `color.muted` | none |
| `none` (keyboard not linked, or its version does not parse) | nothing | none |

A finished `updated` or `rehearsed` job left undismissed (found at app start) is dismissed by the app (`fw.dismiss`)
without showing anything, and the flow never opens by itself. The versions are `FwStatus.bundled.version`. The
"More" menu (hidden when it would be empty; never shown while a job runs): "Install from a file…" and, when
`previous` is not null, "Put back m80fw 0.2.0". Each opens the review of the [firmware update](firmware-update.md).
"Install from a file…" is always an item, so "More" shows in every state but a running job.

The Start at login row's note, by `LoginItem.health` (directly under the row, no hairline between them):

| `health` | Switch | Note under the row |
|---|---|---|
| `off` | off | none |
| `ok` | on | none |
| `other_program` (another copy of m80d, which exists) | on | inline note (`about`): "Starts /Users/me/.cargo/bin/m80d, not this app’s copy." (`program`, Geist Mono) then the link "Use this app’s copy" (`use_this_copy`; while it runs the link is disabled; an error: toast "Could not change Start at login: <message>") |
| `missing_program` (the app was moved or deleted; the app repairs it at its start, so this shows only when the repair failed) | on | inline warning: "Starts a program that is no longer there." then the link "Use this app’s copy" |
| `blocked` (turned off by the user outside the app) | on | inline warning: "Turned off in System Settings → General → Login Items." (Windows: "Turned off in Task Manager → Startup apps.") |
| `unsupported` (Linux) | off, disabled | none; the caption reads "Not available on this system" in place of "Start the MASS80 service when you log in" and is also the switch's tooltip; the label in `color.muted` |
| `unknown` (the app has no m80d of its own) | off, disabled | none; the caption reads "Not available: this app’s copy of the service is missing." and is also the switch's tooltip; the label in `color.muted` |

The update note (`update` true: the app's own service runs another version than the m80d the app carries): an inline
note under the Version row, "This app carries 0.4.1. Restart the service to use it." (`app.m80d_version` in Geist
Mono); the Version row shows the running service's version. Here it has no button: Restart is in the actions row
below (Overview's note carries its own small "Restart").

When the login item starts another copy (`health` `other_program`), Restart would bring that copy back and never
this app's. The note then reads "This app carries 0.4.1, but Start at login starts another copy. Restart keeps
using that copy." (two lines at this width; the panel grows by a further 18). The way out is the link "Use this
app’s copy" in the Start at login note directly above: it points Start at login at this app's copy and restarts
the service into it. Restart itself never changes which copy runs.

Safe-mode banner copy, reason variants and the ways out: [Banner](../../components/desktop/banner.md). The app cannot
restart the keyboard in safe mode (the normal link is down), so both ways are steps done on the keyboard.

## Further states not rendered in the reference

* **Unconfirmed start** (`boot_count` 2 or more while linked): an inline warning under Last start: "The last start
  has not finished yet. After 3 starts that do not finish, the keyboard starts in safe mode."
* **Flash mode confirmation.** Title "Restart in flash mode?", body "In flash mode the keyboard does nothing else until you leave it on its screen, write new firmware or unplug it.", buttons "Cancel" and "Restart in flash mode".
* **Stopping the service.** The pill reads "Stopping…" (off dot), the Stop button reads "Stopping…", all four
  actions are disabled and the sidebar reads "Stopping the service"; then the body switches to the stopped service
  body. Restarting has no such step: the restarting body replaces the page at once.
* **Started outside the app.** Restart and Stop disabled with their tooltip; Open logs and Copy details work.
* **Start at login notes** for `other_program`, `missing_program`, `unsupported` and `unknown`: the table above.
* **The other firmware statuses** (up to date, another build of the same version, newer than the app's, no bundled
  firmware, an update running, a finished job with "Show") and the More menu open: the table above; the flow itself
  is [Firmware update](firmware-update.md).
* **A firmware job running**: the Service panel's Restart and Stop are disabled with the tooltip "Not while the
  firmware is being updated"; Open logs and Copy details work.
* **A service without `fw.*`** (an older service): the head shows only "Updates from the app are not available yet."
  (`type.desktop-caption`, `color.muted`); no button, no More.

## Copy

"Device"; "Firmware, restarts and the MASS80 service on this computer."; "Keyboard"; "FIRMWARE", "FEATURES", "NAME
AND ID", "PROTOCOL", "CLOCK", "LAST START", "FREE MEMORY"; "Synced 10:12", "Synced 12 Nov", "Kept by the keyboard
since its restart", "Not set"; "Drifted 1.8 s in 3 days", "Drifted 0.4 s in 1 day"; "Power on, 2 d 3 h ago";
"Updates from the app are not available yet."; "m80fw <version> is available"; "Update…"; "Up to date"; "This app
carries another build of <version>"; "Newer than the <version> this app carries"; "This copy of the app carries no
firmware."; "The firmware needs to be written again"; "Write it again"; "Updating the firmware…"; "Show progress";
"Show"; "Not while the firmware is being updated"; "More"; "Install from a file…"; "Put back m80fw <version>";
"Restart"; "Dark for a few seconds. Settings are kept."; "Safe mode"; "Restart in safe mode"; "Only the basics run.
Or plug the keyboard in, then hold a finger on the screen."; "Flash mode"; "Restart in flash mode"; "For writing
firmware with a flashing tool."; "In flash mode the keyboard does nothing else until you leave it on its screen,
write new firmware or unplug it."; "Service"; "Running"; "Stopping…"; "Start at login"; "Start the MASS80 service
when you log in"; "Version"; "Port in use"; "Keyboard clock"; "Set when the keyboard connects and every hour"; "set
10:12"; "Sync time now"; "Restart"; "Stop"; "Open logs"; "Copy details"; "Details copied"; "Started outside this
app. Stop it where it was started."; "This app carries <version>. Restart the service to use it."; "This app carries
<version>, but Start at login starts another copy. Restart keeps using that copy."; "Starts <program>, not this
app’s copy."; "Starts a program that is no longer there."; "Use this app’s copy"; "Turned off in System Settings →
General → Login Items."; "Turned off in Task Manager → Startup apps."; "Not available: this app’s copy of the
service is missing."; "Restore the original firmware"; "Step by step: back up the keyboard, then write the stock
image."; "Not available in safe mode"; "Restarting"; "Not connected"; "Connect the keyboard to restart it"; "Time
sent to the keyboard"; "The keyboard is in safe mode"; "Not available on this system"; "Could not change Start at
login: <message>"; "The service writes no log file".

## Open points

* Safe mode and flash mode cannot be told apart: the chip's USB port (`devices.list` `role` `chip_port`) shows in
  both, and the reason of a safe-mode start reaches the app only after the next normal start
  ([absent data](../../patterns/absent-data.md)).
* The restore guide's address is not decided.
* While linked, the Keyboard panel's Clock ("Synced 10:12", what the keyboard reports) and the Service panel's
  Keyboard clock row ("set 10:12", the service's last sync) usually show the same time. They differ only while the
  keyboard keeps the time alone or after a failed sync; the Service row could keep only its caption and Sync time
  now.
