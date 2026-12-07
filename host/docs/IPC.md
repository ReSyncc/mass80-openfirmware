# m80d IPC API (v1)

The `m80d` background service exposes a local **JSON-RPC 2.0** API for the desktop UI (Tauri), the
`m80ctl` CLI and scripts. The UI can be started and closed at any time; the service keeps the device
link, time sync and stats running regardless.

The types are defined once in Rust in `crates/m80-ipc/src/api/` (one module per namespace) and used
by both the server and the bundled client (`m80_ipc::Client`). A Tauri backend written in Rust can depend on the
`m80-ipc` crate directly and get these types and the client for free.

## 1. Endpoint

| platform | path |
|---|---|
| macOS | Unix domain socket `~/Library/Application Support/dev.m80.m80d/m80d.sock` (if that path is longer than 103 bytes — the `sun_path` limit — `/tmp/m80d-$USER.sock` is used instead) |
| Linux | Unix domain socket `$XDG_RUNTIME_DIR/m80d.sock`, else `/tmp/m80d-$USER/m80d.sock` |
| Windows | named pipe `\\.\pipe\m80d-%USERNAME%` (**untested**) |

Overrides, highest priority first: `m80d run --socket PATH` / config `[ipc] path` → environment
variable `M80D_SOCKET` → platform default. Clients should use the same rule
(`m80_ipc::paths::endpoint(None)` implements it). `status.service.ipc_path` reports the path in
use.

Access control: on Unix the socket is `0600` inside a `0700` directory created by the service, so only
the same user can connect. The Windows pipe rejects remote clients.

If nothing is listening, the service is not running (connection refused / file not found). The UI
should offer to start it (`m80d run`, or `m80d install` to register the login item).

## 2. Framing

* UTF-8 JSON, **one JSON value per line**, terminated by `\n`, in both directions.
* Maximum line length: 1 MiB. Longer lines get an `-32600` error and the connection is closed.
* Blank lines are ignored.

## 3. Conventions

* Requests: `{"jsonrpc":"2.0","id":<number|string>,"method":"...","params":{...}}`.
  `params` must be an **object** (or omitted / `null` for methods without parameters). Positional
  (array) params are rejected with `-32602`.
* A request without `id` is a notification: it is executed, but no response is sent (not even for
  errors).
* **Concurrency:** requests on one connection are executed concurrently, so a long `files.push` does
  not delay a `status` call. Responses can arrive **out of order** — always match by `id`.
  (`subscribe`/`unsubscribe` are applied in order with respect to each other.)
* **Batches** (a JSON array of requests) are executed sequentially and answered with one array
  containing the responses to the entries that had an `id`. An empty batch gets `-32600`.
* Results are always JSON objects. Unknown fields may be added in future versions: clients must
  ignore fields they do not know. Optional fields are either omitted or `null` as documented per
  type.
* Several clients may be connected at the same time; each has its own subscriptions.

## 4. Errors

Error responses: `{"jsonrpc":"2.0","id":<id or null>,"error":{"code":<int>,"message":"...","data":<optional>}}`

| code | name | when |
|---|---|---|
| -32700 | parse error | line is not valid JSON (`id` is `null`) |
| -32600 | invalid request | not a JSON-RPC 2.0 request object, wrong `jsonrpc` version, empty batch, line too long |
| -32601 | method not found | unknown `method` |
| -32602 | invalid params | missing/ill-typed params, params not an object, bad paths (relative local path, invalid device path), unknown topic |
| -32603 | internal error | unexpected service failure, or the device sent a malformed reply |
| -32000 | not linked | the operation needs the device and no device session is established |
| -32001 | device error | the device answered with an ERR frame; see `data` below |
| -32002 | timeout | the device did not answer (after the protocol's retries, ≈6 s) |
| -32003 | unsupported | the device does not advertise the needed capability (`files`, `plugins`), or is incompatible |
| -32004 | i/o error | local file-system error (file to push unreadable, plugin store not writable, ...) |
| -32005 | invalid package | plugin package directory failed validation (manifest, missing files, symlinks, limits) |
| -32006 | link lost | the link dropped while the operation was running (e.g. device unplugged mid-transfer) |

`-32001` carries the device's error:

```json
{"code": -32001,
 "message": "device error: brightness must be an integer 0-100 (bad payload (2))",
 "data": {"device_code": 2, "device_error": "bad payload", "device_msg": "brightness must be an integer 0-100"}}
```

`device_code` is the protocol error code (PROTOCOL.md): 1 unknown method, 2 bad payload, 3 busy,
4 not found, 5 denied, 6 no space, 7 internal, 8 unsupported (other numbers may appear in future
firmware). `device_error` is its name (`"unknown error"` for unknown codes).

`message` strings are for humans/logs; do not parse them.

## 5. Methods and topics

Each namespace is documented in its own file under [`ipc/`](ipc/) (`ipc/<namespace>.md`), next to its
types in `crates/m80-ipc/src/api/<namespace>.rs` and its implementation, a feature in
`crates/m80d/src/features/<namespace>/` (`docs/EXTENDING.md`). A feature adds a file there; this index
needs no edit (the directory is authoritative).

| namespace | methods | topics (notification method) | doc |
|---|---|---|---|
| core | `status` | `link` (`link.state`) | [`ipc/status.md`](ipc/status.md) |
| core | `subscribe`, `unsubscribe` | — | below |
| devices | `devices.list`, `devices.reboot` | — | [`ipc/devices.md`](ipc/devices.md) |
| time | `time.sync` | — | [`ipc/time.md`](ipc/time.md) |
| settings | `settings.get`, `settings.set` | — | [`ipc/settings.md`](ipc/settings.md) |
| files | `files.list`, `files.stat`, `files.mkdir`, `files.delete`, `files.push`, `files.pull`, `files.cancel`, `files.transfers`, `files.clear_finished`, `files.rename` | `transfers` (`transfers`) | [`ipc/files.md`](ipc/files.md) |
| plugins | `plugins.list`, `plugins.install`, `plugins.enable`, `plugins.disable`, `plugins.uninstall` | — | [`ipc/plugins.md`](ipc/plugins.md) |
| stats | `stats.layout.get`, `stats.layout.set` (and fields of `status`) | `stats` (`stats`) | [`ipc/stats.md`](ipc/stats.md) |
| log | — | `log` (`device.log`) | [`ipc/log.md`](ipc/log.md) |
| power | `power.get`, `power.set_policy`, `power.override`, `power.history`, `power.refresh` | `power` (`power`) | [`ipc/power.md`](ipc/power.md) |
| profile | `profile.get`, `profile.rename`, `profile.export`, `profile.import`, `profile.forget_on_device` | `profile` (`profile`) | [`ipc/profile.md`](ipc/profile.md) |
| settings_device | `settings_device.get` | `settings_device` (`settings_device`) | [`ipc/settings_device.md`](ipc/settings_device.md) |
| theme | `theme.list`, `theme.get`, `theme.set`, `theme.import`, `theme.export`, `theme.delete`, `theme.validate`, `theme.save` | `theme` (`theme`) | [`ipc/theme.md`](ipc/theme.md) |

Method names are `<namespace>.<verb>`; a feature's notification topic is normally its namespace
name. Unknown methods get `-32601`.

The device's INFO reaches clients as `status` → `link.device.status` ([`ipc/status.md`](ipc/status.md)): the keys
the service knows typed (including hw-align's `panel` and m80fw's `pogo`), and every other INFO key passed through
as JSON in `extra`, so a firmware that adds a key (e.g. a build id) needs no service change to show it.

### `subscribe` / `unsubscribe`

Params `{"topics": [Topic]}` with `Topic` any registered topic (`"link"`, `"stats"`, `"log"`, `"transfers"`, plus those of features: `"power"`, `"profile"`, `"settings_device"`, `"theme"`; see the table above).
Result `{"topics": [...]}`: the connection's topics afterwards, sorted (registration order: `link`, `stats`, `log`, `transfers`, then feature topics). Subscribing twice is
harmless. The `subscribe` response is always sent **before** the first notification of a newly
added topic. Unknown topics → `-32602`.

## 6. Notifications (server → client)

`{"jsonrpc":"2.0","method":"<name>","params":{...}}` — no `id`. Each topic, its notification method,
params and timing are documented with its namespace (table in section 5).

Delivery: notifications are queued per connection (256 lines). A client that does not read its
socket fast enough **loses notifications** (never responses). Treat `stats` and `link.state` as
"latest value" streams, and re-query `status` after reconnecting to the service.

Detecting a device reboot or reconnect: watch `generation` in `link.state`. A new generation means a
new device session (the service has already re-sent HELLO and TIME_SET; device-side state such as
the stats subscription starts from defaults). `device.boot_id` tells a device restart (new value)
from a reconnect to the same boot (same value).
## 7. Example session

```
→ {"jsonrpc":"2.0","id":9,"method":"subscribe","params":{"topics":["link","stats","transfers"]}}
← {"jsonrpc":"2.0","id":9,"result":{"topics":["link","stats","transfers"]}}
← {"jsonrpc":"2.0","method":"link.state","params":{"state":"linked","endpoint":"tcp://127.0.0.1:7880","generation":1,"device":{...}}}
→ {"jsonrpc":"2.0","id":8,"method":"files.push","params":{"local":"/Users/me/a.txt","remote":"/a.txt"}}
← {"jsonrpc":"2.0","id":8,"result":{"xfer_id":1}}
← {"jsonrpc":"2.0","method":"transfers","params":{"xfer_id":1,"dir":"push","local":"/Users/me/a.txt","remote":"/a.txt","bytes":0,"total":3,"state":"queued"}}
← {"jsonrpc":"2.0","method":"transfers","params":{"xfer_id":1,"dir":"push","local":"/Users/me/a.txt","remote":"/a.txt","bytes":0,"total":3,"state":"running"}}
← {"jsonrpc":"2.0","method":"transfers","params":{"xfer_id":1,"dir":"push","local":"/Users/me/a.txt","remote":"/a.txt","bytes":3,"total":3,"state":"done"}}
← {"jsonrpc":"2.0","method":"stats","params":{"cpu":547,"cpu_cores":[1000,1000,687,586],"cpu_mhz":3228,"cpu_temp":563,"mem_used":28165,"mem_total":32768,"net_up":26872,"net_down":45418,"ts":1794528617567}}
→ {"jsonrpc":"2.0","id":10,"method":"nope"}
← {"jsonrpc":"2.0","id":10,"error":{"code":-32601,"message":"unknown method \"nope\""}}
```

(Note the interleaving: a `transfers` notification for an `xfer_id` may arrive before the
`files.push` response that returns it; subscribe first and match on `xfer_id`.)

Quick manual test from a shell (macOS/Linux):

```sh
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"status"}' | nc -U "$HOME/Library/Application Support/dev.m80.m80d/m80d.sock"
```

## 8. Not (yet) in the API

* Service configuration read/write (edit `config.toml` and restart the service; `m80d print-config`
  shows the effective config).
* Device REBOOT, file READ/LIST/STAT/DELETE, dynamic plugin channels: implemented in the protocol
  library and the simulator, not exposed over IPC yet.
* Keyboard management (protocol channel 4 / VIA raw HID): reserved; would be a `keyboard.*`
  namespace.
* Stopping the service over IPC.
