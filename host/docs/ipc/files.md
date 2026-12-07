# IPC: `files.*` and the `transfers` topic

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). The behaviour rules are
the contract [`docs/contracts/files/ipc.md`](../../../docs/contracts/files/ipc.md) (example payloads in its
`fixtures/`); this page summarises them and says where they are implemented. Types: `m80_ipc::api::files`
(`host/crates/m80-ipc/src/api/files.rs`); served by `host/crates/m80d/src/features/files/`; device side: channel 2
(`docs/protocol/chan-2-files.md`).

| method | params | result |
|---|---|---|
| `files.list` | `{path, limit?}` (limit 1..=100000, default 1000) | `{entries: [{name, size, dir, mtime?}], truncated}` |
| `files.stat` | `{path}` | `{size, dir, mtime?}` (`mtime`: Unix seconds from the device's FAT local time in the TZ of its last TIME_SET; absent when the device reports 0) |
| `files.mkdir` | `{path}` | `{}` (creates parents; fine if it exists) |
| `files.delete` | `{path, recursive?}` (not `/`) | `{}` |
| `files.rename` | `{from, to}` (neither `/`) | `{}` (moves a file or directory, also across directories; never replaces) |
| `files.push` | `{local, remote}` | `{xfer_id}` once queued |
| `files.pull` | `{remote, local}` | `{xfer_id}` once queued |
| `files.cancel` | `{xfer_id}` | `{}` (no-op if already finished) |
| `files.transfers` | — | `{transfers: [Transfer]}` (queued, running, the last 32 finished; by `xfer_id`) |
| `files.clear_finished` | — | `{}` (forgets finished transfers) |

| topic | notification method | params | when |
|---|---|---|---|
| `transfers` | `transfers` | `Transfer` | `queued` → `running` (bytes 0) → progress (≤ every 100 ms, when `total` becomes known, at `bytes == total`, when `bytes` goes back after a restart) → one terminal `done` / `failed` / `cancelled` |

`Transfer`: `xfer_id` (uint, unique per service run), `dir` (`"push"` \| `"pull"`), `local`, `remote`, `bytes`
(push: acknowledged by the device; pull: written locally), `total` (push: local size; pull: remote size, 0 until
started), `state` (`queued` \| `running` \| `done` \| `failed` \| `cancelled`), `error` (only when `failed`:
`{code, message, data?}` — `code` is the device ERR code when the device rejected the transfer, e.g. 7 for a hash
mismatch or 4 for a missing file / no SD card, with `data: {device_code, device_error, device_msg}`; otherwise the
JSON-RPC code, e.g. `-32004` local I/O, `-32006` link lost, `-32000` not linked).

Paths: device paths follow the device's rules (`m80_proto::chan::files::validate_path`, the table
`docs/contracts/files/fixtures/paths.json`: absolute, ≤ 255 bytes, no empty/`.`/`..` components, no control
characters or `\ * : < > | " ?`, no trailing `.`/space, not `/m80tmp`); `local` paths must be
absolute (the service's working directory is unrelated to the caller's). A pull writes
`.<name>.m80part-<xfer_id>` next to `local` and renames it over `local` when complete; `local` must not be a
directory and its directory must exist.

Errors: `-32602` (bad params; `data.key` names the field: `path`, `limit`, `local`, `remote`, `xfer_id`, `from`,
`to`), `-32000` not linked, `-32001` device error (`data.device_code`; no SD card is 4 everywhere), `-32002` timeout,
`-32003` device lacks `files`, `-32004` local file unreadable / destination directory missing.

`files.rename` (`docs/contracts/gaps1/README.md` "Row 24"; fixtures `docs/contracts/gaps1/fixtures/ipc_files_rename*.json`):
both paths are checked with `validate_path` (`-32602`, `data.key` `from` / `to`) and `/` is refused for either
(`-32602`) before anything is sent; then channel 2 RENAME (`docs/protocol/chan-2-files.md` "RENAME": the device's
checks in order, names compared case-insensitively, a change of case only renames, the timestamp kept). `-32003` also
for a firmware before RENAME (ERR 1); `-32001` for the device's refusals (`device_code` 4 `not found` / `parent
directory does not exist`, 2 `to: already exists`, `to: inside from`, `to: parent is not a directory`). Not queued:
no `transfers` notification.

Activity and problems: a transfer that ends `done` or `failed` adds an entry of kind `transfer` to the activity history
(`host/docs/ipc/activity.md`; title `Sent <name> to the keyboard` / `Received <name> from the keyboard` / `Upload of
<name> failed` / `Download of <name> failed`, detail `<size> to <folder>` / `<size> from <folder>` or the error's
message, `data` `{xfer_id, dir, remote, bytes, state, error_code?}`; never the local path; none for `cancelled`).
While linked, the device's INFO sets the problems (`status.problems`) `files.no_card` (`sd_total` 0) and
`files.card_full` (`sd_free` below max(16 MiB, 1 % of `sd_total`), cleared from max(32 MiB, 2 %) on); both clear when
the session ends (`docs/contracts/lifecycle/README.md` "Problem ids").

## Implementation

| module | |
|---|---|
| `features/files/mod.rs` | the `Feature`: method dispatch, parameter checks (`FilesError` = `ServiceError` + `data.key`), list paging, stat/mkdir/delete |
| `features/files/queue.rs` | the transfer queue: one worker, FIFO by `xfer_id`, notifications (sent under the state lock, so in order), cancel, retention (`KEEP_FINISHED` 32), waiting for the link (`LINK_WAIT` 30 s, `MAX_LINK_LOSSES` 5, `MAX_RESTARTS` 3), `transfer_error` (the `error.code` rule) |
| `features/files/upload.rs` | WRITE_BEGIN (ERR 3 busy retried 30 s) / WRITE_CHUNK / WRITE_END in resumable steps: streaming SHA-256 (64 KiB reads), chunks read from disk one at a time, the device's `next` from RSP or from the ERR 2 payload (else the last acknowledged one), timed-out chunks re-sent at the last acknowledged offset, `probe` (empty WRITE_CHUNK) after a reconnect to the same boot, `abort` (early WRITE_END so the device discards the staged data) |
| `features/files/download.rs` | STAT + READ into the temporary file; resume at the same offset after a reconnect when size and mtime are unchanged, else start over; `commit` = fsync + rename |
| `features/files/transfer.rs` | one-shot `push` on one session for `plugins.install` (not queued, no resume) |
| `features/files/report.rs` | the `transfer` activity entries and the card problems (`files.no_card`, `files.card_full`; the latest INFO checked every 2 s while linked, `CARD_CHECK_EVERY`) |

`m80ctl files ls|stat|mkdir|rm [-r]|mv|push|pull|transfers|cancel|clear-finished` (`m80ctl push` is an alias of
`files push`): push/pull follow the transfer with a progress bar on stderr (when a terminal), print the final
transfer (`--json`: the `Transfer` object) and exit non-zero unless it is `done`; `--no-wait` prints the `xfer_id`
and returns; Ctrl-C cancels the transfer. `files pull REMOTE DIR` downloads into `DIR/<name>`.

Not exposed: `plugins.install` uploads do not go through the queue (no `transfers` notifications); a firmware that
allows one upload at a time answers a queued push's WRITE_BEGIN with ERR 3 while a plugin installs (retried for
30 s).
