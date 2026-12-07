Example payloads for `settings_device` as JSON; every lane's tests load these files, relative to the repo root.

Wire (`{"chan": 0, "kind", "method": 8, "payload"}`; the byte-exact frames are in `vectors.json`, generated from
`vectors.py` by `python tools/m80link.py`, names `settings_device_*`, append only):

| file | message |
|---|---|
| `changed_theme.json` | CHANGED: the theme `paper` was picked on the keyboard |
| `changed_awake.json`, `changed_sleep.json`, `changed_none.json` | CHANGED of `power.override`: Keep awake on (an hour left), Sleep now, Keep awake off |
| `changed_brightness.json` | CHANGED: brightness 55 % (released) |
| `answer_ok.json` | applied |
| `answer_rejected.json` | refused by the owning feature, with the reason for the toast |
| `answer_unknown_key.json` | ERR 4: no feature owns the key (brightness in v1) |
| `answer_old_service.json` | ERR 1: a service without this contract |

IPC (`{"params": object | null, "result": object}`; the notification file is the params of one notification):

| file | content |
|---|---|
| `ipc_settings_device_get.json` | `settings_device.get` after three reports: `paper` applied, `sunset` refused, brightness unowned |
| `ipc_settings_device_notification.json` | the notification for the refused `sunset` report |

`t_ms` values are wall-clock times and are compared loosely by the tests.
