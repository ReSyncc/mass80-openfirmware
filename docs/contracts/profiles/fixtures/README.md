Example payloads for `profile` as JSON; every lane's tests load these files, relative to the repo root. Byte
strings are lowercase hex text; loaders convert per the field type in the contract (`../channel.md`, `../ipc.md`).
All files tell one story:

* The session's host is **Work Mac**, `host_id` `000102030405060708090a0b0c0d0e0f`. The device caches its profile
  with `theme.cbor` = the bytes of `../../theme/fixtures/section_graphite.json` (SHA-256 `8dab6f7c…`, rev
  `f7d4aa004980f591`). The service now holds `section_paper.json` (SHA-256 `a12c37c2…`, rev `ba334df4ccf02199`)
  and syncs it.
* A second cached profile is **Studio Mac**, `host_id` `a0a1a2a3a4a5a6a7a8a9aaabacadaeaf` (rev `afeb709bae33cfc5`).

Wire (`{"chan": 7, "kind", "method", "payload"}`; the byte-exact frames are in `vectors.json`):

| file | message |
|---|---|
| `state_rsp.json` | STATE response: the cached Work Mac profile (old rev, `files`) |
| `begin_req.json` | BEGIN of the new rev |
| `commit_req.json` | COMMIT with the full manifest |
| `commit_err_missing.json` | COMMIT refused: `theme.cbor` neither staged nor kept |
| `active_evt_cache.json`, `active_evt_sync.json`, `active_evt_neutral.json` | ACTIVE after the handshake (old rev), after the COMMIT (new rev), neutral |
| `forget_req.json` | FORGET of Studio Mac |
| `list_rsp.json` | LIST: Work Mac (just used), Studio Mac |

Golden frames: `vectors.py` → `vectors.json` (`python tools/m80link.py`; append only), names `profile_*`, the same
story plus error cases (no host id, missing file, hash mismatch, wrong rev, not cached, no SD card).

Service:

| file | content |
|---|---|
| `rev_example.json` | the rev formula with every value: `name`, `files` (section file → SHA-256), the canonical CBOR it hashes (`cbor_hex`) and the `rev`; `section_files` names the fixture holding each section's bytes |
| `archive_example.json` | an export archive (`../README.md` "Export archive") with the theme part of the theme contract ("Profile part"): this-computer scope, user theme `dusk` |

IPC (`{"params": object | null, "result": object}`, or `{"params", "error": {"code", "message", "data"}}`; the
notification file is the params of one `profile` notification):

| file | method |
|---|---|
| `ipc_profile_get.json` | `profile.get` while linked, after the sync |
| `ipc_profile_get_unlinked.json` | `profile.get` while not linked (synced, last list kept) |
| `ipc_profile_notification.json` | a `profile` notification during the sync (device still on the old rev, `syncing`) |
| `ipc_profile_rename.json` | `profile.rename` (surrounding whitespace trimmed) |
| `ipc_profile_export.json` | `profile.export` |
| `ipc_profile_import.json` | `profile.import` of `archive_example.json` |
| `ipc_profile_import_error.json` | `profile.import` with `"replace": false` → `-32602` |
| `ipc_profile_forget.json` | `profile.forget_on_device` of Studio Mac |
| `ipc_profile_forget_own_error.json` | `profile.forget_on_device` of this computer → `-32602`, `reason` `own` |

Values that depend on the environment are compared loosely by the service tests: `last_sync_ms` (a wall-clock
time), the export result's `bytes` (the size of the file actually written; the archive's JSON layout is free), and
`last_used` (device time).
