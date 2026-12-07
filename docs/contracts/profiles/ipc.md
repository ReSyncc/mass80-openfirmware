# IPC: `profile.*` (service ↔ UI/CLI)

Part of the profiles contract (`README.md`). JSON-RPC 2.0 over the m80d socket; framing, conventions and the error
table: `host/docs/IPC.md`. Rust types: `m80_ipc::api::profile`. Examples: `fixtures/ipc_profile_*.json`
(`fixtures/README.md`). Byte strings are lowercase hex text (`host_id` 32 digits, `rev` 16, `sha256` 64).

| method | params | result |
|---|---|---|
| `profile.get` | — | `Profile` |
| `profile.rename` | `{"name": text}` | `{"name": text}` |
| `profile.export` | `{"path": text}` | `{"path": text, "bytes": uint}` |
| `profile.import` | `{"path": text, "replace": true}` | `{"parts": [text]}` — the section names whose part the file carried |
| `profile.forget_on_device` | `{"host_id": hex}` | `{}` |

`profile.settings_scope` no longer exists: each feature's own method is authoritative for its scope
(`theme.set {"scope"}`, `power.set_policy {"policy": {}, "scope"}`), README "Scope".

Notification topic **`profile`** (via `subscribe`); the notification method is also `profile` and its params are
the whole `Profile`, sent on subscribe and whenever any member changes (`fixtures/ipc_profile_notification.json`).

## Types

| type | shape |
|---|---|
| `Profile` | `{"host_id": hex, "name": text, "rev": hex, "synced": bool, "syncing": bool, "last_sync_ms": uint \| null, "error": SyncError \| null, "sections": [Section], "active_on_device": Active \| null, "device_profiles": [DeviceProfile]}` |
| `Section` | `{"name": text, "bytes": uint \| null, "sha256": hex \| null, "error": text \| null}` — one per registered section provider, by name; `bytes` and `sha256` describe the file in the current `rev`, both null when the profile has no such file |
| `Active` | `{"host_id": hex \| null, "rev": hex \| null, "source": "cache" \| "sync" \| "neutral"}` — the device's last ACTIVE in the current session; null while not linked |
| `DeviceProfile` | `{"host_id": hex, "name": text, "rev": hex, "bytes": uint, "last_used": uint}` — `last_used` Unix seconds, 0 unknown |
| `SyncError` | `{"code": text, "message": text}`, `code` one of `no_sd_card`, `unsupported` (the device lacks `profile`), `no_host_id`, `busy` (the device's files channel stayed busy for 30 s; retried every 60 s), `device` (another ERR from the device; `message` carries it), `link` (the link dropped during a sync) |

* `host_id`, `name`, `rev`: this computer's profile (README "What a profile is"). `rev` changes exactly when the
  profile's content or name changes.
* `synced`: the device was last confirmed (STATE or COMMIT, in this or an earlier session) to hold this `rev`.
  Persisted, so it is meaningful while not linked. `syncing`: a sync is running now.
* `last_sync_ms`: service wall-clock ms of that last confirmation, persisted; null before the first.
* `error`: why the last sync attempt failed, until a sync succeeds (also while not linked).
* `sections`: every registered provider's section in the current `rev`. A provider that failed shows its message
  in `error`; the last good content, if any, is still in the profile (README "Seams", service rules).
* `device_profiles`: the profiles the device holds, as it last reported them (LIST after every handshake, COMMIT
  and FORGET); kept while not linked; empty before the first report.

## Methods

**`profile.get`** — never fails, works with and without a device.

**`profile.rename`** — sets this computer's profile name: 1–48 bytes of UTF-8 after trimming surrounding
whitespace, no control characters. Persisted in `[profile] name` (config.toml); changes `rev`, so the next sync
carries it (README "Sync"). The result is the stored name. The HELLO `host_name` is not changed by this method.

**`profile.export`** — writes this computer's profile as one archive file (README "Export archive"), through a
temporary file next to `path` renamed into place. Works without a device.

**`profile.import`** — replaces this computer's per-computer configuration with an archive's: every section
provider gets its part (or none, which resets it, README "Export archive"). `replace` must be `true` (the only mode
in v1; the UI confirms first). All parts are checked before any is applied. Works without a device; the changed
profile syncs as usual. `host_id` and `name` of this computer are not changed.

**`profile.forget_on_device`** — FORGET on the device. Refused for this computer's own `host_id` (it would be
re-created at the next sync). Afterwards `device_profiles` is refreshed (LIST) and notified.

## Errors

Codes are the existing ones of `host/docs/IPC.md` §4; this feature adds none.

| method | code | when |
|---|---|---|
| any | -32602 | ill-typed params; `data.key` names the param |
| `profile.rename` | -32602 | empty, longer than 48 bytes or with a control character (`data.key: "name"`) |
| `profile.rename` | -32004 | config.toml could not be written (nothing changed) |
| `profile.export` | -32602 | `path` not absolute or an existing directory (`data.key: "path"`) |
| `profile.export` | -32004 | the file could not be written (no partial file is left) |
| `profile.import` | -32602 | `path` not absolute (`data.key: "path"`); `replace` absent or false (`data.key: "replace"`); not a profile archive (`data: {"key": "path", "reason": "not_a_profile"}`); a part refused by its provider (`data: {"key": "path", "reason": "part", "errors": [{"part": text, "message": text}]}`) — nothing changed |
| `profile.import` | -32004 | the file is unreadable, larger than 4 MiB, or a provider could not store its part (parts applied before it stay applied; `data.applied` lists them) |
| `profile.forget_on_device` | -32602 | `host_id` not 32 hex digits (`data.key: "host_id"`); this computer's own id (`data: {"key": "host_id", "reason": "own"}`, `fixtures/ipc_profile_forget_own_error.json`) |
| `profile.forget_on_device` | -32000 / -32003 / -32001 / -32002 | not linked / the device lacks `profile` / device error (`device_code` 4: not cached) / timeout |

## Clarifications

* No method waits for a sync. Changes made while not linked sync after the next handshake.
* The UI shows the scope of theme and sleep on the Computers page by calling `theme.get`/`theme.set` and
  `power.get`/`power.set_policy` (README "Scope"; the UI client methods are listed in README "Seams").
* `m80ctl profile get | rename <name> | export <path> | import <path> | forget <host_id hex>` maps one-to-one onto
  these methods (`import` always sends `"replace": true`).
