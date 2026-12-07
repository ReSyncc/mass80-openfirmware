# IPC: what the clock contract uses (service ↔ UI/CLI)

Part of the clock contract (`README.md`). **No new method, notification or topic.** JSON-RPC conventions:
`host/docs/IPC.md`. Examples: `fixtures/ipc_*.json` (`{"params", "result"}`; a notification file is its params).

| need | how (all built) | example |
|---|---|---|
| the keyboard's clock state, its last sync and its drift | `status` → `link.device.status.extra.clock` (INFO `clock`, passed through as INFO keys m80d does not model are) | `fixtures/ipc_status_clock.json` (the `link.device.status` part) |
| when the service last synced | `status` → `service.last_time_sync_ms` (gaps1 "Rows 29 and 30") | — |
| sync now | `time.sync` (unchanged; the service also syncs by R1–R3) | `host/docs/ipc/time.md` |
| read a keyboard-wide setting | `settings.get {"key": "clock.h12"}` / `{"key": "power.unlinked_off_s"}` | `fixtures/ipc_settings_get_h12.json` |
| change it | `settings.set {"key", "value"}`; a bad value is `-32001` with `device_code` 2 | `fixtures/ipc_settings_set_unlinked_off.json`, `fixtures/ipc_settings_set_unlinked_off_error.json` |
| learn of a change made on the keyboard | topic `settings_device`: one notification per answered report, outcome `ok` once the time feature's acknowledgers run (R4) | `fixtures/ipc_settings_device_notification_h12.json` |

* The CLI needs nothing new: `m80ctl settings get clock.h12`, `m80ctl settings set power.unlinked_off_s 900`,
  `m80ctl status`, `m80ctl time sync`.
* `settings_device.get` `keys` lists `clock.h12` and `power.unlinked_off_s` once the acknowledgers are registered.
* The activity history (gaps1 "Row 4") records such a report as kind `keyboard_setting` with the title
  "`<key>` changed on the keyboard" and, with outcome `ok`, the value in words; a better title per key is the
  activity lane's choice (open point).
* `time.sync`'s result is unchanged (`unix_ms`, `tz_min`, `tz`).
