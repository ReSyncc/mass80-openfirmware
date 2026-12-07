# Architecture

Clean break from the vendor firmware: our own UI, theming, wallpapers, plugin system and computer-side
software. The vendor image is kept only as a hardware reference and as an emulator regression target.

```
  ┌──────────────── computer ────────────────┐            ┌────────── keyboard screen module ──────────┐
  │  Tauri UI  ──JSON-RPC (socket/pipe)──┐   │            │  m80fw (ESP-IDF v5.5.1, C, LVGL 9)         │
  │  m80ctl CLI ─────────────────────────┤   │  M80 Link  │   ui: home, stats, plugin surfaces         │
  │                                      ▼   │  (USB CDC) │   services: control/system/files/plugins   │
  │  m80d service (Rust, always running)  ◄──┼────────────┼─► m80link (COBS + CRC + CBOR frames)       │
  │   link · time sync · stats · files       │            │   plugin runtime (WASM, device half)       │
  │   plugin host (WASM, computer half)      │            │   board: DSI/ST7701, touch, SD, backlight  │
  │   [later] keyboard mgmt via VIA raw HID ─┼── HID ──►  separate key-matrix controller (not ours yet)│
  └──────────────────────────────────────────┘            └────────────────────────────────────────────┘
```

## Decisions

| Area | Decision | Why |
|---|---|---|
| Firmware language | C on ESP-IDF v5.5.1 + LVGL 9 | first-class drivers for every peripheral; matches what the emulator is proven to run |
| Link | `docs/protocol/` (index `docs/PROTOCOL.md`): COBS frames, CRC-16, CBOR payloads, channels | resync after errors, per-plugin channels, forward compatible |
| Transport | USB CDC on hardware; UART1↔TCP in the emulator | same byte stream either way, so the real service talks to emulated firmware |
| Computer side | Rust workspace: `m80-proto`, `m80-link`, `m80-sim`, `m80d`, `m80ctl` | one always-on per-user service; UI is optional and disposable |
| UI | Tauri app over the service's JSON-RPC API (`host/docs/IPC.md`) | closing the window never interrupts the link |
| Plugins | WebAssembly on both sides, one package (`manifest.json`, `device.wasm`, `host.wasm`, assets); installed once on the keyboard for every computer, turned on and set up per computer in that computer's profile, computer half installed per computer (`docs/contracts/profiles/` "Plugins and profiles") | same language both halves, sandboxed, single install unit; the keyboard is shared, the choices are each computer's |
| Keyboard management | reserved channel 4 + a host-side module seam | key matrix/lighting live on another controller reached over VIA HID; added later |

## Firmware versions

* **Scheme** `MAJOR.MINOR.PATCH`. PATCH goes up for every image flashed to the keyboard that only fixes things; MINOR
  for every image that adds features (a wave); MAJOR stays 0 until the owner calls a release 1.0. So far: 0.1.0, the
  first image on the keyboard (tag `flash-1`); 0.1.1, the hardware-fix image (tag `fw-0.1.1`: safe mode's USB
  re-attach, flash mode, the finger-hold window); 0.2.0, wave 2 (profiles, themes, the Settings page with Enter flash
  mode, the start-up screen) on top of 0.1.1's safe mode and flash mode, released into `releases/firmware/0.2.0/`;
  0.3.0 (Quick Actions, the Home background, the kept clock), released into `releases/firmware/0.3.0/`; 0.4.0 (brightness in the power
  policy, the screen's timer without a computer, file rename, the Stats page's design), released into
  `releases/firmware/0.4.0/` and installed on the tested keyboard.
* **One source**: `set(PROJECT_VER "…")` in `firmware/CMakeLists.txt`. ESP-IDF puts it in the app descriptor, and
  everything that shows or reports the version reads it from there (`esp_app_get_description()->version`):
  `services_fw_version()` (HELLO and INFO `fw_ver`, the first start-up line `m80fw: version <v>, build <id>`), the
  start-up screen, the safe-mode and flash-mode screens (`M80FW <v>`), Settings → About (Firmware). The emulator
  tests compare with the same line (`tests/m80fw_util.py` `FW_VERSION`), so a bump is that one line and no test edit;
  the hardware tools' table of the firmware's words (`tools/hw/hw_fwlog.py` `PROJECT_VER`) names it too, and
  `tests/tools_hw/test_fwlog.py` fails until it agrees. Goldens that show the version are retaken.
* **Builds** within a version are told apart by the build id, `<first 16 hex digits of the ELF SHA-256>-<profile>`
  (`services_build()`; profile `emu`, `hw` or `test`): HELLO and INFO `build`, the first start-up line, About (Build:
  its first 8 characters and the profile), and `tools/hw/preflight.sh`, which computes it from the image before it is
  flashed together with the image's version. About also shows Built, the app descriptor's build date and time (when
  ESP-IDF compiled `esp_app_desc.c`, in the build container's clock, UTC: a version bump or a clean build renews it, an
  incremental build may keep an earlier one).
* **Tags**: every image flashed to the keyboard is tagged `flash-<n>` (the n-th flash) and `fw-<version>`. Bump the
  version before flashing a new image, so one `fw-` tag never names two different images.

## Testing strategy (regressions are caught at five levels)

1. **Protocol conformance** — `docs/protocol/vectors/*.json` golden frames (one file per channel, plus a feature
   contract's `fixtures/vectors.json`); the Python reference, the C codec
   and the Rust crate must all reproduce them byte-for-byte (vectors are only ever appended; the C HELLO codec and
   the Rust typed messages are checked against the clarification vectors too).
2. **Unit / property tests** — C host tests under ASan/UBSan (`firmware/test/host`), Rust unit + proptest.
3. **Component integration without hardware** — `m80d` against `m80-sim` (fault injection, reconnects,
   file transfer, IPC API), fast and deterministic.
4. **Whole-firmware emulation** — the real firmware binary in `emu/` (deterministic dual-core ESP32-P4):
   boot, rendering (golden screenshots), touch, link traffic. The stock vendor image stays in this suite
   so emulator changes cannot silently break fidelity.
5. **Cross-stack** — `tests/crossstack/` (one `test_<feature>.py` per feature): the real `m80d` binary connected to emulated `m80fw` over the TCP link
   port, driven through `m80ctl` / the IPC socket: handshake + session identity, time + POSIX TZ, stats to the
   screen, brightness to the backlight PWM, display power (policy, sleep/awake overrides down to the panel's DCS
   commands), a 1 MiB file push/pull with a lost reply, garbage on the stream, service crash/restart, firmware
   restart behind a live connection (`boot_id`) and on a new connection. The emulator is pumped at wall-clock pace
   by a background thread; the session holds the device lit and still (long-timer policy + `awake` override)
   because the device now sleeps and moves its frame on its own; ~3 min.

`tools/test-all.sh` runs every suite in `tools/test.d/` and prints a summary table (`--quick`: levels 1-3 and the UI
unit tests, ~1 min; `--lane firmware|service|ui|protocol|crossstack`: one lane); nothing
merges with a red suite.

## Extension seams

Features are built in parallel, one branch per lane, against a contract (`docs/contracts/`). Each subsystem
discovers or registers features so a feature adds files in its own directories: firmware components
self-register channels, settings keys, screens and hooks; `m80d` features implement one `Feature` trait; the UI
discovers `src/features/*/`; protocol docs and golden vectors are one file per channel. The remaining shared
edits are one registry line per Rust crate, merged with git's union driver. Details: `docs/EXTENDING.md`;
scaffold: `tools/new-feature.sh`.

## Workstreams

| # | Stream | Area | Status |
|---|---|---|---|
| 1 | Firmware skeleton, link, home + stats screens, emulator UART/TCP link, emulator tests | firmware, tests | milestone 1 done (emulator only); conforms to the v1 clarifications; wave 1: files channel on the SD card, USB CDC transport fixes |
| 2 | Rust protocol crate, link layer, simulator, service, CLI, IPC spec | service | done; conforms to the v1 clarifications |
| 3 | Tauri UI against `host/docs/IPC.md` (status, stats, settings, plugins, files) | app | in progress (`host/ui/`); wave 1: file browser, display sleep page |
| 4 | Cross-stack tests: `m80d` ↔ emulated firmware; CI wiring | tests | done: `tests/crossstack/`, `tools/test-all.sh` (no CI service configured yet) |
| 5 | Plugin system: package format, device WASM runtime + drawing API, host WASM runtime | firmware, service | design next |
| 6 | Theming + wallpaper system, visual design pass | firmware, app | after 1 |
| 7 | Hardware bring-up prep: vendor bootloader/partition table, flash-dump procedure, USB CDC emulation | firmware, tools | USB CDC emulation done (the hardware build links over it in the emulator, `tests/test_usb_*.py`); the rest open |
| 8 | Keyboard management (VIA HID) | — | deferred |
| 9 | Multi-computer profiles (KVM): `host_id`, per-host cache on SD, profile sync — `docs/DESIGN-profiles-and-deck.md`, contract `docs/contracts/profiles/` | firmware, service, app | wave 2 (with theming and keyboard settings): contract written; HELLO `host_id`/`host_name` plumbing done on both sides (m80d persists its id), profile logic not started |
| 11 | Display sleep: channel 6, device power state machine, host idle detection — `docs/DESIGN-sleep.md` | firmware, service | wave 1 landed: device state machine + screen protection, macOS/Windows idle sources (Windows untested), UI; contract `docs/contracts/power/` (firmware decisions listed there) |
| 12 | File transfer end to end: device channel 2, queued push/pull + browse over IPC, UI file browser — `docs/contracts/files/` | firmware, service, app | wave 1 landed (emulator + simulator); host and device share one path-rule table |
| 13 | GPU statistics in STATS — `docs/contracts/gpu-stats/` | service | wave 1 landed: macOS (Apple Silicon, Intel), Windows (untested) |
| 10 | Deck screen: channel 5, icon cache, host action engine + plugin actions, UI editor + icon library | firmware, service, app | designed; after 9 |
