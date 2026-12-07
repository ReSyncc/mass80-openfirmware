# IPC: `devices.list`, `devices.select`, `devices.reboot`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types: `m80_ipc::api::devices` (`host/crates/m80-ipc/src/api/devices.rs`); served by `host/crates/m80d/src/features/devices/`.

| method | params | result |
|---|---|---|
| `devices.list` | — | `DevicesList` |
| `devices.select` | `{"device_id": text \| null}` | `{}` |
| `devices.reboot` | `{"mode": "normal" \| "safe" \| "bootloader"}` (default `"normal"`) | `{}` |

## `devices.list`

Enumerates serial ports (does not open them). Result:

| field | type | description |
|---|---|---|
| `endpoint` | string | configured `link.endpoint` (`"auto"`, `"tcp://…"`, …) |
| `usb_filter` | string | VID:PID used by `auto`, lowercase hex, e.g. `"303a:4001"` (`[link] usb_vid`/`usb_pid`) |
| `usb_product` | string or `null` | USB product string `auto` also requires (`[link] usb_product`, default `"MASS80 Screen (m80fw)"`); `null`: VID/PID only |
| `selected` | string or `null` | the keyboard chosen with `devices.select`, as stored in `[devices] device_id` (also when the endpoint is not `auto`, where it has no effect); `null`: any matching keyboard |
| `ports` | array of `SerialPortEntry` | |

`SerialPortEntry`: `path` (string), `vid`, `pid` (int or `null` for non-USB ports), `manufacturer`,
`product`, `serial_number` (string or `null`), `matches` (bool), `device_id` (string or `null`), `role` (string).

`role` (`docs/contracts/gaps1/README.md` "Row 32"):

| role | when |
|---|---|
| `keyboard` | `matches` is true |
| `chip_port` | VID `303a`, PID `1001`: the chip's USB-Serial-JTAG, present in **safe mode or flash mode** (also while a flashing tool runs); the two cannot be told apart from the port |
| `other` | anything else, also a keyboard running the stock firmware (`303a:4001` without m80fw's product string) |

The ports are enumerated, never opened (the chip's port is opened only by the user-run hardware tools). The reason
of a safe-mode start reaches the app only after the next normal start (`status.link.device.status`
`reset_reason`, `boot_count`). **Problem `devices.safe_mode`** ([`service.md`](service.md)): while the link is not
linked the service enumerates every 5 s and sets it while a `chip_port` and no `keyboard` port are listed; cleared
when linked or the chip's port is gone. Not set while a firmware update holds the link (its keyboard shows exactly
that between its restart into flash mode and the end of the update), and not watched with a `tcp://` endpoint.

`matches`: VID/PID equal the filter **and** the product string equals `usb_product` (when set). m80fw keeps
Espressif's generic TinyUSB VID/PID `303a:4001`, which the stock vendor firmware and any esp_tinyusb CDC device
share, so VID/PID alone would pick the wrong device; the chip's built-in USB-Serial-JTAG (`303a:1001`, console and
flashing) never matches. `auto` connects to a matching port (on macOS the `cu.*` callout device).

`device_id`: for a matching port whose serial number is m80fw's `M80-<12 hex digits>` (the chip's factory MAC),
those digits in lowercase — the same value HELLO reports as `device_id` (`status.link.device.device_id`), so two
keyboards can be told apart before one is opened; `null` otherwise.

Errors: `-32004` if enumeration fails.

## `devices.select`

Params `{"device_id": text | null}`: the device id (12 to 32 lowercase hex digits, as `SerialPortEntry.device_id`
and HELLO show it) of the keyboard the `auto` endpoint connects to; `null`: any matching keyboard (the default).
Result `{}`.

* Stored as `[devices] device_id = "<id>"` in config.toml, the devices feature's own section (absent = any
  keyboard; `null` removes the section; the rest of the file stays as it is).
* With a choice, every connection attempt opens only the matching port with that device id; while that keyboard is
  not attached the link waits (`last_error` `no USB serial device <filter> with id <id>`) and does not fall back to
  another keyboard.
* A call that changes the choice while the link is linked to a different keyboard ends that session; the next
  attempt follows at once (the minimum back-off). Choosing the keyboard already linked, or `null` while linked,
  changes no session.

Errors: `-32602` with `data` `{"key": "device_id", "reason": "endpoint"}` when the endpoint is not `auto`
(`tcp://`, `serial://`: there is no keyboard to choose); `-32602` with `data.key` `"device_id"` for a missing or bad
id; `-32004` the configuration could not be written (nothing changed). CLI: `m80ctl devices select <id>`,
`m80ctl devices select --any`.

```json
--> {"jsonrpc": "2.0", "id": 1, "method": "devices.select", "params": {"device_id": "0a0b0c0d0e0f"}}
<-- {"jsonrpc": "2.0", "id": 1, "result": {}}
```

## `devices.reboot`

Restarts the linked device (control.REBOOT, `docs/protocol/chan-0-control.md`) and returns once the device has
acknowledged it; the link supervisor then expects the restart and repeats the handshake (a new `boot_id`, a new
`generation`). Modes: `"normal"`; `"safe"` -- the device starts in safe mode (USB stays on the chip's
USB-Serial-JTAG for the flashing tool, no M80 Link: the link stays down until the device is started normally,
`docs/contracts/safemode`); `"bootloader"` -- flash mode: safe mode with the flash-mode screen and the USB-Serial-JTAG
on the connector, where the flashing tool's own reset reaches the chip's ROM downloader (no M80 Link either;
`docs/protocol/chan-0-control.md`). Errors: `-32602` for another mode, `-32000` not linked, `-32001` the device
refused. CLI: `m80ctl reboot [--mode normal|safe|bootloader]`.
