# m80fw: the firmware

`firmware/` is **m80fw**, a from-scratch ESP-IDF v5.5.1 firmware (C, LVGL 9) for the MASS 80 screen module. It
speaks the host protocol in [`docs/protocol/`](protocol/README.md) (M80 Link v1, including the "v1 clarifications").
Version 0.4.0 runs on the one real keyboard it has been tried on; the rest of the stack is also tested in the
[emulator](EMULATOR.md). The architecture and the decisions behind it: [ARCHITECTURE.md](ARCHITECTURE.md).

## Layout

```
firmware/
  main/main.c                 boot sequence; runs the registered init phases and wires the tick hooks
  cmake/m80_component.cmake   m80_component(): idf_component_register + WHOLE_ARCHIVE for self-registering components
  components/m80reg/          registry: channels (+ HELLO caps), GET/SET keys, init/tick/HELLO hooks (m80_reg.h)
  components/board/           BSP: all pins in include/board_pins.h; display (MIPI-DSI + ST7701 vendor init),
                              backlight (LEDC), touch (FT5x06, legacy I2C), SD (SDMMC + LDO), pogo mux
  components/m80link/         protocol: COBS, CRC16, CBOR (canonical), frame codec, deframer, dispatcher
                              (src/*.c, portable) + ESP glue and transports: UART (emulator) / USB CDC (hardware)
  components/services/        channel handlers: control, system (STATS), NVS settings, HELLO codec
  components/appstate/        thread-safe model shared by services (link task) and UI (LVGL task)
  components/ui/, ui_page/    LVGL 9 UI: pager of self-registered screens (UI_SCREEN, include/ui_screen.h),
                              page indicator and navigation strip
  components/<feature>/       one directory per feature (home, stats, deck, media, sound, theme, imaging, clock,
                              power, profile, files, settings_device, boot, safemode, protect)
  components/*/test_host/     each component's host unit tests (discovered by test/host)
  test/host/                  host test runner for the portable code (golden vectors, fuzz, ASan/UBSan)
  sdkconfig.defaults          documented build config (emulator profile, UART1 link)
  sdkconfig.hw                overlay for real hardware (USB CDC link)
  sdkconfig.test              overlay for the crash/hang test build
  partitions.csv              same layout as the vendor table: nvs 0x9000, app 0x10000, coredump 0x610000
```

A feature is one more directory under `components/` that registers its channel, settings keys, hooks and screens
itself; nothing else changes ([EXTENDING.md](EXTENDING.md), `tools/new-feature.sh`).

Third-party components (LVGL 9.2.2, esp_lvgl_port 2.7.0, esp_lcd_st7701 1.1.5, esp_lcd_touch_ft5x06 1.1.0,
esp_tinyusb 1.7.6, tinyusb 0.19) are taken from `ref/components`, the versions the stock image was matched against.

## Build

```sh
firmware/build.sh            # -> firmware/build/m80fw.bin   (emulator profile: host link on UART1)
firmware/build.sh hw         # -> firmware/build-hw/m80fw.bin (hardware profile: host link on USB CDC)
firmware/build.sh test       # -> firmware/build-test/m80fw.bin (hw profile + safe-mode crash/hang hooks; emulator tests only, never flash)
```

`firmware/build.sh` runs `idf.py` in the `espressif/idf:v5.5.1` Docker container through `tools/idf.sh` (sourcing
`export.sh`, which `tools/idf.sh` alone does not do). Any other arguments are passed to `idf.py`
(`firmware/build.sh menuconfig`, `size`, `fullclean`). Only the `hw` build is for a real keyboard.

## Installing on a keyboard

See the root [README](../README.md#install-on-a-real-keyboard) and, for the guarded procedure,
[FIRST-FLASH.md](FIRST-FLASH.md) and `tools/hw/README.md`. Releases are kept in
[`releases/firmware/`](../releases/README.md).

## Device debug keys

Used by the tests through `control.GET` (`dbg.*` is reserved for diagnostics by the protocol spec):
`dbg.screen` (`home`/`stats`; also settable with SET to switch screens), `dbg.clock`, `dbg.ui` (every text the UI
currently shows), `dbg.stats` (latest STATS + generation), `dbg.link` (linked, host, rx/tx/dropped frame counts,
`replayed` duplicate-cache hits, `boot_id`, `boot_count`), `dbg.time`, `dbg.backlight`.
Regular keys: `brightness` (0-100, persisted in NVS), `fw_ver`, `pogo`, `link.host_id` (16 bytes from the last
HELLO, or null), `link.host_name`. The full lists are in the per-feature contracts under
[`docs/contracts/`](contracts/README.md) and the channel documents under [`docs/protocol/`](protocol/README.md).

Protocol behaviour from the v1 clarifications: `boot_id` in the HELLO response and INFO (NVS boot counter in the
low 16 bits, hardware RNG in the high 16 -- the emulator's RNG reads 0, so a fresh emulated flash is boot id 1 and
runs stay deterministic); a small duplicate-reply cache (last 4 replies up to 160 bytes, 10 s) answers retried REQs
and is cleared by every HELLO; a retried or repeated REBOOT does not schedule a second restart; `tz` is applied as a
POSIX rule (quoted `<+0530>` names included), else `tz_min`; `max_frame` is clamped to at least 256; unknown
channels get ERR 1 `"unknown channel"`.

## Known gaps

Carried over from the first milestone's notes; not every item has been re-checked since.

* USB CDC transport: known issues are that bursts > 8 KB overflow the transport's RX buffer (data is dropped
  instead of NAKed), and the OTG11 core is not switched to the FSLS PHY the stock firmware uses (GPIO24/25).
* Display: no TE (GPIO17) synchronisation. Touch is polled (INT GPIO21 unused).
* GPIO20/22/27 were driven by stock for purposes first unknown; `docs/contracts/hw-align/README.md` records what
  the firmware does with them now.
* The WASM plugin runtime is not implemented: the service has the package model and the WASM host is a documented TODO (`host/README.md`).
