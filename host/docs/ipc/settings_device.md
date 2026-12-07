# IPC: `settings_device.*`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types:
`m80_ipc::api::settings_device` (`host/crates/m80-ipc/src/api/settings_device.rs`); served by
`host/crates/m80d/src/features/settings_device/`. Contract: `docs/contracts/settings-device/ipc.md` (examples:
`docs/contracts/settings-device/fixtures/ipc_settings_device_*.json`).

When a person changes a setting on the keyboard's own Settings page while this computer is attached, the device
reports it (control method 8 CHANGED, `docs/contracts/settings-device/channel.md`) and the service applies it through
the owning feature, exactly as that feature's own IPC "set" would. **Nothing here changes a setting**: the desktop
learns about a keyboard change from the owning feature's own notification (theme `active`, power `override`); this
namespace only shows which keys are applied and how each report was answered.

| method | params | result |
|---|---|---|
| `settings_device.get` | — | `{"keys": [text], "recent": [Report]}` |

Notification topic **`settings_device`** (via `subscribe`): the notification method is also `settings_device`, its
params one `Report`, sent after each answered CHANGED. Nothing is sent on subscribe.

## `settings_device.get`

* `keys`: the keys a feature has registered a handler for, sorted (v1: `power.override` once the power follow-up is
  merged, `theme`; `brightness` has no owner in v1 and is answered "unknown key").
* `recent`: the last 32 answered reports of this service run, newest first.

Works with and without a device. Errors: none besides the generic ones (`../IPC.md` §4).

```json
{"keys": ["power.override", "theme"],
 "recent": [{"t_ms": 1794500030000, "key": "brightness", "value": 55, "outcome": "unknown_key", "reason": null},
            {"t_ms": 1794500020000, "key": "theme", "value": "sunset", "outcome": "rejected", "reason": "unknown theme"},
            {"t_ms": 1794500010000, "key": "theme", "value": "paper", "outcome": "ok", "reason": null}]}
```

## `Report`

`{"t_ms": uint, "key": text, "value": any, "outcome": text, "reason": text | null}`

| field | meaning |
|---|---|
| `t_ms` | service wall clock (Unix ms) when the answer was sent |
| `key` | the reported key; `""` when the payload carried no text key |
| `value` | the reported value in the JSON mapping of [`settings.md`](settings.md) (byte strings as `{"$bytes": hex}`); `null` when it could not be read |
| `outcome` | `ok` (applied: `{"ok": true}`), `rejected` (the owning feature refused it: `{"ok": false, "reason"}`), `unknown_key` (no feature owns the key: ERR 4), `bad_payload` (not a valid report: ERR 2), `busy` (ERR 3: the queue was full, the service was shutting down, or the handler failed; the device retries) |
| `reason` | for `rejected`, the reason as sent to the keyboard (at most 48 bytes, cut at a character boundary); else `null` |

`m80ctl settings_device` prints `settings_device.get` (`--json` for the raw result).
