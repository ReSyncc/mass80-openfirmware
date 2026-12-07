# IPC: `plugins.*`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types: `m80_ipc::api::plugins` (`host/crates/m80-ipc/src/api/plugins.rs`); served by `host/crates/m80d/src/features/plugins/`.

| method | params | result |
|---|---|---|
| `plugins.list` | — | `{plugins: [PluginEntry]}` |
| `plugins.install` | `{path, enable?}` | `PluginsInstallResult` |
| `plugins.enable` | `{id}` | `{}` |
| `plugins.disable` | `{id}` | `{}` |
| `plugins.uninstall` | `{id}` | `{}` |

## `plugins.list`

Result `{"plugins": [PluginEntry]}` — plugins installed on the device, merged with the service's
local knowledge:

| field | type | description |
|---|---|---|
| `id` | string | plugin id (directory name under `/plugins/` on the device) |
| `name`, `version` | string | from the device |
| `enabled` | bool | enabled on the device |
| `running` | bool | the device half is running |
| `has_device` | bool | package has a device half |
| `has_host` | bool | the service holds a host half (`host_wasm`) for it |
| `host_loaded` | bool | the host half is loaded in the service's plugin host. **Note:** this build has no WASM runtime; host halves are tracked but not executed. |
| `description` | string or `null` | the `description` of the manifest in the service's plugin store (the copy `plugins.install` keeps), trimmed and cut to 1024 bytes at a character boundary; `null` when it has none (or it is blank), or the store has no copy of the plugin (installed from another computer). The device is not read for it (`docs/contracts/gaps1/README.md` "Row 18"). |

Errors: `-32000`, `-32003` (device lacks `plugins`), `-32001`, `-32002`.

## `plugins.install`

Params `{"path": string (absolute path of the package directory), "enable": bool (default true)}`.

Validates the package (see "Plugin packages" below), uploads every file except the host half to
`/plugins/<id>/` with `files.push` semantics, keeps a full copy in the service's plugin store, sends
RESCAN, then ENABLE if requested. Installing an id that already exists replaces its files
(upgrade). Result `PluginsInstallResult`: `id`, `name`, `version`, `files` (uploaded file count),
`bytes` (uploaded bytes), `enabled` (bool).

Errors: `-32602` (relative path), `-32005` (invalid package — nothing is uploaded), `-32000`,
`-32003` (device lacks `files` or `plugins`), `-32001`, `-32002`, `-32006`, `-32004`.

Plugin package layout (directory):

```
manifest.json        required
device.wasm          optional device half (any path, declared as "device_wasm")
host.wasm            optional host half (declared as "host_wasm"; never uploaded)
assets/...           anything else is uploaded as-is
```

`manifest.json`:

```json
{"id": "dev.example.clock", "name": "Big Clock", "version": "1.2.0",
 "description": "optional", "author": "optional",
 "device_wasm": "device.wasm", "host_wasm": "host.wasm",
 "permissions": ["stats", "time"]}
```

Rules: `id` 1–64 chars of `[a-z0-9._-]`, starting and ending with a letter/digit, no `..`;
`name` 1–64 chars; `version` SemVer `MAJOR.MINOR.PATCH[-pre][+build]`; wasm paths relative, inside
the package, ending in `.wasm`; `permissions` ⊆ `stats`, `time`, `network`, `media`,
`notifications`, `input`, `processes` (unknown permissions are rejected); unknown top-level keys
are ignored. Package limits: ≤ 256 files, ≤ 32 MiB, depth ≤ 8, no symlinks, portable file names;
hidden entries (`.DS_Store`, `.git`, …) are skipped.

## `plugins.enable` / `plugins.disable` / `plugins.uninstall`

Params `{"id": string}`. Result `{}`. `uninstall` deletes `/plugins/<id>/` on the device and the
service's local copy.

Errors: `-32000`, `-32003`, `-32001` (`device_code` 4 = no such plugin), `-32002`.
