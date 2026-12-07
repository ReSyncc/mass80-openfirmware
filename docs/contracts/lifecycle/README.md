# Contract: the app manages the service (`lifecycle`)

The owner, after first trying the app (2026-11-14): "have we implemented a system where the desktop app managed and
confirms that the service is running? Allows the user to enable it to start on login (should be default on), etc.?
If the service runs into an error the desktop shows what went wrong? etc". Built so far: the app shows "Service not
running" when it cannot reach the service, `m80d install` / `uninstall` from a terminal, `status.link.last_error`,
and per-feature errors (the profile sync's). This contract makes MASS80 Manager start, watch, restart and stop the m80d
it carries, turn Start at login on by default, and say in plain words what went wrong, both when the service is not
there and when it runs with something wrong (`status.problems`).

It **amends gaps1** rows 2 (Start at login), 29 (the log file, Open logs) and 35 (Start the service) instead of
duplicating them ("What this contract replaces in gaps1"); those rows' ownership moves to this contract's lanes.
Interfaces: `ipc.md` (service IPC, m80d's command line, the app commands). Fixtures: `fixtures/`
(`fixtures/gen_fixtures.py --check`). Lanes: "Lanes and ownership". Not built yet.

> **Amended on 2026-11-15 (design hand-off: design-system f8724c5..e26eb6d, approved by the owner).** The design
> answered L-D1 to L-D9; its final strings replace the author's and the problems
> lane's proposals everywhere below. Strings and behaviour notes only: no interface, type, field name, enum value, file
> format or fixture shape changes. Sections touched: "Who manages it" and "Version check" (how the panel names a service
> from elsewhere and an update); "Incidents" (a notice, not an info banner); "Reason kinds" (the design's sentences: no
> signal or exit code in the sentence, `wrong_api` worded by direction, typographic apostrophes); "Start at login is on
> by default" step 5 and "Moved, deleted, updated" (button and link words); "Problem ids" (`link.incompatible` has no
> action when the keyboard's firmware is older) and the new "Problem wording" under it; "Problems and activity" (a
> cleared entry keeps the problem's own title; how Recent shows the kind); "In the app", all of it (the sidebar words
> with "Stopping the service", one service body per state with its buttons, links, foot line and the new Start at
> login line, the Service panel, the Start at login row's notes with `missing_program`, "Use this app’s copy" restarting
> into this app's copy, the notices, the problem banners and their toast, the details view); "Lanes and ownership" (what
> lifecycle-ui reads); the lifecycle-ui acceptance tests; "Decisions on review" 8 and "Requests to other
> contracts" (answered). `ipc.md` §2 and §3: the "Use this app’s copy" and `reveal` wording, where `Reason.text` comes
> from.
>
> **Fixtures.** Regenerated: `problems_examples.json` for `time.sync_refused`, `files.card_full`,
> `profile.sync_failed` and `stats.disabled` (their reporters are not built yet), and with them `problems_order.json`,
> `ipc_status.json`, `ipc_problems_notification.json`; one sample title in `problems_bounds.json`. **Not changed yet,
> because built code is tested against them on `main`:** `reason_cases.json` `texts` and every fixture that carries a
> `Reason.text` (the `app_service_state_*.json` with a reason or an incident, `app_start_service_failed.json`,
> `app_stop_service.json`, `app_service_details.json`, `event_m80_service.json`); the `service.log_file` and `link.*`
> examples (also inside `ipc_status.json`, `ipc_problems_notification.json` and `activity_problem_entries.json`); the
> cleared entry of `activity_problem_entries.json`. The lane that changes the code those tests compare with changes
> `gen_fixtures.py` (`TEXT`, `PROBLEMS`, `activity_problem_entries`) to the strings below and regenerates in the same
> commit: the reason sentences with `host/ui/src-tauri/src/lifecycle/reason.rs`; the problem strings with
> `host/crates/m80d/src/features/lifecycle/{problems.rs,link_problems.rs,mod.rs}`. *Done by wording-host
> (2026-11-15):* both moved with their code, so every fixture named here now holds the strings below
> (`reason_cases.json` `texts` with the key `wrong_api_older`); `app_stop_service.json` did not change (its sentence,
> "You stopped the service.", is the same).

```
            ┌──────────── MASS80 Manager.app ────────────┐
            │ webview: src/lifecycle (states, banners)   │
            │      ▲ m80:service, app commands           │
            │ bridge: Supervisor ──runs──▶ Contents/MacOS/m80d login-item|start|stop|diagnose --json
            │      │ IPC (confirm, probe, service.stop)  │          │ plist, launchctl bootstrap / bootout / list
            └──────┼─────────────────────────────────────┘          ▼
                   └────────────────▶ m80d run --log-file default --started-by login-item|app
                                       status.service.{api_major,exe,started_by,log_path}, status.problems,
                                       topic problems, service.stop, exit record, log file
```

## Review record

**Decided by the maintainer** (2026-11-14), written in here:
1. **The app manages the service.** When the app starts and the service is not reachable, the app starts it itself,
   shows that it does and the outcome; while it runs, the app keeps confirming the service is there and shows one of
   a small set of named states (running, starting, stopped, failed to start, crashed, restarting, wrong version) in
   the sidebar foot, on Overview and on Device, with the actions Start, Restart, Stop, Open logs, Copy details.
   ("Service states")
2. **Start at login is on by default** (the owner's decision): the app's first run on a computer enables it and says
   so once, undoable on the spot; afterwards only the switch changes it, and the app never turns it back on after the
   user turned it off. ("Start at login")
3. **The app carries the service** (`m80d`, `m80ctl` in the bundle); the login item survives an update in place and
   does not break silently when the app is moved or deleted; the app and the service agree on versions. ("Packaging",
   "Version check")
4. **When the service runs into an error, the app shows what went wrong**: (a) not there or not staying up, from the
   exit status, launchd's last exit status and the log's tail, with crash-loop detection; (b) up but something is
   wrong: `status.problems` with a notification, reported by the core and the features. ("Why it is not running",
   "Problems")
5. **Quitting** the app does not stop the service. ("Quitting")
6. **Tests never install a login item, start a real service outside temporary directories or touch the real
   configuration**: every OS interaction is behind a seam with a fake. ("Seams for tests")

**Decided by the author, to be confirmed** (each is also marked where it is specified; what the
lanes found when they built it is settled in "Decisions on review (2026-11-14)"):
1. Two states beyond the seven: `checking` (the app has not decided yet; shown as the built "Connecting to the
   service") and `not_responding` (connected, but `status` has not answered for 10 s).
2. The timings of "Timings", among them the crash loop: **3 unexpected ends within 60 s** and the app stops
   restarting.
3. **macOS login item: the hand-written LaunchAgent** in `~/Library/LaunchAgents` (what `m80d install` writes), with
   `AssociatedBundleIdentifiers`, **not `SMAppService`** ("The macOS mechanism").
4. On macOS the app starts the service **through launchd** always (the login item's job, else a session job from a
   plist outside `LaunchAgents`), and spawns it as its own child only as the last fallback, so the service has one
   identity however it started, and launchd restarts it after a crash also while the app is closed.
5. The login-item and process-control logic lives **in m80d**, as subcommands with JSON output (`m80d login-item`,
   `start`, `stop`, `diagnose`); the bridge runs the m80d it carries. gaps1's IPC methods `service.login_item.get/set`
   (never built) are **dropped**: an IPC method cannot repair an item while the service is down, and one
   implementation serves the app and people without it.
6. **m80d writes its own log file** (`run --log-file default`), rotated at 10 MiB with one `.1`; this closes gaps1's
   Windows `log_path` gap.
7. **Exit codes** 0, 1, 2, 3, 4, 5, 101 and an **exit record** `m80d.exit.json` written on every exit m80d controls
   (including a panic), so a failure is explained by the service itself, with file and line for a bad config.
8. `status.service` gains `api_major` (1), `exe`, `started_by`; the version rule of "Version check"; an `update`
   flag when the app's own service runs another version of the same major.
9. A core IPC method **`service.stop`** (graceful, exit 0, so launchd does not restart it).
10. The first-run marker is the app's own `lifecycle.json` in its config directory, written **before** the login item
    is enabled; a damaged file counts as "first run done".
11. Problems: the id rule, the bounds (32 set at once; title 64, detail 256, label 32 bytes), the order, a 100 ms
    coalescing of notifications, not persisted, the three action kinds `open`, `call`, `app`.
12. Problems and activity: an `error` or `warning` problem records an activity entry of the new kind **`problem`**
    when it is set and when it clears (at most one "set" entry per id per 10 minutes); `info` problems are not
    recorded.
13. The reporters of "Problem ids" belong to the lanes that own the features (gaps1-core-host, gaps1-files-host,
    gaps1-activity-host, gaps1-stats-host, and this contract's lanes).
14. Problems and `service.stop` are served by a new **core feature `lifecycle`** (`features/lifecycle/`, in
    `CORE_FEATURES`); the IPC namespace module stays gaps1's `api/service.rs` (S2), whose content changes.
15. No "Quit and stop the service" in v1; Stop is on the Service panel ("Quitting").
16. Windows: the Run key stays; Task Manager's `StartupApproved` value is read for `blocked`; m80d started with
    `--log-file` detaches from a console it alone owns; the installer's uninstall step removes the Run value.
    Compile-checked only.
17. Packaging through Tauri's `externalBin` in a **release-only** config `tauri.bundle.conf.json` (merged with
    `--config`), so `tauri dev` and `cargo test` in `src-tauri` keep working without staged binaries.
18. An unexpected end the app recovered from stays visible as an **incident** (an info banner) until dismissed; one
    that happened while the app was closed is found through launchd's last exit status.
19. A service started outside the app is left alone (no Stop, no Restart); when it ends, the app shows stopped or
    crashed and does not start its own, except after `wrong_version`, where the other service was what blocked it.
20. Lanes: `lifecycle-host`, `lifecycle-problems`, `lifecycle-bridge` (with packaging), `lifecycle-ui`.
21. gaps1 row 36's `main.rs` work becomes a pre-committed call to `features::devices::connector`, because `main.rs`
    moves to `lifecycle-host`.
22. Problem banners sit under the page header: errors on every page, warnings and infos on Overview and on their
    area's page; at most three, then "<n> more on Overview".

## What this contract replaces in gaps1

The gaps1 text below is replaced; the rest of gaps1 (rows 3, 4, 6, 7, 9, 10, 11, 18, 24, 30, 32, 33, 36, 40) stands.
gaps1's README points here.

| gaps1 (`docs/contracts/gaps1/README.md`) | replaced by |
|---|---|
| Review record, author decision 2 (the login item is written or removed by the IPC method, never loaded or started) | the same rule for `m80d login-item on` / `off` (`ipc.md` §2); the IPC methods are dropped (author decision 5) |
| author decision 3 (`log_path` is the file standard error goes to, null on Windows in v1) | "The log", rules L1–L3 |
| author decision 11 (`start_service`'s order, its log file, `reveal_log`) | "How the app starts the service", the app commands (`ipc.md` §3) |
| "Rows and lanes": rows 2, 29 (`log_path`, Open logs), 35 | "Lanes and ownership" here |
| "Compatibility": the `service.*` part of "new methods", the `log_path` part of "new result fields", "app commands" | "Compatibility" here |
| **"Row 2 — Start at login"**, all of it: `service.login_item.get` / `.set`, `LoginItem` `{supported, enabled, path}`, its errors, the seam `LoginItem` / `LaunchAgent` / `RunKey` / `RegRunner` / `Unsupported` / `platform()` in `host/crates/m80d/src/login_item.rs` and its insertion through `ServiceOptions::extensions`, `m80ctl service login-item` | `m80d login-item [status\|on\|off\|repair] --json` and `LoginItem` with `program`, `health`, `mechanism` (`ipc.md` §2); the seam, extended, in `host/crates/m80d/src/features/lifecycle/login_item.rs` used by the subcommands (not by the running service); `m80ctl service stop\|problems` |
| "Rows 29 and 30": the `log_path` row of the table, its first bullet (`fcntl(F_GETPATH)` …, Windows null in v1), the UI sentence on "Open logs" and `reveal_log` | "The log"; the app command `reveal {"what": "log"}`; "In the app". `last_time_sync_ms` stays gaps1's (gaps1-core-host) |
| **"Row 35 — Start the service"**, all of it: `start_service` → `{"how"}`, its order, the 10 s wait, `reveal_log`, the seam `ProcessRunner` / `Spawned` / `StartEnv` in `host/ui/src-tauri/src/start.rs` | "Service states", "How the app starts the service", the app commands (`ipc.md` §3), "Seams for tests" (bridge) |
| "Row 36", seam paragraph: "`main.rs` builds the cell from `[devices] device_id` and hands it to the devices feature through `ServiceOptions::extensions`" | `main.rs` calls `m80d::features::devices::connector(&cfg, &endpoint)` (pre-committed, L7); the devices feature builds the cell and the connector in its own file (gaps1-core-host) |
| "Row 4" "Activity kinds" table | gains the row `problem` ("Problems and activity") |
| "Scaffold and shared files": S2 (`api/service.rs` with `LoginItem` and the `service.login_item.*` names; `cmd/service.rs`) | L2, L5 (same files, new content, now `lifecycle-host`'s); `cmd/stats.rs` stays S2's |
| S5 (`host/ui/src/service/types.ts`) | extended by U2 |
| "Files more than one wave touches": `main.rs` (gaps1-core-host), `host/ui/src-tauri/src/lib.rs` (gaps1-ui-core) | `lifecycle-host`, `lifecycle-bridge` |
| "Text for the authoritative documents": `ServiceInfo.log_path` in `status.md`, the new `host/docs/ipc/service.md` ("Row 2"), the IPC.md row `service.login_item.get, service.login_item.set` | "Text for the authoritative documents" here |
| "Acceptance tests": gaps1-core-host's `service.login_item.*` bullet and the log-path part of the `status` bullet; gaps1-ui-core's "Start at login", "Open logs", "Start the service" and the bridge's `start_service` / `reveal_log` tests | "Acceptance tests" here |
| "Open points": "Windows `log_path`", "packaging m80d next to the app for `start_service`" | settled here ("The log", "Packaging") |
| gaps1 fixtures `ipc_service_login_item_*.json`, `app_start_service*.json`, `app_reveal_log_error.json` | superseded, loaded by no lane (gaps1 `fixtures/README.md` says so); `fixtures/cli_login_item_*.json`, `app_*.json` here |

## Service states

The bridge's **Supervisor** (`host/ui/src-tauri/`) owns the state; the webview shows it (`m80:service`, `ipc.md` §3).

### Confirmed

The service counts as **confirmed** (state `running`) while all three hold:
1. the bridge's IPC connection to the endpoint is open (the endpoint: `M80D_SOCKET` when set, else
   `Diagnosis.endpoint` of the app's m80d, else the platform default);
2. on that connection `status` answered within 5 s of connecting (the **handshake**), and its `service.api_major`
   (absent = 1) equals the app's `API_MAJOR`;
3. since then the bridge's own **probe**, `status` every 10 s, has not missed two answers in a row (5 s each).

Losing 1 means the service is gone (classified as "Why it is not running"); failing 3 is `not_responding`; failing
2's version check is `wrong_version`. Only `running` reports `connected: true` in `m80:connection`, so pages show
their content exactly while the service is confirmed (and the service body otherwise, "In the app").

### The states

| state | meaning | what the user can do |
|---|---|---|
| `checking` | the app has just started (or re-checks after a `wrong_version` service went away) and has not decided yet; at most 1 s (*author*) | — |
| `starting` | the app is starting the service: automatically at app start when it is not reachable, or after Start | — |
| `running` | confirmed | the app's own: Restart, Stop, Open logs, Copy details; one started elsewhere: Open logs, Copy details |
| `not_responding` | connected but the probe missed twice (*author*) | Restart, Stop (own), Open logs, Copy details |
| `stopped` | not running and nothing went wrong: the user's Stop, or a normal stop the app did not ask for (exit 0) | Start, Open logs, Copy details |
| `failed_to_start` | a start ended without a confirmed service (the reason says why) | Start ("Try again"), Show the configuration file (a `config_invalid` reason), Open logs, Copy details |
| `crashed` | a confirmed service ended unexpectedly and the app is not restarting it: it gave up after the crash loop, or the service was started elsewhere | Start, Open logs, Copy details |
| `restarting` | the app (or launchd for it) is bringing the app's own service back: after Restart, after an unexpected end under the crash-loop limit, after a version restart | — |
| `wrong_version` | a service answered but speaks another `api_major` | the app's own: Restart; elsewhere: Copy details (Open logs) |

The exact actions per state: `fixtures/actions.json` (`ServiceLifecycle.actions` carries them; Open logs only when a
log file exists; nothing is offered while a stop runs).

### What moves between them

Every allowed move: `fixtures/transitions.json`; sequences with the state and crash count after each step:
`fixtures/scenarios.json` (app start with a running service, auto-start, a bad config with launchd retrying, a crash
recovered, a crash loop, crashes far apart, a crash then Restart (the count resets), Stop then Start, a service from elsewhere stopped by its owner or
crashing, a wrong version restarted or going away, not responding, no m80d, no answer). In words:

* **App start**: `checking`; the first-run step ("Start at login is on by default") runs at app start until it has
  been done once, also when the service already answers (*maintainer, 2026-11-14*); connected and confirmed →
  `running` (or `wrong_version`); not reachable → the repair of a `missing_program` item, then `starting` (automatic
  start, "How the app starts the service"); the app has no m80d → `failed_to_start` (`not_found`).
* **Starting / restarting** ends in `running`, `wrong_version`, or `failed_to_start` (the process ended first, or
  10 s without confirmation: `no_answer`).
* **An unexpected end** (the connection drops and the app did not ask for it) of the app's **own** service →
  `restarting` (macOS: launchd restarts its job itself; the app waits up to 15 s and then runs `m80d start`; Windows
  and Linux: the app starts it again after 1 s), unless it is the third counted end within 60 s → `crashed` with
  `restarts.gave_up` (macOS: the app also runs `m80d stop`, i.e. `launchctl bootout`, so launchd stops retrying). Of a
  service started **elsewhere** → `crashed`, or `stopped` when it ended normally (exit 0, record `stopped`); no restart.
* **Counted ends** (*author*: the crash loop): a failed start, a start without an answer in 10 s, an unexpected end
  of the app's own service, and a new failed exit seen while launchd keeps retrying a job in `failed_to_start` (the
  app reads `m80d diagnose` every 5 s while not running). Start and Restart reset the count; Stop is not counted.
* **Stop** (own service): `m80d stop` → `stopped` with reason `stopped_by_user`. **Restart**: `m80d stop`, then start;
  for `wrong_version` the stop does not rely on `service.stop` (another major may not have it): `m80d stop` falls back
  to launchd or a signal.
* A service from elsewhere in `wrong_version` that goes away → `checking` → the app starts its own.
* While `stopped`, `failed_to_start` or `crashed`, the bridge keeps trying to connect (every 2 s): a service that
  appears (launchd's own retry, someone's `m80d run`) is confirmed and the state becomes `running`.

### Timings (*decided by the author*)

| what | value |
|---|---|
| first connection attempt at app start | 1 s |
| confirmation of a start (handshake) | 10 s |
| probe | `status` every 10 s, 5 s each, two misses → `not_responding` |
| stop grace (`m80d stop --timeout-ms`) | 5 s, then launchd / a signal |
| crash loop | 3 counted ends within 60 s |
| restart after an unexpected end | macOS: launchd (its `ThrottleInterval` is 10 s), `m80d start` by the app after 15 s; elsewhere 1 s |
| `m80d diagnose` while not running | every 5 s, and once at every end; macOS while confirming a start: every 1 s (*maintainer, 2026-11-14*: as the bridge built it) |
| reconnect while not running | every 2 s |

### Who manages it

`ServiceLifecycle.managed` (*decided by the author*), from the service's `status` and `m80d diagnose`:
* macOS: launchd's job `dev.m80.m80d` is loaded with the service's pid → `app` when `started_by` is `app` (the
  session job), else `login_item` (`started_by` `login_item`, or `other` / absent from a plist an older `m80d install`
  wrote);
* otherwise `started_by` `app` → `app`, `login_item` → `login_item` (Windows: the Run value started it);
* everything else (`other`, a service before this contract that launchd does not run) → `elsewhere`.

`login_item` and `app` are the app's **own** service: it may stop and restart it. `elsewhere` (someone's `m80d run`
in a terminal) is left alone and named in the panel: Started by "Outside the app", the program's path (`service.exe`)
as its tooltip ("In the app").

### Version check

Once at start the bridge reads the m80d it carries (`<m80d> --version`, 2 s). Then on every handshake:
* `api_major` differs → `wrong_version` (`wrong_api`). The bridge closes its connection, does not drive that service
  (every passthrough call answers `service_down`), and re-checks every 5 s. Own → Restart (`m80d stop`, then `m80d
  start`: the session job and a healthy login item start the app's m80d; an `other_program` login item starts what it
  points at, which its row offers to change); elsewhere → named and left alone.
* Same major, own, `version` differs from the app's m80d (an update in place left the old process running) →
  `running` with `update: true`: the Service panel shows the update note "This app carries <version>. Restart the
  service to use it." ("In the app"). Not automatic: a restart drops the keyboard's link for a few seconds.
* Same major from elsewhere: used as it is.

### Incidents

`ServiceLifecycle.incident` (*author*): the last unexpected end of the app's own service the app saw (`recovered`
true once it runs again), or, at app start, a running launchd-managed service whose launchd `last_exit` is a crash
signal, a SIGKILL or a non-zero code (the previous run ended badly while the app was closed; `at_ms` null). Shown as
the incident notice on Overview ("Notices and banners") until `dismiss_incident`; a dismissed one found at start is
remembered by the service's pid in the app's state file (`incident_ack_pid`), so it is not shown again for the same
run. The end that makes the app give up
(`crashed` with `restarts.gave_up`) leaves **no open incident** (`fixtures/app_service_state_crashed_gave_up.json`): the
state itself says what went wrong in its `reason` (built from the exit record when one belongs to the ended process:
its message as `detail`, `file`, `line`, the exit code; else launchd's last exit status), and the details view has the
exit record itself through `m80d diagnose` (*maintainer, 2026-11-14*). `ServiceLifecycle` carries no exit record
member.

## Why it is not running

### Sources

1. **The exit record** m80d writes before every exit it controls ("How m80d ends"): the most precise source.
2. **The process's exit status** when the app's bridge is its parent (Windows and Linux, `Spawned::try_wait`).
3. **launchd's last exit status** for the job `dev.m80.m80d` (macOS), through `m80d diagnose` ("Reading launchd").
4. **`m80d diagnose`'s config check** (the config may have become invalid since the last start).
5. **The log's tail**: never parsed; shown in the details view and in Copy details.

### The rule (normative, in this order; `fixtures/reason_cases.json` runs every case)

1. The app has no m80d → `not_found`. Starting failed in the OS (`m80d start` error `spawn`, a spawn error) →
   `spawn_failed` with the OS message.
2. The app's own Stop caused the end → `stopped_by_user`.
3. An exit record that belongs to the ended process — its `pid` equals the pid the app knew, or, with no pid known, its
   `ended_ms` is at most 1 s before the start attempt or later, and its `pid` is not that of the last service the app
   saw (so the `stopped` record a Restart's own stop left does not explain the start that follows; *maintainer,
   2026-11-14*) — gives the kind (its `reason`), `detail` (its
   `message`), `file`, `line`, the `holder_pid` for `already_running`, and `exit` `{"code"}`.
4. Else an exit status (2. or 3.; launchd's only while launchd shows no pid for the job): a crash signal (SIGILL,
   SIGTRAP, SIGABRT, SIGFPE, SIGBUS, SIGSEGV, SIGSYS; numbers per platform in the fixture) → `crashed`; SIGKILL →
   `killed`; another signal → `terminated`; Windows codes from 0xC0000000 → `crashed` with the exception's name;
   macOS launchd code 78 → `spawn_failed` ("macOS could not run the service’s program"; m80d never exits 78); code 0
   → `stopped`; 101 → `panic`; while starting, 1–5 → their reasons ("How m80d ends"); any other code, and 1–5 after the
   service had been running → `exited`.
5. Else the config check failed → `config_invalid` (from `diagnose`).
6. Else a start that timed out → `no_answer` (with "It runs as process N but does not answer at <endpoint>. Check
   `[ipc] path` in <config>." when launchd or the lock file shows a live process).
7. Else `unknown`.

### Reason kinds

`Reason.text` templates (the bridge fills them; English). *Decided by the design* (`design/screens/desktop/states.md`
"Reason sentences", 2026-11-15; they replace the author's proposals): the sentence says what happened and never names
the signal or the exit code, which the details view and Copy details give from `Reason.exit` ("Exit: signal 11
(SIGSEGV)"). The apostrophes are typographic (U+2019). `fixtures/reason_cases.json` `texts` holds these strings (since
wording-host changed the bridge's texts, 2026-11-15).

| kind | text |
|---|---|
| `not_found` | This app’s copy of the service is missing. Reinstall MASS80 Manager. |
| `spawn_failed` | The service could not be started: <error>. / launchd code 78: macOS could not run the service’s program. |
| `no_answer` | The service started but did not answer within 10 seconds. |
| `already_running` | Another copy of the service is already running (process <pid>). / Without a pid: Another copy of the service is already running. |
| `config_invalid` | The service’s configuration file has a mistake on line <n>. / Without a line: The service’s configuration file could not be used. |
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
| `wrong_api` | The running service (version <v>) is newer than this app works with. / When its `api_major` is lower than the app's `API_MAJOR`: The running service (version <v>) is older than this app works with. |
| `not_responding` | The service is running but has stopped answering. |

The older `wrong_api` sentence is a second template, `texts` key `wrong_api_older` (beside `spawn_failed_launchd`,
`already_running_nopid`, `config_invalid_noline`); the protocol numbers move to the details view ("PROTOCOL").

`detail` carries the service's own message (for `config_invalid` the TOML parser's message with the line and the
offending line of the user's own config file: `fixtures/exit_record_config_invalid.json`). The service body shows a
`detail` whose `source` is not `app` in a mono block; an `app` detail (`no_answer`'s "It runs as process N …") follows
the reason text in the paragraph ("In the app").

### Reading launchd

* **Last exit status**: `launchctl list` (no label argument) prints three tab-separated columns PID, Status, Label;
  the job's line gives its pid (`-` when not running) and its last exit status, "a negative number is the negative of
  the signal which stopped the job" (launchctl(1), `list`). The line whose label equals `dev.m80.m80d` exactly is
  used; no line = not loaded. `fixtures/launchctl_cases.json` `list`. (`launchctl print` is not used: its output "is
  not API".)
* **Turned off by the user**: `launchctl print-disabled gui/<uid>`, the `disabled services` block: `"dev.m80.m80d" =>
  disabled` (or `=> true` on older systems) means disabled. `fixtures/launchctl_cases.json` `print_disabled`. Whether
  macOS 13+ records a LaunchAgent switched off in System Settings → General → Login Items there is to be verified on
  the owner's Mac (open point 1).

## How m80d ends

### Exit codes of `m80d run` (*decided by the author*; `fixtures/exit_codes.json`)

| code | reason | when |
|---|---|---|
| 0 | `stopped` | SIGTERM, SIGINT (Ctrl-C), `service.stop` |
| 1 | `failed` | any other failure before the service runs (runtime, lock file I/O, connector) |
| 2 | `usage` | the command line is not understood (clap's own code; `main` parses with `try_parse` to write the record first) |
| 3 | `already_running` | another m80d holds the instance lock (was 1) |
| 4 | `config_invalid` | `config.toml` unreadable or invalid, or an invalid `--endpoint` / override (was 2) |
| 5 | `socket` | the IPC socket or pipe cannot be created (was 1) |
| 101 | `panic` | a panic on the main thread |

Small numbers on purpose: launchd itself reports 78 when it cannot run a program, so m80d avoids the sysexits range.
The control subcommands keep 0 / 1 (`ipc.md` §2).

### The exit record

`<lock file's directory>/m80d.exit.json` (default `<data dir>/m80d.exit.json`; a test passing `--lock-file` in a
temporary directory gets its record there), `ExitRecord` of `ipc.md` §1, written atomically (temporary file +
rename) by `m80d run` before it exits with any code of the table, after the log file is opened (or failed to open):
* `message`: the error's full text, as printed to the log (`m80d: <message>`), at most 2048 bytes;
* `config_invalid`: `file` (the config path) and `line` (from the TOML error's span, 1-based; also for a validation
  error of a known key when its line can be found; null otherwise);
* `already_running`: `holder_pid`, the pid recorded in the lock file;
* `panic`: a **panic hook** (`std::panic::set_hook`, installed first thing in `run`) logs `panic: <message> at
  <file>:<line>:<col>` at error level and writes the record (reason `panic`, code 101) before the default hook runs.
A crash by a signal writes nothing (the exit status says it). A record that cannot be written is logged at warn and
ignored. The panic hook also runs for a panic the runtime catches (a task's): the process then goes on, and the record
it wrote is replaced at its next exit (*maintainer, 2026-11-14*, as built). `m80d print-config` is not `m80d run`: it
keeps exit 2 for a config it cannot use (as built; an existing test). Never in tests' real directories (the record goes next to the lock file). `fixtures/exit_record_*.json`.

## The log

* **L1.** `m80d run --log-file <PATH|default>` writes the log (the built `tracing` format, no ANSI colours) to that
  file instead of standard error. `default` = `m80_ipc::paths::log_file()`: macOS `~/Library/Logs/m80d.log` (the
  built login item's file), Windows `%LOCALAPPDATA%\m80\m80d.log`, Linux `$XDG_STATE_HOME/m80d.log`, else
  `~/.local/state/m80d.log`. The directory is created; on Unix the file is 0600. The file is opened before the config
  is loaded, so a config error is in it. *Decided by the author.*
* **L2.** Rotation: when the file passes 10 MiB (at open and while writing) it is renamed to `<name>.1` (replacing the
  previous `.1`) and a new file starts: at most about 20 MiB. A log file that cannot be opened: the service logs to
  standard error as before and sets the problem `service.log_file`.
* **L3.** `status.service.log_path` = the file of L1 when m80d writes one; else gaps1's rule, kept: the regular file
  standard error is written to (macOS `fcntl(F_GETPATH)`, Linux `/proc/self/fd/2`, in an FFI module that opts in to
  `unsafe_code` like the GPU and idle modules), null for a terminal, a pipe or nothing. Windows: the L1 file; null
  without `--log-file`. So the value is set whenever the app, the login item or `m80d install` started the service.
* The login item's plist keeps `StandardOutPath` / `StandardErrorPath` on the same file (it catches what is written
  before the log opens); the app's spawn appends standard error to it for the same reason.
* What the lifecycle code logs: no environment, no config contents other than the parser's error message.

**Log tail bounds** (`m80d diagnose --log-lines N`, the app's `service_log`, the details view): at most the last
256 KiB of the file are read (never the whole file); when more exist, the first partial line is dropped; lines are
split on `\n` with a trailing `\r` removed; invalid UTF-8 is replaced (U+FFFD); each line is cut to 2000 bytes at a
character boundary; at most N lines, N 0–500 (more is clamped); `truncated` is true when lines or bytes were left out.
`fixtures/log_tail_cases.json`.

## Start at login

### Start at login is on by default

**The app's first run on a computer** (*decided by the maintainer*; details *by the author*). The step runs at app
start, whether or not the service already answers, until it has been done once (the state file exists; *maintainer,
2026-11-14*):
1. The app reads its state file `lifecycle.json` in its own config directory (Tauri's `app_config_dir` for
   `dev.m80.manager`: macOS `~/Library/Application Support/dev.m80.manager/`, Windows `%APPDATA%\dev.m80.manager\`,
   Linux `$XDG_CONFIG_HOME/dev.m80.manager/`): `{"v": 1, "first_run_ms": uint | null, "login_item_default":
   "enabled" | "already_on" | "blocked" | "unsupported" | "failed" | "unknown", "notice": "login_item_enabled" |
   "login_item_repaired" | null, "incident_ack_pid": uint | null}`.
2. **Absent**: first run. The app writes the file **first** (`login_item_default` provisional), and only if that
   succeeded runs `m80d login-item status`; `off` and supported → `m80d login-item on` → `enabled` with the notice
   `login_item_enabled`; an existing item → `already_on` (a `missing_program` one is repaired, notice
   `login_item_repaired`); `blocked` → `blocked` (left alone); not supported → `unsupported`; `on` failed → `failed`
   (no retry; the switch shows the state). If the file cannot be written, nothing is enabled (so a broken directory
   can never make the app re-enable at every start).
3. **Present and valid**: not a first run; the app never writes the login item by itself again, except the repair of
   a `missing_program` item (which exists: the user wanted it).
4. **Present but unreadable or malformed**: counted as a first run already done; rewritten with
   `login_item_default: "unknown"`; nothing is enabled.
5. **The notice** is shown while `notice` is set (also at later starts if the app quit before the user saw it) and
   cleared by `ack_notice` ("Keep it on", or "Turn off", which also switches the item off; the repaired notice's
   "Dismiss").

`fixtures/first_run_cases.json`, `app_state_file_*.json`. The app writes the login item only: (a) at the first run,
(b) when the user turns the switch on, (c) to repair a `missing_program` item, (d) when the user picks "Use this app's
copy" for an `other_program` item. Never otherwise; turning the switch off removes the item, so (c) cannot bring it
back.

### Health

`LoginItem.health` (`ipc.md` §2), in this order (`fixtures/login_item_health.json`): no item → `off`; the program
does not exist → `missing_program`; the user turned it off (macOS `print-disabled`, Windows `StartupApproved`) →
`blocked`; the program is the asking m80d → `ok`; another existing m80d → `other_program`. Linux → `unsupported`.

### The macOS mechanism: LaunchAgent, not SMAppService (*decided by the author, to be confirmed*)

Evaluated: `SMAppService.agent(plistName:)` (macOS 13+, a LaunchAgent plist inside the bundle under
`Contents/Library/LaunchAgents/`, `BundleProgram` relative to the bundle, listed under the app's name in System
Settings → General → Login Items, `status` readable: enabled, requires approval, not registered, not found) against
the hand-written LaunchAgent `~/Library/LaunchAgents/dev.m80.m80d.plist` that `m80d install` writes today.

| | SMAppService | hand-written LaunchAgent |
|---|---|---|
| signing / notarisation | needs a properly signed app (the system ties the item to the app's code signature); an unsigned or ad-hoc build is not a supported case | none needed; a notarised release signs m80d anyway (Tauri signs `externalBin`) |
| development build | `tauri dev` runs a bare binary with no bundle: there is nothing to register | works (points at whatever m80d the developer runs) |
| the Tauri bridge | ServiceManagement is Objective-C / Swift: an `objc2-service-management` dependency and `unsafe` FFI in the app crate, plus the plist placed in the bundle by Tauri's bundle config | files and `launchctl`, which m80d already does; the bridge only runs its m80d |
| macOS versions | 13 and later only (the project names no minimum; Tauri 2's default is 10.13), so a second mechanism is needed for older systems | every version |
| people without the app (`m80d install`) | cannot use it (no bundle) | the same file and label |
| app moved or deleted | follows a moved bundle | breaks; the app repairs it at its next start ("Moved, deleted, updated") |
| name in Login Items | the app's | `AssociatedBundleIdentifiers` (macOS 13+) names the app when it and m80d are signed by the same team; otherwise "m80d" |
| user's off switch readable | `status` | `launchctl print-disabled` (to verify, open point 1) |

Chosen: **the LaunchAgent**, one mechanism for the app, development builds, `m80d install` users and every macOS
version, behind the `LoginItem` trait. If the owner later ships Developer-ID-signed releases and wants the app's name
and approval state on all macOS 13+ systems, an `SmAppService` implementation of the same trait can replace it on
signed builds without changing anything else (open point 3).

### The plist

`install::launchd::plist` gains `AssociatedBundleIdentifiers` = `[dev.m80.manager]` after `Label`; `ProgramArguments`
is `[<m80d>, run, --log-file, default, --started-by, login-item]` (+ `m80d install`'s extra arguments); the rest is as
built (`RunAtLoad`, `KeepAlive` `SuccessfulExit` false, `ThrottleInterval` 10, `ProcessType` Background,
`StandardOutPath` / `StandardErrorPath` the log file). Byte-exact texts: `fixtures/login_item_files.json` (login item,
session job with `--started-by app`, `install -- --endpoint …`). An older plist (written by a built `m80d install`)
keeps working: its service reports `started_by` `other` and is recognised by launchd's pid ("Who manages it").

### How the app starts the service

* **macOS**: `<m80d> start --json` (`ipc.md` §2): the login item's job (repaired first when its program is missing),
  else a **session job** (the same plist with `--started-by app`, written to `<data dir>/launchd/` and bootstrapped
  into `gui/<uid>`: launchd runs and restarts it until logout, but it is not a login item, since it is not in a
  `LaunchAgents` directory), else, when launchd refuses (for example no GUI session, or the label disabled), a
  detached spawn. *Decided by the author*: the service is launchd's in every normal case, so its identity (for macOS's
  privacy consents, such as Accessibility for Deck's hotkeys) is the same however it started, and a crash is
  restarted by launchd even while the app is closed.
* **Windows, Linux**: the bridge spawns `<m80d> run --log-file default --started-by app` itself, detached
  (`ProcessRunner::spawn_detached`), so it holds the child and reads its exit status while the app runs. A service the
  Run value started at login is not the app's child: its end is explained by the exit record only.
* `<m80d>` = `$M80D_BIN` when set (development), else `m80d` (`m80d.exe`) next to the app's executable (the bundle,
  "Packaging"), else `m80d` on `PATH` (development); none → `not_found`.

### Moved, deleted, updated

* **Updated in place** (same path): the login item keeps pointing at the same `Contents/MacOS/m80d`, so it keeps
  working; the old process runs until restarted, and the version check offers the restart (`update`) or requires it
  (`wrong_version`).
* **Moved**: the item points at a missing program → at login launchd cannot run it (`launchctl list` status 78); at
  the app's next start `health` is `missing_program`, the app runs `m80d login-item repair` (the program becomes the
  new path, the other arguments stay), shows the notice `login_item_repaired` once, and starts the service.
* **Copied** (two copies of the app): the item points at the other copy, which exists → `other_program`; nothing is
  changed by itself; the switch row says so and offers "Use this app’s copy".
* **Deleted**: the item stays and launchd fails to run it at each login, silently (nothing can run to notice). Undone
  by turning the switch off before deleting the app, by reinstalling the app (which repairs it) or by removing
  `~/Library/LaunchAgents/dev.m80.m80d.plist`. The app's documentation (`host/ui/README.md`) says so.

### Windows (compile-checked only)

The Run value `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\m80d` (gaps1, kept): Microsoft's documented per-user
mechanism without administrator rights; a logon scheduled task would need them, a Startup-folder shortcut needs COM
for the `.lnk`, and a `StartupTask` needs MSIX packaging, which Tauri does not build. The command line is
`"<m80d.exe>" run --log-file default --started-by login-item` (`fixtures/login_item_files.json`). `blocked`: the value
`m80d` under `…\Explorer\StartupApproved\Run` whose first byte is `03` (Task Manager → Startup apps → Disabled; `02`
is enabled; the format is observed, not documented: anything else counts as enabled). `m80d run --log-file …` started
without a console of its own frees the console it alone owns (`GetConsoleProcessList` = 1 → `FreeConsole`, in
`features/lifecycle/windows.rs`), so a login start shows a console window for a moment only. The NSIS installer's
uninstall step runs `m80d.exe stop` and `m80d.exe login-item off` (an installer hook in `src-tauri`).

### Linux

Not supported in the app (`unsupported`: the switch is disabled with "Not available on this system"); `m80d install`
(systemd user unit) stays for terminal users. The app still starts the service at app start.

### Uninstalling and what stays

The switch **off** removes the login item only (the plist / the Run value); it does not stop the running service, and
leaves the configuration and data directory, the log files, the exit record, the session plist and the app's state
file. `m80d uninstall` also unloads the job (built). Removing the app leaves the same files; the README of the app
lists them (`~/Library/Application Support/dev.m80.m80d/`, `dev.m80.manager/`, `~/Library/Logs/m80d.log*`).

## Packaging: the app carries the service

*Decided by the author.*
* The bundle carries `m80d` and `m80ctl` as Tauri sidecars (`bundle.externalBin: ["binaries/m80d",
  "binaries/m80ctl"]`): macOS `MASS80 Manager.app/Contents/MacOS/m80d` and `m80ctl`, Windows next to the app's
  executable. They are built from the same tree as the app (`host/` workspace, release profile), so the app's m80d
  is the version the app was tested with.
* The setting lives in a **release-only** config `host/ui/src-tauri/tauri.bundle.conf.json`, merged by `tauri build
  --config src-tauri/tauri.bundle.conf.json`, so `tauri dev` and `cargo test` in `src-tauri` need no staged binaries
  (Tauri's build script would otherwise demand them).
* `host/ui/scripts/bundle.mjs`: builds `m80d` and `m80ctl` (`cargo build --release -p m80d -p m80ctl` in `host/`, for
  the target triple; for `universal-apple-darwin` both architectures joined with `lipo`), copies them to
  `src-tauri/binaries/<name>-<triple>[.exe]` (git-ignored), then runs the release build with the config above.
* Signing and notarisation (macOS, Developer ID, hardened runtime) sign the sidecars with the app; nothing in this
  contract needs an entitlement. The identity and the notarisation steps are packaging's open point (open point 6;
  also the media contract's M2).
* `m80ctl` in the bundle is for people and scripts (`/Applications/MASS80 Manager.app/Contents/MacOS/m80ctl`); the app
  does not use it.

## Quitting

*Decided by the maintainer*: closing the window or quitting the app never stops the service (it is a background
service; the keyboard keeps its clock, stats and Quick Actions). *Decided by the author*: the app offers **no "Quit and
stop the service"** in v1: Stop is on the Service panel, and quitting afterwards is a second, deliberate step; one more
menu item would be one more way to switch the keyboard's features off by accident.

A menu-bar or tray presence (not added) would change only where the state shows: the Supervisor runs in the bridge,
not in the webview, and is created in `setup`, independent of the window; a tray would keep the app process alive
after the window closes, show the same `ServiceLifecycle` (a dot and the state word) and offer Open, Restart, Stop and
Quit from the same commands. Nothing in this contract needs to change for it.

## Problems

The second layer of decision 4: the service is up, but something needs the user's attention. A problem is a
condition, not an event: it is **set** while the condition holds and **cleared** when it passes.

* The list is the core's (`status.problems`, topic `problems`, `ipc.md` §1); every feature and the core report into it
  through the seam below. It is in memory only: a new service run starts empty.
* At most **32** problems set at once (a `set` of a new id beyond that is dropped and logged at warn); `title` 1–64
  bytes, `detail` 0–256 bytes, action `label` 1–32 bytes, cut at a character boundary (`fixtures/problems_bounds.json`).
* Order: `error`, `warning`, `info`; within a severity the newest `since_ms` first; then `id`
  (`fixtures/problems_order.json`).
* A `set` of a set id updates severity, title, detail and action and keeps `since_ms`; an identical `set` changes
  nothing; a `clear` of an id that is not set does nothing.

### What a problem may say

`title` and `detail` are for people: what is wrong and what to do, in one or two sentences. They may name ports,
paths of the service's own files, device facts, OS and device error messages, versions, counts and configuration
keys. They never carry file contents, text typed or sent as keystrokes, clipboard contents, media titles, artists or
artwork, Quick Action commands or arguments, plugin data or credentials (the activity history's rule, gaps1 "Row 4").
The review of each reporter checks this.

### Problem ids (allocation record; a new id is added here by the maintainer, for exactly one feature)

Each `area` (the id's first part, also `Problem.feature`) belongs to one feature of the service, the one that reports
it (the first `register` of an area claims it).

| id | severity | set while | cleared | action | reported by (feature) | lane |
|---|---|---|---|---|---|---|
| `service.log_file` | warning | the log file of `--log-file` could not be opened | never in this run | — | lifecycle | lifecycle-host |
| `link.port_busy` | error | the link waits and its last attempt failed to open the keyboard's port because another program holds it (Unix `EBUSY`; Windows `ERROR_ACCESS_DENIED` or `ERROR_SHARING_VIOLATION`) | the next open succeeds, or the last attempt failed for another reason | — | lifecycle | lifecycle-problems |
| `link.port_denied` | error | the same with "permission denied" (Unix `EACCES`, `EPERM`) | as above | — | lifecycle | lifecycle-problems |
| `link.incompatible` | error | the handshake refused the device (another protocol major: title "The keyboard’s firmware is newer than this app" or "…older than this app"; a frame limit under 256: "The keyboard’s firmware cannot talk to this app") | the next session is linked, or the last attempt failed for another reason | `open` `device`; none when the firmware is older (*design*: no button until the app can update firmware) | lifecycle | lifecycle-problems |
| `devices.safe_mode` | warning | the link is not linked and `devices.list` (enumerated every 5 s while not linked) shows a `chip_port` and no `keyboard` port (gaps1 row 32) | linked, or no `chip_port` | `open` `device` | devices | gaps1-core-host |
| `time.sync_refused` | warning | the device answered TIME_SET with ERR (after a handshake, hourly, or `time.sync`); detail: the device's message | the next TIME_SET is answered ok, or the session ends | `call` `time.sync` "Try again" | time | gaps1-core-host |
| `files.no_card` | warning | linked and the device reports `sd_total` 0 | `sd_total` > 0, or the session ends | `open` `files` | files | gaps1-files-host |
| `files.card_full` | warning | linked and `sd_free` < max(16 MiB, 1 % of `sd_total`) | `sd_free` ≥ max(32 MiB, 2 %), or the session ends | `open` `files` | files | gaps1-files-host |
| `profile.sync_failed` | error | `Profile.error` is set (the profile sync failed); detail: the error's message | the next sync succeeds, or the session ends | `open` `computers` | profile | gaps1-activity-host |
| `stats.disabled` | info | `[stats] enabled = false` at start | never in this run | — | stats | gaps1-stats-host |
| `fw.recovery` | error | the journal says a write to a keyboard started and did not verify (`write_interrupted`), set at the end of such a job and at every service start while it holds (`docs/contracts/fw-update/` "Problems") | a later job verifies a write to that keyboard; that keyboard links running m80fw | `open` `device` | fw | fw-host |
| `fw.unconfirmed` | warning | the last job ended `stopped` / `unconfirmed`, `unconfirmed_no_previous` or `not_started` and that keyboard has not confirmed a start since; detail: one of three (`docs/contracts/fw-update/fixtures/problem_cases.json`) | the keyboard links and INFO shows `boot_count` 0; a later job ends | `open` `device` | fw | fw-host |

Examples of every id: `fixtures/problems_examples.json`; the table as data: `problems_allocation.json`. The link and
device problems end with the session because the condition can no longer be observed. Suggested for later contracts
(not allocated): `deck.accessibility` (hotkeys need macOS's Accessibility consent), `media.helper_denied`,
`sound.unavailable`, `plugins.*`, `power.*`.

### Problem wording (*decided by the design*, 2026-11-15)

`title` and `detail` of every allocated id, from `design/components/desktop/banner.md` "Problem wording" (they replace
the contract's proposals and the link reporter's of L-D9; apostrophes typographic, U+2019). The reporters fill the
placeholders. `fixtures/problems_examples.json` carries them for every id of this table (the `service.log_file` and
`link.*` examples since wording-host changed the code that is tested against them, 2026-11-15); the `fw.*` examples
are the fw-update contract's (`docs/contracts/fw-update/fixtures/problem_cases.json`).

| id | title | detail |
|---|---|---|
| `service.log_file` | The MASS80 service cannot write its log file | <path>: <OS message>. Nothing is logged until the file can be written. |
| `link.port_busy` | Another program is using the keyboard’s port | <port> is open in another program, such as a serial monitor or a flashing tool. Close that program and the keyboard connects by itself. |
| `link.port_denied`, on Linux | No permission to open the keyboard’s port | <port>: permission denied. On Linux, add your user to the dialout group and log in again. |
| `link.port_denied`, on macOS and Windows | No permission to open the keyboard’s port | <port>: permission denied. |
| `link.incompatible`, the keyboard's protocol is higher (firmware newer) | The keyboard’s firmware is newer than this app | The keyboard speaks protocol <n>; this app speaks protocol <m>. Update MASS80 Manager. |
| `link.incompatible`, the keyboard's protocol is lower (firmware older) | The keyboard’s firmware is older than this app | The keyboard speaks protocol <n>; this app speaks protocol <m>. Install newer firmware on the keyboard. |
| `link.incompatible`, any other reason (no protocol number in the refusal, such as a frame limit under 256) | The keyboard’s firmware cannot talk to this app | The connection could not be set up: <message>. Newer firmware on the keyboard may fix it. |
| `devices.safe_mode` | The keyboard is in safe mode or flash mode | Only its own USB port is present (303a:1001), not the normal one. Device shows the ways out. |
| `time.sync_refused` | The keyboard did not accept the time | The keyboard answered: <message>. |
| `files.no_card` | No SD card in the keyboard | Wallpapers, files and plugins need a card. Insert one; nothing else is needed. |
| `files.card_full` | The keyboard’s SD card is almost full | <free> free of <total>. Delete files you no longer need. |
| `profile.sync_failed` | The keyboard did not take this computer’s settings | the error's message, as the service has it |
| `stats.disabled` | Stats are turned off | [stats] enabled = false in <config path>, so the keyboard shows no live stats. |

* <port> is the port's path ("/dev/cu.usbmodem1101", "COM5"), or "The keyboard’s port" when the service does not know
  it; the detail then starts with it ("The keyboard’s port is open in another program, …", "The keyboard’s port:
  permission denied.").
* <n> is the keyboard's protocol and <m> this app's, from the link's refusal; <message> is the link's own reason
  ("device max_frame 64 is below the minimum of 256"), with no full stop of its own. <message> of `time.sync_refused`
  is the device's message; <OS message> of `service.log_file` the OS error ("Permission denied (os error 13)").
* `link.incompatible` carries the action `open` `device` "Open Device" when the firmware is newer and for any other
  reason, and no action when it is older (the design shows no button there until the app can update firmware).
* Action labels: "Open Device", "Open Files", "Open Computers", "Try again" (as allocated).

### Seam: reporting problems (owner lifecycle-problems; reporters in the lanes of the table)

In `host/crates/m80d/src/features/lifecycle/problems.rs`, re-exported from the feature module:

```rust
/// One problem a feature sets; the registry stamps `since_ms` and `feature` (the id's area).
#[derive(Debug, Clone, PartialEq)]
pub struct NewProblem {
    /// An id this sink was registered for.
    pub id: &'static str,
    pub severity: m80_ipc::api::service::Severity,
    /// Cut to 64 bytes at a character boundary.
    pub title: String,
    /// Cut to 256 bytes; may be empty.
    pub detail: String,
    pub action: Option<m80_ipc::api::service::ProblemAction>,
}

/// Where a feature sets and clears its problems. Never blocks, never fails; callable from any task, including the
/// controller (`on_event`, `on_linked`, `on_unlinked`).
pub trait ProblemSink: Send + Sync + std::fmt::Debug + 'static {
    /// Sets or updates `p.id`. An id this sink was not registered for is dropped (logged at warn).
    fn set(&self, p: NewProblem);
    /// Clears `id` (nothing when it is not set).
    fn clear(&self, id: &'static str);
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ProblemError(pub String);

/// The service's problems, owned by the core feature `lifecycle`.
pub struct Problems { /* ... */ }

impl Problems {
    /// Claims `ids` (`<area>.<name>` as `ipc.md` §1, allocated in "Problem ids") for `feature` and returns the sink
    /// that sets them. Called from the feature's `start`. Err if an id is invalid or already claimed, or its area
    /// belongs to another feature.
    pub fn register(
        &self,
        feature: &'static str,
        ids: &[&'static str],
    ) -> Result<std::sync::Arc<dyn ProblemSink>, ProblemError>;
    /// The problems set now, in the order of "Problems" (`status.problems`; tests read it).
    pub fn list(&self) -> Vec<m80_ipc::api::service::Problem>;
    /// Changes: the value increases after every change of the list.
    pub fn watch(&self) -> tokio::sync::watch::Receiver<u64>;
}

/// The service's problems (the lifecycle feature is a core feature: always present).
pub fn problems(h: &crate::service::ServiceHandle) -> std::sync::Arc<Problems>;
/// Forwards the topic `problems` to one IPC connection (`Feature::subscribe` of the lifecycle feature).
pub fn forward(h: &crate::service::ServiceHandle, out: crate::feature::NotifySink) -> tokio::task::JoinHandle<()>;
```

Rules: a reporter registers in its feature's `start` and keeps the sink; it clears what it set when the condition
passes and in `on_unlinked` for the session-bound ids; it never sets a problem from its `build`. Problems are core: a
test service always has them (`WithoutFeatures` cannot leave `lifecycle` out).

**Stub** (pre-commit L1): the types and signatures above; `register` checks the id syntax and refuses a claimed id or
area; the sink keeps problems in memory; `list` sorts them (no cutting, no limit); `watch` counts changes; `forward`
sends the list on subscribe and after every change (no coalescing); no activity entries. So a reporter's tests check
their problems through `problems(&h).list()` before lifecycle-problems merges, and keep passing after.

### The link reporter (lifecycle-problems)

m80-link's supervisor keeps the cause of its waiting state, additive (`host/crates/m80-link/src/supervisor.rs`;
`LinkState` and `convert.rs` do not change):

```rust
/// Why the link waits, as far as the supervisor can tell (for the service's problems).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WaitCause {
    /// The connector found no matching device (`ErrorKind::NotFound` from the auto connector).
    NoDevice,
    /// Opening the port failed because another program holds it: Unix `ErrorKind::ResourceBusy` (EBUSY); Windows raw
    /// OS error 5 (ERROR_ACCESS_DENIED) or 32 (ERROR_SHARING_VIOLATION).
    PortBusy,
    /// Opening the port was refused: Unix `ErrorKind::PermissionDenied` (EACCES, EPERM).
    PortDenied,
    /// The handshake refused the device; `device_proto` from "device speaks protocol N (host supports M)".
    Incompatible { device_proto: Option<u32>, message: String },
    /// Anything else (timeouts, a lost session, other I/O errors).
    Other,
}
impl LinkHandle {
    /// The cause of the current `Waiting` state; None while not waiting.
    pub fn wait_cause(&self) -> Option<WaitCause>;
    pub fn watch_wait_cause(&self) -> tokio::sync::watch::Receiver<Option<WaitCause>>;
}
```

The lifecycle feature's link reporter watches it: `PortBusy` / `PortDenied` set `link.port_busy` / `port_denied` with
the matching port's path from `h.devices()` (enumerated off the controller task) in the detail; `Incompatible` sets
`link.incompatible`; every other cause and a linked session clear all three.

### Problems and activity (*decided by the author*)

The lifecycle feature records through the activity seam (gaps1 "Row 4"; kind **`problem`**, owner `lifecycle`, lane
lifecycle-problems; row added to gaps1's "Activity kinds"):

| recorded when | `title` | `detail` | `data` |
|---|---|---|---|
| an `error` or `warning` problem is set (not when it is only updated), at most once per id per 10 minutes | the problem's title | its detail, cut to 128 bytes | `{"event": "set", "id", "severity", "feature"}` |
| it is cleared, when its "set" was recorded | the problem's title (*design*, 2026-11-15: a cleared entry keeps the problem's own title; was `Resolved: <title>`) | `Resolved` (*maintainer*, 2026-11-15: was empty; readers that do not know the kind still see that it cleared) | `{"event": "cleared", "id", "severity", "feature"}` |

`info` problems are not recorded. With no activity feature (`activity(h)` None) nothing is recorded.
`fixtures/activity_problem_entries.json`. Overview's Recent (`design/screens/desktop/overview.md`) words the kind from
`data`: `set`, the entry's title / detail on a neutral tile with `alert` in `color.error` (`severity` `error`) or `warn`
in `color.warn` (`warning`); `cleared`, the same title / "Resolved" with `check` in `color.ok`.

## In the app

The webview (`host/ui/src/lifecycle/`, lifecycle-ui) shows the Supervisor's state and the service's problems. Every
string here is *decided by the design* (`design-system` f8724c5..e26eb6d, approved by the owner; it answered L-D1 to
L-D9); the design files are the reference for layout, glyphs, colours and the
states not repeated here: `design/screens/desktop/states.md` (the service bodies, the Start at login line, the reason
sentences), `design/screens/desktop/overview.md` and `device.md` (the Service panel, the Start at login row and its
notes, the update note, Recent), `design/components/desktop/sidebar.md` (the service row), `banner.md` (problem
banners, notices, problem wording), `dialog.md` (Details), `status-pill.md` (the service pill), `empty-state.md`,
`button.md`, `panel.md` (the actions row), `app-shell.md`, `design/foundations/wording.md`,
`design/patterns/absent-data.md`; renders in `design/reference/png/desktop/graphite/`: `state-service-starting.png`,
`state-service-stopped.png`, `state-service-failed.png`, `state-service-details.png`, `state-service-crashed.png`,
`state-service-wrong-version.png`, `overview-notices.png`, `overview-incident.png`, `device-service-notes.png`,
`state-port-busy.png`, `state-safe-mode.png`. Apostrophes in the copy are typographic (’). The old render
`state-service-down.png` is superseded.

### Where the state shows

| place | what |
|---|---|
| sidebar foot (the built service row) | dot and words per state (below); the version while `running`; status only, not a target |
| every page body while not `running` | the **service body** of the state (it replaces the built "Service not running" empty state; `DeviceGate` and Overview already render it); the sidebar and the page header stay; no problem banners above it |
| Overview, Service panel | a summary: the service pill, Version (with the update note), Started by, Running for, Start at login (a compact row) |
| Device, Service panel (when the Device page is built) | the pill, Start at login (with its caption and notes), Version (with the update note), then an actions row: Restart, Stop, Open logs and the link Copy details. Until then Overview's panel ends with this actions row (`overview.md` "Open points") |
| under the page header | one stack: the problem banners, and on Overview the first-run, repaired and incident notices |
| a dialog | the details view, "What happened" |

| state | sidebar dot, words | body title | body paragraph |
|---|---|---|---|
| `checking` | off, "Connecting to the service" | — (one line "Connecting to the MASS80 service", after 300 ms) | |
| `starting` | off, "Starting the service" | "Starting the MASS80 service…" | "This takes a few seconds." |
| `running` | ok, "Service running" + version | — | |
| `running` while `stopping` | off, "Stopping the service" | — | |
| `not_responding` | warn, "Service not responding" | "The MASS80 service is not responding." | reason text; started outside the app, then "It was started outside this app, so the app leaves it alone." |
| `stopped` | off, "Service stopped" | "The MASS80 service is stopped." | reason text, then "The keyboard keeps working, but stats, Quick Actions, time sync and file transfers need the service." |
| `failed_to_start` | error, "Service did not start" | "The MASS80 service did not start." | reason text; the service's message in a mono block (at most 8 lines; the details view has the rest) |
| `crashed` | error, "Service quit unexpectedly" | "The MASS80 service quit unexpectedly." | reason text, then with `restarts.gave_up` "It stopped 3 times within a minute, so the app stopped restarting it." (`restarts.limit`; `window_s` 60 is "a minute", else "<n> seconds"), or for a service started outside the app "It was started outside this app, so the app did not restart it."; the service's message in a mono block when there is one |
| `restarting` | off, "Restarting the service" | "Restarting the MASS80 service…" | after an unexpected end (an `incident` not yet `recovered`): its reason text, then "The app is starting it again."; after Restart or a version restart: "This takes a few seconds." |
| `wrong_version` | warn, "Service needs a restart" (own) / "Service cannot be used" (elsewhere) | "This app cannot use the running MASS80 service." | reason text, then own: "Restart it to use this app’s version, <app.m80d_version>."; elsewhere: "It runs from <service.exe>, outside this app. Stop it, and this app starts its own." |

Buttons, from `actions` in their order, the first one primary: `start` "Start the service" (`stopped`, and `crashed` of
a service started outside the app) / "Try again" (`failed_to_start`, and `crashed` after the app gave up); `restart`
"Restart the service"; `stop` "Stop the service" (in a body only in `not_responding`); `show_config` "Show the
configuration file"; `open_logs` "Open logs". Then the links "Show details" (opens the details view; when there is a
reason or a log file; `not_found` has none) and "Copy details" (`copy_details`; toast "Details copied"). A failed
`reveal`: toast "Could not open the logs: <message>" / "Could not show the configuration file: <message>". The foot
line of the stopped, failed and crashed bodies: "Or start it from a terminal with m80d run. This window reconnects by
itself."; of `not_responding`: "This window reconnects when the service answers again."; `wrong_version` has none. A
failed start the user did not ask for (the automatic start, launchd's retry) shows the same body as after "Try again".

**The Start at login line** closes the body in `stopped`, `failed_to_start`, `crashed` and `wrong_version` (both forms
of each) and in no other state, so a service that fails at every login can be turned off with none running (the app
commands work while the service is down). From `login_item`: on (`ok`, `other_program`, `missing_program`) "Start at
login is on." with the link "Turn off" (`set_login_item {"enabled": false}`); off: "Start at login is off." with "Turn
on" (`set_login_item {"enabled": true}`); `blocked`: "Start at login is turned off in System Settings." (Windows: "Start
at login is turned off in Task Manager."), no link; `unsupported`, `unknown`: no line. While the change runs the link
is disabled, then the line shows the new state; an error: toast "Could not change Start at login: <message>" and the
line stays. The notes for another copy or a missing program stay on the Service panel.

### The Service panel

* **Pill**: "Running" (ok dot); "Stopping…" (off dot) while `stopping` after Stop; "Restarting…" (off dot) while the
  stop half of a Restart runs. Every other state replaces the page body, so the pill has no other word.
* **Version**: `service.version`. With `update`: the running service's version, and under it the update note "This app
  carries <app.m80d_version>. Restart the service to use it.", with the small "Restart" (`restart_service`) on Overview
  (on Device Restart is in the actions row). When `LoginItem.health` is `other_program`, Restart would bring that copy
  back: the note reads "This app carries <version>, but Start at login starts another copy. Restart keeps using that
  copy.", and Overview's control is the link "Use this app’s copy" in place of "Restart". Never for `elsewhere`.
* **Started by** (`managed`): `login_item` "Start at login", `app` "This app", `elsewhere` "Outside the app" with
  `service.exe` as the value's tooltip.
* **Running for**: `service.uptime_ms`, "3 h 12 min"; under a minute "<n> s".
* **Start at login**: the row below.
* **Actions row** (Device): small "Restart" (`restart_service`; it reads "Restarting…" and the row is disabled while it
  runs), "Stop" (`stop_service`; "Stopping…"), "Open logs" (`reveal {"what": "log"}`), and at the right the link "Copy
  details" (`service_details`, toast "Details copied"); no confirmation. Without `open_logs` in `actions` Open logs is
  disabled with the tooltip "The service writes no log file". A service started outside the app (no `restart`, `stop`
  in `actions`): Restart and Stop disabled, tooltip "Started outside this app. Stop it where it was started."

### Start at login row

The switch (`login_item`, `set_login_item`), on while `enabled`; it takes effect at the next login (nothing is started
or stopped now). Label "Start at login"; on Device the caption "Start the MASS80 service when you log in" and `path` as
the label's tooltip (Overview's compact row has no caption). The note directly under the row, by `health`:

| `health` | switch | note under the row |
|---|---|---|
| `off`, `ok` | off, on | none |
| `other_program` | on | note: "Starts <program>, not this app’s copy." (`program` in mono), then the link "Use this app’s copy" |
| `missing_program` (shows only when the automatic repair failed) | on | warning: "Starts a program that is no longer there.", then the link "Use this app’s copy" |
| `blocked` | on | warning: "Turned off in System Settings → General → Login Items." (Windows: "Turned off in Task Manager → Startup apps.") |
| `unsupported` | off, disabled | none; the caption reads "Not available on this system" (also the switch's tooltip; on Overview the tooltip only) |
| `unknown` | off, disabled | none; the caption reads "Not available: this app’s copy of the service is missing." (also the tooltip) |

"Use this app’s copy" points Start at login at this app's copy and restarts the service into it (*design*; Restart
alone never changes which copy runs): `use_this_copy`, then `restart_service` when `restart` is in `actions`; the link
is disabled while it runs. An error of `set_login_item` or `use_this_copy`: toast "Could not change Start at login:
<message>" and the switch returns.

### Notices and banners

One stack under the page header: errors, warnings, the app's notices, infos (within a severity the service's order).

* **First-run notice** (`notice` `login_item_enabled`; Overview, while the service runs, until acknowledged): "The
  MASS80 service now starts when you log in" / "So the keyboard keeps its clock, stats and Quick Actions even when this
  app is closed. You can change this under Start at login." Small buttons "Turn off" (secondary:
  `set_login_item {"enabled": false}`, then `ack_notice`; failing: toast "Could not change Start at login: <message>"
  and the notice stays) and "Keep it on" (primary: `ack_notice`).
* **Repaired notice** (`login_item_repaired`): "Start at login was updated" / "This app was moved, so Start at login
  now starts the service from its new place." with "Dismiss" (`ack_notice`).
* **Incident notice** (`incident`, Overview, while `running`): "The MASS80 service quit unexpectedly and was
  restarted" / the incident's reason text, and when `at_ms` is null then "It happened while this app was closed."; at the right the
  local time of `at_ms` ("09:47"), "Show details" (the details view for the incident) and "Dismiss"
  (`dismiss_incident`).
* **Problem banners** (from `status.problems` and the `problems` notification): the severity's glyph and colour, the
  title (one line), the detail (two lines at most, then cut, the full detail as the tooltip), and the action as a small
  button with the service's `label` when there is one; no dismiss button. Overview shows all; every other page shows
  the `error` ones and those whose area belongs to that page (`devices`, `time`, `service` → Device; `files` → Files;
  `profile` → Computers; `stats` → Stats; an area no page owns → Overview, and every page when an error; `link`
  problems are errors); at most three, then the link "<n> more on Overview". `devices.safe_mode` is not shown where
  the safe-mode banner shows. Never above a service body; above the no-keyboard state and the safe-mode banner.
  `open` opens the page (an unknown one: Overview); `call` is shown and sent only when the method is in the problem's
  area, disabled with its label while it runs, then the toast "Done" or "<label> failed: <reason>" (the reason the
  error's toast form: a lower-case fragment with no full stop); `app` runs `restart_service` or
  `reveal {"what": "log"}`.

### The details view

A dialog "What happened", opened by "Show details" in a service body or on the incident notice: the reason text (or
the incident's); the facts WHEN (the local time of `since_ms`, or of the incident's `at_ms`: "10:12" today, "13 Nov,
10:12" before; `at_ms` null: "While this app was closed"), EXIT (`reason.exit`: "code 4", "signal 11 (SIGSEGV)",
Windows "code 0xC0000005 (access violation)"; left out without an exit) and, for `wrong_api` only, PROTOCOL ("service
<service.api_major> · this app <app.api_major>"); SERVICE MESSAGE (`reason.detail`, mono; left out when null); LAST
LINES OF THE LOG (the last 50 lines of `service_log {"lines": 50}`, mono, scrolling, newest at the bottom, the log's
path at the right with the home folder as "~"; without a log file the one line "The service writes no log file." and
no Open logs). Buttons "Copy details" (`service_details`, toast "Details copied"; the dialog stays), "Open logs",
"Close". Its content does not change while it is open.

## Seams for tests (decision 6)

No test installs or removes a login item, runs `launchctl` or `reg`, starts a service outside a temporary directory,
reads or writes the real configuration, data directory, log or app state, or uses the real clipboard.

**Service side** (`host/crates/m80d/src/features/lifecycle/`, lifecycle-host):

```rust
/// Everything the control subcommands and the process-level code touch on the real system.
pub struct LifecycleEnv {
    pub platform: Platform,                 // Macos | Windows | Linux
    pub home: std::path::PathBuf,
    pub uid: Option<u32>,
    pub data_dir: std::path::PathBuf,       // exit record, lock, session plist
    pub log_file: std::path::PathBuf,       // what `--log-file default` means
    pub config_path: std::path::PathBuf,
    pub endpoint: String,
    pub exe: std::path::PathBuf,            // this m80d, canonical
    pub runner: std::sync::Arc<dyn CommandRunner>,
    pub spawner: std::sync::Arc<dyn Spawner>,
    pub login_item: std::sync::Arc<dyn LoginItem>,
}
impl LifecycleEnv {
    /// The real system. Only `main.rs` calls it (a grep test).
    pub fn real() -> std::io::Result<LifecycleEnv>;
}
/// Runs `argv` (launchctl, reg) to completion.
pub trait CommandRunner: Send + Sync + std::fmt::Debug + 'static {
    fn run(&self, argv: &[String]) -> std::io::Result<CommandOutput>;
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput { pub code: Option<i32>, pub stdout: String, pub stderr: String }
/// Starts and signals processes.
pub trait Spawner: Send + Sync + std::fmt::Debug + 'static {
    /// Starts `argv` detached, stdin and stdout null, stderr appended to `stderr_to`; returns its pid.
    fn spawn_detached(&self, argv: &[String], stderr_to: &std::path::Path) -> std::io::Result<u32>;
    /// SIGTERM (`kill` false) or SIGKILL; Windows: TerminateProcess either way.
    fn signal(&self, pid: u32, kill: bool) -> std::io::Result<()>;
    fn alive(&self, pid: u32) -> bool;
}
/// The login item (gaps1 row 2's trait, moved and extended).
pub trait LoginItem: Send + Sync + std::fmt::Debug + 'static {
    fn supported(&self) -> bool;
    /// Where it lives, for people (`LoginItem.path`); None when unsupported.
    fn location(&self) -> Option<String>;
    /// Its arguments, program first; None when there is no item.
    fn read(&self) -> std::io::Result<Option<Vec<String>>>;
    /// Writes it with exactly `args` (program first). Never loads, starts or stops anything.
    fn write(&self, args: &[String]) -> std::io::Result<()>;
    /// Removes it; a missing one is not an error. Never unloads or stops anything.
    fn remove(&self) -> std::io::Result<()>;
    /// The user turned it off (macOS `print-disabled`, Windows `StartupApproved`).
    fn blocked(&self) -> std::io::Result<bool>;
}
/// macOS: the plist under `home`/Library/LaunchAgents; `print-disabled` through `runner`.
pub struct LaunchAgent { pub home: std::path::PathBuf, pub uid: u32, pub runner: std::sync::Arc<dyn CommandRunner> }
/// Windows: the Run value through `reg.exe` run by `runner`.
pub struct RunKey { pub runner: std::sync::Arc<dyn CommandRunner> }
/// Everywhere else.
pub struct Unsupported;
```

The subcommands are functions of `LifecycleEnv` (`login_item_cmd(env, op)`, `start(env)`, `stop(env, timeout)`,
`diagnose(env, lines)` returning the JSON values), so tests call them with a temporary home and data directory, a
recording `CommandRunner` answering with `fixtures/launchctl_cases.json` outputs (checking the exact argv lists of
`fixtures/launchd_commands.json`), a fake `Spawner`, and a real in-process m80d against m80-sim on a temporary socket
(or none) as the endpoint. `m80d run`'s exits are tested by running the built binary with `--config`, `--socket`,
`--lock-file` and `--log-file` all in a temporary directory (the exit record lands there); the panic hook through its
function. The running service gets `RunInfo` (`started_by`, `log_path`, `exe`) through `ServiceOptions::extensions`,
inserted by `main.rs` only; a test service reports the defaults. A log file that could not be opened reaches the
lifecycle feature the same way, as `LogFileError { path, error }` (a separate extension, so `RunInfo` keeps its
members), and sets `service.log_file` (*maintainer, 2026-11-14*, as built).

**Bridge** (`host/ui/src-tauri/src/lifecycle/`, lifecycle-bridge):

```rust
/// Runs the app's m80d and shows files; tests pass a recorder answering with `fixtures/cli_*.json`.
pub trait ProcessRunner: Send + Sync + 'static {
    /// Runs `program args` to completion, at most `timeout`.
    fn run(&self, program: &std::path::Path, args: &[String], timeout: std::time::Duration)
        -> std::io::Result<RunOutput>;
    /// Starts `program args` detached (Windows, Linux), stdin and stdout null, stderr appended to `stderr_to`.
    fn spawn_detached(&self, program: &std::path::Path, args: &[String], stderr_to: &std::path::Path)
        -> std::io::Result<Box<dyn Spawned>>;
    /// Shows `path` in Finder or Explorer (Linux: opens its folder).
    fn reveal(&self, path: &std::path::Path) -> std::io::Result<()>;
}
pub struct RunOutput { pub code: Option<i32>, pub stdout: String, pub stderr: String }
pub trait Spawned: Send {
    fn pid(&self) -> u32;
    /// Some once the process has ended.
    fn try_wait(&mut self) -> std::io::Result<Option<ExitInfo>>;
}
pub enum ExitInfo { Code(i64), Signal(i32) }
/// The app's environment; tests pass temporary directories.
pub struct AppEnv {
    pub platform: Platform,
    pub exe_dir: std::path::PathBuf,
    pub m80d_bin: Option<std::path::PathBuf>,        // $M80D_BIN
    pub path_var: Option<std::ffi::OsString>,        // $PATH
    pub socket_override: Option<String>,             // $M80D_SOCKET
    pub state_dir: std::path::PathBuf,               // lifecycle.json
    pub spawn_stderr: std::path::PathBuf,            // m80_ipc::paths::log_file()
}
impl AppEnv { pub fn real(app: &tauri::AppHandle) -> AppEnv; }   // only lib.rs calls it (a grep test)
/// "Timings"; tests shorten them or run on tokio's paused clock.
pub struct Timing { /* the values of "Timings" */ }
impl Default for Timing { /* the values of "Timings" */ }
```

Tests: the Supervisor with a recording `ProcessRunner`, a temporary `AppEnv`, `tokio::time::pause`, and the bridge
tests' fake JSON-RPC servers on temporary sockets (answering `status` from `fixtures/ipc_status*.json`, with
`api_major` 2 for `wrong_version`, and closing to simulate an end). **Webview**: `MockLifecycleClient` with test
controls (`set(state)`, `calls`, `fail(method, error)`) beside the built `MockServiceClient`; no `navigator.clipboard`
in tests (the copy goes through an injectable function).

## Compatibility

| addition | an older service (from another m80d) with this app | this service with an older app or m80ctl |
|---|---|---|
| `api_major`, `exe`, `started_by`, `log_path` absent | `api_major` 1, `started_by` `other`, `exe` null: such a service is `elsewhere` unless launchd runs it with its pid; `update` false | ignored (clients ignore unknown fields; Rust `#[serde(default)]`) |
| `status.problems` absent | no problem banners | ignored |
| topic `problems` unknown | `subscribe` answers -32602; the bridge ignores it, as for feature topics | — |
| `service.stop` unknown (-32601) | `m80d stop` falls back to launchd or a signal | — |
| exit codes | an older m80d exits 2 for a bad config and 1 for a held lock: without a record they read `usage` / `failed` | scripts that expected 2 for a bad config see 4 (noted in `host/docs/ipc/service.md`) |
| the plist with `AssociatedBundleIdentifiers` and new arguments | — | ignored before macOS 13; an older plist keeps working |
| app commands, `m80:service` | — (the app only runs the m80d it carries, built from the same tree) | an older webview never calls them; `m80:connection` keeps its shape |

## Lanes and ownership

Four lanes, branching from `main` once the pre-commits below are on `main`, beside the gaps1 lanes. "Owns" is exhaustive and overlaps
no other lane's paths. A stub is replaced by its owner only, body for body, keeping every signature.

| lane | branch | read | owns | replaces (stub / scaffold) | builds and tests against | test lanes |
|---|---|---|---|---|---|---|
| lifecycle-host | `lifecycle-host` | this README but "In the app"; `ipc.md` §1–2; gaps1 "Row 4" (seam) | `host/crates/m80d/src/main.rs` (from gaps1-core-host; it keeps the pre-committed sound and devices lines), `host/crates/m80d/src/install/**`, `host/crates/m80d/src/config.rs`, `host/crates/m80d/src/instance.rs`, `host/crates/m80d/src/features/lifecycle/**` **except** `problems.rs` and `link_problems.rs`, `host/crates/m80-ipc/src/api/service.rs`, `host/crates/m80-ipc/src/paths.rs`, `host/crates/m80ctl/src/cmd/service.rs`, `host/tests/lifecycle*.rs` (new), `host/docs/ipc/service.md` (new) | L1's `features/lifecycle/mod.rs` bodies, L2 (the types are fixed: add docs and helpers only), L5 | the problems stub (L1: `register("lifecycle", &["service.log_file"])`); `LifecycleEnv` with temporary directories, a recording `CommandRunner`, a fake `Spawner`; m80-sim; the fixtures `exit_*`, `cli_*`, `launchctl_cases`, `launchd_commands`, `login_item_*`, `log_tail_cases`, `ipc_status*`, `ipc_service_stop` | service |
| lifecycle-problems | `lifecycle-problems` | "Problems" (all), "Compatibility"; `ipc.md` §1; gaps1 "Row 4" (seam) | `host/crates/m80d/src/features/lifecycle/problems.rs`, `host/crates/m80d/src/features/lifecycle/link_problems.rs`, `host/crates/m80-link/src/supervisor.rs` (additive: `WaitCause`), `host/crates/m80-link/tests/wait_cause*.rs` (new), `host/tests/problems*.rs` (new) | L1's `problems.rs` and `link_problems.rs` stub bodies (every signature stays) | the activity seam stub (gaps1 S1: `register("lifecycle", &["problem"])`); m80-sim; `FnConnector` returning `io::Error`s of each kind; the fixtures `problems_*`, `activity_problem_entries`, `ipc_problems_*`, `ipc_status*` | service |
| lifecycle-bridge | `lifecycle-bridge` | "Service states", "Why it is not running", "Start at login", "Packaging", "Quitting", "Seams for tests" (bridge); `ipc.md` §2–3 | `host/ui/src-tauri/**` (from gaps1-ui-core: `bridge.rs`, `lib.rs`, the new `lifecycle/`, `tests/`, `tauri.bundle.conf.json`, the NSIS hook, `.gitignore` for `binaries/`), `host/ui/scripts/bundle.mjs` (new), `host/ui/README.md` | — | a recording `ProcessRunner` with `fixtures/cli_*.json`; temporary `AppEnv`; the built test style's fake JSON-RPC servers; `tokio::time::pause`; the fixtures `reason_cases`, `actions`, `transitions`, `scenarios`, `first_run_cases`, `app_*`, `event_m80_service`, `ipc_status*` | ui (`cargo test` in `src-tauri`) |
| lifecycle-ui | `lifecycle-ui` | "In the app", "Problems" (the app part, "Problem wording"); `ipc.md` §3 (TypeScript); `design/screens/desktop/{states,overview,device}.md`, `design/components/desktop/{sidebar,banner,switch,dialog,toast,status-pill,empty-state,button,panel}.md`, `design/foundations/wording.md` and the renders "In the app" names | `host/ui/src/lifecycle/**` | U1's stubs (the moved code included) | `MockLifecycleClient`; the built `MockServiceClient` with `fixtures/ipc_status*.json`, `ipc_problems_*.json`; `fixtures/app_*.json` | ui |

Packaging is part of **lifecycle-bridge** (*author*): three small files, and the bundle layout and the bridge's m80d
resolution must agree and are tested by the same lane.

**Reporters in other lanes** (amending the gaps1 work areas; each registers in its feature's `start` through the problems
stub and tests with `problems(&h).list()`): gaps1-core-host `devices.safe_mode` (devices feature) and
`time.sync_refused` (time feature); gaps1-files-host `files.no_card`, `files.card_full` (files feature);
gaps1-activity-host `profile.sync_failed` (profile feature, beside its `profile_sync` emitter); gaps1-stats-host
`stats.disabled` (stats feature). gaps1-core-host also replaces the body of the pre-committed
`features/devices/connector.rs` (row 36).

### Day one

* `lifecycle` is a **core feature** (in `CORE_FEATURES`, never left out) that writes no file while a test service runs:
  the exit record and the log file are written by `main.rs`'s process code only, never by `Service::start`.
* `service` stays a reserved feature id; the IPC namespace module of `service.stop` and `problems` is `api/service.rs`
  (gaps1 S2, new content), served by the `lifecycle` feature.
* Merge order: none required; lifecycle-problems' link reporter and lifecycle-host's process code meet only in L1's
  pre-committed `mod.rs`. The cross-stack scenario is written at integration.

## Scaffold and shared files

### Pre-commits by the maintainer, before the lanes branch

Service side:

| # | what | files |
|---|---|---|
| L1 | the core feature `lifecycle` and its stubs: the registry line; `"lifecycle"` in `CORE_FEATURES` (length 8); `mod.rs` (the `Feature` named `lifecycle`: `methods()` `["service.stop"]` answering `{}` and cancelling the stop token; `topics()` `["problems"]` through `problems::forward`; `pub struct RunInfo { pub started_by: StartedBy, pub log_path: Option<String>, pub exe: Option<String> }` (default: `other`, None, None), taken by `build` from the extensions; `start` calling `link_problems::start(h)`; the functions `process_info(h)`, `problems(h)`, `stop_requested(h) -> CancellationToken`, re-exports); `problems.rs` (the seam with the stub bodies); `link_problems.rs` (`pub fn start(h: &ServiceHandle) -> Option<JoinHandle<()>>`, stub: None). Not `tools/new-feature.sh` (it would create `api/lifecycle.rs` and `cmd/lifecycle.rs`) | `host/crates/m80d/src/features/mod.rs` (`lifecycle,`), `host/crates/m80d/src/feature.rs` (`CORE_FEATURES`), `host/crates/m80d/src/features/lifecycle/{mod.rs,problems.rs,link_problems.rs}` |
| L2 | gaps1 S2 amended: `api/service.rs` with the types of `ipc.md` §1 (`SERVICE_STOP`, `PROBLEMS`, `TOPICS`, `API_MAJOR`, `StartedBy`, `ProcessInfo`, `Severity`, `ActionKind`, `ProblemAction`, `Problem`, `ProblemsNotification`, `ExitReason`, `ExitRecord`) instead of `LoginItem` and the `service.login_item.*` names; `service,` in `namespaces!` (as S2) | `host/crates/m80-ipc/src/api/service.rs`, `host/crates/m80-ipc/src/api/mod.rs` |
| L3 | the `status` members | `host/crates/m80-ipc/src/api/status.rs`: `ServiceInfo` `#[serde(flatten)] pub process: super::service::ProcessInfo`; `Status` `#[serde(default)] pub problems: Vec<super::service::Problem>` |
| L4 | `status()` fills them | `host/crates/m80d/src/service.rs`: `process: crate::features::lifecycle::process_info(self)`, `problems: crate::features::lifecycle::problems(self).list()` |
| L5 | gaps1 S2's m80ctl stub, renamed: `m80ctl service stop`, `m80ctl service problems` (stub: prints "not built yet") | `host/crates/m80ctl/src/cmd/service.rs` (the `service,` registry line as S2) |
| L6 | the isolation guard classifies the new feature | `host/tests/common/mod.rs` `service_paths`: `"lifecycle"` in the list of features with no files of their own |
| L7 | gaps1 row 36's hook, since `main.rs` moves to lifecycle-host: `let mut extensions = m80d::Extensions::default();` in `run`, `let (connector, choice) = m80d::features::devices::connector(&cfg, &endpoint).map_err(…)?; extensions.insert(choice);` in place of the `m80_link::connector_for` call, `extensions` passed to `ServiceOptions` (sound's pre-commit line goes into the same `extensions`); stub `features/devices/connector.rs` (`pub struct DeviceChoice(…)`, `pub fn connector(cfg, endpoint) -> Result<(Arc<dyn Connector>, DeviceChoice), LinkError>` calling `m80_link::connector_for`, the choice empty) and its `pub mod connector;` line | `host/crates/m80d/src/main.rs`, `host/crates/m80d/src/features/devices/{mod.rs,connector.rs}` |
| L8 | dependencies (one edit shared with the other features' dependencies) | `host/crates/m80d/Cargo.toml`: the `windows-sys` feature `"Win32_System_Console"`; the FFI comment also names `src/features/lifecycle/{macos,windows}.rs` |

UI side:

| # | what | files |
|---|---|---|
| U1 | `src/lifecycle/` stubs, with the code moved out of the shared files (no behaviour change): `types.ts` (`ipc.md` §3), `client.ts` (`LifecycleClient`), `tauriLifecycle.ts` (invokes the commands, listens to `m80:service`; returns `checking` while the commands do not exist), `mockLifecycle.ts` (`MockLifecycleClient`, default state `running`), `factory.ts` (`createLifecycleClient()`: real inside Tauri, else a demo mock), `LifecycleProvider.tsx` (`useLifecycle()`), `ServiceRow.tsx` (moved `serviceState` and `ServiceRow` with their tests), `ServiceBody.tsx` (moved `ServiceDownState` with its tests, as `ServiceBody`), `ServicePanel.tsx` (the moved Overview Service `<section>`, `variant: "overview" \| "device"`), `ProblemBanners.tsx` (renders nothing), `testing.ts` (`expectServiceBody(screen)`, `expectServiceRow(screen, words)`, asserting today's texts) | `host/ui/src/lifecycle/**` |
| U2 | the core service types (beside gaps1's S5) | `host/ui/src/service/types.ts`: `ServiceInfo.api_major?`, `exe?`, `started_by?` (`log_path?` is S5's), `Status.problems?: Problem[]`, `Problem`, `ProblemAction`, `ProblemSeverity` |
| U3 | the slots in the shared files | `host/ui/src/components/Sidebar.tsx` (`ServiceRow` from `../lifecycle/ServiceRow`) and `Sidebar.test.tsx` (its `serviceState` tests moved); `components/States.tsx` (`export { ServiceBody as ServiceDownState } from "../lifecycle/ServiceBody"`); `features/overview/Overview.tsx` (`<ServicePanel variant="overview" />` in place of the Service section) and `Overview.test.tsx` (the three service-down tests moved); `components/PageHeader.tsx` (`<ProblemBanners />` after the header); `main.tsx` (`<LifecycleProvider client={createLifecycleClient()}>` inside `ServiceProvider`); `test/render.tsx` (`renderWith(ui, opts, client, lifecycle = new MockLifecycleClient())` with the provider) |
| U4 | other lanes' tests stop depending on the service body's words | `host/ui/src/App.test.tsx`, `demo.test.tsx`, `features/{settings,plugins,power,profile,theme,stats,files}/*.test.tsx`: the "Service not running" assertions become `expectServiceBody(screen)` / `expectServiceRow(…)` from `src/lifecycle/testing.ts` |

### Files more than one wave touches

| file | owner after this contract | others |
|---|---|---|
| `host/crates/m80d/src/main.rs` | lifecycle-host | sound's one line and L7, both pre-committed |
| `host/crates/m80d/src/service.rs` | gaps1-core-host | L4's two lines, pre-committed |
| `host/crates/m80-ipc/src/api/status.rs` | gaps1-core-host | L3, pre-committed; any wave adding a `status` field |
| `host/crates/m80d/src/feature.rs` `CORE_FEATURES` | nobody (pre-commit L1) | — |
| `host/tests/common/mod.rs` `service_paths` | nobody (pre-commits) | every new feature (S1 for `activity`, L6 for `lifecycle`) |
| `host/ui/src-tauri/**` | lifecycle-bridge | a wave adding an app command asks the maintainer |
| `host/ui/src/service/types.ts` | gaps1-ui-core (S5) | U2, pre-committed |
| `host/ui/src/components/{Sidebar,PageHeader}*`, `main.tsx`, `test/render.tsx` | nobody (pre-commits U3) | — |
| `host/docs/IPC.md` | integration | every wave |

## Text for the authoritative documents

Each lane adds this when it builds its part (in its own paths); the contract stays as written.

**New `host/docs/ipc/service.md`** (lifecycle-host): `service.stop`, the topic `problems` and `Problem`, the four
`status.service` members and `status.problems` (pointing to this contract for the reporters), `m80d run`'s
`--log-file` and `--started-by`, the exit codes (noting that a bad config now exits 4, a held lock 3), the exit record,
the control subcommands and their JSON (`ipc.md` §2), and that `m80d install` writes the plist of "The plist".

**`host/docs/ipc/status.md`** (integration, one row): "`api_major`, `exe`, `started_by`, `log_path` and `problems`:
[`service.md`](service.md)."

**`host/docs/IPC.md`** (integration): the namespace row `| core | service.stop | problems (problems) |
[ipc/service.md](ipc/service.md) |` in place of gaps1's `service.login_item.*` row; the `subscribe` paragraph's topic
list gains `"problems"`; §1's sentence "The UI should offer to start it (`m80d run`, or `m80d install` …)" becomes "The
app starts the m80d it carries (`docs/contracts/lifecycle/`); from a terminal: `m80d run`, or `m80d install`"; §8
loses "Stopping the service over IPC".

**`host/ui/README.md`** (lifecycle-bridge): "Build" gains `node scripts/bundle.mjs`; the code map gains
`src-tauri/src/lifecycle/` and `src/lifecycle/`; a section "Start at login and removing the app" with "Uninstalling
and what stays".

**`docs/EXTENDING.md`** (integration): "What is still shared" names the problems seam beside the activity seam.

## Acceptance tests

Every lane loads the fixtures it names, keeps every existing test passing and runs its test lanes.

**lifecycle-host** (`cargo test`, temporary directories only):
* `login-item` with `LaunchAgent { home: tempdir }`: `on` writes `fixtures/login_item_files.json` `plist_login_item`
  byte for byte, `off` removes it (a missing one is fine), `repair` keeps the arguments of `plist_install_extra_args`
  and replaces the program, `status` gives every `fixtures/login_item_health.json` macOS case (with `print-disabled`
  outputs of `launchctl_cases.json`); `RunKey` with a recording runner: the exact `reg` argv and the command line of
  `run_value`; no `launchctl` other than those of `launchd_commands.json`; `Unsupported` → `unsupported`.
* `start`, `stop`, `diagnose` as functions of `LifecycleEnv`: every case of `fixtures/launchd_commands.json` (argv,
  order, ignored errors, files written, the spawn, the result); `diagnose` with each `exit_record_*.json` in a
  temporary data dir, a broken and a good config, the log cases of `log_tail_cases.json`, and never taking the lock
  (a test holds it meanwhile and checks a second `acquire` still fails only for the reason it should).
* `m80d run` (the built binary, everything in a temporary directory): an invalid config exits 4 and leaves
  `exit_record_config_invalid.json`'s shape with `file` and `line` 3; a held lock exits 3 with `holder_pid`; an
  unwritable socket directory exits 5; `--log-file` writes the log there and `status.service.log_path` equals it;
  `--started-by app` is reported; `service.stop` → `{}`, exit 0, record `stopped`; SIGTERM → the same; rotation at
  10 MiB (a test size); the panic hook's record (its function); `LifecycleEnv::real()` called only in `main.rs` (grep).
* `status` decodes `fixtures/ipc_status*.json` (the old service's defaults included); a test service reports
  `api_major` 1, `started_by` `other`, `exe` null; `service.log_file` is set when the log file cannot be opened.
* m80ctl: `m80ctl service stop`, `m80ctl service problems` against an in-process service.

**lifecycle-problems**:
* The registry: `register` refuses a bad id, a claimed id, an area of another feature; `set` / `clear` / identical
  `set` (no notification) / update keeps `since_ms`; the 33rd id is dropped; cutting per `problems_bounds.json`; order
  per `problems_order.json`; `status.problems` and the `problems` notification (on subscribe, after changes, one
  notification for changes within 100 ms) equal `ipc_problems_notification.json` for the same set.
* Activity: `problem` entries per `activity_problem_entries.json` for an error set and cleared; none for `info`; one
  "set" entry for two sets within 10 minutes; nothing under `WithoutFeatures(["activity"])`.
* `WaitCause` (m80-link tests with `FnConnector`): `ResourceBusy` → `PortBusy`, `PermissionDenied` → `PortDenied`
  (Unix), raw 5 and 32 → `PortBusy` (Windows, compiled for the target), "no USB serial device" → `NoDevice`, a
  handshake with proto 2 → `Incompatible { device_proto: Some(2) }`, a frame limit → `Incompatible { None }`, the
  existing link tests unchanged.
* The link reporter end to end against m80-sim and a failing connector: `link.port_busy` set with the port path, then
  cleared when the connector succeeds; `link.incompatible` with m80-sim's protocol set to 2.

**lifecycle-bridge** (`cargo test` in `src-tauri`):
* Every `fixtures/scenarios.json` sequence against fake services and a recording runner (paused clock), checking the
  state, `restarts.recent` and `gave_up` after each step; `actions` per `actions.json`; the crash loop's `m80d stop` on
  macOS.
* The reason rule: every `reason_cases.json` case through the bridge's classification.
* Confirmed: `m80:connection` `connected: true` only in `running`; passthrough calls answer `service_down` in
  `wrong_version`; two missed probes → `not_responding`.
* The first-run step: every `first_run_cases.json` case (the m80d argv, the state file written, the notice), with a
  temporary state dir; the marker is written before `login-item on`; an unwritable state dir enables nothing.
* Each app command against its `fixtures/app_*.json`; `reveal` takes its path from `diagnose`, never from the args;
  `service_details` equals `app_service_details.json` for the same inputs; commands serialised; `AppEnv::real` only in
  `lib.rs` (grep).
* m80d resolution: `$M80D_BIN`, next to the executable, `PATH`, none → `not_found`; macOS starts via `m80d start --json`,
  Windows and Linux via `spawn_detached` with the exact arguments.
* Packaging: `tauri.bundle.conf.json` names both sidecars; `scripts/bundle.mjs --dry-run` prints the cargo and copy
  steps for the host triple (no release build in the test lane).

**lifecycle-ui** (vitest, `MockLifecycleClient` and `MockServiceClient` with the fixtures):
* The sidebar row for each `app_service_state_*.json` (and "Stopping the service" while `stopping`); the service body
  per state with its title, paragraph, the service's message block, the buttons from `actions` (and none while
  `stopping`), the links, the foot line, and each button calling its command; the Start at login line in the four
  states that have it, for each `LoginItem` (on, off, `blocked`, none), its link calling `set_login_item`; "Show
  details" opens the details view with `service_log {"lines": 50}`; Copy details through the injected copy function
  with `service_details`'s text and the toast. (Until lifecycle-bridge changes the reason texts, the fixtures'
  `reason.text` are the earlier proposals: assert the text the state carries, not a copy of the sentence.)
* The Service panel: pill, Version and the update note with Restart (and its `other_program` form with "Use this app’s
  copy"), "Started by", the Start at login row for every `health` (switch, notes, "Use this app’s copy" then
  `restart_service`, the error toast and the switch returning).
* The first-run notice (Keep it on, Turn off → `set_login_item {"enabled": false}` then `ack_notice`), the repaired
  notice (Dismiss), the incident notice (Show details, Dismiss).
* Problem banners from `ipc_status.json` and `ipc_problems_notification.json`: order, the per-page rule, at most three
  and "<n> more on Overview", each action kind (`open` navigates, `call` sends only an in-area method, `app` runs the
  command).
* `expectServiceBody` / `expectServiceRow` updated to the new words, so the other lanes' tests (U4) pass unchanged.

## Cross-stack scenarios (integration; real m80d against the emulated m80fw)

* `tests/crossstack/test_lifecycle.py` (new): `status.service.api_major` 1, `started_by` and `log_path` from the
  harness's arguments; `m80ctl service stop` → exit 0 and the record `stopped`; a config with a typo → exit 4 and the
  record's line; `[stats] enabled = false` → `stats.disabled` in `status.problems`; a problem notification after
  `subscribe`.
* By hand on the owner's Mac (the app is not driven in CI), a checklist in `host/ui/README.md`: the first run enables
  Start at login and shows the notice; Turn off removes the plist; moving the app → repaired at the next start;
  `kill -SEGV` of the service → restarting → running with an incident; three of them within a minute → crashed, gave
  up; a typo in `config.toml` → "did not start" with the line; System Settings → Login Items off → `blocked` (open
  point 1); an old service from a terminal → "Outside the app".

## Decisions on review (2026-11-14)

At the integration of the three host and bridge lanes (`lifecycle-problems`, `lifecycle-host`, `lifecycle-bridge`), on
the problems they reported. Each is also written where it is specified.

1. **The first-run step runs at app start until it has been done once**, also when the service already answers ("What
   moves between them", "Start at login is on by default"), as the bridge built it.
2. **Restart resets the crash count as Start does** ("Counted ends" said so; `fixtures/transitions.json`
   `resetting_events` gains `restart_requested`, `scenarios.json` gains `restart_resets_the_count`).
3. **`crashed` after the give-up keeps no open incident**, as `app_service_state_crashed_gave_up.json` has it; the
   state's own `reason` says what went wrong ("Incidents"). `ServiceLifecycle` has no exit-record member: the record's
   facts reach the app through `reason` (`detail`, `file`, `line`, `exit`) and the record itself through `m80d
   diagnose` (the details view). No new UI.
4. **Reason rule 3 excludes the pid of the last service the app saw**, so the `stopped` record a Restart's own stop
   left does not match the start that follows ("The rule", 3).
5. **While confirming a start on macOS the bridge reads `m80d diagnose` every 1 s** (5 s otherwise; "Timings").
6. **`m80d diagnose --json` on macOS: `launchd` is null when the label is not loaded** (`ipc.md` §2 `Diagnosis`), as
   `cli_diagnose_already_running.json` has it.
7. **lifecycle-host's additions, as built** (`ipc.md` §2, "The exit record", "Seams for tests"): a control
   subcommand's command-line error is `{"error": {"kind": "usage", …}}` with exit 1; `m80d stop` signals the lock
   file's pid only while the lock is held (else the pid the service reported); `health` `unknown` inside `Diagnosis`
   when the plist cannot be read; `LogFileError` beside `RunInfo` in the extensions; the panic hook's record is replaced
   at the next exit when the runtime caught the panic; `m80d print-config` keeps exit 2.
8. **The problems lane's proposed strings stay proposed** (the non-Linux `link.port_denied` detail, the "older" and
   "cannot talk" `link.incompatible` details, the unknown-port fallback): L-D9 lists them with
   where they live (`texts` in `host/crates/m80d/src/features/lifecycle/problems.rs`). *Answered by the design on
   2026-11-15*: "Problem wording".
9. **Windows busy-port detection and the two-keyboards port naming** are recorded under "Known gaps".

## Requests to other contracts

* **gaps1** (applied in this branch): rows 2, 29, 35 and the texts listed in "What this contract replaces in gaps1";
  the `problem` activity kind; the reporters in four gaps1 lanes; row 36's hook.
* **Design**: the service states in the sidebar and on
  every page body, the Service panel's rows, the Start at login notes, the first-run and repaired notices, the incident
  banner, the problem banners, the details view, and the copy of "Reason kinds" and "Problem ids". *Answered*
  (design-system f8724c5..e26eb6d, approved by the owner; carried in on 2026-11-15: the amendment at the top).
* **Deck, media, sound** (when they next change): report their conditions as problems in an area of their own
  (suggested ids in "Problem ids").

## Known gaps

* **A busy port on Windows is not detected.** serialport folds `ERROR_ACCESS_DENIED` (another program holds the port)
  into its `NoDevice` kind together with "not found", so the link supervisor cannot tell them apart there: `WaitCause`
  is `PortBusy` only when the raw OS error 5 or 32 reaches it, and `link.port_busy` is otherwise never set on Windows
  (the link just keeps waiting; `status.link.last_error` still says why). `host/crates/m80-link/src/supervisor.rs`
  `classify_connect_error`. Untested on Windows.
* **Two keyboards: the port named may be the other one.** `link.port_busy` and `link.port_denied` name the configured
  serial path, else the first matching port `devices.list` shows (the callout `cu.*` device first, then by path); with
  two matching keyboards attached that may not be the port the connector tried. The problem itself is right; only the
  path in its detail can be wrong. `host/crates/m80d/src/features/lifecycle/link_problems.rs`.

## Open points

1. **The user's off switch on macOS**: whether `launchctl print-disabled gui/<uid>` lists a LaunchAgent switched off
   in System Settings → General → Login Items (macOS 13+) must be checked on the owner's Mac. If it does not, `blocked`
   is never reported on macOS; the item reads `ok` while launchd does not load it at login, and the app still starts
   the service at app start (the session job of the same label is then refused too, and the spawn fallback runs).
2. **launchd's code 78** for a program that does not exist is what `launchctl list` commonly shows; to verify on the
   owner's Mac (the repair does not depend on it: the app checks the program path itself).
3. **Privacy consents** (Accessibility for Deck's hotkeys): under launchd they belong to m80d (shown as "m80d", or the
   signer's name); `SMAppService` might attribute them to the app. Revisit with signed releases.
4. **A session job outside `LaunchAgents`** on macOS 13+: expected to raise no "Background Items Added" notice (it is
   not a login item); to verify.
5. **Linux** Start at login in the app (a systemd user unit) stays unsupported.
6. **Packaging's signing and notarisation** (Developer ID, hardened runtime, the notarisation steps) is not decided;
   the media contract's helper (M2) needs the same identity.
7. **Windows** is compile-checked only: the Run value, `StartupApproved` (observed format), the console detach, the
   NSIS hook, the exit codes.
8. **Exit statuses on Windows and Linux** are known only for a service the app spawned itself while it runs; a
   service started at login is explained by its exit record (most failures) or reads `unknown`.
9. What the owner's "etc." might also mean and this contract does not do: updating the service separately from the
   app, a full log viewer (only the tail), sending diagnostics anywhere, a tray.
