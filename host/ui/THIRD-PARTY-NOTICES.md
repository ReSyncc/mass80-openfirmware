# Third-party notices

The MASS80 Manager bundles these fonts, unmodified, under the SIL Open Font License 1.1. Each licence text ships with
the app in `licenses/<family>/OFL.txt` and is kept in the source tree beside the font file in `src/assets/fonts/`.

| Font | Version | Copyright | Licence |
|---|---|---|---|
| Geist | 1.800 | 2024 The Geist Project Authors (https://github.com/vercel/geist-font) | `src/assets/fonts/geist/OFL.txt` |
| Geist Mono | 1.701 | 2024 The Geist Project Authors (https://github.com/vercel/geist-font) | `src/assets/fonts/geistmono/OFL.txt` |
| Alexandria | 5.100 | 2022 The Alexandria Project Authors (https://github.com/Gue3bara/Alexandria) | `src/assets/fonts/alexandria/OFL.txt` |

## Firmware bundled with the app

When the app is built with a firmware image (`node scripts/bundle.mjs --firmware ...`, which places `m80fw.bin` in the
app's resources), that firmware contains third-party components that are not listed in this file. They are listed, with
their licences, in the repository's root `THIRD-PARTY-NOTICES.md`: LVGL (MIT), TinyUSB (MIT), the Espressif components
esp_tinyusb, esp_lvgl_port, esp_lcd_st7701, esp_lcd_touch, esp_lcd_touch_ft5x06 and cmake_utilities (a build-time helper) (Apache-2.0), and
ESP-IDF with the third-party code it includes, such as FreeRTOS and newlib (Apache-2.0 for ESP-IDF itself; each
included component under its own licence).

## Icons

The sidebar, toasts and empty states draw glyphs from **Lucide** 1.72.0 (ISC licence, Copyright (c) 2026 Lucide Icons
and Contributors; some icons derive from Feather, MIT licence, Copyright (c) 2013-present Cole Bemis). Only the subset
the design uses is vendored, as `src/assets/icons/glyphs.ts` (copied from `design/assets/icons/lucide-icons.js`); the
licence text, with the Feather notice, is `src/assets/icons/LICENSE` and is reproduced in full below, because this file is what the app bundle ships. No icon package is installed.

### Lucide licence text

```text
ISC License

Copyright (c) 2026 Lucide Icons and Contributors

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

---

The following Lucide icons are derived from the Feather project:

airplay, alert-circle, alert-octagon, alert-triangle, aperture, arrow-down-circle, arrow-down-left, arrow-down-right, arrow-down, arrow-left-circle, arrow-left, arrow-right-circle, arrow-right, arrow-up-circle, arrow-up-left, arrow-up-right, arrow-up, at-sign, calendar, cast, check, chevron-down, chevron-left, chevron-right, chevron-up, chevrons-down, chevrons-left, chevrons-right, chevrons-up, circle, clipboard, clock, code, columns, command, compass, corner-down-left, corner-down-right, corner-left-down, corner-left-up, corner-right-down, corner-right-up, corner-up-left, corner-up-right, crosshair, database, divide-circle, divide-square, dollar-sign, download, external-link, feather, frown, hash, headphones, help-circle, info, italic, key, layout, life-buoy, link-2, link, loader, lock, log-in, log-out, maximize, meh, minimize, minimize-2, minus-circle, minus-square, minus, monitor, moon, more-horizontal, more-vertical, move, music, navigation-2, navigation, octagon, pause-circle, percent, plus-circle, plus-square, plus, power, radio, rss, search, server, share, shopping-bag, sidebar, smartphone, smile, square, table-2, tablet, target, terminal, trash-2, trash, triangle, tv, type, upload, x-circle, x-octagon, x-square, x, zoom-in, zoom-out

The MIT License (MIT) (for the icons listed above)

Copyright (c) 2013-present Cole Bemis

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## The app's npm packages

The desktop app bundle ships these npm runtime dependencies (`dependencies` in `package.json`), unmodified, from the npm
registry; versions and licences as `package-lock.json` pins and states them. Each package's licence text is in its
published package. Development-only packages (`devDependencies`) are not part of the bundle.

| Package | Version | Licence |
|---|---|---|
| react | 19.3.1 | MIT |
| react-dom | 19.3.1 | MIT |
| @tauri-apps/api | 2.12.4 | Apache-2.0 OR MIT |
| @tauri-apps/plugin-dialog | 2.8.4 | MIT OR Apache-2.0 |

## The app's Rust crates

The app shell (`src-tauri`) links these Rust crates directly, unmodified, from crates.io; versions as
`src-tauri/Cargo.lock` pins them, licences as each crate's own manifest states them. Each crate's licence text is in its
published package. `m80-ipc` is this repository's own crate, under the project licence (MIT).

| Crate | Version | Licence | Use |
|---|---|---|---|
| tauri | 2.12.5 | Apache-2.0 OR MIT | the desktop application framework |
| tauri-plugin-dialog | 2.8.4 | Apache-2.0 OR MIT | native file dialogs |
| serde | 1.0.229 | MIT OR Apache-2.0 | serialisation of the bridge's messages |
| serde_json | 1.0.154 | MIT OR Apache-2.0 | JSON for the same |
| tokio | 1.54.1 | MIT | the async runtime for the bridge to the service |
| tauri-build | 2.7.4 | Apache-2.0 OR MIT | build time only (the build script) |

Only direct dependencies are listed above; the full transitive set, with exact versions, is in `package-lock.json` and
`src-tauri/Cargo.lock`.

## The service's firmware-update crates

The service (`m80d`, bundled with the app) links these Rust crates for firmware update from the app (the guard crate
`host/crates/m80-flash`, `docs/contracts/fw-update/` pre-commit FU-P2), unmodified, from crates.io; versions as
`host/Cargo.lock` pins them. Each crate's licence text is in its published package.

| Crate | Version | Licence | Use |
|---|---|---|---|
| espflash | 4.7.0 | MIT OR Apache-2.0 | the ROM downloader protocol (as a library, `default-features = false, features = ["serialport"]`) |
| serialport | 4.10.1 | MPL-2.0 | USB serial ports (already linked through tokio-serial); used unmodified, source at https://github.com/serialport/serialport-rs |
| md-5 | 0.11.0 | MIT OR Apache-2.0 | the image's MD5 for the verify |
| nusb | 0.2.9 | Apache-2.0 OR MIT | the USB device list for the catch's "unplugged" rule (the key-matrix controller `4d57:0080` is not a serial port): the IOKit registry, sysfs or SetupAPI, never opening a device (fw-flash) |

espflash embeds the flasher stubs of esp-flasher-stub v1.4.1 (https://github.com/espressif/esp-flasher-stub) and
ESP-IDF 2nd-stage bootloader images (its `resources/README.md`); the stub for the ESP32-P4 is the one esptool 5.6.0
uploads (`docs/research/fw-update.md`). Their licence terms are to be confirmed when the app is packaged with the
finished guard (fw-bridge); the app never writes a bootloader.

The crates these bring in, new to the lock, by licence: MIT OR Apache-2.0 (also written MIT/Apache-2.0 or
Apache-2.0 / MIT): block-buffer 0.12.1, const-oid 0.10.3, crypto-common 0.2.2, deku 0.18.1, deku_derive 0.18.1,
digest 0.11.3, esp-idf-part 0.6.0, esp-metadata-generated 0.5.3, fnv 1.0.7, gimli 0.34.0, hybrid-array 0.4.15,
ident_case 1.0.1, md-5 0.10.6, no_std_io2 0.8.1, object 0.40.0, pkg-config 0.3.34, regex 1.13.1, regex-automata
0.4.18, serde_plain 1.0.2, sha2 0.11.1, toml 1.2.1, unicode-width 0.1.14; Apache-2.0: miette 7.6.0, miette-derive
7.6.0; Apache-2.0 OR BSL-1.0: ryu 1.0.23; Apache-2.0/MIT/BSL-1.0/CC0-1.0: parse_int 0.9.0; MIT: bitvec 1.1.1, darling
0.20.11, darling_core 0.20.11, darling_macro 0.20.11, funty 2.0.0, libudev 0.3.0 and libudev-sys 0.1.4 (Linux
only), radium 0.7.0, reed-solomon 0.2.1, slip-codec 0.4.0, strsim 0.11.1, strum 0.27.2 and 0.28.0, strum_macros
0.27.2 and 0.28.0, tap 1.0.1, wyz 0.5.1; Unlicense OR MIT: aho-corasick 1.1.5, csv 1.4.0, csv-core 0.1.13.

nusb brings in, new to the lock: io-kit-sys 0.5.0 (MIT OR Apache-2.0, macOS only) and mach2 0.5.0 (BSD-2-Clause OR MIT
OR Apache-2.0, macOS only); the lock also lists web-sys 0.3.107 and wasm-bindgen-futures 0.4.80 (MIT OR Apache-2.0),
which nusb uses only on WebAssembly and which are never compiled for the app.

## The service's image crates

The service (`m80d`, bundled with the app) links these Rust crates through its image pipeline (`host/crates/m80-image`:
decode, crop, scale, dither, PNG; `docs/contracts/imaging/`), unmodified, from crates.io; versions as `host/Cargo.lock`
pins them, licences as each crate's own manifest states them. Each crate's licence text is in its published package.

| Crate | Version | Licence | Use |
|---|---|---|---|
| png | 0.18.1 | MIT OR Apache-2.0 | PNG decode and encode |
| zune-jpeg | 0.5.15 | MIT OR Apache-2.0 OR Zlib | JPEG decode |
| resvg | 0.50.0 | Apache-2.0 OR MIT | SVG rendering (with its default features: svgz, text, system-fonts, memmap-fonts, raster-images) |

The crates these bring in, new to the lock with them (`cargo tree -p m80-image -e normal --target all`), by licence:
MIT OR Apache-2.0 (also written Apache-2.0 OR MIT or MIT/Apache-2.0): arrayvec 0.7.8, base64 0.23.1, crc32fast 1.5.5,
data-url 0.3.2, fdeflate 0.3.7, flate2 1.1.11, font-types 0.12.7, gif 0.14.2, image-webp 0.2.4, kurbo 0.13.1, memmap2
0.9.12, polycool 0.4.0, quick-error 2.0.1, read-fonts 0.46.0, roxmltree 0.20.0 and 0.21.2, simplecss 0.2.2, siphasher
1.0.4, skrifa 0.49.0, stable_deref_trait 1.2.1, svgtypes 0.16.2, unicode-bidi 0.3.18, unicode-script 0.5.9, unicode-vo
0.1.0, usvg 0.50.0, weezl 0.1.12; MIT: color_quant 1.1.0, float-cmp 0.9.0, fontconfig-parser 0.5.8 (Linux only), fontdb
0.24.0, harfrust 0.15.0, imagesize 0.15.0, pico-args 0.5.0, rgb 0.8.53, simd-adler32 0.3.10, strict-num 0.1.1,
synstructure 0.14.0 (a proc-macro helper, build time only), xmlwriter 0.1.0; MIT OR Apache-2.0 OR Zlib (in any order):
bytemuck 1.25.2, bytemuck_derive 1.12.1 (proc-macro), miniz_oxide 0.8.9 and 0.9.1, tinyvec 1.13.3, zune-core 0.5.3;
Unicode-3.0: yoke 0.8.4, yoke-derive 0.8.4 (proc-macro), zerofrom 0.1.8, zerofrom-derive 0.1.8 (proc-macro); Zlib:
foldhash 0.2.0, slotmap 1.1.1; BSD-3-Clause: tiny-skia 0.12.0, tiny-skia-path 0.12.0; 0BSD OR MIT OR Apache-2.0: adler2
2.0.1; BSD-2-Clause: arrayref 0.3.9; Unlicense OR MIT: byteorder-lite 0.1.0.

The rest of that tree was in the lock before the image pipeline: bitflags, block-buffer, cfg-if, cpufeatures,
crypto-common, digest, generic-array, libc, log, memchr, once_cell, proc-macro2, quote, sha2 0.10, smallvec, syn,
thiserror, thiserror-impl, typenum, unicode-ident.
