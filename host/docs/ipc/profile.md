# IPC: `profile.*`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types:
`m80_ipc::api::profile` (`host/crates/m80-ipc/src/api/profile.rs`); served by
`host/crates/m80d/src/features/profile/`. Contract: `docs/contracts/profiles/ipc.md` (normative),
behaviour `docs/contracts/profiles/README.md`, device channel `docs/contracts/profiles/channel.md`.

Multi-computer profiles: this computer's profile (a name plus one file per section, contributed
by features such as theme) is synced to the keyboard, which keeps one copy per computer and
activates the copy of the computer it is talking to. Byte strings are lowercase hex (`host_id` 32
digits, `rev` 16, `sha256` 64).

| method | params | result |
|---|---|---|
| `profile.get` | — | `Profile` |
| `profile.rename` | `{"name": text}` | `{"name": text}` |
| `profile.export` | `{"path": text}` | `{"path": text, "bytes": uint}` |
| `profile.import` | `{"path": text, "replace": true}` | `{"parts": [text]}` |
| `profile.forget_on_device` | `{"host_id": hex}` | `{}` |

| topic | notification method | params |
|---|---|---|
| `profile` | `profile` | the whole `Profile`, on subscribe and whenever any member changes |

## Types

**Profile** — `{"host_id", "name", "rev", "synced", "syncing", "last_sync_ms", "error", "sections",
"active_on_device", "device_profiles"}`:

| key | type | meaning |
|---|---|---|
| `host_id` | hex | this computer's `link.host_id` (`""` when the service has none) |
| `name` | text | `[profile] name`, else the HELLO host name (control characters removed, trimmed, cut to 48 bytes; `"Computer"` when empty) |
| `rev` | hex | the first 8 bytes of SHA-256 over the canonical CBOR of `{"name", "files": {"<section>.cbor": sha256}}`; changes exactly when the content or the name changes |
| `synced` | bool | the device was last confirmed (STATE or COMMIT, this or an earlier session) to hold `rev`; persisted |
| `syncing` | bool | a sync runs now |
| `last_sync_ms` | uint \| null | service wall-clock ms of the last confirmation that the device holds the current rev; persisted |
| `error` | `SyncError` \| null | why the last sync attempt failed, until one succeeds |
| `sections` | [`Section`] | every registered section provider, sorted by name |
| `active_on_device` | `Active` \| null | the device's last ACTIVE in this session; null while not linked |
| `device_profiles` | [`DeviceProfile`] | the device's profiles as the last LIST reported them (after every handshake, COMMIT and FORGET); kept while not linked |

**Section** — `{"name", "bytes": uint | null, "sha256": hex | null, "error": text | null}`: the
section's file in the current rev (both null when the profile has no such file); `error` is the
provider's last failure (its last good content stays in the profile).

**Active** — `{"host_id": hex | null, "rev": hex | null, "source": "cache" | "sync" | "neutral"}`.

**DeviceProfile** — `{"host_id", "name", "rev", "bytes": uint, "last_used": uint}` (`last_used` Unix
seconds, 0 unknown).

**SyncError** — `{"code", "message"}`, `code` one of `no_sd_card`, `unsupported` (the device lacks
`profile`), `no_host_id`, `busy` (the device's files channel stayed busy for 30 s; retried every
60 s while linked), `device` (another device ERR, in `message`), `link` (the link dropped or the
device stopped answering during a sync).

## Methods

**`profile.get`** — never fails, with or without a device.

**`profile.rename`** — 1–48 bytes of UTF-8 after trimming surrounding whitespace, no control
characters; stored in `[profile] name` of config.toml (the rest of the file is kept). The result is
the stored name. `name` and `rev` in `profile.get` change with the next snapshot (200 ms later),
which then syncs. Errors: `-32602` (`data.key: "name"`) for a refused name, `-32004` when
config.toml cannot be written (nothing changed).

**`profile.export`** — writes the archive (`{"format": 1, "kind": "m80profile", "name",
"exported_ms", "parts": {section: part}}`, every provider that has a part) through a temporary file
next to `path`, renamed into place. Errors: `-32602` (`data.key: "path"`) for a relative path or an
existing directory, `-32004` when the file cannot be written (nothing is left behind), `-32603`
(`data.part`) when a provider fails to export.

**`profile.import`** — `replace` must be `true`. Every registered provider is asked first whether
it accepts its part (none when the archive has no part for it: the provider resets to its
defaults); only if all accept is each applied, in registration order. Parts of unknown sections
are ignored; the result lists the registered sections whose part the archive carried. Errors:
`-32602` with `data.key` `"replace"` (absent or false) or `"path"` (relative; `reason:
"not_a_profile"`; `reason: "part"` with `errors: [{"part", "message"}]`, nothing applied),
`-32004` when the file is unreadable or larger than 4 MiB, or a provider cannot store its part
(`data.applied` lists the providers applied before it).

**`profile.forget_on_device`** — FORGET on the device, then LIST (notified). Errors: `-32602`
(`data.key: "host_id"`) for anything but 32 hex digits, and with `reason: "own"` for this computer's
id; `-32000` not linked, `-32003` the device lacks `profile`, `-32001` device error (`device_code`
4: not cached), `-32002` timeout.

## Sync (what the service does)

After every handshake with a device advertising `profile` (and a host id): STATE and LIST; if the
device's rev differs, BEGIN, the section files whose hash differs uploaded to
`/hosts/<host_id>/.incoming/`, the missing assets (STAT: absent or another size) to their own
paths, then COMMIT with the full manifest, then LIST. A section change builds a new snapshot 200 ms
after the first change of a burst and syncs it (BEGIN straight away when the session already knows
the device's files). One sync at a time; a change during a sync is synced when it ends. Uploads go
directly over the files channel and do not appear in `files.transfers`. What the device confirmed
and every section's last good content are kept in `<config dir>/profile/<host_id>/`.

## CLI

`m80ctl profile get | rename <name> | export <path> | import <path> | forget <host_id> | watch`
(`import` always sends `"replace": true`).
