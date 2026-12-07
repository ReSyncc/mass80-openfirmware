# Third-party notices

The project's own code is MIT-licensed (`LICENSE`). This file lists the third-party material that is in the
repository or inside the released firmware images (`releases/firmware/*/m80fw.bin`). Each entry names the licence by
SPDX identifier and says where the licence text is in this repository. Nothing here changes the terms of any
third-party licence; where a licence requires its notice to travel with copies, the files named below are that notice.

## Firmware: vendored components (`ref/components/`)

The firmware build takes these from `ref/components/` (`firmware/CMakeLists.txt` sets `EXTRA_COMPONENT_DIRS`; versions
from each component's `idf_component.yml`, and `ref/dependencies.lock` for the ones it lists). They are unmodified
copies of the upstream component-registry packages. All are linked into `m80fw.bin` except `cmake_utilities`, which
is a build-time helper.

| Component | Version | Licence (SPDX) | Copyright | Licence text |
|---|---|---|---|---|
| LVGL (`lvgl__lvgl`) | 9.2.2 | MIT | Copyright (c) 2021 LVGL Kft | `ref/components/lvgl__lvgl/LICENCE.txt` |
| TinyUSB (`espressif__tinyusb`) | 0.19.0~2 | MIT | Copyright (c) 2018, hathach (tinyusb.org) | `ref/components/espressif__tinyusb/LICENSE` |
| esp_tinyusb (`espressif__esp_tinyusb`) | 1.7.6~2 | Apache-2.0 | Espressif Systems (Shanghai) CO LTD (per-file `SPDX-FileCopyrightText` lines) | `ref/components/espressif__esp_tinyusb/LICENSE` |
| esp_lvgl_port (`espressif__esp_lvgl_port`) | 2.7.0 | Apache-2.0 | Espressif Systems (Shanghai) CO LTD (per-file lines) | `ref/components/espressif__esp_lvgl_port/license.txt` |
| esp_lcd_st7701 (`espressif__esp_lcd_st7701`) | 1.1.5 | Apache-2.0 | Espressif Systems (Shanghai) CO LTD (per-file lines) | `ref/components/espressif__esp_lcd_st7701/license.txt` |
| esp_lcd_touch (`espressif__esp_lcd_touch`) | 1.2.1 | Apache-2.0 | Espressif Systems (Shanghai) CO LTD (per-file lines) | `ref/components/espressif__esp_lcd_touch/license.txt` |
| esp_lcd_touch_ft5x06 (`espressif__esp_lcd_touch_ft5x06`) | 1.1.0 | Apache-2.0 | Espressif Systems (Shanghai) CO LTD (per-file lines) | `ref/components/espressif__esp_lcd_touch_ft5x06/license.txt` |
| cmake_utilities (`espressif__cmake_utilities`) | 0.5.3 | Apache-2.0 | Espressif Systems (Shanghai) CO LTD (per-file lines) | `ref/components/espressif__cmake_utilities/license.txt` |

Individual source files in these trees carry their own `SPDX-License-Identifier` lines, which take precedence for that
file (the Espressif components also contain a few BSD-3-Clause and CC0-1.0 files). Bundled material with its own
licence file includes:

* LVGL: `ref/components/lvgl__lvgl/src/libs/lz4/LICENSE` (LZ4, Copyright (c) 2011-2020 Yann Collet, under the redistribution terms stated in that file),
  other libraries under `ref/components/lvgl__lvgl/src/libs/` (thorvg, tiny_ttf/stb, and so on) under the notices in
  their own files, LVGL's built-in bitmap fonts under `src/font/` (Montserrat, DejaVu, Unscii, SimSun subsets; see
  the header comments of those files and LVGL's own documentation), and test and demo assets such as
  `ref/components/lvgl__lvgl/tests/src/test_files/fonts/noto/OFL.txt` (Noto fonts, SIL OFL 1.1). The tests and demos
  are not compiled into the firmware, and the firmware build turns LVGL's Montserrat fonts off
  (`firmware/sdkconfig.defaults`).
* TinyUSB: `ref/components/espressif__tinyusb/hw/` holds board-support and MCU-vendor code for many other chips, each
  under its own notice (for example `hw/bsp/espressif/components/led_strip/LICENSE`,
  `hw/mcu/dialog/da1469x/SDK_10.0.8.105/sdk/bsp/arm_license.txt`). None of it is compiled for the ESP32-P4 firmware.

## Firmware: ESP-IDF and its toolchain

The firmware is built against ESP-IDF v5.5.1 (`ref/dependencies.lock`, `releases/firmware/*/m80fw.bin.json`), which
is not in this repository. ESP-IDF is Apache-2.0 (Copyright Espressif Systems (Shanghai) CO LTD) and includes or links
third-party components such as FreeRTOS and newlib, each under its own licence; newlib's source paths are visible in
the image's strings. The released images therefore contain that code. Its licence
texts are in the ESP-IDF distribution (`LICENSE` and the per-component licence files), and the list is in ESP-IDF's
own documentation; they are not duplicated here.

## Firmware: ROM ELF files (`third_party/esp-rom-elfs/`)

`esp32p4_rev0_rom.elf` and `esp32p4_rev300_rom.elf` are Espressif's ESP32-P4 mask-ROM images with symbols, used by the
emulator in `emu/` and by `tools/disasm.py` (see the README: "Espressif's published ROM ELF"). They are not part of
the firmware images. They come from Espressif's `esp-rom-elfs` project (https://github.com/espressif/esp-rom-elfs),
which is published under Apache-2.0. The Apache-2.0 licence text is beside the two files as
`third_party/esp-rom-elfs/LICENSE` (the same plain Apache-2.0 text as `ref/components/espressif__esp_tinyusb/LICENSE`).

## Fonts

All three are SIL Open Font License 1.1, unmodified. The licence text sits beside each font file, and
`design/assets/fonts/README.md` records the source and checksums.

| Font | Version | Copyright | Where | Licence text |
|---|---|---|---|---|
| Geist | 1.800 | 2024 The Geist Project Authors (https://github.com/vercel/geist-font) | `design/assets/fonts/geist/`, `host/ui/src/assets/fonts/geist/` | `design/assets/fonts/geist/OFL.txt`, `host/ui/src/assets/fonts/geist/OFL.txt` |
| Geist Mono | 1.701 | 2024 The Geist Project Authors (https://github.com/vercel/geist-font) | `design/assets/fonts/geistmono/`, `host/ui/src/assets/fonts/geistmono/` | `design/assets/fonts/geistmono/OFL.txt`, `host/ui/src/assets/fonts/geistmono/OFL.txt` |
| Alexandria | 5.100 | 2022 The Alexandria Project Authors (https://github.com/Gue3bara/Alexandria) | `design/assets/fonts/alexandria/`, `host/ui/src/assets/fonts/alexandria/` | `design/assets/fonts/alexandria/OFL.txt`, `host/ui/src/assets/fonts/alexandria/OFL.txt` |

The firmware's twelve bitmap fonts, `firmware/components/ui/fonts/m80_font_*.c`, are rasterised from these three
fonts by `firmware/components/ui/fonts/gen_fonts.py` and are covered by the same licence (each file's header says so).
The desktop app bundles the font files themselves.

## Icons

The Lucide icon set, version 1.72.0 (`lucide-static`), is ISC-licensed, Copyright (c) 2026 Lucide Icons and
Contributors; some of its icons derive from Feather (MIT, Copyright (c) 2013-present Cole Bemis). Both texts are in
the one licence file, kept byte-identical at `design/assets/icons/lucide/LICENSE`, `host/assets/icons/LICENSE` and
`host/ui/src/assets/icons/LICENSE`. Where it is used:

* `design/assets/icons/lucide/` (the vendored SVG subset), `design/assets/icons/lucide-icons.js`;
* `host/assets/icons/library.json` (all 2,356 icons, the Quick Actions icon library) and `host/ui/src/assets/icons/glyphs.ts`;
* the firmware's alpha bitmaps rendered from them, for example `firmware/components/ui/ui_nav_icons.c`, generated by
  `firmware/components/ui/icons/gen_icons.py` (and the `deck`, `media`, `settings_device`, `sound`, `stats` and `theme`
  glyph sources), so the released images contain Lucide-derived shapes.

## Rust crates and npm packages

These are dependencies fetched at build time and are not in the repository. The exact versions are pinned in
`host/Cargo.lock`, `host/ui/src-tauri/Cargo.lock` and `host/ui/package-lock.json`; each package's licence is in its
published package. `host/ui/THIRD-PARTY-NOTICES.md` lists the app's bundled fonts and icons and the service's firmware-update and
image crates with their licences (it includes `serialport`, MPL-2.0); it is the notice that ships with the desktop app.

## Python tools

The Python tools and tests use PyPI packages (for example Pillow, NumPy, pyelftools, pytest) installed into a local
virtual environment; none is vendored.

## Analysis of the stock firmware, and names

`re/` holds this project's notes on the stock firmware (`re/FINDINGS.md`), symbol files and a captured display
initialisation sequence.

* The symbol files (`re/symbols*.json`, `re/symbols.txt`, `re/symbols.data.json`) hold function and data names, sizes
  and addresses, with how each name was matched. They hold no code.
* `firmware/components/board/st7701_vendor_init.inc` is the display panel's ST7701 initialisation table: 40 commands, as
  the stock firmware sends them. It was captured while the stock firmware ran in the emulator
  (`re/st7701_init_capture.json`), and is reproduced in the `.inc` (generated from that capture) so that the same panel
  can be driven. It is compiled into the release images (`firmware/components/board/board_display.c`).

No vendor firmware image, manual, theme or image file is in the repository. "MASS 80" and "MW Keys" are names of their
owner, used here only to identify the hardware.
