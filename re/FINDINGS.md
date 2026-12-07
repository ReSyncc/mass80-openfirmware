# MASS80 screen-module firmware — reverse-engineering findings

Target: `smartKeyboard_260302.bin` (sha256 `66585c03…da070b`). Evidence classes used below:
**[static]** read from the image, **[emu]** observed while the unmodified image ran in `emu/`,
**[inferred]** reasoning from the above, **[unknown]** not established.

## 1. What the binary is

| Fact | Value | Evidence |
|---|---|---|
| Container | ESP-IDF application image (magic 0xE9), 7 segments, checksum + appended SHA-256 valid | [static] REA `inspect_artifact`, `tools/fwimage.py` |
| SoC | **ESP32-P4** (chip id 0x12), RISC-V RV32IMAFC, dual core, rev v0.1–v1.99 | [static] |
| SDK / RTOS | **ESP-IDF v5.5.1**, FreeRTOS SMP (no Linux) | [static] app descriptor |
| Project | `smartKeyboard`, version `54ee696-dirty`, built Mar 1 2026 23:52:45 | [static] |
| UI stack | LVGL 9 via `esp_lvgl_port`, JSON-described layouts loaded from SD card | [static]+[emu] |
| Signing | No Secure Boot v2 signature block appended | [static] — whether eFuses enforce secure boot / flash encryption on real units is **[unknown]** |
| Source base | Derived from Espressif's `mipi_dsi_lcd_example_main.c` (log tag `example`) | [static] |

**Scope:** this image is the *screen module* only. Key presses, VIA remapping and (probably) the light bar
belong to a separate keyboard controller that is not in this file ([inferred]: no matrix scanning, HID
keyboard, or LED-strip code/strings are present; the manual says keymaps are edited with VIA).

Entry point `0x4ff00410` (`call_start_cpu0`). Segment map:

| vaddr | size | role |
|---|---|---|
| 0x40000020 | 0xA8A78 | flash `.text` (XIP) |
| 0x400B0020 | 0x24B1C8 | flash `.rodata` (XIP), incl. app descriptor |
| 0x4FF00000 / 0x4FF04DB8 / 0x4FF16280 | 0x4DB8 / 0x11460 / 0x3824 | HP RAM: vectors + IRAM code, data |
| 0x30100000 | 0x68 | TCM |
| 0x50108080 | 0x20 | LP/RTC data |

`re/symbols.json` holds 3,903 function names (of ~4,190 function starts, 87% of flash `.text`) recovered by
matching against a reference ESP-IDF v5.5.1 build (`tools/symmatch.py`, `ref/`). What remains unnamed is
almost entirely the vendor's own application code at `0x4000d7e8–0x40021740` (~82 KB). The match rates show
the image was built at `-Og`. Component versions that fit best [inferred]: lvgl 9.2.2, esp_lvgl_port 2.6/2.7,
esp_tinyusb 1.7.6, tinyusb 0.19, esp_lcd_st7701 1.1.5 (confirmed by its own log line), esp_lcd_touch_ft5x06 1.1.0.
FreeRTOS tick is 100 Hz.

## 2. Hardware map (as driven by the stock firmware)

| Function | Detail | Evidence |
|---|---|---|
| PSRAM | 32 MB HEX PSRAM @200 MHz expected (AP vendor id 0x0D) | [emu] driver log; real size on hardware [unknown] |
| LCD | ST7701, 480x480, MIPI-DSI video (DPI) mode, RGB565, 2 data lanes assumed | [emu] log + captured DCS traffic |
| LCD timing | vendor config: 20 MHz pixel clock, HSYNC 10, HBP 20, HFP 30, VBP/VFP 30 | [emu] |
| LCD init | 40-entry vendor table, replayed in `re/st7701_init_capture.json` (50 DCS packets incl. sleep-out/display-on) | [emu] |
| TE (tearing effect) | **GPIO17**, input, falling-edge IRQ; LVGL flush waits for it | [emu] |
| Backlight | **GPIO23**, LEDC low-speed channel 0 PWM | [emu] |
| Touch | FT5x06 at I2C address 0x38 on **I2C0: SDA=GPIO7, SCL=GPIO8** (legacy i2c driver) | [emu] |
| SD card | SDMMC slot 0, 4-bit, 40 MHz: **CLK=GPIO43 CMD=GPIO44 D0–D3=GPIO39–42**, powered from internal LDO channel 4 @3.3 V, FAT mounted at `/sdcard` | [emu] |
| MIPI PHY power | internal LDO channel (acquired before DSI bring-up) | [static]+[emu] |
| GPIO21 | input with falling-edge interrupt — touch INT (`int_gpio_num`, section 10) | [emu]+[static] |
| GPIO20, 22, 27 | plain outputs (20 low, 22 high, 27 high after boot): 27 = LCD reset, 22 = touch reset (both active low), 20 = the Espressif example's refresh-monitor output, never toggled -- resolved in section 10.2 (b) | [emu]+[static] |
| Pogo pins (M-Panel detect) | 8 contacts through a 3-bit mux: select GPIO46/47/48, data GPIO45 (internal pull-down) -- sections 6 and 10.2 (a) | [emu]+[static] |
| USB | TinyUSB CDC-ACM (JSON link); optional USB-Serial-JTAG console when NVS `startMode=jtag`. The image has UI strings for a CDC+MSC composite ("U-disk") but also the string "USB MSC is not enabled in menuconfig", and the reference match suggests MSC code is not linked — so how the manual's "USB mode" exposes the SD card with this build is **[unknown]** | [static] |
| JPEG | hardware JPEG decoder used for album covers | [static] |

## 3. Storage layout

* NVS namespaces/keys [static]: `settings/startMode`, `wallpaper_config`, `vkey_cfg/key%u`.
* Flash partitions the app looks up [emu]: `nvs`, `coredump` (ELF core dump to flash). The partition table on the
  real unit is the vendor-published one (section 9); `emu/flash.py` and m80fw's `partitions.csv` reproduce it byte
  for byte.
* SD card tree the firmware expects [emu] (all asset opens were logged):

```
/sdcard/themes/<theme>/{home,music,clock,monitor,key}_page_style.json, dock_style.json, clock_timeup_style.json
/sdcard/themes/<theme>/key/{key_edit,close,recover,confirm}.bin        music/cover_default.bin
/sdcard/themes/common/fonts/alexandria-32-regular.bin, alexandria_medium-16.bin (LVGL binfont)
/sdcard/themes/common/setting/back.bin
/sdcard/wallpaper/<name> and small_<name> thumbnails (480x480)
```
  Themes seen in strings: `dark` (default, id 1) and `snowMonster` (id 2), plus `pin_none/pin_dark/pin_snowMonster.bin` hints.
* Image `.bin` assets: optional header with a 4-char magic selecting ARGB8888 or RGB565 plus width/height/frame
  count; headerless files are treated as raw RGB565. Exact header layout: [unknown] (code located, not yet decoded).
* Layout JSON vocabulary [static]: top-level `image_assets`, `font_assets`, `elements`; element types
  `container`, `imgbtn`, `slider`, `clock`, label/image/bar/arc; properties such as `layout_align`,
  `offset_x/y`, `flex_direction`, `flex_align`, `flex_gap`, `bg_img`, `states{released,pressed,checked}`,
  `runing_states`, `on_click`, `on_change`, `range_min/max`, `main_color`, `indic_color`, `text_align`…
  Callback names bound from JSON: `onDockBtnClick`, `onVirtualKeyClick`, `onVolumeBarChange`,
  `onLightBarChange`, `onMusicSliderChange`, `switchPlayPause`, `switchClockPause`, `goBackToClockPage`.

## 4. Host protocol (USB CDC, newline-free concatenated JSON objects)

Device → PC [static]:

```
{"action":"get_time"}            {"action":"get_performance"}      {"action":"get_music_info"}
{"action":"get_cover","width":480,"height":480,"index":N}
{"action":"music_play"} {"action":"music_pause"} {"action":"music_next"} {"action":"music_prev"}
{"action":"music_seek","time":S}
{"action":"volume"}  {"action":"volume","value":0..100}   {"action":"light","value":0..100}
{"action":"send_key","key":"<name>"}      {"action":"change_theme","id":1|2}
```

PC → device: JSON objects whose `action` echoes the request — `get_music_info` (`title`, `artist`,
`progress`, `duration`, `index`, `state`), `get_cover` / `get_cover_prev` / `get_cover_next`
(`image_data`: base64 JPEG), `get_performance` (`cpu_usage`, `cpu_freq`, `cpu_freq_full`, `cpu_temp`,
`memory_usage`, `net_upload`, `net_download`), `get_time` (time string), and a `value` reply for volume.
Polling cadence: music and performance every 3 s.

Consequence: the on-screen "virtual keys", volume bar and light bar do not act on hardware directly —
they ask the PC app (MWKEYS Portal) to do it.

## 5. Emulation status (`emu/`)

The unmodified image boots to a steady state: ROM calls → clocks/PMU → PSRAM detect + memory test → second
core → FreeRTOS SMP → `app_main` → DSI/ST7701 init → SD mount → LVGL → touch init → UI task loop, rendering
frames that are captured as PNG. `tests/test_stock_boot.py` asserts this and that two boots are
instruction-for-instruction identical.

USB OTG is modelled (DWC2 device mode + a virtual USB host): the stock CDC path enumerates once started from the
UI, see section 8 and `tests/test_usb_stock.py`; the custom firmware's M80 Link runs over the same CDC-ACM model
(`tests/test_usb_*.py`) or over UART1 bridged to TCP. Also modelled for the custom firmware's tests: LEDC duty
readback (backlight and the brightness arbiter), the panel's DCS command log and presented-frame listeners (display
sleep, pixel shift, refresh pass), the SD card from a FAT image (`tests/test_m80fw_files*.py`), and NVS/flash
carried from one boot to the next within a run (`flash_data`: a machine booted from another's flash is that device
after a reboot). Chip resets are modelled in place (`emu/soc.py` `chip_reset`): `esp_restart()` (CPU reset), the
watchdogs' reset stages (TIMG MWDT0/1 -- task and interrupt watchdog -- and LP_WDT, on virtual time) and power cycles,
keeping LP RAM / LP_SYS registers / flash as the reset kind dictates and reporting the matching ROM reset cause; a
reset with LP_SYS FORCE_DOWNLOAD_BOOT set halts in "ROM download mode" (the downloader itself is not emulated); the
USB-Serial-JTAG's presence on the connector follows the PHY mux and its pad registers, and it carries the console.
The flash model is the real unit's (8 MB, JEDEC 85 20 17, vendor partition table). Not modelled yet: USB MSC, JPEG
decoder registers (its output is, through the 2D-DMA: section 10.1), PPA, the real ROM `.data` init (seeded by hand), caches (no-ops), the 2nd-stage bootloader (its effect is:
watchdogs off), flash-boot watchdog protection, the super watchdog. Memory protection: section 5.1.

### 5.1 Memory protection (PMP) in the emulator versus the chip

**What the firmware programs.** ESP-IDF v5.5.1's `esp_cpu_configure_region_protection()` (P4,
`CONFIG_ESP_SYSTEM_PMP_IDRAM_SPLIT=y`; each core at its start-up) locks every PMP entry it sets, so machine mode is held
to them. As read back from an m80fw test image in the emulator (`Core.read_pmp()`; the boundaries are that image's):

| entry | range | access |
|---|---|---|
| 0, 1 | CPU subsystem `0x20000000-0x30000000`, CPU peripherals `0x3ff00000-0x3ff20000` (NAPOT) | RW |
| 2 | ROM `0x4fc00000-0x4fc20000` (NAPOT) | RX |
| 3, 4, 5 | IRAM `0x4ff00000` to `_iram_text_end` (here `0x4ff16500`), from there to `0x4ffc0000` (TOR) | RX, RW |
| 6, 7, 8 | flash `0x40000000` to the 64 KB-aligned end of code, from there to the end of rodata (TOR) | RX, R |
| 11-14 | LP RAM `0x50108000-0x50110000` around the RTC text (TOR) | RW, RX, RW |
| 15 | HP peripherals `0x50000000-0x50100000` (NAPOT) | RW |

Everything else (PSRAM, LP peripherals, ...) matches no entry, so machine mode may use it freely. The PMA entries
(Espressif CSRs that block the reserved ranges) are stored by the emulator and have no effect; an access to an address
Unicorn has nothing mapped at stops the run (`UC_HOOK_MEM_UNMAPPED`) instead of reaching the firmware's handler.

**What Unicorn 2.1.4 (QEMU 5.0) does with them.** It enforces the entries itself, but only when it refills a 4 KB TLB
page: until that entry is evicted, every access to the page (read, write, fetch) passes unchecked. For an instruction
fetch it checks every byte from the fetch address to the end of the page (QEMU passes size 0 for code refills), and
when it finds a translated block that runs into a second page in its cache again, it checks that page from its start
to its end. `_iram_text_end` is aligned to the P4's 128-byte PMP grain only, so the page holding the end of IRAM code
nearly always holds the start of DRAM data as well, and a fetch from that page's code is refused whenever its TLB entry
is cold; the chip checks the instruction's own bytes and runs it. Found on the imaging-fw test build (code end
`0x4ff16500`): `main_flash_region_protected` (`0x4ff163d2`, in `esp_flash_write`: every NVS write of the link task, core
1) panicked as "Illegal instruction", because the emulator also handed every exception Unicorn raised to the firmware
as mcause 2. Nothing changed but the link order (imaging came to depend on `theme`), so any change to the component
graph can move a function into that span.

**What the emulator does about it (`emu/machine.py` `_access_fault`, `_fetch_fault`; `tests/test_emu_pmp.py`).** The PMP
stays Unicorn's, as the firmware programmed it. An instruction access fault is judged the way the chip judges it: the
emulator reads the hart's PMP entries back (`csrr` in a per-hart service stub at `0xffffe000`, a page no ESP-IDF entry
covers), works out which refill Unicorn refused (the fetch address's page, or the next page for a block whose last
instruction straddles into it) and checks that instruction's own bytes against the entries. If the chip would run it,
the refused page's TLB entry is filled by a one-byte load from that page in the stub (loads are checked exactly) and
the fetch is retried; `kb.m.trap_count['pmp fetch fix']` counts these. Otherwise -- and for every load or store access
fault -- the fault is real: with `faults='firmware'` it reaches the firmware's handler with its own mcause (1, 5 or 7)
and mtval (the fetch address, or the data address decoded from the load or store), else it stops the run with
"instruction / load / store access fault (PMP) at ...", like `abort()`. Cost: nothing on the instruction path; a
resolved fetch costs two short stub runs.

So the emulator models: every entry and lock bit as each hart programmed it; the refusal, whenever the page's TLB
entry is refilled, of execution from a page wholly in a non-executable region and from the data part of the shared
page, of stores to code, and of every other access an entry denies; the cause and mtval of a real fault. It does not
model:
* a check on every access: once a page's TLB entry is filled, every access to that 4 KB page passes until the entry is
  evicted, so writes to code and execution of data are caught only on a cold page (the chip catches each one);
* the 128-byte grain (Unicorn's is 4 bytes; ESP-IDF aligns its boundaries to 128 bytes, so only an image that does not
  would see a difference);
* where a real fetch fault in a block that straddles into a refused page is reported: at the block's start, not at the
  straddling instruction (only code that runs on into data can do this);
* PMA (above), and the PMP's exceptions for debug mode;
* two QEMU 5.0 PMP bugs ESP-IDF does not meet: NA4 entries never match, and a TOR entry's lower bound is taken when that
  entry is written (ESP-IDF writes `pmpaddr(i-1)` before entry i);
* `UC_CTL_TB_REMOVE_CACHE` (`Machine.flush_code`, `tracepoint`) translates its start address through the same code
  refill and silently skips the invalidation when that refill is refused: harmless for the 64 KB flash pages the MMU
  model remaps, but a tracepoint in the code of the shared IRAM page could run a stale translated block.

## 6. Pogo pins (added after themes were available)

[emu] `Pogopin GPIO initialized: s0=46, s1=47, s2=48, mux=45` — eight contacts are read through a 3-bit
mux (select GPIO46/47/48, data GPIO45) and logged as an 8-character bit string. If either of the first two
bits reads 0 the firmware shows `themes/pin_none.bin` ("please install M-Panel"); with all eight high it
shows the normal home screen. The remaining bits select a theme (`pin_dark`, `pin_snowMonster`, …); the
exact codes are not mapped yet. **Superseded for the owner's firmware**: 0.13.4 treats all eight high as "no panel",
bit 5 low as `dark` and bit 4 low as `snowMonster`, and reads the contacts only with the theme auto-switch on
(section 10.2 (a)).

## 7. Vendor-published flash layout and keyboard identity (downloaded from update.mwkeys.com, in `third_party/vendor_rom/`)

The vendor's web flasher serves `bootloader.bin` (ESP-IDF v5.5.1 second-stage bootloader, ESP32-P4),
`partition-table.bin`, two app builds (Windows and Mac variants) and the VIA definition. [static]

| partition | type/subtype | offset | size |
|---|---|---|---|
| nvs | data/nvs | 0x009000 | 0x006000 |
| phy_init | data/phy | 0x00F000 | 0x001000 |
| factory | app/factory | 0x010000 | 0x500000 |
| storage | data/0x82 (SPIFFS) | 0x510000 | 0x100000 |
| coredump | data/coredump | 0x610000 | 0x010000 |

So there is a single factory app slot (no OTA A/B), and the app lives at 0x10000 as the emulator assumed.
Whether units in the field were flashed with exactly these files, and their eFuse security state, is still
[unknown] until a real device is read.

`mass80.json` (VIA definition) identifies the key-matrix controller as USB **VID 0x4D57 / PID 0x0080**
("Milkywaykeys Mass 80") — a separate USB device from the ESP32-P4 screen module, which confirms the
two-controller split. This is the entry point for later keymap/lighting management over VIA raw HID.

## 8. Stock USB CDC path (exercised in `emu/` with the USB OTG model)

* **Not started at boot.** The app_main step logged as "Auto-initializing SD card and CDC" only mounts the SD card
  in this build. CDC is started from the last page of the home tabview (Wallpaper / Theme / Style Images /
  **Start USB CDC** / Start USB MSC / Restart as JTAG): the page builder `0x40015656` (called from `app_main`)
  registers `0x40012694` as the button's `LV_EVENT_CLICKED` callback. [static]+[emu]
* The start function `0x4001af98` first sets `LP_SYS.USB_CTRL` `sw_hw_usb_phy_sel=1, sw_usb_phy_sel=1`, i.e. routes
  **USB_OTG11 to FSLS PHY 0** (GPIO24/25, the pads the USB-Serial-JTAG uses by default), and clears
  `USB_SERIAL_JTAG.CONF0` bit 14 `usb_pad_enable` only (`&= 0xFFFFBFFF` at `0x4001afd8`; the pull-up bits stay as they
  are), i.e. IDF's `usb_serial_jtag_ll_phy_select(1)` + `usb_serial_jtag_ll_phy_enable_pad(false)`, which m80fw's hw
  profile reproduces (`firmware/components/board/board_usb.c`). `startMode=jtag` instead sets `sw_usb_phy_sel=0` and enables
  the JTAG pad, and GPIO27 (D+ of FSLS PHY 1) is driven as a plain GPIO output by the app (section 2) -- so the
  connector is on PHY 0 [inferred]. Then `tinyusb_driver_install()` with an all-zero config (default
  descriptors), `tusb_cdc_acm_init()`, a line-state callback and the task `usb_cdc_task`. TinyUSB runs on the
  full-speed core (rhport 0) in buffer-DMA mode. [static]+[emu]
* Descriptors it enumerates with [emu]: **VID 0x303A, PID 0x4001** (esp_tinyusb defaults), bcdDevice 0x0100,
  bcdUSB 2.00, device class 0xEF/0x02/0x01 (IAD), EP0 64 bytes, full speed. Strings: manufacturer
  "Espressif Systems", product "Espressif Device", serial "123456", CDC interface "Espressif CDC Device".
  One configuration (75 bytes, bus powered + remote wakeup, 100 mA): IAD over a CDC-ACM pair -- interface 0 (comm,
  interrupt IN 0x81, 8 bytes) and interface 1 (data, bulk OUT 0x02 / IN 0x82, 64 bytes). Device qualifier and the
  Microsoft OS string 0xEE are STALLed. No MSC interface ("USB Device: CDC only"; "SD card not started, starting
  without MSC interface"), consistent with MSC not being linked.
* Over the emulated link, `{"action":"get_time","time":"2026-11-12 10:41:05"}` sets the system clock ("System time
  synchronized successfully") and a `get_performance` object updates the monitor page; the vendor build echoes
  what it parsed back over CDC as a debug line (`[CDC-RX] (...)\r\n`, braces replaced by parentheses). Within 7 s
  of enumeration it sent no request of its own (no `get_time` / `get_performance` polling observed). [emu]
* `tests/test_usb_stock.py` boots the image, swipes to that page, taps the button and checks all of the above.

## 9. Real device read-out (first hardware contact, read-only)

Read with `esptool` over the chip's USB-Serial-JTAG port after the stock UI's update mode; two full reads
were byte-identical. Files are in `third_party/device_dump/` (untracked). [hardware]

| Fact | Value |
|---|---|
| Chip | ESP32-P4 revision **v1.3**, dual core + LP core, 40 MHz crystal, MAC a0:b1:c2:d4:e5:f6 |
| Flash | **8 MB**, manufacturer 0x85 device 0x2017 (the emulator and our firmware assumed 16 MB) |
| Security | **Secure Boot disabled, Flash Encryption disabled**, no eFuse key blocks programmed |
| Bootloader @0x2000 | byte-identical to the vendor-published `bootloader.bin` |
| Partition table @0x8000 | byte-identical to the vendor-published table (nvs, phy_init, factory 0x10000/0x500000, storage, coredump) |
| App in `factory` | `smartKeyboard` **0.13.4**, built Apr 17 2026 11:37:40, **ESP-IDF v5.5.3** — newer than the analysed `smartKeyboard_260302.bin` (IDF v5.5.1) and different from the published Mac build |
| Other partitions | `storage` (SPIFFS) and `coredump` are blank; `nvs` holds a few hundred bytes |
| USB | the screen module's port in update mode is Espressif `303a:1001` "USB JTAG/serial debug unit"; the key-matrix controller enumerates separately as Milkywaykeys `4d57:…` |

Consequences: custom images can be written with ordinary tools and the unit can be restored from the dump;
the download path is the USB-Serial-JTAG PHY, which supports the inference that the connector is wired to
that FS PHY pair. The 0.13.4 app is analysed, and run in the emulator from this dump, in section 10.

## 10. Vendor firmware 0.13.4 (the owner's unit)

The app in the unit's `factory` partition (section 9): `smartKeyboard` **0.13.4**, built Apr 17 2026 11:37:40,
**ESP-IDF v5.5.3**, 3 378 944 bytes, sha256 `a2005a2d…333a14`. Image header: DIO, 8 MB, flash-frequency field
**40 MHz** (March build: 80 MHz), chip revision **v1.0–v1.99** (March: v0.1–v1.99). (The vendor-published Mac build in
`third_party/vendor_rom/` is newer again: 2.1.4, Aug 6 2026, IDF v5.5.3 -- not analysed.)

Evidence classes as above; **[emu]** here means observed while the unmodified 0.13.4 app ran in `emu/` from the
unit's own flash dump on an emulated ESP32-P4 v1.3. Addresses are 0.13.4 addresses.

**Symbols.** No v5.5.3 reference build exists and this build's code generation differs from the March build
(instructions are scheduled differently), so byte signatures do not carry over. `tools/symport.py` moves the March
names across by anchors that survive a recompile -- identical sets of referenced strings, `__func__` strings embedded
by `ESP_RETURN_ON_FALSE`, exact position-independent token streams, then the call graph -- and merges hand-verified
names from `re/symbols-0.13.4.manual.json` (vendor functions get descriptive names). Result: `re/symbols-0.13.4.json`,
677 names; the emulator loads it by image hash, `tools/disasm.py --fw … --syms …` annotates with it (plus strings
formed by lui/addi), `tools/xref.py` finds the code that forms a string's / register's address, `tools/hwtrace.py`
prints a timeline of driver calls and pin/register effects, `tools/nvsdump.py` lists NVS keys. Names are reading aids
(`method` says how each was found); the facts below were checked in the code they cite.

**NVS keys** the build uses (namespace/key): `settings/startMode` (string), `other_cfg/screen_off_en`,
`other_cfg/screen_off_idx`, `other_cfg/theme_auto_en`, `time_date/{hide_time,time_fmt,hide_date,date_fmt}`,
`app_cfg/guide_shown`, plus `wallpaper_config`, `vkey_cfg` (section 3). Relevant for this section: on the owner's unit
the theme auto-switch is **off**, the screen-off timer is **on**, `startMode` is `otg`.

### 10.1 Running it in the emulator

`Mass80(flash_image=<dump>, chip_rev=soc.REAL_UNIT_CHIP_REV, insn_ns=3)` (also `emu/run.py|gui.py --flash-image …
--chip-rev 1.3 --insn-ns 3`) boots the dump as the 2nd-stage bootloader would hand it over: the flash content is used verbatim
(partition table, NVS, coredump partition), the app comes from the `factory` partition the table names, the eFuse
wafer-version field reports v1.3. It reaches the home page (MJPEG animated wallpaper, clock, dock) about 10.8 s of
virtual time after reset, starts USB CDC on its own, and responds to touch; `tests/test_stock_0134.py` checks this and
pins down the [emu] facts below (`test_stock_0134_pogo.py` and `test_stock_0134_jtag.py` cover the pogo reader and the
update-mode boot, by changing one NVS value of the dump in memory). Emulator changes this needed:

* **Boot from a flash image** (`soc.build(flash_image=…)`, `emu/flash.py` partition-table parser); symbol tables
  chosen by image SHA-256.
* **Chip revision** in the eFuse block (`EFUSE_RD_MAC_SYS_2`: minor [3:0], major [5:4] + bit 23).
* **2D-DMA pairing** by PERI_SEL / `mem_trans_en` instead of "next OUT with next IN": this build runs JPEG decodes and
  LVGL's M2M flushes concurrently on the two cores, and the old model crossed them (JPEG bitstream bytes landed in the
  frame buffer).
* **JPEG decoder output**: the codec's registers are still not modelled; when a JPEG transfer is paired, the 2D-DMA
  model finds the JPEG's SOI before the entropy-coded data `jpeg_decoder_process()` feeds it, decodes the image with
  PIL and writes the IN picture (RGB565/888/8888). That is what the MJPEG wallpaper player needs.
* **Virtual CPU speed** (`insn_ns`, default 10 = 100 MIPS): at 100 MIPS this build's start-up (it loads a 4.6 MB CJK font
  in `app_main`) takes 36 s of virtual time, trips the task watchdog six times and has an LVGL-lock wait time out. At
  333 MIPS (the chip runs 360 MHz) it is up in 10.8 s with one task-watchdog warning during the font load; whether the
  unit prints that warning too is [unknown]. The tests use 333 MIPS. Runs stay deterministic at any setting (wall time
  is about the same: ~3 minutes to the home page, then ~20 s per virtual second while the wallpaper animates).
* **USB-Serial-JTAG interrupt** (SERIAL_IN_EMPTY & INT_ENA -> the USB_SERIAL_JTAG line), needed by the interrupt-driven
  `usb_serial_jtag` driver this build installs in `startMode=jtag`.

Not modelled: the 2nd-stage bootloader (its RTC-watchdog setting below is not reproduced), the JPEG codec registers,
PPA (unused by this build at run time: [emu] no PPA register access). The SD image (`build/sdcard.img`) predates this
build: `themes/dark/monitor/network_{up,down}_icon.bin` are missing (logged, harmless).

### 10.2 Hardware questions

**(a) M-Panel pogo contacts.**
* Pins and electrical set-up [static, `vendor_pogopin_start` 0x40016bf8, identical in the March build 0x4001306a]:
  `gpio_config` GPIO46/47/48 (select S0/S1/S2) push-pull outputs, no pulls; `gpio_config` GPIO45 (mux data) **input with
  the internal pull-down enabled**, pull-up off, no interrupt. No LDO call or other power enable belongs to this path.
* Sampling [static, task `pogopin_read` 0x40015916, 4 KB stack, priority 1, core 0]: after the task starts it waits
  `vTaskDelay(300)` = **3 s**, then per scan: for channel 0..7 `gpio_set_level(46, ch&1)`, `(47, ch>>1&1)`,
  `(48, ch>>2&1)`, `vTaskDelay(0)` (a yield only -- the read follows the select change by microseconds),
  `gpio_get_level(45)` -> bit *ch*, `vTaskDelay(1)` (10 ms). A scan takes ~80 ms; scans repeat every 1 s
  (`vTaskDelay(100)`), the rule is applied when the value changes.
* When [static + emu]: 0.13.4 creates the task only if `other_cfg/theme_auto_en` is set -- at the end of the home-UI
  build (0x4001907a) or when the user switches "theme auto switch" on (0x4002a5c0). Otherwise the four pins are never
  configured or read: the owner's unit logs `Pogopin task skipped (theme auto switch disabled)` [emu]. With it on, the
  first sample comes ≥ 3 s after the UI is built, long after LDO channel 4 is on (`vendor_sd_card_init` 0x4001c8dc,
  `esp_ldo_acquire_channel{chan 4, 3300 mV}`, ~0.9 s after reset). The March build created the task unconditionally.
* Rule, 0.13.4 [static 0x400159e2–0x40015c38; bit *n* = channel *n*, the log prints bit 7 first]:
  value **0xFF -> "All pins 1, showing pin_none hint (no panel)"**; else bit 5 = 0 ("3rd from the front") -> theme
  `dark` (+ `pin_dark.bin`, `{"action":"change_theme","id":1}` to the PC); else bit 4 = 0 -> `snowMonster` (id 2); else
  nothing. After a pogo-triggered theme switch the touch controller is reset (0x40010d66: GPIO22 low, 10 ms, high,
  50 ms). The **March build's rule was the opposite for "no panel"** (bit 7 or bit 6 = 0 -> `pin_none`, section 6); the
  theme bits are the same.
* All of the above was also **observed** [emu, `tests/test_stock_0134_pogo.py`: the dump with `theme_auto_en` set to 1
  in memory]: the two `gpio_config` calls (GPIO45 with `pull_down=1`) come right before the task starts, ~4.9 s after
  LDO 4; the first `gpio_get_level(45)` follows 3.0 s later, then one read every 10 ms with the select lines set per
  channel; contacts 0xFF -> `Pogopin changed: 11111111`, `All pins 1, showing pin_none hint (no panel)`; 0xDF -> dark;
  0xEF -> snowMonster (theme reloaded, `Sent theme change to PC: snowMonster (id=2)`, then the GPIO22 touch reset);
  0xFF again -> the `pin_none.bin` hint image. (The first scan came before the home UI had created
  its hint layer, and the hint function returns silently without it, so the first "no panel" showed no image -- a race
  in the vendor code; on the chip the order depends on how long the rest of the UI build takes.)
* Reading of the rule [inferred]: with GPIO45 pulled down inside the chip, "all ones" for an empty connector means the
  contact lines are pulled up on the board and a fitted M-Panel grounds some of them (bit 5 or 4 encodes the theme).
  The owner's unit never runs the read (auto-switch off), so what its panel reads is [unknown].
* Power domain [inferred, not visible in this firmware]: on the ESP32-P4, GPIO39–48 share the VDDPST_5 pad supply
  that boards feed from the on-chip LDO VO4 (channel 4); the vendor enables channel 4 at 3.3 V "for SD power" and its
  SD pins GPIO39–44 work, consistent with VO4 feeding that domain. If so, GPIO45–48 are unpowered until channel 4 is on.
  The vendor never samples before that, so the firmware gives no evidence either way about earlier reads.
* Our firmware's start-up sample (`safemode_esp.c` `hw_pogo`, first thing in `app_main`, bare `gpio_ll`, both pulls
  off, 20 µs settling, before any LDO): **can be invalid** -- (1) channel 4 is not on yet (if VDDPST_5 is VO4-fed the
  pads have no supply); (2) with no pull on GPIO45 an undriven mux output floats where the vendor reads 0; (3) its rule
  (contact 6 or 7 low = removed) is the March rule, which 0.13.4 replaced by "0xFF = no panel". See the list in 10.3.

**(b) GPIO20, GPIO22, GPIO27** (and 21, 17).
* **GPIO27 = LCD reset (ST7701 RESX), active low.** `esp_lcd_panel_dev_config_t.reset_gpio_num = 27` (app_main
  0x4000d9f4); `esp_lcd_new_panel_st7701` configures it as an output, `esp_lcd_panel_reset` -> `panel_st7701_reset`
  drives 0 for one tick and 1 again [static + emu: low 5.8 ms, first DCS packet 110 ms after release]. Same in the March
  build (section 2's "GPIO27 high after boot" is the released reset). It is not a USB line.
* **GPIO22 = touch-controller reset (FT5x06 RSTN), active low.** `esp_lcd_touch_config_t.rst_gpio_num = 22`,
  `levels.reset = 0` (app_main 0x4000e01a); the driver pulses it low for one tick at touch init [emu: 2.4 ms]; the vendor
  pulses it again after a pogo theme switch (above).
* **GPIO21 = touch INT**: input, falling-edge interrupt type, no pulls; no ISR or callback is registered (LVGL polls)
  [emu].
* **GPIO20 = "refresh monitor" debug output** inherited from Espressif's `mipi_dsi` example
  (`example_bsp_init_refresh_monitor_io` in the March build's recovered names; 0.13.4: `ESP_ERROR_CHECK` text
  `gpio_config(&monitor_io_conf)`): configured as a push-pull output at the very start of `app_main`, level 0, never
  written again in either build (no refresh callback toggles it) [static + emu]. No board function is visible; likely
  a test point or unconnected [inferred].
* **GPIO17 (TE)**: the March build configured it (input, pull-down, falling-edge ISR); 0.13.4 never touches it [emu],
  although the panel is still told to drive TE (`35 00`).

**(c) Panel bring-up** [emu, app_main 0x4000d6da; virtual ms of a 100-MIPS run in brackets -- the gaps between steps
are the firmware's own delays]:
`gpio_config(GPIO20)` -> LDO **channel 3 @ 2500 mV** (MIPI D-PHY, "MIPI DSI PHY Powered on") -> LEDC set up with duty 0
-> DSI bus 0, **2 data lanes, 500 Mbps per lane** (a float in IDF v5.5.3), default PHY clock -> DBI IO (virtual channel
0, 8-bit commands/parameters) -> DPI panel: **20 MHz**, RGB565, 3 frame buffers (March: 1 with 2D-DMA), 480x480,
**HSYNC 10 / HBP 20 / HFP 30, VSYNC 10 / VBP 30 / VFP 30** (≈ 67.3 Hz) -> `esp_lcd_new_panel_st7701` (40-entry vendor
table, reset GPIO27, 16 bpp) -> reset pulse [323–329] -> `vTaskDelay(10)` -> `esp_lcd_panel_init` [439]: set maximum
return packet size, DCS read RDDID (logged as `LCD ID: …`; the bytes are the emulated panel's placeholder, the code
goes on whatever they are), the table, sleep-out `11` [439], then after the table's
120 ms delay `35 00` (TE on, V-blank only), `44 00 C8`, `29` [558] -> `vTaskDelay(20)` -> backlight duty 8191 [759]
-> `vTaskDelay(5)` -> `esp_lcd_panel_disp_on_off(true)` = `29` again [809] -> `vTaskDelay(10)` -> "LCD initialization
completed" [909].
* Init table vs `re/st7701_init_capture.json` (March): the first 43 packets are identical; **`44 00 77` became
  `44 00 C8`** (DCS set_tear_scanline: line 119 -> 200); the March capture's four trailing packets (`FF 77 01 00 00 10`,
  `C7 00`, `FF 77 01 00 00 00`, `36 00` -- mirror/MADCTL from `esp_lcd_panel_mirror`) are gone. 46 packets in all.
* Backlight: **GPIO23, LEDC low-speed timer 0 / channel 0, 13-bit, 5 kHz, active high** (`flags.output_invert` = 0) --
  in both builds (the March trace shows 5000 Hz too). Duty 0 until "Step 3", then 8191. At run time brightness *p*%
  maps to duty `1228 + p * 69.6` (0x4000d626: 15 %..100 %); "off" is duty 0 (0x4000d6c0).

**(d) Screen-off** [static 0x40012976 + emu]: an LVGL timer every 500 ms (created at 0x40019736) compares
`lv_display_get_inactive_time()` (touch activity) with the timeout chosen by `screen_off_idx`: table 0x400e3a04 =
**60 s, 180 s, 600 s, 1800 s** for idx 0..3 (60 s if out of range), only while `screen_off_en` is set.
* Sleep: remember the current brightness (80 % if it was ≤ 4 %), **backlight duty 0** (`ledc_set_duty(0,0,0)` +
  update), log `Screen off (inactive … ms >= … ms)`. **No DCS command** (no `28`/`10`), no DPI/DSI stop: the panel keeps
  refreshing and LVGL keeps running.
* Wake: the first touch (inactive time drops below the timeout) restores the remembered brightness, `Screen on (touch
  detected, …)`. The touch is not swallowed by this logic [inferred: no input filtering in the path].
* Host link: the CDC line-state callback (0x4001cd22 -> 0x40016afa) applies the same backlight-off when **DTR drops**
  after having been up (`Host disconnected, forcing screen off`) and restores it when DTR returns
  (`Host reconnected, restoring screen`) [emu, `test_host_disconnect_turns_the_backlight_off`].

**(e) USB.**
* Normal boot (`startMode=otg`) [emu]: the USB-Serial-JTAG stays on the connector (chip default) through the whole
  start-up; only when the UI is built (virtual 10.8 s at 333 MIPS; on the unit "after the UI", seconds after reset,
  exact time [unknown]) the CDC start (0x4001e324) writes `LP_SYS.USB_CTRL |= 1` (`sw_hw_usb_phy_sel`), `|= 2`
  (`sw_usb_phy_sel`: USB_OTG11 -> FSLS PHY 0, the USJ's pads) and `USB_SERIAL_JTAG.CONF0 &= ~usb_pad_enable`
  (0x4200 -> 0x0200, pull-up bit untouched), then `tinyusb_driver_install` (esp_tinyusb with `usb_new_phy`) and
  `tusb_cdc_acm_init` -- the March button's sequence (section 8), now automatic. A host sees `303a:1001` from reset, then
  it detaches and `303a:4003` enumerates.
* Descriptors [emu]: **VID 0x303A PID 0x4003** (esp_tinyusb default PID with CDC and MSC compiled in; March 0x4001),
  bcdDevice 0x0100, bcdUSB 2.00, class EF/02/01, EP0 64; strings "Espressif Systems" / "Espressif Device" / "123456"
  (no interface string; March had "Espressif CDC Device"); one 75-byte configuration, **bmAttributes 0xC0**
  (self-powered, no remote wake-up; March 0xA0), 100 mA; IAD + CDC-ACM: interface 0 notify EP 0x81 (8 B), interface 1
  bulk 0x02/0x82 (64 B); full speed. Logged as `CDC only (runtime override, MSC storage not init)`.
* `startMode` [static app_main 0x4000d6fe–0x4000de66, `vendor_nvs_get_startmode` 0x4001ed72]: missing/unreadable ->
  `otg`. **`otg`**: as above. **`jtag`** (one boot): `LP_SYS.USB_CTRL |= 1, &= ~2` (USJ on PHY 0), `CONF0 |=
  usb_pad_enable`, `usb_serial_jtag_driver_install`, log output redirected to the USJ, TinyUSB never started; NVS is
  rewritten to `otg` during that boot. **`msc`** (one boot): normal UI plus the SD card as a USB mass-storage device
  (`startMode=msc: LVGL UI + USB MSC`), also reset to `otg` at once; leaving it restarts (`MSC exit: restarting to
  normal mode`). The firmware never sets LP_SYS `FORCE_DOWNLOAD_BOOT` (no write to 0x50110008) [static].
* Update mode [emu, tapped through the UI]: Settings -> **Enter Flash Mode** -> "Firmware Update / Restart and enter
  firmware update mode?" -> Confirm: NVS `startMode=jtag` (0x40010e1a), `{"action":"update_openWeb"}` sent to the PC
  over CDC (the PC app opens the web flasher), "Rebooting...", TinyUSB stopped (`USB Composite Device stopped`),
  `Entering flash mode, restarting...`, `esp_restart()` (2.7 s after Confirm). The next boot is the `jtag` boot above:
  full UI, USB-Serial-JTAG on the connector, no CDC, and the flag already cleared -- esptool then resets the chip into
  ROM download mode over the USJ itself (`tests/test_stock_0134_jtag.py` boots the dump with the flag set: USJ present
  and carrying the log, no TinyUSB, flag back to `otg`). "Restart as JTAG" sets the same flag and asks for a power
  cycle instead. The owner's NVS still holds an erased `startMode=jtag` entry next to the live `otg` one -- presumably
  left by the update-mode boot used for the read-out in section 9 [inferred].

**(f) Touch** [emu]: legacy I2C driver, **I2C0, SDA GPIO7, SCL GPIO8, internal pull-ups on, 400 kHz**; FT5x06 at
0x38 through `esp_lcd_panel_io_i2c` (control phase disabled, 8-bit register addresses); `esp_lcd_touch_ft5x06` with
x_max = y_max = 480, **rst GPIO22 (active low), int GPIO21 (falling edge), swap_xy = mirror_x = mirror_y = 0**, no
coordinate callback. Init writes (register file of the emulated FT5x06 after boot): `80`=70 (touch threshold),
`81`=60 (peak), `82`=16 (focus), `83`=60 (water), `84`=10 (temperature), `85`=20 (difference), `87`=2
(enter-monitor delay, s), `88`=12 (active period, ms), `89`=40 (monitor period, ms).

**(g) Other differences from the March build that touch hardware assumptions.**
* Pins otherwise unchanged [emu]: SD (CLK 43, CMD 44, D0–3 39–42, LDO 4 @ 3.3 V, 4-bit, 40 MHz), touch I2C 7/8,
  backlight 23, resets 27/22, touch INT 21, pogo 45–48.
* Flash: 0.13.4 runs the SPI1 (driver) clock at **40 MHz** (`SPI_MEM_CLOCK` = 0x10001: 80 MHz core / 2) where the March
  build used 80 MHz (`clk_equ_sysclk`) [emu]; consistent with the header field. DIO and 8 MB in both. The unit's
  bootloader (unchanged since March, IDF v5.5.1, header 80 MHz DIO) is what loads either app.
* PSRAM: 32 MB, 200 MHz in both [emu]. The MPLL/PSRAM LDO (channel 2) was requested at 1800 mV by 0.13.4 on a v1.3
  chip versus 1900 mV by the March build on blank (v0.0) eFuses [emu]; that IDF picks the voltage by chip revision is
  [inferred].
* Watchdogs (app): task watchdog `esp_task_wdt_init({5000 ms, idle_core_mask 3, trigger_panic false})` [static
  0x400b20b4] -- both idle tasks watched, **no panic**: a warning and the app goes on [emu] (TIMG0: stage 0 interrupt at
  5 s, stage 1 system reset at 10 s, never reached while the warning handler feeds it);
  interrupt watchdog 300 ms (TIMG1: 300 ms interrupt, 600 ms system reset); RTC watchdog switched off during start-up.
* Watchdogs (the unit's 2nd-stage bootloader) [static, `bootloader.bin` 0x4ff2a604 / 0x4ff29fba]: it disables the
  flash-boot protection of the RTC watchdog and MWDT0, then **starts the RTC watchdog with stage 0 = 9 s, action
  RESET_RTC** (`CONFIG_BOOTLOADER_WDT_ENABLE`, 9000 ms: `wdt_hal_config_stage(stage 0, 9 · f_slow ticks, 4)`), and enables
  the super-watchdog auto-feed (LP_WDT `SWD_CONFIG` bit 18). ESP-IDF apps switch that RTC watchdog off in their
  start-up unless `CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE` is set. The emulator does not run the bootloader, so
  this 9 s window is not modelled.
* Display/graphics: TE no longer used, tear scan line 200, triple frame buffers, LVGL through `esp_lvgl_adapter`
  (`TRIPLE_PARTIAL`; "+ PPA" in its log, but the PPA's registers are never touched), the hardware JPEG decoder now
  plays an MJPEG wallpaper (`/sdcard/wallpaper/dynamic_0000.mjpeg.avi`, 480x480 @ 30 fps) and decodes album covers.
* USB/CDC auto-start, PID 0x4003, self-powered attribute, `startMode` `jtag`/`msc` one-shot (above). Screen-off and
  host-disconnect backlight-off are new. The pogo "no panel" rule is inverted and gated by `theme_auto_en`.

### 10.3 Consequences for m80fw

Our assumptions as written in `firmware/components/board/include/board_pins.h`, `board_*.c`, `main/main.c` and
`docs/contracts/safemode/README.md`:

| # | m80fw assumption | 0.13.4 says | verdict |
|---|---|---|---|
| 1 | `BOARD_LCD_RST_GPIO -1`, no panel reset ("stock does not reset the panel via a known pin") | GPIO27 is the ST7701 reset, active low, pulsed by the vendor on every boot | **contradicted** -- set `reset_gpio_num = 27`; without it the panel relies on whatever the pin floats to after power-up and is never reset after `esp_restart()` (blank screen risk) |
| 2 | `BOARD_TOUCH_RST_GPIO -1` | GPIO22 is the FT5x06 reset, active low | **contradicted** -- set `rst_gpio_num = 22` |
| 3 | `BOARD_TOUCH_INT_GPIO 21`, polled | GPIO21 falling-edge INT; 0.13.4 polls as well | confirmed |
| 4 | GPIO20/22/27 "unknown, left untouched" | 20 = example's refresh-monitor output, held low; 22/27 = resets | resolved; holding GPIO20 low like both vendor builds is the known-good state (its board use is [unknown]) |
| 5 | backlight GPIO23, LEDC ch0, 13-bit, active high, **2500 Hz** | 5000 Hz in both builds | frequency **contradicted** (harmless); the rest confirmed |
| 6 | DSI 2 lanes, 500 Mbps, LDO 3 @ 2.5 V, DPI 20 MHz and the porches in `board_pins.h` | identical | confirmed |
| 7 | vendor init table (March capture) | identical except `44 00 C8` (tear scan line) in 0.13.4 | confirmed (TE is unused by m80fw, so the difference does not matter) |
| 8 | `board_display_sleep`: DCS display-off + sleep-in | the vendor never sleeps the panel: screen-off is backlight duty 0 only | **unknown** on hardware (plausible ST7701 usage, no vendor precedent); backlight-only off is the proven path |
| 9 | safe mode: pogo sampled first in `app_main`, bare `gpio_ll`, pulls off, "contact 6 or 7 low = M-Panel removed" | vendor samples only with LDO 4 long on, GPIO45 pull-down on, rule "0xFF = no panel" (0.13.4; the March rule was the one we copied) | **contradicted** (rule, pull) / **unknown** (whether the pads read before LDO 4 is on). On this board a removed panel probably reads 0xFF, which our rule calls "present", so the trigger would never fire; a panel grounding contact 6 or 7 would force safe mode on every boot. Acquire LDO 4 @ 3.3 V first, enable GPIO45's pull-down, settle a few ms, use `v == 0xFF`, and keep the trigger advisory until it is checked on the unit |
| 10 | main.c log "M-Panel not detected" when `(pogo & 0xC0) != 0xC0` | same inverted rule | **contradicted** (cosmetic) |
| 11 | hw profile USB switch: `USB_CTRL` bit 0 then bit 1 set, `USJ CONF0 &= ~usb_pad_enable` | the same sequence, now used automatically after the UI is up | confirmed; the vendor keeps the USJ on the bus for the whole start-up (seconds), as our safe-mode rule requires |
| 12 | flash 8 MB DIO, app default 80 MHz | 0.13.4 uses 40 MHz; the March build ran 80 MHz on the same flash | 80 MHz confirmed working by the March build [inferred]; why 0.13.4 dropped to 40 MHz is [unknown] |
| 13 | PSRAM 32 MB @ 200 MHz | same | confirmed |
| 14 | chip: IDF v5.5.1 defaults (min rev ≤ v1.3) | unit is v1.3, vendor requires ≥ v1.0 | confirmed compatible |
| 15 | RTC watchdog: m80fw arms its own (20 s) after start-up | the unit's bootloader starts it with 9 s RESET_RTC; IDF start-up disables it | compatible as long as m80fw does not set `CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE` (then it would have to feed within 9 s of reset); not modelled by the emulator |
| 16 | SD: SDMMC slot 0, pins 39–44, LDO 4 (sd_pwr_ctrl) | same pins, LDO 4 @ 3300 mV (direct `esp_ldo_acquire_channel`), 40 MHz | confirmed |

Corrections from the first flash (hw-fix1; docs/contracts/safemode "USB in safe mode"): row 11's hand-back the other
way round is not just the mirror of the switch -- `esp_restart()` on the P4 is a CPU reset that leaves USB_OTG11
connected and the PHY mux as it was, so putting the mux back without a disconnect leaves the host talking to the old
device (the unit: no 303a:1001 in safe mode); the vendor's working hand-back stops TinyUSB first (USB_WRAP pull-down
override, DCTL.SftDiscon, clocks off) and attaches the USB-Serial-JTAG seconds later. And m80fw's former "restart into
the ROM downloader" (LP_SYS FORCE_DOWNLOAD_BOOT + `esp_restart()`, marked [inferred] in safemode_esp.c) does not work:
the P4 ROM's `main()` takes the boot mode from `GPIO_STRAP_REG` only and a CPU reset does not latch the straps again
[static, ROM; hardware: it booted m80fw]. The FT5x06 answers on I2C 10 ms after its reset but reports no touch then
[hardware: `touch no_finger, 20 ms` with a finger on the screen].

From m80fw 0.1.1 on the unit (hw-fix2; `~/m80-update-0.1.1`, read-only; docs/contracts/safemode, amended): row 11's
`USJ CONF0 &= ~usb_pad_enable` alone is **not** a disconnect -- the pad going off does not drop the D+ pull-up, and
with the mux left on PHY 0 the Mac kept 303a:1001 listed for the seconds the pad was off and never reset it
[hardware: the safe-mode Flash mode button, then layer (b)];
the console's disappearance at a normal start comes from the mux switch. An RTC-domain reset (RWDT RESET_RTC) is a
disconnect; the console was back 0.68 s later carrying every line, while after layer (a)'s re-attach it was enumerated
(`host_ms` 1688) but carried no line in 25 s [hardware; cause unknown]. The touch controller reports chip 0x64,
firmware 0x31, vendor 0x11 and gives its first valid report ~1.6 s after a reset (1589-1609 ms in three boots,
power-on and software resets alike) [hardware]; a finger held from before plug-in was not reported then [hardware;
FocalTech start-up calibration taking it into the baseline is the likely reason, inferred]. The LCD reads ID
`FF FF FF` (the emulator models `FF 77 01`, left so: note only, docs/contracts/hw-align "Emulator") and `esp_lcd_panel_swap_xy` logs "swap_xy is not supported by this panel"
on every start (harmless: the ST7701 driver has no swap) [hardware]. `app_main` starts ~1.59 s after power-on, Home
at 3.63 s [hardware].

Still open: what the owner's M-Panel reads on the contacts (the stock firmware on this unit never reads them), whether
GPIO45–48 read correctly before LDO 4 is on, what (if anything) GPIO20 is wired to, whether the panel's RESX has a
pull-up of its own, and how long the unit really takes to reach the CDC switch.
