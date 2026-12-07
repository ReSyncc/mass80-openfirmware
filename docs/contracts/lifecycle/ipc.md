# `lifecycle` interfaces

Three interfaces, all fixed by this contract (behaviour: `README.md`; examples: `fixtures/`):

1. **Service IPC** (m80d ↔ any client, JSON-RPC as `host/docs/IPC.md`): new `status` members, `service.stop`, the topic
   `problems`.
2. **m80d's command line**: `m80d run`'s new options, exit codes and exit record, and the control subcommands
   `login-item`, `start`, `stop`, `diagnose` with `--json` output. The app drives the m80d it carries through these.
3. **App commands** (Tauri bridge ↔ webview): commands and the `m80:service` event.

Field names are the JSON keys; "absent" and `null` are as written per field. Clients ignore unknown fields.

## 1. Service IPC

### `status` additions

`ServiceInfo` (`status.service`) gains four members (*decided by the author*; `log_path` is gaps1 row 29's member with
its rule amended, README "The log"):

| member | type | meaning |
|---|---|---|
| `api_major` | uint | the app protocol major this service speaks; **1** for every service so far. A client that speaks another major does not drive the service (README "Version check"). Absent (a service before this contract) = 1 |
| `exe` | text \| null | the canonical absolute path of the running executable (`std::env::current_exe`, canonicalised); null when unknown and in services built by tests |
| `started_by` | `"login_item"` \| `"app"` \| `"other"` | from `m80d run --started-by` (README "Who manages it"); `other` when not given. Absent = `other`; an unknown value decodes as `other` |
| `log_path` | text \| null | README "The log", rule L1–L3 |

`Status` gains **`problems`**: `[Problem]`, always present (possibly empty), in the order of README "Problems"
(severity, newest first, id). Absent (a service before this contract) = `[]`.

`fixtures/ipc_status.json`, `ipc_status_no_problems.json`, `ipc_status_old_service.json` (with the defaults a client
assumes).

### `Problem`

`{"id": text, "severity": "error" | "warning" | "info", "title": text, "detail": text, "since_ms": uint,
"feature": text, "action"?: Action}`

| field | meaning |
|---|---|
| `id` | `<area>.<name>`: `area` `[a-z][a-z0-9_]{0,15}`, `name` `[a-z][a-z0-9_]{0,31}`; stable, allocated in README "Problem ids" |
| `severity` | `error`: something the user expects does not work now; `warning`: works partly or will stop working; `info`: a deliberate configuration the user may have forgotten |
| `title` | English, one line, 1–64 bytes (cut at a character boundary) |
| `detail` | English, 0–256 bytes, may name ports, file names of the service's own files, OS and device error messages, versions, counts; never file contents, typed text, clipboard contents, media titles or artists, Quick Action commands or arguments, plugin data, credentials (README "What a problem may say") |
| `since_ms` | wall clock (Unix ms) when this id was set, kept while it stays set (a `set` that only changes the text keeps it) |
| `feature` | the `area` part of `id` (the app maps it to a page, README "In the app") |
| `action` | omitted when there is none |

`Action`: `{"kind": "open" | "call" | "app", "target": text, "params"?: object, "label": text}`; `label` 1–32 bytes.

| kind | `target` | the app does |
|---|---|---|
| `open` | a page: `overview`, `device`, `files`, `computers`, `display_sleep`, `stats`, `appearance`, `quick_actions`, `plugins` | opens it (a page this app does not have: Overview) |
| `call` | a service method **in the problem's own area's namespace** (`time.sync` for `time.*`) | sends it with `params` (default `{}`); toast with the outcome. A method outside the area is refused by the app and not sent |
| `app` | `restart_service` or `open_logs` | runs its own command (`restart_service`, `reveal {"what": "log"}`) |

`fixtures/problems_examples.json` has one per allocated id.

### Topic `problems`

| topic | notification method | params | when |
|---|---|---|---|
| `problems` | `problems` | `{"problems": [Problem]}`, the whole list as `status.problems` | at once on subscribe (the current list, also when empty), then after every change: a problem set, cleared, or changed in severity, title, detail or action. Changes within 100 ms are sent as one notification; a `set` that changes nothing sends nothing |

A core topic, registered in `api/service.rs` (`TOPICS = ["problems"]`), served by the core `lifecycle` feature. It is
subscribed like any other (`fixtures/ipc_subscribe_problems.json`); a client re-reads `status` after reconnecting.
`fixtures/ipc_problems_notification.json`, `ipc_problems_notification_empty.json`.

### `service.stop`

| method | params | result |
|---|---|---|
| `service.stop` | — | `{}` |

The answer is sent first; then (at least 50 ms later, after the response is written) the service stops exactly as on
SIGTERM: the link is closed, features stop, the exit record says `stopped` with the message `stopped on request
(service.stop)`, and the process exits 0, so launchd's `KeepAlive` (`SuccessfulExit` false) does not restart it. A
second call while stopping answers `{}` again. Never fails. Any client of the same user may call it (the socket is
private to the user, `host/docs/IPC.md` §1). `fixtures/ipc_service_stop.json`.

### Rust types (`host/crates/m80-ipc/src/api/service.rs`, the stub of pre-commit L2 holds all of them)

```rust
pub mod method { pub const SERVICE_STOP: &str = "service.stop"; }
pub mod notify { pub const PROBLEMS: &str = "problems"; }
pub const TOPICS: &[&str] = &["problems"];
/// The app protocol major this build speaks (`status.service.api_major`).
pub const API_MAJOR: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartedBy { LoginItem, App, #[default] #[serde(other)] Other }

/// This contract's `status.service` members, flattened into `ServiceInfo` (`#[serde(flatten)] pub process`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessInfo {
    #[serde(default = "api_major_default")] pub api_major: u32,   // 1
    #[serde(default)] pub exe: Option<String>,
    #[serde(default)] pub started_by: StartedBy,
    #[serde(default)] pub log_path: Option<String>,
}
impl Default for ProcessInfo { /* api_major 1, the rest None / Other */ }

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity { Error, Warning, Info }        // this order is the sort order

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind { Open, Call, App }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProblemAction {
    pub kind: ActionKind,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub params: Option<serde_json::Value>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub id: String,
    pub severity: Severity,
    pub title: String,
    pub detail: String,
    pub since_ms: u64,
    pub feature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub action: Option<ProblemAction>,
}

/// Params of the `problems` notification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProblemsNotification { pub problems: Vec<Problem> }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitReason { Stopped, Failed, Usage, AlreadyRunning, ConfigInvalid, Socket, Panic }

/// `<data dir>/m80d.exit.json` (README "The exit record").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitRecord {
    pub v: u32,                       // 1
    pub pid: u32,
    pub version: String,
    pub started_ms: u64,
    pub ended_ms: u64,
    pub code: i32,
    pub reason: ExitReason,
    pub message: String,              // at most 2048 bytes
    pub file: Option<String>,
    pub line: Option<u32>,
    pub holder_pid: Option<u32>,      // already_running: the pid in the lock file
}
```

`host/crates/m80-ipc/src/api/status.rs` (pre-commit L3): `ServiceInfo` gains `#[serde(flatten)] pub process:
super::service::ProcessInfo` and `Status` gains `#[serde(default)] pub problems: Vec<super::service::Problem>`.

### m80ctl

`m80ctl service stop`; `m80ctl service problems [--watch]` (prints `status.problems`, one per line: severity, id,
title, detail; `--watch` subscribes `problems` and prints each list). In `host/crates/m80ctl/src/cmd/service.rs`.

## 2. m80d's command line

### `m80d run` options (new)

| option | meaning |
|---|---|
| `--log-file <PATH \| default>` | write the log to this file instead of standard error (README "The log"); `default` = `m80_ipc::paths::log_file()` |
| `--started-by <login-item \| app \| other>` | reported as `status.service.started_by`; default `other`. The login item passes `login-item`, the app's own starts pass `app` |

Exit codes (`fixtures/exit_codes.json`) and the exit record: README "How m80d ends".

### Control subcommands

None of them loads or needs a valid `config.toml` (they work when the config is broken, which `diagnose` then
reports); none of them writes the exit record. Without `--json` each prints the same facts as text for people. With
`--json` each prints exactly one JSON object on standard output and exits 0, or prints `{"error": {"kind": text,
"message": text}}` and exits 1. A command line one of them does not understand is such an error too, of kind `usage`
(also exit 1, never clap's 2; *maintainer, 2026-11-14*, as built); `m80d run`'s own usage error keeps exit 2 and its
exit record. They use the platform's real system only through `LifecycleEnv` (README "Seams").

| command | prints |
|---|---|
| `m80d --version` | `m80d <version>` (built: clap) — `fixtures/cli_version.json` |
| `m80d login-item [status \| on \| off \| repair] [--json]` | `LoginItem` (default `status`) |
| `m80d start [--json]` | `{"how": "already_running" \| "login_item" \| "session" \| "spawned", "pid": uint \| null, "repaired": bool}` |
| `m80d stop [--json] [--timeout-ms N]` | `{"how": "ipc" \| "launchd" \| "signal" \| "not_running", "pid": uint \| null}` (N default 5000, 100–60000) |
| `m80d diagnose [--json] [--log-lines N]` | `Diagnosis` (N default 20, 0–500) |

`m80d install [-- extra run args]` and `m80d uninstall` keep their built behaviour (write the login item and load and
start it now; unload and remove it) with the plist of README "The plist" (`install` = `login-item on` with the extra
arguments appended, then `bootout` + `bootstrap`). They are how people without the app manage the service.

**`LoginItem`**: `{"supported": bool, "enabled": bool, "path": text | null, "program": text | null, "health": Health,
"mechanism": "launch_agent" | "run_key" | null}` — gaps1 row 2's shape with three members added.

| member | meaning |
|---|---|
| `supported`, `enabled`, `path` | as gaps1 row 2: macOS and Windows only; the item exists now; where it lives, for people (the plist's path; `HKCU\…\Run\m80d`) |
| `program` | the program it starts (the plist's `ProgramArguments[0]`; the first argument of the Run value's command line); null when there is no item |
| `health` | `off` (no item), `ok` (starts this m80d), `other_program` (starts another m80d that exists), `missing_program` (starts a program that does not exist: the app was moved or deleted), `blocked` (the user turned it off in System Settings or Task Manager), `unsupported`; `unknown` only from the app when it has no m80d to ask. README "Health" |
| `mechanism` | `launch_agent` (macOS), `run_key` (Windows), null |

* `on`: writes the item for **this** m80d (`std::env::current_exe`, canonical) with the login arguments `run --log-file
  default --started-by login-item`, replacing an existing one. Never loads, starts or stops anything (gaps1's rule,
  kept). Error kinds: `unsupported`, `io`.
* `off`: removes the item; removing a missing one is not an error. Never unloads or stops anything.
* `repair`: replaces only the **program** of an existing item by this m80d and keeps every other argument (an item
  `m80d install -- --endpoint …` wrote keeps its endpoint). Error kinds `no_item`, `unsupported`, `io`. Used for
  `missing_program` (automatically) and `other_program` (the user's "Use this app’s copy").
* `status`: reads; never writes. A plist that exists but cannot be read as one (no `ProgramArguments`) is an `io`
  error of `status`; inside `Diagnosis` (which never fails) it reads as `health` `unknown` with `enabled` false
  (*maintainer, 2026-11-14*, as built).

Fixtures: `cli_login_item_*.json`; the files: `login_item_files.json`; the health cases: `login_item_health.json`; the
exact `launchctl` / `reg` commands: `launchd_commands.json`.

**`m80d start`** (README "How the app starts the service"), in this order:

1. The endpoint (`Diagnosis.endpoint`) answers `status` within 1 s → `already_running` with its pid.
2. macOS: `launchctl list` shows the label `dev.m80.m80d` with a pid (running but not answering) → error
   `not_answering` (`the service runs (pid N) but does not answer at <endpoint>`); nothing is started.
3. macOS with a login item: `missing_program` → `repair` first (`repaired: true`); then `launchctl bootout
   gui/<uid>/dev.m80.m80d` (errors ignored: it clears a job loaded from an older plist) and `launchctl bootstrap
   gui/<uid> ~/Library/LaunchAgents/dev.m80.m80d.plist` → `login_item`. A refused bootstrap falls through to 4.
4. macOS session job: write `<data dir>/launchd/dev.m80.m80d.plist` (the same plist with `--started-by app`), `launchctl
   bootout …` (ignored), `launchctl bootstrap gui/<uid> <that plist>` → `session`. Refused → 5.
5. Spawn `<this m80d> run --log-file default --started-by app` detached (stdin and stdout null, stderr appended to the
   log file; its own process group; Windows `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW`) →
   `spawned` with its pid. On Windows and Linux this is the only way (steps 2–4 are macOS only). Error kind `spawn`.

It does not wait for the service to answer (the app confirms it itself). `cli_start_*.json`.

**`m80d stop`**: 1. `service.stop` over IPC, then wait until the endpoint stops answering and (macOS) `launchctl list`
shows no pid for the label, at most `--timeout-ms` → `ipc`. 2. No answer or still running: macOS with the label
loaded → `launchctl bootout gui/<uid>/dev.m80.m80d` (launchd sends SIGTERM, then SIGKILL) → `launchd`; else the pid
from the lock file, **only while the lock is held** (`m80d stop` tries the lock and releases it at once; a pid in a lock
nobody holds may belong to another program now and is never signalled), else the pid the service itself reported in
`status`: SIGTERM, 2 s, SIGKILL (Windows: `TerminateProcess`) → `signal` (*maintainer, 2026-11-14*, as built). 3. Nothing runs →
`not_running`. `cli_stop_*.json`.

**`Diagnosis`** (`m80d diagnose --json`):

```json
{"v": 1, "version": text, "exe": text,
 "endpoint": text, "answering": bool, "pid": uint | null,
 "lock": {"path": text, "pid": uint | null, "alive": bool},
 "launchd": {"label": "dev.m80.m80d", "loaded": bool, "pid": uint | null,
             "last_exit": {"code": int} | {"signal": uint} | null} | null,
 "exit_record": ExitRecord | null,
 "config": {"path": text, "ok": bool, "error": text | null, "line": uint | null},
 "log": {"path": text, "exists": bool, "lines": [text], "truncated": bool},
 "login_item": LoginItem}
```

| member | how it is read |
|---|---|
| `version`, `exe` | this m80d |
| `endpoint` | the `[ipc] path` of the config when the config is valid and sets one, else the client rule (`M80D_SOCKET`, else the platform default; `m80_ipc::paths::endpoint(None)`) |
| `answering`, `pid` | `status` on `endpoint` within 1 s; its `service.pid` |
| `lock` | the instance lock file's recorded pid and whether that process exists. **Never takes the lock** (a probe could make a starting m80d fail with `already_running`) |
| `launchd` | macOS: the line of `dev.m80.m80d` in `launchctl list` (README "Reading launchd") while the label is loaded; null when it is not in the list (`fixtures/cli_diagnose_already_running.json`) and on other platforms (*maintainer, 2026-11-14*) |
| `exit_record` | `<data dir>/m80d.exit.json`; null when absent or unreadable |
| `config` | the default config path (`$M80D_CONFIG`, else the platform's), parsed and validated as `m80d run` would; `error` is the full message, `line` its line when it has one; a missing file is `ok` |
| `log` | the last `--log-lines` lines of the log file (`log_path` of the running service when `answering`, else `m80_ipc::paths::log_file()`), README "Log tail bounds" |
| `login_item` | `login-item status` |

`cli_diagnose_*.json`. Only the `launchctl` commands of `fixtures/launchd_commands.json` and `reg query` are run.

## 3. App commands (Tauri bridge, `host/ui/src-tauri/`)

Not service IPC: they work while the service is down. Every one is serialised with the others that change something
(one start, stop, restart or login-item change at a time; a call while one runs waits for it). A command whose action
is not in `ServiceLifecycle.actions` at the time it runs changes nothing and returns the current state (no error).

| command | args | result |
|---|---|---|
| `service_state` | — | `ServiceLifecycle` |
| `start_service` | — | `ServiceLifecycle` once the attempt has settled (`running`, `wrong_version`, `failed_to_start`, …) |
| `stop_service` | — | `ServiceLifecycle` (`stopped`, reason `stopped_by_user`) |
| `restart_service` | — | `ServiceLifecycle` once settled |
| `login_item` | — | `LoginItem` (`health` `unknown` when the app has no m80d) |
| `set_login_item` | `{"enabled": bool}` | `LoginItem` after the change (`m80d login-item on` / `off`) |
| `use_this_copy` | — | `LoginItem` after `m80d login-item repair` (the page then runs `restart_service` when it is offered: README "Start at login row") |
| `service_log` | `{"lines"?: uint}` (1–500, default 200; outside: clamped) | `{"path", "exists", "lines", "truncated"}` (`Diagnosis.log`) |
| `reveal` | `{"what": "log" \| "config"}` | `{}`: shows that file in Finder or Explorer (Linux: opens its folder). The path is the bridge's own (`Diagnosis.log.path`, `config.path`), never one from the webview |
| `service_details` | — | `{"text": text}`, below |
| `ack_notice` | — | `ServiceLifecycle` with `notice` null (stored in the app's state file) |
| `dismiss_incident` | — | `ServiceLifecycle` with `incident` null (stored) |

Errors: `UiError` (`{"kind": "internal", "message"}`) for `set_login_item` and `use_this_copy` when m80d reports an
error (its `message`; the page shows "Could not change Start at login: <message>"), and for `reveal` when the file
does not exist (`the service writes no log file` / `there is no configuration file`; the page shows "Could not open
the logs: <message>" / "Could not show the configuration file: <message>"). The others never fail.
`fixtures/app_*.json`.

**Event `m80:service`**: payload `ServiceLifecycle`, emitted after every change of it (several changes within 100 ms:
the last one). The built event `m80:connection` now reports `connected: true` only while the state is `running`
(README "Confirmed"); the passthrough commands (`rpc`, `status`, …) answer `service_down` in every other state.
`fixtures/event_m80_service.json`.

**`ServiceLifecycle`**:

```json
{"state": State, "since_ms": uint,
 "managed": "login_item" | "app" | "elsewhere" | null,
 "service": {"version", "api_major", "pid", "exe", "started_by", "log_path", "uptime_ms"} | null,
 "app": {"version": text, "api_major": uint, "m80d": text | null, "m80d_version": text | null,
         "platform": "macos" | "windows" | "linux"},
 "update": bool,
 "reason": Reason | null,
 "incident": {"at_ms": uint | null, "recovered": bool, "reason": Reason} | null,
 "restarts": {"recent": uint, "limit": 3, "window_s": 60, "gave_up": bool},
 "notice": "login_item_enabled" | "login_item_repaired" | null,
 "stopping": bool,
 "actions": [Action]}
```

| member | meaning |
|---|---|
| `state` | `checking`, `starting`, `running`, `not_responding`, `stopped`, `failed_to_start`, `crashed`, `restarting`, `wrong_version` (README "Service states") |
| `since_ms` | when `state` was entered |
| `managed` | who keeps it running (README "Who manages it"); null while no service runs |
| `service` | the running service, or the last one seen in this app run, from its `status`; null when none was seen |
| `app` | the app, and the m80d it carries (`--version` read once at start); `m80d` null when not found |
| `update` | the service is the app's own (`managed` not `elsewhere`), speaks the same `api_major`, and its `version` differs from `m80d_version` |
| `reason` | why it is not running or not usable: set in `stopped`, `failed_to_start`, `crashed`, `wrong_version`, `not_responding`; null otherwise |
| `incident` | the last unexpected end the app saw or found at start, until dismissed (README "Incidents") |
| `restarts` | unexpected ends counted in the last `window_s` seconds; `gave_up` once `recent` reached `limit` (until Start or Restart) |
| `notice` | a one-time notice the app must show (README "Start at login is on by default") |
| `stopping` | a stop runs (Stop, or the first half of a restart) |
| `actions` | what the app offers now, in this order: `start`, `restart`, `stop`, `show_config`, `open_logs`, `copy_details` (`fixtures/actions.json`) |

**`Reason`**: `{"kind": Kind, "text": text, "detail": text | null, "file": text | null, "line": uint | null, "exit":
{"code": int, "name"?: text} | {"signal": uint, "name": text} | null, "source": "exit_record" | "process" | "launchd"
| "diagnose" | "app"}`. `text` is the plain sentence for people (the design's, README "Reason kinds"; the templates in
`fixtures/reason_cases.json` `texts`); `detail` is the service's own message (multi-line, at most 2048 bytes) or the
app's explanation; `file` and `line` for `config_invalid`. Kinds: README "Reason kinds".

**`service_details` text** ("Copy details", `fixtures/app_service_details.json`): plain text lines, in order:
`MASS80 Manager <version> (app protocol <n>) on <platform>`; `Service state: <state> since <since_ms>`; when there is a
reason, `Reason: <text>`, `Exit: code <n>` or `Exit: signal <n> (<name>)` when known, and `Service message:` followed
by the detail lines indented by two spaces; `App's m80d: <path> (<version>)`; when a service was seen, `Last seen
service: <exe> <version>, protocol <n>, pid <pid>, started by <started_by>`; `Start at login: <health> (<path> ->
<program>)`; `Config: <path> (ok | invalid)`; `Log: <path>, last <n> lines:` and the last 50 log lines indented by two
spaces. Nothing else (no environment, no config contents beyond the service's own error message).

### TypeScript (`host/ui/src/lifecycle/types.ts`, the stub of pre-commit U1 holds them)

`ServiceLifecycle`, `LifecycleState`, `Managed`, `Reason`, `ReasonKind`, `LifecycleAction`, `LoginItem`,
`LoginItemHealth`, `LogTail` as above, and the client the screens use:

```ts
export interface LifecycleClient {
  state(): Promise<ServiceLifecycle>;
  start(): Promise<ServiceLifecycle>;
  stop(): Promise<ServiceLifecycle>;
  restart(): Promise<ServiceLifecycle>;
  loginItem(): Promise<LoginItem>;
  setLoginItem(enabled: boolean): Promise<LoginItem>;
  useThisCopy(): Promise<LoginItem>;
  log(lines?: number): Promise<LogTail>;
  reveal(what: "log" | "config"): Promise<void>;
  details(): Promise<string>;
  ackNotice(): Promise<ServiceLifecycle>;
  dismissIncident(): Promise<ServiceLifecycle>;
  /** Every `m80:service` event; returns the unsubscribe function. */
  subscribe(handler: (s: ServiceLifecycle) => void): () => void;
}
```

The problem types (`Problem`, `ProblemAction`) and `Status.problems?`, `ServiceInfo.api_major?`, `exe?`,
`started_by?`, `log_path?` are core service types in `host/ui/src/service/types.ts` (pre-commit U2, beside gaps1's S5).
