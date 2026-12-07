# Channel 6 "power" (device ↔ service)

| method | name | dir | kind | payload |
|---|---|---|---|---|
| 1 | USER_STATE | host→dev | EVT | `{"state": "active"\|"idle"\|"display_off"\|"locked"\|"suspending", "idle_s": uint}` |
| 2 | POLICY_SET | host→dev | REQ | policy map (below) → `{}`; unknown keys ignored, out-of-range values → ERR 2 naming the key |
| 3 | POLICY_GET | host→dev | REQ | — → policy map as currently applied |
| 4 | DISPLAY | dev→host | EVT | `{"state": "on"\|"dim"\|"off"\|"ambient", "why": text, "t_ms": uint}` on every transition |
| 5 | OVERRIDE | host→dev | REQ | `{"mode": "awake"\|"sleep"\|"none", "for_s": uint?}` → `{}` |
| 6 | HISTORY | host→dev | REQ | — → `{"events": [{"state", "why", "t_ms"}]}` (last 32 transitions, newest first) |
| 7 | REFRESH | host→dev | REQ | — → {} (one refresh pass; ERR 3 "display not on" unless ON, ERR 3 "busy" while a pass runs) |

Policy map keys: `dim_after_s` (5–86400), `off_after_s` (≥ `dim_after_s`, ≤ 86400), `dim_level` (1–100),
`on_lock` ("off"|"dim"|"stay"), `wake_on_touch` (bool), `touch_awake_s` (5–3600), `always_on_clock` (bool),
`pixel_shift` (bool), `static_limit_s` (60–86400).

`brightness` (0–100, optional: the user's backlight level, as control `brightness`; held
back while a keyboard `brightness` report is pending; not stored in the policy blob; POLICY_GET always reports it)
— `docs/contracts/gaps1/` "Row 6".

`why` values: `boot`, `host_active`, `host_idle`, `host_display_off`, `host_locked`, `host_suspending`,
`touch`, `timer`, `usb_suspend`, `usb_resume`, `host_lost`, `override`, `static_watchdog`. (`host_lost` also for
the first transition after an override ended because contact was lost.)

An OVERRIDE ends at its `for_s`, by another OVERRIDE, after 90 s without any frame from the host, and at the next
HELLO (`README.md` "Overrides and lost contact"); the payload and the vectors are unchanged.

USER_STATE is re-sent at least every 30 s. HELLO capability string: `"power"`.
Fixtures: `fixtures/user_state_*.json`, `policy_default.json`, `display_evt_*.json` — each
`{"chan": 6, "kind", "method", "payload": {...}}`.
