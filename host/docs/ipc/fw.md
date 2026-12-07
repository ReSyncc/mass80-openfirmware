# IPC: `fw.*`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types:
`m80_ipc::api::fw` (`host/crates/m80-ipc/src/api/fw.rs`); served by `host/crates/m80d/src/features/fw/`. Contract:
`docs/contracts/fw-update/ipc.md` §1 (normative) and `docs/contracts/fw-update/README.md` (the job, the routes, the
journal, the problems), examples `docs/contracts/fw-update/fixtures/ipc_fw_*.json` and the three
`fw_notification_sequence_*.json`.

Firmware update from the desktop app: the service writes a newer m80fw into the keyboard's one app slot (`factory`,
0x10000) through the keyboard's ROM downloader, with the guard crate `m80-flash` as the only code that talks to it.
**Only `fw.start` with a confirmation starts a job** — never the service by itself, not at link, not at start-up, not
for a pending recovery (it is offered). `fw.start` is refused while the computer is locked. Plugins have no way to
these methods; `m80ctl` has no command that writes (the rehearsal sends `dry_run` always).

| method | params | result |
|---|---|---|
| `fw.status` | — | `FwStatus` |
| `fw.check` | `{"source": Source}` | `FwCheck` (reads the image and its manifest, lists the USB bus; never opens a keyboard port) |
| `fw.start` | `{"source": Source, "confirm": {"sha256", "device_id", "allow_older"?}, "dry_run"?, "route"?: "auto" \| "catch", "hold_s"?: 0–120}` | `{"job_id"}` once the job exists; follow the topic |
| `fw.cancel` | `{"job_id"}` | `FwStatus` once the cancel took effect (`preparing` to `checking`) |
| `fw.retry` | `{"job_id"}` | `FwStatus` once the catch runs again (`waiting_for` was `retry`) |
| `fw.dismiss` | `{"job_id"}` | `FwStatus` without that finished job (a pending recovery stays; a second dismiss changes nothing) |

| topic | notification method | params |
|---|---|---|
| `fw` | `fw` | `FwStatus`: at once on subscribe; then a notification for every change of the job (a stage, `waiting_for`, `attempt`, `retry_reason`, a result, `recovery`, `previous`), each sent as it happens; the other changes (the keyboard as the link and the USB bus show it, the offer, `bundled`) and progress within 100 ms, coalesced (progress at most every 100 ms; `progress.done` never goes back within a stage) |

**Reading of "changes within 100 ms are sent as one"** (ipc.md, topic `fw`): applied to everything but the job's own
changes. The contract's notification sequences show each stage of a job as its own notification, even where the
service passes them within milliseconds (`preparing` → `entering`, `connecting` → `checking`), so a job change is
never folded into the next one; a keyboard or link change within 100 ms before a job change goes out with it.

## Types

`Source`, `Confirm`, `FwStatus`, `FwJob`, `FwCheck`, `Keyboard`, `ImageInfo`, `Recovery`, `Reason`, `JobResult`:
`docs/contracts/fw-update/ipc.md` §1, exactly. `Reason.text` and `next` are the design's final wording
(`features/fw/texts.rs`, one table); `Reason.detail` is ASCII, at most 512 bytes, informative.

## Errors

`-32010` with `data.kind`: `busy`, `locked`, `unavailable` (a service without its real environment: started by tests,
or with no data directory), `not_cancellable`, `bad_state`, `no_job`, and `refused` with `data.refusals` (every
refusal `fw.start` found before the job existed, in ipc.md's order; the message is the first one's text). `-32602`
names the param (`data.key`: `source`, `path`, `confirm`, `sha256`, `device_id`, `job_id`, `route`, `hold_s`); a
`file` path must be absolute, `sha256` 64 lower-case hex, `device_id` 12 lower-case hex, and `route` / `hold_s` come
only with `dry_run`.

## Behaviour

* **The job** runs as one task; every operation on the ROM downloader runs on the blocking pool through
  `m80_flash::Session` (watchdogs off first, K6–K13 and I9/I10, the previous image read back, the write of the app
  slot only, MD5 + read-back + boot region, one rewrite on a mismatch, the hard reset). The waits (the console's 6 s,
  the catch's polls, the link after the reset, the 45 s confirmation) run on the service's timers. Stage budgets
  (connecting 15 s, checking 60 s, writing 180 s, verifying 180 s): past one, the stage's next command fails.
* **Routes**: `command` (m80fw ≥ 0.1.1 linked: REBOOT `bootloader` through the held link, the session's end, one
  console settled 6 s within 30 s, else the catch), `console` (a console already on the bus), `catch` (unplug, plug in;
  the guard's catch state machine driven on the service's timers, the listing and the open in one blocking call).
* **The link** is held (`m80_link::supervisor::LinkHandle::hold`) from before the REBOOT (or the "Unplug") until the
  console is closed after the hard reset; `status.link.last_error` reads "held for a firmware update" meanwhile.
* **Files** (`<data dir>/fw/`, atomic writes): `journal.json` (written at every journal stage; `writing` before the
  first byte; a new job replaces an unresolved journal only once it reaches `writing`), `keyboards/<id>.json` (at every
  link with an m80fw keyboard, and after a session with its ROM), `images/<sha256>.bin` / `.json` (each keyboard's last
  target and previous image, and a pending journal's target; nothing else stays once a job finishes).
* **Start-up**: the journal decides what is shown (README's start-up table): a write that did not verify sets
  `fw.recovery` and offers the `recovery` source; a `stopped` result sets `fw.unconfirmed` for `unconfirmed`,
  `unconfirmed_no_previous`, `not_started`; a journal at `written` waits for the keyboard's next link
  (`not_confirmed_after_restart`, then `updated` once `boot_count` 0 is seen with the target's build). An unreadable
  journal is kept as `journal.bad-<ms>.json`.
* **The USB bus** is listed by a job, by `fw.check` / `fw.start`, and every 2 s while no job runs, the link is down and
  this computer knows a keyboard (a record) or a journal is pending. A service that never saw a keyboard lists nothing.
* **Problems** (lifecycle's registry, area `fw`): `fw.recovery` (error) while a write to the keyboard did not verify,
  cleared by a verified write or when that keyboard links running m80fw; `fw.unconfirmed` (warning) after the three
  `stopped` kinds, cleared when the keyboard links and INFO shows `boot_count` 0, or a later job reaches `writing`.

## `m80ctl fw`

`m80ctl fw status [--watch]`, `m80ctl fw check [--file PATH]` (exit 0 accepted, 2 refused, 1 otherwise), `m80ctl fw
rehearse [--file PATH] [--route auto|catch] [--hold-s N]`: `fw.check`, then `fw.start` with `dry_run`, the job's stages
and prompts as they come ("Unplug the keyboard now", "Plug it in now", "Try again? [Y/n]"; Ctrl-C sends `fw.cancel`),
the result, then up to 90 s for the keyboard to link again; exit with the result's code (0 `rehearsed`, 2 refused, 4
not flashed; 1 when it could not start).
