# Firmware updates from MASS80 Manager: feasibility (macOS, Windows)

Study for `docs/contracts/fw-update/`, 2026-11-14. No device was touched: no port was opened, nothing under
`tools/hw/` was run, and the probe programs were compiled but never executed. Windows: documentation only,
**unverified on Windows**. m80fw 0.1.1's flash mode is unproven on hardware; each conclusion says whether it depends
on it.

Markers: **O** observed on this unit (the owner's first-flash records, `~/m80-first/`, esptool 5.6.0); **S** read in
source or binaries; **X** tried here (compile only); **D** documented; **?** unknown.

## Recommendation

Build (a): the service `m80d` writes only the `factory` slot through the ROM downloader over USB-Serial-JTAG, using
**espflash 4.7.0 as a library** (MIT OR Apache-2.0, about 1.7 MB, and the same flasher stub, byte for byte, that
esptool 5.6.0 ran on this unit, X). It runs inside a small crate of ours that re-implements the `tools/hw` guards:
console only (VID:PID and the chip's MAC), one open per session, writes only inside 0x10000–0x510000, boot-region
compare, watchdogs off at connect, MD5 and read-back verify. The way in is REBOOT `bootloader` (flash mode, 0.1.1 and
later), with a guided "plug it in while I watch" catch in the app as the always-available route and the recovery.
This holds whatever 0.1.1 does on hardware: if flash mode fails, the catch becomes the normal route (one replug per
try, same code). Do not build (b), which still needs (a) for recovery; defer (c), A/B OTA, as an optional one-time
migration for the owner to decide. Fallback, if espflash misbehaves on the unit: an esptool 5.6.0 sidecar driven as
`tools/hw` drives it (about 63 MB, GPL-2.0-or-later).

## 1. What was read and tried

* **Read:**
  * `tools/hw` and FIRST-FLASH (`flash-2`).
  * Safe-mode contract, `safemode_usb.c` and `safemode_esp.c` (`hw-fix1`).
  * FINDINGS §7–10.
  * On `flashmode-fw`: the control channel, "Firmware versions", Enter flash mode.
  * The lifecycle and profiles contracts, IPC, `m80-link`.
  * esptool 5.6.0 (`.venv`).
  * espflash 4.7.0 and 4.5.0 sources, changelog, P4 issues.
* **Compile-only probe** (session scratchpad, never run): enumerate, pick `303a:1001`, open once, `Connection::new` →
  `Flasher::connect` → `device_info`, `security_info`, `read_reg`, `checksum_md5`, `write_bin_to_flash`. espflash
  4.5.0 builds on the workspace's Rust 1.90; 4.7.0 needs 1.95 (builds with `--ignore-rust-version`). Release binary
  (aarch64, thin LTO, stripped) 2.11 MB against 0.37 MB for serialport alone; 118 crates, all permissive except
  `serialport` (MPL-2.0, already a host dependency).
* **Stubs:** the SHA-256 of the decoded text and data of espflash 4.7.0 `esp32p4rc1.toml` equals esptool 5.6.0
  `stub_flasher/2/esp32p4-rev1.json` (esp-flasher-stub v1.4.1). esptool used that one on the unit: it uploaded a stub
  and printed no legacy-stub note (O). espflash 4.5.0 ships an older stub, from esptool's legacy `stub_flasher/1`.
* **Vendor `bootloader.bin` strings (S):**
  * it boots OTA slots ("No factory image, trying OTA 0");
  * it rejects corrupt apps ("Image hash failed - image is corrupt", "No bootable app partitions");
  * it contains no rollback text, so rollback is probably not built in.

## 2. Mechanisms

| | (a) host writes `factory` through the ROM downloader | (b) self-update, no OTA | (c) A/B OTA |
|---|---|---|---|
| Changes | m80d feature and crate, app UI; the firmware needs nothing | a RAM-only copier in m80fw: IRAM code, interrupts off, image staged in PSRAM, because nothing in flash may run while `factory` is erased | a new partition table (`ota_0/1`, `otadata`), written once through (a); m80fw gets a receiver and boot confirmation |
| Brick risk | half-written slot → bootloader rejects it → no m80fw → the ROM console stays on the bus: the easiest recovery state (S; halt or loop **?**). A valid but broken image → safe mode, otherwise the catch (O: reset 218 ms after the console appeared, 0.1.0) | power loss mid-copy → corrupt slot, recoverable **only** through (a) | the old slot boots until `otadata` flips. The migration's 4 KB table write is the one risky moment, and (a) recovers it: the ROM needs no table |
| Experience | the screen stops; about 20 s; progress only in the app | progress on the keyboard; 5–15 s with everything stopped (estimate) | progress on the keyboard, no USB hand-over, no Windows serial |
| Effort | medium: `tools/hw` logic ported to Rust | high, bespoke | medium on top of (a); breaks "the boot region is never touched" |

**Who runs (a): the service.** It owns every keyboard port (its discovery never picks `303a:1001`,
`UsbFilter::matches`), can pause its link supervisor so nothing reopens the reused port name, knows the identity
from HELLO, and outlives the app window (lifecycle). Run espflash, which blocks, on a dedicated thread, as a job with
a progress topic like `files.push` / `transfers`. While the service is stopped or `wrong_version`, the same code runs
as a one-shot `m80d fw … --json`, as the bridge runs `m80d diagnose`. The app process is the wrong host: it must stop
the service to free the port, and quitting it mid-write kills the write.

**About (c).**

* Two 3 MiB slots plus `storage`, coredump and `otadata` fit in 8 MB (0x620000 onwards is unpartitioned today; m80fw
  0.2.0 is 1.12 MB).
* `ota_0` at 0x10000 keeps the running image in place.
* There is no bootloader rollback, so m80fw's boot counter would have to flip `otadata`.
* `restore-stock.sh` already rewrites differing regions; `flash-app.sh`'s table guard would need the second table.

## 3. Rust flashing stack

**espflash 4.7.0** (2026-10-29; `default-features = false, features = ["serialport"]`).

* P4 rev < 3.0 arrived in 4.4.0 (2026-04, #922). P4 fixes in every release since: 4.5.0 (#1043), 4.6.0 (#1063),
  4.7.0 (stub v1.4.1, #1060). Pin the exact version.
* The repository is active (pushed 2026-11-13, 38 open issues). The open P4 issue #1038 is USB-OTG HS, not our path.
* Stub: `revision < 300` → rc1 (`flasher/stubs.rs:70`), and v1.3 = 103. An unreadable revision defaults to the rev 3
  stub: refuse when the revision is unknown.

| need (`tools/hw`) | espflash 4.7.0 |
|---|---|
| open once, never by name | `Connection::new(port, UsbPortInfo, after, before, baud)` takes a port **we** opened (`connection/mod.rs:242`); the library opens none itself (`serialport::new` only in `cli/`); retries reuse the handle |
| USB-JTAG reset | PID 0x1001 or `UsbReset` → `UsbJtagSerialReset` (`connection/reset.rs:174,304`): 100 ms idle, 100 ms IO0, reset, as esptool, so the catch should work (**?**) |
| port guard | not provided; ours, before the open |
| app at an offset, header untouched | `write_bin_to_flash(0x10000, data)` (`flasher/mod.rs:1186`), padded to 4 bytes |
| nothing outside `factory` | the API also has `erase_region`, `erase_flash` and eFuse writes; the wrapper must not expose them |
| verify | MD5 per segment (`target/flash_target/esp32.rs:250`); `checksum_md5`; `read_flash` to a file |
| identity, security | `device_info()` (chip, revision, MAC, flash size), `security_info()` (flags, crypt count, key purposes, chip id); **JEDEC id not exposed** (`spi_command` private) |
| stay in the downloader | `ResetAfterOperation::NoResetNoStub`; the final hard reset is explicit |
| watchdogs | the RTC WDT is disabled only in each write's `begin()` (`esp32.rs:86–106`); **no super-watchdog auto-feed**, which esptool sets (`esp32p4.py:255–271`) |

**This matters on m80fw.** m80fw arms a 20 s RTC watchdog (`RESET_SYSTEM`) on every boot, flash mode included
(`safemode_esp.c:77,145–154,383`). A USB-JTAG reset does not reset it (esptool, `esp32p4.py:256`). A session that
reads, prompts or backs up before its first write is reset out of the downloader 20 s after the last feed, and a full
8 MB read took 46–49 s (O). esptool switches the watchdog off right after sync. Our wrapper must do the same at
connect, with `Connection::write_reg` on `0x5011_6018` / `0x5011_6000`, plus the auto-feed bit.

**MSRV.** espflash 4.7.0 needs Rust 1.95; the workspace pins 1.90.

* Raise the toolchain (recommended).
* Or pin 4.5.0: it builds on 1.90, but its stub never ran on this unit and its licence provenance is murkier.

**Alternatives.**

* probe-rs over JTAG needs WinUSB on Windows and gains nothing.
* WebSerial (the vendor's web flasher) does not exist in WKWebView.
* esptool sidecar: official standalone 5.6.0 archives are 62.9 MB (macOS arm64) and 64.8 MB (Windows) (D).
  * GPL-2.0-or-later: ship it as a separate program with its licence and source.
  * Every embedded binary must be signed with the hardened runtime for notarisation.
  * It reopens the port by name for each command, so the catch needs our own frozen entry point, as in
    `hw_catch.py`.

## 4. macOS and Windows

* **Drivers.**
  * macOS: none (D).
  * Windows 10/11: the CDC interface of `303a:1001` and m80fw's `303a:4001` bind to the inbox `usbser.sys`
    (D, Microsoft).
  * The JTAG interface needs WinUSB only for debugging, never for flashing (D, Espressif). Windows 7/8: out of scope.
* **Names.**
  * macOS gives the console and the link port the same `/dev/cu.usbmodem21401` (O).
  * Windows assigns COM numbers per (VID, PID, serial number). The console's serial number is the chip's MAC (D,
    Espressif; P4 listed), so the two ports get different COM numbers.
* **Identity before opening.** `serialport` 4.10.1 enumerates without opening (VID, PID, serial, product; feature
  `usbportinfo-location` adds the port chain on macOS and Windows, S). Chain: link serial `M80-<12 hex>`
  (`transport.rs:75`) and HELLO `device_id` → a console whose serial is that MAC → the eFuse MAC after sync. `nusb`
  0.2.9 can watch hot-plug instead of polling (D, not tried).
* **Hubs and docks.** The keyboard has its own hub (screen module plus `4d57:0080`). A dock adds enumeration delay;
  the one catch on record went through a dock (O). After a lost race, advise a direct port.
* **Signing and sandboxing.**
  * No permission prompt for serial on either system.
  * The App Sandbox would need `com.apple.security.device.serial` (and `.usb`). The App Store is already ruled out,
    so Developer ID, hardened runtime and notarisation need no entitlement.
  * Windows: unsigned builds meet SmartScreen; no driver package.
* **Sleep.** Hold an assertion for the whole job: `IOPMAssertionCreateWithName(PreventUserIdleSystemSleep)` on macOS,
  `SetThreadExecutionState(ES_SYSTEM_REQUIRED)` on Windows. A lid close still sleeps the machine: treat it as a pulled
  cable.

## 5. Safety design inputs

Checks, in `flash-app.sh` order. Every refusal comes before the first write.

1. **Image:** valid (magic, segment checksum, appended SHA-256, no trailing bytes); chip id 18; revision range
   includes v1.3; header 8 MB / DIO / 40 MHz; at most 0x500000; project `m80fw`; not the `test` build (its hook text
   is in the image); build id from descriptor offset 144; signature (section 6).
2. **Before the reboot:** record HELLO `device_id`, `fw_ver`, `build`; pause the link supervisor; lock (one job, no
   app or service update meanwhile); sleep assertion; journal.
3. **Port:** only `303a:1001` with the expected serial (and the link port's location, when known), opened at once
   after enumeration, exactly once, from the reset to the final hard reset; never by a remembered name.
4. **After sync:** watchdogs off first; ESP32-P4, this keyboard's recorded revision, MAC equal to `device_id`, 8 MB;
   security flags 0, chip id 18.
5. **Boot region:** 0x2000–0x9000 equals the embedded SHA-256 of the vendor `bootloader.bin` and
   `partition-table.bin`, which the unit holds byte for byte (FINDINGS §9), or the user's backup; `factory` at
   0x10000, size 0x500000.
6. **Write:** only `write_bin_to_flash(0x10000, image)` inside the declared window, as in `EspToolBase.write_flash`.
7. **After:** MD5 verify, `checksum_md5`, boot region again; hard reset; the link port returns with the same serial;
   HELLO `build` equals the image's; INFO `boot_count` 1 → 0 at 30 s means "confirmed".

| event | effect | the app |
|---|---|---|
| any refusal | nothing written | explain; a replug returns the old firmware |
| cable pulled, sleep, or watchdog mid-write | slot corrupt; rejected; ROM console at each start | journal says `writing` → recovery: catch (no race when no m80fw runs), rewrite from the cached image |
| verify mismatch | slot suspect | one rewrite on the same connection, then stop in the downloader and offer retry or the previous image |
| app killed | none: the service continues | reattach to the job |
| service crash | launchd or the Run key restarts it | the journal drives the recovery prompt |
| new image never confirms | safe mode after 3 unconfirmed boots (exists) | offer the previous image |

**Recovery ("plug it in while I watch")** is `hw_catch.py` as UI. A console already present means no catch is
needed. Otherwise: "Unplug" (every `4d57:` / `303a:` device gone), "Plug in" (poll at most every 20 ms, or hot-plug;
open and reset the moment `303a:1001` appears). Results: caught; lost the race (try again, no limit); never appeared
(cable or port). Time out after 60 s, because the service outlives the window.

**Survives restarts.** A journal in the service's data directory, fsynced at each stage (job id; MAC, revision, flash
size; from-build; target version, build, SHA-256; stage `prepared` … `writing`, `written`, `verified`, `reset`,
`confirmed` / `failed`; times), plus the cached target and previous images until confirmed, and the per-keyboard
identity record.

**Stock backup.** Not needed for m80fw → m80fw safety: the embedded hashes give the same guard. At a first install
from stock, strongly offer it, declinable only explicitly: only then can stock 0.13.4 be read, and it is not
redistributable (the vendor publishes other builds). It costs two 8 MB reads, about 95 s (O).

**User data.** A `factory` write touches neither NVS nor SD, and flash mode is safe mode (no SD, no NVS writes).
Profiles are host-owned and re-sent at HELLO. Stored blobs carry `v` and fall back to defaults on an unknown version,
so a downgrade resets settings rather than failing. Make that rule mandatory in the contract. No migration hook is
needed now.

## 6. Images

* **Bundled**, one image per app release (+1.1 MB): compatible by construction. The v1 default.
* **Local file** (developer mode): all image checks apply, with a warning when unsigned. The `sdkconfig` checks of
  `preflight.sh` need the build directory and stay in `tools/hw`.
* **Downloads.** A manifest:

  ```
  {schema, seq, version, build, image: {url, size, sha256}, chip_id, rev_min, rev_max, flash, proto, min_app}
  ```

  * Plus a detached minisign signature: Ed25519 via `minisign-verify` 0.3.0 (MIT), the public key compiled into the
    app, the secret key offline. It is the scheme Tauri's updater uses.
  * The SHA-256 gives integrity; only the signature gives authenticity.
  * The app refuses a `seq` lower than the last one seen.
* **Compatibility.** The link negotiates only the protocol major: `proto` ≠ 1 → `Incompatible` (`handshake.rs:81`);
  features ride on `caps`. Refuse images whose `proto` differs from the app's: afterwards only the on-keyboard Enter
  flash mode or a catch would reach the keyboard. `min_app` covers new features.
* **Downgrades:** never offered automatically. Allowed from a local file or the cached previous image, with the
  settings warning.
* **Secure Boot and flash encryption** are off, with no key blocks (FINDINGS §9; flags `0x00000000`, O). Any valid
  image boots. Authenticity lives only in the app: it protects against tampered downloads, not against someone with
  USB access. Do not enable either.

## 7. On the keyboard

* **Existing:** About → "Enter flash mode" (`flashmode-fw`), REBOOT `bootloader` and the safe-mode Flash mode button
  lead to flash mode: the console on the bus and "FLASH MODE / Ready to install firmware". The tool's USB-JTAG reset
  then stops the firmware.
* **The screen** after that is dark or shows the last picture, **?** (FIRST-FLASH 2.3, U7.3). No progress is possible
  on the keyboard.
* **Additive suggestions:** a `caps` entry `flash_mode`, so the app picks REBOOT or catch without version tables
  (0.1.0 lacks it → catch); optionally a REBOOT key for a "keep it plugged in" line on the flash-mode screen, useful
  only if the panel keeps its picture.
* **No "update complete" record is needed:** HELLO `build`, INFO `boot_count` / `reset_reason` and the host's journal
  already say everything.

## 8. Open questions

**For the owner**

1. Backup: required at the first install from stock, or only offered? Should the app offer "restore stock"?
2. v1 image sources: bundled only, or also downloads (hosting, key custody) and local files?
3. Downgrades allowed?
4. Raise the host toolchain to Rust 1.95 for espflash 4.7.0?
5. First install from stock through the app? Stock's Enter Flash Mode reaches the same downloader (O).
6. A/B OTA later, at the price of one partition-table rewrite?

**Only hardware can answer**

1. Do REBOOT `bootloader`, About → Enter flash mode and the safe-mode button give a resettable console (0.1.1,
   U7.3 and U7.4)?
2. Screen during the downloader: dark or frozen?
3. Does the new m80fw start after the tool's hard reset without a replug? The tools always replugged.
4. espflash on the unit: connect, stub, write, MD5, read-back, speed (esptool: 1,027,744 bytes in 7.1 s), catch
   latency (esptool: 218 ms).
5. Does m80fw's RTC watchdog survive the reset into the downloader?
6. With an empty or corrupt `factory`: halt or loop, and does the console stay enumerated?
7. Is the console's USB serial number the MAC on this unit?
8. Windows, all of it.

## Sources

* esptool 5.6.0 (`.venv/.../esptool/targets/esp32p4.py`, `loader.py:175–271`, `stub_flasher/2/README.md`):
  https://github.com/espressif/esptool/releases
* espflash 4.7.0 and 4.5.0 (crates.io):
  https://github.com/esp-rs/espflash/blob/main/CHANGELOG.md ; issue #1038
* esp-flasher-stub v1.4.1: https://github.com/espressif/esp-flasher-stub/releases/tag/v1.4.1
* Espressif:
  https://docs.espressif.com/projects/esp-iot-solution/en/latest/usb/usb_overview/usb_serial_jtag.html ;
  https://docs.espressif.com/projects/esp-iot-solution/en/latest/usb/usb_overview/usb_device_const_COM.html
* Microsoft, `usbser.sys`:
  https://learn.microsoft.com/windows-hardware/drivers/usbcon/usb-driver-installation-based-on-compatible-ids
* serialport 4.10.1 (`src/lib.rs:819`, `src/posix/enumerate.rs`, `src/windows/enumerate.rs:196`); nusb,
  minisign-verify: crates.io.
