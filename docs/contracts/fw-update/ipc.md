# `fw-update` interfaces

Four interfaces, all fixed by this contract (behaviour: `README.md`; examples: `fixtures/`, pre-commit FU-P5):

1. **Service IPC** (m80d ↔ any client, JSON-RPC as `host/docs/IPC.md`): the namespace `fw.*` and the topic `fw`.
2. **`m80ctl fw`**: read-only commands and the write-free rehearsal.
3. **App commands** (Tauri bridge ↔ webview): `fw_*` and the event `m80:fw`.
4. **Files**: the image manifest, the journal, the keyboard record, the image store.

Field names are the JSON keys; "absent" and `null` are as written per field. Clients ignore unknown fields.
User-facing texts (`Reason.text`, `Reason.next`) are English placeholders for the design (README "What the
person sees"); they live in one table in the service (`features/fw/texts.rs`), so a change is an edit there only. The
fixtures (`fixtures/`, `gen_fixtures.py --check`) are the reference model of every rule here; `fixtures/README.md`
lists them.

## 1. Service IPC

### Methods

| method | params | result |
|---|---|---|
| `fw.status` | — | `FwStatus` |
| `fw.check` | `{"source": Source}` | `FwCheck`: what `fw.start` would do with this source and the keyboard now; reads the image and its manifest, never touches a keyboard port |
| `fw.start` | `{"source": Source, "confirm": Confirm, "dry_run"?: bool, "route"?: "auto" \| "catch", "hold_s"?: uint}` | `{"job_id": uint}` once the job exists (it runs on; follow the topic) |
| `fw.cancel` | `{"job_id": uint}` | `FwStatus` after the cancel took effect (README "Cancel"); `-32010` `not_cancellable` while the job runs with `cancellable` false (`writing` to `confirming`), `bad_state` for a finished job (`fixtures/cancel_cases.json`) |
| `fw.retry` | `{"job_id": uint}` | `FwStatus`: the job leaves `waiting_for: "retry"` and runs the catch again (`attempt` + 1); `-32010` `bad_state` otherwise |
| `fw.dismiss` | `{"job_id": uint}` | `FwStatus` without that finished job (`job` null); a pending recovery stays; `-32010` `bad_state` while the job runs |

A `job_id` that is not the current or last job is `-32010` `no_job` for the three.

* `dry_run` (default false): a **rehearsal** (README A12): the job ends after `checking` with a hard reset, outcome
  `rehearsed`; nothing is written. `route` (default `auto`) and `hold_s` (0–120, default 0: seconds to wait in the
  downloader after the checks, then read the boot region again, for FU-H3) are accepted **only with `dry_run`**;
  otherwise `-32602`.
* `fw.start` refusals before the job exists are errors (below); refusals the job finds later are its `result`. The
  order of `fw.start`'s checks (`fixtures/start_cases.json`): the params (`-32602`, `data.key` one of `route`,
  `hold_s`, `sha256` (not 64 lowercase hex: an 8-digit prefix is not a confirmation), `device_id` (not 12 lowercase
  hex), `path` (not absolute)); then `unavailable`, `busy`, `locked` (`-32010` with that `data.kind`); then `fw.check`'s
  refusals for the same source, then `confirm_mismatch`, then `older` (an older version without `allow_older`), all
  together in one `-32010` `refused`; else the job is created (route `catch` when a rehearsal asks for it).
* Any client of the same user may call these (the socket is the user's, `host/docs/IPC.md` §1); the rules of README
  "Who may start an update" keep the product's own surfaces away from `fw.start`.

**`Source`**: `{"kind": "bundled"}` | `{"kind": "file", "path": text}` (absolute; the manifest is `path + ".json"`) |
`{"kind": "recovery"}` (the cached target of the keyboard's last job while that job's journal is unresolved: a write
that did not verify, `FwStatus.recovery` set; or a `stopped` result, a written image that has not confirmed a start;
README "When the app or the service dies"; this is what "Write it again" sends after either) | `{"kind":
"previous"}` (the cached previous image of the keyboard, `FwStatus.previous`).

**`Confirm`**: `{"sha256": text, "device_id": text, "allow_older"?: bool}`: the image's SHA-256 (64 lowercase hex)
and the keyboard's id (12 lowercase hex) as `fw.check` showed them to the person; `allow_older` (default false) is
needed to install an older version (README I11). Both must equal what the job finds (`confirm_mismatch`).

### Topic `fw`

| topic | notification method | params | when |
|---|---|---|---|
| `fw` | `fw` | `FwStatus` | at once on subscribe, then after every change: a stage, `waiting_for`, a result, `recovery`, `offer`, `bundled`, `previous` or `keyboard`; progress at most every 100 ms; changes within 100 ms are sent as one |

### Types

**`FwStatus`**:

```json
{"v": 1,
 "job": FwJob | null,
 "recovery": {"device_id": text, "job_id": uint, "since_ms": uint, "stage": "writing" | "verifying",
              "image": ImageInfo} | null,
 "bundled": ImageInfo | null,
 "previous": ImageInfo | null,
 "keyboard": Keyboard | null,
 "offer": "update" | "up_to_date" | "same_version" | "older" | "none"}
```

| member | meaning |
|---|---|
| `job` | the running job, or the last finished one until `fw.dismiss` or a new `fw.start` replaces it (also one the service found unfinished at start, README "When the app or the service dies") |
| `recovery` | set while `fw.recovery` is (README "Problems"): the keyboard, the job, the image a `recovery` job writes |
| `bundled` | the image this service's app carries (null: none, or the service has no bundled directory) |
| `previous` | the previous image cached for `keyboard` (README A4); null when none |
| `keyboard` | the keyboard the service knows now: linked, or its console on the bus and identified (README "Who the keyboard is"); during a job always the job's keyboard (also while it is unplugged); null otherwise |
| `offer` | `bundled` against the linked keyboard's version and build (README "Where it starts"); `none` without a bundled image, while the keyboard is not linked, or when its `fw_ver` does not parse (`fixtures/offer_cases.json`) |

**`Keyboard`**: `{"device_id": text, "linked": bool, "fw": text | null, "fw_ver": text | null, "build": text | null,
"console": bool, "recorded": bool}` — `fw`, `fw_ver` from HELLO and `build` from INFO while linked, the keyboard
record's last values while not linked (null without a record); `console`: a `303a:1001` is on the bus; `recorded`: a
keyboard record exists (README "The keyboard"; a linked m80fw keyboard always has one, it is written at every link).

**`FwJob`**:

```json
{"job_id": uint, "dry_run": bool,
 "source": "bundled" | "file" | "recovery" | "previous",
 "target": ImageInfo, "device_id": text,
 "from": {"fw_ver": text | null, "build": text | null} | null,
 "route": "command" | "console" | "catch" | null,
 "stage": "preparing" | "entering" | "catch" | "connecting" | "checking" | "writing" | "verifying" |
          "restarting" | "confirming" | "finished",
 "since_ms": uint, "started_ms": uint,
 "progress": {"done": uint, "total": uint} | null,
 "waiting_for": "unplug" | "plug_in" | "retry" | "replug" | null,
 "attempt": uint,
 "cancellable": bool,
 "retry_reason": Reason | null,
 "result": Result | null}
```

| member | meaning |
|---|---|
| `job_id` | unique per data directory (the journal keeps the last one) |
| `from` | the installed version and build before the job (null when not linked) |
| `route` | the route taken (null before `entering`); a `command` that fell back to the catch reads `catch` |
| `stage`, `since_ms` | README "The job"; when the stage was entered (wall clock, Unix ms) |
| `progress` | bytes during `checking` (the previous image), `writing`, `verifying`; null otherwise |
| `waiting_for` | what the person must do: `unplug`, `plug_in` (the catch), `retry` (answer with `fw.retry` or `fw.cancel`), `replug` (after the restart) |
| `attempt` | catch attempts so far: 0 until the first catch, 1 for the first (a job restored from the journal at start: 0) |
| `cancellable` | README "Cancel": true in `preparing` to `checking`, false from `writing` on |
| `retry_reason` | while `waiting_for` is `retry`: why the last try did not catch the keyboard (`catch_lost_race`, `catch_never_appeared`, `catch_sync_failed`, `catch_still_plugged`); null otherwise |
| `result` | set once in `finished` |

**`Result`**: `{"outcome": "updated" | "rehearsed" | "stopped" | "refused" | "write_interrupted" | "not_flashed",
"code": 0 | 1 | 2 | 3 | 4, "written": "no" | "partly" | "yes", "reason": Reason, "refusals": [Reason], "ended_ms":
uint}` — README "Outcomes"; `refusals` lists every refusal when `outcome` is `refused` (the first is `reason`), else
empty.

**`Reason`**: `{"kind": text, "text": text, "next": text, "detail": text | null}` — `kind` from "Reason kinds"
below; `text` and `next` from its row with the `{placeholders}` filled in (`next` is empty for `updated` and
`rehearsed`); `detail` the technical part for "Copy details" and the log (an OS error, the field that disagreed, a
hash), at most 512 bytes, informative only (tests compare `kind`, `text`, `next`).

**`ImageInfo`**: `{"source": "bundled" | "file" | "recovery" | "previous", "project": "m80fw", "version": text,
"build": text, "sha256": text, "size": uint, "idf": text | null, "built": text | null, "path": text | null}` — from
the image and its manifest; `path` only for `file` (the person's file, for display).

**`FwCheck`**:

```json
{"source": Source, "image": ImageInfo | null, "keyboard": Keyboard | null,
 "verdict": "update" | "same_version" | "older" | "reinstall" | "refused",
 "route": "command" | "console" | "catch" | null,
 "refusals": [Reason],
 "notes": ["file_source" | "older" | "same_version" | "catch_route" | "settings_may_reset"]}
```

`verdict` (`fixtures/check_cases.json`): `refused` when `refusals` is not empty (then `route` is null); `reinstall`
for `recovery`, when the installed version is unknown or does not parse, and, without a link, when the source's build
equals the keyboard's recorded build (amended 2026-11-15, README I11: linked, that is still the refusal
`same_build`); else by version against the installed one (README I11): `update`, `same_version`, `older` (a `file` or
`previous` source; a `bundled` one is refused `bundled_older`). A client tells the two meanings of `reinstall` apart
without a field of its own: `image.build` equals `keyboard.build` (the same build written again) or not (the
installed version is unknown). `image` is null when the source has no image or any of I1–I8 refused it. `refusals` come in this
order: the source (`no_bundled_image`, `no_recovery`, `no_previous`; then nothing else is checked), the image (I1–I8),
the keyboard (K1–K3, then `no_keyboard` or `unknown_keyboard`; with any of these I9 and I11 are skipped), I9
(`image_revision`, against the keyboard record's revision), I11 (`same_build`, `bundled_older`). `notes` are the
review's extra lines (README "The flow", review), in this order: `file_source`, `older` and `settings_may_reset`,
`same_version`, `catch_route`.

### Errors

New code **`-32010` firmware update refused** (beside `host/docs/IPC.md` §4's), with `data`:
`{"kind": "busy" | "locked" | "unavailable" | "not_cancellable" | "bad_state" | "no_job" | "refused",
"refusals"?: [Reason]}`. Only `refused` carries `refusals`: every refusal `fw.start` found before the job existed
(README I1 to I12, K1 to K4, `confirm_mismatch`, `older`), as `Reason` objects; its `message` is the first refusal's
`text`. The other kinds' messages (worded 2026-11-15: no contractions, and each reads as the `<reason>` of the
flow's failed toasts, "Could not cancel the update: <reason>", "Could not try again: <reason>", once its first letter
is lowered and its full stop dropped; confirmed by the design, which chose the words of `not_cancellable` and
`no_job`, 0a55812):

| `data.kind` | `message` |
|---|---|
| `busy` | An update is already running. |
| `locked` | The computer is locked. |
| `unavailable` | This copy of the service cannot update firmware. |
| `not_cancellable` | It can no longer be cancelled. |
| `bad_state` | The update is not waiting for an answer. |
| `no_job` | There is no such update. |

`-32602` for malformed params (`data.key` names the field: `source`, `path`, `confirm`, `sha256`, `device_id`,
`job_id`, `route`, `hold_s`). Nothing else. Examples: `fixtures/ipc_fw_error_*.json`.

### Reason kinds

`where`: `start` — a refusal of `fw.check`, and of `fw.start` in `-32010` `refused`; `result` — a job's
`result.reason` (and `result.refusals` when the outcome is `refused`); `retry` — `FwJob.retry_reason`. `outcome` is
the job outcome a `result` kind belongs to. `{name}` placeholders are filled in (`fixtures/reason_kinds.json` lists
them per kind).

**Final wording** (*decided by the design*, 2026-11-15: `design/screens/desktop/firmware-update.md` "Reason kinds:
final wording", design fe1e80f on the branch `design-system`, whose looks await the owner's approval; the strings are
settled): no contractions; ’ (U+2019) for every apostrophe; “ ” around a button's name; no dash used as
punctuation. They replace the author's proposals in `features/fw/texts.rs`. `next` is empty for `updated` and
`rehearsed`. `Reason.detail` is not interface copy: it stays ASCII (the app's "Copy details" is an ASCII report,
`design/screens/desktop/states.md`), and the app writes `text` and `next` into that report in ASCII as well (’ as
', “ ” as ", … as ...).

| kind | where | outcome | text | next |
|---|---|---|---|---|
| `no_bundled_image` | start | — | This copy of the app carries no firmware. | Install from a file, or use an app that carries firmware. |
| `no_recovery` | start | — | There is no interrupted update to finish. | Nothing to do. |
| `no_previous` | start | — | No previous firmware is kept for this keyboard. | Nothing to put back. |
| `image_unreadable` | start | — | The firmware file cannot be read. | Check the file and choose it again. |
| `image_too_large` | start, result | `refused` | This firmware is larger than the keyboard’s space for it ({max_mb} MB). | Use an m80fw image built for this keyboard. |
| `image_invalid` | start | — | This is not a valid firmware image. | Use an m80fw image built with firmware/build.sh hw. |
| `image_chip` | start | — | This firmware is for another chip. | Use an m80fw image built for this keyboard. |
| `image_flash_header` | start | — | This firmware is set up for another flash chip. | Use an m80fw image built with firmware/build.sh hw. |
| `image_project` | start | — | This firmware is not m80fw. | Only m80fw can be installed from the app. The original firmware comes back with the guide (docs/FIRST-FLASH.md). |
| `image_version` | start | — | This firmware’s version cannot be read. | Use an m80fw release build. |
| `image_test_build` | start | — | This is a test build that crashes on purpose. | Never install it on the keyboard. Build with firmware/build.sh hw. |
| `image_profile` | start | — | This firmware is not built for the keyboard (hw profile). | Build with firmware/build.sh hw. |
| `manifest_missing` | start | — | The firmware’s manifest ({name}.json) is missing. | Make it with tools/hw/preflight.sh --manifest and keep it next to the image. |
| `manifest_mismatch` | start | — | The manifest does not belong to this image ({fields}). | Make the manifest again with tools/hw/preflight.sh --manifest. |
| `image_proto` | start | — | This firmware speaks app protocol {image_proto}; this app speaks {proto}. | Use firmware that matches this app. |
| `image_revision` | start, result | `refused` | This firmware does not support the keyboard’s chip (revision {revision}). | Use an m80fw image built for this keyboard. |
| `same_build` | start | — | The keyboard already runs this build. | Nothing to do. |
| `older` | start | — | This firmware ({version}) is older than the installed one ({installed}). | Confirm the older version to install it. |
| `bundled_older` | start | — | This app’s firmware ({version}) is older than the installed one ({installed}). | Nothing to do. The keyboard runs newer firmware. |
| `confirm_mismatch` | start | — | The firmware or the keyboard changed since you confirmed. | Review the update again. |
| `stock_firmware` | start | — | This keyboard runs its original firmware. | Installing m80fw the first time is done with the step-by-step guide (docs/FIRST-FLASH.md). |
| `two_keyboards` | start | — | Two keyboards are connected. | Unplug the other keyboard, then update. |
| `two_consoles` | start, result | `refused` | Another Espressif device is connected. | Unplug it, then update. |
| `no_keyboard` | start | — | No keyboard is connected. | Connect the keyboard. |
| `unknown_keyboard` | start | — | The app cannot tell which keyboard this is. | Connect it while m80fw runs on it, or use the tools in tools/hw. |
| `console_other` | result | `refused` | The flashing port belongs to another device. | Unplug other Espressif devices, then try again. |
| `device_chip` | result | `refused` | This is not the keyboard’s chip. | Nothing was written. Unplug other Espressif devices, then try again. |
| `device_mac` | result | `refused` | This is not the keyboard you confirmed. | Nothing was written. Connect only that keyboard and review the update again. |
| `device_revision` | result | `refused` | The keyboard’s chip revision cannot be used ({revision}). | Nothing was written. Use the tools in tools/hw. |
| `device_flash_size` | result | `refused` | The keyboard’s flash is not 8 MB. | Nothing was written. Use the tools in tools/hw. |
| `device_security` | result | `refused` | Secure boot or flash encryption is on. | Nothing was written. The app cannot update this keyboard. |
| `boot_region` | result | `refused` | The keyboard’s bootloader or partition table is not the one the app knows. | Nothing was written. Use the tools in tools/hw with your backup. |
| `partition_table` | result | `refused` | The keyboard’s firmware space is not where the app expects it. | Nothing was written. Use the tools in tools/hw with your backup. |
| `installed_stock` | result | `refused` | The keyboard has its original firmware installed. | Nothing was written. Installing m80fw the first time is done with the guide (docs/FIRST-FLASH.md). |
| `installed_unknown` | result | `refused` | The keyboard’s installed firmware cannot be read. | Nothing was written. If an update was interrupted, use “Write it again”. Otherwise use the tools in tools/hw. |
| `catch_lost_race` | retry | — | The keyboard started too quickly. | Nothing was changed. Try again. A cable straight into the computer, without a hub or dock, helps. |
| `catch_never_appeared` | retry | — | The keyboard did not appear. | Check that the cable is plugged into the keyboard and straight into the computer. |
| `catch_sync_failed` | retry | — | The keyboard did not answer. | Nothing was written. Try again, and unplug and plug in when this asks. |
| `catch_still_plugged` | retry | — | The keyboard is still plugged in. | Unplug the cable when this asks, then plug it back in. |
| `cancelled` | result | `not_flashed` | You cancelled the update. | Nothing was written. |
| `cancelled_in_flash_mode` | result | `not_flashed` | You cancelled the update. | Nothing was written. To leave flash mode, unplug the keyboard and plug it in again. |
| `timed_out` | result | `not_flashed` | The update waited 10 minutes for you to try again. | Nothing was written. Unplug the keyboard and plug it in; then try again. |
| `port_busy` | result | `not_flashed` | Another program is using the keyboard’s flashing port. | Nothing was written. Close flashing tools (esptool, tools/hw), then try again. |
| `sync_failed` | result | `not_flashed` | The keyboard did not answer in download mode. | Nothing was written. Unplug the keyboard and plug it in, then try again. |
| `watchdog` | result | `not_flashed` | The keyboard restarted before the update could start. | Nothing was written. Try again. If it happens again, copy the details and report it. |
| `lost` | result | `not_flashed` | The connection to the keyboard was lost before anything was written. | Nothing was written. Unplug the keyboard and plug it in, then try again. |
| `ended_before_write` | result | `not_flashed` | The update stopped before anything was written (the service ended). | Nothing was written. Unplug the keyboard and plug it in. |
| `write_lost` | result | `write_interrupted` | The connection was lost while writing. | Write it again. The keyboard cannot start until then, and writing it again always works. |
| `verify_failed` | result | `write_interrupted` | What was written does not match the firmware. | Write it again, with another cable or port if you can. |
| `ended_while_writing` | result | `write_interrupted` | The service stopped while writing. | Write it again. The keyboard cannot start until then. |
| `not_started` | result | `stopped` | The keyboard did not start the new firmware. | Unplug it and plug it in. If it still does not start, write the firmware again or put back the previous one. |
| `other_build` | result | `stopped` | The keyboard runs build {build}, not {expected}. | Copy the details and report it. |
| `unconfirmed` | result | `stopped` | The new firmware restarted by itself. | You can put back m80fw {previous}. |
| `unconfirmed_no_previous` | result | `stopped` | The new firmware restarted by itself. | Unplug it and plug it in. If it keeps restarting, write the firmware again. |
| `not_confirmed_after_restart` | result | `stopped` | The firmware was written, but the update did not see it start. | Connect the keyboard and the app checks it then. |
| `updated` | result | `updated` | Updated to m80fw {version}. | (empty) |
| `rehearsed` | result | `rehearsed` | The update route works; nothing was written. | (empty) |

### Rust types (`host/crates/m80-ipc/src/api/fw.rs`, pre-commit FU-P3 holds all of them)

```rust
pub mod method {
    pub const FW_STATUS: &str = "fw.status";
    pub const FW_CHECK: &str = "fw.check";
    pub const FW_START: &str = "fw.start";
    pub const FW_CANCEL: &str = "fw.cancel";
    pub const FW_RETRY: &str = "fw.retry";
    pub const FW_DISMISS: &str = "fw.dismiss";
}
pub mod notify { pub const FW: &str = "fw"; }
pub const TOPICS: &[&str] = &["fw"];
/// JSON-RPC error code of every fw refusal (`data.kind`).
pub const FW_REFUSED: i64 = -32010;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source { Bundled, File { path: String }, Recovery, Previous }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirm { pub sha256: String, pub device_id: String, #[serde(default)] pub allow_older: bool }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteChoice { #[default] Auto, Catch }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartParams {
    pub source: Source,
    pub confirm: Confirm,
    #[serde(default)] pub dry_run: bool,
    #[serde(default)] pub route: RouteChoice,
    #[serde(default)] pub hold_s: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)] pub struct JobParams { pub job_id: u64 }
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)] pub struct StartResult { pub job_id: u64 }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route { Command, Console, Catch }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage { Preparing, Entering, Catch, Connecting, Checking, Writing, Verifying, Restarting, Confirming, Finished }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitingFor { Unplug, PlugIn, Retry, Replug }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome { Updated, Rehearsed, Stopped, Refused, WriteInterrupted, NotFlashed }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Written { No, Partly, Yes }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Offer { Update, UpToDate, SameVersion, Older, None }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict { Update, SameVersion, Older, Reinstall, Refused }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind { Bundled, File, Recovery, Previous }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason { pub kind: String, pub text: String, pub next: String, pub detail: Option<String> }
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageInfo {
    pub source: SourceKind, pub project: String, pub version: String, pub build: String, pub sha256: String,
    pub size: u64, pub idf: Option<String>, pub built: Option<String>, pub path: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keyboard {
    pub device_id: String, pub linked: bool, pub fw: Option<String>, pub fw_ver: Option<String>,
    pub build: Option<String>, pub console: bool, pub recorded: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed { pub fw_ver: Option<String>, pub build: Option<String> }
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress { pub done: u64, pub total: u64 }
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobResult {
    pub outcome: Outcome, pub code: u8, pub written: Written, pub reason: Reason,
    #[serde(default)] pub refusals: Vec<Reason>, pub ended_ms: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FwJob {
    pub job_id: u64, pub dry_run: bool, pub source: SourceKind, pub target: ImageInfo, pub device_id: String,
    pub from: Option<Installed>, pub route: Option<Route>, pub stage: Stage, pub since_ms: u64, pub started_ms: u64,
    pub progress: Option<Progress>, pub waiting_for: Option<WaitingFor>, pub attempt: u32, pub cancellable: bool,
    pub retry_reason: Option<Reason>, pub result: Option<JobResult>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recovery { pub device_id: String, pub job_id: u64, pub since_ms: u64, pub stage: Stage, pub image: ImageInfo }
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FwStatus {
    pub v: u32, pub job: Option<FwJob>, pub recovery: Option<Recovery>, pub bundled: Option<ImageInfo>,
    pub previous: Option<ImageInfo>, pub keyboard: Option<Keyboard>, pub offer: Offer,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FwCheck {
    pub source: Source, pub image: Option<ImageInfo>, pub keyboard: Option<Keyboard>, pub verdict: Verdict,
    pub route: Option<Route>, pub refusals: Vec<Reason>, pub notes: Vec<String>,
}
```

### Compatibility

| | an older service with this app | this service with an older app or m80ctl |
|---|---|---|
| `fw.*` unknown (`-32601`) | the firmware panel keeps "Updates from the app are not available yet." | — |
| topic `fw` unknown (`-32602` on subscribe) | ignored, as for feature topics | — |
| `-32010` | — | an older client shows the message |
| `devices.reboot` | unchanged | unchanged (it still puts the keyboard in flash mode without a job) |
| a keyboard on m80fw 0.1.0 | — | route `catch` (its flash mode does not work) |
| `WaitCause::Held` | — | an older reader of `WaitCause` (`#[non_exhaustive]`) treats it as another cause |

## 2. `m80ctl fw`

In `host/crates/m80ctl/src/cmd/fw.rs`. No command writes the keyboard (README A11).

| command | does | exit |
|---|---|---|
| `m80ctl fw status [--json] [--watch]` | prints `FwStatus` (text: the keyboard, the offer, the job's stage or result, a recovery); `--watch` subscribes `fw` and prints each change | 0; 1 when the service cannot be reached |
| `m80ctl fw check [--file PATH] [--json]` | `fw.check` for the bundled image or `PATH`: the image, the keyboard, the verdict, the route, every refusal | 0 when it would be accepted, 2 when refused, 1 otherwise |
| `m80ctl fw rehearse [--file PATH] [--route auto\|catch] [--hold-s N] [--json]` | `fw.check`, then `fw.start` with `dry_run` and the check's `sha256` and `device_id`; follows the job, printing each stage and the person's prompts ("Unplug the keyboard now", "Plug it in now", "Try again? [Y/n]" → `fw.retry` / `fw.cancel`); Ctrl-C sends `fw.cancel` | the job's `result.code` (0 `rehearsed`, 2, 4, 1); 1 when it could not start |

## 3. App commands (Tauri bridge, `host/ui/src-tauri/src/fw/`)

Thin: each command is one service call; the bridge holds the last `FwStatus` (it subscribes `fw` while the service is
`running`, lifecycle "Confirmed") and decides nothing else, except lifecycle's actions rule (README FU-C1).

| command | args | result |
|---|---|---|
| `fw_status` | — | `FwStatus` |
| `fw_check` | `{"source": Source}` | `FwCheck` |
| `fw_start` | `{"source": Source, "confirm": Confirm}` | `{"job_id"}` (the app never sends `dry_run`, README Q9) |
| `fw_cancel` | `{"job_id"}` | `FwStatus` |
| `fw_retry` | `{"job_id"}` | `FwStatus` |
| `fw_dismiss` | `{"job_id"}` | `FwStatus` |

* The file source: the webview chooses the file with the dialog plugin it already has (`dialog:allow-open`,
  `capabilities/default.json`) and passes the path in `Source`.
* Errors: the built `UiError` kinds (`host/ui/src-tauri/src/bridge.rs`): `{"kind": "service_down", "message"}` while
  the service is not `running`; `{"kind": "rpc", "code": -32010, "message", "data"}` carrying `-32010`'s `data` (and
  `-32602` the same way); `internal` for anything else. The generic `rpc` command answers `{"kind": "internal",
  "message": "fw.* is only reachable through the fw_* commands"}` for any method starting `fw.`, without calling the
  service. `fixtures/app_fw_*.json`.
* The `fw_*` commands are granted to the main window only.
* **Event `m80:fw`**: payload `FwStatus`, after every `fw` notification (several within 100 ms: the last), and once
  when the service becomes `running` (from `fw.status`).
* While `FwStatus.job` exists without a `result`, lifecycle's `ServiceLifecycle.actions` lacks `restart` and `stop`
  (and the update restart), and `restart_service` / `stop_service` change nothing (lifecycle `ipc.md` §3's rule).

### TypeScript (`host/ui/src/fw/types.ts`, the stub of pre-commit FU-U1 holds them)

`FwStatus`, `FwJob`, `FwCheck`, `FwSource`, `FwConfirm`, `FwReason`, `FwResult`, `FwImageInfo`, `FwKeyboard`,
`FwStage`, `FwWaitingFor`, `FwOutcome`, `FwOffer`, `FwVerdict`, `FwRoute` as above, and:

```ts
export interface FwClient {
  status(): Promise<FwStatus>;
  check(source: FwSource): Promise<FwCheck>;
  start(source: FwSource, confirm: FwConfirm): Promise<{ job_id: number }>;
  cancel(jobId: number): Promise<FwStatus>;
  retry(jobId: number): Promise<FwStatus>;
  dismiss(jobId: number): Promise<FwStatus>;
  /** Every `m80:fw` event; returns the unsubscribe function. */
  subscribe(handler: (s: FwStatus) => void): () => void;
}
```

`MockFwClient` (in `mockFw.ts`) has test controls: `set(status)`, `calls`, `fail(method, error)`, and `play(name)`
replaying a `fixtures/fw_notification_sequence_*.json`.

## 4. Files

All under the service's data directory (`m80_ipc::paths::data_dir()`, macOS `~/Library/Application
Support/dev.m80.m80d/`), in `fw/`, written atomically (temporary file, `fsync`, rename, `fsync` of the directory). The
`fw` feature reads nothing else but the bundled directory and the file the person chose with its manifest. Tests use
`FwEnv` with temporary directories (README FU-S3).

### The image manifest (`<image>.json`)

Written by `tools/hw/preflight.sh --manifest` beside the image (`firmware/build-hw/m80fw.bin.json`) only on `PREFLIGHT:
OK TO FLASH`, and by `host/ui/scripts/bundle.mjs --firmware` (through the same command) for the bundled image.

```json
{"v": 1,
 "project": "m80fw",
 "version": "0.3.0",
 "build": "1a2b3c4d5e6f7a8b-hw",
 "sha256": "<64 lowercase hex>",
 "size": 1123456,
 "chip_id": 18,
 "rev_min": 0, "rev_max": 199,
 "flash": {"size_mb": 8, "mode": "dio", "freq_mhz": 40},
 "proto": 1,
 "idf": "v5.5.1",
 "built": "Nov 14 2026 09:32:00",
 "made_by": "tools/hw/preflight.sh"}
```

| key | meaning |
|---|---|
| `version`, `build` | the descriptor's version; the build string the firmware will report (HELLO / INFO `build`): 16 hex digits of the ELF SHA-256 and the profile preflight established from the build directory |
| `sha256`, `size` | of the image file |
| `chip_id`, `rev_min`, `rev_max`, `flash` | the image header's values (`rev_*` as `min_rev_full` / `max_rev_full`, e.g. 103 = v1.3) |
| `proto` | the protocol major the firmware's HELLO speaks (from the firmware source; when preflight cannot find it, it writes no manifest) |
| `idf`, `built` | the descriptor's IDF version and build date and time (display only) |
| `made_by` | free text (display only) |

Required: `v`, `project`, `version`, `build`, `sha256`, `size`, `chip_id`, `rev_min`, `rev_max`, `flash` (with
`size_mb`, `mode`, `freq_mhz`), `proto`. Unknown keys are ignored. README I7: a missing required key or a value that
differs is `manifest_mismatch` (one refusal naming every such key, in this order); `chip_id`, `rev_*` and `flash`
are compared with the image header's values (I3 and I4 check those against the constants); `sha256` is compared
exactly (lower case); a manifest that is not a JSON object is `manifest_mismatch` naming `json`.

**The previous image's manifest** (README A4) is made by the service, not by preflight: from the image read back
(header and descriptor) with `build` = the build the keyboard reported for itself (INFO `build` while linked, else
the keyboard record's) when its 16 hex digits equal the descriptor's, `proto` = the protocol the keyboard's HELLO
spoke, `made_by` `"m80d: read back from the keyboard"` (`fixtures/manifest_previous_020.json`). Without such a
build the read-back image is not kept.

### The journal (`fw/journal.json`)

One file, the latest job. A new job replaces a resolved journal at once (at `preparing`); while the journal is
unresolved (README "When the app or the service dies"), a new job keeps its stages in memory until it reaches
`writing` and replaces the file then, so a job that ends before writing (cancelled, refused, not flashed) leaves the
pending recovery as it was.

```json
{"v": 1, "job_id": 7, "dry_run": false,
 "device_id": "<12 hex>",
 "from": {"fw_ver": "0.2.0", "build": "e82efec393f8f089-hw"},
 "source": "bundled",
 "target": {"sha256": "<64 hex>", "version": "0.3.0", "build": "1a2b3c4d5e6f7a8b-hw", "size": 1123456},
 "previous": {"sha256": "<64 hex>", "version": "0.2.0", "build": "e82efec393f8f089-hw"},
 "route": "command",
 "stage": "writing",
 "stages": [{"stage": "preparing", "at_ms": 0}, {"stage": "entering", "at_ms": 0}],
 "result": null,
 "resolved": false}
```

`stage` takes the journal stages of README "The job" (`preparing`, `entering`, `catch`, `connecting`, `checked`,
`writing`, `verifying`, `written`), `stages` the ones passed with their times (a command route that fell back to the
catch has both `entering` and `catch`); `previous` is set from `checked` on when an image was kept; `result` is
`{"outcome", "code", "kind", "at_ms"}`; `resolved` true once nothing is pending (README "When the app or the service
dies"; `fixtures/journal_*.json`, `startup_cases.json`). An unreadable journal is kept as `journal.bad-<ms>.json` and
counts as "none" (logged at warn; no recovery is guessed).

### The keyboard record (`fw/keyboards/<device_id>.json`)

```json
{"v": 1, "device_id": "<12 hex>",
 "first_seen_ms": 0, "last_linked_ms": 0,
 "fw_ver": "0.2.0", "build": "e82efec393f8f089-hw",
 "chip": {"revision": 103, "flash_size": 8388608, "security_flags": 0,
          "boot_region_sha256": "<64 hex>", "recorded_ms": 0} | null,
 "previous_sha256": "<64 hex>" | null,
 "target_sha256": "<64 hex>" | null}
```

Updated at every link with an m80fw keyboard (`fw_ver`, `build`, `last_linked_ms`) and after every session with its
ROM downloader (`chip`, `previous_sha256`, `target_sha256`).

### The image store (`fw/images/<sha256>.bin` and `.json`)

The accepted image and a copy of its manifest, by SHA-256. Kept: each keyboard record's `previous_sha256` and
`target_sha256`, and the journal's target while it is not resolved; anything else is removed when a job finishes. A
stored image is checked again (I1–I8) before each use.
