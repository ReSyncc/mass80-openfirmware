# App states

## Purpose

What every page shows while the MASS80 service is not running (one service body per service state), while the app
connects to it, when no keyboard is found, and when the keyboard is in safe mode. The sidebar and the page header
stay; only the body changes.

## Layout

Reference window 1200 x 760; window coordinates. Every empty state and service body is centred in the body with 32
extra px of bottom padding, so it sits a little above the middle ([Empty state](../../components/desktop/empty-state.md)).

| Region | x | y | w | h | When the window is resized |
|---|---|---|---|---|---|
| Sidebar (card and service row change) | 0 | 0 | 236 | 760 | fixed |
| Page header (the page's own title and description) | 268 | 24 | 900 | 56 | full content width; right-hand controls hidden in these states |
| Service body without a mono block (`state-service-stopped`, `state-service-crashed`) | 498 | 260 | 440 | 288 | centred in the body; text at most 440 wide; the height counts a two-line paragraph, the foot line and the Start at login line (without the foot line, as in `state-service-wrong-version`, it is 264 high from y 272) |
| Service body with a mono block (`state-service-failed`) | 458 | 193 | 520 | 422 | centred; the mono block is 520 wide, the text above it 440 (with the 8-line cap the body stays under 460 high, so it never scrolls at the 600 px minimum window) |
| Service body, quiet (`state-service-starting`) | 602 | 342 | auto | 124 | centred |
| Details dialog (`state-service-details`) | 280 | 54 | 640 | 652 | centred in the window ([Dialog](../../components/desktop/dialog.md), Details) |
| No keyboard: empty state with the checklist | 498 | 200 | 440 | 408 | centred; grows with the port list, then the content area scrolls |
| No keyboard under problem banners (`state-port-busy`) | 268 | 104 | 900 | 602 | the banner stack at the body top (two banners, 104 to 264), the empty state centred in the space left under it (hero at y 280) |
| No keyboard with the port list (`state-two-keyboards`) | 498 | 32 | 440 | 694 | taller than the body, so it starts at the body top and scrolls; the reference is scrolled by 72, so the title sits at y 104 and the hero is above the body edge |
| USB port list | 498 | 476 | 440 | 226 | 16 under the status lines; rows 56 high (519, 477 / 533 / 589 / 645, 398 wide); caption 8 under the list (y 710) |
| Connecting: one line | centred | 394 | auto | 20 | centred as every service body is, with the 32 px of extra bottom padding (line centre at y 404) |
| Safe mode on Device: banner | 268 | 104 | 900 | 204 | full width ([Device](device.md)) |

The page header keeps the page's title (the reference renders the states on Overview, and `state-service-crashed` and
the safe mode on Device).

**The service body** is the empty state's page form with three additions: the hero glyph takes the state's colour, a
mono block may follow the paragraph, and a line of links follows the buttons.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Hero tile | 56 x 56, corners `radius.desktop-panel` | `color.surface-2`, 1 px rim `color.line` | |
| Hero glyph | 28 px, centred; per state (table below) | `color.text-2`; `color.error` for did not start and quit unexpectedly; `color.warn` for not responding and wrong version | |
| Title | 16 under the hero, one line | `color.text` | `type.desktop-emphasis`, `weight.semibold` |
| Paragraph | 8 under the title, centred, at most 440 wide, wraps with no one-word last line: the reason sentence, then what it means or what to do | `color.text-2`; versions and paths in it `color.text`, Geist Mono | `type.desktop-body` |
| Mono block | 16 under the paragraph, 520 wide; padding 12 16; corners `radius.desktop-control`; text left-aligned, line breaks kept, long lines wrap (at a space, else anywhere); at most 8 lines, then cut (the dialog shows the rest) | `color.surface`, 1 px rim `color.line`; text `color.text-2` | Geist Mono `type.desktop-caption` |
| Buttons | 20 under the paragraph or the mono block, centred, 12 apart: the primary first, then secondaries | [Button](../../components/desktop/button.md) | |
| Links | 16 under the buttons, centred, 16 apart: "Show details", "Copy details" | [Button](../../components/desktop/button.md), link | |
| Foot line | 16 under the links (or the buttons) | `color.muted`; the command in Geist Mono | `type.desktop-caption` |
| Start at login line | 8 under the foot line (16 under the links when the state has no foot line), centred: the state in words, then a link | `color.muted`; the link as [Button](../../components/desktop/button.md), link | `type.desktop-caption` |

## Components used

[App shell](../../components/desktop/app-shell.md), [Sidebar](../../components/desktop/sidebar.md),
[Page header](../../components/desktop/page-header.md), [Empty state](../../components/desktop/empty-state.md),
[Banner](../../components/desktop/banner.md), [Button](../../components/desktop/button.md),
[Dialog](../../components/desktop/dialog.md) (Details; the Flow of the [firmware update](firmware-update.md)),
[Toast](../../components/desktop/toast.md),
[List and table](../../components/desktop/list-and-table.md) (port rows), [Status pill](../../components/desktop/status-pill.md).

## Data and actions

| Shown or done | Service method or notification | Notes |
|---|---|---|
| Which state applies | Tauri event `m80:service` (`ServiceLifecycle`, lifecycle contract `ipc.md` §3), `m80:connection`, `status`, topic `link` | a page shows its own content only while `state` is `running` (`m80:connection` then reports `connected: true`); every other state shows its service body; then `availability` (no-device, linked) as before |
| Service row in the sidebar | `ServiceLifecycle.state`, `managed`, `stopping`, `service.version` | [Sidebar](../../components/desktop/sidebar.md) |
| Keyboard card in the sidebar | `link.state`, `link.device` | Connected, Connecting (`handshaking`), Not connected, Unknown, Restarting, Safe mode ([Sidebar](../../components/desktop/sidebar.md)); "Not connected", never "Safe mode", while `fw.status.recovery` is set |
| Reason sentence | `reason.text` | the bridge fills the templates in "Reason sentences" below |
| Mono block | `reason.detail` when `reason.source` is `exit_record`, `diagnose`, `process` or `launchd` (the service's own message) | a detail from the app (`source` `app`, for example `no_answer`'s "It runs as process N but does not answer at …") is added to the paragraph instead, as plain text |
| Buttons | `ServiceLifecycle.actions`, in their order: `start` → `start_service`; `restart` → `restart_service`; `stop` → `stop_service`; `show_config` → `reveal {"what": "config"}`; `open_logs` → `reveal {"what": "log"}` | an action that is not in `actions` is not shown in the body (Open logs only when a log file exists); while a command runs the body follows the state it reports (Start shows the starting body at once) |
| Copy details | `copy_details` → `service_details` → `{"text"}`, put on the clipboard | toast "Details copied"; when the clipboard refuses, the failed toast "Could not copy the details: <message>". The copied text is a plain report for a bug report, not interface copy: ASCII only, one "Label: value" line per fact, program names and paths as they are ("m80d"), nothing translated. Its "Reason:" line carries the reason sentence |
| Show details | `reason`, `since_ms`, `service_log {"lines": 50}` | opens the details dialog; shown when the dialog has something the body does not: a message from the service (`reason.detail`), an exit record, a log file, or for `wrong_api` the two protocol numbers, which the paragraph leaves out. With none of these it would only repeat the paragraph, so the link is not shown |
| Reconnect | automatic (the bridge retries every 2 s while not running) | no button: "This window reconnects by itself." |
| Status line under No keyboard | `link.state` `waiting`, `retry_in_ms`, `attempt` | "Looking for the keyboard on USB · next try in 4 s (attempt 3)"; updated each second; while `connecting`: "Looking for the keyboard on USB" |
| Last error | `link.last_error` | a second muted mono line when present: "Last try: <error>" |
| Problem banners above the no-keyboard and safe-mode states | `status.problems`, topic `problems` | [Banner](../../components/desktop/banner.md); never above a service body (with no service there are no problems) |
| Check USB ports | `devices.list` → `ports` (`path`, `product`, `role`, `device_id`), `selected` | the port list below |
| Use this one (each keyboard row while two or more keyboards are listed) | `devices.select {"device_id"}` | the chosen keyboard's row then shows "In use"; the service ends a session with another keyboard and connects to the chosen one; `-32602` `reason` `endpoint` (a fixed endpoint in the configuration): the buttons are not shown |
| Safe mode | `devices.list` `role` `chip_port` while the link is down, and `fw.status.recovery` not set | the chip's own port (VID 303a, PID 1001) shows in safe mode and in flash mode alike; the reason reaches the app only after the next normal start (`status.link.device.status` `reset_reason`, `boot_count`) |
| Firmware recovery (not safe mode) | `fw.status.recovery` | while it is set the app never shows the safe-mode state for that keyboard, although its `chip_port` is listed: the sidebar card reads "Not connected", every page takes its no-keyboard form, the `fw.recovery` banner shows |
| Write the firmware again… (the no-keyboard body, in recovery only) | `fw.status.recovery` | the body's primary, first, then "Check USB ports"; opens the recovery review of the [firmware update](firmware-update.md) (`fw.check` with the source `recovery`). Outside recovery the no-keyboard body has no firmware button |
| Update the firmware… (the safe-mode banner) | `fw.status` → `keyboard.console`, `keyboard.recorded`, `recovery` | in safe mode, while `console` and `recorded` are both true and `recovery` is not set: a secondary under the banner's ways; opens the review (`fw.check` with the source `bundled`). It reads "Write the firmware again…" when the keyboard already runs the build this app carries |

## States

Page by page, in each app state (Linked is each page's own spec):

| Page | Service not running (any state but running) | No keyboard | Safe mode |
|---|---|---|---|
| Overview | the service body | no-keyboard empty state | banner in place of the Keyboard panel; other panels in their no-keyboard forms |
| Appearance, Theme editor | the service body; drafts kept | works; a note says the keyboard gets changes when it connects | as no keyboard |
| Stats | the service body | Live and CPU cores panels: "Stats are sent while the keyboard is connected." | as no keyboard |
| Quick Actions | the service body; draft kept | works; caption under the preview | as no keyboard |
| Plugins | the service body | panel line; install disabled | panel line "Plugins are paused in safe mode." |
| Display & Sleep | the service body | policy editable; brightness, overrides and Clear ghosting disabled | as no keyboard |
| Files | the service body | table line; Refresh, New folder, Upload disabled; Transfers stays | table line "Files are paused in safe mode." |
| Computers | the service body | works except Forget | as no keyboard |
| Device | the service body | values "—"; restarts disabled | banner; restarts disabled with "Not available in safe mode" |

### The service body, state by state

The same body on every page. The app wears built-in Graphite (no theme can be read); the scope pill and header
actions are hidden. Examples use the lifecycle fixtures `app_service_state_*.json`.

| State | Hero | Title | Paragraph | Mono block | Buttons | Links | Foot line |
|---|---|---|---|---|---|---|---|
| `checking` | none | none | one line "Connecting to the MASS80 service", `color.muted`, only after 300 ms | | | | |
| `starting` (`state-service-starting`) | `power` | "Starting the MASS80 service…" | "This takes a few seconds." | | none | none | none |
| `restarting` | `restart` | "Restarting the MASS80 service…" | after an unexpected end (an `incident` that has not `recovered`): its reason sentence, then "The app is starting it again." ("The service crashed. The app is starting it again."); after Restart or a version restart: "This takes a few seconds." | | none | none | none |
| `stopped` (`state-service-stopped`) | `power` | "The MASS80 service is stopped." | the reason sentence ("You stopped the service." or "The service was stopped outside the app."), then "The keyboard keeps working, but stats, Quick Actions, time sync and file transfers need the service." | | primary "Start the service" (`playo`); secondary "Open logs" (`file`) | Show details, Copy details | yes |
| `failed_to_start` (`state-service-failed`) | `alert`, error | "The MASS80 service did not start." | the reason sentence ("The service’s configuration file has a mistake on line 3.") | the service's message (for `config_invalid` the TOML parser's message, which quotes the line) | primary "Try again" (`restart`); secondary "Show the configuration file" (only for `config_invalid`), "Open logs" (`file`) | Show details, Copy details | yes |
| `crashed`, the app gave up (`restarts.gave_up`; `state-service-crashed`) | `alert`, error | "The MASS80 service quit unexpectedly." | the reason sentence, then "It stopped 3 times within a minute, so the app stopped restarting it." (`restarts.limit`; `window_s` 60 is "a minute", otherwise "<n> seconds") | the service's message when there is one (a panic's) | primary "Try again" (`restart`); secondary "Open logs" (`file`) | Show details, Copy details | yes |
| `crashed`, a service started outside the app | `alert`, error | "The MASS80 service quit unexpectedly." | the reason sentence, then "It was started outside this app, so the app did not restart it." | as above | primary "Start the service" (`playo`); secondary "Open logs" (`file`) | Show details, Copy details | yes |
| `not_responding`, the app's own service | `warn`, warn | "The MASS80 service is not responding." | "The service is running but has stopped answering." | | primary "Restart the service" (`restart`); secondary "Stop the service", "Open logs" (`file`) | Show details, Copy details | "This window reconnects when the service answers again." |
| `not_responding`, started outside the app | `warn`, warn | as above | "The service is running but has stopped answering. It was started outside this app, so the app leaves it alone." | | secondary "Open logs" (`file`) | Show details, Copy details | as above |
| `wrong_version`, the app's own service (`state-service-wrong-version`) | `warn`, warn | "This app cannot use the running MASS80 service." | the reason sentence, then "Restart it to use this app’s version, 0.4.1." (`app.m80d_version`) | | primary "Restart the service" (`restart`); secondary "Open logs" (`file`) | Show details, Copy details | none |
| `wrong_version`, started outside the app | `warn`, warn | as above | the reason sentence, then "It runs from /Users/me/.cargo/bin/m80d, outside this app. Stop it, and this app starts its own." (`service.exe`, in Geist Mono) | | secondary "Open logs" (`file`) | Show details, Copy details | none |

The foot line: "Or start it from a terminal with m80d run. This window reconnects by itself." ("m80d run" in Geist
Mono).

The Start at login line closes the body in the states `stopped`, `failed_to_start`, `crashed` and `wrong_version`
(both forms of each), and in no other state. A service that fails at every login must be stoppable from here: the
Service panel and its switch are not shown while the service is not running, and the app can change the login item
without a running service. By `LoginItem` (`enabled`, `health`):

| Login item | Line | Link |
|---|---|---|
| on (`ok`, `other_program`, `missing_program`) | "Start at login is on." | "Turn off" (`set_login_item {"enabled": false}`) |
| off | "Start at login is off." | "Turn on" (`set_login_item {"enabled": true}`) |
| `blocked` | "Start at login is turned off in System Settings." (Windows: "…in Task Manager.") | none |
| `unsupported`, `unknown` | no line | |

While the change runs the link is disabled; then the line shows the new state in place. An error: toast "Could not
change Start at login: <message>" and the line stays as it was. The notes for another copy or a missing program
stay on Device's Service panel; this line only turns the item on or off.

A failed start that the user did not ask for (the app's automatic start at app start, or launchd retrying the job)
shows the same body as one after "Try again".

`crashed` takes its "started outside the app" form when the app was not restarting the service (`restarts.gave_up`
is false): the app restarts only a service it started, so a crash it did not answer was not its own.

### Reason sentences

`reason.text`, filled by the bridge (lifecycle `fixtures/reason_cases.json` `texts`; these strings replace the
proposals there). The signal or exit code is not in the sentence; the details dialog and Copy details show it
("Exit: signal 11 (SIGSEGV)").

| Kind | Sentence |
|---|---|
| `not_found` | This app’s copy of the service is missing. Reinstall MASS80 Manager. |
| `spawn_failed` | The service could not be started: <error>. |
| `spawn_failed` (launchd code 78) | macOS could not run the service’s program. |
| `no_answer` | The service started but did not answer within 10 seconds. |
| `already_running` | Another copy of the service is already running (process <pid>). Without a pid: Another copy of the service is already running. |
| `config_invalid` | The service’s configuration file has a mistake on line <n>. Without a line: The service’s configuration file could not be used. |
| `socket` | The service could not open its connection for apps. |
| `failed` | The service stopped while starting. |
| `usage` | The service was started with options it does not understand. |
| `panic` | The service hit an internal error and stopped. |
| `crashed` | The service crashed. |
| `killed` | The service was force-quit by the system or another program. |
| `terminated` | The service was ended by the system or another program. |
| `exited` | The service ended with error code <n>. |
| `stopped` | The service was stopped outside the app. |
| `stopped_by_user` | You stopped the service. |
| `unknown` | The service stopped without saying why. |
| `wrong_api` | The running service (version <v>) is newer than this app works with. When its protocol is lower than the app's: …is older than this app works with. |
| `not_responding` | The service is running but has stopped answering. |

### Other app states

* **Connecting** (`checking`): every page body shows one line, "Connecting to the MASS80 service",
  `type.desktop-body`, `color.muted`, only after 300 ms; the sidebar card reads "Unknown" and the service row
  "Connecting to the service". The same line with the same wait shows while the state is `running` and the
  connection is not confirmed yet: the body stays empty for 300 ms, so a start that connects at once shows no line.
* **No keyboard** (`state-no-keyboard`): hero `usb`, "No keyboard found", the three-step checklist, secondary "Check
  USB ports", the status line. No firmware button (outside recovery the flashing port is not on the bus here).
* **No keyboard, its port held by another program** (`state-port-busy`): the problem banners sit at the body top
  (here the error "Another program is using the keyboard’s port" and the info "Stats are turned off"); the empty
  state is centred in the space left under them, and its status lines say the same in the service's words ("Last
  try: could not open /dev/cu.usbmodem1101: resource busy").
* **Two keyboards** (`state-two-keyboards`): the no-keyboard state with the port list open. The reference: the
  chosen keyboard (`selected`, ID 7F3A) is "In use" but its port is held by another program, so the link waits ("Last
  try: could not open /dev/cu.usbmodem1101: resource busy"); the other keyboard (ID 2C91) offers "Use this one".
* **Safe mode** (`state-safe-mode`): shown while the link is down and a `chip_port` is listed, unless
  `fw.status.recovery` is set (below). Sidebar card "Safe mode" with a `color.warn` dot; the card is status only and
  takes no click ([Sidebar](../../components/desktop/sidebar.md)). The banner gives the reason when the service provides one and the generic sentence otherwise
  ([Banner](../../components/desktop/banner.md)). The problem `devices.safe_mode` is not shown as a problem banner
  where the safe-mode banner shows. When this computer knows the keyboard (`fw.status.keyboard` `console` and
  `recorded` both true) the banner carries the secondary "Update the firmware…" under its ways.
* **Firmware recovery** (`fw.status.recovery` set: an update was interrupted while writing, so the keyboard cannot
  start its firmware): recovery is not safe mode, and the app never shows the safe-mode state for that keyboard,
  although the chip's own port is on the bus. The sidebar card reads "Not connected"; every page takes its
  no-keyboard form; the safe-mode banner is not shown; the `fw.recovery` problem banner shows. The no-keyboard empty
  state gets the primary "Write the firmware again…" first, then "Check USB ports" (the primary first, as in the
  service bodies); it opens the recovery review of the [firmware update](firmware-update.md).
* **Recovery is automatic.** When the service or the keyboard comes back, the page returns to its own content with no
  click, keeping drafts and the scroll position.

## Further states not rendered in the reference

* **Not responding, restarting, wrong version from outside, checking**: as the table; not drawn.
* **Show details**: the details dialog, "What happened", over the body ([Dialog](../../components/desktop/dialog.md),
  Details; `state-service-details` shows it over `state-service-failed`).
* **Copy details**: the toast "Details copied" (information toast, 5 s).
* **Open logs or Show the configuration file fails** (`reveal` errors: the file is gone): failed toast "Could not
  open the logs: <message>" / "Could not show the configuration file: <message>".
* **A start refused at once** (`start_service` returns `failed_to_start` with `spawn_failed` or `not_found`): the
  failed body with that reason; `not_found` has no Open logs and no Show details (the service never ran, so there is
  no log file, no message from it and no exit record), only "Try again" and Copy details.
* **USB port list** (after Check USB ports; rendered in `state-two-keyboards`): a 440 wide panel (`color.surface`,
  1 px `color.line` rim, corners `radius.desktop-panel`, padding 0 20) 16 under the status lines, one 56 px row per
  port with hairlines between. Line 1: the path in Geist Mono `type.desktop-body`, `color.text`, cut with an ellipsis.
  Line 2 (`type.desktop-caption`): an 8 px dot, gap 8, the port's kind in `color.text-2`, then " · " and its detail
  in `color.muted`. Kinds by `role`: `keyboard` "MASS80 keyboard" (`color.ok` dot), detail "ID <last four hex digits
  of `device_id`, upper case>" (the ID in Geist Mono, as Overview shows it); `chip_port` "Keyboard in safe mode or
  flash mode" (`color.warn` dot), detail the product; `other` "Other device" (`color.off` dot), detail the product
  when there is one. The end slot, keyboard rows only, while two or more keyboards are listed: "In use" (plain
  [status pill](../../components/desktop/status-pill.md)) on the one `selected` names, "Use this one" (small
  secondary button) on the others; with `selected` null every keyboard row offers "Use this one". With one keyboard
  the end slot is empty. Under the list, 8 below, `type.desktop-caption`, `color.muted`: "Looking for USB ID
  303a:4001 named “MASS80 Screen (m80fw)”." With no ports: "No serial ports found." On error: "Could not list USB
  ports: <reason>."
* **Use this one, choosing.** The button reads "Choosing…" and is disabled until `devices.select` answers; then the
  list is read again and "In use" moves. Failure: toast "Could not choose the keyboard: <reason>".
* **Keyboard found but incompatible** (`-32003` or a protocol mismatch in `last_error`): the no-keyboard state keeps
  its checklist and the status line reads "Found a keyboard the service cannot use: <error>"; the problem banner
  `link.incompatible` above it says what to do.
* **Service stops while a dialog is open.** The dialog closes (nothing was sent), the body switches to the service
  body of the new state, and a toast says "The MASS80 service stopped"

## Copy

"Starting the MASS80 service…"; "This takes a few seconds."; "Restarting the MASS80 service…"; "The app is starting
it again."; "The MASS80 service is stopped."; "The keyboard keeps working, but stats, Quick Actions, time sync and
file transfers need the service."; "The MASS80 service did not start."; "The MASS80 service quit unexpectedly."; "It
stopped 3 times within a minute, so the app stopped restarting it."; "It was started outside this app, so the app
did not restart it."; "The MASS80 service is not responding."; "It was started outside this app, so the app leaves
it alone."; "This window reconnects when the service answers again."; "This app cannot use the running MASS80
service."; "Restart it to use this app’s version, <version>."; "It runs from <path>, outside this app. Stop it, and
this app starts its own."; "Start the service"; "Try again"; "Restart the service"; "Stop the service"; "Show the
configuration file"; "Open logs"; "Show details"; "Copy details"; "Details copied"; "Could not copy the details:
<message>"; "Start at login is on."; "Start at login is off."; "Turn off"; "Turn on"; "Start at login is turned off
in System Settings."; "Could not change Start at login: <message>"; "Could not open the logs: <message>"; "Could not
show the configuration file: <message>"; "Or start it from a terminal with m80d run. This window reconnects by
itself." ("m80d run" in Geist Mono); the reason sentences above; "No keyboard found"; "The MASS80 service is running
but cannot see the keyboard. Check these, in order:"; "Plug the keyboard in with a USB cable that carries data. Some
cables only charge."; "Use a port on the computer itself, not a hub or a display."; "If the keyboard screen says
Safe mode, open Device to see what to do."; "Check USB ports"; "Update the firmware…"; "Write the firmware again…";
"Looking for the keyboard on USB · next try in 4 s (attempt 3)"; "Connecting to the MASS80 service"; "Connecting to
the service"; "Starting the service"; "Service running"; "Stopping the service"; "Service not responding"; "Service
stopped"; "Service did not start"; "Service quit unexpectedly"; "Restarting the service"; "Service needs a restart";
"Service cannot be used"; "Connected", "Connecting", "Not connected", "Unknown", "Restarting", "Safe mode"; "MASS80
keyboard"; "ID 7F3A"; "Keyboard in safe mode or flash mode"; "Other device"; "In use"; "Use this one"; "Choosing…";
"Could not choose the keyboard: <reason>"; "Last try: <error>"; "Looking for USB ID 303a:4001 named “MASS80 Screen
(m80fw)”."; "No serial ports found."; "Could not list USB ports: <reason>."; "The MASS80 service stopped"; "The
keyboard is in safe mode".

## Open points

* The reason of a safe-mode start reaches the app only after the next normal start; while the keyboard is in safe
  mode the banner uses the generic sentence.
* Start at login's switch, with its notes for another copy or a missing program, is on Overview and Device, whose
  content shows only while `running`. The stopped, did-not-start, quit and cannot-be-used bodies end with the Start
  at login line above, which only turns it on or off; the starting, restarting and not-responding bodies have
  nothing for it.
