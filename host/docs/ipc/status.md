# IPC: `status` and the `link` topic (core)

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types: `m80_ipc::api::status` (`host/crates/m80-ipc/src/api/status.rs`); served by `host/crates/m80d/src/service.rs, ipc.rs`.

| method | params | result |
|---|---|---|
| `status` | — | `Status` |

## `status`

Never fails (works with or without a device). Result `Status`:

| field | type | description |
|---|---|---|
| `service` | `ServiceInfo` | the service process |
| `link` | `LinkStatus` | device link (same shape as the `link.state` notification) |
| `stats_stream` | `StatsStream` | STATS push settings as requested by the device |
| `last_stats` | `StatsSnapshot` \| `null` | last sample pushed to the device since the service started |

`ServiceInfo`: `version` (string), `pid` (int), `uptime_ms` (int), `ipc_path` (string),
`config_path` (string; the file may not exist — defaults are used then), `last_time_sync_ms` (int or `null`,
always present: the service's wall clock, Unix ms, when the device last answered a TIME_SET — after a handshake,
hourly, or `time.sync`; `null` before the first in this service run; kept across link loss. A TIME_SET the device
refuses does not count, and sets the problem `time.sync_refused` until the next one is answered or the session
ends; `docs/contracts/gaps1/README.md` "Rows 29 and 30"). The process members (`api_major`, `exe`, `started_by`,
`log_path`) and `problems`: [`service.md`](service.md).

`LinkStatus`:

| field | type | description |
|---|---|---|
| `state` | string | `"connecting"` (opening the transport), `"handshaking"` (HELLO in flight), `"linked"`, `"waiting"` (backing off before the next attempt), `"stopped"` (service shutting down) |
| `endpoint` | string | e.g. `"tcp://127.0.0.1:7880"`, `"serial:///dev/cu.usbmodem1101"`, `"auto (usb 303a:4001)"` |
| `generation` | int | device-session counter: increments on every successful handshake (reconnect or device reboot). `0` = never linked. While not linked it keeps the last value. |
| `attempt` | int, optional | consecutive attempt number while `connecting`/`waiting` |
| `retry_in_ms` | int, optional | delay before the next attempt while `waiting` (250 ms doubling up to 30 s) |
| `last_error` | string, optional | why the previous attempt/session ended, while `waiting` |
| `device` | `DeviceInfo`, optional | present only while `linked` |

`DeviceInfo`: `fw`, `fw_ver` (strings), `device_id` (lowercase hex, 12–32 chars), `proto` (int, 1),
`max_frame` (negotiated, int), `caps` (array of strings, e.g. `["stats","files","plugins"]`),
`linked_at_ms` (Unix ms), `boot_id` (int, optional — the device's boot id for this session; it
changes on every device restart; omitted if the firmware does not report one), `status`
(`DeviceStatus`, optional — omitted if the device does not answer INFO), `page` (string, optional — the
pager page the keyboard shows now: `"home"`, `"stats"`, `"settings"`, … as the device names it; a page's sub-pages
count as the page, and overlays such as the ambient clock or the display being off do not change it; omitted while
unknown: before the device answered, or with a firmware that does not know it).

`page` (`docs/contracts/gaps1/README.md` "Row 3"): after every handshake the service reads control GET `ui.page`; a
text answer sets the page, ERR 4 (a firmware without the key), any other error or no answer leaves it unknown. Every
PAGE_SHOWN `{"page"}` the device sends sets it; one that arrives after that GET was sent wins over the GET's answer.
The page is forgotten when the session ends, and every change of it sends a `link.state` notification.

`DeviceStatus` (refreshed every 10 s by the keepalive): `uptime_ms`, `heap_free`, `psram_free`,
`sd_total`, `sd_free` (bytes), `brightness` (0–100), and -- omitted if the firmware does not report them --
`boot_count` (consecutive boots that were not confirmed healthy, this one included until it is; the device enters
safe mode after 3 failed starts, `docs/contracts/safemode`), `reset_reason` (string: why the device last reset,
e.g. `"poweron"`, `"sw"`, `"panic"`, `"task_wdt"`, `"int_wdt"`, `"wdt"`, `"brownout"`, `"usb"`), `panel` (the M-Panel
trigger, `docs/contracts/hw-align`: `{"early": int|null, "late": int|null, "seen": int|null, "armed": bool}`; a
sample is the contacts byte, 255 = no M-Panel, null = not sampled yet, unstable or unreadable, or nothing stored) and
`pogo` (int: m80fw's raw contacts byte of this boot's early read), and `extra` (object): every other key of the
device's INFO, as JSON (byte strings as `{"$bytes": hex}`), so keys a newer firmware adds (e.g. a build id or build
profile) are shown without a service change; omitted when empty. m80fw puts its `fw_ver` there too. A `panel` or
`pogo` of another shape than the one above also lands in `extra` (it never makes INFO fail).

`StatsStream` and `StatsSnapshot`: see [`stats.md`](stats.md).

Example:

```json
{"jsonrpc":"2.0","id":1,"result":{
  "service":{"version":"0.1.0","pid":51515,"uptime_ms":2507,"ipc_path":"/Users/me/Library/Application Support/dev.m80.m80d/m80d.sock","config_path":"/Users/me/Library/Application Support/dev.m80.m80d/config.toml"},
  "link":{"state":"linked","endpoint":"tcp://127.0.0.1:7880","generation":1,
          "device":{"fw":"m80sim","fw_ver":"0.1.0","device_id":"5e1180000001","proto":1,"max_frame":4096,
                    "caps":["stats","files","plugins"],"linked_at_ms":1794528614558,"boot_id":2876449633,
                    "status":{"uptime_ms":836835,"heap_free":312000,"psram_free":29360128,"sd_total":8589934592,"sd_free":8589934592,"brightness":80,
                              "boot_count":0,"reset_reason":"poweron","panel":{"early":223,"late":null,"seen":null,"armed":false},"pogo":223}}},
  "stats_stream":{"active":true,"interval_ms":1000,"keys":null},
  "last_stats":{"cpu":584,"cpu_cores":[1000,1000,770,667],"cpu_mhz":3228,"cpu_temp":563,"mem_used":27958,"mem_total":32768,"net_up":1059,"net_down":1026,"ts":1794528616567}}}
```

Not linked:

```json
{"state":"waiting","endpoint":"auto (usb 303a:4001)","generation":0,"attempt":3,"retry_in_ms":1000,"last_error":"no USB serial device with VID:PID 303a:4001"}
```

## Topic `link`

| topic | method | params | when |
|---|---|---|---|
| `link` | `link.state` | `LinkStatus` (see `status`) | immediately after subscribing (current state), then on every state change (connecting → handshaking → linked → waiting → …) and every change of `device.page`. Rapid changes may be coalesced: you always get the latest state; a status equal to the last one sent is not sent again. |
