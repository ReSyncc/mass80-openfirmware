# Channel 2: files

File transfer to/from the device SD card. Capability: `"files"`.
Framing and shared rules: [`README.md`](README.md). Golden frames: [`vectors/files.json`](vectors/files.json).

Paths are absolute within the device SD card root, `/`-separated, UTF-8, no `..`; the exact rules are under
[Paths](#paths).

| method | name | request | response |
|---|---|---|---|
| 1 | STAT | `{"path"}` | `{"size": uint, "dir": bool, "mtime": uint}` |
| 2 | LIST | `{"path", "after": text?}` | `{"entries": [{"name", "size", "dir", "mtime": uint?}], "more": bool}` |
| 3 | WRITE_BEGIN | `{"path", "size": uint, "sha256": bytes(32)}` | `{"xfer": uint, "chunk": uint}` |
| 4 | WRITE_CHUNK | `{"xfer", "off": uint, "data": bytes}` | `{"next": uint}` |
| 5 | WRITE_END | `{"xfer"}` | `{}` — device verifies sha256 and atomically renames into place |
| 6 | READ | `{"path", "off": uint, "len": uint}` | `{"data": bytes, "eof": bool}` |
| 7 | DELETE | `{"path", "recursive": bool?}` | `{}` |
| 8 | MKDIR | `{"path"}` | `{}` |
| 9 | RENAME | `{"from", "to"}` | `{}` — moves a file or directory; never replaces |

## v1 clarifications (normative)

* MKDIR creates missing parents and succeeds if the directory exists. WRITE_CHUNK with
  `off` ≠ the device's expected offset → ERR 2 and the response to the next valid chunk still reports
  `next`; the host resumes from `next`. WRITE_END with a hash mismatch → ERR 7 (`"hash mismatch"`) and the
  partial file is deleted. An unfinished transfer is discarded after 60 s of inactivity or on HELLO.
* **WRITE_CHUNK at a wrong offset:** the ERR 2 payload additionally carries `"next": uint`, the offset the
  device expects.

## Paths

A device path is accepted exactly when FAT (FatFs, long names, UTF-8 API) stores it under the very name given;
anything FatFs would reject, cut short or silently rename is refused instead of being mangled on the card. The
rules, in the order the device checks them (the first that fails is reported):

| rule | refused | ERR |
|---|---|---|
| absolute | empty, or not starting with `/` | 2 |
| length | more than 255 bytes (UTF-8); a name of more than 255 UTF-16 code units | 2 |
| components | an empty component (`//`, a trailing `/`), `.` or `..` (`/` alone is the root) | 2 |
| characters | NUL and every other control character (U+0000–U+001F, U+007F, U+0080–U+009F); `\ * : < > \| " ?` | 2 |
| encoding | not UTF-8: malformed, truncated, overlong, UTF-16 surrogates, above U+10FFFF | 2 |
| trailing | a component ending in `.` or a space (FAT drops them: `a.` would become `a`) | 2 |
| reserved | the upload staging directory `/m80tmp` (first component, ASCII case-insensitive) and everything in it | 5 |

Everything else is allowed, e.g. leading dots and spaces (`/.hidden`, `/ x`), `+ , ; = [ ]`, any non-control
Unicode. The ERR 2 message names the rule (`"path contains a character FAT does not allow ..."`); the reserved
directory is ERR 5 `"reserved path"`. The host checks the same rules before it sends anything
(`m80_proto::chan::files::validate_path`), so an invalid path never reaches the device from m80d. The case table
all implementations are tested against (firmware host tests, the Rust tests, the emulator):
[`docs/contracts/files/fixtures/paths.json`](../contracts/files/fixtures/paths.json).

## Staging directory and WRITE_END

* An upload is written to `/m80tmp/xfer<id>.part` (created on demand, removed when no upload needs it, cleared
  at boot) and renamed into place by WRITE_END. `/m80tmp` is hidden from LIST of `/` and refused as a path
  (ERR 5). The simulator (m80-sim) uses the same name.
* WRITE_END before every declared byte arrived → ERR 7 `"hash mismatch"` (the hash cannot match), and the upload
  is discarded exactly like a real mismatch. A host cancels an upload this way.
* A file that already exists is replaced: it is moved aside into the staging directory, the upload renamed into
  place, then the old one deleted (FAT cannot rename over a file).

## RENAME

Moves the file or directory `from` to `to` on the card (any directory, also across directories), keeping its
timestamp. Never replaces anything. Checks, in this order (the first that fails is reported; "no SD card" and a
payload that is not a map are answered as for every files method):

| # | check | ERR |
|---|---|---|
| 1 | `from` and `to` are text | 2 `from: text required` / `to: text required` |
| 2 | the path rules ([Paths](#paths)), `from` first | 2 `from: <rule's text>` / `to: <rule's text>`; 5 `reserved path` |
| 3 | neither is `/` | 5 `cannot rename the root` |
| 4 | `to` is not inside `from` (`from` + `/` a prefix of `to`, compared as FAT compares names) | 2 `to: inside from` |
| 5 | `from` exists | 4 `not found` |
| 6 | `to` names `from` itself (equal, or equal but for case): equal → `{}` and nothing changes; case only → renamed | — |
| 7 | `to`'s parent exists and is a directory | 4 `parent directory does not exist`; 2 `to: parent is not a directory` |
| 8 | nothing exists at `to` (names compare as FAT compares them: case-insensitively) | 2 `to: already exists` |
| 9 | the rename itself | as other methods' I/O errors (7 `SD card I/O error (<n>)`, 6, 5) |

* RENAME never answers ERR 3 and does not wait for or cancel an upload; an upload whose target directory was moved
  away fails at WRITE_END as a vanished parent does today.
* The case table every implementation runs: [`docs/contracts/gaps1/fixtures/files_rename_cases.json`](../contracts/gaps1/fixtures/files_rename_cases.json).
  Golden frames: `gaps1_files_rename_req`, `_rsp`, `_not_found_err`, `_exists_err`, `_no_parent_err`, `_inside_err`,
  `_root_err`, `_reserved_err`, `_old_err` in [`docs/contracts/gaps1/fixtures/vectors.json`](../contracts/gaps1/fixtures/vectors.json)
  (`docs/contracts/gaps1/README.md` "Row 24"). A firmware before RENAME answers ERR 1.

## Timestamps

`mtime` (STAT, and LIST entries when the device has one) is Unix seconds converted from the FAT timestamp, which
is local time with 2 s resolution: the device writes it with the time zone of the last TIME_SET (channel 0) and
converts it back with the same zone, so a file the device wrote round-trips exactly (up to 2 s); a file written by
another computer is interpreted in the device's current zone. Before any TIME_SET the device's zone is UTC. `0`
means "no timestamp" (FAT entries without a valid date) and LIST then omits `mtime`.
