# Control method 8 "CHANGED" (device → service)

Part of the settings-device contract (`README.md`). Framing and shared rules: `docs/protocol/README.md`; the
method lives on channel 0 (`docs/protocol/chan-0-control.md` lists it and points here). No capability string: a
service that does not implement it answers ERR 1, which is how the device finds out. Golden frames:
`fixtures/vectors.py` → `fixtures/vectors.json`; example payloads `fixtures/*.json`.

| method | name | dir | kind | request → response |
|---|---|---|---|---|
| 8 | CHANGED | dev→host | REQ | `{"key": text, "value": any}` → `{"ok": true}` \| `{"ok": false, "reason": text}` |

A person changed setting `key` on the keyboard to `value`, while a computer was attached. The service applies it
to the owning feature's active scope exactly as that feature's own IPC "set" would (README "Applying a report")
and answers when it has done so:

* `{"ok": true}` — applied (also when it changed nothing: the value was already in effect). The resulting state
  reaches the device by the feature's normal path (theme: a profile sync; power: an OVERRIDE).
* `{"ok": false, "reason": text}` — the owning feature refused the value and nothing changed. `reason` is 1–48
  bytes of UTF-8, for the keyboard's toast "<what> failed: <reason>". The device reverts the setting.

## Keys in v1

| key | `value` | owning feature (service) | IPC equivalent |
|---|---|---|---|
| `theme` | text: the picked theme id (≤ 32 bytes) | theme | `theme.set {"id": value}` |
| `power.override` | `{"mode": "awake" \| "sleep" \| "none", "for_s"?: uint}` — `for_s` only with `awake`: the seconds left until the end chosen on the keyboard (1–2592000) | power (follow-up lane, `docs/contracts/power/README.md`) | `power.override {"mode", "for_s"?}` |
| `brightness` | uint 0–100 | power (docs/contracts/gaps1/ "Row 6") | power.set_policy {"policy": {"brightness": value}} |
| `clock.h12` | bool | none: keyboard-wide (README "Keyboard-wide keys"); the `time` feature acknowledges | `settings.set {"key": "clock.h12"}` (`docs/contracts/clock/`) |
| `power.unlinked_off_s` | uint, 0 or 60–86400 and a multiple of 60 | none: keyboard-wide; the `time` feature acknowledges | `settings.set {"key": "power.unlinked_off_s"}` (`docs/contracts/clock/`) |

Keys match `[a-z][a-z0-9_.]{0,22}` (shorter than 24 bytes, like control setting keys). A key is allocated in this
table by the maintainer, for exactly one owning feature.

## Limits and rules

* `value` is one CBOR item of at most 256 bytes encoded. Unknown map keys are ignored.
* **Device**: at most one CHANGED per key in flight; it waits up to **10 s** for the answer; a retry is a new REQ
  (a new seq) carrying the key's current value; the full schedule, the per-key pending slot and last-write-wins
  are README "Delivery".
* **Service**: answers every CHANGED (also while busy), applies reports one at a time in arrival order, and may be
  sent the same value again (a retry after a lost answer). Re-applying a value is harmless for every v1 key: the
  state it gives is the same (for `power.override` the device recomputes `for_s` from the same end time).

## Errors

| ERR | msg | when | the device |
|---|---|---|---|
| 1 | `"unknown method"` | the service does not implement CHANGED (any m80d before this contract) | stops reporting until the next HELLO; keys behave as with no computer attached (README "Computer attached") |
| 2 | the key (`"key"`, `"value"`) | `key` absent, not text or not matching the rule; `value` absent or larger than 256 bytes (a value of the wrong type for its key is the owning feature's refusal, `ok: false`) | treats it as a refusal with reason `"not accepted"` (reverts) |
| 3 | `"busy"` | the service cannot take reports right now (shutting down, its queue is full) | retries (README "Delivery") |
| 4 | `"unknown key"` | no feature of this service owns `key` | keeps its local value, drops the report, shows nothing |

Any other ERR code, and no answer within 10 s, are retried like ERR 3.
