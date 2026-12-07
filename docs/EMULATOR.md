# m80emu: the emulator

`emu/` is **m80emu**, an ESP32-P4 emulator written in Python. It boots the unmodified stock image and m80fw,
which lets the firmware, the host service and the UI be tested without a keyboard. It is not a general-purpose
ESP32-P4 emulator: it models what these two firmwares touch.

For the quick start (set-up, first run) see the root [README](../README.md). The stock image and the SD card contents
are vendor files that are not in this repository: you supply your own (see "Vendor files" in the README).

## How it works

Unicorn executes the RV32 code of both cores (two engines over shared memory, round-robin in fixed
instruction quanta, so runs are reproducible). Espressif's published ROM ELF supplies the mask-ROM code.
Peripherals are Python models under `emu/periph/`: CLIC + interrupt matrix, systimer, MSPI flash + MMU,
HEX PSRAM, GPIO, I2C + FT5x06, SDMMC + SD card, DW-GDMA + DSI host + ST7701 panel, 2D-DMA, UART (console;
UART1 with RX FIFO + interrupts as the host-link pipe), LEDC duty latch, USB OTG (DWC2 device mode, FS + HS cores)
with a virtual USB host that enumerates the device and exposes CDC-ACM as the host-link pipe. Instructions
Unicorn cannot run faithfully (CLIC CSRs, `mret`, `wfi`, lazy-FPU traps) are patched into traps and
emulated. The firmware's PMP (memory protection) is Unicorn's own, checked when a 4 KB TLB page is refilled; a fetch
refused only because of that page granularity is judged as the chip judges it and allowed, and real access faults
keep their cause (`re/FINDINGS.md` section 5.1). See the header comment in `emu/machine.py`.

## Running it

```sh
.venv/bin/python tools/mksdcard.py sdcard build/sdcard.img 512   # SD image from ./sdcard
.venv/bin/python emu/gui.py                                      # stock image, interactive window: mouse = finger
.venv/bin/python emu/run.py --wall 20                            # stock image, headless, saves build/frame.png

.venv/bin/python emu/gui.py --fw firmware/build/m80fw.bin                   # m80fw, window
.venv/bin/python emu/gui.py --fw firmware/build/m80fw.bin --link-port 5580  # + host link on tcp://127.0.0.1:5580
.venv/bin/python emu/run.py --fw firmware/build/m80fw.bin --wall 30 --link-port 5580   # headless
```

`firmware/build/m80fw.bin` comes from `firmware/build.sh` (Docker; see [FIRMWARE.md](FIRMWARE.md)).

Scripted use:

```python
from emu.harness import Mass80
kb = Mass80().boot()
kb.tap(240, 240).run_ms(500).screenshot('build/after_tap.png')
```

## The host link in the emulator

With `--link-port`, the emulated host link (UART1, or USB CDC-ACM for the `hw` build, `--link auto|uart|usb`) is
bridged to TCP so a host service can connect (one client at a time; runs with a live TCP peer are not
deterministic). From Python:

```python
import socket, sys; sys.path.insert(0, 'tools'); import m80link
s = socket.create_connection(('127.0.0.1', 5580))
s.sendall(m80link.encode(m80link.CH_CONTROL, m80link.REQ, 1, 1, {'proto': 1, 'host': 'me', 'host_ver': '0', 'max_frame': 4096}))
print(m80link.Deframer().feed(s.recv(4096)))          # HELLO response
```

In tests the same link is an in-process pipe: `Mass80(fw).boot()` then `kb.link_request(chan, method, payload)`,
`kb.link_event(...)`, `kb.link_get(key)`, `kb.link_set(key, value)`, `kb.link_send(raw_bytes)` (`emu/harness.py`).
`m80d` connects to the bridge with `m80d run --endpoint tcp://127.0.0.1:5580` (`host/README.md`).

The emulator does not model a chip reset, so REBOOT is only checked up to the restart request.

## Tests that use it

```sh
.venv/bin/python -m pytest tests -q --ignore=tests/crossstack   # stock + custom firmware, the emulator suite
.venv/bin/python -m pytest tests/crossstack -v                   # real m80d <-> emulated m80fw
M80_UPDATE_GOLDEN=1 .venv/bin/python -m pytest tests/test_m80fw_ui.py   # accept new UI screenshots
```

The emulator suite takes about 3 hours. The cross-stack suite takes about 40 minutes. Custom-firmware tests
(`tests/test_m80fw_*.py`) are skipped when `firmware/build/m80fw.bin` is missing, the USB tests
(`tests/test_usb_*.py`) when `firmware/build-hw/m80fw.bin` is, and the safe-mode crash tests when
`firmware/build-test/m80fw.bin` is. Tests that need the stock image or the vendor SD contents skip when those files are
absent. Golden screenshots live in `tests/golden/`; a mismatch writes the actual frame and a diff to
`build/golden-failures/`. Stock-UI goldens (`tests/golden/stock_*.png`) are created locally on the first run and
are not committed.

`tests/crossstack/` boots the firmware (no SD image) with the TCP link bridge, builds and starts the real `m80d`
(private temp config/socket/lock/HOME, `tcp://` endpoint, `TZ` set to a POSIX rule) and drives it with `m80ctl`
and its JSON-RPC socket: handshake + session identity, time and POSIX TZ on the device, stats reaching the stats
screen, brightness -> LEDC duty, garbage on the TCP stream, `m80d` crash/restart, a firmware restart behind the
live TCP connection (detected by `boot_id` alone) and a new emulator machine on the same port. A background thread
pumps the emulator at wall-clock pace (the idle firmware runs 2-3x faster than real time); every wait is a bounded
poll that prints both sides' logs on failure. Skipped when the firmware binary or cargo is missing.
