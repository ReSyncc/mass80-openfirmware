# IPC: `settings_device.*` (service ↔ UI/CLI)

Part of the settings-device contract (`README.md`). JSON-RPC 2.0 over the m80d socket; framing, conventions and the
error table: `host/docs/IPC.md`. Rust types: `m80_ipc::api::settings_device`. Examples:
`fixtures/ipc_settings_device_*.json`. Nothing here changes a setting: a keyboard change is applied by the owning
feature, and the desktop learns it from that feature's own notification (theme `active`, power `override`).

| method | params | result |
|---|---|---|
| `settings_device.get` | — | `{"keys": [text], "recent": [Report]}` |

Notification topic **`settings_device`** (via `subscribe`); the notification method is also `settings_device` and
its params are one `Report`, sent after each answered CHANGED (`fixtures/ipc_settings_device_notification.json`).
Nothing is sent on subscribe.

## Types

| type | shape |
|---|---|
| `Report` | `{"t_ms": uint, "key": text, "value": any, "outcome": "ok" \| "rejected" \| "unknown_key" \| "bad_payload" \| "busy", "reason": text \| null}` — `busy`: answered ERR 3 (the device retries) |

* `keys`: the keys a handler is registered for, sorted.
* `recent`: the last 32 answered reports of this service run, newest first.
* `t_ms`: service wall-clock ms when the answer was sent; `value`: the reported value in the JSON mapping of
  `host/docs/ipc/settings.md` (byte strings as `{"$bytes": hex}`; null for `bad_payload` when it could not be
  decoded); `reason`: the rejection reason (`rejected`), else null.

## Errors

None besides the generic ones (`host/docs/IPC.md` §4); `settings_device.get` works with and without a device.

`m80ctl settings_device` prints `settings_device.get`.
