# Contract: firmware update from the desktop app (`fw-update`)

> Written by the fw-update contract author (2026-11-15). Nothing here is built. Built on
> `docs/research/fw-update.md` (2026-11-14); where this contract departs from it, "Notes on the research" says so.
> Every point marked **decided by the author** is listed in "Review record" to be confirmed.
>
> **Amended on 2026-11-15** with the design's answers to FU-D1 to FU-D7 (design fe1e80f, branch `design-system`; the
> strings are settled, the looks await the owner's approval): "The design's answers (2026-11-15)" below. Strings and
> rules only: no kind, field, type or file format changed. **Amended again the same day** with the design's answers to
> the conflicts FU-DC1 to FU-DC7 (design 0a55812, same branch; FU-DC5's rule change approved by the maintainer):
> "The design's answers to the conflicts (2026-11-15)" below.

The owner asked (2026-11-14, `docs/contracts/GAPS.md` row 31) for firmware updates from MASS80 Manager instead of
`tools/hw`. This contract makes the app write a newer m80fw into the keyboard's one app slot (`factory`, 0x10000), with
the safety path `tools/hw` already has — every refusal before the first write, the image's full SHA-256, read-back
after the write, app slot only, the port guard, and the catch at power-on as the way back — run by the service
(`m80d`), shown by the app.

Feature id **`fw`** (IPC namespace `fw.*`, topic `fw`, problem area `fw`); this directory keeps the name
`fw-update`. Device channel: **none**; no firmware change. Interfaces: `ipc.md` (service IPC, `m80ctl`, app commands,
files on disk, the image manifest). Fixtures: `fixtures/` (`gen_fixtures.py --check`, the reference model of the
rules; `fixtures/README.md`). Lanes: "Lanes and ownership".

```
 MASS80 Manager (webview: src/fw — states only)        m80d (feature fw)                         keyboard
   Review ─ "Update" ─▶ bridge fw_start ─▶ fw.start ─▶ job: image checks, journal, link hold ─▶ REBOOT bootloader
   stages ◀─ m80:fw ◀──────── topic fw ◀──────────── stages, progress                          FLASH MODE screen
                                                       m80-flash (guard crate) ── espflash ─▶ 303a:1001 console
                                                         connect, watchdogs off, identity,      ROM downloader
                                                         boot region, write 0x10000 only,       factory slot
                                                         read back, hard reset ──────────────▶ new m80fw, link
```

## Review record

**Decided by the maintainer** (given to the author, 2026-11-15), written in here:

| # | decision | where |
|---|---|---|
| O1 | v1 is **m80fw → m80fw** updates of the `factory` slot only. The first flash from stock firmware, the stock backup and restore-to-stock stay in `tools/hw`. The app refuses a keyboard running stock firmware and points to `docs/FIRST-FLASH.md`. | "Scope" |
| O2 | **Nothing is ever written outside the app slot.** The service never writes the bootloader or the partition table. The image's full SHA-256 is checked before the write; the slot is read back and compared after. | "Image acceptance rules", "The job" |
| O3 | An update starts only from an **explicit confirmation by the person in the desktop app**: never automatically, never from a plugin or a Deck action, never while the computer is locked. The service API for it is not reachable by plugins. | "Who may start an update" |
| O4 | **Route** into the ROM downloader: by command when the installed m80fw answers on the link (0.1.1 or later); otherwise the app walks the person through the catch (unplug, plug in), retryable. | "The route" |
| O5 | The **service is the only process that touches the port** during an update; it releases the link port first; the UI shows states from the service. No flashing logic in the UI or the bridge. | "Port ownership", "What the person sees" |
| O6 | **Toolchain**: espflash 4.7.0 needs Rust 1.95, the workspace pins 1.90: raising the pin, with the full host gate, is a pre-commit of this contract unless the research shows a better-supported alternative (it does not: "Pre-commits" FU-P1). | "Pre-commits" |
| O7 | **Nothing automated runs against a device.** Every hardware step is a checklist item for the owner; tests use fakes and the emulator. | "Acceptance tests", "Hardware checklist" |

**Decided by the author, to be confirmed:**

| # | decision | where |
|---|---|---|
| A1 | The research's mechanism (a): the service writes `factory` through the ROM downloader with **espflash 4.7.0 as a library**, inside a guard crate of ours, **`m80-flash`**, which ports the `tools/hw` guards. Fallback if espflash misbehaves on the unit: an esptool sidecar (research §3), not built in v1. | "Seams" FU-S1 |
| A2 | Every image is accepted only with an **image manifest** (`<image>.json`, `ipc.md` §4) written by `tools/hw/preflight.sh --manifest` from the build directory: the image alone cannot prove the `hw` profile (preflight learns it from the build directory). The bundled image carries one made at packaging. | "Where images come from", "Image acceptance rules" |
| A3 | Without a stock backup, the keyboard is checked against: the link (HELLO `device_id`, `fw`), the service's own **keyboard record** (what it saw of this keyboard before), and constants built into `m80-flash` (the vendor boot region's SHA-256, the partition layout, chip, flash size, security off). The service never reads `~/m80-backup` or any `tools/hw` folder. | "The keyboard" |
| A4 | Before writing, the job **reads the installed app back** (its own length, ≈1.1 MB, ≈7 s) and keeps it as the **previous image** when it is a valid m80fw image whose build the keyboard itself reported (its manifest is made from that, `ipc.md` §4), so "Put back the previous firmware" exists even for firmware `tools/hw` installed. | "The job" (`checking`) |
| A5 | **Watchdogs off first**, within 5 s of the reset into the downloader, on both routes (the bootloader's 9 s RTC watchdog can be the armed one after a catch, not only m80fw's 20 s). | "Watchdogs" |
| A6 | A verify mismatch gets **one rewrite on the same connection**, then the job stops with the chip left in the downloader (no hard reset), so the recovery finds the console without a catch. | "The job" (`verifying`) |
| A7 | Success = linked again with the image's version and build, then **boot confirmed** (INFO `boot_count` 0) within 45 s. | "The job" (`restarting`, `confirming`) |
| A8 | A **journal** in the service's data directory, synced at every stage boundary, drives what the service does after it or the computer died mid-job; an interrupted write sets the problem `fw.recovery`. | "When the app or the service dies" |
| A9 | Two new problem ids, `fw.recovery` (error) and `fw.unconfirmed` (warning), allocated in the lifecycle registry by the maintainer (pre-commit FU-P4). | "Problems" |
| A10 | `fw.start` carries a **confirmation**: the image's full SHA-256 and the keyboard's id as the person saw them in `fw.check` (the app's port of `flash-app.sh --expect-sha256`). | `ipc.md` §1 |
| A11 | **`m80ctl` gets no write command** (`fw status`, `fw check`, and the write-free `fw rehearse` only), so no product command line starts an update (a Deck `command` action can run any program). The bridge refuses `fw.*` through its generic `rpc` passthrough. | "Who may start an update" |
| A12 | A **rehearsal** (`fw.start {"dry_run": true}`, `m80ctl fw rehearse`): the whole route up to and including the device checks and the previous-image read, then a hard reset; nothing written. It is how the owner proves the route before the first real update (FU-H1 to FU-H3). | "The job" (`checking`), "Hardware checklist" |
| A13 | One job per service; **two keyboards or two consoles are refused** ("unplug the other one"). | "The keyboard" |
| A14 | **No one-shot `m80d fw` command** while the service is stopped (the research proposed one): the update needs the running service; if it does not run, the app's lifecycle states say how to start it. | "Notes on the research" |
| A15 | The app withholds the lifecycle actions **Restart and Stop** while a job runs; a stop from a terminal mid-write is an interruption the journal recovers from. | "Conflicts" FU-C1 |
| A16 | **No firmware change in v1.** The FLASH MODE screen (0.1.1 and later) is what the keyboard shows; a `caps` entry `flash_mode` (research §7) is not needed while the version rule is one line. | "On the keyboard" |
| A17 | Timeouts of "Timeouts", taken from `tools/hw` where it has them (console 30 s and settled 6 s, unplug 120 s, plug-in 60 s, poll ≤ 20 ms, link 30 s then one replug 60 s). | "Timeouts" |

## The design's answers (2026-11-15)

Carried into the contract from `design/screens/desktop/firmware-update.md` and the files it names (design fe1e80f;
not on `main`, so lanes read it with `git show design-system:<path>` until it merges). Each point is also written
where it is specified.

1. **Final wording** (FU-D2, FU-D6): every reason kind's `text` and `next` (`ipc.md` "Reason kinds"), the problems'
   titles and details ("Problems"), and the flow's own copy ("What the person sees"). The `-32010` messages were not
   in the design's scope; the author reworded them in its rules (`ipc.md` "Errors") and lists them in
   `ipc.md` "Errors". The fixtures carry every string (`gen_fixtures.py`).
2. **"Write it again" after a `stopped` result sends `{"kind": "recovery"}`** (the design's open question). Not the
   job's own source, because each fails somewhere: after `unconfirmed` the keyboard linked with the new build, so its
   record says 0.3.0 and a `bundled` check is refused `same_build`; a keyboard whose new firmware does not start is
   often not on the bus as a console, so a `bundled` or `file` check finds `no_keyboard`; and `previous` may by then
   hold the image read back during that job. A `recovery` source is checked against the journal's keyboard, compares
   no versions (verdict `reinstall`) and takes the console or the catch. For that, the `recovery` source is available
   while the keyboard's last journal is unresolved, which now covers a `stopped` result too ("When the app or the
   service dies", "When a journal is resolved"); `FwStatus.recovery` and `fw.recovery` stay what they were (an
   interrupted write only). A `file` job needs nothing more: its image is the cached target, so its path is not
   needed; "Try again" after `not_flashed` sends the job's own source with `FwJob.target.path` for a file (README
   "Where it starts", the `Source` table). No interface change. Fixtures: `check_cases.json`
   `recovery_after_stopped`, `journal_unconfirmed.json`, `startup_cases.json` `unresolved_stopped`.
3. **The review's notes are ordered by the app** ("Review notes"); the order of `FwCheck.notes` is not used by the
   UI (the service keeps sending it in `ipc.md`'s order).
4. **`link.incompatible` for older keyboard firmware** gets its "Open Device" back when the service offers firmware
   updates (`fw.status` answers and `bundled` is not null), and no action otherwise: request R-L2 to lifecycle.
5. **Restart and Stop while a job runs** are shown disabled with the tooltip "Not while the firmware is being
   updated"; this meets FU-C1 (the bridge still withholds the two actions; the UI draws them disabled because it knows
   why from `FwStatus.job`): "What closes the dialog, and the flow's own calls", request R-L3.
6. **The flow's own calls**: "Could not cancel the update: <reason>", "Could not try again: <reason>", a failed
   `fw.dismiss` shows nothing; an `updated`, `rehearsed` or `cancelled` result left undismissed is dismissed by the app
   silently, but only a job the app showed in its flow or found finished at its own start (FU-DC1, FU-DC7). A
   job dismissed with `fw.dismiss` is never shown again: if its journal resolves later (`not_confirmed_after_restart`
   → `updated` at the next link), only the journal and the problems change, `FwStatus.job` stays null.
7. **Cancelled**: `cancelled` closes the flow with the toast "Update cancelled. Nothing was written." and is dismissed
   by the app silently; `cancelled_in_flash_mode` keeps the dialog and is dismissed by its Close (FU-DC1).
8. **Recovery is not safe mode** (FU-D4): "Recovery is not safe mode".
9. **The keyboard** (FU-D7): a later firmware may show "Keep the keyboard plugged in while the computer writes." on
   the flash-mode screen; nothing changes on the keyboard now (request R-FW2, "Known gaps").
10. **Owner question Q3** ("Install from a file…" behind "Advanced"): the design's Device "More" menu is that place.
11. **Copy details** is an ASCII report: `Reason.detail` stays ASCII, and the app writes the typographic characters of
    `text` and `next` as ASCII there (`ipc.md` "Reason kinds").

## The design's answers to the conflicts (2026-11-15)

The design answered FU-DC1 to FU-DC7 in 0a55812 (branch `design-system`, not on `main`; read with `git show
design-system:<path>`): `design/screens/desktop/firmware-update.md`, `design/components/desktop/banner.md`,
`design/screens/desktop/states.md`. Written in here where each is specified; "Conflicts with the design" records the
outcome of each.

1. **The `-32010` messages** are confirmed, with the design's words for two: `not_cancellable` "It can no longer be
   cancelled.", `no_job` "There is no such update." (`ipc.md` "Errors"; `fixtures/reason_kinds.json`).
2. **FU-DC1**: `cancelled` is dismissed silently by the app, like `updated` and `rehearsed`; `cancelled_in_flash_mode`
   keeps its dialog and is dismissed by its Close.
3. **FU-DC2**: after a `refused` result the app adds one line by the kind: after a refusal found once the port was
   open (every `refused` kind but `two_consoles` and `console_other`) "The keyboard is restarting with its current
   firmware."; after `two_consoles` or `console_other` on the route `command` "To leave flash mode, unplug the keyboard
   and plug it in again."; otherwise nothing.
4. **FU-DC3**: on the route `console`, `entering` reads "Getting ready…" with no body (as `preparing`); "Putting the
   keyboard in flash mode…" with "The keyboard’s screen shows FLASH MODE." is for the route `command` only.
5. **FU-DC4**: the app does not show `devices.safe_mode` while `fw.status.recovery` is set (UI side;
   `design/components/desktop/banner.md`), so request R-G3 is withdrawn.
6. **FU-DC5** (a rule change, approved by the maintainer): **without a link, a source whose build equals the
   keyboard's recorded build gets the verdict `reinstall` instead of the refusal `same_build`** (I11); linked, it is
   still refused. No field, type or note is added: `Verdict` already has `reinstall`, and the app tells "the same
   build written again" from "the installed version is unknown" by comparing `FwCheck.image.build` with
   `FwCheck.keyboard.build`. The safe-mode banner's button reads "Write the firmware again…" when `FwStatus.bundled.
   build` equals `FwStatus.keyboard.build` and "Update the firmware…" otherwise; both send `{"kind": "bundled"}`. Its
   review, for `bundled` with verdict `reinstall` and equal builds, is recovery's form with the INSTALLED fact from the
   keyboard's record: title "Write the firmware again?", primary "Write it again", one plain note "The keyboard
   already runs this build. Writing it again replaces it with the same firmware." Fixtures: `check_cases.json`
   `safe_mode_same_build`, `safe_mode_same_build_file`, `safe_mode_newer_bundled`, `linked_same_build`;
   `start_cases.json` `safe_mode_same_build`; `offer_cases.json` `not_linked_same_build` (the offer is `none` while not
   linked, as before: the button's label is the app's own comparison); `ipc_fw_check_reinstall_safe_mode_same_build.json`
   (new).
7. **FU-DC6**: "Try again" for a `file` job found at app start (its path is not in the journal) reads "Install from a
   file…" and opens the file chooser, then the review.
8. **FU-DC7**: the app dismisses silently only a job it showed in its flow or found finished at its own start; a
   rehearsal run with `m80ctl` while the app is open is left for `m80ctl` to read.

## Scope

**In v1:**
* an update of the `factory` slot from an m80fw the keyboard runs (or was running before an interrupted update from
  this computer) to an image that passes every rule of "Image acceptance rules";
* the two routes into the ROM downloader (O4) and the console that is already there (safe mode, flash mode chosen on
  the keyboard, a slot that no longer starts);
* recovery after an interrupted or unverified write, and "Put back the previous firmware" when a new one does not
  confirm its start;
* a rehearsal that writes nothing (A12).

**Not in v1 (non-goals):**
* **A/B OTA** (research mechanism (c)): it needs a new partition table, which breaks O2. Deferred to the owner (Q6).
* **Self-update by the firmware** (research (b)).
* **The first flash from stock, the stock backup, restore-to-stock** (O1): `tools/hw` and `docs/FIRST-FLASH.md`. The
  Device page's "Restore the original firmware" link panel (`design/screens/desktop/device.md`) stays a guide.
* **Downloading images from the network** (a release feed, signatures, hosting) unless the owner decides otherwise
  (Q1, Q7).
* **Writing anything but the app slot**: NVS, `storage`, `coredump`, the bootloader, the partition table, eFuses.
* **Linux in the app**: the code compiles there (as the service does); nothing is tested on Linux hardware.

## What is proven, and what is not

Facts the contract builds on. Markers: **proven** (seen on the owner's keyboard), **source** (read in code or
documents), **unproven** (a checklist item below).

| fact | status | where |
|---|---|---|
| m80fw 0.1.1: `reboot --mode bootloader` over the link puts the keyboard on its FLASH MODE screen with the USB-Serial-JTAG console (`303a:1001`) on the bus; the tool then resets the chip into the ROM downloader itself and reads it | **proven** 2026-11-14 | `tools/hw/README.md` "The no-touch route is proven on the unit" (U7.3) |
| The catch at power-on (unplug, plug in, reset ≈216–218 ms after the console appears) reaches the ROM downloader whatever app is installed | **proven** twice (the first run, 0.1.0 behind a dock: 218 ms, `tools/hw/hw_catch.py`) | `tools/hw/README.md` "catch.sh" |
| The console and m80fw's link port (`303a:4001`) reuse one device name on macOS (`/dev/cu.usbmodem21401`) | **proven** | `tools/hw/hw_esptool_wrapper.py` docstring |
| m80fw arms a 20 s RTC watchdog on every boot, flash mode included; a USB-JTAG reset does not reset it | source | research §3; `re/FINDINGS.md` §10.3 row 15 |
| The unit's 2nd-stage bootloader arms the RTC watchdog with 9 s, action RESET_RTC, and the super-watchdog auto-feed | source | `re/FINDINGS.md` §10.2 "Watchdogs (the unit's 2nd-stage bootloader)" |
| One `factory` slot at 0x10000, 0x500000 bytes; 8 MB flash; ESP32-P4 rev v1.3; no OTA slots; secure boot and flash encryption off; bootloader and partition table byte-identical to the vendor files | **proven** (read-out) | `re/FINDINGS.md` §7, §9 |
| esptool wrote 1,027,744 bytes in 7.1 s; a full 8 MB read took 46–49 s | **proven** | research §1, §5 |
| m80fw reaches `app_main` ≈1.59 s after power-on; the console was readable for 1.10 s after it was opened | **proven** | `re/FINDINGS.md` §10.3 (0.1.1); `tools/hw/hw_catch.py` |
| After flash mode, the console may leave and come back 3–5 s later (layer b) | **proven** | `tools/hw/hw_update.py` `CONSOLE_SETTLE_S` |
| `tools/hw/update.sh` end to end | **unproven** | FU-H4 |
| esptool's (or espflash's) hard reset after a write brings the link back without a replug | **unproven** | FU-H1, FU-H4 |
| Anything with espflash on the unit (connect, stub, watchdog writes, write, MD5, read-back, speed) | **unproven** | FU-H1 to FU-H4 |
| Enter flash mode on the keyboard (0.1.1–0.2.x: Settings → About → Enter flash mode; 0.3.0 and later: Settings → Keyboard → About → Enter flash mode) | **unproven** | FU-H5 |
| The console's USB serial number is the chip's MAC | unproven (documented by Espressif) | FU-H11 |
| What the chip does with a corrupt `factory`: halt or loop, and whether the console stays enumerated | unproven | FU-H9 |
| The screen while the chip is in the downloader: dark or frozen | unproven | FU-H10 |
| Windows: all of it | unproven; compiled in CI, never run | "macOS and Windows" |

## Where images come from

The service accepts an image from one of four **sources** (`ipc.md` `Source`): `bundled`, `file`, `recovery` (the
cached target of an interrupted job) and `previous` (the cached previous image, A4). The last two only replay an image
that was already accepted as `bundled` or `file`. v1 must decide which of the first two the app offers and whether a
third, a release feed, is added. **Not decided here** (a product choice): owner question Q1.

| option | what | for | against |
|---|---|---|---|
| (a) **Bundled** | one image per app release in the app bundle (`Contents/Resources/firmware/m80fw.bin` and its manifest; Windows: `<install dir>\firmware\`; Linux: `/usr/lib/MASS80 Manager/firmware/`), put there by `host/ui/scripts/bundle.mjs --firmware` from a `preflight.sh`-checked build | compatible with the app by construction (one tree, one protocol), no network, no key custody (a signed and notarised bundle covers it); +≈1.1 MB | a new firmware needs a new app release |
| (b) **Local file** | the person picks `m80fw.bin`; its manifest `m80fw.bin.json` (from `preflight.sh --manifest`) must sit next to it | developers and testers; a build that is not released | an extra way to install something odd: every rule applies, plus a warning; needs the manifest |
| (c) **Release feed** | a signed manifest (research §6: Ed25519 / minisign, public key in the app) and the image downloaded over HTTPS | updates without app releases | hosting, the signing key's custody, a `seq` rule, network code in the service: a contract of its own |

**Recommendation:** (a) as the default and (b) behind the panel's "Advanced" disclosure, both in v1; (c) later, once
hosting and key custody are decided. The interface already carries a `kind`, so (c) adds one.

The **image manifest** (`ipc.md` §4) is the image's papers: project, version, build (`<16 hex>-hw`), SHA-256, size,
chip id, flash header, protocol major. `preflight.sh` writes it only when its verdict is `OK TO FLASH`, so every check
preflight makes with the build directory (the `sdkconfig` options, the ELF hash, the `hw` profile, the five signs of a
`test` build, no Montserrat) is inherited by the app without the build directory. Bundled images get theirs from the
same command at packaging. The manifest is not a signature: it proves nothing against a person who edits both files;
it stops the wrong file, not an attacker (secure boot is off on the unit, `re/FINDINGS.md` §9: whoever has USB can
write anything).

## Image acceptance rules

Checked in this order by `m80-flash` (`image::check_image`), on the image's bytes read **once** into memory; the job
writes exactly those bytes. Sources: `tools/hw/hw_flash_app.py` `check_image`, `tools/hw/hw_espimage.py`,
`tools/hw/hw_preflight.py`. Each failure is a refusal (`ipc.md` "Reason kinds"); nothing is written.

| # | rule | refusal |
|---|---|---|
| I1 | The file is readable and at most 0x500000 bytes (more is refused before reading it all) | `image_unreadable`, `image_too_large` |
| I2 | A valid ESP app image: magic 0xE9, 1–16 segments that stay inside the file, the segment checksum, `hash_appended` 1 with the appended SHA-256 equal to the contents, no trailing bytes (`hw_espimage.parse_app_image(require_hash=True)`) | `image_invalid` |
| I3 | Chip id 0x12 (ESP32-P4) | `image_chip` |
| I4 | Header flash size 8 MB, mode DIO, frequency 40 MHz (preflight's header checks; flash-app checks the size) | `image_flash_header` |
| I5 | An app descriptor (magic 0xABCD5432 at the start of the first segment, at least 256 bytes; none: `image_invalid`) with project `m80fw`, a version of three dot-separated numbers (`0.3.0`, not `0.3` or `0.3.0-dev`), and an ELF SHA-256 that is not all zeros (else `image_invalid`; the build id is its first 16 hex digits, `hw_espimage.build_id`) | `image_project`, `image_version`, `image_invalid` |
| I6 | Not the crash-injection `test` build: the bytes do not contain the hook's log text `debug hook: ` (`hw_preflight.TEST_HOOK_MARK`) | `image_test_build` |
| I7 | A manifest (`ipc.md` §4) for this image: every required key; `v` 1, `project` `m80fw`, `version` and the build's 16 hex digits equal the descriptor's (when it has one), `build` of the form `<16 hex>-<profile>`, `sha256` and `size` equal the bytes', `chip_id`, `rev_min`, `rev_max` and `flash` equal the header's; then the profile `hw` (`image_profile` for `test`, `emu` or any other) | `manifest_missing`, `manifest_mismatch`, `image_profile` |
| I8 | The manifest's `proto` equals the protocol major this service speaks (`m80_link`'s `VERSION`, 1): an image that speaks another major could not be reached again except by the catch (research §6) | `image_proto` |
| I9 | The chip-revision range of the header includes the keyboard's revision: before connecting, the revision in the keyboard record when there is one; after sync (stage `checking`), the revision read from the chip. (`flash-app.sh` checks only the minimum; preflight checks that the range includes v1.3; this is both, against the device) | `image_revision` |
| I10 | The image fits the device's `factory` partition, read from the device's own table (stage `checking`) | `image_too_large` |
| I11 | Against what is installed (the link's `fw_ver` and INFO `build` when linked, else the keyboard record's): same build → nothing to do; same version, other build (or the installed build unknown) → allowed (noted in the review); newer → an update; older → only for `file` and `previous` sources and only with `confirm.allow_older` (Q2, decided); an older **bundled** image is refused. An installed version that does not parse, and a `recovery` source, are not compared (verdict `reinstall`). **Without a link** (safe mode, flash mode: the keyboard's state is not known), a build equal to the recorded one is verdict `reinstall`, not `same_build` (amended 2026-11-15, FU-DC5) | `same_build`, `older`, `bundled_older` |
| I12 | The SHA-256 in `fw.start`'s `confirm` equals the bytes' SHA-256, all 64 hex digits (A10) | `confirm_mismatch` |

**How the rules are applied** (`fixtures/image_cases.json`, synthetic images): I1 or I2 failing ends the check (the
others need the parsed image). Otherwise every rule I3 to I8 is evaluated and each failing rule adds one refusal, in
table order; I7 adds at most one `manifest_mismatch`, naming every key that is missing or differs (in the manifest's
key order), then `image_profile`; I8 is skipped without a manifest or without its `proto`. I9 and I11 belong to
`fw.check` (`fixtures/check_cases.json`), I9 and I10 to the device checks (`fixtures/device_cases.json`), I12 to
`fw.start` (`fixtures/start_cases.json`).

For `bundled`, the image and manifest come only from the bundled directory ("Seams" FU-S3 `bundled_dir`); a service
without one (started from a terminal, a development build) has no bundled image (`no_bundled_image`). For `file`, the
path is the person's choice in the app's file dialog; the manifest is `<path>.json`. Every accepted image is copied
into the service's image store (`ipc.md` §4) before the keyboard is touched, so a moved file, an app update or an
interruption cannot take the image away from a recovery.

**A downgrade resets settings rather than failing** (research §5 "User data"): stored blobs carry a version and
fall back to defaults on one they do not know. This is a rule for every firmware lane (request R-FW1); nothing in
this contract checks it, so the older-image confirmation says settings may return to their defaults.

## The keyboard: identity checks

There is no stock backup to compare with (A3). The checks, and what each compares against:

**Who the keyboard is** (`expected`): from the link while m80fw runs (HELLO `device_id`, the chip's factory MAC as 12
hex digits, `docs/protocol/chan-0-control.md`); for `recovery`, from the journal. With no link (safe mode, flash mode
chosen on the keyboard) and one console on the bus, the keyboard is the record whose id equals the console's USB
serial number when that is 12 hex digits (with or without `:` or `-`); when the serial is not a MAC, the keyboard of
a pending recovery, else the only keyboard record if there is exactly one; otherwise nobody. The person confirms the
keyboard the app names, and `confirm.device_id` must equal it. A keyboard this computer has never seen running m80fw
(a MAC-shaped serial without a record, or no way to tell), with no link now, is refused (`unknown_keyboard`): the way
for it is `tools/hw` (Q5). `fixtures/check_cases.json`.

**The keyboard record** (`ipc.md` §4, `<data dir>/fw/keyboards/<device_id>.json`): written by the `fw` feature at every
link to an m80fw keyboard (from HELLO and INFO: id, `fw_ver`, build, last seen) and after every session with its ROM
downloader (revision, flash size, security, boot region SHA-256, the cached previous and target images). Trust on
first use: the first session from this computer records what it found, after the built-in constants agreed.

Before the reboot (from the link and the USB enumeration; `devices.list` would show the same):

| # | check | refusal |
|---|---|---|
| K1 | Linked: HELLO `fw` is `m80fw` | `stock_firmware` (another `fw`) |
| K2 | No port of the stock firmware: no `303a:4001` port whose product is not m80fw's (`update.sh` `check_keyboard`) | `stock_firmware` |
| K3 | At most one m80fw link port and at most one console `303a:1001` (A13); while a keyboard is linked, any console on the bus is another device's | `two_keyboards`, `two_consoles` |
| K4 | A keyboard is identified (linked, or as "Who the keyboard is" says), else `no_keyboard` (nothing on the bus) or `unknown_keyboard`; at `fw.start` its `device_id` equals `confirm.device_id` | `no_keyboard`, `unknown_keyboard`, `confirm_mismatch` |

After sync with the ROM downloader (stages `connecting` and `checking`), through `m80-flash`. Order and stops
(`fixtures/device_cases.json`): K5 before the port is opened (a refusal opens nothing); after sync K6 to K10, all
evaluated, then stop if any failed (no flash of a foreign or odd chip is read); K11 and K12 from the boot region read,
then stop if either failed; then I9, I10 and K13. Every refusal after sync ends with a hard reset (whatever the slot
holds; a slot that does not start leaves the ROM's console on the bus for the next try):

| # | check | compared against | refusal |
|---|---|---|---|
| K5 | The console's USB serial number, when it is 12 hex digits (with or without separators), equals `expected` — before the port is opened | `expected` | `console_other` |
| K6 | Chip ESP32-P4; security info chip id 18 | constants | `device_chip` |
| K7 | eFuse MAC equals `expected` | `expected` | `device_mac` |
| K8 | Chip revision readable (espflash picks the flasher stub by it, and defaults to the rev-3 stub when it cannot read it, research §3) and equal to the record's when recorded; within the image's range is I9 (`image_revision`) | record, image | `device_revision` |
| K9 | Flash size 8 MB | constant | `device_flash_size` |
| K10 | Secure boot and flash encryption disabled (security flags 0, flash crypt count 0) | constant (`re/FINDINGS.md` §9) | `device_security` |
| K11 | Bytes 0x2000–0x9000 (bootloader and partition table) have the SHA-256 built into `m80-flash` (the vendor's, as on the unit) | constant | `boot_region` |
| K12 | That table has the `factory` app partition at 0x10000, size 0x500000, and nothing else claims that range | constant | `partition_table` |
| K13 | The installed app at 0x10000 is a valid image of project `m80fw`; a `smartKeyboard` image is the stock firmware (always refused); an image that does not parse, or of another project, is `installed_unknown`, accepted only for `recovery` and `previous` sources (that is the state they repair) | constants | `installed_stock`, `installed_unknown` |

**Not checked, unlike `flash-app.sh`**: the flash chip's JEDEC id (espflash does not expose it, research §3) and the
backup's SHA-256 (there is none). MAC, revision, flash size and the boot region's hash remain. A unit whose bootloader
or table differ from the vendor's is refused (K11, K12): that is a keyboard `tools/hw` must handle (Q5).

## The route into the ROM downloader

Three routes, chosen by the service from what it sees (`fw.check` reports the one it expects, `FwJob.route` the one
taken):

1. **`command`** — the keyboard is linked and runs m80fw 0.1.1 or later (`fw_ver` compared as three numbers, one that
   does not parse takes the catch; 0.1.1 is the first whose flash mode works, `tools/hw/hw_update.py`
   `FLASH_MODE_FROM`): the job holds the link, sends REBOOT
   `{"mode": "bootloader"}` through it (the keyboard shows FLASH MODE and puts its console on the bus), waits for the
   console to stay on the bus 6 s (it may leave and return once, layer b), opens it and resets the chip into the
   downloader. No hands. If no console has settled within 30 s, the job falls back to the catch by itself
   (`update.sh` does the same).
2. **`console`** — a console is already on the bus (safe mode; flash mode chosen on the keyboard, Settings → About →
   Enter flash mode on 0.1.1–0.2.x, Settings → Keyboard → About → Enter flash mode on 0.3.0 and later; a slot that no
   longer starts): settled 6 s, then as above. No catch is needed
   (`hw_catch.py` refuses to catch when a console is present for the same reason).
3. **`catch`** — m80fw 0.1.0 (its flash mode does not work, `tools/hw/README.md` "catch.sh"), no link, or the command
   gave no console: the person unplugs and plugs in; the service resets the chip into the downloader the moment the
   console appears, before m80fw takes USB away. A lost race changes nothing and is retried on the person's word, with
   no limit (`hw_catch.py`; the guided flow's limit of 5 tries is not kept).

The catch is `hw_catch.py`'s logic, run by the service with its link held (so nothing else touches the keyboard's
ports: the reason `catch.sh` refuses beside an m80d does not apply to the m80d that catches):
* everything slow happens **before** "Plug it in": the connection object, the image checks, the journal;
* unplugged = no `303a:*` port and no `4d57:*` device (the key-matrix controller) on the bus, polled every 100 ms, at
  most 120 s;
* after "Plug it in", the enumeration is polled at most every **20 ms** for at most **60 s**; the moment one console
  `303a:1001` appears, it is opened (that path, from that enumeration) and the reset into the downloader is sent;
* outcomes: caught (sync answered) → `connecting`; otherwise the job waits for "Try again" (`waiting_for` `retry`,
  `FwJob.retry_reason` saying why): **lost the race** (gone before the reset took, nothing changed;
  `catch_lost_race`), **never appeared** within 60 s (cable, hub; `catch_never_appeared`), **the chip did not answer
  the sync** (it may be in the downloader or may have started normally; nothing written; `catch_sync_failed`), **still
  plugged in** after 120 s of "Unplug" (`catch_still_plugged`); two consoles → refused (`two_consoles`). No answer to
  "Try again" for 10 minutes ends the job `not_flashed` (`timed_out`).

## Port ownership and the same-name hazard

On macOS the console and the link port are the same device name a second apart. The rules (O5):

* **P1. One owner.** During a job only the `fw` feature opens a keyboard port, and only the console. The link
  supervisor is **held** (seam FU-S2) from before the REBOOT (or before "Unplug") until the job has closed the console
  after its last command: while held it opens no port at all, so it cannot open the console's name while it is the
  console, nor the link port's while the job still might.
* **P2. Release the link port first.** In the `command` route the REBOOT goes through the held session; the job then
  waits for that session to end (the keyboard drops USB) and for the supervisor to have closed its port, at most 5 s,
  before it looks for the console.
* **P3. Identified at the moment of opening, never by name.** The console is opened by the path the same enumeration
  just listed as `303a:1001` (and K5's serial), once per attempt, and kept open from the reset into the downloader to
  the final hard reset. It is **never reopened by path**: if the handle fails, the attempt ends; the next attempt
  enumerates again. (`tools/hw`'s `require_console` checks before every esptool process; the service has one process
  and one open, which is stricter.)
* **P4. Nothing else on the console.** Only `303a:1001` is ever opened by `m80-flash` (`PortWorld::open_console`
  refuses any other entry); a port that another program holds fails the open (`port_busy`: "another program is using
  the keyboard's flashing port").
* **P5. Hand back.** After the hard reset the job closes the console, then drops the hold. The supervisor's own
  discovery opens only m80fw's link port (VID:PID `303a:4001` and the product string, `UsbFilter::matches`; it never
  picks `303a:1001`), so the reused name is safe in that direction.
* **P6. One job, one keyboard.** A second `fw.start` is refused (`busy`); two consoles or two m80fw keyboards are
  refused (K3).

## The job

Normative. One job per service, run on a dedicated OS thread (espflash blocks), reported through the topic `fw`
(`ipc.md` §1). Stages, in order; the journal (`ipc.md` §4) is written and synced at each **bold** boundary.

| stage | what the service does | `waiting_for` | cancel |
|---|---|---|---|
| `preparing` | refuses when busy, when the computer is locked (O3) or when a guard of I1–I8, I11, I12, I9 against the keyboard record, or K1–K4 fails (the errors of `ipc.md` §1: no job exists); copies the image into the store; takes the sleep assertion; **journal created** with the keyboard, the installed version and build, the target, the route | — | yes |
| `entering` | `command`: holds the link, REBOOT bootloader (acknowledged within 5 s), waits for the session to end (P2), then for one settled console (30 s); `console`: holds the link, waits for it to stay 6 s | — | yes |
| `catch` | the catch (above) | `unplug`, `plug_in`, then `retry` after a failed try | yes |
| `connecting` | opens the console (P3), resets into the downloader and syncs, **watchdogs off first** (A5), loads the flasher stub chosen by the revision | — | yes: hard reset |
| `checking` | K5–K13 and I9, I10; reads the installed app back as the previous image (A4) when it is valid m80fw, its build is the one the keyboard reported (link or record) and it is not the target image; **journal: checked**; a rehearsal ends here with a hard reset | — | yes: hard reset |
| `writing` | **journal: writing** (before the first byte); writes the image at 0x10000 and nothing else (FU-S1 `Session::write`); progress | — | **no** |
| `verifying` | **journal: verifying**; the MD5 of 0x10000..+size equals the image's; the region read back equals the image byte for byte; the boot region's SHA-256 again (K11); on a mismatch one rewrite (A6) | — | **no** |
| `restarting` | **journal: written**; hard reset; closes the console; releases the hold; waits for the link (30 s); none: asks for one replug and waits 60 s more | `replug` | no (nothing left to undo; the app may close) |
| `confirming` | linked: HELLO `fw` m80fw, `fw_ver` = the image's version, INFO `build` = the manifest's; then INFO `boot_count` 0 within 45 s of the link without a new `boot_id` | — | no |
| `finished` | **journal: result**; sleep assertion released; the record updated | — | — |

### Outcomes

`FwJob.result` (`ipc.md` §1). The codes are `tools/hw`'s exit codes where they mean the same (`hw_common.py`,
`hw_update.py`).

| outcome | code | written? | when |
|---|---|---|---|
| `updated` | 0 | yes | linked with the new build and its start confirmed |
| `rehearsed` | 0 | no | a rehearsal passed every check and the keyboard restarted |
| `stopped` | 1 | yes, verified | the new firmware did not link (`not_started`), linked with another build (`other_build`), or did not confirm its start (`unconfirmed`, `unconfirmed_no_previous`); after a service restart past the write, `not_confirmed_after_restart` until the keyboard links |
| `refused` | 2 | no | a guard the job found once it ran said no (I9, I10, K5–K13; two consoles at the catch or after REBOOT). Refusals found by `fw.start` itself are errors, no job exists |
| `write_interrupted` | 3 | partly | the write started and did not verify: the cable went, the computer slept, the service ended, or two verifies failed |
| `not_flashed` | 4 | no | cancelled (also at the catch); no answer to "Try again" for 10 min; or an error before the write (sync failed, port busy, the watchdog not stopped in time, connection lost while checking, the service ended) |

### Timeouts

| what | value | source |
|---|---|---|
| REBOOT acknowledged | 5 s | `devices.reboot` |
| the link session ends after REBOOT (P2) | 5 s | author |
| a console settles after REBOOT or when present | 6 s on the bus, within 30 s | `hw_update.py` `CONSOLE_SETTLE_S`, `CONSOLE_WAIT_S` |
| unplugged | 120 s | `hw_catch.py` `DEFAULT_UNPLUG_TIMEOUT` |
| the console after "Plug it in"; poll interval | 60 s; ≤ 20 ms | `hw_catch.py` |
| an answer to "Try again" | 10 min, then `not_flashed` | author |
| reset to watchdogs off | 5 s, else the attempt ends (`not_flashed`) | A5 |
| `connecting` in all (reset, sync, watchdogs off, the stub) | 15 s | author |
| checking (incl. the previous image, ≈1.1 MB) | 60 s | author (≈170 KB/s read, research §5) |
| writing | 180 s | author (5 MB at the measured ≈145 KB/s is ≈36 s) |
| verifying (MD5 + read-back) | 180 s | author |
| link after the hard reset; after the replug request | 30 s; 60 s more | `hw_update.py` `LINK_WAIT_S` |
| boot confirmed after the link | 45 s (the firmware confirms at 30 s, `docs/contracts/safemode/README.md`) | author |

### Watchdogs

The ROM downloader is reset by whichever RTC watchdog is armed, unless it is switched off:
* **flash mode by command or a console route**: m80fw's own 20 s RTC watchdog, fed by safe mode's loop until the reset
  into the downloader; a USB-JTAG reset does not stop it (research §3, `re/FINDINGS.md` §10.3 row 15);
* **after a catch**: the reset comes ≈216 ms after the console appeared, before m80fw runs; the watchdog armed then is
  the 2nd-stage bootloader's **9 s** one (`re/FINDINGS.md` §10.2), if the bootloader has started by then (unknown).

So the first commands after the sync, before any flash read, are esptool 5.6.0's sequence (`esp32p4.py` lines
255–271, research §3): the RTC watchdog's write protection off, the watchdog disabled, the super-watchdog auto-feed on,
protection back, through `Connection::write_reg` on the LP_WDT registers the research names (0x5011_6000 block;
0x5011_6018). If espflash's connect cannot be split between the sync and the stub upload (and its own register reads),
they are the first commands after it returns. Either way they must complete within 5 s of the reset (A5), else the
attempt ends with nothing written and the chip restarts by itself.
espflash disables the RTC watchdog only inside each write's `begin()` and never sets the auto-feed (research §3), so
the guard does it itself. FU-H3 proves it on the unit.

### Cancel

| stage | cancel |
|---|---|
| `preparing`, `catch` (any `waiting_for`) | allowed; nothing written; the hold is dropped → `not_flashed` (`cancelled`) |
| `entering` | allowed; nothing written. The console is not open yet, so no hard reset: the keyboard waits in flash mode (or the safe mode it was in) → `not_flashed` (`cancelled_in_flash_mode`, whose next step says how to leave flash mode) |
| `connecting`, `checking` | allowed; the job sends the hard reset (the installed firmware starts again), closes the console, drops the hold → `not_flashed` (`cancelled`) |
| `writing`, `verifying` | **refused** (`fw.cancel` answers `not_cancellable`); the app shows no Cancel button. Closing the window, quitting the app or a lost app process do not stop the job |
| `restarting`, `confirming` | nothing to cancel (`not_cancellable`); the app may close the view, the job finishes by itself |
| `finished` | `bad_state`; `fixtures/cancel_cases.json` |

### When the app or the service dies

* **The app** quits or crashes: nothing happens to the job (it is the service's). The next app start reads
  `fw.status` and shows the running job, or its result until dismissed.
* **The service** ends mid-job (a crash, `m80d stop`, a kill, a logout): the job ends with it.
  launchd restarts the login item's service (lifecycle); on Windows only the app restarts it, while the app runs
  (lifecycle "What moves between them"). On its next start the `fw` feature reads the journal:

| journal stage, no result | what the service does at start |
|---|---|
| none, or a resolved journal | nothing |
| an unresolved `write_interrupted` result | the journal is unchanged; **sets `fw.recovery`** and shows the job with that result, as below |
| an unresolved `stopped` result (`not_started`, `unconfirmed`, `unconfirmed_no_previous`, `other_build`) | the journal is unchanged; shows the job with that result; sets `fw.unconfirmed` for the three kinds that set it; a `recovery` source is available ("Write it again") |
| `preparing`, `entering`, `catch`, `connecting`, `checked` | result `not_flashed` (`ended_before_write`: "The update stopped before anything was written"); the keyboard may still be in flash mode or the downloader: the result's next step says "Unplug the keyboard and plug it in" |
| `writing`, `verifying` | result `write_interrupted` (`ended_while_writing`); **sets `fw.recovery`**; `fw.status.recovery` names the keyboard and the cached target image |
| `written` | result `stopped` (`not_confirmed_after_restart`); at the next link with that keyboard: build = the target's → `updated` once `boot_count` 0 is seen; another build → stays `stopped`; either resolves the journal |

* **The computer sleeps** although the job holds a sleep assertion (`PreventUserIdleSystemSleep` on macOS,
  `ES_SYSTEM_REQUIRED` on Windows; a closed lid still sleeps): the service is suspended, not ended; at wake the USB is
  gone or reset and the handle fails, as with a pulled cable (`write_lost` while writing, `lost` before).
* `fw.recovery` is cleared when a later job verifies a write to that keyboard, or when that keyboard links running
  m80fw (repaired elsewhere, for example with `tools/hw`); the journal is then closed as `resolved`.
* **When a journal is resolved** (amended 2026-11-15, item 2): at once when its job ends `updated`, `rehearsed`,
  `refused` or `not_flashed`; a `write_interrupted` journal when that keyboard links running m80fw or a later job's
  write verifies; a `stopped` journal (and `written` without a result) when that keyboard confirms a start (INFO
  `boot_count` 0 while linked running m80fw) or a later job reaches `writing`. While a journal is unresolved, its
  target stays in the store and `{"kind": "recovery"}` writes it again; a new job replaces the journal file only when
  it reaches `writing` (`ipc.md` §4), so a job that ends before that leaves the pending recovery as it was.

The images the journal names are kept in the store until the journal is resolved; the store keeps, per keyboard, its
last target and previous image and nothing else.

## What the person sees

**Final wording and behaviour** (*decided by the design*, 2026-11-15; the authority for layout, glyphs and every
string is `design/screens/desktop/firmware-update.md`, with `device.md`, `states.md`, `banner.md`, `dialog.md` (kind
Flow) and `progress-bar.md`, design fe1e80f on the branch `design-system`: the strings are settled, the looks await
the owner's approval). What follows is what the contract's lanes must agree on; the design files win on anything
visual. The app shows only the service's state (`fw` topic): a stage, a progress, a `waiting_for`, a
`retry_reason`, a result with its reason; each reason carries its next step (`Reason.next`), so no state leaves the
person without one, and the catch is the way back whenever the slot is bad. Wording rules (`design/foundations/
wording.md`): no contractions, ’ for apostrophes, “ ” around a button's name, no dash used as punctuation, "43%".

### Where it starts

Device's Keyboard panel head (Overview's firmware panel until the Device page exists, FU-U2), by `fw.status`, the
first row that applies:

| `fw.status` | Caption | Button |
|---|---|---|
| a job is running | "Updating the firmware…" in `color.text-2` | small secondary "Show progress" (reopens the flow) |
| `recovery` set (wins over every offer) | a 16 px `alert` in `color.error`, then "The firmware needs to be written again" in `color.text` | small primary "Write it again" |
| a finished job that needs attention (`job` with a `result`, not dismissed, other than `updated` or `rehearsed`) | the result's title in `color.text` ("The keyboard did not start the new firmware") | small secondary "Show" (opens the flow at that result) |
| `offer` `update` | "m80fw 0.3.0 is available" in `color.text-2`, the version in Geist Mono `color.text` | small secondary "Update…" with the `download` glyph |
| `up_to_date` | a 16 px `check` in `color.ok`, then "Up to date" in `color.muted` | none |
| `same_version` | "This app carries another build of 0.3.0" in `color.text-2` | small secondary "Update…" with the `download` glyph |
| `older` | "Newer than the 0.3.0 this app carries" in `color.muted` | none |
| `none` (no bundled image) | "This copy of the app carries no firmware." in `color.muted` | none |
| `none` (keyboard not linked, or its version does not parse) | nothing | none |

The "More" menu: "Install from a file…" (owner question Q3, decided as "behind Advanced": the design's More menu is
that place) and, while `FwStatus.previous` is not null, "Put back m80fw 0.2.0"; hidden while a job runs. A service
without `fw.*` (`-32601`): only "Updates from the app are not available yet.", no button, no More. Also: the problem
banners `fw.recovery` and `fw.unconfirmed` (on Device without their "Open Device": a problem's `open` action is not
drawn on the page it opens); the no-keyboard body while `recovery` is set; the safe-mode banner in safe mode.

The `Source` each way in sends (the design's table, with the two rows item 2 of the amendment adds):

| Control | Where | `Source` |
|---|---|---|
| "Update…" | Device's Keyboard panel head (`offer` `update` or `same_version`) | `{"kind": "bundled"}` |
| "Install from a file…" | Device's More menu | `{"kind": "file", "path"}`: the path the system's open dialog returns; closing that dialog does nothing |
| "Put back m80fw 0.2.0" | Device's More menu; the `stopped` results | `{"kind": "previous"}` |
| "Write it again" | the `stopped` results (`not_started`, `unconfirmed_no_previous`; `unconfirmed`, `other_build` and `not_confirmed_after_restart` do not show it, but the source works there too) | `{"kind": "recovery"}` (item 2 of the amendment: the last job's cached target while its journal is unresolved) |
| "Write it again" | Device's Keyboard panel head while `recovery` is set; `write_interrupted` | `{"kind": "recovery"}` |
| "Update the firmware…", or "Write the firmware again…" when `bundled.build` equals `keyboard.build` | the safe-mode banner, in safe mode | `{"kind": "bundled"}` |
| "Write the firmware again…" | the no-keyboard body, while `recovery` is set | `{"kind": "recovery"}` |
| "Try again" | the `not_flashed` results | the job's own source: `FwJob.source`, with `FwJob.target.path` for a `file` (nothing was written, so the image is the one the person confirmed before) |

### Which review

| `FwCheck` | Review |
|---|---|
| `verdict` `refused` | refused: "This firmware cannot be installed" |
| `source` `recovery` | recovery |
| `source` `previous` | put back, whatever the version: when it is older (`verdict` `older`) the older caution note shows and the confirmation sends `allow_older` |
| `source` `file`, `verdict` `older` | older: "Install an older firmware?" is for a file only (a `bundled` image that is older is refused `bundled_older`) |
| `source` `file` | a file |
| `source` `bundled`, `verdict` `reinstall` (no link and the keyboard already runs this build: from the safe-mode banner) | recovery's form with the INSTALLED fact from the keyboard's record: "Write the firmware again?", "Write it again", and the plain note (`info`) "The keyboard already runs this build. Writing it again replaces it with the same firmware." |
| `source` `bundled` | bundled |

### Review notes (the app orders them itself)

The app shows these in this order, each when it applies; it does not use the order of `FwCheck.notes` (the service
keeps sending `notes` in `ipc.md`'s order, and tests check it, but the UI does not depend on it):

| Note | Glyph | Kind | Shown when |
|---|---|---|---|
| "Takes about a minute. The keyboard does nothing else meanwhile, and its screen may go dark." | `clock` | plain | `FwCheck.route` is `command` or `console` |
| "You will unplug the keyboard and plug it back in once, when this asks." | `usb` | plain | `notes` has `catch_route` |
| "Keep the keyboard plugged in until this says Done." | `plug` | plain | always |
| "The keyboard already runs 0.3.0. This is another build of it." | `info` | plain | `notes` has `same_version` |
| "This file did not come with the app." | `warn` | caution | `notes` has `file_source` |
| "m80fw 0.2.0 is older than the installed 0.3.0. The keyboard’s settings may return to their defaults." | `warn` | caution | `notes` has `older` and `settings_may_reset` (they come together) |
| "A file transfer to the keyboard will stop." | `warn` | caution | a transfer is running (`files.transfers`, topic `transfers`) |

### The flow, state by state

One dialog (kind Flow) from the review to the result. Buttons left to right, "(S)" secondary, "(P)" primary. The
keyboard MASS 80 · E5F6 runs m80fw 0.2.0 (e82efec3-hw); the app carries m80fw 0.3.0 (1a2b3c4d-hw).

| State | Title | Body | Buttons |
|---|---|---|---|
| Review, bundled (`fw-review`, route `command`) | "Update the keyboard’s firmware?" | the facts INSTALLED "m80fw 0.2.0" / "e82efec3-hw", NEW "m80fw 0.3.0" / "1a2b3c4d-hw", KEYBOARD "MASS 80 · E5F6"; then the notes | "Cancel" (S), "Update" (P) |
| Review, a file | "Install this firmware file?" | as above; the file's name in Geist Mono caption under the facts | "Cancel" (S), "Install" (P) |
| Review, an older file (`fw-review-older`) | "Install an older firmware?" | as above, the second fact "TO INSTALL" | "Cancel" (S), "Install the older version" (P) |
| Review, put back (always, for the previous firmware) | "Put back m80fw 0.2.0?" | as above, the second fact "TO INSTALL"; the older caution note when it is older | "Cancel" (S), "Put it back" (P) |
| Review, recovery | "Write the firmware again?" | the facts TO INSTALL and KEYBOARD only (nothing is installed) | "Cancel" (S), "Write it again" (P) |
| Review, refused by `fw.check` | "This firmware cannot be installed" | the reason's text, then its next step, as two paragraphs 8 apart; several refusals: a list, one per line | "Close" (S) |
| `preparing` | "Getting ready…" | none | "Cancel" (S) |
| `entering`, route `command` | "Putting the keyboard in flash mode…" | "The keyboard’s screen shows FLASH MODE." | "Cancel" (S) |
| `entering`, route `console` (the keyboard is already in safe mode or flash mode, so its screen may say either) | "Getting ready…" | none | "Cancel" (S) |
| `catch` / `unplug` (`fw-unplug`) | "Unplug the keyboard" | the unplug picture; "Pull the USB cable out of the keyboard and leave it out until this changes." | "Cancel" (S) |
| `catch` / `plug_in` (`fw-plug-in`) | "Plug the keyboard in" | the plug-in picture; "Plug the cable back in now. The app takes over the moment the keyboard appears." | "Cancel" (S) |
| `catch` / `retry`, `catch_lost_race` (`fw-lost-race`) | "The keyboard started too quickly" | "Nothing was changed. Try again. A cable straight into the computer, without a hub or dock, helps." | "Cancel" (S), "Try again" (P) |
| `catch` / `retry`, `catch_never_appeared` | "The keyboard did not appear" | "Check that the cable is plugged into the keyboard and straight into the computer." | "Cancel" (S), "Try again" (P) |
| `catch` / `retry`, `catch_sync_failed` | "The keyboard did not answer" | "Nothing was written. Try again, and unplug and plug in when this asks." | "Cancel" (S), "Try again" (P) |
| `catch` / `retry`, `catch_still_plugged` | "The keyboard is still plugged in" | "Unplug the cable when this asks, then plug it back in." | "Cancel" (S), "Try again" (P) |
| `connecting`, `checking` | "Checking the keyboard…" | none; with `progress` (reading the installed firmware) the progress line and bar | "Cancel" (S) |
| Cancelling (after Cancel in `connecting` or `checking`) | unchanged | "The keyboard restarts with its current firmware." | "Cancelling…", disabled |
| `writing` (`fw-writing`: 43%, "1.1 of 2.6 MB") | "Writing the firmware…" | "Keep the keyboard plugged in and the computer awake. The update goes on if you close the app."; the progress | none |
| `verifying` | "Checking what was written…" | the same paragraph; the progress | none |
| `restarting` | "Restarting the keyboard…" | none | "Close" (S) |
| `restarting` / `replug` | "Unplug the keyboard and plug it in again" | "The firmware is written. The keyboard needs a fresh start." | "Close" (S) |
| `confirming` | "Starting m80fw 0.3.0…" | "The keyboard confirms the new firmware after about 30 seconds." | "Close" (S) |
| `updated` (`fw-done`) | "Updated to m80fw 0.3.0" | "The keyboard is running the new firmware." | "Done" (P) |
| `rehearsed` | "The update route works" | "Nothing was written. The keyboard restarted with m80fw 0.2.0." | "Done" (P) |
| `refused` | "Nothing was changed" | the reason's text and next step; then one line the app adds by the kind: after a refusal found once the port was open (every `refused` kind but `two_consoles` and `console_other`) "The keyboard is restarting with its current firmware."; after `two_consoles` or `console_other` on the route `command`, where no reset was sent and the keyboard waits in flash mode, "To leave flash mode, unplug the keyboard and plug it in again."; otherwise nothing | "Close" (S) |
| `not_flashed` | "The firmware was not updated" | the reason's text and next step | "Close" (S), "Try again" (P). "Try again" sends the job's own source. A file job found at app start has lost its path: the primary then reads "Install from a file…" and opens the file chooser, then the review |
| `not_flashed`, `cancelled` | no dialog: Cancel closes the flow, and a plain toast reads "Update cancelled. Nothing was written." | | |
| `not_flashed`, `cancelled_in_flash_mode` | the dialog stays: "The firmware was not updated" | the reason's next step, since the person must act ("Nothing was written. To leave flash mode, unplug the keyboard and plug it in again.") | as `not_flashed` |
| `write_interrupted` (`fw-interrupted`) | "The firmware was not fully written" | "The keyboard cannot start until it is written again. Nothing else on it was changed, and writing it again always works." | "Close" (S), "Write it again" (P) |
| `stopped` / `not_started` | "The keyboard did not start the new firmware" | "Unplug it and plug it in. If it still does not start, write the firmware again or put back the previous one." | "Close" (S), "Put back m80fw 0.2.0" (S, when one is kept), "Write it again" (P) |
| `stopped` / `unconfirmed` (`fw-unconfirmed`) | "The new firmware restarted by itself" | "m80fw 0.3.0 did not finish starting. You can put back m80fw 0.2.0." | "Keep 0.3.0" (S), "Put back m80fw 0.2.0" (P) |
| `stopped` / `unconfirmed_no_previous` | "The new firmware restarted by itself" | "m80fw 0.3.0 did not finish starting. Unplug the keyboard and plug it in. If it keeps restarting, write the firmware again." | "Close" (S), "Write it again" (P) |
| `stopped` / `other_build` | "The keyboard runs a different build" | "Expected 1a2b3c4d-hw. The keyboard reports 9f8e7d6c-hw." | "Close" (S) |
| `stopped` / `not_confirmed_after_restart` | "The update did not see the firmware start" | "The firmware was written. Connect the keyboard and the app checks it then." | "Close" (S) |
| Start refused, `locked` | no dialog: a plain toast "Unlock the computer to update the firmware" | | |
| Start refused, `busy` | the running job's flow opens | | |

### What closes the dialog, and the flow's own calls

* Its buttons: Cancel in the review (nothing is sent); Cancel during the job (`fw.cancel`); Close, Done and "Keep
  0.3.0" on a result (`fw.dismiss`: the dialog closes; a pending recovery and its banner stay; after "Keep 0.3.0" the
  `fw.unconfirmed` banner stays until the keyboard confirms a start); Close in `restarting` and `confirming` (the view
  only, the job finishes by itself). Escape and a scrim click act as the state's Close, Cancel or Done and do nothing
  where there is none (the unconfirmed result); nothing closes it while writing, verifying or cancelling. When the
  service stops, the dialog closes as every dialog does.
* **Cancelled**: a job that ends `not_flashed` / `cancelled` closes the flow with the plain toast "Update cancelled.
  Nothing was written." and the app dismisses it (`fw.dismiss`) without showing anything; `cancelled_in_flash_mode`
  keeps the dialog ("The firmware was not updated", with the way out of flash mode), because the person must act, and
  its Close dismisses it.
* **After a `refused` result** the app adds one line by the kind: "The keyboard is restarting with its current
  firmware." after every `refused` kind but `two_consoles` and `console_other` (found once the port was open: the job
  sent a hard reset); "To leave flash mode, unplug the keyboard and plug it in again." after `two_consoles` or
  `console_other` on the route `command` (no reset was sent; the keyboard waits in flash mode); nothing otherwise.
* **`entering` by route**: `command` "Putting the keyboard in flash mode…" with "The keyboard’s screen shows FLASH
  MODE."; `console` "Getting ready…" with no body, as `preparing`.
* **"Try again" for a `file` job found at app start**: the journal keeps no path, so the button reads "Install from a
  file…" and opens the file chooser, then the review.
* **Failed calls**: `fw.cancel` → the failed toast "Could not cancel the update: <reason>"; `fw.retry` → "Could not
  try again: <reason>"; the dialog keeps its state. A failed `fw.dismiss` shows nothing. `<reason>` is the error's
  message with its first letter lowered and its full stop dropped (`design/components/desktop/banner.md`), which is
  why the `-32010` messages are written as plain sentences (`ipc.md` "Errors").
* **A finished job not dismissed** (found at app start, or finished after the flow was closed): the flow never opens
  by itself; a result that needs attention shows in Device's Keyboard panel head as its title with "Show"; an
  `updated`, `rehearsed` or `cancelled` result is dismissed by the app (`fw.dismiss`) without showing anything, but
  only when the app showed that job in its flow or found it finished at its own start (a rehearsal run from `m80ctl`
  while the app is open is left for `m80ctl` to read).
* **Start refused**: `locked` closes the dialog with the plain toast "Unlock the computer to update the firmware";
  `busy` opens the running job's flow; `refused` shows the refused review with `data.refusals`.
* **Copy details** (when the shown reason's `detail` is not null): an ASCII report of the reason's `kind`, `text` and
  `detail` (`ipc.md` "Reason kinds"); the dialog stays.
* **Lifecycle while a job runs**: Device's Service panel shows Restart and Stop **disabled**, with the tooltip "Not
  while the firmware is being updated" (Open logs and Copy details work). This meets FU-C1 as written: the bridge
  still withholds `restart` and `stop` from `ServiceLifecycle.actions` and `restart_service` / `stop_service` change
  nothing (`ipc.md` §3); the UI draws the two disabled rather than leaving them out, because it knows from
  `FwStatus.job` why they are missing (request R-L3).

### Recovery is not safe mode (FU-D4)

While `fw.status.recovery` is set, the app never shows the safe-mode state for that keyboard, although its chip port
is on the bus: the sidebar card reads "Not connected", every page takes its no-keyboard form, the `fw.recovery`
banner shows, and the no-keyboard body's primary is "Write the firmware again…" (the recovery review), then "Check
USB ports". The problem `devices.safe_mode` is not shown while `recovery` is set (FU-DC4). In real safe mode (no
recovery), the safe-mode banner carries a secondary while `fw.status.keyboard` has `console` and `recorded` both
true: "Write the firmware again…" when `FwStatus.bundled.build` equals `keyboard.build` (the review of a `bundled`
`reinstall`, I11 amended), "Update the firmware…" otherwise; both send `{"kind": "bundled"}`.

When a recovery or "put back" job cannot find a keyboard on the bus, it uses the catch, and the catch's states above
apply: the ROM's console is on the bus at every power-on whatever the slot holds.

## Who may start an update

* **Only `fw.start`, with a confirmation** (A10), starts a job. The service never starts one by itself: not at link,
  not at start-up, not for a recovery (it offers one and waits).
* **Not while the computer is locked**: `fw.start` is refused `locked` when the session is locked or not on the
  console (macOS: `features::power::idle::macos::session_locked()`, the probe Deck uses; Windows:
  `WTSQuerySessionInformationW` `WTSSessionInfoEx` `SessionFlags`, in the feature's own `windows.rs`). A lock during a
  job does not stop it.
* **Not from plugins**: a plugin's host half runs behind `m80_plugin::PluginHost` (channel messages only, no IPC); the
  plugin runtime wave must never give plugins the `fw` namespace (request R-P1).
* **Not from Deck**: no Deck action type starts one (request R-D1); the bundled `m80ctl` has no command that writes
  (A11), so a `command` action has no product command to run.
* **In the app**: only the bridge's dedicated `fw_*` commands reach `fw.*`; its generic `rpc` command refuses every
  method in the `fw` namespace (`internal`, "fw.* is only reachable through the fw_* commands", `ipc.md` §3); the
  `fw_*` commands are granted to the main window only.
* **Known gap**: a program running as the same user can speak the IPC socket (0600, `host/docs/IPC.md` §1) like the
  app, as it could run esptool. The rules above make an update impossible through the product's own surfaces, not
  through the user's own programs.

## Problems

Reported through lifecycle's problems seam (`docs/contracts/lifecycle/README.md` "Seam: reporting problems";
`register("fw", &["fw.recovery", "fw.unconfirmed"])`). Allocation: pre-commit FU-P4.

| id | severity | set while | cleared | action |
|---|---|---|---|---|
| `fw.recovery` | error | the journal says a write to a keyboard started and did not verify (`write_interrupted`), set at the end of such a job and at every service start while it holds | a later job verifies a write to that keyboard; that keyboard links running m80fw | `open` `device` "Open Device" |
| `fw.unconfirmed` | warning | the last job ended `stopped` / `unconfirmed`, `unconfirmed_no_previous` or `not_started` and that keyboard has not confirmed a start since | the keyboard links and INFO shows `boot_count` 0; a later job to that keyboard reaches `writing` | `open` `device` "Open Device" |

Final words (*decided by the design*, 2026-11-15, `design/components/desktop/banner.md` "Problem wording";
`fixtures/problem_cases.json`; lifecycle's `fixtures/problems_examples.json` carries the same two examples):

| id | title | detail |
|---|---|---|
| `fw.recovery` | The keyboard’s firmware needs to be written again | An update was interrupted while writing. The keyboard cannot start until the firmware is written again. Nothing else on it was changed. |
| `fw.unconfirmed`, after `unconfirmed` | The new firmware did not finish starting | m80fw 0.3.0 restarted by itself. You can put back m80fw 0.2.0 on the Device page. |
| `fw.unconfirmed`, after `unconfirmed_no_previous` | The new firmware did not finish starting | m80fw 0.3.0 restarted by itself. Unplug the keyboard and plug it in. If it keeps restarting, write the firmware again on the Device page. |
| `fw.unconfirmed`, after `not_started` | The new firmware did not finish starting | The keyboard did not start m80fw 0.3.0 after the update. Write it again or put back the previous firmware on the Device page. |

"m80fw 0.3.0" is the job's target and "m80fw 0.2.0" the previous image the service keeps. Both problems carry "Open
Device", which the app does not draw on Device itself. `fw.unconfirmed` is derived again at every service start from
an unresolved `stopped` journal, as `fw.recovery` is from an unresolved `write_interrupted` one. While a job holds the
link, the link and device problems do not fire for it (`WaitCause::Held`, FU-S2; request R-G1 for
`devices.safe_mode`).

## On the keyboard

**No firmware change in v1** (A16). What the keyboard shows:
* route `command`: the FLASH MODE screen (`design/components/keyboard/flash-mode-screen.md`, "Ready to install
  firmware", with "Leave flash mode" when touch works) from REBOOT bootloader until the reset into the downloader;
  then the screen is dark or keeps its last picture (unknown, FU-H10); after the hard reset the new m80fw's start-up
  screen;
* route `console`: whatever safe mode or flash mode shows, then the same;
* route `catch`: the start-up for a fraction of a second at most, then the same.

The person's way out at any time before the write is the flash-mode screen's own: "Leave flash mode", or unplug and
plug in. The app says the screen may stop or go dark (the review), because nothing on the keyboard shows progress.

For later, not v1: a `caps` entry `flash_mode` in HELLO (research §7) instead of the version rule, and the design's
line for the flash-mode screen, "Keep the keyboard plugged in while the computer writes." (FU-D7, answered 2026-11-15:
it must be on the screen before the flashing tool takes the chip; which line it joins or replaces is the design's open
point; request R-FW2). Nothing changes on the keyboard now.

## macOS and Windows

| | macOS | Windows |
|---|---|---|
| driver | none (research §4, documented) | the console's CDC interface and m80fw's `303a:4001` bind to the inbox `usbser.sys` on Windows 10/11 (documented, Microsoft); the console's JTAG interface needs WinUSB only for debugging, never for flashing (documented, Espressif); Windows 7/8 out of scope |
| port names | the console and the link port share `/dev/cu.usbmodem21401` (**proven**): P1–P5 exist for this | COM numbers are given per (VID, PID, serial number); the console's serial is the MAC, so the two get different COM numbers (documented) — P1–P5 apply unchanged |
| permissions | no prompt for serial ports; no entitlement outside the App Sandbox (not used); Developer ID, hardened runtime and notarisation need none (research §4) | none; unsigned builds meet SmartScreen; no driver package |
| sleep | `IOPMAssertionCreateWithName(kIOPMAssertPreventUserIdleSystemSleep)` for the job | `SetThreadExecutionState(ES_CONTINUOUS \| ES_SYSTEM_REQUIRED)` on the job's thread |
| locked | `session_locked()` (CoreGraphics session dictionary) | `WTSQuerySessionInformationW` `WTSSessionInfoEx` (`WTS_SESSIONSTATE_LOCK`) |
| enumeration | serialport 4.10.1 (VID, PID, serial, product; never opens) | the same (SetupAPI) |
| a busy port | the open fails `EBUSY` (serialport opens exclusively) → `port_busy` | serialport folds `ERROR_ACCESS_DENIED` into its "no device" kind (lifecycle "Known gaps"): a failed open of a console that is still listed is reported `port_busy`, one no longer listed `lost` |
| status | the target; nothing here ran on hardware yet | **unverified**: compiled and packaged by the Builds workflow (`docs/BUILDS.md`), never run; no Windows test runs anywhere. The catch's timing over SetupAPI enumeration, the DTR/RTS reset through `usbser.sys`, the lock flag, the sleep call, the bundled image's path and the COM naming are all to be checked (FU-H13) |

Linux: the feature compiles (serialport works there); the app's lifecycle does not support Linux login items; nothing
is tested on Linux hardware.

## Seams

### FU-S1. The guard crate `m80-flash` (owner **fw-flash**; consumer **fw-host**)

A new crate, `host/crates/m80-flash/`, the only code that talks to the ROM downloader. Pure parts (the image, the
manifest, the rules) and the device parts behind traits, so every rule is tested against a fake chip as `tools/hw`
tests its guards against a fake esptool (`EspToolBase`). Signatures fixed here; the stub (pre-commit FU-P2) holds
them with minimal bodies and the minimal fakes below.

```rust
//! host/crates/m80-flash/src/lib.rs
pub const APP_OFFSET: u32 = 0x1_0000;
pub const APP_MAX: u32 = 0x50_0000;
pub const BOOT_REGION: std::ops::Range<u32> = 0x2000..0x9000;
pub const FLASH_SIZE: u32 = 8 << 20;
pub const CHIP_ID_ESP32P4: u16 = 0x12;
pub const CONSOLE_VID_PID: (u16, u16) = (0x303A, 0x1001);
pub const LINK_VID_PID: (u16, u16) = (0x303A, 0x4001);
pub const KEYBOARD_VID: u16 = 0x4D57;
/// SHA-256 of the unit's bytes 0x2000..0x9000 (vendor bootloader + partition table, re/FINDINGS.md §9), FU-P2.
pub const VENDOR_BOOT_REGION_SHA256: [u8; 32] = [/* FU-P2 */];

/// Why something was refused: a kind of ipc.md "Reason kinds" and a detail for the log and `Reason.detail`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal { pub kind: &'static str, pub detail: String }

pub mod image {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct FlashHeader { pub size: u32, pub mode: String, pub freq_mhz: u32 }
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct AppDesc { pub project: String, pub version: String, pub idf: String, pub date: String,
                         pub time: String, pub elf_sha256: [u8; 32] }
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct AppImage { pub size: u32, pub chip_id: u16, pub min_rev: u16, pub max_rev: u16,
                          pub flash: FlashHeader, pub desc: Option<AppDesc> }
    /// ipc.md §4.
    #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub struct Manifest { /* the fields of ipc.md §4 */ }
    /// I2: a valid app image (the port of hw_espimage.parse_app_image(require_hash=True)).
    pub fn parse_app_image(bytes: &[u8]) -> Result<AppImage, super::Refusal>;
    /// "<16 hex>" of the descriptor's ELF SHA-256; None when it is all zeros.
    pub fn build_id(desc: &AppDesc) -> Option<String>;
    /// An image that passed I1–I8. The only way to get one is `check_image`; `Session::write` takes nothing else.
    #[derive(Debug, Clone)]
    pub struct CheckedImage { /* bytes (shared), sha256, md5, AppImage, Manifest */ }
    impl CheckedImage {
        pub fn bytes(&self) -> &[u8];
        pub fn sha256(&self) -> [u8; 32];
        pub fn image(&self) -> &AppImage;
        pub fn manifest(&self) -> &Manifest;
    }
    /// I1–I8, all of them (every failure listed, in table order).
    pub fn check_image(bytes: Vec<u8>, manifest: Option<&Manifest>, proto_major: u32)
        -> Result<CheckedImage, Vec<super::Refusal>>;
}

pub mod ports {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PortEntry { pub path: String, pub vid: Option<u16>, pub pid: Option<u16>,
                           pub serial: Option<String>, pub product: Option<String> }
    /// An opened console, consumed by `Connector::connect`. Opaque.
    pub trait ConsolePort: Send + std::fmt::Debug {}
    /// The USB world. `list` never opens a port; `open_console` opens exactly `entry.path`, once, and refuses an
    /// entry that is not 303a:1001 (P3, P4).
    pub trait PortWorld: Send + Sync + std::fmt::Debug {
        fn list(&self) -> std::io::Result<Vec<PortEntry>>;
        fn open_console(&self, entry: &PortEntry) -> std::io::Result<Box<dyn ConsolePort>>;
    }
    /// serialport 4.10.1.
    #[derive(Debug, Default)] pub struct SystemPorts;
}

/// Time for the catch and the timeouts; tests use a fake clock.
pub trait Clock: Send + Sync + std::fmt::Debug {
    fn now(&self) -> std::time::Instant;
    fn sleep(&self, d: std::time::Duration);
}

pub mod catch {
    /// What the catch reports while it runs (the job maps them to `waiting_for`).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum CatchEvent { WaitingUnplug, Gone, WaitingPlug, Appeared { path: String }, ResetSent { after_ms: u32 } }
    #[derive(Debug)]
    pub enum CatchOutcome { Caught(Box<dyn super::Flasher>), LostRace, NeverAppeared, SyncFailed(String),
                            TwoConsoles, Cancelled, StillPlugged }
    /// One unplug / plug-in (hw_catch.Catcher.run without its refusals, which the job makes itself).
    pub fn catch_once(ports: &dyn super::ports::PortWorld, conn: &dyn super::Connector, clock: &dyn super::Clock,
                      cancel: &std::sync::atomic::AtomicBool, events: &mut dyn FnMut(CatchEvent)) -> CatchOutcome;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipInfo { pub chip: String, pub revision: u16, pub mac: String, pub flash_size: u32 }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityInfo { pub flags: u32, pub flash_crypt_cnt: u32, pub chip_id: Option<u16> }
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FlashError { #[error("connection lost: {0}")] Lost(String), #[error("{0}")] Other(String) }
pub type Progress<'a> = &'a mut dyn FnMut(u64, u64);

/// The narrow device interface (what espflash gives, research §3). Implemented by the espflash wrapper and the
/// fake. Never exposes erase, eFuse, or an unbounded write: `write_region` is called by `Session` only.
pub trait Flasher: Send + std::fmt::Debug {
    fn watchdogs_off(&mut self) -> Result<(), FlashError>;
    fn chip(&mut self) -> Result<ChipInfo, FlashError>;
    fn security(&mut self) -> Result<SecurityInfo, FlashError>;
    fn read(&mut self, addr: u32, len: u32, progress: Progress<'_>) -> Result<Vec<u8>, FlashError>;
    fn md5(&mut self, addr: u32, len: u32) -> Result<[u8; 16], FlashError>;
    fn write_region(&mut self, addr: u32, data: &[u8], progress: Progress<'_>) -> Result<(), FlashError>;
    fn hard_reset(&mut self) -> Result<(), FlashError>;
}
/// Resets a just-opened console into the downloader, syncs, loads the stub (refusing an unknown revision).
pub trait Connector: Send + Sync + std::fmt::Debug {
    fn connect(&self, port: Box<dyn ports::ConsolePort>) -> Result<Box<dyn Flasher>, FlashError>;
}
/// espflash 4.7.0 (`default-features = false, features = ["serialport"]`), `ResetAfterOperation::NoResetNoStub`.
#[derive(Debug, Default)] pub struct EspflashConnector;

/// What the job expects of the chip (A3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expect { pub mac: String, pub revision: Option<u16>, pub boot_region_sha256: [u8; 32],
                    pub allow_unknown_app: bool }
/// What the checks found (for the keyboard record and the log).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceReport { pub chip: ChipInfo, pub security: SecurityInfo, pub boot_region_sha256: [u8; 32],
                          pub factory: (u32, u32), pub installed: Option<image::AppDesc> }
#[derive(Debug)]
pub enum Stop { Refused(Vec<Refusal>), Failed(FlashError) }

/// The guard: the only sequence there is. connect → (watchdogs off inside) → check → [read_installed] → write →
/// verify → hard_reset | leave_in_downloader. `write` is refused unless `check` passed for the same image; it writes
/// `[APP_OFFSET, APP_OFFSET + len)` only, and only when that lies inside the device's factory partition and
/// `APP_MAX` (the port of EspToolBase.write_flash's `allowed_writes`).
#[derive(Debug)]
pub struct Session { /* Box<dyn Flasher>, state */ }
impl Session {
    pub fn start(flasher: Box<dyn Flasher>, clock: &dyn Clock, reset_at: std::time::Instant) -> Result<Session, Stop>;
    pub fn check(&mut self, expect: &Expect, image: &image::CheckedImage) -> Result<DeviceReport, Stop>;
    /// The installed app, its own length, when it parses as a valid m80fw image (A4); None otherwise.
    pub fn read_installed(&mut self, progress: Progress<'_>) -> Result<Option<Vec<u8>>, Stop>;
    pub fn write(&mut self, image: &image::CheckedImage, progress: Progress<'_>) -> Result<(), FlashError>;
    /// MD5, the byte-for-byte read-back, the boot region again. Err(Refused) on a mismatch.
    pub fn verify(&mut self, image: &image::CheckedImage, progress: Progress<'_>) -> Result<(), Stop>;
    pub fn hard_reset(self) -> Result<(), FlashError>;
    /// Closes the port without a reset (A6).
    pub fn leave_in_downloader(self);
}

/// Behind the cargo feature `fake` (m80d's tests enable it): an 8 MB flash, registers, faults.
pub mod fake {
    #[derive(Debug, Clone)]
    pub enum Fault { NoSync, LostRace, DisconnectAt { stage: &'static str, byte: u64 }, Mac(String),
                     Revision(Option<u16>), Security(u32), BootRegion, InstalledApp(Vec<u8>),
                     ReadbackFlip { at: u32 }, Md5Wrong, WatchdogFiresAfter(std::time::Duration),
                     ConsoleSerial(Option<String>) }
    /// The chip: flash contents, MAC, revision, security, the RTC watchdog's state; records every call.
    #[derive(Debug, Clone)] pub struct FakeChip { /* … */ }
    impl FakeChip {
        /// A healthy unit: P4 v1.3, 8 MB, security off, a boot region whose SHA-256 is `boot_region_sha256()`,
        /// the vendor partition table, `installed` at 0x10000.
        pub fn unit(mac: &str, installed: &[u8]) -> FakeChip;
        pub fn with(self, fault: Fault) -> FakeChip;
        pub fn boot_region_sha256(&self) -> [u8; 32];
        pub fn flash(&self) -> Vec<u8>;
        pub fn calls(&self) -> Vec<String>;
    }
    #[derive(Debug)] pub struct FakeConnector { /* shares a FakeChip */ }
    /// A scripted USB world: steps such as "keyboard unplugged at t", "console appears at t for d ms".
    #[derive(Debug)] pub struct FakePorts { /* … */ }
    #[derive(Debug)] pub struct FakeClock { /* … */ }
}
```

The stub's fakes (FU-P2) are healthy only (no faults); fw-flash adds the faults. fw-host may rely on the names above
from the start.

### FU-S2. Holding the link (owner **fw-host**, additive in `host/crates/m80-link/src/supervisor.rs`)

```rust
impl LinkHandle {
    /// From now on the supervisor opens no port until the hold is dropped. A session that is up stays usable until it
    /// ends (the keyboard drops USB) or `close_session` ends it; then the state is `Waiting` with `WaitCause::Held`.
    pub fn hold(&self, why: &'static str) -> LinkHold;
}
/// Dropping it resumes the supervisor's normal connect loop at once.
#[derive(Debug)]
pub struct LinkHold { /* … */ }
impl LinkHold {
    /// Ends the current session (if any) and returns once its port is closed.
    pub async fn close_session(&self);
}
pub enum WaitCause { /* existing variants */ Held }   // the enum is #[non_exhaustive]: additive
```

Rules: a second `hold` while one exists is allowed (the supervisor stays held until both are dropped); `status.link`
shows `waiting` with `last_error` "held for a firmware update"; lifecycle's link reporter treats `Held` as "another
cause" and clears its three problems (as it does today).

### FU-S3. The feature's environment (owner **fw-host**)

```rust
/// host/crates/m80d/src/features/fw/env.rs — everything the feature touches on the real system.
pub struct FwEnv {
    pub data_dir: std::path::PathBuf,                     // <data dir>/fw/ (journal, keyboards, images)
    pub bundled_dir: Option<std::path::PathBuf>,          // macOS <exe>/../Resources/firmware, Windows <exe dir>/firmware, Linux also <exe dir>/../lib/MASS80 Manager/firmware
    pub ports: std::sync::Arc<dyn m80_flash::ports::PortWorld>,
    pub connector: std::sync::Arc<dyn m80_flash::Connector>,
    pub clock: std::sync::Arc<dyn m80_flash::Clock>,
    pub locked: std::sync::Arc<dyn Fn() -> bool + Send + Sync>,
    pub sleep: std::sync::Arc<dyn SleepGuard>,
    pub boot_region_sha256: [u8; 32],                     // m80_flash::VENDOR_BOOT_REGION_SHA256 in real()
}
pub trait SleepGuard: Send + Sync + std::fmt::Debug {
    /// Holds the computer awake until the returned value is dropped.
    fn hold(&self, why: &str) -> Box<dyn Send>;
}
impl FwEnv {
    /// The real system. Only main.rs calls it (a grep test), inserting it into `ServiceOptions::extensions`. Never
    /// fails: what it cannot set up (no data dir, no bundled image) is logged and left out (`inert` parts).
    pub fn real() -> FwEnv;
    /// No ports, no flasher, no bundled image: `fw.start` is refused `unavailable`. What a service gets without the
    /// extension, so no test can reach a real port by accident.
    pub fn inert(data_dir: std::path::PathBuf) -> FwEnv;
}
```

## Acceptance tests: what runs without hardware, and what cannot

**Without hardware** (each lane's own suites, `tools/test-all.sh --lane service|ui|tools`):
* **The image and manifest rules** (I1–I12): synthetic images built by a test helper (segments, checksum, appended
  hash, descriptor, header) and every way to break each rule; `tools/hw/hw_espimage.py`'s cases ported; a `test` build
  marker; manifests that disagree in each field. (fw-flash)
* **The guard** against `FakeChip`: every K5–K13 refusal; watchdogs off is the first call after sync and a
  `WatchdogFiresAfter` fault is never reached; no `write_region` outside `[0x10000, 0x10000 + len)` whatever the image
  or table says (a crafted table, an image larger than the partition); verify mismatch → one rewrite → `Refused`;
  `DisconnectAt` in each stage; `read_installed` for a valid, a stock and a garbage slot. (fw-flash)
* **The catch** over `FakePorts` and `FakeClock`: unplug detection, ≤ 20 ms polling, open at first sight, open once,
  lost race, never appeared, sync failed, two consoles, cancel in each wait. (fw-flash)
* **The espflash wrapper** against a fake ROM-downloader peer on a pseudo-terminal pair (Unix: SLIP framing; SYNC,
  READ_REG/WRITE_REG with the eFuse MAC and the LP_WDT registers, the stub upload and its greeting, FLASH_BEGIN/DATA/END,
  SPI_FLASH_MD5, READ_FLASH; an 8 MB flash) — if espflash's `Connection` accepts such a port. If it takes only a real
  serial device, the wrapper is compile-checked only and the lane says so; everything above it is tested through the
  fake. The reset lines (DTR/RTS) cannot be observed on a pseudo-terminal: the peer resets on the protocol, not the
  lines. (fw-flash)
* **The job** in m80d with `FwEnv` fakes, m80-sim and a paused clock: every route (`command` with the sim's REBOOT
  bootloader making the fake console appear; `console`; `catch` with its prompts), the hold (the sim sees no reconnect
  while held, one after), every stage's journal, every cancel rule, `locked`, `busy`, `confirm_mismatch`, the outcomes,
  the link back with a sim restarted reporting the new `fw_ver` and INFO `build` (`SimConfig.info_extra`), `boot_count`
  0 → `updated`, a sim that restarts again → `unconfirmed`; a service restarted with a journal at each stage (the
  start-up table); `fw.recovery` and `fw.unconfirmed` set and cleared; the store's retention; `fw` notifications in
  order; `FwEnv::real` only in `main.rs`. (fw-host)
* **The hold** in m80-link's own tests: no connect attempt while held, `close_session`, two holds, `WaitCause::Held`.
  (fw-host)
* **The bridge**: each `fw_*` command against a fake JSON-RPC server answering the fixtures; `rpc` refuses `fw.*`;
  lifecycle's Restart and Stop withheld while a job runs; the packaging dry run lists the firmware resources.
  (fw-bridge)
* **The UI**: every state of "The flow" from fixtures through `MockFwClient`; the panel per `offer`; no Cancel while
  writing; the review's notes. (fw-ui)
* **The manifest writer**: `preflight.sh --manifest` against the tools' fake builds; no manifest on a STOP. (fw-tools)
* **Cross-stack** (integration): the real m80d against the emulated m80fw 0.2.0: `fw.start` → REBOOT bootloader reaches
  the emulator, its flash-mode screen and the USJ present (`tests/test_m80fw_safemode_usb.py`'s observables); from
  there the fake world presents the console and `FakeChip` answers; the emulated keyboard is restarted and links
  again. The emulator does not implement the ROM serial protocol, so the write itself is the fake's.

**Only on hardware** (the checklist below): espflash against the real ROM and stub; the watchdog writes; the
USB-JTAG reset's timing in the catch and under launchd; the console's serial number; the hard reset bringing m80fw
back; the screen in the downloader; what a corrupt slot does; real write and read speeds; macOS's reuse of the name in
practice; Windows, all of it.

## Lanes and ownership

"Owns" is exhaustive and overlaps no other lane's paths. A stub is replaced by its owner only, keeping every signature.

| lane | branch | read | owns | replaces | builds and tests against | test lanes |
|---|---|---|---|---|---|---|
| fw-flash | `fw-flash` | "Image acceptance rules", "The keyboard", "The route" (the catch), "Port ownership", "The job" (`connecting` to `verifying`), "Watchdogs", FU-S1; `ipc.md` "Reason kinds", §4 (manifest) | `host/crates/m80-flash/**` | FU-P2's stub bodies and minimal fakes | its fakes; synthetic images; the pseudo-terminal ROM peer if espflash allows it | service |
| fw-host | `fw-host` | everything but "What the person sees" (read it for the reasons' wording); `ipc.md` §1, §2, §4 | `host/crates/m80d/src/features/fw/**`, `host/crates/m80-ipc/src/api/fw.rs` (docs and helpers only; the types are FU-P3's), `host/crates/m80ctl/src/cmd/fw.rs`, `host/crates/m80-link/src/supervisor.rs` (additive: FU-S2), `host/crates/m80-link/tests/hold*.rs` (new), `host/tests/fw*.rs` (new), `host/docs/ipc/fw.md` (new) | FU-P3's stubs | `m80_flash::fake` (the stub's, then fw-flash's), m80-sim, temporary data dirs, tokio's paused clock, the problems seam | service |
| fw-bridge | `fw-bridge` | "Who may start an update", "Where images come from" (packaging), "Conflicts" FU-C1, FU-C3; `ipc.md` §3 | `host/ui/src-tauri/src/fw/**`, in `host/ui/src-tauri/src/lib.rs` the `rpc` refusal of `fw.*` and the `fw_*` registrations beyond FU-B1, the one actions rule in `host/ui/src-tauri/src/lifecycle/**` (Restart and Stop withheld while a job runs), `host/ui/src-tauri/capabilities/**`, `host/ui/src-tauri/tauri.bundle.conf.json` (the firmware resources), `host/ui/src-tauri/.gitignore` (`firmware/`), `host/ui/scripts/bundle.mjs` (`--firmware`), `host/ui/src-tauri/tests/fw*.rs` (new), `host/ui/README.md` (a section) | FU-B1 | fake JSON-RPC servers answering the fixtures; the lifecycle Supervisor's existing tests unchanged | ui (`cargo test` in `src-tauri`) |
| fw-ui | `fw-ui` | "What the person sees", "Problems", "The design's answers (2026-11-15)"; `ipc.md` §3 (TypeScript); `design/screens/desktop/firmware-update.md` (the flow, its data table, states and copy, cancel by stage, what closes the dialog, the final reason wording) with `device.md`, `states.md`, `components/desktop/{banner,dialog,progress-bar,sidebar}.md`, `foundations/wording.md`, read from the branch `design-system` (`git show design-system:<path>`) | `host/ui/src/fw/**` | FU-U1's stubs | `MockFwClient` with the fixtures | ui |
| fw-tools | `easy-update` (taken over 2026-11-15; done, merged) | "Where images come from" (the manifest), `ipc.md` §4 | `tools/hw/hw_preflight.py` (`--manifest`, `--manifest-out`; `image_verdicts`, `check(checkout=False)`, `manifest_for`), `tools/hw/preflight.sh` (its usage line), `tests/tools_hw/test_preflight_manifest.py`, `tools/hw/README.md` (the preflight section's paragraph on `--manifest`; "The desktop app updates too"); and the release store: `releases/**`, `scripts/update.sh`, `scripts/release-firmware.sh`, `tools/hw/{hw_store,hw_release,hw_store_update}.py`, hooks in `tools/hw/hw_update.py`, `tests/tools_hw/{store_world,test_store,test_store_update,test_release}.py` | — | the fake builds of `tests/tools_hw`, `fixtures/image_cases.json`, `fixtures/manifest_030.json` | tools |
| firmware | — | — | **none in v1** (A16) | — | — | — |
| tests | — | — | no lane of its own: the fakes are each lane's (`m80_flash::fake` in fw-flash, the m80-sim scenarios in fw-host, fake servers in fw-bridge, `MockFwClient` in fw-ui); the cross-stack scenario is integration's | — | — | — |
| integration | maintainer | — | this contract, the pre-commits, `tests/crossstack/test_fw_update.py`, the `host/docs/IPC.md` row, the lifecycle allocation rows (FU-P4), `docs/contracts/GAPS.md` | — | — | crossstack |

* fw-flash and fw-host branch the same day once FU-P1 to FU-P5 are on `main`; fw-host builds against the stub's
  healthy fakes until fw-flash merges, and its tests must keep passing after. **Merge order**: fw-flash, then fw-host
  (its fault tests use fw-flash's faults; until then they are written against the stub and marked by name
  `fault_*`, run after the merge), then fw-bridge, fw-ui. fw-tools is independent and may merge first; fw-bridge's
  packaging test runs the dry run only.
* Nothing here may be run against the keyboard by a test or a contributor's tooling. The first real use is the owner's checklist.

## Pre-commits

By the maintainer, before the fw lanes branch, in this order.

| # | what | files |
|---|---|---|
| FU-P1 | **The toolchain.** Raise `rust-version` from 1.90 to **1.95** and say so in the READMEs; the build machine's stable Rust must be ≥ 1.95 (it has 1.90.0 today: `rustup update stable`, owner question Q4); run the **full host gate** (`tools/test-all.sh --lane service --lane ui --lane crossstack`) and fix what new lints or behaviour a newer compiler finds, as its own commit. When no host lane is in flight (a lint fix may touch any lane's files). Why not the alternatives: espflash 4.5.0 builds on 1.90 but ships an older stub from esptool's legacy `stub_flasher/1` that never ran on this unit, while 4.7.0's stub equals the one esptool 5.6.0 ran on it byte for byte (research §1); compiling 4.7.0 on 1.90 with `--ignore-rust-version` (the research's probe) is not a supported configuration, and resolver 3 would otherwise pick older dependency versions; the esptool sidecar (≈63 MB, GPL-2.0-or-later, notarisation of embedded binaries) is the fallback of A1, not a v1 path | `host/Cargo.toml`, `host/ui/src-tauri/Cargo.toml`, `host/README.md`, `host/ui/README.md`; the lint fixes wherever they are |
| FU-P2 | **The guard crate's stub and the dependencies**, one online fetch: workspace entries `espflash = { version = "=4.7.0", default-features = false, features = ["serialport"] }`, `serialport = "=4.10.1"` (direct; already in the lock through tokio-serial), `md-5` (MD5 of the image); `host/crates/m80-flash/` with FU-S1's signatures, minimal bodies (the stub's `check_image` checks only I1 and the manifest's `sha256` and `size`, enough for fw-host's tests; `EspflashConnector::connect` and `SystemPorts::open_console` return an error "not built yet", so the stub can never reach a device), the healthy fakes and `VENDOR_BOOT_REGION_SHA256` computed from the unit's bytes 0x2000..0x9000 in `third_party/device_dump/` and checked against `third_party/vendor_rom/bootloader.bin` + `partition-table.bin` padded with 0xFF (both untracked; worktrees link them): if the two disagree, stop and report; the licences of the new crates noted in `host/ui/THIRD-PARTY-NOTICES.md` | `host/Cargo.toml`, `host/Cargo.lock`, `host/crates/m80-flash/**`, `host/ui/THIRD-PARTY-NOTICES.md` |
| FU-P3 | **The `fw` feature's scaffold**: the registry lines (`fw,` in `host/crates/m80d/src/features/mod.rs`, `host/crates/m80-ipc/src/api/mod.rs` `namespaces!`, `host/crates/m80ctl/src/cmd/mod.rs`); `api/fw.rs` with every type of `ipc.md` §1 (fixed); `cmd/fw.rs` (stub: "not built yet"); `features/fw/mod.rs` (the `Feature` `fw`: `methods()` the six of `ipc.md` §1, `fw.status` answering an empty `FwStatus`, the others `-32010` `unavailable`; topic `fw`; `FwEnv` from the extensions, else `FwEnv::inert`), `features/fw/env.rs` (FU-S3, `real()` a stub returning `inert`); in `host/crates/m80d/src/main.rs` the one line `extensions.insert(m80d::features::fw::FwEnv::real());` into lifecycle L7's `extensions`; `host/crates/m80d/Cargo.toml`: `m80-flash` (and its `fake` feature for dev), the `windows-sys` features `Win32_System_Power` and `Win32_System_RemoteDesktop`, the FFI comment naming `src/features/fw/{macos,windows}.rs`; `host/tests/common/mod.rs` `service_paths` classifies `fw` (`<data dir>/fw/`) | as listed |
| FU-P4 | **The problem ids** `fw.recovery`, `fw.unconfirmed` in lifecycle's allocation record ("Problem ids" table, lane fw-host) and its fixtures (`problems_allocation.json`, `problems_examples.json`, through `gen_fixtures.py`, `--check`) | `docs/contracts/lifecycle/README.md`, `docs/contracts/lifecycle/fixtures/**` |
| FU-P5 | **This contract's fixtures**: written (2026-11-15) in `docs/contracts/fw-update/fixtures/` by `gen_fixtures.py` (`--check` compares; `fixtures/README.md` lists every file): `constants.json`, `reason_kinds.json`, `image_cases.json` (I1–I8 on synthetic images), `offer_cases.json`, `check_cases.json` (K1–K4, I9, I11, the route), `start_cases.json` (params, environment, confirmation), `device_cases.json` (K5–K13, I9, I10), `cancel_cases.json`, `journal_*.json` with `startup_cases.json`, `problem_cases.json`, `manifest_030.json`, `manifest_previous_020.json`, `keyboard_record.json`, `ipc_fw_status_*.json` (each stage, `waiting_for`, outcome, recovery), `ipc_fw_check_*.json`, `ipc_fw_start*.json`, `ipc_fw_cancel.json`, `ipc_fw_retry.json`, `ipc_fw_dismiss.json`, `ipc_fw_subscribe.json`, `ipc_fw_error_*.json`, `fw_notification_sequence_*.json` (a command-route update, a catch with one lost race, a write interrupted and recovered), `app_fw_*.json`. Not checked by `tools/test-all.sh` (no step runs contracts' generators); each lane's tests load them | `docs/contracts/fw-update/fixtures/**` |
| FU-B1 | **The bridge slot**: `host/ui/src-tauri/src/fw/mod.rs` (stub commands answering `service_down`), its registration in `lib.rs`'s `invoke_handler` | `host/ui/src-tauri/src/lib.rs`, `host/ui/src-tauri/src/fw/mod.rs` |
| FU-U1 | **The UI stubs**: `host/ui/src/fw/` `types.ts` (`ipc.md` §3), `client.ts`, `tauriFw.ts`, `mockFw.ts` (`MockFwClient`), `factory.ts`, `FwProvider.tsx` (`useFw()`), `FirmwarePanel.tsx` (`variant: "overview" \| "device"`, rendering today's caption "Updates from the app are not available yet."), `UpdateFlow.tsx` (renders nothing), `testing.ts` | `host/ui/src/fw/**` |
| FU-U2 | **The UI slots** in shared files: `main.tsx` (`<FwProvider client={createFwClient()}>` inside the providers), `test/render.tsx` (a `fw` client parameter defaulting to `new MockFwClient()`), `features/overview/Overview.tsx` (`<FirmwarePanel variant="overview" />` after the Service panel) — before `gaps1-ui-core` branches (FU-C5) | as listed |

## Conflicts with existing contracts

Recorded, not resolved; the other contracts are unchanged.

1. **FU-C1 — lifecycle: Restart and Stop during a job.** Lifecycle offers Restart and Stop in `running`
   (`lifecycle/fixtures/actions.json`) and the restart for an `update` ("Version check"); `service.stop` stops the
   service at once. Either kills a write. This contract has the bridge withhold both (and the update restart) while
   `fw.status.job` runs (A15), with lifecycle's rule "a command whose action is not in `actions` changes nothing";
   lifecycle's `actions.json` and its states table do not say so yet. A stop from a terminal still interrupts (the
   journal recovers).
2. **FU-C2 — lifecycle: problem ids.** `fw.recovery` and `fw.unconfirmed` must be allocated in lifecycle's "Problem
   ids" table ("a new id is added here by the maintainer, for exactly one feature"): FU-P4.
3. **FU-C3 — lifecycle: `host/ui/src-tauri/**` and packaging** belong to lifecycle-bridge ("a wave adding an app
   command asks the maintainer"; `scripts/bundle.mjs`, `tauri.bundle.conf.json`). fw-bridge needs the files of its
   row; lifecycle's packaging gains a firmware resource and `bundle.mjs --firmware`.
4. **FU-C4 — gaps1 row 32: `devices.safe_mode`** (gaps1-core-host, not built) is set while the link is down and a
   chip port is listed: exactly the state of every job between REBOOT and the restart. Request R-G1: not while the link
   waits with `WaitCause::Held`.
5. **FU-C5 — gaps1-ui-core owns `host/ui/src/features/overview/**` and `components/{States,DeviceGate}*`**: the
   firmware panel's slot (FU-U2) and the safe-mode body's "Update the firmware" way (FU-D4) are in its files. FU-U2 is
   pre-committed before it branches; the safe-mode body's button is request R-G2.
6. **FU-C6 — m80-link `supervisor.rs`** was lifecycle-problems' (additive `WaitCause`, merged). fw-host adds FU-S2 to
   it; no wave-3 lane lists it, so nothing overlaps unless one is added.
7. **FU-C7 — design `device.md`**: "Firmware updates: none … 'Updates from the app are not available yet.'" and its
   open point. Replaced by FU-D1 once the design answers; until then fw-ui shows the proposals of "What the person
   sees" and keeps the caption when the service has no `fw` namespace.
8. **FU-C8 — `GAPS.md` row 31** promised "the same checks as `tools/hw` (identity, image SHA, read-back)". Identity is
   weaker without the backup (no JEDEC id, no backup hash: "The keyboard"); the row now says so and points here.
9. **FU-C9 — lifecycle's plist `ProcessType Background`** (`lifecycle/README.md` "The plist"): macOS may throttle a
   background job's timers and I/O; the catch needs its reset within about a second of the console appearing. Unknown
   until FU-H2 runs under the login item. Request R-L1 if it loses.
10. **FU-C10 — `tools/hw` tells two timeouts.** `tools/hw/README.md` says `update.sh` waits 15 s for the console after
    REBOOT; `hw_update.py` waits 30 s (`CONSOLE_WAIT_S`). This contract takes the code's 30 s.

## Conflicts with the design (2026-11-15)

Places where the design's flow and the contract's job model disagreed, checked state by state (stages,
`waiting_for`, outcomes, cancel rules, what closes the dialog). **All answered by the design** (0a55812,
2026-11-15; "The design's answers to the conflicts"); each keeps its proposal and gains its outcome.

1. **FU-DC1 — a cancelled result stays in `FwStatus.job`.** The design closes the flow on `cancelled` with a toast
   but sends no `fw.dismiss`; Device's head then shows "a finished job that needs attention" (the result's title with
   "Show") right after the person cancelled. Proposal: the app dismisses a `cancelled` result as it does `updated`
   and `rehearsed` (design).
   **Answered**: as proposed; `cancelled_in_flash_mode` keeps its dialog and is dismissed by its Close.

2. **FU-DC2 — "The keyboard is restarting with its current firmware" after a refusal.** The design adds the line
   after "every `refused` kind but `two_consoles`". `console_other` is refused before the console is opened, so no
   reset is sent either; and after the command route both leave the keyboard in flash mode. Proposal: the line only
   after the device checks (K6 to K13, I9, I10); after `two_consoles` and `console_other` the line "To leave flash
   mode, unplug the keyboard and plug it in again." when the route was `command` (design).
   **Answered**: as proposed (the two lines and when each shows: "What closes the dialog, and the flow's own
   calls").

3. **FU-DC3 — `entering` says "The keyboard’s screen shows FLASH MODE."** True on the route `command`; on the route
   `console` the keyboard is already in safe mode (its screen reads SAFE MODE) or flash mode. Proposal: the sentence
   only when `FwJob.route` is `command` (design).
   **Answered**: as proposed; on the route `console` `entering` reads "Getting ready…" with no body.

4. **FU-DC4 — recovery and `devices.safe_mode`.** The design never shows the safe-mode state while `fw.status.recovery`
   is set, but gaps1's `devices.safe_mode` problem (link down, a chip port listed) would still be set and show its
   banner. Proposal: request R-G3 (service side: not set while a recovery is pending for that keyboard), or the app
   hides it while `recovery` is set (design).
   **Answered**: the app does not show `devices.safe_mode` while `fw.status.recovery` is set; R-G3 withdrawn.

5. **FU-DC5 — "Update the firmware…" in safe mode can be refused `same_build`.** The safe-mode banner sends
   `bundled`; with no link the installed version is the keyboard record's, and when it equals the app's build
   `fw.check` refuses `same_build` ("Nothing to do.") although the keyboard is stuck in safe mode. Proposal (contract,
   not made: it changes `check_cases.json`'s model): without a link, an equal build is verdict `reinstall`, not
   refused. Until then a keyboard in safe mode that runs the app's own build cannot be written from the safe-mode
   banner; "Write it again" (a pending recovery) and `tools/hw` still can.
   **Answered**: the contract rule changed as proposed (I11, approved by the maintainer); the safe-mode banner
   reads "Write the firmware again…" for an equal build.

6. **FU-DC6 — "Try again" for a `file` job found at start.** The design sends the job's own source with
   `FwJob.target.path`; a job restored from the journal at start has no path (the journal keeps `sha256`, `version`,
   `build`, `size`), so `target.path` is null. Proposal: for a restored `file` job the app offers "Install from a
   file…" instead of "Try again" (design); a path in the journal would be a format change, not proposed now.
   **Answered**: as proposed ("Install from a file…" opens the file chooser, then the review).

7. **FU-DC7 — the silent dismissal and `m80ctl fw rehearse`.** The app dismisses an undismissed `rehearsed` result
   "finished after its flow was closed"; a rehearsal started with `m80ctl` while the app is open is such a job, and the
   dismissal empties `FwStatus.job` under `m80ctl fw status`. Harmless for `m80ctl fw rehearse` (it reads the result
   from the notification). Proposal: the app dismisses silently only jobs it showed, or found at its own start
   (design).
   **Answered**: as proposed.

## Requests to other contracts

* **R-G1 — gaps1 (gaps1-core-host), row 32**: `devices.safe_mode` is not set while `link.wait_cause()` is
  `WaitCause::Held` (FU-S2).
* **R-G2 — gaps1 (gaps1-ui-core), row 32's safe-mode body**: when `fw.status.recovery` is set, or a console is listed
  and `fw.check {"kind": "bundled"}` routes `console`, the body offers "Update the firmware" (opens fw-ui's flow);
  wording FU-D4.
* **R-L1 — lifecycle** (only if FU-H2 shows the catch losing under the login item): the plist's `ProcessType` becomes
  `Adaptive`, or the `fw` job raises its thread's QoS; lifecycle-host's file.
* **R-D1 — Deck**: no built-in action type ever starts a firmware update, and the plugin action registry refuses
  action types in the `fw` area.
* **R-P1 — plugins (the runtime wave)**: no plugin capability reaches the `fw` namespace or `m80-flash`.
* **R-FW1 — every firmware lane**: a stored blob carries a version and falls back to defaults on a version it does not
  know (research §5), so a downgrade resets settings instead of failing. Not checked by this contract.
* **R-G3 — gaps1 (gaps1-core-host), row 32** (*withdrawn 2026-11-15*: the app does not show `devices.safe_mode`
  while `fw.status.recovery` is set, FU-DC4): `devices.safe_mode` is not set while `fw.status.recovery` names that
  keyboard.
* **R-L2 — lifecycle (lifecycle-ui)**: the `link.incompatible` banner for older keyboard firmware draws its "Open
  Device" when `fw.status` answers and `bundled` is not null, and no action otherwise (the problem itself keeps its
  `open` `device` action); `design/components/desktop/banner.md`. Lifecycle's decisions are not edited here.
* **R-L3 — lifecycle (lifecycle-ui)**: while `FwStatus.job` exists without a result, the Service panel draws Restart
  and Stop disabled with the tooltip "Not while the firmware is being updated" instead of leaving them out
  (`design/screens/desktop/device.md`); the bridge rule of FU-C1 is unchanged.
* **R-FW2 — the firmware, later** (FU-D7): when the flash-mode screen next changes, the line "Keep the keyboard
  plugged in while the computer writes." (371.6 px in `type.text-s`, Latin-1; which line it joins or replaces is the
  design's open point, `design/components/keyboard/flash-mode-screen.md`). Nothing changes on the keyboard in v1.
* **R-A1 — gaps1 activity (optional)**: an activity kind `firmware` for finished jobs ("Updated to m80fw 0.3.0"),
  allocated by the maintainer if wanted; not in v1.
* **Design** — requests FU-D1 to FU-D7.

## Hardware checklist (the owner runs these; nothing automated does)

Each with the m80fw installed at the time (0.2.0 after `update.sh`), m80d running as the app runs it (the login
item), and the job's log (`fw.status`, `m80ctl fw status --watch`, m80d's log) kept. Order: FU-H1 before any real
write.

| # | question | how | proves it |
|---|---|---|---|
| FU-H1 | Does the command route work with espflash, writing nothing? | `m80ctl fw rehearse` | FLASH MODE on the screen; the log shows the console's path and serial, the reset, sync, the rc1 stub, watchdogs off, ESP32-P4 v1.3, the MAC = HELLO `device_id`, 8 MB, security 0, the boot region = the built-in hash, `factory` 0x10000/0x500000, the installed `m80fw 0.2.0` and its build, the previous image read with a valid SHA-256; then the hard reset and the **link back without a replug** (or the replug request): outcome `rehearsed` |
| FU-H2 | Does the service's catch win the race? | `m80ctl fw rehearse --route catch`; unplug and plug in when asked | `rehearsed`; the reset latency in the log (compare 216–218 ms); lost races counted. Under the login item, so FU-C9 is answered |
| FU-H3 | Are the watchdogs off? | `m80ctl fw rehearse --hold-s 30` (waits 30 s in the downloader after the checks, then reads the boot region again) | the second read succeeds and the chip did not restart (a watchdog would reset it at 9 or 20 s: the job would report a lost connection, nothing written) |
| FU-H4 | Does a real update work from the app? | the app, the bundled image (or a local file with its manifest) newer than the installed one | `updated`; write and read-back times; the link back; INFO `build` = the manifest's; `boot_count` 0 at 30 s |
| FU-H5 | Does Enter flash mode work (0.1.1–0.2.x: Settings → About → Enter flash mode; 0.3.0 and later: Settings → Keyboard → About → Enter flash mode), and does the app take that console? | tap it on the keyboard and confirm; then the app's update | the FLASH MODE screen; the app routes `console`; `updated` |
| FU-H6 | Can the app update from safe mode? | `m80ctl reboot --mode safe`, then the app's update | route `console` (the console of layer a carried no lines on 0.1.1 but served esptool, U7.3); `updated` |
| FU-H7 | Does cancel restore the keyboard? | `m80ctl fw rehearse --hold-s 60`, cancel from `m80ctl` (Ctrl-C) or the app while `checking` | `not_flashed`; the link back with the installed build |
| FU-H8 | Is a second Espressif device refused? (optional) | plug another `303a:1001` device beside the keyboard, start an update | `two_consoles`, nothing touched |
| FU-H9 | Recovery after an interrupted write (optional, deliberate; only after FU-H4 passed, with the stock backup and `tools/hw/catch.sh` as the fallback) | pull the cable during `writing`; plug it back | what a corrupt slot does (halt or loop; the console enumerated or not: research hardware question 6); `fw.recovery` set; "Write it again" (route `console` or `catch`) → `updated`, the problem cleared |
| FU-H10 | What does the screen show in the downloader? | look during FU-H1 / FU-H4 | dark, or the last picture (design `flash-mode-screen.md` "The flashing tool takes the chip") |
| FU-H11 | Is the console's USB serial number the MAC? | the log of FU-H1 | K5 enforced or skipped |
| FU-H12 | How fast is it? | FU-H4's times | the timeouts of "Timeouts" have their margin (write ≤ 180 s) |
| FU-H13 | Windows (when a Windows build exists) | FU-H1 to FU-H7 on Windows 10/11 | the driver binding, two COM numbers, the reset through `usbser.sys`, the catch's latency, the lock and sleep calls, the bundled path |

Not tested on hardware on purpose: a lid closed or the computer sleeping mid-write; an image that crashes after its
start (`unconfirmed`): the app refuses `test` builds, so this is the emulator's and the fakes'.

## Design requests

Requests FU-D1 to FU-D7. **All answered** by the
design on 2026-11-15 (fe1e80f, branch `design-system`; the looks await the owner's approval): "The design's answers
(2026-11-15)".
* **FU-D1** Device's Keyboard panel head and its More menu: `design/screens/desktop/device.md`.
* **FU-D2** the update flow (one dialog, kind Flow): `design/screens/desktop/firmware-update.md`,
  `design/components/desktop/dialog.md`, `progress-bar.md`.
* **FU-D3** the catch's two pictures: `design/assets/illustrations/usb-unplug.svg`, `usb-plug-in.svg`.
* **FU-D4** the recovery ways: `design/screens/desktop/states.md`, `design/components/desktop/banner.md`,
  `sidebar.md`.
* **FU-D5** the file source's note and the older-image review: `firmware-update.md` "Review notes", "Which review".
* **FU-D6** the problems' words: `banner.md` "Problem wording".
* **FU-D7** the keyboard's flash-mode line, for later: `design/components/keyboard/flash-mode-screen.md` "Open
  points".

## Notes on the research

`docs/research/fw-update.md` is followed except where listed. **Wrong** or outdated:
1. **"m80fw 0.1.1's flash mode is unproven on hardware"** (its header): proven the same day, U7.3 (`tools/hw/README.md`
   "The no-touch route is proven on the unit").
2. **"service crash: launchd or the Run key restarts it"** (§5 table): the Windows Run value starts m80d at login only;
   after a crash only the app restarts it, while the app runs (lifecycle "What moves between them").

**Incomplete** (not supported by what it cites):
3. **The watchdog after a catch.** It names m80fw's 20 s RTC watchdog only. After a catch (reset ≈216 ms after the
   console appears, before m80fw runs) the armed one can be the 2nd-stage bootloader's 9 s RESET_RTC watchdog
   (`re/FINDINGS.md` §10.2). Whether the bootloader has run by then is unknown; A5's 5 s budget covers both.
4. **The `hw` profile from the image alone.** §5's image checks do not say how the profile is known; the image does not
   carry it (preflight reads it from the build directory, `hw_preflight.py`; the firmware compiles the word into
   `svc_control.c`, where nothing marks it). This contract requires the manifest (A2).
5. **Identity "against … the user's backup"** (§5 step 5) and "this keyboard's recorded revision" (step 4): the app
   cannot assume the backup, which is where the revision is recorded today (`backup.sh`'s `.json`); the keyboard
   record and built-in constants replace both (A3). The JEDEC id check `flash-app.sh` makes cannot be ported
   (espflash does not expose it, as §3 says): a weaker guard, recorded in "The keyboard".
6. **`--ignore-rust-version`**: the research compiled 4.7.0 on 1.90 that way; that shows the code compiles, not that
   it is supported (FU-P1).

**Departures** (deliberate, not errors):
7. **The one-shot `m80d fw … --json`** while the service is stopped or `wrong_version` (§2): not in v1 (A14). It would
   be a second process that touches the port, and lifecycle already brings the service back.
8. **"a job with a progress topic like `files.push` / `transfers`"** (§2): the `fw` topic sends the whole status
   (like `problems`), not per-transfer records; progress at most every 100 ms.
9. **"one rewrite … then stop in the downloader and offer retry or the previous image"** (§5 table): kept (A6), but
   the offer is a new `recovery` job, not a prompt inside the same connection.

Found in `tools/hw` while reading: FU-C10 (15 s or 30 s for the console).

## Known gaps

* **The fixtures' two worlds**: the IPC fixtures use realistic images (≈1.1 MB, SHA-256 values that stand for the
  real files), `image_cases.json` synthetic images of a few hundred bytes with their real hashes; nothing ties the two
  but the rules (`fixtures/README.md`).
* **A same-user program can drive `fw.*`** over the socket ("Who may start an update").
* **Weaker identity than `flash-app.sh`** without the stock backup: no JEDEC id, no backup hash (A3).
* **Only units with the vendor's boot region** are accepted (K11, K12); others need `tools/hw`.
* **A keyboard never seen running m80fw on this computer** and not linked now is refused (`unknown_keyboard`).
* **Two keyboards** are refused, not chosen between.
* **The manifest is not a signature**: a person who edits both files can install anything, as with USB access today.
* **espflash's API** is taken from the research's reading and compile-only probe (`Connection::new` with our port,
  `write_reg`, `device_info`, `security_info`, `checksum_md5`, `read_flash`, `write_bin_to_flash`); whether
  `Connection` accepts a pseudo-terminal for the fake peer is unknown; the LP_WDT register sequence is esptool's, as
  the research cites it, not checked against the P4 technical reference here.
* **The catch under launchd's Background process type** may be slower (FU-C9).
* **Windows**: compiled and packaged in CI (`docs/BUILDS.md`), never run; every Windows row of "macOS and Windows"
  is from documentation.
* **R-FW1** (versioned settings, so a downgrade resets them) is a requirement, not a checked fact.
* **No progress on the keyboard**; the screen in the downloader is dark or frozen (FU-H10). The flash-mode screen
  does not yet say to keep the keyboard plugged in (FU-D7, request R-FW2).
* **The design's looks are not on `main`** (design fe1e80f awaits the owner's approval): fw-ui builds the settled
  strings and behaviour now and merges only after the design branch does.
* **The design conflicts FU-DC1 to FU-DC7** are answered (0a55812); the design branch is still not on `main`.
* **Linux** is compiled, never run with a keyboard.

## Owner questions

| # | question | recommendation |
|---|---|---|
| Q1 | Where do images come from in v1: bundled with the app, a local file, a release feed? | **Bundled + local file** (with its `preflight.sh` manifest, under "Advanced"); a release feed later, with its own contract |
| Q2 | Are downgrades allowed? | **Never offered from the bundled image.** Allowed from a local file with an extra confirmation that settings may return to defaults, and as "Put back the previous firmware" after an update that did not confirm |
| Q3 | Should "Install from a file…" be visible to everyone, behind "Advanced", or absent? | **Behind "Advanced"** in the firmware panel |
| Q4 | May the build machine's Rust be updated to ≥ 1.95 (`rustup update stable`) and the workspace's `rust-version` raised (FU-P1)? | **Yes**: the supported path for espflash 4.7.0, whose stub is the one that ran on the unit |
| Q5 | Should keyboards the app cannot fully identify (another bootloader, never linked to this computer) be refused and left to `tools/hw`? | **Yes, in v1** |
| Q6 | A/B OTA later, at the price of one partition-table rewrite? | **Not now**; revisit after FU-H4 and a few app updates have gone well |
| Q7 | A network feed later: who hosts it, who keeps the signing key? | decide with Q1; nothing in v1 depends on it |
| Q8 | Run the deliberate interrupted-write test FU-H9? | **Once**, after FU-H4, with the stock backup and `catch.sh` ready |
| Q9 | Is the rehearsal (writes nothing) enough as an `m80ctl` command, or should the app show it too? | **`m80ctl` only** in v1 |
