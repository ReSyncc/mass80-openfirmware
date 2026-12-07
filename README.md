# mass80-openfirmware

An open replacement firmware for the touchscreen module of the MW Keys MASS 80 keyboard, with the computer-side
software that goes with it and the reverse-engineering and emulation work it was built on. The firmware is called
**m80fw**; the background service is `m80d`, the command-line tool is `m80ctl`, and there is a desktop app.

> **Status and disclaimer**
>
> * This is an independent hobby project. It is not affiliated with, endorsed by or supported by MW Keys.
>   "MW Keys" and "MASS 80" are used only to say which hardware this is for.
> * Installing m80fw **replaces the firmware on the keyboard's touchscreen module**. You do it at your own risk, and
>   it may void your warranty. A bad write can leave the module unable to start the app. The tools here are written
>   to make that unlikely and to keep the chip's ROM download mode reachable, but they cannot promise it.
> * **Make a backup of the stock firmware first.** The tool is `tools/hw/backup.sh`, described in
>   [`tools/hw/README.md`](tools/hw/README.md) and as step 2 of [`docs/FIRST-FLASH.md`](docs/FIRST-FLASH.md). It reads
>   the whole flash twice and compares the two reads. `tools/hw/restore-stock.sh` writes a backup back.
> * It has been tried on **one keyboard**. Release 0.4.0 runs on it. Not everything has been checked on that
>   hardware (the navigation strip's swipe gesture is one item); the emulator and the unit tests stand in for the rest.
> * **macOS is the tested computer.** The service and the app have Windows code, but it has never been run on Windows.
>   Linux compiles and is untested (`host/README.md`).
> * The scripts under `tools/hw/` write to a real device. Run them yourself, at your own keyboard, after reading the
>   page that describes them.

## What it does today

On the keyboard (m80fw 0.4.0): a 480 x 480 touchscreen with pages you swipe between.

* **Home**: a large clock and date with the name of the connected computer, and optional widgets: now-playing media
  (title, artist, artwork, progress, previous / play-pause / next) and the computer's sound (volume, mute, microphone).
  Home can have a wallpaper or the current artwork behind it.
* **Stats**: CPU, GPU, memory and network figures sent by the computer.
* **Quick Actions**: a grid of tiles (3 x 3, 4 x 4 or 6 x 6, with folders and badges) that run actions on the computer.
* **Settings**: brightness, sleep now, keep awake, theme, keyboard settings, About, restart and flash mode.
* **Themes and wallpapers**: five themes (Graphite, Slate, Midnight, Ember, Paper); wallpapers and artwork are
  uploaded from the computer to the SD card.
* **Navigation**: a page indicator and a navigation strip that opens from the bottom edge, or by tapping the
  indicator on Home.
* **Display sleep**, a start-up screen, and a **safe mode** that keeps the way back to flash mode open if a build
  misbehaves.
* **Firmware updates from the computer**: `scripts/update.sh` installs a release from [`releases/`](releases/README.md),
  and the app has a firmware page that does the same through the service.

On the computer (`host/`): the `m80d` service keeps the USB link to the keyboard, sets its clock, sends the stats, media
and sound state, pushes files and runs Quick Actions. `m80ctl` is a command line over the service's local API. The
Tauri app (MASS80 Manager) shows the keyboard's state and has pages for appearance, stats, Quick Actions, display and
sleep, files, computers (profiles), plugins and the device and its firmware.

## Screenshots

The keyboard images are emulator renders of the real firmware (the test suite's reference images). The app images
are the desktop app with its demo data.

<table>
  <tr>
    <td align="center"><img src="docs/images/keyboard/home-clock.png" width="230" alt="Home: clock and date"><br><sub>Home: clock and date</sub></td>
    <td align="center"><img src="docs/images/keyboard/home-media.png" width="230" alt="Home: media and wallpaper"><br><sub>Home: media and wallpaper</sub></td>
    <td align="center"><img src="docs/images/keyboard/navigation-strip.png" width="230" alt="Navigation strip"><br><sub>Navigation strip</sub></td>
    <td align="center"><img src="docs/images/keyboard/quick-actions.png" width="230" alt="Quick Actions"><br><sub>Quick Actions</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/keyboard/stats.png" width="230" alt="Stats (Graphite)"><br><sub>Stats (Graphite)</sub></td>
    <td align="center"><img src="docs/images/keyboard/stats-paper.png" width="230" alt="Stats (Paper theme)"><br><sub>Stats (Paper theme)</sub></td>
    <td align="center"><img src="docs/images/keyboard/sound-slate.png" width="230" alt="Home: sound widget (Slate)"><br><sub>Home: sound widget (Slate)</sub></td>
    <td align="center"><img src="docs/images/keyboard/settings.png" width="230" alt="Settings"><br><sub>Settings</sub></td>
  </tr>
</table>

<p align="center"><img src="docs/images/app/overview.png" width="760" alt="Overview: the keyboard, the service and what the screen shows"><br><sub>Overview: the keyboard, the service and what the screen shows</sub></p>

<p align="center"><img src="docs/images/app/appearance-themes.png" width="760" alt="Appearance: themes and wallpapers"><br><sub>Appearance: themes and wallpapers</sub></p>

<p align="center"><img src="docs/images/app/quick-actions.png" width="760" alt="Quick Actions: arrange the buttons on the keyboard screen"><br><sub>Quick Actions: arrange the buttons on the keyboard screen</sub></p>

<p align="center"><img src="docs/images/app/stats.png" width="760" alt="Stats: live values and what the keyboard shows"><br><sub>Stats: live values and what the keyboard shows</sub></p>

<p align="center"><img src="docs/images/app/display-and-sleep.png" width="760" alt="Display and Sleep: brightness, dimming and screen protection"><br><sub>Display and Sleep: brightness, dimming and screen protection</sub></p>

<p align="center"><img src="docs/images/app/device.png" width="760" alt="Device: firmware, restarts and the service"><br><sub>Device: firmware, restarts and the service</sub></p>

## Requirements

* **Emulator and tests**: Python 3.12 or later with [uv](https://docs.astral.sh/uv/) (or any venv), and a Rust toolchain
  (stable 1.95 or later) for the host code. No hardware is needed.
* **Building the firmware**: Docker, for the `espressif/idf:v5.5.1` image. ESP-IDF is not installed on your machine.
* **The desktop app**: Node 20+ and npm, Rust, and Tauri 2's system prerequisites (on macOS, the Xcode command line
  tools).
* **Installing on a keyboard**: a MASS 80 with its screen module, a USB cable, and a Mac.

## Quick start: the emulator

```sh
uv venv .venv --python 3.12
uv pip install --python .venv/bin/python unicorn capstone pyelftools pillow numpy pygame pyfatfs "setuptools<81" pytest cbor2 esptool pyserial

firmware/build.sh                                                    # m80fw, emulator profile (Docker; the first build is slow)
.venv/bin/python emu/gui.py --fw firmware/build/m80fw.bin            # a window; the mouse is a finger
.venv/bin/python emu/run.py --fw firmware/build/m80fw.bin --wall 20  # headless, saves build/frame.png
tools/test-all.sh --quick                                            # about a minute, plus the first Rust build
```

`tools/test-all.sh --quick` runs the C host tests, the protocol vector check, Rust fmt, clippy and tests, the UI tests
and lint, and the hardware-tool tests (against a fake esptool). The full `tools/test-all.sh` adds the emulator suite
(about 3 hours) and the cross-stack suite, the real `m80d` against the emulated m80fw (about 40 minutes). A suite whose
tools are missing is reported as skipped, not failed. The lanes and the rules for contributions: [CONTRIBUTING.md](CONTRIBUTING.md).

How the emulator works, how to script it and how its host link is bridged to TCP: [`docs/EMULATOR.md`](docs/EMULATOR.md).

### Vendor files

The emulator can also boot the **stock** firmware, and some tests use it. The stock image and the stock SD card
contents belong to the vendor and are not in this repository (see the "vendor material" section of `.gitignore`).
To use that part, supply your own:

* `smartKeyboard_260302.bin` in the repository root: the stock application image the emulator looks for.
* Your keyboard's SD card contents in `sdcard/` (on the stock firmware, Settings -> Wallpaper/Theme -> "USB Mode"
  exposes the card as a USB drive), then `.venv/bin/python tools/mksdcard.py sdcard build/sdcard.img 512`. Without
  them the stock firmware boots but shows "Failed to load home layout".

Tests that need these files skip when they are absent. m80fw needs neither. `third_party/` holds Espressif's published
mask-ROM ELFs, which the emulator uses.

## Build the firmware

```sh
firmware/build.sh hw         # -> firmware/build-hw/m80fw.bin: the hardware profile (host link over USB CDC)
```

Plain `firmware/build.sh` makes the emulator profile (host link on UART1), which is not for a keyboard.
`firmware/build.sh test` adds crash and hang hooks for the emulator's safe-mode tests; never flash that one. More in
[`docs/FIRMWARE.md`](docs/FIRMWARE.md).

You do not have to build in order to install. The images that were checked and flashed are kept in
[`releases/firmware/`](releases/README.md) (0.1.1, 0.2.0, 0.3.0, 0.4.0), each with a manifest.

## Install on a real keyboard

Read the disclaimer above first, and have the stock backup.

* **First install** (the keyboard still runs the stock firmware): follow [`docs/FIRST-FLASH.md`](docs/FIRST-FLASH.md).
  It is a long, guarded session: checks, backup (about ten minutes), flash, first boot, link checks and safe-mode
  tests. `tools/hw/first-flash.sh` leads you through it one step at a time and asks for a typed confirmation before
  any write. The tools it runs are described in [`tools/hw/README.md`](tools/hw/README.md).

  **The guided first install only accepts the configuration it was tested on, and stops before any write otherwise:**
  the stock app must be smartKeyboard 0.13.4, the chip revision v1.3, the flash 8 MB, and the stock backup must be named
  `stock-0.13.4.bin` (in `~/m80-backup`). A keyboard that differs in any of these is not supported by these tools.
* **Later updates** (m80fw is already on the keyboard): with the keyboard plugged in,

  ```sh
  scripts/update.sh            # lists the releases, proposes the newest, asks once, installs it
  scripts/update.sh --list     # only the list
  scripts/update.sh 0.3.0      # a given version (an older one asks once more: settings may reset)
  ```

  The first run builds `m80d` and `m80ctl` itself, which takes a few minutes. It checks the image against its
  manifest, goes through the same guards as the first install (including the stock backup), writes only the app slot,
  reads it back and checks the new version over the link. See `tools/hw/README.md`, "scripts/update.sh".
* **Back to stock**: `tools/hw/restore-stock.sh`, from your backup (`docs/FIRST-FLASH.md`, section 7). This path is not
  confirmed on hardware.

The hardware tools create folders in your home directory: `~/m80-first` (the guided first flash: state, transcript,
report, logs), `~/m80-backup` (the stock backup), `~/m80-update-<version>` (the guided update) and
`~/m80-updates/<time>/` (one folder of logs per `scripts/update.sh` run). They also use `/tmp/m80-first` and
`/tmp/m80-update` for the service's session files. Keep the backup. The logs and
reports can contain the keyboard's MAC address and serial number: check them before you attach them to an issue.

A new release is added to the store with `scripts/release-firmware.sh` from a clean `hw` build
([`releases/README.md`](releases/README.md)).

## The computer side

```sh
cd host
cargo build --release                  # m80d, m80ctl and m80-sim in host/target/release/
make test                              # the Rust suite, about 30 s including the build
make run-sim                           # a simulated keyboard on tcp://127.0.0.1:7880
make run-d                             # m80d against it (another terminal)
make ctl ARGS=status                   # m80ctl against that service (another terminal)
```

`m80d install` makes the service start at login (a launchd agent on macOS). With a real keyboard `m80d` finds the USB
port itself (`endpoint = "auto"`). The desktop app is in `host/ui/`: `npm install`, then `npm run tauri dev` for
development or `node scripts/bundle.mjs` for a release bundle that carries the service.

**Start at login.** The first time the desktop app runs on a computer it turns on "start at login" for the service (on
macOS a launchd agent, `~/Library/LaunchAgents/dev.m80.m80d.plist`) and shows a notice with a "Turn off" button. Deleting
the app on macOS does not remove this login item: turn the switch off in the app first, or delete that plist
(`host/ui/README.md`, "Start at login and removing the app").

**Now playing on macOS.** With the default settings, `m80d` loads a small helper library into `/usr/bin/perl` to read
what is playing. It can be turned off (`[media] helper = "off"`); what it reads and why is in
[`host/README.md`](host/README.md), "Now playing on macOS: the read helper". Details, configuration and
architecture: [`host/README.md`](host/README.md) and [`host/ui/README.md`](host/ui/README.md). The service's local API:
[`host/docs/IPC.md`](host/docs/IPC.md). The wire protocol: [`docs/protocol/`](docs/protocol/README.md).

## Prebuilt builds

Versions are tags: `app-X.Y.Z` for the desktop app and `fw-X.Y.Z` for the firmware. For a tagged app version, builds
of the desktop app for Apple Silicon Macs, Windows and Linux, each carrying the keyboard firmware, go on the repository's [Releases](../../releases) page, with `m80fw.bin` and its manifest. They are made by
a GitHub Actions workflow, are not signed with a developer certificate or notarised, and have not been opened on any
computer; the Windows and Linux builds have never been run at all. How they are made, how to open them and what is
proven: [`docs/BUILDS.md`](docs/BUILDS.md).

## Repository map

| path | what |
|---|---|
| `firmware/` | m80fw, the replacement firmware ([`docs/FIRMWARE.md`](docs/FIRMWARE.md)) |
| `host/` | `m80d`, `m80ctl`, `m80-sim`, the protocol crates, and the Tauri app in `host/ui/` |
| `emu/` | m80emu, the ESP32-P4 emulator ([`docs/EMULATOR.md`](docs/EMULATOR.md)) |
| `tests/` | emulator end-to-end tests; `tests/crossstack/` (real `m80d` against emulated m80fw); `tests/tools_hw/` (flash tools against fakes); golden screenshots |
| `tools/` | the test runner (`test-all.sh`, suites in `test.d/`), `hw/` flashing and recovery scripts, the SD image builder, image and disassembly tools, `new-feature.sh` |
| `scripts/` | `update.sh` and `release-firmware.sh` |
| `releases/` | released firmware images and their manifests |
| `docs/` | [architecture](docs/ARCHITECTURE.md), [protocol](docs/PROTOCOL.md), [how to extend](docs/EXTENDING.md), [feature contracts](docs/contracts/README.md), design notes |
| `design/` | the design system: tokens, component and screen specs, reference renders |
| `re/` | reverse-engineering notes on the stock firmware; start with [`re/FINDINGS.md`](re/FINDINGS.md) |
| `ref/` | a reference ESP-IDF project used to match symbols and as the source of the firmware's third-party components |
| `third_party/` | Espressif's published ROM ELFs (and the git-ignored vendor material described above) |

## Licence

MIT; see [`LICENSE`](LICENSE). Third-party components and their licences are listed in
[`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md). To contribute: [CONTRIBUTING.md](CONTRIBUTING.md). To report a
security problem: [SECURITY.md](SECURITY.md).
