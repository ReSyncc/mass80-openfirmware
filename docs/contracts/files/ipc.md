# IPC: `files.*` and the `transfers` topic (service ↔ UI/CLI)

JSON-RPC 2.0 over the m80d socket; framing, conventions and the error table: `host/docs/IPC.md`. Device side:
channel 2 (`docs/protocol/chan-2-files.md`, incl. the v1 clarifications). Rust types:
`m80_ipc::api::files`; example payloads: [`fixtures/`](fixtures/) (`ipc_*.json`, loaded by every lane's tests).

| method | params | result |
|---|---|---|
| `files.list` | `{"path", "limit"?: uint}` | `{"entries": [{"name", "size", "dir", "mtime"?}], "truncated": bool}` |
| `files.stat` | `{"path"}` | `{"size", "dir", "mtime"?}` |
| `files.mkdir` | `{"path"}` | `{}` |
| `files.delete` | `{"path", "recursive"?: bool}` | `{}` |
| `files.rename` | `{"from", "to"}` | `{}` |
| `files.push` | `{"local", "remote"}` | `{"xfer_id"}` — returned as soon as the transfer is queued |
| `files.pull` | `{"remote", "local"}` | `{"xfer_id"}` — returned as soon as the transfer is queued |
| `files.cancel` | `{"xfer_id"}` | `{}` |
| `files.transfers` | — | `{"transfers": [Transfer]}` |
| `files.clear_finished` | — | `{}` |

Notification topic **`transfers`** (via `subscribe`); the notification method is also **`transfers`** and its params
are one `Transfer`.

## Paths

* `path` / `remote` — device path, checked with the device's own rules before anything is sent
  (`docs/protocol/chan-2-files.md` "Paths"; case table `fixtures/paths.json`, shared with the firmware): starts
  with `/` (`/` is the SD root), `/`-separated, ≤ 255 bytes of UTF-8; no empty, `.` or `..` components; no control
  characters (U+0000–U+001F, U+007F–U+009F) and none of `\ * : < > | " ?`; no component ending in `.` or a space;
  not the device's staging directory `/m80tmp` (case-insensitive) or anything in it. Violations → `-32602` with
  `data.key` naming the field (the device would answer ERR 2, or ERR 5 for `/m80tmp`).
* `local` — path on the computer running m80d: must be **absolute** (the service's working directory is unrelated to
  the caller's) → else `-32602`, `data.key: "local"`.

## Methods

**`files.list`** — lists a directory. The service follows the device's LIST paging (`after` = last name of the
previous page) until the device reports no more entries or `limit` entries are collected. `limit`: 1..=100000,
default 1000. `truncated` is true when the directory has more entries than were returned. Entries are in device
order (by name), `size` in bytes (0 for directories). `mtime` (Unix seconds, as for `files.stat`) is present when
the device's LIST reports one (m80fw does for every entry with a FAT timestamp; older devices never do). A path that
is not a directory → `-32001` (`device_code` 2).

**`files.stat`** — `size` (bytes, 0 for directories), `dir`, `mtime`: Unix seconds converted by the device from the
FAT timestamp, which is local time (2 s resolution) interpreted in the time zone of the device's last TIME_SET (the
POSIX rule m80d sends after every HELLO; UTC before any). A file the device wrote round-trips exactly; a file another
computer wrote in a different zone is off by the zone difference. `mtime` is **absent** when the file has no
timestamp (the device reports 0). Missing path → `-32001` with `device_code` 4.

**`files.mkdir`** — creates the directory and any missing parents; succeeds if it already exists. A file in the way
→ `-32001` (`device_code` 2).

**`files.delete`** — deletes a file, an empty directory, or with `"recursive": true` a directory tree. Non-empty
directory without `recursive` → `-32001` (device's code, 5 on the simulator). `path` `/` is refused by the service
(`-32602`, `data.key: "path"`).

**`files.rename`** (`docs/contracts/gaps1/README.md` "Row 24") — moves the file or directory `from` to `to` on the
card (any directory, also across directories), keeping its timestamp; never replaces anything (device channel 2
RENAME, `docs/protocol/chan-2-files.md` "RENAME"). The service checks both paths with `validate_path` (`-32602`,
`data.key` `from` / `to`) and refuses `/` for either (`-32602`) before sending. Errors otherwise: `-32000`; `-32003`
no `files` capability, or ERR 1 (a firmware before RENAME); `-32001` the device's error (`data.device_code`: 4 `not
found` / `parent directory does not exist`, 2 `to: already exists` / `to: inside from` / `to: parent is not a
directory`); `-32002`. It does not go through the transfer queue. Example payloads:
`docs/contracts/gaps1/fixtures/ipc_files_rename*.json`.

**`files.push`** — uploads the regular file `local` to `remote` (parent directories are created; an existing remote
file is replaced atomically). Checked before queueing: `local` absolute (`-32602`), exists and readable (`-32004`), is
a regular file (`-32602`); `remote` valid and not `/` (`-32602`); device linked (`-32000`) and advertising `files`
(`-32003`). The device verifies the SHA-256 and renames into place, so a failed or cancelled push never leaves a
partial file.

**`files.pull`** — downloads the device file `remote` to `local`. Checked before queueing: `local` absolute and not an
existing directory (`-32602`), its parent directory exists (`-32004`); `remote` valid and not `/` (`-32602`); linked /
`files` as for push. The data is written to a hidden temporary file next to `local`
(`.<name>.m80part-<xfer_id>`) and renamed over `local` only when complete, so `local` is either the previous file
or the complete new one. A remote directory fails the transfer (`-32602`).

**`files.cancel`** — cancels a queued or running transfer; it ends in state `cancelled`. Pull: the temporary file is
deleted. Push: the device's staged upload is discarded (the service ends the upload early so the device fails its
verification and deletes it; at the latest the device drops it after 60 s idle or on the next HELLO). The response
comes at once; the `cancelled` notification follows once the partial data is gone (cancellation takes effect between
two device requests). A push whose bytes have all been acknowledged is committing (WRITE_END): a cancel then has no
effect and it ends `done`. Cancelling a transfer that has already finished is a no-op (`{}`); an unknown `xfer_id` →
`-32602`, `data.key: "xfer_id"`. Stopping the service cancels the running transfer the same way.

**`files.transfers`** — every queued and running transfer plus the 32 most recently finished ones of this service
run, ordered by `xfer_id`.

**`files.clear_finished`** — forgets every finished (`done`, `failed`, `cancelled`) transfer, so `files.transfers`
returns only queued and running ones afterwards. Sends no notification. `files.cancel` of a forgotten `xfer_id` is
`-32602` like any unknown id.

**No SD card** (missing or unmounted): the device answers every channel 2 request with ERR 4, so every method above
that talks to the device fails with `-32001` / `device_code` 4, and a queued push/pull fails with `error.code` 4.

## `Transfer`

| field | type | |
|---|---|---|
| `xfer_id` | uint | unique per service run, increasing in submission order; the value returned by `files.push`/`files.pull` |
| `dir` | `"push"` \| `"pull"` | |
| `local`, `remote` | string | as given |
| `bytes` | uint | push: bytes acknowledged by the device; pull: bytes written locally |
| `total` | uint | push: local file size; pull: remote size (0 until the transfer has started) |
| `state` | `"queued"` \| `"running"` \| `"done"` \| `"failed"` \| `"cancelled"` | |
| `error` | `{"code": int, "message": string, "data"?: object}` | only when `failed`, see below |

`error.code`: when the device rejected the transfer, the **device ERR code** (channel 2 / `docs/protocol/README.md`:
2 bad payload, 3 busy, 4 not found / no SD card, 5 denied, 6 no space, 7 internal — 7 with message `hash mismatch`
when WRITE_END's SHA-256 check failed), with `data: {device_code, device_error, device_msg}` as in a `-32001`
response; otherwise the (negative) JSON-RPC code the failure maps to (`host/docs/IPC.md` §4: `-32000` not linked,
`-32002` timeout, `-32003` unsupported, `-32004` local I/O, `-32006` link lost, `-32602` e.g. a pull of a directory,
`-32603` internal). Device codes are positive and JSON-RPC codes negative, so the two cannot be confused.

## Queue and notification rules

* One device transfer runs at a time (pushes and pulls share one FIFO queue in `xfer_id` order). `files.list`,
  `stat`, `mkdir`, `delete` are not queued.
* Per transfer, `transfers` notifications are: `queued` (once, when accepted) → `running` with `bytes` 0 (once, when
  it starts) → `running` progress (at most every 100 ms, when `total` becomes known — a pull learns it from STAT —,
  when `bytes` reaches `total`, and when `bytes` goes back because the transfer restarted) → exactly one terminal
  `done` | `failed` | `cancelled`. Nothing follows the terminal notification. A notification for an `xfer_id` may
  arrive before the `files.push`/`files.pull` response: subscribe first and match on `xfer_id`.
* Notifications can be lost by a slow client (`host/docs/IPC.md` §6); `files.transfers` is the authoritative state.
* Push recovery: a WRITE_CHUNK refused with ERR 2 resumes from the device's `next` (from the ERR payload, else the
  last acknowledged `next`). If the link drops, the transfer stays `running` and waits up to 30 s for the device to
  come back: on the same device boot the service continues the device's upload where it stopped if the device still
  has it, otherwise (new boot, or the device discarded it — always the case after a v1 HELLO) the upload restarts
  from byte 0 (`bytes` goes back to 0). Device busy (ERR 3) at WRITE_BEGIN is retried for up to 30 s. A hash mismatch
  (WRITE_END ERR 7) fails the transfer (`error.code` 7, message `hash mismatch`).
* Pull recovery: after a link drop the read continues at the current offset if the remote file's size and mtime are
  unchanged, otherwise it restarts from 0.
* A transfer fails with `error.code` `-32006` if the link does not come back within 30 s (or drops more than 5 times
  during it), `-32000` if no device is linked within 30 s of it reaching the head of the queue, `-32003` if the device
  no longer advertises `files`, `-32004` on local I/O errors.

## Errors (method responses)

Codes are the existing ones of `host/docs/IPC.md` §4 (this feature adds none): `-32602` invalid params (`data.key`
where a field is at fault), `-32000` not linked, `-32001` device error (`data: {device_code, device_error,
device_msg}`), `-32002` device timeout, `-32003` device lacks `files`, `-32004` local I/O, `-32006` link lost.

Note: the brief for this contract proposed `-32002` for local I/O and `-32003` for "not linked"; those numbers
already mean *timeout* and *unsupported* in IPC.md, so the existing codes are kept (`-32004`, `-32000`).

## Changes from the previous `files.push` (synchronous) API

`files.push` params were `{local_path, remote_path}` and the call returned `{transfer_id, remote_path, size, sha256,
duration_ms}` when the upload finished; progress came as notification `transfer.progress`
(`{transfer_id, local_path, remote_path, sent, total, state, error?: string}`). Now: params `{local, remote}`, result
`{xfer_id}` at once, notification method `transfers` with a `Transfer`. `transfer.progress` is no longer sent (the
Tauri bridge's legacy `transfer.progress` → `m80:transfer` mapping is dead and can be removed).
`m80ctl files push` waits for the transfer and shows progress (`--no-wait` prints `{xfer_id}` and returns).
