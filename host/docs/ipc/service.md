# IPC: `service.*`, the `problems` topic, and m80d's own command line (core)

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types:
`m80_ipc::api::service` (`host/crates/m80-ipc/src/api/service.rs`); served by the core feature
`lifecycle` (`host/crates/m80d/src/features/lifecycle/`; `service` stays a reserved feature id). Contract:
[`docs/contracts/lifecycle/`](../../../docs/contracts/lifecycle/README.md) (`ipc.md` §1–2, fixtures in
`fixtures/`), which replaces gaps1 row 2's `service.login_item.*` (never built).

| method | params | result |
|---|---|---|
| `service.stop` | — | `{}` |

| topic | notification method | params |
|---|---|---|
| `problems` | `problems` | `{"problems": [Problem]}` |

## `service.stop`

The answer is sent first; then (at least 50 ms later, after the response is written) the service stops
exactly as on SIGTERM: the link is closed, features stop, the exit record says `stopped` with the message
`stopped on request (service.stop)`, and the process exits 0, so launchd's `KeepAlive` (`SuccessfulExit`
false) does not restart it. A second call while stopping answers `{}` again. Never fails. Any client of the
same user may call it (the socket is private to the user, [`../IPC.md`](../IPC.md) §1). A service older than
this answers -32601; `m80d stop` then falls back to launchd or a signal. `m80ctl service stop`.

## `status` additions

`status.service` (`ServiceInfo`, [`status.md`](status.md)) carries four more members:

| member | type | meaning |
|---|---|---|
| `api_major` | int | the app protocol major this service speaks; **1**. A client that speaks another major does not drive the service. Absent (an older service) = 1 |
| `exe` | string \| null | the canonical path of the running executable; null when unknown (and in services built by tests) |
| `started_by` | `"login_item"` \| `"app"` \| `"other"` | from `m80d run --started-by`; `other` when not given. Absent = `other`; an unknown value decodes as `other` |
| `log_path` | string \| null | the log file of `--log-file` when m80d writes one; else the regular file standard error goes to (macOS `fcntl(F_GETPATH)`, Linux `/proc/self/fd/2`), null for a terminal, a pipe or nothing; Windows: null without `--log-file` |

`status` gains **`problems`**: `[Problem]`, always present (possibly empty), sorted by severity (`error`,
`warning`, `info`), then newest `since_ms` first, then `id`. Absent (an older service) = `[]`.

## `Problem` and the topic `problems`

`{"id", "severity": "error" | "warning" | "info", "title", "detail", "since_ms", "feature", "action"?}`:
`id` is `<area>.<name>` (area `[a-z][a-z0-9_]{0,15}`, name `[a-z][a-z0-9_]{0,31}`), `title` 1–64 bytes,
`detail` 0–256 bytes, `since_ms` when the id was set (kept while it stays set), `feature` the area, `action`
`{"kind": "open" | "call" | "app", "target", "params"?, "label"}` (omitted when there is none). A problem is a
condition: set while it holds, cleared when it passes; in memory only (a new run starts empty); at most 32 at
once. The ids, who reports them and when: the contract's README "Problem ids" (`service.log_file`: the log
file of `--log-file` could not be opened, warning, until the service stops).

The topic `problems` sends the whole list at once on subscribe (also when empty), then after every change;
changes within 100 ms are one notification. `m80ctl service problems [--watch]` prints the list, one problem
per line (severity, id, title, detail).

## `m80d run`

| option | meaning |
|---|---|
| `--log-file <PATH \| default>` | write the log (the `tracing` format, no colours) to this file instead of standard error; `default` = macOS `~/Library/Logs/m80d.log`, Windows `%LOCALAPPDATA%\m80\m80d.log`, Linux `$XDG_STATE_HOME/m80d.log` (else `~/.local/state/m80d.log`). The directory is created, the file is 0600 on Unix and opened before the config is loaded (a config error is in it). Past 10 MiB it is renamed to `<name>.1` (replacing the previous one) and a new file starts. If it cannot be opened the service logs to standard error and sets the problem `service.log_file`. Windows: a console the process alone owns is freed |
| `--started-by <login-item \| app \| other>` | reported as `status.service.started_by`; default `other`. The login item passes `login-item`, the app's own starts pass `app` |
| `--lock-file PATH` | the instance lock (default `<data dir>/m80d.lock`); the exit record goes next to it |

**Exit codes** (`fixtures/exit_codes.json`):

| code | reason | when |
|---|---|---|
| 0 | `stopped` | SIGTERM, SIGINT (Ctrl-C), `service.stop` |
| 1 | `failed` | any other failure before the service runs (runtime, lock file I/O, connector) |
| 2 | `usage` | the command line is not understood |
| 3 | `already_running` | another m80d holds the instance lock (**was 1**) |
| 4 | `config_invalid` | `config.toml` unreadable or invalid, or an invalid `--endpoint` / `--socket` (**was 2**) |
| 5 | `socket` | the IPC socket or pipe cannot be created (was 1) |
| 101 | `panic` | a panic on the main thread |

Scripts that expected 2 for a bad config see 4. launchd itself reports 78 when it cannot run a program, so
m80d avoids the sysexits range.

**The exit record** `<lock file's directory>/m80d.exit.json` (default `<data dir>/m80d.exit.json`), written
atomically (temporary file + rename) before every exit of the table, after the log file is opened:

```json
{"v": 1, "pid": 4242, "version": "0.2.0", "started_ms": 1794528614000, "ended_ms": 1794528614012,
 "code": 4, "reason": "config_invalid", "message": "invalid config …: TOML parse error at line 3, column 9 …",
 "file": "…/config.toml", "line": 3, "holder_pid": null}
```

`message` is the error's full text as logged (`m80d: <message>`), at most 2048 bytes; `file` and `line` (1-based,
the TOML error's line or the line of the key a validation error names) for `config_invalid`; `holder_pid` (the
pid in the lock file) for `already_running`. A panic hook logs `panic: <message> at <file>:<line>:<col>` and
writes the record (101). A crash by a signal writes nothing; a record that cannot be written is logged at warn.

## The control subcommands

None of them loads or needs a valid `config.toml`; none writes the exit record. Without `--json` each prints
the same facts for people. With `--json` each prints exactly one JSON object on standard output and exits 0,
or prints `{"error": {"kind", "message"}}` and exits 1 (a command line they do not understand: kind `usage`).
They are how MASS80 Manager drives the m80d it carries, and how people without the app manage the service.

| command | prints |
|---|---|
| `m80d --version` | `m80d <version>` |
| `m80d login-item [status \| on \| off \| repair] [--json]` | `LoginItem` (default `status`) |
| `m80d start [--json]` | `{"how": "already_running" \| "login_item" \| "session" \| "spawned", "pid", "repaired"}` |
| `m80d stop [--json] [--timeout-ms N]` | `{"how": "ipc" \| "launchd" \| "signal" \| "not_running", "pid"}` (N default 5000, 100–60000) |
| `m80d diagnose [--json] [--log-lines N]` | `Diagnosis` (N default 20, 0–500) |

**`LoginItem`**: `{"supported", "enabled", "path", "program", "health", "mechanism"}` — `path` where it lives
(macOS `~/Library/LaunchAgents/dev.m80.m80d.plist`, Windows `HKCU\Software\Microsoft\Windows\CurrentVersion\
Run\m80d`), `program` the program it starts (null without an item), `health` in this order: `off` (no item),
`missing_program` (its program does not exist: the app was moved or deleted), `blocked` (turned off by the user:
macOS `launchctl print-disabled gui/<uid>`, Windows Task Manager's `StartupApproved` first byte `03`), `ok` (it
starts this m80d), `other_program`; `unsupported` (Linux), `mechanism` `launch_agent` / `run_key` / null.
`on` writes the item for this m80d (`run --log-file default --started-by login-item`), `off` removes it (a
missing one is fine), `repair` replaces only its program by this m80d and keeps every other argument; none of
them loads, starts, unloads or stops anything. Error kinds `unsupported`, `no_item`, `io`.

**`m80d start`**: 1. the endpoint answers `status` within 1 s → `already_running`; 2. macOS: `launchctl list`
shows the label with a pid → error `not_answering`; 3. macOS with a login item (repaired first when its program
is missing): `launchctl bootout gui/<uid>/dev.m80.m80d` (errors ignored), `launchctl bootstrap gui/<uid>
<plist>` → `login_item`; 4. macOS: the session job `<data dir>/launchd/dev.m80.m80d.plist` (the same plist with
`--started-by app`, not a login item) bootstrapped → `session`; 5. `<this m80d> run --log-file default
--started-by app` detached (standard error appended to the log file) → `spawned` (Windows and Linux: the only
way). Error kind `spawn`. It does not wait for the service to answer.

**`m80d stop`**: `service.stop`, then until the endpoint closes and (macOS) `launchctl list` shows no pid, at
most `--timeout-ms` → `ipc`; else, macOS with the label loaded → `launchctl bootout` → `launchd`; else the lock
holder (only while the lock is held) or the pid the service reported: SIGTERM, 2 s, SIGKILL (Windows:
TerminateProcess) → `signal`; nothing runs → `not_running`.

**`Diagnosis`**: `{"v": 1, "version", "exe", "endpoint", "answering", "pid", "lock": {"path", "pid", "alive"},
"launchd": {"label", "loaded", "pid", "last_exit": {"code"} | {"signal"} | null} | null, "exit_record", "config":
{"path", "ok", "error", "line"}, "log": {"path", "exists", "lines", "truncated"}, "login_item"}`. The lock is only
read (never taken); `launchd` is the label's line of `launchctl list` on macOS while it is loaded, null otherwise;
`config` is the default config (`$M80D_CONFIG`, else the platform's) parsed and validated as `m80d run` would; `log`
is the last lines of the running service's `log_path` (else the default log file): at most the last 256 KiB
read, lines cut to 2000 bytes, `truncated` when lines or bytes were left out. Only `launchctl list`,
`print-disabled`, `bootout`, `bootstrap` and `reg query` / `add` / `delete` on the Run values are ever run.

## `m80d install` / `uninstall`

Kept for people without the app: `install [-- extra run args]` is `login-item on` with the extra arguments
appended, then (macOS) `launchctl bootout` + `bootstrap` (Windows: the Run value, then a start). The plist:

```xml
<key>Label</key><string>dev.m80.m80d</string>
<key>AssociatedBundleIdentifiers</key><array><string>dev.m80.manager</string></array>
<key>ProgramArguments</key><array><string>/…/m80d</string><string>run</string><string>--log-file</string>
  <string>default</string><string>--started-by</string><string>login-item</string> …extra…</array>
<key>RunAtLoad</key><true/>  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
<key>ThrottleInterval</key><integer>10</integer>  <key>ProcessType</key><string>Background</string>
<key>StandardOutPath</key> / <key>StandardErrorPath</key>: ~/Library/Logs/m80d.log
```

(byte-exact: the contract's `fixtures/login_item_files.json`). A plist an older `m80d install` wrote keeps
working; its service reports `started_by` `other`. `uninstall` unloads the job and removes the plist (Windows:
the Run value; Linux: the systemd user unit, which keeps `m80d run` + the extra arguments). `--dry-run` prints
what would be done.
