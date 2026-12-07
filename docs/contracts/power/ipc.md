# IPC: `power.*` (service ↔ UI/CLI)

| method | params | result |
|---|---|---|
| `power.get` | `{"slot"?: Scope}` | `{"policy": Policy, "display": {"state", "why", "since_ms"} \| null, "user": {"state", "idle_s"}, "override": {"mode", "until_ms"} \| null, "scope": "global" \| "this_computer", "slot": Scope}` |
| `power.set_policy` | `{"policy": PartialPolicy, "scope"?: "global" \| "this_computer", "slot"?: Scope}` | `{"policy": Policy, "slot": Scope}` (validated + applied + persisted; error -32602 with `data.key` on a bad value) |
| `power.override` | `{"mode": "awake" \| "sleep" \| "none", "for_s"?: uint}` | `{}` |
| `power.history` | — | `{"events": [{"state", "why", "t_ms"}]}` |
| `power.refresh` | — | `{}` |

Notification topic `power` (via `subscribe`): `{"display": {...}}`, `{"user": {...}}`, `{"override": {...}}`
— each sent when that part changes; the current values are sent immediately on subscribe. The policy part
`{"policy": Policy, "scope": Scope}` (`docs/contracts/gaps1/` "Row 6") is sent when the policy in effect or the
active scope changes, and last on subscribe, after `display`, `user`, `override`.

`Policy` has exactly the keys and ranges of the channel policy map. `display` is null when no device is
linked. Fixtures: `fixtures/ipc_power_get.json`, `ipc_power_notification_*.json`; the additions of
`docs/contracts/gaps1/` (below): `docs/contracts/gaps1/fixtures/ipc_power_*.json`.

## Clarifications

* **Scope.** The service keeps two policy slots (global, this computer) and one *active scope*.
  `power.set_policy` with a `scope` makes that scope active and applies the given partial policy to its
  slot; an empty `policy` with a `scope` is therefore the way to switch scope, and the result is the now
  active slot's full policy. Without `scope`, the active scope is used. `power.get` reports the active scope.
* **Atomicity.** `power.set_policy` is all-or-nothing: if any key is invalid, nothing is applied and the
  error names the first offending key in `data.key`.
* **Overrides.** `for_s` omitted means "until cancelled" for `awake` (`until_ms: null`) and is ignored for
  `sleep` (a sleep override ends at the next user activity). `override` is the service's record; it also ends
  (notification `{"override": null}`) when the service has had no device session for 90 s and when the computer
  wakes from a sleep of 90 s or more (README "Overrides and lost contact", S2, S3); the device ends an override set
  over the link after 90 s without contact and at every HELLO, and the service re-sends a running `awake` after
  each handshake (S1). An override set on the keyboard reaches this record through the settings-device report
  (`power.override` key) and is then indistinguishable from one set with `power.override`.
* **The "this computer" slot starts as a copy of the global one**: until `power.set_policy` writes it, the
  this-computer policy is the global policy (as built: `[power.computers.<host_id>]` absent = a copy of
  `[power.global]`), so switching to it changes nothing at first (`design/patterns/scope.md`).
* Times in notifications are service wall-clock milliseconds.

## Added by `docs/contracts/gaps1/` (rows 6, 7, 9)

* **`slot`** ("Row 7"). `power.get {"slot"}` answers that slot's policy (the "this computer" slot as a copy of the
  global one while it was never written); `scope` stays the active scope and nothing changes; without `slot`, `slot`
  equals `scope`. `power.set_policy {"policy", "slot"}` applies the keys to that slot without switching the scope; the
  result is that slot's full policy and `slot`. Writing the active slot is exactly `power.set_policy {"policy"}`;
  writing the inactive one changes nothing on the device and sends no notification; writing the "this computer" slot
  while it was never written first copies the global one. `scope` and `slot` together, or a bad `slot` → -32602
  `data.key: "slot"`. A client sends `slot` only when `power.get` reported `slot`.
* **`Policy.brightness`** ("Row 6"): uint 0–100 | null, default null (this slot sets no brightness: the keyboard keeps
  its own level), for every slot including those written before it; the "this computer" slot starts as a copy of the
  global one, `brightness` included. `PartialPolicy.brightness`: uint 0–100, or null to make the slot set none again
  (a full `Policy` read from `power.get` is valid input); bad → -32602 `data.key: "brightness"`, after
  `static_limit_s` in the "first offending key" order. Config: `brightness = 55` in `[power.global]` /
  `[power.computers.<host_id>]`; absent = null (setting null removes the key). `Policy` is a result type and does not
  refuse unknown keys; `PartialPolicy` does.
* **Hand-off.** After every handshake the service sends POLICY_GET first, then POLICY_SET. POLICY_SET carries
  `brightness` when the policy in effect has one and omits it when null. If the POLICY_GET answer has no `brightness`
  (or POLICY_GET fails), the device is a firmware before the key: after each POLICY_SET whose policy in effect has a
  brightness, the service also sends control SET `brightness` with it. POLICY_GET failing does not fail the
  handshake work.
* **Keyboard `brightness`.** The power feature registers the settings-device handler for the key `brightness`;
  `apply(value)` is exactly `power.set_policy {"policy": {"brightness": value}}` on the active scope (validation,
  persistence, the `{"policy", "scope"}` notification, POLICY_SET), answered ok also when nothing changed. Rejections:
  not an integer 0–100 → `not a brightness`; the configuration could not be written → `could not save`; the device
  refused the POLICY_SET → `refused`.
* **`power.refresh`** ("Row 9") → `{}` once the device answered REFRESH. Errors: -32000 not linked; -32003 the device
  has no `power` capability, or answered ERR 1 (message `the keyboard's firmware cannot clear ghosting`); -32001 the
  device refused (`data.device_code` 3, `device_msg` `display not on` or `busy`); -32002 timeout.
