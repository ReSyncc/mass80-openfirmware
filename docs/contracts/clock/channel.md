# Control channel 0: what the clock contract adds

Part of the clock contract (`README.md`). Framing and shared rules: `docs/protocol/README.md`; the methods are channel
0's (`docs/protocol/chan-0-control.md`), none is new and no channel is allocated. Golden frames: `fixtures/vectors.py` →
`fixtures/vectors.json` (names `clock_*`, append only); the same payloads readable in `fixtures/wire_examples.json`.

## INFO (method 4): the optional key `clock`

m80fw adds one key to its INFO response (after `panel`):

```
"clock": {"state": "none" | "synced" | "kept", "set_ms": uint | null, "skew_ms": int | null, "span_s": uint | null}
```

| member | meaning |
|---|---|
| `state` | `none`: the keyboard does not know the time (not set since the last power loss); `synced`: a TIME_SET in this boot; `kept`: carried across a restart, no TIME_SET yet in this boot (README "States") |
| `set_ms` | the time the last TIME_SET set (Unix ms), kept across restarts with the clock; null in `none` |
| `skew_ms` | the keyboard's clock minus the time a TIME_SET set, just before that TIME_SET (positive: the keyboard was ahead), from the last TIME_SET that followed at least 60 s of the keyboard keeping time alone; null when there is none since the last power loss |
| `span_s` | how long the keyboard had kept time alone before that TIME_SET, in seconds (restarts in between included); null with `skew_ms` |

* Drift: `skew_ms × 1000 / span_s` is the keyboard's rate error in ppm (meaningful from `span_s` ≥ 3600).
* After a TIME_SET earlier than 2026-01-01 (README "TIME_SET"): `state` `synced`, `set_ms` that time, `skew_ms` and
  `span_s` null.
* Additive: hosts ignore it if absent. m80d's typed `Info` keeps it in `extra` and IPC `status` shows it as
  `link.device.status.extra.clock` (`ipc.md`); no host code changes for it.
* Vectors: `clock_info_rsp_none` (power-on, nothing set), `clock_info_rsp_kept` (after a restart, before the
  handshake's TIME_SET), `clock_info_rsp_synced` (after a TIME_SET that followed a day alone).

## TIME_SET (method 3): unchanged on the wire

Payload `{"unix_ms", "tz_min", "tz"?}` and answer `{}` as today (`time_set`, `time_set_posix_tz`;
`clock_time_set_rsp` is the answer as a frame). What the device now also does (README "TIME_SET"):
* it keeps the time and the zone it applied across every restart that is not a power loss;
* a time before 2026-01-01T00:00:00Z (`1767225600000`) is applied for the running boot, as today, but not kept
  (`clock_time_set_before_floor`), and it ends any kept record;
* it records `skew_ms` and `span_s` for INFO.

## Settings keys (SET method 6, GET method 7)

Keyboard-wide keys (README "Keyboard-wide and per-computer settings", K2): the keyboard owns them; any service may read
and change them. Keys match the control rule (shorter than 24 bytes).

| key | GET `value` | SET `value` | SET errors | vectors |
|---|---|---|---|---|
| `clock.h12` | bool (false = 24-hour) | bool; stored in NVS, applied at once | ERR 2 `"clock.h12"`: not a bool | `clock_get_h12_req`, `clock_get_h12_rsp`, `clock_set_h12_req`, `clock_set_h12_rsp`, `clock_set_h12_err` |
| `power.unlinked_off_s` | uint (0 = never) | uint, 0 or 60–86400 and a multiple of 60; stored in NVS, used at the next power tick | ERR 2 `"power.unlinked_off_s"`: another type or value | `clock_get_unlinked_off_req`, `clock_get_unlinked_off_rsp`, `clock_set_unlinked_off_req`, `clock_set_unlinked_off_rsp`, `clock_set_unlinked_off_err` |
| `dbg.clock_keep` | README "Diagnostics and test hooks" | `{"forget": true}`; test builds also `{"reset": "cpu" \| "core" \| "rtc"}` | ERR 2 `"forget"` / `"reset"` | — (diagnostic, `dbg.` keys are not relied on) |

An unknown key is ERR 4 as for every key (a firmware before this contract: `settings.get {"key": "clock.h12"}` gives
`-32001` with `device_code` 4).

## CHANGED (method 8, settings-device): two more keys

| key | `value` | owning feature (service) | answered |
|---|---|---|---|
| `clock.h12` | bool | none: keyboard-wide; the `time` feature acknowledges (README "On the computer" R4) | `{"ok": true}` (`clock_changed_h12_rsp`); a service before this contract: ERR 4 (`settings_device_changed_unknown_key_err`), the keyboard keeps its value and shows nothing |
| `power.unlinked_off_s` | uint, as SET | as above | as above |

`clock_changed_h12_req` (`true`), `clock_changed_unlinked_off_req` (`0`, "Never"). Delivery, slots, retries and the
no-computer rule are settings-device's, unchanged. The acknowledger never refuses (`{"ok": false}` would make the
keyboard revert a value it owns).
