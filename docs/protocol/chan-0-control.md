# Channel 0: control

Handshake, liveness, time, device info, reboot, settings, channel management. Framing and shared rules:
[`README.md`](README.md). Golden frames: [`vectors/control.json`](vectors/control.json).

| method | name | dir | request | response |
|---|---|---|---|---|
| 1 | HELLO | host→dev | `{"proto": 1, "host": text, "host_ver": text, "max_frame": uint}` | `{"proto": 1, "fw": text, "fw_ver": text, "device_id": bytes(6..16), "boot_id": uint, "max_frame": uint, "caps": [text], "build": text?}` |
| 2 | PING | both | any item | same item echoed |
| 3 | TIME_SET | host→dev | `{"unix_ms": uint, "tz_min": int, "tz": text?}` | `{}` |
| 4 | INFO | host→dev | — | `{"boot_id": uint, "uptime_ms": uint, "heap_free": uint, "psram_free": uint, "sd_total": uint, "sd_free": uint, "brightness": uint, "boot_count": uint, "reset_reason": text, "panel": {"early": uint\|null, "late": uint\|null, "seen": uint\|null, "armed": bool}, "build": text?}` |
| 5 | REBOOT | host→dev | `{"mode": "normal" \| "safe" \| "bootloader"}` | `{}` then reboot |
| 6 | SET | host→dev | `{"key": text, "value": any}` (settings, e.g. `"brightness"`: 0–100) | `{}` |
| 7 | GET | host→dev | `{"key": text}` | `{"value": any}` |
| 8 | CHANGED | dev→host | `{"key": text, "value": any}` (a setting changed on the keyboard) | `{"ok": true}` \| `{"ok": false, "reason": text}` — specified by [`docs/contracts/settings-device/channel.md`](../contracts/settings-device/channel.md) (built on both sides since the wave-2 integration); a host without it answers ERR 1 |
| 9 | PAGE_SHOWN | dev→host EVT | `{"page": text}` (the pager page shown now changed) | — |
| 16 | OPEN | both | `{"plugin": text}` | `{"chan": uint}` |
| 17 | CLOSE | both | `{"chan": uint}` | `{}` |

`caps` advertises optional features, e.g. `"files"`, `"plugins"`, `"wasm"`, `"stats"`.

REBOOT modes and the INFO keys `boot_count` / `reset_reason` come from the safe-mode contract
(`docs/contracts/safemode`): `"safe"` restarts into safe mode for one boot (USB stays on the chip's USB-Serial-JTAG
for the flashing tool, no M80 Link), `"bootloader"` restarts into flash mode: safe mode with the flash-mode screen, the
USB-Serial-JTAG on the connector, waiting for the flashing tool's own reset into the ROM downloader (no M80 Link
either; m80fw 0.1.0 set the force-download flag instead, which a CPU reset ignores on the ESP32-P4);
an unknown mode is ERR 2. `boot_count` is the number of consecutive boots that were not confirmed healthy (m80fw: 30 s
of running), this one included until it is; `reset_reason` says why the device last reset (`"poweron"`, `"sw"`,
`"panic"`, `"task_wdt"`, `"int_wdt"`, `"wdt"`, `"brownout"`, `"usb"`, ...). Hosts ignore both if absent.
The optional INFO key `panel` comes from the hardware-alignment contract (`docs/contracts/hw-align`, "M-Panel
trigger"): the M-Panel contacts as sampled early in this boot (`early`) and again when the boot was confirmed (`late`),
the panel id stored by an earlier confirmed boot (`seen`), and whether the safe-mode panel trigger is armed (`armed`:
`seen` exists and is not 0xFF). A sample is a byte, bit n = contact n, 0xFF = no M-Panel; `null` = not sampled (yet),
unstable or unreadable, or nothing stored. Additive: hosts ignore it if absent. m80fw also sends the extras `fw_ver`
and `pogo` (the raw contacts byte of the early sample). Hosts must accept INFO keys they do not know; m80d passes
them through to IPC `status` (`link.device.status.extra`), and a `panel` or `pogo` of another shape lands there too
instead of failing INFO. Its diagnostic companions are
`SET dbg.safemode_panel {"forget": true}` (erase the stored id, disarming the trigger) and `GET` / `SET
dbg.panel_sleep {"on": bool}` (the display-off path also sends DCS display off + sleep in; default off, not persisted).
The optional key `build` (HELLO response and INFO) says which image runs: `"<h>-<profile>"`, where `h` is the first 16
lowercase hex digits of the ELF SHA-256 that esptool writes into the image's app descriptor (`esp_app_desc_t`
`app_elf_sha256`, offset 144 of the descriptor -- tools read the same value from an image file) and `profile` the
firmware's build profile (m80fw: `emu`, `hw` or `test`), e.g. `"5e2ef88e1234abcd-hw"`. Equal `build` = the same build;
`fw_ver` cannot tell builds apart (m80fw reports a fixed version). m80fw prints the same text in its first start-up
line (`m80fw: version 0.1.0, build 5e2ef88e1234abcd-hw`). Additive: hosts ignore it if absent. Golden frames:
`hello_rsp_build`, `info_rsp_build` in [`vectors/diag.json`](vectors/diag.json). The device's log reaches the host
on channel 255 ([`chan-255-log.md`](chan-255-log.md)); its level filter is `GET` / `SET dbg.log {"level": 0..5}`.
The host sends HELLO after opening the port, after a REBOOT, and whenever a HELLO response or INFO shows a
`boot_id` different from the session's. The host sends TIME_SET after every successful HELLO and then hourly.

Settings key `ui.page` (GET only; SET → ERR 4): the `.name` of the pager page the keyboard shows now
(`home`, `stats`, `settings`, …; a page's sub-pages count as the page; overlays and the display being off do not
change it). The device sends PAGE_SHOWN `{"page"}` within 200 ms of a change while a session is live; hosts read
`ui.page` after the handshake (`docs/contracts/gaps1/`, "Row 3"; golden frames `gaps1_control_*` in that contract's
`fixtures/vectors.json`). A host without it ignores the EVT.

Settings keys (SET/GET) are owned by the features that define them; each feature documents its keys in its own
channel or contract file. Keys starting with `dbg.` are reserved (see below).

Dynamic channels (16–254) are per-plugin data channels opened with OPEN; `method` and payload on them are defined
by the plugin.

## v1 clarifications (normative)

* **Restart detection.** The HELLO response and INFO carry `"boot_id": uint` — a value the device picks at
  boot (random, or a counter persisted in NVS) and keeps until it restarts. The host re-handshakes whenever
  it observes a different `boot_id`, and after sending REBOOT. Hosts must not infer restarts from uptime.
* **Session identity.** HELLO requests may carry `"host_id": bytes(16)` (stable per computer install),
  `"host_name": text` and `"profile_rev": bytes(8)`; devices that do not know these keys ignore them.
* **Duplicate suppression.** A device's (chan, seq) reply cache is cleared when it processes a HELLO, so a
  new host session can never be answered from a previous session's cache. A retried REBOOT (same seq) is
  answered from the cache while the reboot is pending; it does not schedule a second reboot.
* **`tz`** is a POSIX TZ rule string (e.g. `MST7MDT,M3.2.0,M11.1.0`), not an IANA name. If absent or
  unparsable the device uses the fixed offset `tz_min` (minutes east of UTC).
* **`max_frame`** is `min(host, device)` and never below **256**; a side that cannot honour 256 fails the
  handshake. HELLO itself must fit in 256 bytes.
* **Settings keys** starting with `dbg.` are reserved for test/diagnostic builds and must not be relied on
  by products.
* **Dynamic channels:** the host allocates even ids (16, 18, … 254), the device odd ids (17, 19, … 253).
* **`boot_id`** fits in 32 bits; receivers accept any CBOR uint. A `host_id` that is not exactly 16 bytes is
  ignored (the session proceeds without one).
* A HELLO request asking for `max_frame` below 256 is treated as 256.
* **Dynamic channel ids** are chosen by the side that *answers* OPEN, from its own parity (host even,
  device odd).
