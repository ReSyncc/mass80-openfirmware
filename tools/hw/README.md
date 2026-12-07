# Hardware scripts: check, back up, flash, observe, restore

**The session, step by step, is [`docs/FIRST-FLASH.md`](../../docs/FIRST-FLASH.md).** Follow that page, not this
one; this page describes the tools.

> **WARNING: these scripts write to a real device.** They have been used on one keyboard, the author's: for the
> first flash (m80fw 0.1.0) and for the updates since, up to 0.4.0. They were written and unit-tested against
> fakes first: an in-memory `esptool`, a fake port world and a pseudo-terminal for the log recorder, canned `m80ctl`
> replies. The `esptool` output parsers were checked against text captured from that unit
> (`tests/tools_hw/test_real_esptool_output.py`); everything else fails closed (a script refuses if it cannot parse
> what it gets). The "Status" line under a script's heading says what has and has not been run on hardware; where it
> says "not confirmed on hardware", the tree records no run on the keyboard and nothing more is known. Flashing can leave the keyboard unable to start the app.
> The chip's ROM download mode cannot be erased by these scripts (they never touch the bootloader, partition table
> or eFuses in flash-app), but only trust that after you have a verified backup.

What the unit is (`re/FINDINGS.md` section 9): ESP32-P4 rev v1.3, 8 MB flash, secure boot and flash encryption
disabled, bootloader at 0x2000 and partition table at 0x8000 identical to the vendor files, app in `factory`
at 0x10000 (max 0x500000), vendor firmware 0.13.4.

| script | does | touches the keyboard? |
|---|---|---|
| `scripts/update.sh [VERSION]` (repository root) | **the owner's update**: installs a release from `releases/firmware/` (no build folder needed), checked by its manifest, then `update.sh`'s path; builds the service tools itself the first time (below, "scripts/update.sh") | **writes** the app slot (through `flash-app.sh`) |
| `scripts/release-firmware.sh [BUILD_DIR]` (repository root) | puts a finished, clean `hw` build into `releases/firmware/<version>/` with its manifest; never commits (below) | no (files only) |
| `preflight.sh [BUILD_DIR\|IMAGE] [--manifest]` | checks a built image and its build directory (below), prints its SHA-256 and the build id it will report; `--manifest`: on OK, writes the image's manifest | no (files only) |
| `ports.sh` | lists serial ports with USB ids, marks the chip's console (`303a:1001`, the esptool PORT) and the m80fw link port | no (enumeration only) |
| `info.sh PORT` | chip, flash, security, USB device, partition table, installed app descriptor (and its build id) | reads |
| `backup.sh PORT OUT.bin` | identify, security info, full flash read **twice**, compare SHA-256, write `OUT.bin` + `OUT.bin.json`; refuses to overwrite | reads |
| `flash-app.sh PORT APP.bin --backup OUT.bin --yes-flash [--expect-sha256 PREFIX]` | writes **only** the app at 0x10000, then reads it back | **writes** the app slot |
| `restore-stock.sh PORT OUT.bin --yes-flash` | compares every region (bootloader, partition table, each partition) with the backup, writes back only those that differ, verifies them by read-back | **writes** what differs from the backup |
| `bootlog.sh 'PORT_GLOB' OUT.log [--max S] [--expect R] [--image IMG] [--restart] [--wait S]` | records the start-up log from the USB-Serial-JTAG console, read-only, and judges it; `--restart`: the recording follows a software restart, so the console must come back; `--parse LOG` judges a saved log | opens the console read-only |
| `catch.sh` | waits for the chip's USB console to appear at power-on and resets the chip into the ROM downloader before m80fw takes the USB away; prints `PORT=…` for the esptool scripts | opens the console, resets into download mode; read-only identify at most |
| `m80d-session.sh` | runs m80d in the foreground with all its files in `/tmp/m80-first` | the link (as m80d always does) |
| `ctl.sh ARGS` | `m80ctl` against that session's socket (`status`, `reboot --mode safe`, `get dbg.safemode`, ...) | what the command does |
| `firstboot-check.sh [--replug] [--bootlog LOG] [--image IMG]` | two INFO / `dbg.safemode` reads 35 s apart, judged; `--replug` also records the keyboard's log through m80d across an unplug / plug-in and judges it | reads (status / GET; `--replug`: listens to the log) |
| `update.sh [IMAGE\|BUILD_DIR]` | the short update for later firmware: silent checks, one question, into download mode with the fewest hands, `flash-app.sh`'s safety path, the new version and build confirmed over the link (below, "Updating later") | **writes** the app slot (through `flash-app.sh`) |
| `prove.sh [--only PROOF]` | after `update.sh` put m80fw 0.2.0 on: the proofs worth doing once, each recorded, none a STOP unless the keyboard is unhealthy (below, "Proving 0.2.0") | the link (`reboot`, `get dbg.safemode`); `info.sh` through flash mode; nothing written |
| `first-flash.sh [--update] [--status\|--restore\|--from-start]` | the guided first flash: runs the scripts above in the checklist's order with its arguments, reads their verdicts, asks what only a person can see, keeps state, writes a report; `--update`: Part 2, flash a newer m80fw over m80fw and prove its fixes | what the step it runs does; nothing itself |

The esptool scripts print each `esptool` command before running it. Use the repo venv (`.venv`, esptool 5.x,
pyserial); the wrappers pick it automatically. Exit codes: 0 ok, 1 failed (bootlog / firstboot-check: a STOP
verdict; catch.sh: never caught / lost the race / sync failed), 2 refused by a guard (nothing written), 3 write
interrupted. The esptool scripts leave the chip in download mode (`--after no-reset`): replug the keyboard
afterwards. Download mode is reached with esptool's normal reset sequence over the screen module's USB-Serial-JTAG
port (`303a:1001`, "USB JTAG/serial debug unit"): with the stock firmware use its update mode (Settings -> Enter
Flash Mode) so that this device stays on the bus; with m80fw 0.1.0, `ctl.sh reboot --mode bootloader` and safe mode
were meant to reach it but did not on the first unit, so use `catch.sh` (below) to catch the console at power-on;
with m80fw 0.1.1 or later, `ctl.sh reboot --mode bootloader` (flash mode) or safe mode, and `catch.sh` whenever they
give no console (`docs/FIRST-FLASH.md` sections 6 and 7, Part 2).

**Every tool that runs esptool refuses a port that is not the chip's USB-Serial-JTAG console (`303a:1001`) before it
starts esptool** (`info.sh`, `backup.sh`, `flash-app.sh`, `restore-stock.sh`, and `catch.sh`'s hand-over). The port
is identified by VID:PID at that moment, never by name: on this keyboard the console's name is reused a second later
by m80fw's link port (`303a:4001`). Passing the link port prints `REFUSED: … this is the keyboard's link port …
get the console first: tools/hw/catch.sh`; nothing is sent. The guard lives in one place (`EspToolBase.require_console`
in `hw_esptool_wrapper.py`); there is no legitimate other VID:PID (the screen module's only way into its ROM
downloader is this console).

Verdict tables (preflight, bootlog, firstboot-check) print one line per fact -- `OK`, `NOTE` (harmless, report
it), `WARN` (report it, safe to continue), `STOP`, `??` (not seen) -- with its meaning and the next action, and end
with `RESULT: SAFE TO CONTINUE` or `RESULT: STOP`.

## preflight.sh

Reads files only. Refuses (`PREFLIGHT: DO NOT FLASH THIS IMAGE`, exit 2) unless: the image is a valid ESP app
image (magic, segment checksum, appended SHA-256, no trailing bytes) for chip id 0x12 that fits the build's
`factory` slot; header flash size 8 MB, frequency 40 MHz, mode DIO; chip revision range includes v1.3; project
`m80fw`; the ELF SHA-256 embedded in the image equals the build directory's `m80fw.elf` (so the directory's
configuration is the image's); `project_description.json` lists the `hw` profile; the `sdkconfig` sets target
esp32p4, 8 MB, `40m`, `dio`, USB CDC link, PHY 0, USB-Serial-JTAG kept and used as secondary console, task watchdog
panic, interrupt watchdog, and does **not** set `CONFIG_M80_SAFEMODE_DEBUG`,
`CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE` or any Montserrat font; no Montserrat symbol in the ELF; `sdkconfig`
and every source file under `firmware/` and `ref/components` older than the image; no modified tracked files
there. The crash-injection `test` build is refused with a banner from five independent signs (the hook's log text
in the image, its symbols in the ELF, the sdkconfig option, `sdkconfig.test` in the profile, the `build-test`
directory). The build records neither its git commit nor a dirty tree: preflight says so and reports the
checkout's current HEAD separately ("checkout now"). Pass the printed SHA-256 prefix to `flash-app.sh
--expect-sha256` so only that image can be written.

It also prints the **build id** the image will report when it runs (`build id: 5e2ef88e1234abcd-hw`): the first 16
hex digits of the ELF SHA-256 that esptool wrote into the image's app descriptor (offset 144 of `esp_app_desc_t`),
then the profile. m80fw prints the same in its first start-up line (`m80fw: version 0.4.0, build ...`) and reports it
as `build` in the link's HELLO and INFO (`docs/protocol/chan-0-control.md`). `fw_ver` is the release version
(`PROJECT_VER` in `firmware/CMakeLists.txt`, tagged `fw-<version>`: 0.1.0 was the first flash's image, 0.1.1 is on
the keyboard since the first update, 0.3.0 is the newest release in `releases/firmware/`, this checkout builds 0.4.0,
the development line); two builds of the same version report the same `fw_ver` and differ only by their SHA-256 and
build id. `flash-app.sh` prints the image's build id with its SHA-256, `info.sh` the installed app's.

**`--manifest`** (`preflight.sh [BUILD_DIR|IMAGE] --manifest`, or `--manifest-out PATH`): on `PREFLIGHT: OK TO FLASH`
only, it also writes the image's manifest, `<image>.json` beside the image (`firmware/build-hw/m80fw.bin.json`), as
`docs/contracts/fw-update/ipc.md` section 4 specifies: `v`, `project`, `version`, `build` (the build id above, with the
profile preflight established from the build directory), `sha256`, `size`, `chip_id`, `rev_min` / `rev_max`, `flash`
(size, mode, frequency of the header), `proto` (the protocol major of m80fw's HELLO, read from
`firmware/components/services/hello_codec.c`), `idf`, `built`, `made_by` -- the shape of the contract's
`fixtures/manifest_030.json`. Written atomically (temporary file, fsync, rename). On a STOP nothing is written (`No
manifest written.`), nor when the HELLO's protocol literal cannot be found (`MANIFEST NOT WRITTEN`, exit 1). The manifest is the image's papers: whoever reads it later (the desktop app's
service, `scripts/update.sh` from the release store) inherits every check preflight made with the build directory
without having it. It is not a signature.

## bootlog.sh

Finds ports by the name pattern (quote it: `'/dev/cu.usbmodem*'`) and pyserial's enumeration (which never opens
a port), and opens only a `303a:1001` device. If one is on the bus already (download mode, safe mode) it waits for
it to go away first, so it can be started before a replug and left running across it. It opens the console
`O_RDONLY`, switches it to raw input at once (no echo, no XON/XOFF -- both would transmit -- HUPCL off so closing
does not drop the control lines) and makes no modem-control calls (DTR/RTS drive this chip's reset and boot-mode
logic). What the operating system does to those lines on open is outside its control: on some computers opening
the console restarts the chip once; the table reports that (`restarts while recording`, reset reason `usb`).
Records with timestamps, appended to OUT.log, until the console has been gone for 3 s (a normal boot moves USB to
the link port within seconds) or `--max` seconds (default 60; safe mode keeps the console), then notes whether
m80fw's link port (`303a:4001`) appeared. Lines printed before the console was opened are lost, so "not seen" is
not a failure. With `--image`, the build in m80fw's first line is compared with the image's (`build id`: a different
build or the `test` profile is a STOP).

It reads m80fw 0.1.0's, 0.1.1's and 0.2.0's output (0.2.0 prints 0.1.1's formats, and the USB line's off time cut
with "..." past four characters). From 0.1.1: the boot line's touch timing (`touch first report N ms` after the
controller's reset, within the contract's 600 ms bound; the check about 1.3 s with no finger, at most
1.65 s; a held finger's hold time), `USB at start-up` (what the connector looked like and what the start did:
`untouched` at power-on, `released, USB-Serial-JTAG attached N ms later` = USB layer a, `; after a full reset (layer
b)`), the row `USB layer that acted`, a host's reset of the console, layer b being decided, the safe-mode screen's
grey USB line, flash mode (and whether its screen has the `Leave flash mode` button), the Flash mode button, and the
start-up time (the `screen: home` line, ms since the reset). `--restart` says the recording follows a software
restart: m80fw 0.1.1 puts the console back on the bus first, so the table gets `console after the restart` --
`WARN … did not appear` if it did not, `NOTE … appeared, 0 lines` if it came back but its start-up lines were
printed before the port could be opened (the link forwards a copy; seen on the unit, 2026-11-14); the recorder
then waits 30 s for the console instead of 300. A `wdt` reset on a start whose USB line says `after a full reset
(layer b)` is m80fw's own designed fallback: a NOTE, not the STOP a watchdog reset otherwise is. Where a verdict
used to send the owner back to stock first, it now says: keep it plugged in, send the output; catch.sh can
reflash it whatever the firmware does.

**The firmware's words** -- every log format, screen text, id, `dbg.safemode` key and timing constant the tools read
-- are in one table, `hw_fwlog.py`, with the C file that prints each. The parsers' regular expressions are built from
those formats, and `tests/tools_hw/test_fwlog.py` checks every entry against `firmware/` (the C compiler's
concatenation of literals, `PRIu32` & co. as their conversion; the version against `firmware/CMakeLists.txt`): a
changed sentence in the firmware fails a test instead of turning a verdict into `??`. 0.1.0's few different forms
are kept and checked against the lines the unit really printed on the first flash.

## catch.sh

Status: run once on the keyboard by its owner (the first session, m80fw 0.1.0 installed, behind a dock): it caught
the console and sent the reset 218 ms after it appeared; the chip stayed in the downloader. It was also tested
against fakes.

`catch.sh` (`hw_catch.py`, standard library; esptool only through the wrapper) is the way into download mode when the
firmware already on the keyboard gives no other -- with m80fw 0.1.0: a software restart into safe mode brought up no
USB at all, the finger-hold safe mode did not trigger, and `ctl.sh reboot --mode bootloader` restarted into m80fw
normally -- and the route that needs nothing from the installed firmware whatever it is. What is
always there is the ROM's own USB-Serial-JTAG console (`303a:1001`): at every power-on it is on the bus, from the ROM,
until m80fw switches the connector to its link port (`303a:4001`) -- about 1.1 s after it was opened in the first
hardware session. `catch.sh` opens it in that window and sends esptool's USB-Serial-JTAG reset-into-download sequence,
which restarts the chip into the ROM downloader before the switch, and leaves it there (`--after no-reset`).

It refuses to start if a `303a:1001` console is already on the bus (nothing to catch -- it names `info.sh $PORT`) or
if `m80d` is running (it would hold the link port; same `pgrep -lx m80d` as step 1.2). Otherwise it asks you to unplug
the keyboard, waits until it is gone, asks you to plug it in, and polls the USB enumeration fast (≤ 20 ms). Everything
slow (importing esptool, building the port object) happens **before** the wait; inside the window it only enumerates
and, the moment the console appears, opens it and resets. It identifies the console by VID:PID at the moment of
opening (never by name: the name is reused by the link port a second later) and refuses to reopen the port object, so
a retry can never reach the link port. On success it prints the chip identity and, as the last line, `PORT=…` in
`ports.sh`'s form, then the next commands. It never writes flash, never erases, never changes eFuses (read-only
identify at most), and Ctrl-C at any point leaves the keyboard untouched. One unplug/plug-in per run: if m80fw wins
the race, nothing is changed and you run it again.

Failure branches: the console never appears within the timeout (default 60 s after "plug it in") -> nothing was done;
the console appears but is gone before the reset takes -> m80fw won the race, nothing changed, try again; the reset is
sent but the chip does not answer sync -> the chip may be in the downloader or may have started normally, and
unplug/plug-in returns it to m80fw either way. A given try can lose the race (the console appeared as
`/dev/cu.usbmodem21401`, i.e. behind a hub/dock, which adds enumeration delay); the guide's update flow retries it on
the owner's say-so, at most 5 times.

## firstboot-check.sh and the m80d session

`m80d-session.sh` runs `m80d --config /tmp/m80-first/config.toml run --socket /tmp/m80-first/m80d.sock
--lock-file /tmp/m80-first/m80d.lock` with `HOME=/tmp/m80-first/home` (so the theme store and data directory are
there too); the config has `endpoint = "auto"` (only a port reporting `303a:4001` and the product `MASS80 Screen
(m80fw)` is opened), `idle_source = "none"` and a session plugin store. It refuses to start if another `m80d` runs.
Binaries come from `$M80D` / `$M80CTL`, `host/target/release`, `host/target/debug`, then `$PATH`
(`(cd host && cargo build --release -p m80d -p m80ctl)`).

`firstboot-check.sh` waits for the link, then runs `m80ctl --json status` and `m80ctl --json get dbg.safemode`
twice, 35 s apart, and judges link, firmware, build id, restart between the reads, reset reason, boot count (1 -> 0
at 30 s), safe-mode decision, touch and the M-Panel. **m80ctl cannot show INFO's `panel` or `build` fields** (m80d's
INFO decoder drops unknown keys); if a later m80ctl passes them through in `link.device.status` (or HELLO's `build`
in `link.device`), they are used as is. INFO in `status` is the latest keepalive reply (up to ~10 s old).

**The keyboard's log over the link.** On the hardware the USB-Serial-JTAG console shows only the first seconds of a
start; then USB moves to the link port. m80fw therefore also sends its log lines through the link (channel 255,
`docs/protocol/chan-255-log.md`): every line from just after the safe-mode decision on is kept on the keyboard (8 KB)
until a host has said HELLO, then sent oldest first, then new lines as they come. m80d writes them into its own
output (window 1, target `device`) and publishes them to `m80ctl watch --log`. `firstboot-check.sh --replug` starts
`m80ctl watch --log` first, then asks you to unplug the keyboard (it waits until m80d reports the link down) and
plug it in again, so the new start's lines come through while it records: the safe-mode decision, the M-Panel
start-up line, `pogo contacts`, m80fw's build line, and -- 30 s later, never visible on a console -- `boot confirmed`,
`M-Panel trigger armed` and `M-Panel at confirmation` (the late sample). They are judged like a bootlog log: the
build id against `--image` (default `firmware/build-hw/m80fw.bin`), the M-Panel facts from the 30 s line. The table
then has `device log over the link` (lines received; `NOTE` if the start-up lines are missing because the recording
began after m80d had received them) and, if the keyboard's 8 KB buffer overflowed, `log lines lost on the keyboard`.
Without `--replug` (or `--bootlog`) the build id shows `??` and the M-Panel facts need `--bootlog`, as before. Only
`status`, `get dbg.safemode` and `watch --log` (a subscription) are sent; the recorder is stopped when the check
ends. With m80fw 0.1.1 `dbg.safemode` also gives `touch_ready_ms`, `touch_finger_ms`, `touch_window_ms`,
`touch_id` (the rows `touch at start-up` and `touch first report`) and `usb` (the rows `USB at start-up`, `USB layer
that acted`, `USB host`); `fw_ver` must be the image's version (`--image`), else STOP.

## first-flash.sh (the guided session)

Status: run on one keyboard only, the owner's. The first flash ran once (to step 6B, which STOPped: m80fw 0.1.0's safe
mode had no USB console), and the guided update (`--update`, m80fw 0.1.1, 2026-11-14) ran once. Not confirmed on
hardware: `--restore` (back to stock).

`first-flash.sh` (`hw_guide.py`, standard library only) walks through `docs/FIRST-FLASH.md` sections 1-6 one numbered
step at a time, the same numbers as the page, and section 7 with `--restore` (offered whenever the answer is "Back to
stock"). It only orchestrates: every command is one of the scripts above (plus `pgrep -lx m80d` and
`.venv/bin/python -m esptool version`, steps 1.2 and 1.3) with exactly the checklist's arguments, run as a child in its
own process group; it builds nothing (1.4 / 1.5 check the binaries and the image and print the build command), opens
no port and has no write path. In front of the writes it adds a gate of its own: it shows what will be written, from
which file, to which port, with the image's SHA-256 short form, build id and the backup, and runs `flash-app.sh` only
if the owner types the 8-character SHA-256 prefix (`restore-stock.sh`: `RESTORE`; 5.6's `ctl.sh set
dbg.safemode_panel`: `FORGET`). Ctrl-C is ignored while a write runs.

It reads the tools' output (shown live, also captured) and decides PASS / GO ON / STOP / BACK TO STOCK from the
markers the checklist names: the verdict tables' `RESULT:` line and exit code, `PREFLIGHT: OK TO FLASH`, `REFUSED`,
`FAILED`, `WRITING`, `WRITE INTERRUPTED`, `VERIFY FAILED`, `backup written`, `already exists; will not overwrite`, the
`PORT=` line, m80d's `linked ... fw=m80fw` (the strings are in `MARKERS`; `tests/tools_hw/test_guide_docs.py` checks
each against the script that prints it). What only a person can see is a fixed-choice question; each answer maps to the
checklist's outcome. m80d (`m80d-session.sh`, output to `~/m80-first/m80d-session.log`) and the start-up recorder run
as background children; the guide waits for the recorder's own "waiting" line before it sends a reboot, and stops both
on exit, STOP and Ctrl-C. State is `~/m80-first/guide-state.json`: a new run goes on at the first unfinished step and
repeats what a break invalidates (before 3.2 it asks whether the keyboard was unplugged since the backup; an image
whose SHA-256 changed since 1.6 sends it back to 1.6; section 4 restarts at 4.1, test 6B at B1, sections 5-6 start
m80d again). A STOP is final for that run; the next run repeats the step only after `CONTINUE`. `--status` prints the
state; `--from-start` moves the state file aside (nothing is deleted). Everything shown and typed goes to
`~/m80-first/guide-transcript-<time>.log`; `~/m80-first/guide-report.txt` (written at the end, on STOP and on Ctrl-C)
has each step's result, the values to report, section 8's table filled in and the paths of every log.

**`--update`** (Part 2 of `docs/FIRST-FLASH.md`, steps U1.1-U7.7): an m80fw is installed; flash a newer one over it
and prove its fixes. Its folder is `~/m80-update-<version>/` (the version in the image's app descriptor; state,
transcripts, logs, m80d's log, the report); `~/m80-first/` and the backup are only read. It runs 1.2-1.6, 3.2-3.3,
4.1-4.5 and 5.1-5.6 as they are under U numbers, and its own steps: U1.7 and U4.1 (the stock backup is there, its
SHA-256 is its `.json`'s, its MAC, flash id and revision are the keyboard's -- it never runs `backup.sh`; without the
backup it STOPs and says that only the first flash's 2.4 makes one); U2.1 (m80d and `ctl.sh status`: which m80fw
runs); U2.2 (into download mode: with 0.1.1 or later `ctl.sh reboot --mode bootloader`, then `ports.sh` up to three
times; with 0.1.0, no link, or when that gave no console, `catch.sh` -- its own unplug / plug-in prompts shown live,
retried on the owner's say-so, at most 5 tries, then STOP; m80d is stopped first); U3.1 (`info.sh`: a stock app is the
wrong flow, STOP naming `first-flash.sh`; a failure after flash mode records the route as failed and runs U2.2 again
with `catch.sh`); U5.2 (the same gate and verdicts as 3.2; BACK TO STOCK offers `--update --restore`); and U7.1-U7.7,
the proofs: a plain restart (`bootlog.sh … --restart`), safe mode on request (the grey USB line offered as the
firmware's own fixed texts, `ports.sh`, Start normally), flash mode by command and the safe-mode screen's Flash mode
button (`ports.sh`, `info.sh`, what the screen does when the tool takes the chip; with 0.2.0 the button changes the
screen only), a finger put on just after plug-in, a normal power-on, and (0.2.0) a finger held still on the home
screen. Each proof starts from a normal start with m80d linked (one replug if not, STOP if still not), stops m80d
before any esptool tool, and ends with a replug and the link back; a route that fails is recorded with what was seen
and the flow goes on (crash, a different build, a dark screen after a restart: STOP). It reads m80d's own log for
the times (`link lost` and `linked` again after each reboot command, from m80d's UTC timestamps) and, when the
console missed a restart's boot lines, the USB layer from the lines the keyboard forwards over the link. The report
ends with "Routes on this keyboard" (PROVEN / FAILED / not tried, every attempt) and "Numbers for the firmware lane"
(touch first report, hold time, m80d's `link lost` delay, the console's delay, the USB layer, start-up time, catch.sh's
reset latency).

Test hooks: `M80_GUIDE_TOOLS` / `--tools-dir`, `M80_GUIDE_HOME`, `M80_GUIDE_IMAGE`, `M80_GUIDE_TIME_SCALE`,
`M80_GUIDE_VENV_PY`. `tests/tools_hw/test_guide_*.py` drive it against stub tools whose output is produced by the
real scripts' code (`tests/tools_hw/guide_world.py`) and, for the keyboard's log lines, by the firmware's own formats
(`tests/tools_hw/fw011.py` over `hw_fwlog.py`); `test_guide_update.py` covers the update flow and Part 2's parity.

## Updating later: update.sh

Status: run on one keyboard only, the owner's: its path was used through `scripts/update.sh` for m80fw 0.2.0 and
0.3.0 (see below). Not confirmed on hardware: the build-folder form (`update.sh IMAGE|BUILD_DIR`) run by itself.

Once m80fw is on the keyboard, the guided flow's proofs are not needed for every new build. `tools/hw/update.sh
[IMAGE|BUILD_DIR]` (`hw_update.py`; default `firmware/build-hw/m80fw.bin`) does only what the update needs and asks
only what a person must do:

1. Checks, one line each only if one fails: `preflight.sh` on the image, the stock backup (`hw_common.load_backup`:
   present, its SHA-256 the `.json`'s; never taken here -- without it, refused, pointing to the first flash), m80d /
   m80ctl / esptool present, at most one USB console (`303a:1001`; two: STOP, unplug the other Espressif device), no
   port of the stock firmware (refused: a first flash), no other m80d.
2. What runs: its own m80d session (`m80d-session.sh` with `M80_SESSION_DIR=/tmp/m80-update`) and `ctl.sh --json
   status`, the build from the keyboard's forwarded log.
3. One question, `Flash? [y/N]`, after showing the installed and the new version, build id and SHA-256 short form.
   No SHA prefix is typed: `flash-app.sh` is still given the image's full SHA-256 (`--expect-sha256`).
4. Into download mode: with m80fw 0.1.1 or later answering on the link, `ctl.sh reboot --mode bootloader` and a wait
   (30 s, `CONSOLE_WAIT_S`) for the one USB console -- no human step. Otherwise (0.1.0, no link), or if no console comes: the catch at
   power-on (`hw_catch`, its unplug / plug-in lines shown), retried on Enter, at most 10 tries (`MAX_CATCH_TRIES`);
   `n`, Ctrl-C or a closed input at that question is "no".
5. `info.sh` (a stock app: refused; no app at all in the slot -- blank, or a write that did not finish -- goes on with
   a line saying so, because writing it again is the way out and `flash-app.sh` still checks the identity and the boot
   region), `flash-app.sh` (identity against the backup, the app slot only, read-back
   verify), esptool's hard reset (`EspTool.hard_reset`: `--before no-reset --after hard-reset read-mac`, through the
   same port guard), the link again (step 6), version and build id equal to the image's: `UPDATED: m80fw X (build
   …)`, or one `STOP:` with the next step -- for anything unexpected the guided flow, `first-flash.sh --update`. A
   write that started and did not verify: run it again (the catch still works, the bootloader is untouched).
6. **The link again** (`Updater.restart` / `wait_back`). The script watches the USB bus itself (enumeration only, no
   port opened) and logs every change with the time since the reset:
   * m80fw back by itself: the session m80d links (within `LINK_WAIT_S`, 30 s). If m80fw's port has been on the bus
     `LINK_GRACE_S` (3 s) without a link, the session m80d is started again: its own reconnect wait doubles from
     0.25 s to 30 s, so it can lie idle for up to 30 s beside a keyboard that is there.
   * Still in flash mode: one USB console (`303a:1001`) has stayed 6 s (`CONSOLE_SETTLE_S`) and m80fw's port has not
     come -- the ROM downloader, or m80fw's safe mode or flash-mode screen (both show only the console). It says so at
     once (`Still in flash mode after the reset … m80fw X is written and verified by read-back. Unplug the keyboard,
     wait 5 seconds, plug it in.`) and waits up to `REPLUG_WAIT_S` (5 minutes) for the replug and the link; when
     m80fw's port arrives it says so, and the session m80d is started again if it has not linked within 3 s. A
     console that comes back after the replug and stays is said too (flash mode or safe mode again: look at the
     screen, replug once more).
   * Neither within 30 s: `No link yet. m80fw X is written and verified by read-back. Unplug the keyboard, …`, and the
     same wait.
   * Not back within the 5 minutes: `NOT CONFIRMED YET: m80fw X is written and verified by read-back, but it did not
     link within 5 min of the replug request`, exit 1; next: replug, then `first-flash.sh --update` checks the first
     start (U6).

Logs: `~/m80-updates/<time>/update.log` (every tool's output) and `m80d-session.log`. Exit codes: 0 updated, 1 STOP
(or NOT CONFIRMED YET), 2 refused before anything changed, 4 not flashed (the owner said no, or gave up the catch).

**The no-touch route is proven on the unit:** the guided update's U7.3, 2026-11-14 (`ctl.sh reboot --mode
bootloader` -> FLASH MODE -> `info.sh` read the chip). If no console comes, the script still falls back to the
catch by itself. It takes a console only once it has stayed on the bus 6 s: on the unit, after the safe-mode
screen's Flash mode button, m80fw's full-reset fallback (layer b) took the console off the bus and back about 3-4 s
later; a console after such a start is just as usable. Still unproven: the whole script end to end.

**The hard reset after the write did not bring the link back on the unit** (`scripts/update.sh`, 2026-11-16 for
0.2.0 and 2026-11-19 for 0.3.0, logs in `~/m80-updates/`): both writes verified by read-back, the reset ran (`Hard
resetting via RTS pin...`, exit 0), and the session m80d opened no port in the next 90 s; the old script then
stopped (`STOP: the new m80fw did not link within 90 s`) although the image was good -- the next runs found 0.2.0
and 0.3.0 running. In both, flash mode had been entered through the console's own reset (the catch at power-on; a
keyboard already showing only the console), and esptool's ESP32-P4 hard reset over the USB-Serial/JTAG is a plain
RTS pulse. Which USB device was on the bus after it was not logged then; the script now logs it. Why the old wait
was too short as well: m80d's reconnect wait (0.25 s doubling to 30 s) put its last try at about 62 s, 32 s after
the replug request, so a later replug could not link before the 90 s were up; and its 16 s to link on 2026-11-18 was
that wait (the 7th try at 15.75 s), not discovery: the keyboard reported 7.5 s of uptime at the link, its port had
been there about 6 s.

**The owner's own m80d** (the desktop app's service, or the login agent `dev.m80.m80d`): `update.sh` refuses while
any m80d runs and names it (`kill <pid>`; a clean stop is not restarted until the next login). Sending the reboot
through that m80d's own socket (`devices.reboot`) would work by its API, and its `auto` endpoint never opens the
console (`UsbFilter.matches` rejects `303a:1001` and needs m80fw's product string), but the catch refuses beside any
m80d, and how that m80d behaves while the port name is reused has not been seen on hardware.

**The desktop app updates too** (`docs/contracts/fw-update/`, once built): its service is an m80d that holds the
keyboard's link and, during its own update, the console. Stop it before any `tools/hw` script and before
`scripts/update.sh`: `m80d stop` (quit MASS80 Manager first, or it starts the service again). Every script here that
needs the keyboard refuses while any m80d runs, so forgetting costs a STOP, not a fight over the port.

**From 0.1.1 to 0.2.0** (the owner's next update): 0.1.1 is linked and its flash mode by command is proven, so step 4
needs no hands; after the write the hard reset starts 0.2.0, whose start differs from 0.1.x -- the start-up screen
first, the link up when its stages end (2-4 s), more channels in its HELLO caps (the link does not depend on them) --
and the script waits for the link (30 s; still in flash mode or no link: the replug, up to 5 minutes) and checks
version 0.2.0 and the build. Build m80d / m80ctl
from this branch first (`(cd host && cargo build --release -p m80d -p m80ctl)`). With `scripts/update.sh` (below)
nothing needs preparing: 0.2.0 is in the release store and the script builds the service tools itself.

## scripts/update.sh: updating from the release store (the owner's command)

Status: run on one keyboard only, the owner's: m80fw 0.2.0, 0.3.0 and 0.4.0 were installed with it (0.4.0 runs on that
keyboard).

`update.sh` above needs a prepared build folder (preflight proves an image by its build directory). The owner's
command needs none: **`scripts/update.sh [VERSION]`** (`tools/hw/hw_store_update.py`), at the repository root, from
the main checkout on `main` or any worktree. It installs a release from the repository's store,
`releases/firmware/<version>/m80fw.bin` + `m80fw.bin.json` (`releases/README.md`):

1. **Which version.** With no argument it lists the store, newest first in semantic order (0.10.0 after 0.9.0), and
   proposes the newest: Enter takes it, or type another from the list (`0.1.1`, `v0.1.1`, `fw-0.1.1`; a version not in
   the list is asked again, three times at most). `scripts/update.sh 0.1.1` takes that one; a version not in the store
   is refused. `--list` prints the store and exits. An empty store: refused (`git pull`). A version is three numbers
   in ASCII digits without leading zeros (`0.10.2`; not `0.01.0`); other folder names are not releases. Once chosen,
   every `Next:` names it (`run scripts/update.sh 0.1.1 again now`), so a re-run after an interrupted write installs
   the same version, not the newest.
2. **The image, accepted by its manifest** (`hw_store.accept`), before anything else and silently unless it fails:
   the contract's rules I1-I8 as `fixtures/image_cases.json` states them (a test runs every case): the file is at
   most 0x500000 bytes; preflight's own image checks (`hw_preflight.image_verdicts`, the same code: a valid ESP app
   image for chip id 0x12, header 8 MB / 40 MHz / DIO, project m80fw); a version of three numbers and a build id; not
   the test build (the hook's text); the manifest is there with every key, and its project, version, build, SHA-256
   (exactly), size, chip id, revision range and flash header equal the image's (one refusal naming every key that
   differs); its profile is `hw`; its `proto` equals the host's (`host/crates/m80-proto/src/lib.rs` `VERSION`). Then
   the store's own: the header's revision range includes v1.3 (as preflight checks it), the folder's name is the
   version. Only regular files are read (a symlink is followed; a FIFO or device is never opened), the image at most
   0x500000 + 1 bytes, the manifest at most 64 KB. Anything else: `STOP: m80fw X cannot be installed: …`, exit 2, the
   keyboard untouched (the verdicts go to the log).
3. **The checks of `update.sh`**, quick refusals first: the stock backup, the Python modules (esptool, pyserial: before
   anything enumerates USB), at most one USB console, no stock firmware's port (refused, pointing to
   `docs/FIRST-FLASH.md`), no other m80d. Then **the service tools**: if
   `host/target/release/m80d` or `m80ctl` is missing, or older than the newest file of `host/Cargo.toml`,
   `host/Cargo.lock`, `host/crates/**` (tests excluded) or `design/tokens/**`, it says `Building the service tools
   (first time: a few minutes)...` and runs `cargo build --release -p m80d -p m80ctl --target-dir host/target` in
   `host/`, without the environment's `CARGO_TARGET_DIR` / `CARGO_BUILD_TARGET(_DIR)` (output in the log's
   `cargo-build.log`; on failure its last lines and a STOP; no cargo: install Rust). After a build the keyboard and
   m80d checks run again (the app may have started its m80d meanwhile). The session then uses exactly those binaries
   (`M80D` / `M80CTL`; given ones are used as they are).
4. **The question.** `On the keyboard now: m80fw X (build …)` (over the link) and `To install: m80fw Y (build …,
   sha256 …)`, then what will happen (flash mode by itself, or the unplug / plug-in). An older version says so
   plainly and asks one more `y` first (`Go back to the older m80fw Y?`: settings may return to their defaults). The
   same version with another build is noted. An installed version that is not a plain release number (`0.3.0-dev`)
   cannot be compared: it says so and asks the extra question too (`Install m80fw Y even if it is older?`). The exact
   build already installed: `Write it again anyway? [y/N]`; no ends with `UP TO DATE: …`, exit 0. Then `Install m80fw
   Y now? [y/N]`. The ending after a write that did not bring the link back names the way back (`to go back, run
   scripts/update.sh X`) only when X is another version in the store.
5. **From here it is `update.sh`'s code**, not a copy: `StoreUpdater` subclasses `hw_update.Updater` and inherits
   `into_download_mode`, `catch`, `check_installed_app`, `write`, `restart` and `confirm` unchanged (a test checks
   they are the same functions). The writer gets the store image's path and its full SHA-256 (`--expect-sha256`),
   so `flash-app.sh` re-reads the file and refuses any other bytes; identity against the backup, app slot only and
   read-back are `flash-app.sh`'s. Only the words differ (short lines; `Next:` points to `scripts/update.sh` and,
   for anything unexpected, to sending the log folder instead of the guided flow, which needs a build folder).

After the write, as `update.sh` step 6, in the owner's words: a keyboard still in flash mode gets `m80fw Y is written
and checked, but the keyboard stayed in flash mode and cannot leave it by itself. Unplug it, wait 5 seconds, plug it
back in.` (6 s after the reset), no link at all within 30 s `The keyboard did not come back by itself. m80fw Y is
written and checked. Unplug it, …`; then `Waiting for it to come back (up to 5 minutes)...` and `The keyboard is
back. Connecting...` when m80fw's port arrives. Not back within 5 minutes: `NOT CONFIRMED YET: m80fw Y is written
and checked, but the keyboard did not come back within 5 minutes`, next: replug, then run `scripts/update.sh Y`
again to confirm it -- it should say `UP TO DATE` (Enter at `Write it again anyway?`); a dark screen: send the log.

Ends with `UPDATED: m80fw X (build …)`, `NOT CONFIRMED YET: …` or one `STOP:`, and its next step. Logs:
`~/m80-updates/<time>/update.log`, `m80d-session.log`, `cargo-build.log`. Exit codes as `update.sh`: 0 updated (or
already installed), 1 STOP or NOT CONFIRMED YET, 2 refused before anything changed, 4 not flashed. Ctrl-C is a STOP
(printed before the `Log:` line), not a traceback. The line before the write is `Checking the keyboard, then writing
m80fw Y…`: `flash-app.sh` checks the identity and the boot region before it writes.

**Filling the store: `scripts/release-firmware.sh`** (`tools/hw/hw_release.py`). Run from a checkout with a finished
`firmware/build-hw/` (or name a build directory in another checkout of this repository; the release goes into this
checkout's `releases/`). Refused unless the build's checkout is clean (no modified tracked file outside `releases/`,
nothing untracked under `firmware/` or `ref/components`), preflight passes in full against that checkout, the image's
version equals that checkout's `PROJECT_VER`, the commit is known here and a tag `fw-<version>`, if any, points at it.
It writes the manifest (`hw_preflight.manifest_for`, plus `"source": {"commit", "proof": "checkout"}`) and copies the
image to temporary files, checks the copy's SHA-256 against the bytes preflight checked, then renames both into
place (on any failure nothing is left behind, and a release being replaced stays as it was), re-checks the result
with `hw_store.accept`, and prints the `git add` / `git commit` lines (and
`git tag fw-<version> <commit>` for after the flash); it never commits. An existing version needs `--replace`, which
is only for a build that was never flashed. Reads the build directory only (`git --no-optional-locks`).
`--import-build-dir DIR --tag fw-X.Y.Z [--expect-sha256 PREFIX]` imports a build whose checkout has moved on: the same
`hw_preflight.check` without its two checkout rows (the image, ELF SHA-256 in the image = the ELF beside it, the
`sdkconfig` facts, the hw profile, not test), `PROJECT_VER` and the HELLO protocol read at the tag, and `"source":
{"commit": <the tag's>, "tag", "proof": "tag", "proto_from"}` -- the commit is the tag's, not proven by a checkout,
and so is the protocol: a build directory does not record it (`proto_from` says so). 0.1.1 was imported
that way (`releases/README.md`).

## Proving 0.2.0: prove.sh

Status: not confirmed on hardware (tested against fakes). Optional, once after the update to 0.2.0.

`tools/hw/prove.sh [--only PROOF]...` (`hw_prove.py`; reuses `update.sh`'s session, link and console code) runs the
proofs worth doing on 0.2.0, each a recorded result -- PROVEN, FAILED with what was seen, or SKIPPED -- and stops only
for an unhealthy keyboard (no link even after a replug, starts that do not finish, another build than at the start):

1. `flash_settings`: Enter flash mode from Settings -- on 0.1.1 to 0.2.x Settings -> About -> Enter flash mode, on 0.3.0
   and later Settings -> Keyboard -> About -> Enter flash mode (the prompt names the path of the version running; the
   owner taps it and its confirmation); the console settles, `info.sh` reads m80fw through it; then unplug and plug in
   (a power-on).
2. `touch_trace`: `ctl.sh get dbg.safemode` on that power-on start: the finger check without a reset (`touch_reset`
   false), `touch_reads`, `touch_nacks`, `touch_trace`.
3. `flash_button`: `ctl.sh reboot --mode safe`, the owner taps Flash mode: FLASH MODE at once, no restart, the console on
   the bus the whole time (6 s of looks); then Leave flash mode and the link again.
4. `touch_plug_in`: unplug; plug in, then at once a finger on the screen for 5 s (one resting on the glass before power
   is not seen on this unit): SAFE MODE, then Start normally.
5. `home_hold`: `ctl.sh reboot`; a finger held still on the home screen for 3 s within 10 s of it appearing: SAFE MODE
   ("A finger was held on the home screen"), then Start normally.

Results: `~/m80-updates/<time>/prove.json` and `prove.log`. Exit codes: 0 every proof ran (whatever each proved), 1 STOP,
2 refused (another m80d, no link, m80fw before 0.2.0, the stock firmware).

## What `flash-app.sh` refuses (all before any write)

no `--yes-flash`; `--expect-sha256` given and the image's SHA-256 does not start with it (or it is shorter than 8
hex digits); backup `.bin` or `.json` missing; backup SHA-256 differs from its metadata; backup not a full 8 MB
dump of an ESP32-P4 with bootloader/partition table/`factory@0x10000`; device MAC, flash id, flash size, chip or
revision differ from the backup; secure boot or flash encryption enabled (or not parseable); image not a valid ESP
app image (magic, segment checksum, appended SHA-256, no trailing bytes); chip id not 0x12; image larger than
0x500000 or than the partition in the backup; image header flash size not 8 MB; image needs a newer chip revision
than the device; bootloader (0x2000) or partition table (0x8000) on the device not equal to the backup. The only
write call the scripts can make is `write-flash --flash-mode keep --flash-size keep --flash-freq keep 0x10000
FILE`; the wrapper additionally rejects any write outside the declared regions. There is no erase, `espefuse`, or
header-rewriting code in these scripts.

## If the screen stays dark

Safe mode (`docs/contracts/safemode/README.md`, `docs/contracts/hw-align/README.md`) exists so a bad app never
blocks download mode. It keeps the USB-Serial-JTAG device enumerated, so esptool's reset works, and shows "Start
normally" / "Flash mode" if the display works. Entries:

1. **Boot loop:** three unconfirmed starts in a row (a start is confirmed after 30 s healthy) -- leave it plugged
   in for two minutes.
2. **Request:** `ctl.sh reboot --mode safe` (or `--mode bootloader`: flash mode -- safe mode's console on the bus and
   the flash-mode screen; the flashing tool resets the chip into download mode itself).
3. **Finger held on the screen** at power-up (on the screen within about a second of plugging in, then held 1.5 s).
4. **M-Panel removed** at power-up -- only once the unit has learned its panel's reading (armed). Not to be
   tested: the panel stays on.

"Flash mode" (m80fw 0.1.1) shows the flash-mode screen and puts the USB-Serial-JTAG back on the bus without a
restart; the flashing tool then resets the chip into download mode over it, as with the vendor's "Enter Flash Mode".
(0.1.0 set the chip's force-download-boot bit and restarted, which does nothing on the P4: its ROM reads the boot
mode from the latched straps only, docs/contracts/safemode "USB in safe mode".) `docs/FIRST-FLASH.md` test 6B checks
it. Safe mode only helps once an image containing it runs far enough to reach `app_main`. If the app hangs before
that, or the USB-Serial-JTAG device never stays on the bus once m80fw is running (0.1.0 after any software restart),
`catch.sh` (above) catches the ROM console the chip shows for about a second at every power-up and resets into the
downloader before m80fw takes USB over -- the one route that does not depend on the installed firmware's cooperation
(proven once on this keyboard with 0.1.0). Only if that cannot win the race after several tries is there no known way
back.

Then restore: `tools/hw/restore-stock.sh PORT ~/m80-backup/stock-0.13.4.bin --yes-flash` (or re-run
`flash-app.sh` with a good image). Restoring first reads each region (bootloader, partition table, every partition)
and compares it with the backup; regions that already match are not rewritten (`already identical, not rewritten`).
Only the regions that differ are written, including `nvs` if it changed (the keyboard's stored settings come back as
of the backup), and each written region is verified by read-back. After a failed app write that is the app slot
alone: the bootloader and partition table, which `flash-app.sh` never writes, are left as they are.

## Tests

`.venv/bin/python -m pytest tests/tools_hw -q` (also `tools/test.d/70-hw-tools.sh`, lane `tools`). They use
`tests/tools_hw/conftest.py`'s fake esptool, a fake port world, pseudo-terminals and fake `m80ctl` / `m80d` /
`pgrep` executables; nothing opens a serial port or talks to a device. `test_fwlog.py` ties `hw_fwlog.py` to the C
sources; `test_fw011.py` judges 0.1.1 output rendered from those formats. `test_preflight_manifest.py` (the manifest
against ipc.md's own example), `test_store.py` (order, acceptance and each refusal, and the committed store itself),
`test_store_update.py` (`scripts/update.sh` over `test_update`'s fake keyboard, the service tools' build faked) and
`test_release.py` (`scripts/release-firmware.sh` in throw-away git checkouts) cover the release store.
