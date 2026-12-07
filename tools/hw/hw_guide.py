#!/usr/bin/env python3
"""hw_guide.py : the guided first flash (tools/hw/first-flash.sh). It leads through docs/FIRST-FLASH.md sections 1-6
one numbered step at a time, and section 7 (back to stock) with --restore.

With --update it leads through Part 2 of the same page instead (steps U1.1-U7.6): an m80fw is installed; flash a newer
m80fw over it and prove its fixes on the keyboard. That flow never takes a backup (it needs the stock one taken by the
first flash), picks the way into download mode from what the installed m80fw supports (asked over the link), keeps its
own state in ~/m80-update-<version>/ (never ~/m80-first/) and ends with a report of the routes proven on this keyboard
and the numbers the firmware lane asked for.

It only orchestrates. Every check, read and write is done by the tools in this directory, run as child processes
with exactly the arguments the checklist gives; this file never builds an esptool command, never opens a port and
has no write path of its own. In front of the two firmware writes (3.2 flash-app.sh, 7.3 restore-stock.sh) and the
one settings write (5.6) it adds its own gate: it shows what will be written, from which file, to which port, and the
owner must type the image's 8-character SHA-256 prefix (3.2), RESTORE (7.3) or FORGET (5.6). Anything else cancels.

It reads the tools' output itself and decides PASS / GO ON / STOP / BACK TO STOCK from the same markers the
checklist's "Expect" and "If not" lines name (the strings are in MARKERS below; tests check them against the tools'
sources). What only a person can see is asked as a fixed-choice question. State is kept in ~/m80-first/guide-state.json
so a new run goes on at the first unfinished step; a STOP is final for that run and is repeated only after the owner
types CONTINUE. Everything shown and typed goes to ~/m80-first/guide-transcript-<time>.log; ~/m80-first/guide-report.txt
is written at the end, on STOP and on Ctrl-C.

Standard library only. Written and tested against fake tools first; run on one keyboard only, its owner's: the first
flash (to step 6B) and a guided update (m80fw 0.1.1). Section 7 (back to stock) is not confirmed on hardware.

Test hooks (environment): M80_GUIDE_TOOLS (tools directory, also --tools-dir), M80_GUIDE_HOME (instead of ~),
M80_GUIDE_IMAGE (instead of firmware/build-hw/m80fw.bin), M80_GUIDE_TIME_SCALE (multiplies every wait and countdown),
M80_GUIDE_VENV_PY (the .venv python of step 1.3).
"""
import argparse
import datetime
import hashlib
import json
import math
import os
import re
import select
import shlex
import shutil
import signal
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import hw_fwlog as FW  # noqa: E402  (the firmware's words: standard library only, no device)

PASS, GO_ON, SKIPPED, STOP, BACK, REDO, REPEAT = "PASS", "GO ON", "SKIPPED", "STOP", "BACK TO STOCK", "REDO", "REPEAT"
DONE = (PASS, GO_ON, SKIPPED)
EXIT_OK, EXIT_STOP, EXIT_USAGE, EXIT_BACK, EXIT_PAUSED, EXIT_INTERRUPTED = 0, 1, 2, 3, 4, 130

PORT_GLOB = "/dev/cu.usbmodem*"
DEFAULT_IMAGE = "firmware/build-hw/m80fw.bin"
BACKUP_NAME = "stock-0.13.4.bin"
STOCK_APP = "smartKeyboard 0.13.4"         # 2.3: installed app before the flash
M80FW_VERSION = FW.PROJECT_VER             # the version firmware/CMakeLists.txt builds (tests/tools_hw/test_fwlog.py)
M80FW_APP = "m80fw %s" % M80FW_VERSION     # 6B B3 / 6D: installed app after it (the image's own version at run time)
BUILD_HINT_HOST = "(cd host && cargo build --release -p m80d -p m80ctl)"
BUILD_HINT_FW = "firmware/build.sh hw"
FORGET_ARGS = ["set", "dbg.safemode_panel", '{"forget": true}']
STOP_DEFAULT = ("Do nothing more. Keep the keyboard plugged in. Keep the report and the output above. If you open an "
                "issue on the project's repository, attach them, after checking them for anything you do not want public.")
UPDATE_DIR = "m80-update-%s"               # the update flow's folder in ~, per image version (never ~/m80-first)
FIRST_FLASH_VERSION = (0, 1, 1)            # the first m80fw whose flash mode works (docs/contracts/safemode)
CATCH_TRIES = 5                            # U2.2: catch.sh runs at most this often (one unplug/plug-in each), then STOP
NO_BACKUP = ("The stock backup is the only way back to the stock firmware, and this flow never takes one: it needs the "
             "stock firmware running, which the first flash replaced. The first flash's step 2.4 "
             "(tools/hw/first-flash.sh) is how one is made. Do not flash. Keep the keyboard as it is and keep the "
             "report.")

# The strings the guide reads in the tools' output: key -> (text, the file in tools/hw that prints it).
MARKERS = {
    "preflight_ok": ("PREFLIGHT: OK TO FLASH", "hw_preflight.py"),
    "preflight_no": ("PREFLIGHT: DO NOT FLASH THIS IMAGE", "hw_preflight.py"),
    "sha_line": ("image SHA-256: ", "hw_preflight.py"),
    "short_line": ("short form:    ", "hw_preflight.py"),
    "build_line": ("build id:      ", "hw_preflight.py"),
    "result_ok": ("RESULT: SAFE TO CONTINUE.", "hw_report.py"),
    "result_warn": ("RESULT: SAFE TO CONTINUE, but send the WARN lines above.", "hw_report.py"),
    "result_stop": ("RESULT: STOP", "hw_report.py"),
    "refused": ("REFUSED: ", "hw_common.py"),
    "failed": ("FAILED: ", "hw_common.py"),
    "device_line": ("device: ", "hw_common.py"),
    "boot_match": ("bootloader (0x2000) and partition table (0x8000) match the backup", "hw_common.py"),
    "backup_written": ("backup written: ", "hw_backup.py"),
    "backup_exists": ("already exists; will not overwrite", "hw_backup.py"),
    "sha_pass": ("sha256 pass ", "hw_backup.py"),
    "image_line": ("image: ", "hw_flash_app.py"),
    "writing": ("WRITING ", "hw_flash_app.py"),
    "write_interrupted": ("WRITE INTERRUPTED: ", "hw_flash_app.py"),
    "verify_failed": ("VERIFY FAILED", "hw_flash_app.py"),
    "flash_ok": ("OK: app written and verified by read-back", "hw_flash_app.py"),
    "sha_mismatch": ("does not start with", "hw_flash_app.py"),
    "restoring": ("RESTORING ", "hw_restore_stock.py"),
    "restore_ok": ("OK: all regions restored and verified by read-back", "hw_restore_stock.py"),
    "restore_interrupted": ("RESTORE INTERRUPTED: ", "hw_restore_stock.py"),
    "restore_verify_failed": ("VERIFY FAILED in region", "hw_restore_stock.py"),
    "console_mark": ("<- the chip's USB console", "hw_ports.py"),
    "port_line": ("PORT=", "hw_ports.py"),
    "no_console": ("No USB console", "hw_ports.py"),
    "many_consoles": ("More than one USB console", "hw_ports.py"),
    "usb_port": ("USB port:", "hw_info.py"),
    "installed_app": ("installed app:", "hw_info.py"),
    "bl_present": ("A USB console is on the bus already", "hw_bootlog.py"),
    "bl_unplug": ("Unplug the keyboard now", "hw_bootlog.py"),
    "bl_gone": ("Gone.", "hw_bootlog.py"),
    "bl_waiting": ("Waiting for the keyboard's USB console to appear", "hw_bootlog.py"),
    "bl_plug": ("Plug the keyboard in now", "hw_bootlog.py"),
    "bl_appeared": ("Console appeared: ", "hw_bootlog.py"),
    "bl_console_gone": ("console gone after ", "hw_bootlog.py"),
    "bl_console_back": ("console back after ", "hw_bootlog.py"),
    "session_other": ("Another m80d is already running", "m80d-session.sh"),
    "session_home": ("+ HOME=", "m80d-session.sh"),
    "fb_unplug": ("Unplug the keyboard now", "firstboot-check.sh"),
    "fb_plug": ("Plug the keyboard in now", "firstboot-check.sh"),
    "fb_too_early": ("Too early", "hw_firstboot.py"),
    "forget_key": ("dbg.safemode_panel", "hw_report.py"),
    "pf_version": ("project / version", "hw_preflight.py"),
    "catch_ok": ("Caught it: the chip is in the ROM downloader", "hw_catch.py"),
    "catch_lost": ("m80fw won the race", "hw_catch.py"),
    "catch_never": ("never appeared within", "hw_catch.py"),
    "catch_sync": ("did not answer the downloader's sync", "hw_catch.py"),
    "catch_present": ("is already on the bus", "hw_catch.py"),
    "catch_m80d": ("m80d is running", "hw_catch.py"),
    "catch_reset": ("  reset sent ", "hw_catch.py"),
    "catch_many": ("More than one USB console (303a:1001) is on the bus", "hw_catch.py"),
    # the port guard (hw_esptool_wrapper.port_problem): the PORT is no longer the chip's console
    "port_gone": ("is not listed by the USB enumeration", "hw_esptool_wrapper.py"),
    "port_not_console": ("not the chip's USB console (303a:1001)", "hw_esptool_wrapper.py"),
    # verdict rows the guide reads by name (hw_bootlog / hw_firstboot / hw_report)
    "row_restart": ("console after the restart", "hw_bootlog.py"),
    "row_usb": ("USB at start-up", "hw_report.py"),
    "row_layer": ("USB layer that acted", "hw_report.py"),
    "row_host": ("USB host", "hw_bootlog.py"),
    "row_first_report": ("touch first report", "hw_report.py"),
    "row_safe_usb": ("safe-mode USB line", "hw_bootlog.py"),
    "row_flash": ("flash mode", "hw_bootlog.py"),
    "row_button": ("Flash mode button", "hw_bootlog.py"),
    "row_startup": ("start-up time", "hw_bootlog.py"),
    "row_touch": ("touch at start-up", "hw_report.py"),
    "row_decision": ("safe-mode decision", "hw_report.py"),
}


def mk(key):
    return MARKERS[key][0]


ROW_RE = re.compile(r"^(OK|NOTE|WARN|STOP|\?\?)\s+(.+?): (.*)$")       # hw_report.render: "%-4s  %s: %s"
# m80d (the m80-link supervisor) logs "linked generation=.. fw=m80fw ..." each time it links
LINKED_RE = re.compile(r"\blinked\b.*\bfw=m80fw\b")
INFO_STOCK = [("USB port", r"^USB port:\s.*vid:pid=303a:1001"), ("chip", r"^chip:\s+ESP32-P4 v1\.3\b"),
              ("flash", r"^flash:\s+8 MB\b"), ("secure boot", r"^secure boot:\s+disabled\b"),
              ("flash encryption", r"^flash encryption:\s*disabled\b"),
              ("installed app", r"^installed app:\s+%s\b" % re.escape(STOCK_APP))]
INFO_M80FW = [("chip", r"^chip:\s+ESP32-P4 v1\.3\b"),
              ("installed app", r"^installed app:\s+%s\b" % re.escape(M80FW_APP))]
# U3.1: any installed app, the device itself (the update flow learns what is installed from here)
INFO_ANY = [("USB port", r"^USB port:\s.*vid:pid=303a:1001"), ("chip", r"^chip:\s+ESP32-P4 v1\.3\b"),
            ("flash", r"^flash:\s+8 MB\b"), ("secure boot", r"^secure boot:\s+disabled\b"),
            ("flash encryption", r"^flash encryption:\s*disabled\b"), ("installed app", r"^installed app:\s+\S")]
# m80d's own log (tracing: "<UTC time>Z  INFO <target>: <message>"); the strings are m80-link's (tests check them)
M80D_TIME_RE = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?)Z\s+\w+\s+(\S+): (.*)$")
LINK_LOST = "link lost"
DEVICE_RESTART = "device restart detected"


def console_came_back(value):
    """bootlog's `console after the restart` value: 'appeared, N line(s)' (also 0: the lines came before the port
    could be opened) means the console came back; 'did not appear (...)' that it did not."""
    return (value or "").startswith("appeared")


def m80d_says(line, prefix):
    """A line of m80d's own log (not a device line) whose message starts with `prefix`."""
    m = M80D_TIME_RE.match(line)
    return bool(m) and m.group(2) != "device" and m.group(3).startswith(prefix)


def info_m80fw(version):
    """INFO_M80FW for the version the image says (the guide reads it from preflight)."""
    return [("chip", INFO_M80FW[0][1]), ("installed app", r"^installed app:\s+%s\b" % re.escape("m80fw %s" % version))]


class Paused(Exception):
    """The owner quit or cancelled; nothing about the keyboard changed. The step stays unfinished."""


class InputEnded(Paused):
    pass


class Interrupted(Exception):
    """Ctrl-C (or the terminal went away)."""


def now_iso():
    return datetime.datetime.now().isoformat(timespec="seconds")


def stamp():
    return datetime.datetime.now().strftime("%Y%m%d-%H%M%S")


def file_sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


# ---- the steps, one to one with docs/FIRST-FLASH.md ------------------------------------------------------------------

MAC, HAND, LOOK, READS, LINK = ("this Mac only", "you, by hand", "you look", "reads the keyboard",
                                "talks to the keyboard over the link (no firmware written)")
W_APP, W_SET, W_ALL = ("WRITES the m80fw app to the keyboard", "WRITES one stored setting on the keyboard",
                       "WRITES everything on the keyboard back from the backup")


class Step:
    def __init__(self, sid, title, access, what, expect):
        self.sid, self.title, self.access, self.what, self.expect = sid, title, access, what, expect


STEPS = [
    Step("1.1", "Set up the session", MAC, "Sets IMG and BAK and makes the folders ~/m80-backup and ~/m80-first.",
         "Nothing to see."),
    Step("1.2", "No other m80d", MAC, "Checks that no m80d is running already.", "Nothing printed."),
    Step("1.3", "esptool version", MAC, "Asks the repository's esptool for its version.",
         "A line starting 'esptool v5.'."),
    Step("1.4", "m80d and m80ctl are built", MAC, "Checks that the release m80d and m80ctl exist. It does not build.",
         "Both are found."),
    Step("1.5", "The hw image is built", MAC, "Checks that the hw image exists. It does not build.", "It is found."),
    Step("1.6", "Check the image (preflight)", MAC, "Checks the built image and prints its SHA-256 and build id.",
         "'image SHA-256', 'short form', 'build id ...-hw', then 'PREFLIGHT: OK TO FLASH'."),
    Step("2.1", "Keyboard into its update mode", HAND, "Puts the stock firmware into its update mode.",
         "It restarts and shows its normal screen."),
    Step("2.2", "Find the keyboard's port", MAC, "Lists the serial ports (opens none of them).",
         "One line marked '<- the chip's USB console' and a last line 'PORT=...'."),
    Step("2.3", "Read the keyboard's identity", READS, "Reads chip, flash, security and the installed app.",
         "vid:pid=303a:1001, ESP32-P4 v1.3, 8 MB, secure boot and flash encryption disabled, "
         "installed app smartKeyboard 0.13.4."),
    Step("2.4", "Back up the whole flash", READS + "; writes the backup files on this Mac",
         "Reads the whole 8 MB flash twice and saves it.",
         "Two 'sha256 pass' lines with the same value, then 'backup written'. A few minutes."),
    Step("2.5", "Copy the backup to a second place", HAND, "You copy the two backup files somewhere else.",
         "Both files are on a USB stick or in a cloud folder."),
    Step("3.1", "Not unplugged since the backup", HAND, "Makes sure the keyboard stayed plugged in since 2.4.",
         "It was not unplugged."),
    Step("3.2", "Write the m80fw app", W_APP, "Writes the checked image into the app slot (0x10000) only, then reads "
         "it back.", "image, device, 'match the backup', 'WRITING', then 'OK: app written and verified by read-back'."),
    Step("3.3", "Do not unplug yet", HAND, "Nothing to do: section 4 unplugs it in the right order.",
         "The keyboard is still plugged in."),
    Step("4.1", "Start the start-up log recorder", READS + " (console, read-only)",
         "Starts the recorder that reads the keyboard's start-up log.",
         "'A USB console is on the bus already' ... 'Unplug the keyboard now'."),
    Step("4.2", "Unplug and plug in", HAND, "The first start of m80fw.", "The recorder says 'Console appeared'."),
    Step("4.3", "Watch the screen", LOOK, "You tell the guide what the screen shows.",
         "The m80fw home screen within 30 seconds."),
    Step("4.4", "The recorder's verdict", READS + " (console, read-only)",
         "Waits for the recorder and reads its table.",
         "'RESULT: SAFE TO CONTINUE.', build id the same as in 1.6, reset reason poweron."),
    Step("4.5", "Tap and swipe", HAND, "You try the touch screen.", "The home screen reacts."),
    Step("5.1", "Start m80d (the link)", LINK, "Starts m80d with its own files in /tmp/m80-first. It keeps running.",
         "'+ HOME=/tmp/m80-first/home', then within about 10 seconds a line with 'linked' and 'fw=m80fw'."),
    Step("5.2", "Link status", LINK, "Asks m80d for the link status.",
         "The link line says 'linked'; the device line starts with '%s'." % M80FW_APP),
    Step("5.3", "First-boot check with a replug", LINK, "Records the keyboard's log through m80d across a replug "
         "and reads it twice, 35 s apart.", "'RESULT: SAFE TO CONTINUE.' with build id, poweron, boot count 1 -> 0."),
    Step("5.4", "Restart and watch the screen", LINK + "; the recorder reads the console",
         "Restarts the keyboard while the recorder runs.", "The screen goes dark briefly and draws the home screen "
         "again within 30 seconds; the recorder sees the console come back (0.1.1) and says 'M-Panel trigger armed: "
         "yes'."),
    Step("5.5", "Display off and wake", LINK, "Reads the display-sleep setting, then turns the display off.",
         "dbg.panel_sleep = {\"on\":false}; the screen goes dark; a touch brings the same picture back."),
    Step("5.6", "Forget the stored M-Panel id (only if a table asked)", W_SET,
         "Runs the command a verdict table asked for, if one did.", "'ok'."),
    Step("6A", "Safe mode on request", LINK + "; the recorder reads the console",
         "Restarts the keyboard into safe mode while the recorder runs.",
         "SAFE MODE, 'Asked to start in safe mode', buttons 'Start normally' and 'Flash mode', and the grey USB line."),
    Step("6B.B1", "Find the port in safe mode", MAC, "Lists the serial ports again.", "A last line 'PORT=...'."),
    Step("6B.B2", "Tap Flash mode", HAND, "Tests the safe-mode button that gets the keyboard ready for the flashing "
         "tool.", "At once, without a restart: FLASH MODE, 'Ready to install firmware', button 'Leave flash mode'; "
         "the console stays listed (m80fw 0.2.0 changes the screen only)."),
    Step("6B.B3", "Read the keyboard through the way back", READS, "Reads the keyboard; the tool resets the chip "
         "into download mode itself.", "chip ESP32-P4 v1.3 and installed app %s. This proves the way back works."
         % M80FW_APP),
    Step("6B.B4", "Unplug and plug in", HAND, "Back to the normal start.", "The home screen; m80d links again."),
    Step("6C", "Finger held at power-up", HAND + "; the recorder reads the console",
         "Plug in, then put a finger on the screen at once and hold (one resting on the glass before power is not "
         "seen on this unit).",
         "SAFE MODE, 'A finger was on the screen at start-up'; then Start normally gives the home screen."),
    Step("6D", "Straight to flash mode (optional)", LINK + "; then " + READS,
         "Restarts into flash mode, lists the ports and reads the keyboard.",
         "FLASH MODE, 'Ready to install firmware'; then as in B3."),
]
UPDATE_STEPS = [
    Step("U1.1", "Set up the update session", MAC, "Keeps IMG and BAK and makes this update's own folder "
         "(~/m80-update-<version>); the first flash's ~/m80-first is not touched.", "Nothing to see."),
    Step("U1.2", "No other m80d", MAC, "Checks that no m80d is running already.", "Nothing printed."),
    Step("U1.3", "esptool version", MAC, "Asks the repository's esptool for its version.",
         "A line starting 'esptool v5.'."),
    Step("U1.4", "m80d and m80ctl are built", MAC, "Checks that the release m80d and m80ctl exist. It does not "
         "build.", "Both are found."),
    Step("U1.5", "The hw image is built", MAC, "Checks that the hw image exists. It does not build.", "It is found."),
    Step("U1.6", "Check the image (preflight)", MAC, "Checks the built image; shows its version, SHA-256 and build "
         "id.", "'project / version: m80fw ...', 'image SHA-256', 'short form', 'build id ...-hw', then "
         "'PREFLIGHT: OK TO FLASH'."),
    Step("U1.7", "The stock backup is there", MAC, "Checks the backup the first flash took (never takes one).",
         "~/m80-backup/stock-0.13.4.bin and its .json, intact."),
    Step("U2.1", "Which m80fw runs (the link)", LINK, "Starts m80d and asks the keyboard which m80fw it runs.",
         "'linked', then a device line 'm80fw <version>'."),
    Step("U2.2", "Into download mode", HAND + "; then " + READS + " (identity only)",
         "Takes the way into download mode the installed m80fw supports: 0.1.1 and later 'ctl.sh reboot --mode "
         "bootloader' (flash mode), else catch.sh at power-on.", "A last line 'PORT=...' from ports.sh or catch.sh."),
    Step("U3.1", "Read the keyboard", READS, "Reads chip, flash, security and the installed app.",
         "ESP32-P4 v1.3, 8 MB, security disabled, installed app m80fw <the installed version>."),
    Step("U4.1", "The backup belongs to this keyboard", MAC, "Compares the backup's chip, MAC and flash id with what "
         "U3.1 read.", "They match."),
    Step("U5.1", "Not unplugged since U3.1", HAND, "Makes sure the keyboard stayed in download mode since U3.1.",
         "It was not unplugged."),
    Step("U5.2", "Write the new m80fw app", W_APP, "Writes the checked image into the app slot (0x10000) only, then "
         "reads it back.", "image, device, 'match the backup', 'WRITING', then 'OK: app written and verified by "
         "read-back'."),
    Step("U5.3", "Do not unplug yet", HAND, "Nothing to do: U6 unplugs it in the right order.",
         "The keyboard is still plugged in."),
    Step("U6.1", "Start the start-up log recorder", READS + " (console, read-only)",
         "Starts the recorder that reads the new image's first start-up log.",
         "'A USB console is on the bus already' ... 'Unplug the keyboard now'."),
    Step("U6.2", "Unplug and plug in", HAND, "The first start of the new image.",
         "The recorder says 'Console appeared'."),
    Step("U6.3", "Watch the screen", LOOK, "You tell the guide what the screen shows.",
         "The m80fw home screen within 30 seconds."),
    Step("U6.4", "The recorder's verdict", READS + " (console, read-only)", "Waits for the recorder and reads its "
         "table.", "'RESULT: SAFE TO CONTINUE.', build id the same as in U1.6, touch first report, USB power_on."),
    Step("U6.5", "Tap and swipe", HAND, "You try the touch screen.", "The home screen reacts."),
    Step("U6.6", "Start m80d (the link)", LINK, "Starts m80d again with its own files in /tmp/m80-first.",
         "A line with 'linked' and 'fw=m80fw' within about 10 seconds."),
    Step("U6.7", "Link status", LINK, "Asks m80d for the link status.",
         "The device line starts with 'm80fw' and the new image's version."),
    Step("U6.8", "First-boot check with a replug", LINK, "Records the keyboard's log through m80d across a replug "
         "and reads it twice, 35 s apart.", "'RESULT: SAFE TO CONTINUE.' with build id, poweron, boot count 1 -> 0, "
         "touch first report."),
    Step("U6.9", "Display off and wake", LINK, "Reads the display-sleep setting, then turns the display off.",
         "dbg.panel_sleep = {\"on\":false}; the screen goes dark; a touch brings the same picture back."),
    Step("U6.10", "Forget the stored M-Panel id (only if a table asked)", W_SET,
         "Runs the command a verdict table asked for, if one did.", "'ok'."),
    Step("U7.1", "Proof (i): a plain restart", LINK + "; the recorder reads the console",
         "Restarts the keyboard while the recorder runs.", "The home screen again; the recorder sees the console "
         "come back with the restart's start-up lines (USB layer a)."),
    Step("U7.2", "Proof (ii): safe mode on request", LINK + "; the recorder reads the console",
         "Restarts into safe mode, checks the console, then you tap Start normally.",
         "SAFE MODE with the grey USB line; ports.sh lists the console; Start normally gives the home screen."),
    Step("U7.3", "Proof (iii): flash mode by command", LINK + "; then " + READS,
         "Restarts into flash mode, lists the ports and reads the keyboard.",
         "FLASH MODE, 'Ready to install firmware'; ports.sh and info.sh work; then unplug and plug in."),
    Step("U7.4", "Proof (iv): the safe-mode screen's Flash mode button", LINK + "; then " + READS,
         "Safe mode again, you tap Flash mode, then ports.sh and info.sh.",
         "FLASH MODE at once: no restart, the console stays on the bus (0.2.0); info.sh works."),
    Step("U7.5", "Proof (v): a finger held at plug-in", HAND + "; the recorder reads the console; then " + READS,
         "Plug in, then put a finger on the screen at once and hold (one resting on the glass before power is not "
         "seen on this unit); then lists the ports and reads the keyboard.",
         "SAFE MODE, 'A finger was on the screen at start-up'; the recorder's first report and hold time; info.sh "
         "works."),
    Step("U7.6", "Proof (vi): a normal power-on", HAND + "; the recorder reads the console",
         "Starts the keyboard with nothing on the screen; the recorder times the start.",
         "The home screen; the recorder's start-up time (the finger window adds about a second)."),
    Step("U7.7", "Proof (vii): a finger held on the home screen", LINK + "; you hold a finger on the screen",
         "Restarts the keyboard; you hold a finger still on the home screen for 3 s within 10 s of it appearing; "
         "then you tap Start normally.",
         "SAFE MODE, '%s'; Start normally gives the home screen and m80d links again." % FW.T("title_home")),
]
RESTORE_STEPS = [
    Step("7.1", "Put the keyboard in download mode", HAND, "Picks the route that fits what the keyboard does now.",
         "The keyboard is in download mode or safe mode."),
    Step("7.2", "Find the keyboard's port", MAC, "Lists the serial ports (opens none of them).",
         "A last line 'PORT=...'."),
    Step("7.3", "Write the backup back", W_ALL, "Writes bootloader, partition table and every partition from the "
         "backup, then reads each back.", "'RESTORING ...', one line per region, then "
         "'OK: all regions restored and verified by read-back'. Several minutes."),
    Step("7.4", "Unplug and plug in", HAND, "Starts the stock firmware.",
         "The stock screen (0.13.4) with your settings as they were at the backup."),
    Step("7.5", "No route works", HAND, "Only when no route in 7.1 gives a USB console that stays.",
         "Not needed."),
]
ALL_STEPS = {s.sid: s for s in STEPS + RESTORE_STEPS + UPDATE_STEPS}
MAIN_IDS = [s.sid for s in STEPS]
RESTORE_IDS = [s.sid for s in RESTORE_STEPS]
UPDATE_IDS = [s.sid for s in UPDATE_STEPS]
# The update flow runs some of the first flash's steps as they are, under its own numbers: first-flash sid -> U sid
UPDATE_ALIAS = {"1.1": "U1.1", "1.2": "U1.2", "1.3": "U1.3", "1.4": "U1.4", "1.5": "U1.5", "1.6": "U1.6",
                "3.1": "U5.1", "3.2": "U5.2", "3.3": "U5.3", "4.1": "U6.1", "4.2": "U6.2", "4.3": "U6.3",
                "4.4": "U6.4", "4.5": "U6.5", "5.1": "U6.6", "5.2": "U6.7", "5.3": "U6.8", "5.5": "U6.9",
                "5.6": "U6.10"}

# docs/FIRST-FLASH.md section 8, filled in from what was seen: (unknown, settled by, [(step, value or "answer")])
UNKNOWNS = [
    ("Does unplugging power the screen module off completely?", "5.3: `reset reason: poweron`",
     [("5.3", "reset reason")]),
    ("Do the M-Panel contacts read right 20 ms after power-up?", "4.4: `M-Panel contacts`, early = later",
     [("4.4", "M-Panel contacts")]),
    ("What does this M-Panel read (0xDF expected)?", "4.4: the same line", [("4.4", "M-Panel contacts")]),
    ("Does the panel trigger arm at 30 s?", "5.3: `M-Panel trigger armed: yes` (through the link); 5.4: `armed: yes, "
     "stored id 0xDF`", [("5.3", "M-Panel trigger armed"), ("5.4", "M-Panel trigger armed")]),
    ("How long after its reset does the touch chip give its first report? (0.1.0 read it once at 20 ms: no finger ever "
     "seen)", "4.4 / 6C: `touch first report … ms` at the end of the start-up line; 5.3: dbg.safemode `touch_ready_ms`",
     [("4.4", "touch first report"), ("6C", "touch first report"), ("5.3", "touch first report")]),
    ("Does the display start after power-on (reset pin 27)?", "4.3, by eye",
     [("4.3", "answer"), ("4.3", "answer after 2 minutes")]),
    ("…and after a software restart?", "5.4, by eye", [("5.4", "answer")]),
    ("What ID does the real display report?", "4.4: `LCD ID`", [("4.4", "LCD ID")]),
    ("Is the 9 s bootloader watchdog stopped?", "5.3: no restart, uptime past 40 s",
     [("5.3", "no restart between reads")]),
    ("Is the build that runs the build you checked?", "4.4 / 5.3: `build id` (OK = same as 1.6)",
     [("1.6", "build id"), ("4.4", "build id"), ("5.3", "build id")]),
    ("Does the keyboard's log come through the link?", "5.1: `device` lines in window 1; 5.3: `device log over the "
     "link`", [("5.1", "device lines"), ("5.3", "device log over the link")]),
    ("Is the USB connector on PHY 0 (link port appears)?", "4.4: `link port`; 5.1 `linked`",
     [("4.4", "link port"), ("5.1", "linked")]),
    ("How long until USB moves to the link port?", "4.4: `USB switch … after N s`",
     [("4.4", "USB switch to the link port")]),
    ("Does opening the console restart the chip on this Mac?", "any bootlog: `restarts while recording` (reason usb)",
     [("4.4", "restarts while recording"), ("5.4", "restarts while recording"), ("6A", "restarts while recording"),
      ("6C", "restarts while recording")]),
    ("Does the console come back after a software restart (the re-attach)?", "5.4: `console after the restart: "
     "appeared`, `USB at start-up: released … attached … ms later`",
     [("5.4", "console after the restart"), ("5.4", "USB at start-up"), ("5.4", "USB layer that acted")]),
    ("Does safe mode after `reboot --mode safe` have the console (re-attach, or the full-reset fallback)?", "6A: the "
     "grey line (`back on the cable after 1.0 s off` = the re-attach worked; `after a full reset` = the fallback was "
     "needed); 6B B1", [("6A", "grey line"), ("6A", "USB layer that acted"), ("6B.B1", "PORT")]),
    ("Does `Flash mode` re-attach the console without a restart?", "6B B2: the `FLASH MODE` screen at once, `ports.sh` "
     "shows the console", [("6B.B2", "answer"), ("6B.B2", "console after the tap")]),
    ("Does `reboot --mode bootloader` give a console the flashing tool can use?", "6D",
     [("6D", "answer"), ("6D", "installed app")]),
    ("Does safe mode keep the USB console reachable?", "6A + 6B", [("6A", "safe mode"), ("6B.B1", "PORT"),
                                                                  ("6B.B3", "installed app")]),
    ("Is display-off backlight only, and does wake work?", "5.5", [("5.5", "dbg.panel_sleep"), ("5.5", "answer")]),
]
REPORT_FACTS = [("4.4", "touch at start-up"), ("4.4", "touch first report"), ("4.4", "LCD ID"),
                ("4.4", "M-Panel contacts"), ("4.4", "reset reason"), ("4.4", "build id"), ("4.4", "USB at start-up"),
                ("5.3", "reset reason"), ("5.3", "boot count"), ("5.3", "build id"), ("5.3", "M-Panel contacts"),
                ("5.3", "M-Panel trigger armed"), ("5.4", "reset reason"), ("5.4", "M-Panel trigger armed"),
                ("5.4", "console after the restart"), ("5.4", "USB layer that acted"), ("6A", "grey line")]

# docs/FIRST-FLASH.md Part 2, section U8: what the update session proves, filled in from what was seen
UPDATE_UNKNOWNS = [
    ("Does catch.sh catch the console at power-on (the route that needs nothing from the firmware)?",
     "U2.2: `Caught it` (with 0.1.0 installed it is the only route)",
     [("U2.2", "route (catch.sh)"), ("U2.2", "catch.sh")]),
    ("Does `reboot --mode bootloader` give flash mode, and does the flashing tool get in?",
     "U7.3 (and U2.2 once 0.1.1 is installed): the `FLASH MODE` screen, `ports.sh`, `info.sh`",
     [("U2.2", "route (flash mode)"), ("U7.3", "route"), ("U7.3", "answer"), ("U7.3", "after info.sh")]),
    ("Does the console come back after a plain `reboot`?", "U7.1: `console after the restart: appeared`",
     [("U7.1", "route"), ("U7.1", "console after the restart")]),
    ("Does `reboot --mode safe` give safe mode with the console, and does Start normally leave it?",
     "U7.2: the grey line, `ports.sh`, the home screen after Start normally",
     [("U7.2", "route"), ("U7.2", "grey line"), ("U7.2", "PORT"), ("U7.2", "Start normally")]),
    ("Does the safe-mode screen's Flash mode button give flash mode in place (no restart, the console unchanged), and "
     "does the tool get in?",
     "U7.4: the `FLASH MODE` screen at once, `ports.sh`, `info.sh`",
     [("U7.4", "route"), ("U7.4", "answer"), ("U7.4", "Flash mode button"), ("U7.4", "the tool after the button")]),
    ("Does a finger held at plug-in give safe mode, and does the tool get in?",
     "U7.5: `A finger was on the screen at start-up`, `ports.sh`, `info.sh`",
     [("U7.5", "route"), ("U7.5", "answer"), ("U7.5", "grey line")]),
    ("When does the touch chip give its first report after its reset?",
     "U6.4, U7.5, U7.6: `touch first report … ms`; U6.8: dbg.safemode `touch_ready_ms`",
     [("U6.4", "touch first report"), ("U6.8", "touch first report"), ("U7.5", "touch first report"),
      ("U7.6", "touch first report")]),
    ("How long is the finger held before safe mode starts?", "U7.5: `touch at start-up: held, … ms`",
     [("U7.5", "touch at start-up"), ("U7.5", "hold")]),
    ("How long after `reboot` does m80d say `link lost`?", "U7.1-U7.4: m80d's log (the guide reads it)",
     [("U7.1", "link lost"), ("U7.2", "link lost"), ("U7.3", "link lost"), ("U7.4", "link lost")]),
    ("Which USB layer acted (none, a: the re-attach, b: the full reset)?", "U7.1-U7.3: `USB layer that acted`",
     [("U7.1", "USB layer that acted"), ("U7.2", "USB layer that acted"), ("U7.3", "USB layer that acted")]),
    ("How long does a start take now?", "U6.4, U7.6: `start-up time`",
     [("U6.4", "start-up time"), ("U7.6", "start-up time")]),
    ("Does a finger held still on the home screen give safe mode, and does Start normally leave it?",
     "U7.7: `A finger was held on the home screen`, the home screen after Start normally",
     [("U7.7", "route"), ("U7.7", "answer"), ("U7.7", "home hold")]),
]
UPDATE_REPORT_FACTS = [("U1.6", "version"), ("U2.1", "installed fw_ver"), ("U2.2", "route (flash mode)"),
                       ("U2.2", "route (catch.sh)"), ("U3.1", "installed app"),
                       ("U6.4", "touch first report"), ("U6.4", "USB at start-up"), ("U6.4", "start-up time"),
                       ("U6.8", "touch first report"), ("U7.1", "link lost"), ("U7.1", "console appeared"),
                       ("U7.1", "USB layer that acted"), ("U7.2", "console appeared"), ("U7.2", "grey line"),
                       ("U7.5", "touch first report"), ("U7.5", "hold"), ("U7.6", "start-up time"),
                       ("U7.7", "home hold")]
# the routes the report's last table states (key, what) -- in the order U7 proves them
ROUTE_NAMES = [("catch", "catch.sh at power-on (U2.2)"),
               ("bootloader", "ctl.sh reboot --mode bootloader -> flash mode -> info.sh (U2.2 / U7.3)"),
               ("restart_console", "the console after a plain ctl.sh reboot (U7.1)"),
               ("safe", "ctl.sh reboot --mode safe -> safe mode with the console (U7.2)"),
               ("start_normally", "safe mode's Start normally (U7.2)"),
               ("button", "the safe-mode screen's Flash mode button -> info.sh (U7.4)"),
               ("after_button", "the flashing tool gets in from the safe mode the button fell back to (U7.4)"),
               ("finger", "a finger held at plug-in -> safe mode -> info.sh (U7.5)"),
               ("home_hold", "a finger held on the home screen -> safe mode -> Start normally (U7.7)")]


# ---- verdict tables (preflight, bootlog, firstboot-check) ------------------------------------------------------------

class Table:
    def __init__(self, lines):
        self.rows, self.nexts, self.result = [], [], None
        for ln in lines:
            m = ROW_RE.match(ln)
            if m:
                self.rows.append((m.group(1), m.group(2), m.group(3)))
            s = ln.strip()
            if s.startswith("NEXT: "):
                self.nexts.append(s)
            if ln.startswith("RESULT: "):
                self.result = ln.strip()

    @property
    def verdict(self):
        """OK / WARN / STOP from the tool's own RESULT line, None if there is none."""
        r = self.result or ""
        if r.startswith(mk("result_stop")):
            return "STOP"
        if r == mk("result_warn"):
            return "WARN"
        if r == mk("result_ok"):
            return "OK"
        return None

    def row(self, name):
        return next(((lv, v) for lv, n, v in self.rows if n == name), None)

    def levels(self, *lvs):
        return [(lv, n, v) for lv, n, v in self.rows if lv in lvs]


def row_text(r):
    """A table row for the report: '??' becomes 'not seen'."""
    if r is None:
        return None
    lv, v = r
    if lv == "??":
        return "not seen (??)" if v in ("", "-", "not seen") else "not seen (??) %s" % v
    return "%s %s" % (lv, v)


# ---- terminal, transcript --------------------------------------------------------------------------------------------

class UI:
    def __init__(self, transcript_path, stdin=None, stdout=None):
        self.inp = stdin or sys.stdin
        self.outp = stdout or sys.stdout
        self.tty_out = self._isatty(self.outp)
        self.tty_in = self._isatty(self.inp)
        self.lock = threading.RLock()
        self.pending = None
        self.held = None
        self.transcript_path = transcript_path
        self.tf = open(transcript_path, "a", encoding="utf-8")

    @staticmethod
    def _isatty(f):
        try:
            return f.isatty()
        except (AttributeError, ValueError):
            return False

    def _t(self, text):
        try:
            self.tf.write("[%s] %s\n" % (time.strftime("%H:%M:%S"), text))
            self.tf.flush()
        except (OSError, ValueError):
            pass

    def _w(self, s):
        try:
            self.outp.write(s)
            self.outp.flush()
        except (OSError, ValueError):
            pass                                   # the terminal went away; the transcript still gets everything

    def style(self, text, kind):
        if not self.tty_out:
            return text
        return {"bold": "\033[1m%s\033[0m", "warn": "\033[1;31m%s\033[0m"}.get(kind, "%s") % text

    def say(self, text="", kind=None):
        with self.lock:
            if self.pending is not None:
                self._w("\n")
            for line in str(text).split("\n"):
                self._w((self.style(line, kind) if kind else line) + "\n")
                self._t(line)

    def tool_line(self, line, background):
        with self.lock:
            self._t("| " + line)
            if background and self.held is not None:
                self.held.append(line)
                return
            if self.pending is not None:
                self._w("\n")
            self._w(line + "\n")
            if self.pending:
                self._w(self.pending)

    def hold(self):
        with self.lock:
            if self.held is None:
                self.held = []

    def release(self):
        with self.lock:
            held, self.held = self.held, None
            for ln in held or ():
                self._w(ln + "\n")

    def ask(self, prompt):
        with self.lock:
            self.pending = prompt
            self._w(prompt)
            self._t(prompt)
        try:
            line = self.inp.readline()
        finally:
            with self.lock:
                self.pending = None
        if not line:
            self._w("\n")
            self._t("(input ended)")
            raise InputEnded("input ended")
        if not self.tty_in:
            self._w(line if line.endswith("\n") else line + "\n")
        line = line.rstrip("\r\n")
        self._t("> " + line)
        return line

    def countdown(self, seconds, label, scale, skippable=False):
        self.say(label + ("." if str(seconds) in label else " (%d seconds)." % seconds))
        total = max(0.0, seconds * scale)
        end = time.monotonic() + total
        if not (self.tty_out and total >= 1):
            time.sleep(total)
            return
        skip = skippable and self.tty_in
        with self.lock:
            self.pending = ""
        try:
            while True:
                left = end - time.monotonic()
                if left <= 0:
                    break
                with self.lock:
                    self._w("\r  %3d s left%s " % (math.ceil(left / scale) if scale else 0,
                                                   " (press Enter if it is there already)" if skip else ""))
                if skip:
                    r, _, _ = select.select([self.inp], [], [], min(1.0, left))
                    if r:
                        self.inp.readline()
                        self._t("> (Enter: countdown ended early)")
                        break
                else:
                    time.sleep(min(1.0, left))
        finally:
            with self.lock:
                self.pending = None
                self._w("\r" + " " * 60 + "\r")


# ---- child processes -------------------------------------------------------------------------------------------------

class Proc:
    """A tool run as a child in its own process group (so the guide alone decides which signals reach it). Its output
    is shown live and kept in .lines; with log_path it goes to that file instead (the m80d session)."""

    def __init__(self, ui, name, argv, display, cwd, background=False, log_path=None):
        self.ui, self.name, self.argv, self.display, self.background = ui, name, argv, display, background
        self.writer = False                     # a firmware write: never signalled by the guide
        self.lines, self.eof = [], False
        self.stamps = []                        # time.time() when each line arrived (the guide's timings)
        self.cond = threading.Condition()
        env = dict(os.environ, PYTHONUNBUFFERED="1")
        if log_path:
            self.logf = open(log_path, "ab")
            self.p = subprocess.Popen(argv, cwd=cwd, stdin=subprocess.DEVNULL, stdout=self.logf,
                                      stderr=subprocess.STDOUT, start_new_session=True, env=env)
            self.eof = True
            self.thread = None
        else:
            self.logf = None
            self.p = subprocess.Popen(argv, cwd=cwd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                      stderr=subprocess.STDOUT, start_new_session=True, env=env)
            self.thread = threading.Thread(target=self._read, daemon=True)
            self.thread.start()

    def _read(self):
        try:
            for raw in iter(self.p.stdout.readline, b""):
                line = raw.decode("utf-8", "replace").rstrip("\r\n")
                with self.cond:
                    self.lines.append(line)
                    self.stamps.append(time.time())
                    self.cond.notify_all()
                self.ui.tool_line(line, self.background)
        finally:
            with self.cond:
                self.eof = True
                self.cond.notify_all()

    @property
    def pid(self):
        return self.p.pid

    def running(self):
        return self.p.poll() is None

    def text(self):
        with self.cond:
            return "\n".join(self.lines)

    def find(self, patterns, start=0):
        with self.cond:
            for i in range(start, len(self.lines)):
                for pat in patterns:
                    if pat in self.lines[i]:
                        return i, pat
        return None

    def stamp_of(self, pattern):
        """time.time() of the first line containing `pattern`, or None."""
        hit = self.find([pattern])
        with self.cond:
            return self.stamps[hit[0]] if hit and hit[0] < len(self.stamps) else None

    def wait_line(self, patterns, timeout, start=0):
        """(index, pattern) of the first line from `start` containing one of `patterns`; None if the tool ended or
        the time ran out first."""
        end = time.monotonic() + timeout
        while True:
            hit = self.find(patterns, start)
            if hit:
                return hit
            with self.cond:
                if self.eof and self.p.poll() is not None:
                    return self.find(patterns, start)
                left = end - time.monotonic()
                if left <= 0:
                    return None
                self.cond.wait(min(0.2, left))

    def wait_exit(self, timeout):
        """The exit code, or None if it still runs after `timeout` seconds."""
        end = time.monotonic() + timeout
        if self.thread is not None:             # its output ends when it exits: wake up then, not on a poll
            with self.cond:
                while not self.eof and self.p.poll() is None:
                    left = end - time.monotonic()
                    if left <= 0:
                        return None
                    self.cond.wait(min(left, 0.5))
        while True:
            try:
                rc = self.p.wait(timeout=max(0.0, min(0.2, end - time.monotonic())))
                break
            except subprocess.TimeoutExpired:
                if time.monotonic() >= end:
                    return None
        if self.thread is not None:
            self.thread.join(5)
        if self.logf:
            self.logf.close()
            self.logf = None
        return rc

    def send(self, sig):
        try:
            os.killpg(self.p.pid, sig)
        except (ProcessLookupError, PermissionError, OSError):
            pass

    def stop(self, first=signal.SIGTERM, grace=5.0):
        """Stop this child's process group: `first`, then SIGTERM, then SIGKILL. Returns the exit code."""
        if self.running():
            self.send(first)
            if self.wait_exit(grace) is None:
                self.send(signal.SIGTERM)
                if self.wait_exit(3) is None:
                    self.send(signal.SIGKILL)
        rc = self.wait_exit(10)
        if rc is None:
            self.send(signal.SIGKILL)
            rc = self.wait_exit(5)
        self.send(signal.SIGTERM)               # leftovers of its group (e.g. a watcher it started), if any
        return rc


class Outcome:
    def __init__(self, result, reason="", instruction="", redo=(), route=None):
        self.result, self.reason, self.instruction = result, reason, instruction
        self.redo, self.route = list(redo), route


# ---- the guide -------------------------------------------------------------------------------------------------------

def image_version(path):
    """The version in an image's app descriptor (hw_espimage, files only), or None."""
    try:
        import hw_espimage
        d = hw_espimage.parse_app_image(open(path, "rb").read()).desc
        return d.version if d and re.fullmatch(r"[\w.+-]+", d.version or "") else None
    except Exception:  # noqa: BLE001 - unreadable or not an image: the caller falls back
        return None


class Guide:
    def __init__(self, tools_dir=None, stdin=None, stdout=None, transcript=True, flow="first"):
        env = os.environ
        self.repo = REPO
        self.flow = flow
        self.alias = UPDATE_ALIAS if flow == "update" else {}
        self.tools_dir = os.path.abspath(tools_dir or env.get("M80_GUIDE_TOOLS") or os.path.join(REPO, "tools", "hw"))
        self.home = os.path.abspath(os.path.expanduser(env.get("M80_GUIDE_HOME") or "~"))
        self.img = env.get("M80_GUIDE_IMAGE") or DEFAULT_IMAGE
        self.img_abs = os.path.normpath(os.path.join(self.repo, os.path.expanduser(self.img)))
        try:
            self.scale = float(env.get("M80_GUIDE_TIME_SCALE") or 1.0)
        except ValueError:
            self.scale = 1.0
        self.venv_py = env.get("M80_GUIDE_VENV_PY") or os.path.join(REPO, ".venv", "bin", "python")
        if flow == "update":
            # this update's own folder, named after the image it flashes (the source's version until it is built)
            self.update_version = image_version(self.img_abs) or M80FW_VERSION
            self.first_dir = os.path.join(self.home, UPDATE_DIR % self.update_version)
        else:
            self.first_dir = os.path.join(self.home, "m80-first")
        self.backup_dir = os.path.join(self.home, "m80-backup")
        self.bak = os.path.join(self.backup_dir, BACKUP_NAME)
        self.state_path = os.path.join(self.first_dir, "guide-state.json")
        self.report_path = os.path.join(self.first_dir, "guide-report.txt")
        self.session_log = os.path.join(self.first_dir, "m80d-session.log")
        if transcript:
            os.makedirs(self.first_dir, exist_ok=True)
            self.transcript = os.path.join(self.first_dir, "guide-transcript-%s.log" % stamp())
        else:
            self.transcript = os.devnull
        self.ui = UI(self.transcript, stdin, stdout)
        self.state = None
        self.rec = None
        self.mode = "main"
        self.session = None               # the m80d-session.sh child
        self.recorder = None              # the bootlog.sh child running in the background
        self.fg = None                    # the tool running in the foreground
        self.link_mark = 0                # a "linked" line must appear after this offset of the session log
        self.shield_hit = False
        self.interrupt_after = False
        self.last_output = []

    # -- state ---------------------------------------------------------------------------------------------------------

    def new_state(self):
        return {"version": 1, "flow": self.flow, "started": now_iso(), "done": {}, "history": [], "values": {},
                "facts": {}, "answers": {}, "counters": {}, "flags": {}, "nexts": [], "stop": None, "stop_history": [],
                "back_to_stock": None, "restore_done": {}, "restored": None, "transcripts": [], "pending": None,
                "routes": {}}

    def S(self, sid):
        """A first-flash step number as this flow numbers it (the update flow runs some of them as U steps)."""
        return self.alias.get(sid, sid)

    def ids(self):
        return UPDATE_IDS if self.flow == "update" else MAIN_IDS

    def route(self, key, result, seen, sid=None, fact_key="route"):
        """The update flow's record of a route: result 'proven' / 'failed', with what was seen. Every attempt is kept
        (a route may be tried in U2.2 and again in U7, or a step run again); the report lists them all, and a route is
        PROVEN if any attempt succeeded."""
        sid = sid or (self.rec or {}).get("step", "?")
        self.state["routes"].setdefault(key, []).append({"result": result, "seen": seen, "step": sid,
                                                          "time": now_iso()})   # every attempt is kept
        self.fact(sid, fact_key, "%s: %s" % (result, seen))
        self.save()

    def load_state(self):
        if os.path.isfile(self.state_path):
            with open(self.state_path, encoding="utf-8") as f:
                self.state = json.load(f)
            for k, v in self.new_state().items():
                self.state.setdefault(k, v)
        else:
            self.state = self.new_state()
        if self.transcript not in self.state["transcripts"]:
            self.state["transcripts"].append(self.transcript)
        self.save()

    def save(self):
        tmp = self.state_path + ".tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(self.state, f, indent=1, sort_keys=True)
            f.write("\n")
        os.replace(tmp, self.state_path)

    @property
    def values(self):
        return self.state["values"]

    def counter(self, name, add=0):
        c = self.state["counters"]
        c[name] = c.get(name, 0) + add
        return c[name]

    def flag(self, name, value=None):
        if value is not None:
            self.state["flags"][name] = value
        return self.state["flags"].get(name)

    def fact(self, sid, key, value):
        self.state["facts"].setdefault(sid, {})[key] = value
        if self.rec is not None:
            self.rec["values"][key] = value

    def w(self, seconds):
        """A wait for a tool's output: `seconds` times the time scale, but at least 5 s (tests scale time down; a
        loaded test machine can take seconds to start a stub)."""
        return max(seconds * self.scale, min(seconds, 5.0))

    # -- output helpers ------------------------------------------------------------------------------------------------

    def say(self, text="", kind=None):
        self.ui.say(text, kind)

    def tool_path(self, name):
        return os.path.join(self.tools_dir, name)

    def display(self, name, args):
        default = os.path.normpath(os.path.join(self.repo, "tools", "hw"))
        if name == "pgrep":
            head = "pgrep"
        elif name == "esptool":
            head = ".venv/bin/python" if self.venv_py == os.path.join(REPO, ".venv", "bin", "python") else self.venv_py
        elif os.path.normpath(self.tools_dir) == default:
            head = "tools/hw/" + name
        else:
            head = self.tool_path(name)
        return " ".join([head] + [shlex.quote(a) for a in args])

    def argv(self, name, args):
        if name == "pgrep":
            exe = shutil.which("pgrep") or "pgrep"
        elif name == "esptool":
            exe = self.venv_py
        else:
            exe = self.tool_path(name)
        return [exe] + list(args)

    # -- prompts -------------------------------------------------------------------------------------------------------

    def answer(self, question, label, note):
        a = {"q": question, "a": label}
        if note:
            a["note"] = note
        if self.rec is not None:
            self.rec["answers"].append(a)
            self.state["answers"].setdefault(self.rec["step"], []).append(a)
        self.save()

    def press_enter(self, what="run"):
        while True:
            a = self.ui.ask("Press Enter to %s (or type q to quit): " % what).strip().lower()
            if a == "":
                return
            if a in ("q", "quit", "n", "no", "stop", "exit"):
                raise Paused("quit at the owner's request")
            self.say("Press Enter alone to %s, or type q to quit." % what)

    def _split(self, line):
        parts = line.strip().split(None, 1)
        if not parts:
            return "", ""
        return parts[0].lower().rstrip(",.;:)"), (parts[1].strip() if len(parts) > 1 else "")

    def yes_no(self, question):
        self.say(question)
        while True:
            tok, note = self._split(self.ui.ask("Type y or n (you may add a note after it): "))
            if tok in ("y", "yes"):
                self.answer(question, "yes", note)
                return True, note
            if tok in ("n", "no"):
                self.answer(question, "no", note)
                return False, note
            self.say("Please type y or n.")

    def menu(self, question, options, need_note=()):
        """options: [(key, label)]; returns (key, note). Keys in need_note ask for a one-line description."""
        self.say(question)
        for i, (_k, label) in enumerate(options, 1):
            self.say("  %d) %s" % (i, label))
        while True:
            tok, note = self._split(self.ui.ask("Type the number (you may add a note after it): "))
            if tok.isdigit() and 1 <= int(tok) <= len(options):
                key, label = options[int(tok) - 1]
                if key in need_note and not note:
                    while not note:
                        note = self.ui.ask("Describe what you see, in one line: ").strip()
                self.answer(question, label, note)
                return key, note
            self.say("Please type a number from 1 to %d." % len(options))

    def gate(self, word, prompt):
        typed = self.ui.ask(prompt).strip()
        ok = typed == word
        self.answer("gate: type %s" % word, "typed %r" % typed, "")
        if not ok:
            self.say("Cancelled. You typed %r, not %s. Nothing was run and nothing was written." % (typed, word),
                     "bold")
        return ok

    # -- running tools -------------------------------------------------------------------------------------------------

    def run(self, name, args, shield=False, watch=None):
        """Run a tool in the foreground, output live and captured. watch(proc, lines_seen) is called while it runs
        (for questions a tool's output asks). Returns (rc, lines)."""
        disp = self.display(name, args)
        self.say("+ " + disp)
        old = {}
        if shield:                                # before the writer starts: no Ctrl-C ever reaches a write
            self.shield_hit = False

            def ignore(signum, _frame):
                self.shield_hit = True
                self.say("A write is running. The guide does not stop it. Do not unplug the keyboard. "
                         "It ends by itself.", "warn")
            for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
                old[sig] = signal.signal(sig, ignore)
        try:
            proc = Proc(self.ui, name, self.argv(name, args), disp, self.repo)
        except OSError as e:
            for sig, h in old.items():
                signal.signal(sig, h)
            self.say("Could not start it: %s" % e)
            self.note_run(disp, None, ["could not start: %s" % e])
            return None, ["could not start: %s" % e]
        proc.writer = shield
        self.fg = proc
        try:
            seen = 0
            while True:
                rc = proc.wait_exit(0.2)
                if watch is not None:
                    seen = watch(proc, seen)
                if rc is not None:
                    break
        except (KeyboardInterrupt, Interrupted, Paused):
            if proc.writer:
                proc.wait_exit(3600)              # a write is never interrupted by the guide
            else:
                proc.stop(first=signal.SIGINT, grace=10)
            self.note_run(disp, proc.p.returncode, proc.lines)
            self.fg = None
            raise
        finally:
            for sig, h in old.items():
                signal.signal(sig, h)
        self.fg = None
        self.note_run(disp, rc, proc.lines)
        if shield and self.shield_hit:
            self.shield_hit = False
            self.interrupt_after = True
            self.say("The write has ended. The guide stops after this step because you asked it to.")
        return rc, list(proc.lines)

    def note_run(self, disp, rc, lines):
        self.last_output = [("+ " + disp)] + list(lines)
        if self.rec is not None:
            self.rec["runs"].append({"cmd": disp, "rc": rc, "tail": list(lines)[-60:]})

    def start_bg(self, name, args):
        disp = self.display(name, args)
        self.say("+ %s   (runs in the background)" % disp)
        proc = Proc(self.ui, name, self.argv(name, args), disp, self.repo, background=True)
        self.recorder = proc
        return proc

    def finish_bg(self, proc, timeout, label):
        """Wait for a background recorder to end by itself; after `timeout` (unscaled seconds) send it Ctrl-C (it
        then prints its table, as in window 2). Returns (rc, lines)."""
        self.say(label)
        rc = proc.wait_exit(self.w(timeout))
        if rc is None:
            self.say("The recorder still runs after %d seconds. The guide stops it the way Ctrl-C in its window would; "
                     "it then prints its table." % timeout)
            rc = proc.stop(first=signal.SIGINT, grace=15)
        self.note_run(proc.display, rc, proc.lines)
        if self.recorder is proc:
            self.recorder = None
        return rc, list(proc.lines)

    def stop_recorder(self):
        if self.recorder is not None:
            self.recorder.stop(first=signal.SIGINT, grace=10)
            self.note_run(self.recorder.display, self.recorder.p.returncode, self.recorder.lines)
            self.recorder = None

    # -- the m80d session ----------------------------------------------------------------------------------------------

    def log_size(self):
        try:
            return os.path.getsize(self.session_log)
        except OSError:
            return 0

    def log_bytes(self, start=0):
        try:
            with open(self.session_log, "rb") as f:
                f.seek(start)
                return f.read()
        except OSError:
            return b""

    def log_text(self, start=0):
        return self.log_bytes(start).decode("utf-8", "replace")

    def session_alive(self):
        return self.session is not None and self.session.running()

    def other_m80d(self):
        """1.2's check. Returns None if no m80d runs, else the reason."""
        rc, lines = self.run("pgrep", ["-lx", "m80d"])
        text = "\n".join(lines).strip()
        if rc == 1 and not text:
            return None
        if rc is None or rc > 1:
            return "pgrep failed (exit %s)." % rc
        return "Another m80d is running: %s" % (text or "(pgrep found one)")

    def wait_linked(self, since, timeout):
        """Wait for a 'linked ... fw=m80fw' line written after offset `since`; show new log lines meanwhile."""
        end = time.monotonic() + self.w(timeout)
        pos, buf, shown = since, b"", 0
        while True:
            chunk = self.log_bytes(pos)
            if chunk:
                pos += len(chunk)
                buf += chunk
                *done, buf = buf.split(b"\n")
                for raw in done:
                    ln = raw.decode("utf-8", "replace").rstrip("\r")
                    if shown < 40:
                        self.ui.tool_line("  m80d | " + ln, False)
                        shown += 1
                    else:
                        self.ui._t("| m80d | " + ln)
                    if LINKED_RE.search(ln):
                        return ln
            if not self.session_alive():
                return None
            if time.monotonic() >= end:
                return None
            time.sleep(min(0.1, max(0.0, end - time.monotonic())))

    def start_session(self):
        """Starts m80d-session.sh (pgrep check first). Returns None or a STOP Outcome."""
        why = self.other_m80d()
        if why:
            return Outcome(STOP, why, "Another m80d is already running. Quit it (or let the person helping you "
                           "look at it), then type CONTINUE on the next run.")
        start = self.log_size()
        with open(self.session_log, "a", encoding="utf-8") as f:
            f.write("=== m80d session started by tools/hw/first-flash.sh at %s ===\n" % now_iso())
        disp = self.display("m80d-session.sh", [])
        self.say("+ %s   (keeps running; its output goes to %s)" % (disp, self.session_log))
        self.session = Proc(self.ui, "m80d-session.sh", self.argv("m80d-session.sh", []), disp, self.repo,
                            background=True, log_path=self.session_log)
        self.state["session_pid"] = self.session.pid
        self.add_log(self.session_log)
        self.session_start = start
        self.save()
        return None

    def ensure_session(self, wait):
        """For a step in sections 5-6 on a new run: m80d-session.sh again (5.1), waiting for the link if `wait`."""
        if self.session_alive():
            return None
        self.say("m80d is not running in this run of the guide: starting it again, as in step 5.1.")
        o = self.start_session()
        if o:
            return o
        self.link_mark = self.session_start
        if wait:
            return self.need_link()
        return None

    def need_link(self, timeout=30):
        """m80d must be linked (a 'linked' line after link_mark). If not: 5.1's rule (ctl.sh devices, STOP)."""
        if not self.session_alive():
            return self.session_died()
        if LINKED_RE.search(self.log_text(self.link_mark)):
            return None
        self.say("Waiting for m80d to link to the keyboard (up to %d seconds)..." % timeout)
        if self.wait_linked(self.link_mark, timeout):
            return None
        if not self.session_alive():
            return self.session_died()
        self.say("No 'linked' line after %d seconds. Asking m80d which ports it sees:" % timeout)
        self.run("ctl.sh", ["devices"])
        return Outcome(STOP, "m80d did not link to the keyboard within %d seconds." % timeout,
                       "STOP. Keep the report: it has both outputs (the m80d log and 'ctl.sh devices').")

    def session_died(self):
        tail = self.log_text(getattr(self, "session_start", 0)).splitlines()[-15:]
        for ln in tail:
            self.say("  m80d | " + ln)
        if any(mk("session_other") in ln for ln in tail):
            return Outcome(STOP, "m80d-session.sh refused: another m80d is already running.",
                           "Another m80d is already running. STOP.")
        return Outcome(STOP, "The m80d session ended by itself.", STOP_DEFAULT)

    def count_device_lines(self):
        n = sum(1 for ln in self.log_text(getattr(self, "session_start", 0)).splitlines()
                if re.search(r"\sdevice: ", ln))
        self.state["facts"].setdefault("5.1", {})["device lines"] = "%d line(s) marked device in the m80d log" % n

    def stop_session(self):
        if self.session is not None:
            self.count_device_lines()
            if self.session.running():
                self.say("Stopping the m80d session this guide started (pid %d)." % self.session.pid)
            self.session.stop(first=signal.SIGTERM, grace=5)
            self.session = None
            self.state["session_pid"] = None

    def add_log(self, path):
        logs = self.state.setdefault("logs", [])
        if path not in logs:
            logs.append(path)

    # -- the step machinery --------------------------------------------------------------------------------------------

    def first_unfinished(self, ids, done):
        return next((s for s in ids if s not in done), None)

    def invalidate(self, sids, done_key="done"):
        for s in sids:
            self.state[done_key].pop(s, None)
        if "U2.2" in sids:                        # a new visit to U2.2: catch.sh's tries and U3.1's retry afresh
            for k in ("U2.2 catch tries", "U3.1 failed"):
                self.state["counters"].pop(k, None)
        self.save()

    def header(self, step):
        self.say("")
        self.say("==== Step %s  %s" % (step.sid, step.title), "bold")
        writes = step.access.startswith("WRITES")
        self.say("What it does: %s" % step.what)
        self.say("Touches: %s" % step.access, "warn" if writes else None)
        self.say("Expect: %s" % step.expect)

    def run_step(self, sid, done_key="done"):
        step = ALL_STEPS[sid]
        self.rec = {"step": sid, "title": step.title, "started": now_iso(), "values": {}, "answers": [], "runs": []}
        self.state["pending"] = sid
        self.save()
        self.header(step)
        handler = getattr(self, "s_" + sid.replace(".", "_"))
        o = handler()
        self.rec.update(result=o.result, reason=o.reason, ended=now_iso())
        self.state["history"].append(self.rec)
        if o.result in DONE:
            self.state[done_key][sid] = self.rec
        self.state["pending"] = None
        self.save()
        shown = {PASS: "PASS", GO_ON: "GO ON (noted for the report)", SKIPPED: "SKIPPED", STOP: "STOP",
                 BACK: "BACK TO STOCK", REDO: "AGAIN", REPEAT: "AGAIN"}[o.result]
        self.say("Step %s: %s%s" % (sid, shown, " -- " + o.reason if o.reason else ""),
                 "warn" if o.result in (STOP, BACK) else "bold")
        self.rec = None
        return o

    def check_image(self, sid):
        """Before every step after 1.6: the image must be the one 1.6 checked."""
        S = self.S
        want = self.values.get("SHA256")
        if not want or S("1.6") not in self.state["done"] or sid == S("1.6"):
            return None
        try:
            have = file_sha256(self.img_abs)
        except OSError as e:
            have = "unreadable (%s)" % e.strerror
        if have == want:
            return None
        if S("3.2") not in self.state["done"]:
            self.say("The image %s changed since step %s (SHA-256 now %s). Step %s runs again; %s and %s follow."
                     % (self.img, S("1.6"), have[:16], S("1.6"), S("3.1"), S("3.2")))
            self.invalidate([S("1.6"), S("3.1"), S("3.2")])
            return "again"
        return Outcome(STOP, "The image file changed after step %s wrote it (SHA-256 now %s, flashed %s)." % (
            S("3.2"), have[:16], want[:16]), "Do not rebuild during the session: steps %s and %s compare the keyboard "
            "with this file. STOP. Keep the keyboard plugged in." % (S("4.4"), S("5.3")))

    def resume_checks(self):
        """Re-validate what a break between two runs may have invalidated (the checklist's own rules)."""
        done = self.state["done"]
        nxt = self.first_unfinished(MAIN_IDS, done)
        if nxt is None or not done:
            return
        self.say("Going on at step %s." % nxt, "bold")
        if nxt in ("2.2", "2.3", "2.4"):
            self.rec = {"step": "resume", "values": {}, "answers": [], "runs": []}
            yes, _ = self.yes_no("Was the keyboard unplugged or restarted since step 2.1?")
            self.rec = None
            if yes:
                self.say("Then step 2.1 comes again, and 2.2 and 2.3 after it.")
                self.invalidate(["2.1", "2.2", "2.3"])
        elif nxt in ("3.1", "3.2"):
            if self.counter("3.2 interrupted"):
                self.say("The last write was interrupted. Do not unplug the keyboard. Step 3.2 runs again.", "warn")
            else:
                self.invalidate(["3.1"])           # 3.1 asks again whether it was unplugged since the backup
        elif nxt in ("4.2", "4.3", "4.4"):
            self.say("The start-up recorder of 4.1 does not run any more: section 4 starts again at 4.1.")
            self.invalidate(["4.1", "4.2", "4.3", "4.4"])
        elif nxt in ("6B.B2", "6B.B3", "6B.B4"):
            self.say("Test 6B starts again at B1.")
            self.invalidate(["6B.B1", "6B.B2", "6B.B3", "6B.B4"])

    def needs_session(self, sid):
        """Steps 5.2-6D run with the m80d session; True/False = whether the step needs the link at its start."""
        if sid in ("5.2", "5.3", "5.4", "5.5", "5.6", "6A", "6D", "U6.7", "U6.8", "U6.9", "U6.10"):
            return True
        if sid in ("6B.B1", "6B.B2", "6B.B3", "6B.B4", "6C"):
            return False
        return None                     # U7: each proof step sets up the link it needs itself (proof_start)

    def resume_checks_update(self):
        """The update flow's rules after a break between two runs."""
        done = self.state["done"]
        nxt = self.first_unfinished(UPDATE_IDS, done)
        if nxt is None or not done:
            return
        self.say("Going on at step %s." % nxt, "bold")
        if nxt in ("U3.1", "U4.1", "U5.1", "U5.2") and "U2.2" in done:
            self.rec = {"step": "resume", "values": {}, "answers": [], "runs": []}
            if self.counter("U5.2 interrupted"):
                yes, _ = self.yes_no("The last write started and did not verify. Is the keyboard still plugged in, "
                                     "untouched since then?")
                self.rec = None
                if yes:
                    self.say("Do not unplug the keyboard. Step U5.2 runs again on the same port.", "warn")
                    return
                self.say(self.PARTLY_UPDATE)
                self.say("Then U2.1 and U2.2 come again (catch.sh at power-up), and U3.1 after them.", "bold")
                self.state["counters"].pop("U5.2 interrupted", None)
                self.flag("U2.2 catch only", True)
                self.invalidate(["U2.1", "U2.2", "U3.1", "U4.1", "U5.1"])
                return
            yes, _ = self.yes_no("Was the keyboard unplugged or restarted since step U2.2 put it into download mode?")
            self.rec = None
            if yes:
                self.say("Then U2.1 and U2.2 come again (into download mode), and U3.1 after them.")
                self.invalidate(["U2.1", "U2.2", "U3.1", "U4.1", "U5.1"])
            else:
                self.invalidate(["U5.1"])        # U5.1 asks again
        elif nxt in ("U6.2", "U6.3", "U6.4"):
            self.say("The start-up recorder of U6.1 does not run any more: U6 starts again at U6.1.")
            self.invalidate(["U6.1", "U6.2", "U6.3", "U6.4"])

    def handle_recorded_stop(self):
        st = self.state.get("stop")
        if not st:
            return True
        self.say("")
        self.say("The last run STOPPED at step %s (%s)." % (st["step"], st["time"]), "warn")
        self.say("Why: %s" % st["reason"])
        self.say("What it said: %s" % st["instruction"])
        self.say("The report is %s. Show it to the person helping you before you go on." % self.report_path)
        if self.mode == "restore" and st["step"] not in RESTORE_IDS:
            prompt = ("To start section 7 (back to stock) anyway, type CONTINUE: it clears that STOP (the report keeps "
                      "it), and step %s is not repeated now. Anything else exits: " % st["step"])
        elif self.mode == "restore":
            prompt = "To go on with section 7 (back to stock) from 7.1, type CONTINUE. Anything else exits: "
        else:
            prompt = "To repeat step %s, type CONTINUE. Anything else exits: " % st["step"]
        typed = self.ui.ask(prompt).strip()
        if typed != "CONTINUE":
            self.say("Nothing was run.")
            return False
        st["continued"] = now_iso()
        self.state["stop_history"].append(st)
        self.state["stop"] = None
        self.state["counters"].pop("%s catch tries" % st["step"], None)    # CONTINUE gives catch.sh its tries again
        self.save()
        return True

    def do_stop(self, o, sid):
        self.stop_recorder()
        self.stop_session()
        self.state["stop"] = {"step": sid, "reason": o.reason, "instruction": o.instruction or STOP_DEFAULT,
                              "time": now_iso()}
        self.save()
        self.say("")
        self.say("STOP at step %s." % sid, "warn")
        self.say(o.reason)
        self.say(o.instruction or STOP_DEFAULT, "bold")
        self.say("The next run shows this STOP and repeats step %s only after you type CONTINUE." % sid)
        return EXIT_STOP

    def do_back(self, o, sid):
        self.stop_recorder()
        self.state["back_to_stock"] = {"step": sid, "reason": o.reason, "route": o.route, "time": now_iso()}
        self.save()
        self.say("")
        self.say("BACK TO STOCK (step %s)." % sid, "warn")
        self.say(o.reason)
        if o.instruction:
            self.say(o.instruction)
        return self.offer_restore(o.route)

    def offer_restore(self, route):
        yes, _ = self.yes_no("Start section 7 (back to stock) now? It ends with a write you confirm by typing RESTORE.")
        if yes:
            return self.run_restore(route)
        self.say("Later, run:  tools/hw/first-flash.sh %s--restore" % ("--update " if self.flow == "update" else ""))
        self.stop_session()
        return EXIT_BACK

    def run_main(self):
        self.mode = "main"
        self.load_state()
        if self.flow == "update":
            self.say("Guided update (docs/FIRST-FLASH.md Part 2): flash m80fw %s over the installed m80fw and prove its "
                     "fixes. This flow has run on one keyboard only (its owner's); on yours it is unproven. Read every "
                     "Expect before you press Enter." % self.update_version, "bold")
        else:
            self.say("Guided first flash (docs/FIRST-FLASH.md). Run on one keyboard only (its owner's, to step 6B); on "
                     "yours it is unproven. Read every Expect before you press Enter.", "bold")
            self.say("An m80fw is installed already and you want a newer one on it? Quit (q) and run "
                     "tools/hw/first-flash.sh --update instead.")
        self.say("State: %s   Transcript: %s" % (self.state_path, self.transcript))
        if self.state.get("restored"):
            self.say("The keyboard was restored to stock at %s (section 7). To flash again, run with --from-start."
                     % self.state["restored"])
            return EXIT_OK
        if not self.handle_recorded_stop():
            return EXIT_STOP
        if self.state.get("back_to_stock") and not self.state.get("stop"):
            b = self.state["back_to_stock"]
            self.say("This session's answer at step %s was BACK TO STOCK: %s" % (b["step"], b["reason"]), "warn")
            return self.offer_restore(b.get("route"))
        if self.flow == "update":
            self.resume_checks_update()
        else:
            self.resume_checks()
        while True:
            sid = self.first_unfinished(self.ids(), self.state["done"])
            if sid is None:
                self.say("")
                self.say("All steps of %s are done." % ("Part 2 (U1-U7)" if self.flow == "update" else
                                                        "sections 1-6"), "bold")
                self.state["finished"] = now_iso()
                self.save()
                self.stop_session()
                return EXIT_OK
            o = self.check_image(sid)
            if o == "again":
                continue
            if o is None and self.needs_session(sid) is not None:
                o = self.ensure_session(self.needs_session(sid))
            if o is None:
                o = self.run_step(sid)
            if o.result == STOP:
                return self.do_stop(o, sid)
            if self.interrupt_after:
                raise Interrupted()
            if o.result == BACK:
                return self.do_back(o, sid)
            if o.result == REDO:
                self.invalidate(o.redo)

    # -- section 7 -----------------------------------------------------------------------------------------------------

    def run_restore(self, route=None):
        self.mode = "restore"
        if self.state is None:
            self.load_state()
            self.say("Back to stock (docs/FIRST-FLASH.md section 7). Not confirmed on hardware.", "bold")
            self.say("State: %s   Transcript: %s" % (self.state_path, self.transcript))
            if not self.handle_recorded_stop():
                return EXIT_STOP
        if route is None and self.state.get("back_to_stock"):
            route = self.state["back_to_stock"].get("route")
        self.state["restore_done"] = {}
        self.state["restore_route"] = route
        self.state["restore_tried"] = []
        self.state["restore_f"] = {"lost": 0, "bad": 0, "seen": []}
        self.save()
        while True:
            sid = self.first_unfinished(RESTORE_IDS, self.state["restore_done"])
            if sid is None:
                self.say("")
                self.say("Section 7 is done: the keyboard runs the stock firmware again.", "bold")
                self.state["restored"] = now_iso()
                self.state["back_to_stock"] = None
                self.save()
                self.stop_session()
                return EXIT_OK
            o = self.run_step(sid, "restore_done")
            if o.result == STOP:
                return self.do_stop(o, sid)
            if self.interrupt_after:
                raise Interrupted()
            if o.result == REDO:
                self.invalidate(o.redo, "restore_done")

    # -- section 1 -----------------------------------------------------------------------------------------------------

    def s_1_1(self):
        self.say("IMG=%s\nBAK=%s" % (self.img, self.bak))
        self.press_enter("make the folders")
        for d in (self.backup_dir, self.first_dir):
            os.makedirs(d, exist_ok=True)
        self.values.update(IMG=self.img, BAK=self.bak)
        self.fact("1.1", "IMG", self.img_abs)
        self.fact("1.1", "BAK", self.bak)
        return Outcome(PASS, "folders ready; the guide keeps IMG and BAK for you")

    def s_1_2(self):
        self.press_enter()
        why = self.other_m80d()
        if why:
            return Outcome(STOP, why, "Another m80d is running. STOP. Quit it first, then type CONTINUE next time.")
        return Outcome(PASS, "no m80d runs")

    def s_1_3(self):
        self.press_enter()
        rc, lines = self.run("esptool", ["-m", "esptool", "version"])
        v = next((ln for ln in lines if ln.startswith("esptool v5.")), None)
        if rc != 0 or not v:
            return Outcome(STOP, "No line starting 'esptool v5.' (exit %s)." % rc, STOP_DEFAULT)
        self.fact(self.S("1.3"), "esptool", v.strip())
        return Outcome(PASS, v.strip())

    def s_1_4(self):
        missing = []
        for name, var in (("m80d", "M80D"), ("m80ctl", "M80CTL")):
            p = os.environ.get(var) or os.path.join(self.repo, "host", "target", "release", name)
            if os.path.isfile(p) and os.access(p, os.X_OK):
                self.fact(self.S("1.4"), name, p)
            else:
                missing.append(p)
        if missing:
            self.say("Not found: %s" % ", ".join(missing))
            self.say("Build them once (it takes a while), in the repository folder:", "bold")
            self.say("    " + BUILD_HINT_HOST)
            self.say("Expect: it ends with 'Finished', no 'error'. Then run %s again." % self.command())
            raise Paused("%s: m80d / m80ctl not built" % self.S("1.4"))
        return Outcome(PASS, "release m80d and m80ctl found")

    def s_1_5(self):
        if not os.path.isfile(self.img_abs):
            self.say("Not found: %s" % self.img_abs)
            self.say("Build it: start Docker Desktop, then in the repository folder run:", "bold")
            self.say("    " + BUILD_HINT_FW)
            self.say("It takes several minutes and ends with 'Project build complete'. Ignore its hint to run "
                     "'idf.py flash'. Never run that. Then run %s again." % self.command())
            raise Paused("%s: image not built" % self.S("1.5"))
        self.fact(self.S("1.5"), "image", self.img_abs)
        return Outcome(PASS, "image found")

    def s_1_6(self):
        self.press_enter()
        rc, lines = self.run("preflight.sh", [])
        sha = next((ln[len(mk("sha_line")):].strip() for ln in lines if ln.startswith(mk("sha_line"))), None)
        short = next((ln[len(mk("short_line")):].strip() for ln in lines if ln.startswith(mk("short_line"))), None)
        build = next((ln[len(mk("build_line")):].strip() for ln in lines if ln.startswith(mk("build_line"))), None)
        ok = any(ln.startswith(mk("preflight_ok")) for ln in lines)
        if any(ln.startswith(mk("preflight_no")) for ln in lines) or rc != 0 or not ok:
            return Outcome(STOP, "PREFLIGHT did not say OK TO FLASH (exit %s). The STOP lines above say why." % rc,
                           STOP_DEFAULT)
        if not (sha and re.fullmatch(r"[0-9a-f]{64}", sha) and short and build):
            return Outcome(STOP, "The guide could not read the SHA-256, short form or build id.", STOP_DEFAULT)
        if not build.endswith("-hw"):
            return Outcome(STOP, "The build id %s does not end with -hw." % build, STOP_DEFAULT)
        try:
            mine = file_sha256(self.img_abs)
        except OSError as e:
            mine = "unreadable (%s)" % e.strerror
        if mine != sha:
            return Outcome(STOP, "preflight checked an image whose SHA-256 is not that of %s (%s)." % (self.img, mine),
                           STOP_DEFAULT)
        self.values.update(SHA=sha[:8], SHA256=sha, SHORT=short, BUILD=build)
        version = next((r[2].split()[-1] for r in Table(lines).rows if r[1] == mk("pf_version")), None)
        if version:
            self.values["VERSION"] = version
        for k, v in (("SHA", sha[:8]), ("image SHA-256", sha), ("short form", short), ("build id", build),
                     ("version", version or "not shown")):
            self.fact(self.S("1.6"), k, v)
        self.say("The guide keeps SHA=%s for step %s. Write down the short form too: %s" % (
            sha[:8], self.S("3.2"), short), "bold")
        if version:
            self.say("The image is m80fw %s." % version, "bold")
        return Outcome(PASS, "OK TO FLASH; SHA=%s, build id %s" % (sha[:8], build))

    def command(self):
        return "tools/hw/first-flash.sh" + (" --update" if self.flow == "update" else "")

    # -- Part 2, U1: before you start (the first flash's 1.2-1.6 as they are, plus the backup check) -------------------

    def s_U1_1(self):
        self.say("IMG=%s\nBAK=%s\nThis update's folder: %s" % (self.img, self.bak, self.first_dir))
        self.say("The first flash's folder ~/m80-first and the backup in ~/m80-backup are only read, never written.")
        self.press_enter("make the folder")
        os.makedirs(self.first_dir, exist_ok=True)
        self.values.update(IMG=self.img, BAK=self.bak)
        self.fact("U1.1", "IMG", self.img_abs)
        self.fact("U1.1", "BAK", self.bak)
        self.fact("U1.1", "folder", self.first_dir)
        return Outcome(PASS, "folder ready; the guide keeps IMG and BAK for you")

    def backup_problem(self):
        """None if the stock backup is there and intact (its SHA-256 is the one its .json records), else why not."""
        missing = self.backup_files()
        if missing:
            return "missing: %s" % ", ".join(missing)
        try:
            meta = json.load(open(self.bak + ".json", encoding="utf-8"))
        except (OSError, ValueError) as e:
            return "%s.json cannot be read (%s)" % (self.bak, e)
        try:
            have = file_sha256(self.bak)
        except OSError as e:
            return "%s cannot be read (%s)" % (self.bak, e.strerror)
        if have != meta.get("sha256"):
            return "its SHA-256 (%s...) is not the one its .json records (%s...)" % (have[:16],
                                                                                     str(meta.get("sha256"))[:16])
        return None

    def s_U1_7(self):
        self.say("Backup: %s (+ .json). This flow never takes a backup and never writes these files." % self.bak)
        why = self.backup_problem()
        if why:
            return Outcome(STOP, "The stock backup is not usable: %s." % why, NO_BACKUP)
        meta = json.load(open(self.bak + ".json", encoding="utf-8"))
        self.fact("U1.7", "backup", "%s, %s, MAC %s, sha256 %s..." % (self.bak, meta.get("date", "date ?"),
                                                                       meta.get("mac"), str(meta.get("sha256"))[:16]))
        return Outcome(PASS, "the backup is there and intact")

    # -- section 2 -----------------------------------------------------------------------------------------------------

    def s_2_1(self):
        for attempt in (1, 2):
            self.say("On the keyboard: Settings -> Enter Flash Mode -> Confirm.", "bold")
            self.press_enter("go on once you have done it")
            yes, _ = self.yes_no("Did the keyboard restart and show its normal screen?")
            if yes:
                return Outcome(PASS, "restarted into its update mode")
            if attempt == 1:
                self.say("Try once more.")
        return Outcome(STOP, "The keyboard did not restart and show its normal screen after Enter Flash Mode (twice).",
                       "Nothing was changed. " + STOP_DEFAULT)

    def ports(self, sid):
        """ports.sh; returns (port or None, problem or None)."""
        rc, lines = self.run("ports.sh", [])
        marked = [ln for ln in lines if mk("console_mark") in ln]
        last = next((ln for ln in reversed(lines) if ln.strip()), "")
        if any(mk("many_consoles") in ln for ln in lines):
            return None, "many"
        if any(mk("no_console") in ln for ln in lines):
            return None, "none"
        m = re.fullmatch(r"PORT=(/dev/\S+)", last.strip())
        if rc != 0 or len(marked) != 1 or not m:
            return None, "unreadable"
        self.values["PORT"] = m.group(1)
        self.fact(sid, "PORT", m.group(1))
        return m.group(1), None

    def s_2_2(self):
        self.press_enter()
        port, problem = self.ports("2.2")
        if port:
            return Outcome(PASS, "PORT=%s" % port)
        if problem == "none":
            if self.counter("2.2 no console", 1) >= 3:
                return Outcome(STOP, "No USB console, three times.", STOP_DEFAULT)
            return Outcome(REDO, "No USB console: step 2.1 comes again.", redo=["2.1"])
        if problem == "many":
            return Outcome(STOP, "More than one USB console is connected.", STOP_DEFAULT)
        return Outcome(STOP, "The guide could not read a single PORT= line.", STOP_DEFAULT)

    def info(self, sid, expect):
        """info.sh $PORT; returns the list of expected lines that were missing ([] = all there)."""
        rc, lines = self.run("info.sh", [self.values["PORT"]])
        missing = []
        for name, rx in expect:
            ln = next((x for x in lines if re.search(rx, x)), None)
            if ln is None:
                missing.append(name)
            else:
                self.fact(sid, name, ln.split(":", 1)[1].strip())
        if rc != 0 or any(ln.startswith((mk("refused"), mk("failed"))) for ln in lines):
            missing.append("exit %s" % rc)
        return missing

    def s_2_3(self):
        self.press_enter()
        missing = self.info("2.3", INFO_STOCK)
        if missing:
            return Outcome(STOP, "Not as expected: %s." % ", ".join(missing),
                           "Nothing was changed. Unplugging and plugging in brings the stock screen back. "
                           + STOP_DEFAULT)
        self.say("From now on the screen may freeze or go dark. That is expected: the chip waits in download mode.",
                 "bold")
        return Outcome(PASS, "the stock keyboard as expected")

    def backup_files(self):
        return [p for p in (self.bak, self.bak + ".json") if not os.path.isfile(p)]

    def s_2_4(self):
        self.say("Port: %s   Backup file: %s" % (self.values["PORT"], self.bak))
        self.press_enter()
        rc, lines = self.run("backup.sh", [self.values["PORT"], self.bak])
        text = "\n".join(lines)
        passes = [ln.split(":", 1)[1].strip() for ln in lines if ln.startswith(mk("sha_pass"))]
        if rc == 0 and any(ln.startswith(mk("backup_written")) for ln in lines):
            if len(passes) != 2 or passes[0] != passes[1]:
                return Outcome(STOP, "'backup written' without two equal 'sha256 pass' lines.", STOP_DEFAULT)
            self.fact("2.4", "backup sha256", passes[0])
            self.add_log(self.bak)
            self.add_log(self.bak + ".json")
            return Outcome(PASS, "backup written (sha256 %s...)" % passes[0][:16])
        if mk("backup_exists") in text:
            missing = self.backup_files()
            if missing:
                return Outcome(STOP, "A backup from an earlier try is there, but %s is missing." % " and ".join(
                    missing), "Do not delete or move anything. " + STOP_DEFAULT)
            self.fact("2.4", "backup", "from an earlier try (already exists)")
            self.add_log(self.bak)
            self.add_log(self.bak + ".json")
            return Outcome(GO_ON, "a finished backup from an earlier try is there; step 3.2 checks it against the "
                                  "keyboard again")
        if any(ln.startswith((mk("refused"), mk("failed"))) for ln in lines):
            if self.counter("2.4 failed", 1) >= 2:
                return Outcome(STOP, "The backup failed twice. Nothing was written.", STOP_DEFAULT)
            self.say("Nothing was written. Do 2.1-2.4 once more:", "bold")
            self.unplug_replug()
            return Outcome(REDO, "backup refused or failed once; 2.1-2.4 come again", redo=["2.1", "2.2", "2.3"])
        return Outcome(STOP, "The guide could not read the backup's result (exit %s)." % rc, STOP_DEFAULT)

    def unplug_replug(self, wait=5):
        self.say("Unplug the keyboard now.", "bold")
        self.press_enter("go on once it is unplugged")
        self.ui.countdown(wait, "Wait %d seconds" % wait, self.scale)
        self.say("Hands off the screen.", "bold")
        self.say("Plug the keyboard in now.", "bold")
        self.press_enter("go on once it is plugged in")

    def s_2_5(self):
        missing = self.backup_files()
        if missing:
            return Outcome(STOP, "Backup file missing: %s" % ", ".join(missing), STOP_DEFAULT)
        self.say("Copy both files to a second place (USB stick or cloud folder):", "bold")
        self.say("  %s\n  %s" % (self.bak, self.bak + ".json"))
        self.say("Never put them in the repository folder or in git. Never edit them.")
        while True:
            yes, _ = self.yes_no("Are both files copied to a second place now?")
            if yes:
                return Outcome(PASS, "backup copied")
            self.say("Copy them now. The guide waits.")

    # -- section 3 -----------------------------------------------------------------------------------------------------

    def s_3_1(self):
        yes, _ = self.yes_no("Was the keyboard unplugged (or restarted) since step 2.4, the backup?")
        if yes:
            self.say("Then steps 2.1, 2.2 and 2.3 come again before the write.", "bold")
            self.invalidate(["2.1", "2.2", "2.3"])
            return Outcome(PASS, "it was unplugged: 2.1-2.3 again first")
        return Outcome(PASS, "not unplugged since the backup")

    def s_3_2(self):
        missing = self.backup_files()
        if missing:
            return Outcome(STOP, "Backup file missing: %s" % ", ".join(missing), STOP_DEFAULT)
        try:
            meta = json.load(open(self.bak + ".json", encoding="utf-8"))
        except (OSError, ValueError):
            meta = {}
        v = self.values
        tries = self.counter(self.S("3.2") + " interrupted")
        if tries:
            self.say("The last write was interrupted. Do not unplug. This runs the same command once more.", "warn")
        self.say("")
        self.say("THIS STEP WRITES TO THE KEYBOARD.", "warn")
        self.say("  What:     the m80fw app, into the app slot at 0x10000 only (bootloader and partition table are "
                 "not touched)")
        self.say("  From:     %s" % self.img_abs)
        self.say("  To port:  %s" % v["PORT"])
        self.say("  SHA-256:  %s   (it starts with %s)" % (v["SHORT"], v["SHA"]))
        self.say("  Build id: %s" % v["BUILD"])
        self.say("  Backup:   %s (+ .json, %s, sha256 %s...)" % (self.bak, meta.get("date", "date ?"),
                                                                  str(meta.get("sha256", "?"))[:16]))
        if self.flow == "update":
            self.say("  If it goes wrong, the guide goes back to U2.2 (catch.sh) and writes the app again; back to "
                     "stock stays available: '%s --restore'." % self.command())
        else:
            self.say("  If it goes wrong, '%s --restore' writes that backup back." % self.command())
        self.say("  While it says WRITING: do not unplug the keyboard. Ctrl-C does not stop it.")
        if not self.gate(v["SHA"], "To write, type the 8 characters %s and press Enter. Anything else cancels: "
                         % v["SHA"]):
            raise Paused("%s cancelled at the write gate" % self.S("3.2"))
        args = [v["PORT"], self.img, "--backup", self.bak, "--yes-flash", "--expect-sha256", v["SHA"]]
        rc, lines = self.run("flash-app.sh", args, shield=True)
        return self.judge_flash(rc, lines, tries)

    def judge_flash(self, rc, lines, tries):
        """3.2 / U5.2: what this write attempt actually did -- written and verified; started writing and did not verify
        (the app slot is partly written); or nothing written (refused or failed before WRITING) -- decides the way on."""
        text = "\n".join(lines)
        wrote = any(ln.startswith(mk("writing")) for ln in lines)
        img = next((ln for ln in lines if ln.startswith(mk("image_line"))), "")
        dev = next((ln for ln in lines if ln.startswith(mk("device_line"))), "")
        if img:
            self.fact(self.S("3.2"), "image", img[len(mk("image_line")):])
        if dev:
            self.fact(self.S("3.2"), "device", dev[len(mk("device_line")):])
        refused = any(ln.startswith(mk("refused")) for ln in lines)
        failed = any(ln.startswith(mk("failed")) for ln in lines)
        broke = any(ln.startswith((mk("write_interrupted"), mk("verify_failed"))) for ln in lines) or \
            (wrote and (refused or failed))
        if rc == 0 and any(ln.startswith(mk("flash_ok")) for ln in lines):
            v = self.values
            if ("sha256 %s" % v["SHA256"]) not in img or ("build id %s" % v["BUILD"].rsplit("-", 1)[0]) not in img:
                return Outcome(STOP, "Written, but the image line does not show the SHA-256 and build id of step %s."
                               % self.S("1.6"),
                               "Do not unplug. " + STOP_DEFAULT)
            self.flag("flashed", now_iso())
            self.flag("app slot partly written", False)
            self.state["counters"].pop(self.S("3.2") + " interrupted", None)
            return Outcome(PASS, "app written and verified by read-back")
        if refused and mk("sha_mismatch") in text and not wrote:
            return Outcome(REDO, "the image changed after %s: %s runs again, then %s" % (
                self.S("1.6"), self.S("1.6"), self.S("3.2")), redo=[self.S("1.6"), self.S("3.1")])
        if broke:
            self.flag("app slot partly written", True)
        if self.flow == "update":
            return self.judge_flash_update(rc, text, wrote, refused, failed, broke)
        partly = bool(self.flag("app slot partly written"))
        if broke:
            if tries >= 1:
                return Outcome(BACK, "The write started and did not verify, twice (WRITE INTERRUPTED, VERIFY FAILED or "
                               "an error after WRITING).", self.PARTLY_FIRST, route="f")
            self.counter(self.S("3.2") + " interrupted", 1)
            return Outcome(REPEAT, "the write started and did not verify: do not unplug; the same command runs once "
                                   "more")
        if (refused or failed) and partly:
            return Outcome(BACK, "%s before WRITING: nothing was written in this try, but the app slot is still partly "
                           "written from the earlier try." % ("REFUSED" if refused else "FAILED"), self.PARTLY_FIRST,
                           route="f")
        if refused:
            return Outcome(STOP, "REFUSED: nothing was written.",
                           "Unplugging and plugging in brings the stock screen back. " + STOP_DEFAULT)
        if failed:
            return Outcome(STOP, "FAILED before WRITING: nothing was written.",
                           "Unplugging and plugging in brings the stock screen back. " + STOP_DEFAULT)
        return Outcome(STOP, "The guide could not read the result (exit %s)." % rc, "Do not unplug. " + STOP_DEFAULT)

    PARTLY_FIRST = ("The app slot is partly written, so the stock firmware will not start; the bootloader and partition "
                    "table were not touched (an app write never touches them), so the chip's ROM still shows its USB "
                    "console at every power-up. Back to stock: section 7, route f (catch.sh) gets the downloader at "
                    "power-up; the restore rewrites only the regions that differ from the backup.")
    PARTLY_UPDATE = ("The app slot is partly written: m80fw will not start until a write succeeds, and that is "
                     "expected. An app write never touches the bootloader (0x2000) or the partition table (0x8000), so "
                     "the chip's ROM still shows its USB console at every power-up and catch.sh still gets it into the "
                     "downloader.")

    def judge_flash_update(self, rc, text, wrote, refused, failed, broke):
        """U5.2. A write that started and did not verify: once more on the same port (do not unplug); a second time, or
        a port that is not the console any more, or a failure before WRITING: back to U2.2 (replug, catch.sh), then the
        write again. A refusal for any other reason (the device is not the backup's, its boot region differs, the
        image): STOP, nothing written."""
        partly = bool(self.flag("app slot partly written"))
        key = "U5.2 interrupted"
        if broke and not self.counter(key):
            self.counter(key, 1)
            self.say("Do not unplug: the same write runs once more on the same port. If the port has gone by then (the "
                     "next try says REFUSED, not the console), the guide goes back to U2.2: %s" % self.PARTLY_UPDATE,
                     "bold")
            return Outcome(REPEAT, "the write started and did not verify: do not unplug; the same write runs once more")
        if broke:
            return self.back_to_u22("The write started and did not verify, twice.", True)
        port_lost = mk("port_gone") in text or mk("port_not_console") in text
        if port_lost or (failed and not refused):
            return self.back_to_u22("Nothing was written in this try: %s." % (
                "the port is not the chip's USB console any more (the chip left the downloader; the name may be the "
                "link port's now)" if port_lost else "the flashing tool could not reach the chip on %s"
                % self.values.get("PORT")), partly)
        state = self.PARTLY_UPDATE if partly else (
            "Nothing changed on the keyboard: unplugging and plugging in starts the installed m80fw %s again."
            % (self.fact_of("U3.1", "installed version") or "(U3.1 showed which)"))
        if refused:
            self.state["counters"].pop(key, None)
            return Outcome(STOP, "REFUSED: nothing was written in this try.", state + " The REFUSED line above says "
                           "why. If the image or the backup is the cause, fix it and begin the update again with %s "
                           "--from-start (the backup and the logs are kept). Keep the report." % self.command())
        return Outcome(STOP, "The guide could not read the result (exit %s)." % rc, state + " " + STOP_DEFAULT)

    def back_to_u22(self, why, partly):
        """U5.2 -> U2.1/U2.2 again: the chip into the downloader afresh (a replug, catch.sh), then U3.1, U4.1, the write.
        Twice at most in one session; then STOP."""
        self.state["counters"].pop("U5.2 interrupted", None)
        n = self.counter("U5.2 back to U2.2", 1)
        state = self.PARTLY_UPDATE if partly else "Nothing changed on the keyboard."
        if n > 2:
            return Outcome(STOP, why + " (The guide has gone back to U2.2 for the write twice already.)", state +
                           " Keep the report. Back to stock stays possible: %s --restore (route f, catch.sh; it rewrites "
                           "only the regions that differ from the backup). To begin the update again: %s --from-start."
                           % (self.command(), self.command()))
        self.say(why, "warn")
        self.say(state)
        self.say("Next: U2.1 and U2.2 again. Unplug and plug the keyboard in when catch.sh asks: it gets the chip into "
                 "the downloader at power-up. Then U3.1 and U4.1, and the write again with its gate. (Back to stock "
                 "instead: %s --restore.)" % self.command(), "bold")
        if partly:
            self.flag("U2.2 catch only", True)    # with the app slot half written there is no m80fw to ask for flash mode
        return Outcome(REDO, why + " Back to U2.2 (replug, catch.sh), then the write again.",
                       redo=["U2.1", "U2.2", "U3.1", "U4.1", "U5.1"])

    def s_3_3(self):
        self.say("Do not unplug yet. %s tells you when." % ("U6" if self.flow == "update" else "Section 4"), "bold")
        self.press_enter("go on to %s" % ("U6" if self.flow == "update" else "section 4"))
        return Outcome(PASS, "")

    # -- section 4 -----------------------------------------------------------------------------------------------------

    def recorder_ready(self, proc, timeout=60):
        """Wait for bootlog's own prompt that shows it is waiting (hw_bootlog.record). Returns 'present' (a console is
        on the bus: it asks for an unplug), 'waiting' (it waits for a console to appear) or None."""
        hit = proc.wait_line([mk("bl_unplug"), mk("bl_waiting")], self.w(timeout))
        if not hit:
            return None
        return "present" if proc.find([mk("bl_present")]) else "waiting"

    def s_4_1(self):
        self.stop_recorder()
        args = [PORT_GLOB, os.path.join(self.first_dir, "boot1.log"), "--image", self.img]
        self.press_enter()
        proc = self.start_bg("bootlog.sh", args)
        self.add_log(args[1])
        ready = self.recorder_ready(proc)
        if ready is None:
            self.stop_recorder()
            return Outcome(STOP, "The recorder did not get ready.", STOP_DEFAULT)
        self.flag(self.S("4.1") + " console present", ready == "present")
        if ready == "present":
            return Outcome(PASS, "the recorder waits for the unplug")
        return Outcome(GO_ON, "the recorder saw no USB console on the bus (expected one after the write); it waits "
                              "for the keyboard to appear")

    def s_4_2(self):
        proc = self.recorder
        if proc is None:
            return Outcome(REDO, "the recorder is not running: %s again" % self.S("4.1"), redo=[self.S("4.1")])
        self.ui.hold()                            # its 'Plug the keyboard in now' shows after the 5 s wait
        try:
            self.say("Unplug the keyboard now. Wait for the guide to say plug in.", "bold")
            if self.flag(self.S("4.1") + " console present"):
                self.say("(Waiting until the recorder sees it gone...)")
                if not proc.wait_line([mk("bl_gone")], self.w(300)):
                    self.ui.release()
                    rc, _ = self.finish_bg(proc, 10, "The recorder ended:")
                    return Outcome(STOP, "The recorder did not see the keyboard go away.", STOP_DEFAULT)
            else:
                self.press_enter("go on once it is unplugged")
            self.ui.countdown(5, "Wait 5 seconds", self.scale)
        finally:
            self.ui.release()
        self.say("Hands off the screen.", "bold")
        self.say("Plug the keyboard in now.", "bold")
        self.flag("plugged", time.time())
        hit = proc.wait_line([mk("bl_appeared")], self.w(300))
        if hit:
            line = proc.lines[hit[0]]
            self.fact(self.S("4.2"), "console", line.split(":", 1)[1].strip())
            return Outcome(PASS, "the recorder says Console appeared")
        return Outcome(GO_ON, "the recorder did not say 'Console appeared'; its table in %s tells more" % self.S("4.4"))

    SCREEN_43 = [("home", "the m80fw home screen"),
                 ("finger", "SAFE MODE: A finger was on the screen (nobody touched it)"),
                 ("unfinished", "SAFE MODE: did not finish"),
                 ("panel", "SAFE MODE: M-Panel removed"),
                 ("dark", "dark"),
                 ("other", "something else")]

    def screen_43(self, question, key_name="answer"):
        key, note = self.menu(question, self.SCREEN_43, need_note=("other",))
        self.fact(self.S("4.3"), key_name, dict(self.SCREEN_43)[key] + (" (%s)" % note if note else ""))
        return key

    def finger_rule(self):
        """4.3: SAFE MODE with a finger nobody put there -> tap Start normally; the next time it happens -> STOP."""
        if self.counter("unexpected finger safe mode", 1) >= 2:
            return Outcome(STOP, "SAFE MODE 'A finger was on the screen' again although nobody touched it.",
                           STOP_DEFAULT)
        self.say("Tap 'Start normally' on the screen.", "bold")
        yes, _ = self.yes_no("Did the home screen come?")
        if not yes:
            return Outcome(STOP, "After Start normally the home screen did not come.", STOP_DEFAULT)
        return Outcome(GO_ON, "SAFE MODE (finger) although nobody touched it; Start normally gave the home screen")

    def s_4_3(self):
        self.ui.countdown(30, "Watch the screen. The m80fw home screen should appear within 30 seconds", self.scale,
                          skippable=True)
        key = self.screen_43("What is on the screen?")
        if key == "home":
            return Outcome(PASS, "the m80fw home screen")
        if key == "finger":
            return self.finger_rule()
        if key == "unfinished":
            self.stop_recorder()
            return Outcome(STOP, "SAFE MODE: did not finish.", STOP_DEFAULT)
        if key == "panel":
            self.stop_recorder()
            return Outcome(STOP, "SAFE MODE: M-Panel removed.", "Never remove the M-Panel. " + STOP_DEFAULT)
        if key == "dark":
            self.flag("dark at " + self.S("4.3"), True)
            return Outcome(GO_ON, "dark screen: wait for 4.4")
        self.stop_recorder()
        return Outcome(STOP, "Something else on the screen.", STOP_DEFAULT)

    def table_facts(self, sid, table, names=None):
        for lv, name, val in table.rows:
            if names is None or name in names:
                self.fact(sid, name, row_text((lv, val)))
        for n in table.nexts:
            if mk("forget_key") in n and n not in self.state["nexts"]:
                self.state["nexts"].append(n)
        if table.result:
            self.fact(sid, "RESULT", table.result)
        notes = ["%s %s: %s" % r for r in table.levels("WARN", "NOTE")]
        if notes:
            self.fact(sid, "WARN/NOTE lines", notes)

    def s_4_4(self):
        proc = self.recorder
        if proc is None:
            return Outcome(REDO, "the recorder is not running: again from %s" % self.S("4.1"),
                           redo=[self.S("4.1"), self.S("4.2"), self.S("4.3")])
        rc, lines = self.finish_bg(proc, 400, "Waiting for the recorder to finish (15-30 seconds after plugging in)...")
        t = Table(lines)
        self.table_facts(self.S("4.4"), t)
        if t.verdict == "STOP" or rc not in (0,):
            b = t.row("build id")
            extra = " (build id STOP: a different build runs than the one you checked.)" if b and b[0] == "STOP" else ""
            return Outcome(STOP, "The recorder said RESULT: STOP (exit %s).%s" % (rc, extra), STOP_DEFAULT)
        if t.verdict is None:
            return Outcome(STOP, "The guide could not read the recorder's RESULT line.", STOP_DEFAULT)
        if self.flag("dark at " + self.S("4.3")):
            o = self.dark_rule()
            if o is not None:
                return o
        if t.verdict == "WARN":
            return Outcome(GO_ON, "WARN lines: report them")
        return Outcome(PASS, "RESULT: SAFE TO CONTINUE.")

    def dark_rule(self):
        plugged = self.flag("plugged") or time.time()
        left = max(0, int(120 - (time.time() - plugged) / (self.scale or 1)))
        if left:
            self.ui.countdown(left, "The screen was dark. Wait until 2 minutes after plugging in, then look again",
                              self.scale)
        key = self.screen_43("What is on the screen now?", "answer after 2 minutes")
        if key == "dark":
            return Outcome(BACK, "The screen is still dark 2 minutes after plugging in.",
                           "Section 7 starts at 7.1 d.", route="d")
        if key == "home":
            return Outcome(GO_ON, "dark at first; the home screen after waiting")
        if key == "finger":
            return self.finger_rule()
        return Outcome(STOP, "After waiting: %s." % dict(self.SCREEN_43)[key], STOP_DEFAULT)

    def s_4_5(self):
        self.say("Tap and swipe on the home screen.", "bold")
        yes, note = self.yes_no("Does it react to tap and swipe?")
        self.fact(self.S("4.5"), "answer", "reacts" if yes else "does not react")
        if yes:
            return Outcome(PASS, "touch works")
        return Outcome(GO_ON, "no reaction to touch (noted); safe mode can still be reached over the link (6A)")

    # -- section 5 -----------------------------------------------------------------------------------------------------

    def s_5_1(self):
        self.say("It runs until the guide ends; the guide stops it then. Its log: %s" % self.session_log)
        self.press_enter()
        if self.session_alive():
            self.stop_session()
        o = self.start_session()
        if o:
            return o
        start = self.session_start
        linked = self.wait_linked(start, 30)
        text = self.log_text(start)
        home = next((ln for ln in text.splitlines() if ln.startswith(mk("session_home"))), None)
        if home:
            self.fact(self.S("5.1"), "+ HOME", home.split()[1] if len(home.split()) > 1 else home)
        if not self.session_alive() and not linked:
            return self.session_died()
        if not linked:
            self.say("No 'linked' after 30 seconds. Asking m80d which ports it sees:")
            self.run("ctl.sh", ["devices"])
            self.stop_session()
            return Outcome(STOP, "No 'linked' line with 'fw=m80fw' within 30 seconds.",
                           "STOP. Send both outputs (the m80d log and 'ctl.sh devices'); the report lists them.")
        self.link_mark = start
        self.fact(self.S("5.1"), "linked", linked.strip())
        self.say("m80d also prints the keyboard's own log (lines marked 'device') into %s. That is expected."
                 % self.session_log)
        return Outcome(PASS, "linked, fw=m80fw")

    def s_5_2(self):
        self.press_enter()
        rc, lines = self.run("ctl.sh", ["status"])
        link = next((ln for ln in lines if re.match(r"^link\s", ln)), "")
        dev = next((ln for ln in lines if re.match(r"^device\s", ln)), "")
        self.fact(self.S("5.2"), "link", link.strip())
        self.fact(self.S("5.2"), "device", dev.strip())
        app = self.fw_app()
        if rc != 0 or not re.match(r"^link\s+linked\b", link) or not re.match(r"^device\s+%s\b" % re.escape(app), dev):
            return Outcome(STOP, "Not linked, or the device line does not start with %s." % app, STOP_DEFAULT)
        return Outcome(PASS, "linked to %s" % app)

    def s_5_3(self):
        self.say("It starts recording the keyboard's log through m80d and says 'Unplug the keyboard now'. Unplug it.")
        self.say("When it says 'Unplugged. Wait 5 seconds, then plug it in again', wait 5 seconds and plug it in "
                 "(hands off the screen). Then leave the keyboard alone for the minute it takes.")
        self.press_enter()
        self.link_mark = self.log_size()
        asked = {"done": False}

        def watch(proc, seen):
            if not asked["done"] and proc.find([mk("fb_plug")]) and not proc.find([mk("fb_unplug")]):
                asked["done"] = True
                yes, _ = self.yes_no("The check says 'Plug the keyboard in now': m80d was not linked. Was the keyboard "
                                     "plugged in all along?")
                if yes:
                    asked["stop"] = True
                    proc.stop(first=signal.SIGINT, grace=10)
                else:
                    self.say("Plug it in now. Hands off the screen.", "bold")
            return seen
        args = ["--replug", "--bootlog", os.path.join(self.first_dir, "boot1.log")]
        rc, lines = self.run("firstboot-check.sh", args, watch=watch)
        if asked.get("stop"):
            return Outcome(STOP, "m80d was not linked although the keyboard was plugged in all along.",
                           "STOP and send the output.")
        t = Table(lines)
        self.table_facts(self.S("5.3"), t)
        bc = t.row("boot count")
        if bc and bc[0] == "??" and mk("fb_too_early") in "\n".join(lines):
            if self.counter(self.S("5.3") + " too early", 1) >= 3:
                return Outcome(STOP, "boot count still ?? (Too early) after three runs.", STOP_DEFAULT)
            self.say("boot count shows ?? with 'Too early': the same command runs again. The keyboard keeps running; "
                     "that is fine.")
            return Outcome(REPEAT, "Too early: the same command again")
        if t.verdict == "STOP" or rc != 0:
            return Outcome(STOP, "The check said RESULT: STOP (exit %s)." % rc, STOP_DEFAULT)
        if t.verdict is None:
            return Outcome(STOP, "The guide could not read the check's RESULT line.", STOP_DEFAULT)
        if t.verdict == "WARN" or t.levels("NOTE"):
            return Outcome(GO_ON, "WARN or NOTE lines: report them")
        return Outcome(PASS, "RESULT: SAFE TO CONTINUE.")

    def recorder_with_command(self, sid, log, extra, ctl_args, look):
        """Window 2 (the recorder) and window 3 (a command): start bootlog, wait until it is ready, run the command.
        Returns (Outcome or None, recorder)."""
        args = [PORT_GLOB, os.path.join(self.first_dir, log)] + extra
        self.stop_recorder()
        proc = self.start_bg("bootlog.sh", args)
        self.add_log(args[1])
        ready = self.recorder_ready(proc, 30)
        if ready != "waiting":
            self.stop_recorder()
            return Outcome(STOP, "The recorder did not get ready to record the restart (%s)." % (
                "it found a USB console on the bus already" if ready == "present" else "no ready line"),
                STOP_DEFAULT), None
        self.say("(The recorder says 'Plug the keyboard in now'. The keyboard is plugged in already: leave it. The "
                 "guide restarts it now.)")
        self.link_mark = self.log_size()
        self.t_cmd = time.time()                  # for the update flow's timings (console, m80d's "link lost")
        rc, _ = self.run("ctl.sh", ctl_args)
        if rc != 0:
            self.stop_recorder()
            return Outcome(STOP, "'ctl.sh %s' failed (exit %s)." % (" ".join(ctl_args), rc), STOP_DEFAULT), None
        self.ui.countdown(look, "Watch the screen", self.scale, skippable=True)
        return None, proc

    def s_5_4(self):
        self.press_enter()
        o, proc = self.recorder_with_command("5.4", "boot2.log", ["--restart"], ["reboot"], 30)
        if o:
            return o
        self.say("Expect: the screen went dark briefly and drew the home screen again within 30 seconds.")
        key, note = self.menu("What is on the screen?", [("home", "the home screen again"), ("dark", "still dark"),
                                                          ("other", "something else")], need_note=("other",))
        self.fact("5.4", "answer", {"home": "home screen again", "dark": "stays dark", "other": "other"}[key]
                  + (" (%s)" % note if note else ""))
        if key != "home":
            self.stop_recorder()
            return Outcome(STOP, "After the restart: %s." % ("the screen stays dark" if key == "dark" else note),
                           STOP_DEFAULT)
        rc, lines = self.finish_bg(proc, 90, "Waiting for the recorder's table...")
        t = Table(lines)
        self.table_facts("5.4", t)
        if t.verdict == "STOP" or rc != 0:
            return Outcome(STOP, "The recorder said RESULT: STOP (exit %s)." % rc, STOP_DEFAULT)
        if t.verdict is None:
            return Outcome(STOP, "The guide could not read the recorder's RESULT line.", STOP_DEFAULT)
        cons = t.row(mk("row_restart"))
        if cons is not None and not console_came_back(cons[1]):
            return Outcome(GO_ON, "the console did not come back after the restart (%s): report it; the safe-mode tests "
                                  "in 6 show whether safe mode has it" % cons[1])
        armed = t.row("M-Panel trigger armed")
        if armed is None or not armed[1].startswith("yes"):
            return Outcome(GO_ON, "M-Panel trigger armed: %s (report it)" % (armed[1] if armed else "not seen"))
        if t.verdict == "WARN":
            return Outcome(GO_ON, "WARN lines: report them")
        return Outcome(PASS, "home screen after the restart; the console came back; armed: yes")

    def s_5_5(self):
        self.press_enter("read the setting")
        rc, lines = self.run("ctl.sh", ["get", "dbg.panel_sleep"])
        got = next((ln.strip() for ln in lines if ln.startswith("dbg.panel_sleep = ")), None)
        self.fact(self.S("5.5"), "dbg.panel_sleep", got or "not read (exit %s)" % rc)
        note = ""
        if got != 'dbg.panel_sleep = {"on":false}':
            note = "dbg.panel_sleep was not {\"on\":false}: %s" % (got or "no value")
            self.say("Not the expected value (noted).")
        self.say("Next the display turns off. Expect: the screen goes dark within a second.")
        self.press_enter("turn the display off")
        rc, lines = self.run("ctl.sh", ["power", "override", "sleep"])
        if rc != 0:
            if "power" in "\n".join(lines).lower():
                return Outcome(SKIPPED, "an error about 'power': this step is skipped, as the checklist says")
            return Outcome(STOP, "'ctl.sh power override sleep' failed (exit %s)." % rc, STOP_DEFAULT)
        dark, _ = self.yes_no("Did the screen go dark within a second?")
        self.say("Touch the screen.", "bold")
        key, n2 = self.menu("What is on the screen now?", [("same", "the same picture, back at once"),
                                                            ("bad", "garbled or missing")])
        self.fact(self.S("5.5"), "answer", "dark: %s; after the touch: %s" % ("yes" if dark else "no",
                                                                      "same picture" if key == "same" else "garbled "
                                                                      "or missing"))
        if key == "bad":
            return Outcome(STOP, "The picture was garbled or missing after the touch.", STOP_DEFAULT)
        if not dark:
            note = (note + "; " if note else "") + "the screen did not go dark"
        return Outcome(GO_ON if note else PASS, note or "display off and wake work")

    def s_5_6(self):
        asks = list(self.state["nexts"])
        if not asks:
            return Outcome(SKIPPED, "no table said NEXT: ... dbg.safemode_panel ...")
        self.say("A table asked for it:")
        for n in asks:
            self.say("  " + n)
        self.say("")
        self.say("THIS STEP WRITES ONE STORED SETTING ON THE KEYBOARD: it forgets the stored M-Panel id "
                 "(dbg.safemode_panel). No firmware is written.", "warn")
        if not self.gate("FORGET", "To write it, type FORGET and press Enter. Anything else cancels: "):
            raise Paused("%s cancelled at the gate" % self.S("5.6"))
        rc, lines = self.run("ctl.sh", list(FORGET_ARGS))
        if rc == 0 and any(ln.strip() == "ok" for ln in lines):
            self.fact(self.S("5.6"), "asked by", asks)
            return Outcome(PASS, "ok")
        return Outcome(STOP, "The setting write did not answer 'ok' (exit %s)." % rc, STOP_DEFAULT)

    # -- the firmware's screens as fixed choices (the words are the firmware's own: hw_fwlog) -----------------------

    @staticmethod
    def safe_screen_label(title_key):
        T = FW.T
        return "%s, '%s', buttons '%s' and '%s'" % (T("hdr_safe"), T(title_key), T("btn_start"), T("btn_flash"))

    @staticmethod
    def flash_forms():
        T = FW.T
        return [("flash", "%s, '%s', one button '%s'" % (T("hdr_flash"), T("flash_title"), T("btn_leave"))),
                ("flash_plain", "%s, '%s', no button" % (T("hdr_flash"), T("flash_title")))]

    def grey_line(self, sid, wait=10):
        """The safe-mode screen's grey USB line, as one of the firmware's fixed texts. Returns (kind, host) from
        hw_fwlog.usb_line_kind, or (None, None) if there is no such line or it says something else."""
        self.ui.countdown(wait, "Read the grey line under '%s' as it reads after %d seconds" % (FW.T("hdr_safe"), wait),
                          self.scale, skippable=True)
        opts = list(FW.usb_line_choices()) + [("none", "there is no grey line"), ("other", "it says something else")]
        key, note = self.menu("What does the grey line under %s say? (N.N is a number of seconds)" % FW.T("hdr_safe"),
                              opts, need_note=("other",))
        text = dict(opts)[key]
        if "N.N" in text:
            n = ""
            while not re.fullmatch(r"\d+\.\d", n):
                n = self.ui.ask("Which number does it show instead of N.N (for example 1.0)? ").strip()
                if n == "":
                    break
            text = text.replace("N.N", n or "?")
        if key == "other":
            text = "something else: %s" % note
        self.fact(sid, "grey line", text)
        k = FW.usb_line_kind(text)
        return (k[0], k[2]) if k else (None, None)

    def after_info_screen(self, sid):
        """What the screen does once the flashing tool has taken the chip (the ROM downloader drives nothing)."""
        opts = [("dark", "it went dark"), ("frozen", "the picture stays but nothing reacts (frozen)"),
                ("live", "it is unchanged and still reacts"), ("other", "something else")]
        key, note = self.menu("What does the screen do now that info.sh has the chip?", opts, need_note=("other",))
        self.fact(sid, "after info.sh", dict(opts)[key] + (" (%s)" % note if note else ""))
        return key

    # -- section 6 -----------------------------------------------------------------------------------------------------

    def s_6A(self):
        self.press_enter()
        o, proc = self.recorder_with_command("6A", "safeA.log", ["--expect", "requested", "--max", "25"],
                                             ["reboot", "--mode", "safe"], 20)
        if o:
            return o
        opts = [("safe", self.safe_screen_label("title_requested")),
                ("normal", "the normal home screen (it started normally)"),
                ("nopic", "no picture"),
                ("other", "something else")]
        key, note = self.menu("What is on the screen?", opts, need_note=("other",))
        self.fact("6A", "answer", dict(opts)[key] + (" (%s)" % note if note else ""))
        if key == "normal":
            self.stop_recorder()
            return Outcome(STOP, "The keyboard started normally instead of safe mode.", STOP_DEFAULT)
        if key == "other":
            self.stop_recorder()
            return Outcome(STOP, "Something else on the screen: %s" % note, STOP_DEFAULT)
        fallback = False
        if key == "safe":
            kind, host = self.grey_line("6A")
            if host is False:
                self.say("'no host yet': wait. The screen may go dark for a moment and come back with 'USB console: on "
                         "the cable after a full reset, ...' (the fallback: one full restart).", "bold")
                kind, host = self.grey_line("6A")
                if host is not True:
                    self.stop_recorder()
                    return Outcome(STOP, "The grey line still says no host has the USB console.", STOP_DEFAULT)
                fallback = True
        self.say("m80d's log now says the link was lost and keeps retrying. That is fine.")
        rc, lines = self.finish_bg(proc, 90, "Waiting for the recorder's RESULT line (about 25 seconds)...")
        t = Table(lines)
        self.table_facts("6A", t)
        if t.verdict == "STOP" or rc != 0:
            return Outcome(STOP, "The recorder said RESULT: STOP (exit %s)." % rc, STOP_DEFAULT)
        if t.verdict is None:
            return Outcome(STOP, "The guide could not read the recorder's RESULT line.", STOP_DEFAULT)
        dec, safe = t.row("safe-mode decision"), t.row("safe mode")
        if key == "nopic":
            if safe:
                self.flag("no button route", True)
                return Outcome(GO_ON, "no picture, but the recorder shows safe mode: 6B uses the no-button route")
            return Outcome(STOP, "No picture and the recorder shows no safe mode.", STOP_DEFAULT)
        if fallback:
            return Outcome(GO_ON, "safe mode on request, after the full-reset fallback (the grey line said no host at "
                                  "first): report it")
        if dec and dec[0] == "OK" and dec[1].startswith("requested") and safe and safe[1].startswith("requested") \
                and t.verdict == "OK":
            return Outcome(PASS, "safe mode on request")
        if dec is None or dec[0] == "??":
            return Outcome(GO_ON, "safe-mode decision ?? but the screen shows SAFE MODE (the log line was missed)")
        return Outcome(GO_ON, "the screen shows SAFE MODE; the table has WARN or NOTE lines (report them)")

    def s_6B_B1(self):
        self.say("The keyboard is in safe mode from 6A.")
        self.press_enter()
        port, problem = self.ports("6B.B1")
        if port:
            return Outcome(PASS, "PORT=%s" % port)
        return Outcome(STOP, "No single USB console in safe mode (%s)." % problem, self.no_way_back())

    @staticmethod
    def no_way_back():
        return "STOP. Do not use m80fw. Leave it plugged in. Send everything."

    def s_6B_B2(self):
        if self.flag("no button route"):
            self.flag("6B route", "no buttons")
            return Outcome(SKIPPED, "no picture in 6A: the no-button route (B3 without B2)")
        self.say("Tap '%s' on the screen." % FW.T("btn_flash"), "bold")
        self.press_enter("go on once you have tapped it")
        opts = self.flash_forms() + [("home", "the normal home screen came back"),
                                     ("same", "nothing changed: the safe-mode screen is still there"),
                                     ("dead", "the buttons do not react at all"),
                                     ("other", "something else")]
        key, note = self.menu("What is on the screen now?", opts, need_note=("other",))
        self.fact("6B.B2", "answer", dict(opts)[key] + (" (%s)" % note if note else ""))
        self.ui.countdown(3, "Wait 3 seconds (m80fw 0.2.0: the console stays on the bus; 0.1.1 took it off for a "
                             "second)", self.scale)
        self.say("Now the port list again (it should show the USB console):")
        port, problem = self.ports("6B.B2")
        self.fact("6B.B2", "console after the tap", "PORT=%s" % port if port else "none (%s)" % problem)
        route = {"flash": "button", "flash_plain": "button", "same": "no buttons", "home": "after home",
                 "dead": "no buttons", "other": "button"}[key]
        self.flag("6B route", route)
        self.flag("6B mark", self.log_size())
        if key in ("flash", "flash_plain"):
            return Outcome(PASS if port and key == "flash" else GO_ON, "Flash mode showed the flash-mode screen at once" +
                           ("" if port else "; no console listed (noted; B3 anyway)") +
                           ("" if key == "flash" else "; without the button (no touch?)"))
        if key == "same":
            return Outcome(GO_ON, "the button did nothing (noted); B3 next, still in safe mode")
        if key == "home":
            return Outcome(GO_ON, "the home screen came back: the button did not keep the keyboard for the flashing "
                                  "tool (noted)")
        if key == "dead":
            return Outcome(GO_ON, "the buttons do not react (noted); B3 without B2")
        return Outcome(GO_ON, "something else after the tap (noted): %s" % note)

    def fw_app(self):
        """'m80fw <version>': the version the checked image says (preflight), else the source's."""
        return "m80fw %s" % (self.values.get("VERSION") or M80FW_VERSION)

    def info_m80fw(self, sid):
        missing = self.info(sid, info_m80fw(self.values.get("VERSION") or M80FW_VERSION))
        return not missing, missing

    def s_6B_B3(self):
        route = self.flag("6B route") or "button"
        self.press_enter()
        if route in ("button", "no buttons"):
            ok, missing = self.info_m80fw("6B.B3")
            if ok:
                if route == "button":
                    return Outcome(PASS, "chip and the m80fw app read through the way back: it works")
                return Outcome(GO_ON, "read in safe mode without the button: the way back works without it")
            self.say("info.sh did not show the m80fw app (%s)." % ", ".join(missing))
            if route == "no buttons":
                return Outcome(STOP, "info.sh fails both ways.", self.no_way_back())
            self.say("Now the other way, without the button. First back to the normal start:")
            self.unplug_replug()
            self.flag("6B mark", self.log_size())
        return self.without_button()

    def without_button(self):
        """6B 'If not': 6A again (ctl.sh reboot --mode safe); while the safe-mode screen shows, info.sh $PORT."""
        self.link_mark = self.flag("6B mark") or self.log_size()
        o = self.need_link()
        if o:
            return o
        self.link_mark = self.log_size()
        rc, _ = self.run("ctl.sh", ["reboot", "--mode", "safe"])
        if rc != 0:
            return Outcome(STOP, "'ctl.sh reboot --mode safe' failed (exit %s)." % rc, STOP_DEFAULT)
        self.ui.countdown(20, "Watch the screen", self.scale, skippable=True)
        yes, _ = self.yes_no("Does the safe-mode screen show?")
        if not yes:
            return Outcome(STOP, "No safe-mode screen for the way without the button.", self.no_way_back())
        port, problem = self.ports("6B.B3")
        if not port:
            return Outcome(STOP, "No single USB console in safe mode (%s)." % problem, self.no_way_back())
        ok, missing = self.info_m80fw("6B.B3")
        if ok:
            return Outcome(GO_ON, "the m80fw app read without the button: the way back works without it")
        return Outcome(STOP, "info.sh fails both ways (%s)." % ", ".join(missing), self.no_way_back())

    def s_6B_B4(self):
        self.link_mark = self.log_size()
        self.unplug_replug()
        yes, _ = self.yes_no("Is the home screen back?")
        if not yes:
            return Outcome(STOP, "No home screen after the replug.", STOP_DEFAULT)
        o = self.need_link()
        if o:
            return o
        return Outcome(PASS, "home screen; m80d linked again")

    def s_6C(self):
        self.press_enter()
        args = [PORT_GLOB, os.path.join(self.first_dir, "safeC.log"), "--expect", "finger_held", "--max", "25"]
        self.stop_recorder()
        self.link_mark = self.log_size()
        self.ui.hold()                            # its prompts show once the guide says plug in
        try:
            proc = self.start_bg("bootlog.sh", args)
            self.add_log(args[1])
            ready = self.recorder_ready(proc, 30)
            if ready != "waiting":
                self.stop_recorder()
                return Outcome(STOP, "The recorder did not get ready.", STOP_DEFAULT)
            self.say("Unplug the keyboard now.", "bold")
            self.press_enter("go on once it is unplugged")
            self.say("Plug the keyboard in, then at once put one finger flat on the middle of the screen and keep it "
                     "there.", "bold")
            self.say("(A finger already resting on the glass before the plug goes in is not seen on this unit: the "
                     "touch chip calibrates with it.) The guide counts 5 seconds once the recorder sees the console.")
        finally:
            self.ui.release()
        hit = proc.wait_line([mk("bl_appeared")], self.w(120))
        self.ui.countdown(5, "Keep the finger there", self.scale)
        self.say("Lift your finger now.", "bold")
        if not hit:
            self.say("(The recorder did not say 'Console appeared'.)")
        opts = [("safe", "SAFE MODE, 'A finger was on the screen at start-up'"),
                ("home", "the home screen came straight away"),
                ("other", "something else")]
        key, note = self.menu("What is on the screen?", opts, need_note=("other",))
        self.fact("6C", "answer", dict(opts)[key] + (" (%s)" % note if note else ""))
        rc, lines = self.finish_bg(proc, 90, "Waiting for the recorder's RESULT line (about 25 seconds)...")
        t = Table(lines)
        self.table_facts("6C", t)
        if t.verdict == "STOP" or rc != 0:
            return Outcome(STOP, "The recorder said RESULT: STOP (exit %s)." % rc, STOP_DEFAULT)
        if t.verdict is None:
            return Outcome(STOP, "The guide could not read the recorder's RESULT line.", STOP_DEFAULT)
        if key == "other":
            return Outcome(STOP, "Something else on the screen: %s" % note, STOP_DEFAULT)
        if key == "safe":
            self.say("Tap 'Start normally' on the screen.", "bold")
            yes, _ = self.yes_no("Is the home screen there now?")
            if not yes:
                return Outcome(STOP, "Start normally did not give the home screen.", STOP_DEFAULT)
            dec, touch = t.row("safe-mode decision"), t.row("touch at start-up")
            if dec and dec[1].startswith("finger_held") and touch and touch[1].startswith("held") and t.verdict == "OK":
                return Outcome(PASS, "safe mode from a finger held at power-up")
            return Outcome(GO_ON, "SAFE MODE on the screen; the table has ?? / WARN / NOTE lines (report them)")
        touch = t.row("touch at start-up")
        if touch and touch[1].startswith("no_controller"):
            return Outcome(GO_ON, "no_controller: a known possible limit; on this unit use 6A's command for safe mode")
        return Outcome(GO_ON, "the home screen came straight away; touch at start-up: %s (report it)" % (
            row_text(touch) or "not seen"))

    def s_6D(self):
        yes, _ = self.yes_no("Test 6D is optional: restart straight into flash mode, then list the ports and read "
                             "the keyboard. Do it?")
        if not yes:
            return Outcome(SKIPPED, "optional; not done")
        self.press_enter()
        self.link_mark = self.log_size()
        rc, _ = self.run("ctl.sh", ["reboot", "--mode", "bootloader"])
        if rc != 0:
            return Outcome(STOP, "'ctl.sh reboot --mode bootloader' failed (exit %s)." % rc, STOP_DEFAULT)
        self.ui.countdown(5, "Let it restart", self.scale)
        opts = self.flash_forms() + [("home", "the normal home screen (it restarted normally)"),
                                     ("other", "something else")]
        key, note = self.menu("What is on the screen?", opts, need_note=("other",))
        self.fact("6D", "answer", dict(opts)[key] + (" (%s)" % note if note else ""))
        port, problem = self.ports("6D")
        if not port:
            return Outcome(STOP, "No single USB console after the restart (%s)." % problem, STOP_DEFAULT)
        ok, missing = self.info_m80fw("6D")
        if not ok:
            return Outcome(STOP, "Not as in B3: %s." % ", ".join(missing), STOP_DEFAULT)
        self.after_info_screen("6D")
        self.unplug_replug()
        yes, _ = self.yes_no("Is the home screen back?")
        if not yes:
            return Outcome(STOP, "No home screen after the replug.", STOP_DEFAULT)
        if key != "flash":
            return Outcome(GO_ON, "the flashing tool got in, but the screen was not FLASH MODE with its button (noted)")
        return Outcome(PASS, "flash mode by command works")

    # -- Part 2: the update flow (U2-U7) -------------------------------------------------------------------------------

    WRONG_FLOW = ("The stock firmware runs: this is the first flash, not an update. Run tools/hw/first-flash.sh "
                  "--from-start (the first session's state in ~/m80-first ends at a STOP; --from-start moves it aside, "
                  "nothing is deleted). Its step 2.4 keeps the existing backup ('already exists'). Nothing was "
                  "changed: a replug starts the stock firmware again.")

    def s_U2_1(self):
        self.say("m80d links only to a running m80fw. The link says which version runs, and so which way into "
                 "download mode it has.")
        self.press_enter()
        if self.session_alive():
            self.stop_session()
        o = self.start_session()
        if o:
            return o
        self.link_mark = self.session_start
        linked = self.wait_linked(self.session_start, 30)
        if not linked:
            if not self.session_alive():
                return self.session_died()
            self.say("No 'linked' line after 30 seconds. Asking m80d which ports it sees:")
            self.run("ctl.sh", ["devices"])
            opts = [("m80fw", "the m80fw home screen"), ("stock", "the stock firmware's screen (0.13.4)"),
                    ("safe", "%s or %s" % (FW.T("hdr_safe"), FW.T("hdr_flash"))), ("dark", "dark"),
                    ("other", "something else")]
            key, note = self.menu("No link. What is on the screen?", opts, need_note=("other",))
            self.fact("U2.1", "answer", dict(opts)[key] + (" (%s)" % note if note else ""))
            self.stop_session()
            if key == "stock":
                return Outcome(STOP, "The stock firmware runs.", self.WRONG_FLOW)
            self.flag("installed fw_ver", None)
            self.fact("U2.1", "installed fw_ver", "unknown (no link)")
            return Outcome(GO_ON, "no link, so which m80fw runs is not known: the way into download mode is catch.sh, "
                                  "which needs nothing from the firmware")
        self.fact("U2.1", "linked", linked.strip())
        fw, ver = self.linked_version("U2.1")
        if fw is not None and fw != "m80fw":
            self.stop_session()
            return Outcome(STOP, "The keyboard runs %s, not m80fw." % fw, self.WRONG_FLOW)
        self.flag("installed fw_ver", ver)
        self.fact("U2.1", "installed fw_ver", ver or "not shown")
        new = self.values.get("VERSION") or self.update_version
        if ver is None:
            return Outcome(GO_ON, "linked, but the status showed no version: the way into download mode is catch.sh")
        if ver == new:
            self.say("m80fw %s is installed already, the same version as the image: the build ids tell builds apart "
                     "(U3.1 shows the installed one). Go on only if you mean to reflash it." % ver, "bold")
        return Outcome(PASS, "m80fw %s runs (the image is %s)" % (ver, new))

    def wait_console(self, sid, tries=3, gap=5):
        """ports.sh up to `tries` times, `gap` seconds apart, until it lists one USB console. (port, problem)."""
        port, problem = None, None
        for i in range(tries):
            if i:
                self.ui.countdown(gap, "No USB console yet. Waiting", self.scale)
            port, problem = self.ports(sid)
            if port or problem == "many":
                break
        return port, problem

    def flash_mode_route(self, ver):
        """U2.2 with m80fw >= 0.1.1: `ctl.sh reboot --mode bootloader` (flash mode: safe mode with the console on the
        bus), then ports.sh. An Outcome when it gave a console (or a STOP), None when it did not (recorded)."""
        sid = "U2.2"
        if not self.session_alive():                # a new run after a break: m80d again, as in U2.1
            o = self.start_session()
            if o:
                return o
            self.link_mark = self.session_start
            self.wait_linked(self.session_start, 30)
        if not self.link_state():
            self.route("bootloader", "failed", "m80d is not linked, so the command cannot be sent",
                       fact_key="route (flash mode)")
            return None
        self.say("m80fw %s has flash mode: 'ctl.sh reboot --mode bootloader' restarts it with the USB console on the "
                 "bus and the FLASH MODE screen; the flashing tool then resets the chip into the downloader itself."
                 % ver)
        self.press_enter("restart it into flash mode")
        self.link_mark = self.log_size()
        rc, _ = self.run("ctl.sh", ["reboot", "--mode", "bootloader"])
        if rc != 0:
            self.route("bootloader", "failed", "the reboot command failed (exit %s)" % rc,
                       fact_key="route (flash mode)")
            return None
        self.ui.countdown(5, "Let it restart", self.scale)
        opts = self.flash_forms() + [("safe", "%s (the safe-mode screen)" % FW.T("hdr_safe")),
                                     ("home", "the normal home screen (it restarted normally)"), ("dark", "dark"),
                                     ("other", "something else")]
        key, note = self.menu("What is on the screen?", opts, need_note=("other",))
        seen = dict(opts)[key] + (" (%s)" % note if note else "")
        self.fact(sid, "answer", seen)
        port, problem = self.wait_console(sid)
        self.stop_session()            # nothing to link to in flash mode, and no m80d beside the flashing tool
        if problem == "many":
            return Outcome(STOP, "More than one USB console is connected.", "Unplug the other device. " + STOP_DEFAULT)
        if port:
            self.flag("download route", "bootloader")
            self.fact(sid, "flash mode", "screen: %s; PORT=%s" % (seen, port))
            return Outcome(PASS, "flash mode: the USB console is on the bus (PORT=%s)" % port)
        self.route("bootloader", "failed", "no USB console after reboot --mode bootloader (screen: %s)" % seen,
                   fact_key="route (flash mode)")
        return None

    def s_U2_2(self):
        ver = self.flag("installed fw_ver")
        vt = FW.version_tuple(ver)
        if self.flag("U2.2 catch only"):
            self.say("Flash mode did not let the flashing tool in earlier in this session (see the report): catch.sh.",
                     "bold")
        elif vt is not None and vt >= FIRST_FLASH_VERSION:
            o = self.flash_mode_route(ver)
            if o is not None:
                return o
            self.say("The designed route gave no USB console the tools can use. Next: catch.sh, which needs nothing "
                     "from the firmware.", "bold")
        elif vt is not None:
            self.say("m80fw %s is installed. Its 'reboot --mode bootloader' restarts it normally, and its safe mode has "
                     "no USB console after a restart (the first flash showed both), so the one way into download mode "
                     "is catch.sh: it catches the console the chip shows for about a second at every power-up, before "
                     "m80fw takes the USB over. It needs nothing from the firmware." % ver, "bold")
        else:
            self.say("Which m80fw runs is not known (no link). catch.sh does not need to know: it catches the console "
                     "the chip shows at every power-up.", "bold")
        return self.catch_route("U2.2")

    MANY_CONSOLES = ("More than one USB console (303a:1001) is connected: another Espressif device (a dev board, a "
                     "second keyboard module) is plugged in. Unplug it, then type CONTINUE on the next run. Nothing was "
                     "done to the keyboard.")

    def catch_once(self, sid):
        """One run of catch.sh: (kind, port, what). kind: 'caught' (the chip is in the ROM downloader), 'present' (one
        USB console was on the bus already: the tools can use it), 'many' (more than one: another Espressif device),
        'm80d' (an m80d runs), 'lost' (m80fw won the race: normal, try again), 'never' / 'sync' / 'other'."""
        rc, lines = self.run("catch.sh", [])
        text = "\n".join(lines)
        last = next((ln for ln in reversed(lines) if ln.strip()), "")
        m = re.fullmatch(r"PORT=(/dev/\S+)", last.strip())
        reset = next((ln.strip() for ln in lines if ln.startswith(mk("catch_reset"))), "")
        if mk("catch_many") in text:
            return "many", None, "more than one USB console on the bus"
        if rc == 0 and m and mk("catch_ok") in text:
            return "caught", m.group(1), reset
        if m and mk("catch_present") in text:
            return "present", m.group(1), "a USB console was on the bus already"
        if mk("catch_m80d") in text:
            return "m80d", None, "an m80d is running"
        if mk("catch_lost") in text:
            return "lost", None, "m80fw won the race"
        if mk("catch_never") in text:
            return "never", None, "the console never appeared"
        if mk("catch_sync") in text:
            return "sync", None, "the chip did not answer the sync"
        return "other", None, "exit %s" % rc

    def catch_route(self, sid):
        """catch.sh, retried on the owner's say-so up to CATCH_TRIES times (one unplug/plug-in each), then STOP."""
        self.stop_session()                       # catch.sh refuses while m80d runs (it would hold the link port)
        key = "%s catch tries" % sid
        while True:
            n = self.counter(key)
            if n >= CATCH_TRIES:
                self.route("catch", "failed", "no catch in %d tries" % n, sid=sid, fact_key="route (catch.sh)")
                return Outcome(STOP, "catch.sh did not catch the console in %d tries." % n,
                               "Nothing was changed: unplug and plug in, and the keyboard starts as before. Send the "
                               "report: it has every try's output.")
            self.say("catch.sh, try %d of %d. It asks you to unplug the keyboard, then to plug it in: follow its own "
                     "prompts. One unplug/plug-in per try. A USB port on the Mac itself (no hub, no dock) helps."
                     % (n + 1, CATCH_TRIES), "bold")
            self.press_enter("run catch.sh")
            kind, port, what = self.catch_once(sid)
            self.counter(key, 1)
            if kind == "caught":
                self.values["PORT"] = port
                self.fact(sid, "PORT", port)
                self.fact(sid, "catch.sh", "caught on try %d%s" % (n + 1, "; " + what if what else ""))
                self.flag("download route", "catch")
                self.route("catch", "proven", "caught on try %d of %d%s" % (n + 1, CATCH_TRIES,
                                                                           "; " + what if what else ""), sid=sid,
                           fact_key="route (catch.sh)")
                return Outcome(PASS, "catch.sh: the chip is in the ROM downloader (PORT=%s)" % port)
            if kind == "present":                 # exactly one console: U3.1 identifies it, U4.1 checks its MAC
                self.values["PORT"] = port
                self.fact(sid, "PORT", port)
                self.flag("download route", "present")
                return Outcome(GO_ON, "a USB console was on the bus already (PORT=%s): nothing to catch; U3.1 reads "
                                      "it and U4.1 checks it is this keyboard" % port)
            if kind == "many":
                return Outcome(STOP, "More than one USB console (303a:1001) is on the bus.", self.MANY_CONSOLES)
            if kind == "m80d":
                return Outcome(STOP, "catch.sh refused: an m80d is running.",
                               "Quit the other m80d (pgrep -lx m80d shows it), then type CONTINUE on the next run.")
            self.fact(sid, "catch.sh try %d" % (n + 1), what)
            if n + 1 >= CATCH_TRIES:
                continue
            yes, _ = self.yes_no("catch.sh did not catch it (%s). Nothing was changed. Try again? (%d of %d tries "
                                 "used)" % (what, n + 1, CATCH_TRIES))
            if not yes:
                raise Paused("%s: catch.sh not tried again" % sid)

    def s_U3_1(self):
        self.say("The chip waits for the flashing tool. info.sh reads it and leaves it waiting.")
        self.press_enter()
        rc, lines = self.run("info.sh", [self.values["PORT"]])
        missing = []
        for name, rx in INFO_ANY:
            ln = next((x for x in lines if re.search(rx, x)), None)
            if ln is None:
                missing.append(name)
            else:
                self.fact("U3.1", name, ln.split(":", 1)[1].strip())
        bad = rc != 0 or any(ln.startswith((mk("refused"), mk("failed"))) for ln in lines)
        route = self.flag("download route")
        if bad or "chip" in missing:
            if route == "bootloader" and not self.flag("U2.2 catch only"):
                self.route("bootloader", "failed", "flash mode had a console, but info.sh could not reach the "
                                                   "downloader (exit %s)" % rc, sid="U2.2", fact_key="route (flash mode)")
                self.flag("U2.2 catch only", True)
                self.say("info.sh could not reach the chip from flash mode. U2.2 runs again, with catch.sh.", "bold")
                return Outcome(REDO, "info.sh failed after flash mode: U2.2 again with catch.sh", redo=["U2.2"])
            if self.counter("U3.1 failed", 1) < 2:
                self.say("info.sh failed. The port list again, then info.sh once more:")
                port, _ = self.ports("U3.1")
                if port:
                    return Outcome(REPEAT, "info.sh again on PORT=%s" % port)
            return Outcome(STOP, "info.sh could not read the keyboard (exit %s)." % rc,
                           self.replug_note() + " Keep the report.")
        if missing:
            return Outcome(STOP, "Not as expected: %s." % ", ".join(missing), self.replug_note() + " Keep the report.")
        app = self.state["facts"]["U3.1"]["installed app"]
        if app.startswith("smartKeyboard"):
            return Outcome(STOP, "The installed app is the stock firmware (%s)." % app, self.WRONG_FLOW)
        m = re.match(r"m80fw (\S+?),", app)
        if not m:
            return Outcome(STOP, "The installed app is not m80fw: %s." % app, self.replug_note() + " Keep the report.")
        self.fact("U3.1", "installed version", m.group(1))
        if route == "bootloader":
            self.route("bootloader", "proven", "reboot --mode bootloader, then info.sh read %s" % app, sid="U2.2",
                       fact_key="route (flash mode)")
        linked = self.flag("installed fw_ver")
        if linked and linked != m.group(1):
            self.say("Note: the link said m80fw %s, the flash says %s (noted)." % (linked, m.group(1)))
        self.say("From now on the screen may stay dark or frozen: the chip waits in the ROM downloader.", "bold")
        return Outcome(PASS, "m80fw %s is installed" % m.group(1))

    def replug_note(self, new=False):
        """For a STOP that leaves the chip in the ROM downloader: a replug is harmless, and what it brings back."""
        ver = self.fw_app() if new else "m80fw %s" % (self.fact_of("U3.1", "installed version") or
                                                     self.flag("installed fw_ver") or "(the installed version)")
        return ("Nothing was written. The chip may be waiting in the ROM downloader (dark or frozen screen); a replug "
                "is harmless: unplug and plug in, and %s starts again." % ver)

    def s_U4_1(self):
        why = self.backup_problem()
        if why:
            return Outcome(STOP, "The stock backup is not usable: %s." % why, NO_BACKUP + " " + self.replug_note())
        meta = json.load(open(self.bak + ".json", encoding="utf-8"))
        f = self.state["facts"].get("U3.1", {})
        chip, flash = f.get("chip", ""), f.get("flash", "")
        mac = re.search(r"mac ((?:[0-9a-f]{2}:){5}[0-9a-f]{2})", chip.lower())
        fid = re.search(r"\bid (\S+)", flash)
        problems = []
        if not mac or mac.group(1) != str(meta.get("mac", "")).lower():
            problems.append("MAC %s, the backup's %s" % (mac.group(1) if mac else "?", meta.get("mac")))
        if not fid or fid.group(1) != meta.get("flash_id"):
            problems.append("flash id %s, the backup's %s" % (fid.group(1) if fid else "?", meta.get("flash_id")))
        if meta.get("revision_str") and meta["revision_str"] not in chip:
            problems.append("chip %s, the backup's %s" % (chip, meta["revision_str"]))
        if problems:
            return Outcome(STOP, "The backup is not this keyboard's: %s." % "; ".join(problems),
                           "Do not flash. " + self.replug_note() + " Keep the report.")
        self.fact("U4.1", "backup", "%s: MAC %s, flash id %s, the same keyboard" % (self.bak, meta.get("mac"),
                                                                                     meta.get("flash_id")))
        self.say("flash-app.sh checks the bootloader and the partition table against this backup again before it "
                 "writes.")
        return Outcome(PASS, "the backup is this keyboard's")

    def s_U5_1(self):
        yes, _ = self.yes_no("Was the keyboard unplugged (or restarted) since step U3.1 read it?")
        if yes:
            self.say("Then U2.1, U2.2, U3.1 and U4.1 come again before the write.", "bold")
            self.invalidate(["U2.1", "U2.2", "U3.1", "U4.1"])
            return Outcome(PASS, "it was unplugged: into download mode again first")
        return Outcome(PASS, "not unplugged since U3.1")

    # -- U7: proving the fixes -----------------------------------------------------------------------------------------

    def link_state(self):
        """True if m80d's log (this session) last said 'linked', False if it last said 'link lost', None if neither."""
        up = None
        for ln in self.log_text(getattr(self, "session_start", 0)).splitlines():
            m = M80D_TIME_RE.match(ln)
            if LINKED_RE.search(ln) and (m is None or m.group(2) != "device"):
                up = True
            elif m80d_says(ln, LINK_LOST):
                up = False
        return up

    def proof_start(self, sid):
        """U7.1-U7.4 start from a normal start with m80d linked. A keyboard left in download mode by a break gets one
        replug (a normal start); no link even then is a STOP."""
        if not self.session_alive():
            o = self.start_session()
            if o:
                return o
            self.link_mark = self.session_start
        if self.link_state():
            return None
        self.say("Waiting for m80d to link to the keyboard (up to 30 seconds)...")
        if self.wait_linked(self.link_mark, 30) or self.link_state():
            return None
        if not self.session_alive():
            return self.session_died()
        self.say("No link. Unplug the keyboard, wait 5 seconds and plug it in, hands off the screen: a normal start.",
                 "bold")
        self.link_mark = self.log_size()
        self.unplug_replug()
        if self.wait_linked(self.link_mark, 30):
            return None
        if not self.session_alive():
            return self.session_died()
        self.run("ctl.sh", ["devices"])
        return Outcome(STOP, "m80d does not link to the keyboard, not even after a replug.",
                       "STOP. Keep the report: it has the m80d log and 'ctl.sh devices'.")

    def link_numbers(self, sid, since, t_cmd, wait=15):
        """From m80d's own log after offset `since`: when it said 'link lost' and 'linked' again after the reboot command
        (its UTC timestamps), from the device's 'reboot requested by host' line and from the guide's command. Waits up
        to `wait` seconds for the 'link lost' line (on the unit it came about 2 s after the command)."""
        end = time.monotonic() + self.w(wait) if wait else 0
        while self.session_alive() and time.monotonic() < end and not any(
                m80d_says(ln, LINK_LOST) for ln in self.log_text(since).splitlines()):
            time.sleep(0.1)
        req = lost = again = None
        for ln in self.log_text(since).splitlines():
            m = M80D_TIME_RE.match(ln)
            if not m:
                continue
            try:
                ts = datetime.datetime.strptime(m.group(1)[:26], "%Y-%m-%dT%H:%M:%S.%f" if "." in m.group(1)
                                                else "%Y-%m-%dT%H:%M:%S").replace(
                    tzinfo=datetime.timezone.utc).timestamp()
            except ValueError:
                continue
            msg = re.sub(r" lvl=\d+ tag=\S+$", "", m.group(3))
            if m.group(2) == "device" and req is None and FW.F("reboot_requested").match(msg):
                req = ts
            elif m80d_says(ln, LINK_LOST) and lost is None:
                lost = ts
            elif LINKED_RE.search(ln) and lost is not None and again is None:
                again = ts
        parts = []
        if lost is not None and req is not None:
            parts.append("%d ms after the device logged 'reboot requested by host'" % round((lost - req) * 1000))
        if lost is not None and t_cmd:
            parts.append("%d ms after the command" % round((lost - t_cmd) * 1000))
        self.fact(sid, "link lost", "; ".join(parts) if parts else "not seen in m80d's log")
        if again is not None and t_cmd:
            self.fact(sid, "linked again", "%d ms after the command" % round((again - t_cmd) * 1000))

    def device_facts(self, since):
        """The keyboard's own log lines as m80d wrote them after offset `since` ("<time>Z  INFO device: <msg> lvl=N
        tag=T"), parsed like a start-up log (hw_bootlog). A normal start forwards its boot and USB lines over the link
        (services/logfwd.c), so this has them even when the console opened too late to see them."""
        import hw_bootlog
        lines = []
        for ln in self.log_text(since).splitlines():
            m = M80D_TIME_RE.match(ln)
            mm = re.match(r"^(.*) lvl=(\d+) tag=(\S+)$", m.group(3)) if m and m.group(2) == "device" else None
            if mm:
                lines.append((0.001 * len(lines), "%s (0) %s: %s" % ({1: "E", 2: "W", 3: "I"}.get(int(mm.group(2)), "I"),
                                                                     mm.group(3), mm.group(1))))
        return hw_bootlog.parse_lines(lines)

    def usb_from_link(self, sid, since, wait=5):
        """When the recorder's table has no USB layer (the console missed the boot lines), the same facts from the
        keyboard's log over the link (m80d's log): the new start sends them once it is linked again."""
        if self.fact_of(sid, mk("row_layer")) is not None:
            return
        end = time.monotonic() + self.w(wait)
        while True:
            f = self.device_facts(since)
            if f.usb_starts:
                u = f.usb_starts[-1]
                self.fact(sid, mk("row_usb"), "%s -> %s (m80d's log of the link)" % (u["found"], u["action"]))
                self.fact(sid, mk("row_layer"), "%s (m80d's log of the link)" % u["layer"])
                return
            if time.monotonic() >= end or not self.session_alive():
                return
            time.sleep(0.2)

    def wait_relinked(self, sid, since, t_cmd, timeout=30):
        """m80d's 'linked' after its 'link lost' (not merely a 'linked' line from before the restart)."""
        end = time.monotonic() + self.w(timeout)
        while self.fact_of(sid, "linked again") is None and time.monotonic() < end and self.session_alive():
            time.sleep(0.2)
            self.link_numbers(sid, since, t_cmd, wait=0)
        return self.fact_of(sid, "linked again") is not None

    def console_timing(self, sid, proc, t_cmd):
        t = proc.stamp_of(mk("bl_appeared"))
        self.fact(sid, "console appeared", "%.1f s after the command" % (t - t_cmd) if t and t_cmd else "not seen")

    @staticmethod
    def table_stops(t):
        """STOP rows that mean trouble with the firmware itself (a crash, another build, a bad reset reason) -- not a
        route that gave no console, which the update flow records and goes past."""
        return ["%s: %s" % (n, v) for lv, n, v in t.rows if lv == "STOP" and n not in ("recording",)]

    def stop_bg_table(self, proc, label):
        """Stop a recorder the way Ctrl-C in its window would; it prints its table. (rc, lines)."""
        self.say(label)
        rc = proc.stop(first=signal.SIGINT, grace=15)
        self.note_run(proc.display, rc, proc.lines)
        if self.recorder is proc:
            self.recorder = None
        return rc, list(proc.lines)

    def replug_home(self, sid):
        """Unplug, plug in, the home screen, m80d linked again (it is started first if it does not run)."""
        if not self.session_alive():
            o = self.start_session()
            if o:
                return o
        self.link_mark = self.log_size()
        self.unplug_replug()
        yes, _ = self.yes_no("Is the m80fw home screen back?")
        self.fact(sid, "home after the replug", "yes" if yes else "no")
        if not yes:
            return Outcome(STOP, "No home screen after the replug.", STOP_DEFAULT)
        if not self.wait_linked(self.link_mark, 30):
            if not self.session_alive():
                return self.session_died()
            self.run("ctl.sh", ["devices"])
            return Outcome(STOP, "m80d did not link again after the replug.",
                           "STOP. Keep the report: it has the m80d log and 'ctl.sh devices'.")
        return None

    def read_through_the_way_back(self, sid):
        """ports.sh, then (if it lists the console) info.sh and the screen question. m80d is stopped first: it must not
        run beside the flashing tool. (ok, what was seen)."""
        self.stop_session()
        port, problem = self.wait_console(sid, 2)
        self.fact(sid, "PORT", "PORT=%s" % port if port else "none (%s)" % problem)
        if not port:
            return False, "no USB console listed (%s)" % problem
        ok, missing = self.info_m80fw(sid)
        if not ok:
            return False, "info.sh did not read the m80fw app (%s)" % ", ".join(missing)
        self.after_info_screen(sid)
        return True, "ports.sh listed the console and info.sh read %s" % self.fw_app()

    def s_U7_1(self):
        o = self.proof_start("U7.1")
        if o:
            return o
        self.say("A plain restart. m80fw %s takes the USB connector back from the link port first: the console is off "
                 "the bus for about a second, then carries the restart's start-up lines (0.1.0 never showed it)."
                 % self.fw_app().split()[1])
        self.press_enter()
        o, proc = self.recorder_with_command("U7.1", "restart.log", ["--restart"], ["reboot"], 30)
        if o:
            return o
        t_cmd, mark = self.t_cmd, self.link_mark
        opts = [("home", "the home screen again"), ("dark", "still dark"), ("other", "something else")]
        key, note = self.menu("What is on the screen?", opts, need_note=("other",))
        self.fact("U7.1", "answer", dict(opts)[key] + (" (%s)" % note if note else ""))
        if key != "home":
            self.stop_recorder()
            return Outcome(STOP, "After a plain restart: %s." % dict(opts)[key], STOP_DEFAULT)
        rc, lines = self.finish_bg(proc, 60, "Waiting for the recorder's table...")
        t = Table(lines)
        self.table_facts("U7.1", t)
        self.console_timing("U7.1", proc, t_cmd)
        stops = self.table_stops(t)
        if stops:
            return Outcome(STOP, "The recorder said STOP: %s." % "; ".join(stops), STOP_DEFAULT)
        cons = t.row(mk("row_restart"))
        back = bool(cons) and console_came_back(cons[1])
        if back:
            self.route("restart_console", "proven", "the console came back after the restart (%s)%s" % (
                cons[1], "; its start-up lines came before the port could be opened (the link has them)"
                if cons[1].startswith("appeared, 0 lines") else ""))
        else:
            self.route("restart_console", "failed", cons[1] if cons else "the recorder's table has no such row")
        self.link_numbers("U7.1", mark, t_cmd)
        self.wait_relinked("U7.1", mark, t_cmd)
        self.usb_from_link("U7.1", mark)
        ok = back and t.verdict == "OK"
        return Outcome(PASS if ok else GO_ON, "the console came back after the restart" if back
                       else "the console did not come back after the restart (recorded); catch.sh does not need it")

    def s_U7_2(self):
        o = self.proof_start("U7.2")
        if o:
            return o
        self.press_enter()
        o, proc = self.recorder_with_command("U7.2", "safe.log", ["--expect", "requested", "--max", "25",
                                                                  "--restart"], ["reboot", "--mode", "safe"], 20)
        if o:
            return o
        t_cmd, mark = self.t_cmd, self.link_mark
        opts = [("safe", self.safe_screen_label("title_requested")),
                ("normal", "the normal home screen (it started normally)"), ("nopic", "no picture"),
                ("other", "something else")]
        key, note = self.menu("What is on the screen?", opts, need_note=("other",))
        self.fact("U7.2", "answer", dict(opts)[key] + (" (%s)" % note if note else ""))
        if key == "normal":
            self.stop_recorder()
            self.link_numbers("U7.2", mark, t_cmd)
            self.route("safe", "failed", "it started normally instead of safe mode")
            return Outcome(GO_ON, "reboot --mode safe started normally (recorded)")
        host = None
        if key == "safe":
            _kind, host = self.grey_line("U7.2")
            if host is False:
                self.say("'no host yet': wait. The screen may go dark for a moment and come back with 'USB console: on "
                         "the cable after a full reset, ...' (the full-reset fallback).", "bold")
                _kind, host = self.grey_line("U7.2")
        rc, lines = self.finish_bg(proc, 90, "Waiting for the recorder's RESULT line (about 25 seconds)...")
        t = Table(lines)
        self.table_facts("U7.2", t)
        self.console_timing("U7.2", proc, t_cmd)
        stops = self.table_stops(t)
        if stops:
            return Outcome(STOP, "The recorder said STOP: %s." % "; ".join(stops), STOP_DEFAULT)
        port, problem = self.ports("U7.2")
        self.fact("U7.2", "PORT", "PORT=%s" % port if port else "none (%s)" % problem)
        grey = self.state["facts"].get("U7.2", {}).get("grey line", "not read")
        if port:
            self.route("safe", "proven", "SAFE MODE; grey line '%s'; ports.sh lists the console" % grey)
        else:
            self.route("safe", "failed", "no USB console listed in safe mode (%s); grey line '%s'" % (problem, grey))
        self.link_mark = self.log_size()
        if key == "safe":
            self.say("Tap '%s' on the screen." % FW.T("btn_start"), "bold")
            yes, _ = self.yes_no("Did the m80fw home screen come?")
            if yes:
                self.route("start_normally", "proven", "the home screen came", fact_key="Start normally")
            else:
                self.route("start_normally", "failed", "no home screen after the tap", fact_key="Start normally")
                o = self.replug_home("U7.2")
                if o:
                    return o
        else:
            self.say("No SAFE MODE screen to tap: back to the normal start by a replug.")
            o = self.replug_home("U7.2")
            if o:
                return o
        self.link_numbers("U7.2", mark, t_cmd, wait=0)
        self.wait_relinked("U7.2", mark, t_cmd)
        good = port and key == "safe" and host is not False and \
            self.state["routes"]["start_normally"][-1]["result"] == "proven"
        return Outcome(PASS if good else GO_ON, "safe mode on request has the console; Start normally works" if good
                       else "safe mode on request: not everything as expected (recorded)")

    def s_U7_3(self):
        o = self.proof_start("U7.3")
        if o:
            return o
        self.press_enter()
        o, proc = self.recorder_with_command("U7.3", "flash.log", ["--expect", "requested", "--max", "25",
                                                                   "--restart"], ["reboot", "--mode", "bootloader"], 10)
        if o:
            return o
        t_cmd, mark = self.t_cmd, self.link_mark
        opts = self.flash_forms() + [("safe", "%s (the safe-mode screen)" % FW.T("hdr_safe")),
                                     ("home", "the normal home screen (it restarted normally)"), ("dark", "dark"),
                                     ("other", "something else")]
        key, note = self.menu("What is on the screen?", opts, need_note=("other",))
        seen = dict(opts)[key] + (" (%s)" % note if note else "")
        self.fact("U7.3", "answer", seen)
        if key == "home":
            self.stop_recorder()
            self.link_numbers("U7.3", mark, t_cmd)
            self.route("bootloader", "failed", "it restarted normally")
            return Outcome(GO_ON, "reboot --mode bootloader restarted normally (recorded)")
        rc, lines = self.finish_bg(proc, 90, "Waiting for the recorder's RESULT line (about 25 seconds)...")
        t = Table(lines)
        self.table_facts("U7.3", t)
        self.console_timing("U7.3", proc, t_cmd)
        self.link_numbers("U7.3", mark, t_cmd)
        stops = self.table_stops(t)
        if stops:
            return Outcome(STOP, "The recorder said STOP: %s." % "; ".join(stops), STOP_DEFAULT)
        ok, what = self.read_through_the_way_back("U7.3")
        self.route("bootloader", "proven" if ok else "failed", "screen: %s; %s" % (seen, what))
        o = self.replug_home("U7.3")
        if o:
            return o
        return Outcome(PASS if ok and key == "flash" else GO_ON, "flash mode by command: %s" % what)

    def s_U7_4(self):
        o = self.proof_start("U7.4")
        if o:
            return o
        self.press_enter()
        o, proc = self.recorder_with_command("U7.4", "button.log", ["--expect", "requested", "--max", "120",
                                                                    "--restart"], ["reboot", "--mode", "safe"], 15)
        if o:
            return o
        t_cmd, mark = self.t_cmd, self.link_mark
        opts = [("safe", self.safe_screen_label("title_requested")),
                ("normal", "the normal home screen (it started normally)"), ("nopic", "no picture"),
                ("other", "something else")]
        key, note = self.menu("What is on the screen?", opts, need_note=("other",))
        self.fact("U7.4", "answer before the tap", dict(opts)[key] + (" (%s)" % note if note else ""))
        if key == "normal":
            self.stop_recorder()
            self.link_numbers("U7.4", mark, t_cmd)
            self.route("button", "failed", "no safe-mode screen to tap (it started normally)")
            return Outcome(GO_ON, "reboot --mode safe started normally: no button to test (recorded)")
        k2 = None
        if key == "safe":
            self.say("Tap '%s' on the screen." % FW.T("btn_flash"), "bold")
            self.press_enter("go on once you have tapped it")
            t_tap = time.time()
            opts2 = self.flash_forms() + [
                ("flash_then_safe", "%s, then it restarted into %s" % (FW.T("hdr_flash"), FW.T("hdr_safe"))),
                ("restart", "it restarted (dark, then a start-up)"),
                ("same", "nothing changed: the safe-mode screen is still there"),
                ("dead", "the buttons do not react at all"), ("other", "something else")]
            k2, note2 = self.menu("What is on the screen now?", opts2, need_note=("other",))
            self.fact("U7.4", "answer", dict(opts2)[k2] + (" (%s)" % note2 if note2 else ""))
            self.ui.countdown(3, "Wait 3 seconds (m80fw 0.2.0: the screen only, no restart, the console stays on "
                                 "the bus)", self.scale)
            self.wait_full_reset(proc)
        rc, lines = self.stop_bg_table(proc, "Stopping the recorder (it prints its table)...")
        t = Table(lines)
        self.table_facts("U7.4", t)
        self.link_numbers("U7.4", mark, t_cmd)
        stops = self.table_stops(t)
        if stops:
            return Outcome(STOP, "The recorder said STOP: %s." % "; ".join(stops), STOP_DEFAULT)
        layer_b = any((n == mk("row_layer") and v.startswith("b")) or (n == mk("row_usb") and "layer b" in v)
                      for _lv, n, v in t.rows)
        if k2 == "flash_then_safe" or (k2 in ("flash", "flash_plain") and layer_b):
            return self.button_fell_back(proc, t_tap, layer_b)
        ok, what = self.read_through_the_way_back("U7.4")
        tapped = k2 in ("flash", "flash_plain")
        if tapped and ok:
            self.route("button", "proven", "FLASH MODE at once (%s); %s" % (self.fact_of("U7.4", "answer"), what))
        else:
            self.route("button", "failed", "after the tap: %s; %s" % (self.fact_of("U7.4", "answer") or
                                                                    "no tap (no picture)", what))
        if ok:
            self.route("safe", "proven", "the flashing tool got in from safe mode after reboot --mode safe (%s)" % what,
                       fact_key="safe mode and the tool")
        o = self.replug_home("U7.4")
        if o:
            return o
        return Outcome(PASS if tapped and ok and k2 == "flash" else GO_ON, "the Flash mode button: %s" % what)

    def fact_of(self, sid, key):
        return self.state["facts"].get(sid, {}).get(key)

    def wait_full_reset(self, proc):
        """After the Flash mode tap: m80fw's full-reset fallback (layer b) may follow a few seconds later (on the unit,
        2026-11-14: about 3-4 s). If the console leaves the bus, wait for it to come back and for its start-up lines,
        so the recorder's table shows that start."""
        if not proc.wait_line([mk("bl_console_gone")], max(8 * self.scale, 0.5)):
            return
        if proc.wait_line([mk("bl_console_back")], self.w(15)):
            self.ui.countdown(4, "The console came back: a few seconds for its start-up lines", self.scale)

    def button_fell_back(self, proc, t_tap, layer_b):
        """U7.4's outcome on the unit with 0.1.1: FLASH MODE appeared, then m80fw's full-reset fallback (layer b)
        restarted the chip back into SAFE MODE (requested). 0.2.0's button changes the screen only and must not do this
        (hw-fix2); if it still does, it is recorded the same way. The button's route is FAILED with what was seen; the safe mode it landed in
        is still the way back for the flashing tool: ports.sh / info.sh from there, recorded on their own."""
        back = proc.stamp_of(mk("bl_console_back")) or proc.stamp_of(mk("bl_console_gone"))
        after = "%.0f s" % (back - t_tap) if back and back > t_tap else "a few seconds"
        seen = "%s appeared, then a full reset (layer b) back to safe mode after %s%s" % (
            FW.T("hdr_flash"), after, "" if layer_b else " (by the screen; the log did not show the layer)")
        self.route("button", "failed", seen)
        self.say("The Flash mode button fell back: %s. The keyboard is in safe mode again, with the console; the "
                 "flashing tool's way in from there comes next." % seen, "bold")
        ok, what = self.read_through_the_way_back("U7.4")
        self.route("after_button", "proven" if ok else "failed", what, fact_key="the tool after the button")
        self.say("To leave safe mode: tap '%s' on the screen, or -- once the flashing tool has the chip -- unplug and "
                 "plug in. The guide asks for the replug now." % FW.T("btn_start"))
        o = self.replug_home("U7.4")
        if o:
            return o
        return Outcome(GO_ON, "the Flash mode button: FLASH MODE, then a full reset back to safe mode (recorded); "
                              "the flashing tool %s from there; U7.5 next" % ("got in" if ok else "did not get in"))

    def s_U7_5(self):
        self.say("A finger put on the screen just after the keyboard is plugged in, and kept there, gives safe mode. "
                 "m80fw 0.2.0 looks at once after a power-up without resetting the touch chip (a reset makes it "
                 "calibrate for about 1.6 s); a finger resting on the glass before power is not seen on this unit.")
        self.press_enter()
        if not self.session_alive():
            o = self.start_session()
            if o:
                return o
        args = [PORT_GLOB, os.path.join(self.first_dir, "finger.log"), "--expect", "finger_held", "--max", "25"]
        self.stop_recorder()
        self.ui.hold()
        try:
            proc = self.start_bg("bootlog.sh", args)
            self.add_log(args[1])
            ready = self.recorder_ready(proc, 30)
            if ready is None:
                self.stop_recorder()
                return Outcome(STOP, "The recorder did not get ready.", STOP_DEFAULT)
            self.say("Unplug the keyboard now.", "bold")
            self.press_enter("go on once it is unplugged")
            self.say("Plug the keyboard in, then at once put one finger flat on the middle of the screen and keep it "
                     "there.", "bold")
            self.say("(A finger already resting on the glass before the plug goes in is not seen on this unit: the "
                     "touch chip calibrates with it.) The guide counts 5 seconds once the recorder sees the console.")
        finally:
            self.ui.release()
        hit = proc.wait_line([mk("bl_appeared")], self.w(120))
        self.ui.countdown(5, "Keep the finger there", self.scale)
        self.say("Lift your finger now.", "bold")
        if not hit:
            self.say("(The recorder did not say 'Console appeared'.)")
        opts = [("safe", self.safe_screen_label("title_finger")), ("home", "the home screen came straight away"),
                ("other", "something else")]
        key, note = self.menu("What is on the screen?", opts, need_note=("other",))
        self.fact("U7.5", "answer", dict(opts)[key] + (" (%s)" % note if note else ""))
        if key == "safe":
            self.grey_line("U7.5", wait=3)
        rc, lines = self.finish_bg(proc, 90, "Waiting for the recorder's RESULT line (about 25 seconds)...")
        t = Table(lines)
        self.table_facts("U7.5", t)
        touch = t.row(mk("row_touch"))
        mh = re.search(r"held (\d+) ms\)", touch[1]) if touch else None
        self.fact("U7.5", "hold", "%s ms" % mh.group(1) if mh else "not seen")
        stops = self.table_stops(t)
        if stops:
            return Outcome(STOP, "The recorder said STOP: %s." % "; ".join(stops), STOP_DEFAULT)
        if key != "safe":
            self.route("finger", "failed", "%s; touch at start-up: %s" % (dict(opts)[key], row_text(touch) or
                                                                          "not seen"))
            return Outcome(GO_ON, "no safe mode from the finger (recorded); U7.6 starts the keyboard normally")
        ok, what = self.read_through_the_way_back("U7.5")
        self.route("finger", "proven" if ok else "failed", "SAFE MODE (finger); %s" % what)
        return Outcome(PASS if ok else GO_ON, "the finger hold: %s; U7.6 replugs the keyboard" % what)

    def s_U7_6(self):
        self.say("A normal power-on with nothing on the screen. The recorder times the start; m80fw 0.1.1's finger "
                 "window adds about a second to it.")
        self.press_enter()
        if not self.session_alive():
            o = self.start_session()
            if o:
                return o
        self.link_mark = self.log_size()
        args = [PORT_GLOB, os.path.join(self.first_dir, "power-on.log"), "--image", self.img]
        self.stop_recorder()
        self.ui.hold()
        try:
            proc = self.start_bg("bootlog.sh", args)
            self.add_log(args[1])
            ready = self.recorder_ready(proc, 30)
            if ready is None:
                self.ui.release()
                self.stop_recorder()
                return Outcome(STOP, "The recorder did not get ready.", self.replug_note(new=True) + " Keep the report.")
            self.say("Unplug the keyboard now. Wait for the guide to say plug in.", "bold")
            if ready == "present":
                if not proc.wait_line([mk("bl_gone")], self.w(300)):
                    self.ui.release()
                    self.finish_bg(proc, 10, "The recorder ended:")
                    return Outcome(STOP, "The recorder did not see the keyboard go away.", STOP_DEFAULT)
            else:
                self.press_enter("go on once it is unplugged")
            self.ui.countdown(5, "Wait 5 seconds", self.scale)
        finally:
            self.ui.release()
        self.say("Hands off the screen.", "bold")
        self.say("Plug the keyboard in now.", "bold")
        proc.wait_line([mk("bl_appeared")], self.w(300))
        self.ui.countdown(30, "Watch the screen. The home screen should appear within 30 seconds", self.scale,
                          skippable=True)
        opts = [("home", "the m80fw home screen"), ("finger", "SAFE MODE: A finger was on the screen (nobody touched "
                                                              "it)"), ("other", "something else")]
        key, note = self.menu("What is on the screen?", opts, need_note=("other",))
        self.fact("U7.6", "answer", dict(opts)[key] + (" (%s)" % note if note else ""))
        rc, lines = self.finish_bg(proc, 90, "Waiting for the recorder to finish (15-30 seconds after plugging in)...")
        t = Table(lines)
        self.table_facts("U7.6", t)
        stops = self.table_stops(t)
        if stops:
            return Outcome(STOP, "The recorder said STOP: %s." % "; ".join(stops), STOP_DEFAULT)
        if key == "finger":
            o = self.finger_rule()
            if o.result == STOP:
                return o
        elif key == "other":
            return Outcome(STOP, "Something else on the screen: %s" % note, STOP_DEFAULT)
        if not self.wait_linked(self.link_mark, 30):
            self.fact("U7.6", "linked again", "no")
        st = t.row(mk("row_startup"))
        return Outcome(PASS if key == "home" and t.verdict == "OK" else GO_ON,
                       "normal power-on: %s" % (st[1] if st else "start-up time not seen"))

    def s_U7_7(self):
        """m80fw 0.2.0's trigger 5 (docs/contracts/safemode, hw-fix2): a finger held still on the home screen for 3 s,
        put down within 10 s of Home appearing, restarts into safe mode ("home_hold"). Through the link: the restart,
        the device's own "home hold:" lines in m80d's log, the screen, then Start normally and the link again."""
        o = self.proof_start("U7.7")
        if o:
            return o
        self.say("The second way into safe mode with the hands (m80fw 0.2.0): a finger held still on the home screen "
                 "for 3 seconds, within 10 seconds of the home screen appearing.")
        self.press_enter()
        mark = self.log_size()
        rc, _ = self.run("ctl.sh", ["reboot"])
        if rc != 0:
            self.route("home_hold", "failed", "ctl.sh reboot failed (exit %s)" % rc)
            return Outcome(GO_ON, "the restart command failed (recorded); the home hold was not tried")
        self.say("The keyboard restarts. As soon as the home screen is back, put one finger flat on the middle of the "
                 "screen and keep it still until the screen changes (about 3 seconds).", "bold")
        self.ui.countdown(12, "Watch for the home screen, then hold the finger still", self.scale, skippable=True)
        self.say("Lift your finger now.", "bold")
        opts = [("safe", self.safe_screen_label("title_home")), ("home", "still the home screen"),
                ("other", "something else")]
        key, note = self.menu("What is on the screen?", opts, need_note=("other",))
        self.fact("U7.7", "answer", dict(opts)[key] + (" (%s)" % note if note else ""))
        h = self.device_facts(mark).home_hold
        seen = ("held %s ms, down %s ms after Home appeared, moved %s px" % h["fired"] if "fired" in h else
                "window over: %s presses, longest %s ms, last %s" % h["over"] if "over" in h else
                "armed, no hold logged" if "armed" in h else "not in m80d's log")
        self.fact("U7.7", "home hold", seen)
        if key != "safe":
            self.route("home_hold", "failed", "%s; home hold: %s" % (dict(opts)[key], seen))
            if key == "other":
                return Outcome(STOP, "Something else on the screen: %s" % note, STOP_DEFAULT)
            return Outcome(GO_ON, "no safe mode from the home hold (recorded)")
        self.grey_line("U7.7", wait=3)
        mark2 = self.log_size()
        self.say("Tap '%s' on the screen (a finger left on the glass is ignored by the next start)." %
                 FW.T("btn_start"), "bold")
        yes, _ = self.yes_no("Did the m80fw home screen come?")
        if not yes:
            self.route("home_hold", "failed", "SAFE MODE (home hold; %s), but no home screen after Start normally" % seen)
            o = self.replug_home("U7.7")
            if o:
                return o
            return Outcome(GO_ON, "the home hold gave safe mode; Start normally did not bring the home screen "
                                  "(recorded; a replug did)")
        self.fact("U7.7", "linked again", "yes" if self.wait_linked(mark2, 30) else "not within 30 s")
        self.route("home_hold", "proven", "SAFE MODE (home hold; %s); Start normally gave the home screen" % seen)
        return Outcome(PASS, "the home hold: safe mode, then Start normally (%s)" % seen)

    # -- section 7 -----------------------------------------------------------------------------------------------------

    ROUTES = [("a", "a. m80fw 0.1.1 or later runs and m80d is (or can be) linked"),
              ("b", "b. the safe-mode screen shows (m80fw 0.1.1 or later)"),
              ("c", "c. m80fw runs but there is no link"),
              ("d", "d. the screen is dark, or it keeps restarting"),
              ("e", "e. the stock firmware runs"),
              ("f", "f. whatever the firmware does, and when none of a-d works (m80fw 0.1.0: reboot --mode "
                    "bootloader and safe mode do not reach download mode): catch the console at power-on"),
              ("none", "none of these works any more")]

    def linked_version(self, sid):
        """`ctl.sh status` while linked: (fw, fw_ver) from its device line, (None, None) if it has none."""
        rc, lines = self.run("ctl.sh", ["status"])
        dev = next((ln for ln in lines if re.match(r"^device\s", ln)), "")
        self.fact(sid, "device", dev.strip() or "no device line (exit %s)" % rc)
        m = re.match(r"^device\s+(\S+)\s+(\S+)", dev)
        return (m.group(1), m.group(2)) if rc == 0 and m else (None, None)

    F_BAD_LIMIT = 3                # catch.sh failures that are not a lost race before route f counts as ruled out

    def f_state(self):
        """Route f's record in this restore run: lost races (normal, f stays offered) and other failures."""
        return self.state.setdefault("restore_f", {"lost": 0, "bad": 0, "seen": []})

    def f_ruled_out(self):
        return self.f_state()["bad"] >= self.F_BAD_LIMIT

    def routes_left(self):
        """The 7.1 routes still worth offering: every route not tried yet, and f until it is ruled out (catch.sh is a
        race: losing it is normal, so it is never used up by a lost race)."""
        tried = self.state.setdefault("restore_tried", [])
        return [o for o in self.ROUTES if (o[0] not in tried or (o[0] == "f" and not self.f_ruled_out()))]

    def s_7_1(self):
        tried = self.state.setdefault("restore_tried", [])
        route = self.state.get("restore_route")
        self.state["restore_route"] = None
        if route and (route not in tried or (route == "f" and not self.f_ruled_out())):
            self.say("The checklist says: start at 7.1 %s." % route, "bold")
        else:
            opts = self.routes_left()
            if len(opts) == 1:
                self.say("Every route has been tried.")
                return self.to_7_5()
            self.say("Use the first of these that fits.")
            route, _ = self.menu("What does the keyboard do now?", opts)
        if route == "none":
            return self.to_7_5()
        if route not in tried:
            tried.append(route)
        self.state["restore_last"] = route
        self.fact("7.1", "route", route)
        if route == "a":
            o = self.ensure_session(False)
            if o is None:
                self.link_mark = self.session_start if hasattr(self, "session_start") else 0
                o = self.need_link()
            if o is not None:
                self.say("No link. Pick another route (c: start with a finger held).")
                self.stop_session()
                return Outcome(REDO, "route a: no link", redo=["7.1"])
            fw, ver = self.linked_version("7.1")
            vt = FW.version_tuple(ver)
            if fw == "m80fw" and vt is not None and vt < FIRST_FLASH_VERSION:
                self.say("m80fw %s runs: its 'reboot --mode bootloader' restarts it normally and its safe mode has no "
                         "USB console after a restart. Route f (catch.sh) next." % ver, "bold")
                self.stop_session()
                self.state["restore_route"] = "f"
                return Outcome(REDO, "route a: m80fw %s has no working flash mode; route f next" % ver, redo=["7.1"])
            self.press_enter("restart it into flash mode")
            rc, _ = self.run("ctl.sh", ["reboot", "--mode", "bootloader"])
            if rc != 0:
                return Outcome(REDO, "route a: the reboot command failed", redo=["7.1"])
            self.stop_session()
        elif route == "b":
            self.say("Nothing to tap: the restore tool restarts the chip itself. (Tap 'Flash mode' only if 7.2 lists no "
                     "USB console.)", "bold")
            self.press_enter("go on")
        elif route == "c":
            if not self.finger_start():
                return Outcome(REDO, "route c: no safe-mode screen", redo=["7.1"])
        elif route == "d":
            self.say("Leave it plugged in for 2 minutes. After 3 failed starts m80fw enters safe mode by itself.",
                     "bold")
            self.ui.countdown(120, "Waiting", self.scale)
        elif route == "e":
            self.say("On the keyboard: Settings -> Enter Flash Mode -> Confirm.", "bold")
            self.press_enter("go on once you have done it")
        elif route == "f":
            return self.route_f()
        return Outcome(PASS, "route %s" % route)

    def route_f(self):
        """7.1 f: catch.sh. Retryable: a lost race is normal (one unplug/plug-in per try)."""
        f = self.f_state()
        self.say("catch.sh will ask you to unplug and plug the keyboard in. Follow its own prompts: it resets the chip "
                 "into the downloader the moment the console appears. (Tries so far in this restore: %d lost race(s), "
                 "%d other failure(s).)" % (f["lost"], f["bad"]), "bold")
        self.press_enter("run catch.sh")
        kind, port, what = self.catch_once("7.1")
        f["seen"].append(what)
        self.fact("7.1", "catch.sh", "; ".join(f["seen"]))
        if kind in ("caught", "present"):
            self.values["PORT"] = port
            self.fact("7.1", "PORT", port)
            return Outcome(PASS, "route f: %s (PORT=%s)" % ("caught the console at power-on" if kind == "caught" else
                                                            "a USB console was on the bus already", port))
        if kind == "many":
            return Outcome(STOP, "More than one USB console (303a:1001) is on the bus.", self.MANY_CONSOLES)
        if kind == "m80d":
            return Outcome(STOP, "catch.sh refused: an m80d is running.",
                           "Quit the other m80d (pgrep -lx m80d shows it), then type CONTINUE on the next run.")
        if kind == "lost":
            f["lost"] += 1
            self.say("m80fw won the race this time: nothing changed on the keyboard. That is normal. Pick f again for "
                     "another try (one unplug/plug-in per try; a USB port on the Mac itself, no hub, helps).", "bold")
        else:
            f["bad"] += 1
            self.say("catch.sh did not get the console this time (%s). Check the cable (straight into the Mac). Pick f "
                     "again%s." % (what, "" if not self.f_ruled_out() else ": it has now failed %d times without a "
                                   "race to lose, so it is no longer offered" % f["bad"]))
        self.save()
        return Outcome(REDO, "route f: catch.sh %s" % what, redo=["7.1"])

    def finger_start(self):
        self.say("Unplug the keyboard now.", "bold")
        self.press_enter("go on once it is unplugged")
        self.say("Plug the keyboard in, then at once put one finger flat on the middle of the screen and keep it "
                 "there. (A finger already resting on the glass before the plug goes in is not seen on this unit.)",
                 "bold")
        self.press_enter("go on once it is plugged in and the finger is on the screen (keep it there)")
        self.ui.countdown(5, "Keep the finger there", self.scale)
        self.say("Lift your finger now.", "bold")
        yes, _ = self.yes_no("Does the safe-mode screen show?")
        return yes

    def no_route(self):
        f = self.f_state() if self.state is not None else {"lost": 0, "bad": 0, "seen": []}
        if not self.f_ruled_out():
            return ("Route f is still the way back: catch.sh does not depend on the installed firmware, and losing its "
                    "race is normal (%d lost so far). Run %s --restore again, type CONTINUE and pick f, as often as it "
                    "takes; one unplug/plug-in per try, straight into the Mac. Keep the report if it never wins."
                    % (f["lost"], self.command()))
        return ("No route gave a USB console, and catch.sh failed %d times in a way that is not a lost race (%s): the "
                "chip's own console did not appear or did not answer at power-up. STOP. Do not try anything else. Keep "
                "it plugged in and keep the report." % (f["bad"], "; ".join(f["seen"][-3:])))

    def s_7_2(self):
        self.press_enter()
        port, problem = self.ports("7.2")
        if port:
            return Outcome(PASS, "PORT=%s" % port)
        if self.state.get("restore_last") == "d" and "d2" not in self.state["restore_tried"]:
            self.state["restore_tried"].append("d2")
            self.say("Still no USB console after those 2 minutes: route d2.", "bold")
            self.finger_start()
            port, problem = self.ports("7.2")
            if port:
                return Outcome(PASS, "PORT=%s (route d2)" % port)
        if problem == "many":
            return Outcome(STOP, "More than one USB console is connected.", STOP_DEFAULT)
        left = [o for o in self.routes_left() if o[0] != "none"]
        if not left:
            return self.to_7_5()
        return Outcome(REDO, "no USB console: pick another route in 7.1", redo=["7.1"])

    def to_7_5(self):
        """No route in 7.1 gives a USB console that stays: step 7.5 (STOP)."""
        for sid in ("7.1", "7.2", "7.3", "7.4"):
            self.state["restore_done"][sid] = {"step": sid, "result": SKIPPED, "reason": "not reached: no route"}
        self.state["restore_done"].pop("7.5", None)
        return Outcome(REDO, "no route in 7.1 gives a USB console that stays: step 7.5")

    def s_7_3(self):
        missing = self.backup_files()
        if missing:
            return Outcome(STOP, "No backup: %s missing." % ", ".join(missing), STOP_DEFAULT)
        try:
            meta = json.load(open(self.bak + ".json", encoding="utf-8"))
        except (OSError, ValueError):
            meta = {}
        if self.counter("7.3 interrupted"):
            self.say("The last restore was interrupted. Do not unplug. This runs the same command again.", "warn")
        self.say("")
        self.say("THIS STEP WRITES EVERYTHING ON THE KEYBOARD.", "warn")
        self.say("  What:     the backup's bootloader, partition table and every partition, including the stored "
                 "settings as they were at the backup")
        self.say("  From:     %s (+ .json, %s)" % (self.bak, meta.get("date", "date ?")))
        self.say("  SHA-256:  %s" % meta.get("sha256", "?"))
        self.say("  To port:  %s" % self.values.get("PORT"))
        self.say("  While it says RESTORING: do not unplug the keyboard. Ctrl-C does not stop it.")
        if not self.gate("RESTORE", "To write, type RESTORE and press Enter. Anything else cancels: "):
            raise Paused("7.3 cancelled at the write gate")
        rc, lines = self.run("restore-stock.sh", [self.values["PORT"], self.bak, "--yes-flash"], shield=True)
        return self.judge_restore(rc, lines)

    def judge_restore(self, rc, lines):
        started = any(ln.startswith(mk("restoring")) for ln in lines)
        if rc == 0 and any(ln.startswith(mk("restore_ok")) for ln in lines):
            return Outcome(PASS, "all regions restored and verified by read-back")
        if any(ln.startswith((mk("restore_interrupted"), mk("restore_verify_failed"))) for ln in lines):
            self.counter("7.3 interrupted", 1)
            return Outcome(REPEAT, "RESTORE INTERRUPTED or VERIFY FAILED: do not unplug; the same command again until "
                                   "it says OK")
        if any(ln.startswith(mk("refused")) for ln in lines):
            return Outcome(STOP, "REFUSED%s." % (" after RESTORING" if started else ": nothing was written"),
                           ("Do not unplug. " if started else "") + STOP_DEFAULT)
        if any(ln.startswith(mk("failed")) for ln in lines) and not started:
            if self.counter("7.3 failed", 1) >= 2:
                return Outcome(STOP, "FAILED twice.", STOP_DEFAULT)
            return Outcome(REDO, "FAILED before RESTORING: nothing was written; ports.sh and 7.3 again",
                           redo=["7.2"])
        return Outcome(STOP, "The guide could not read the result (exit %s)." % rc, "Do not unplug. " + STOP_DEFAULT)

    def s_7_4(self):
        self.unplug_replug(wait=5)
        yes, _ = self.yes_no("Does the stock screen (0.13.4) show, with your settings as they were at the backup?")
        if not yes:
            return Outcome(STOP, "No stock screen after the restore.", STOP_DEFAULT)
        self.state["restore_done"]["7.5"] = {"step": "7.5", "result": SKIPPED, "reason": "not needed"}
        return Outcome(PASS, "stock firmware runs")

    def s_7_5(self):
        if not self.f_ruled_out():
            return Outcome(STOP, "No route in 7.1 has given a USB console yet; route f (catch.sh) can still win.",
                           self.no_route())
        return Outcome(STOP, "No route in 7.1 gave a USB console that stays.", self.no_route())

    # -- the end: cleanup and report -----------------------------------------------------------------------------------

    def cleanup(self):
        if self.fg is not None and self.fg.running():
            if self.fg.writer:                    # never interrupt a write, whatever went wrong in the guide
                self.say("A write is still running. Waiting for it to end; do not unplug the keyboard.", "warn")
                self.fg.wait_exit(3600)
            else:
                self.fg.stop(first=signal.SIGINT, grace=10)
        self.stop_recorder()
        self.stop_session()

    def report(self, status):
        st = self.state or self.new_state()
        upd = self.flow == "update"
        out = []
        add = out.append
        if upd:
            add("MASS80 update to m80fw %s: guide report" % self.update_version)
        else:
            add("MASS80 first flash: guide report")
        add("Written %s by %s. The guide has run on one keyboard only (its owner's)." % (now_iso(), self.command()))
        add("Status: %s" % status)
        if st.get("stop"):
            s = st["stop"]
            add("STOP at step %s: %s" % (s["step"], s["reason"]))
            add("  %s" % s["instruction"])
        if st.get("back_to_stock"):
            b = st["back_to_stock"]
            add("BACK TO STOCK at step %s: %s (run %s --restore)" % (b["step"], b["reason"], self.command()))
        add("")
        add("Values")
        for k in ("IMG", "BAK", "PORT", "SHA", "SHORT", "BUILD", "VERSION"):
            if k in st["values"]:
                add("  %-7s %s" % (k, st["values"][k]))
        add("")
        add("Values to report")
        for sid, key in (UPDATE_REPORT_FACTS if upd else REPORT_FACTS):
            v = st["facts"].get(sid, {}).get(key)
            add("  %-5s %-26s %s" % (sid, key, v if v is not None else "not seen"))
        add("")
        add("Steps")
        for rec in st["history"]:
            add("  %-6s %-14s %s%s" % (rec["step"], rec.get("result", "?"), rec.get("title", ""),
                                       (" -- " + rec["reason"]) if rec.get("reason") else ""))
            for k, v in rec.get("values", {}).items():
                if isinstance(v, list):
                    add("           %s:" % k)
                    for x in v:
                        add("             %s" % x)
                else:
                    add("           %s: %s" % (k, v))
            for a in rec.get("answers", []):
                add("           Q: %s  A: %s%s" % (a["q"], a["a"], ("  note: " + a["note"]) if a.get("note") else ""))
        if st.get("pending"):
            add("  %-6s %-14s (it was running when the guide ended)" % (st["pending"], "UNFINISHED"))
        add("")
        if upd:
            add("What the update proves (docs/FIRST-FLASH.md U8)")
        else:
            add("Unknowns to settle on first boot (docs/FIRST-FLASH.md section 8)")
        for q, by, sources in (UPDATE_UNKNOWNS if upd else UNKNOWNS):
            add("  %s" % q)
            add("    settled by: %s" % by)
            for sid, key in sources:
                f = st["facts"].get(sid, {})
                v = f.get(key)
                add("    %-6s %s: %s" % (sid, key, v if v is not None else "not in its table" if "RESULT" in f
                                         else "not seen"))
        add("")
        add("Logs and files")
        for p in st.get("logs", []):
            add("  %s%s" % (p, "" if os.path.exists(p) else "  (not there)"))
        for p in st.get("transcripts", []):
            add("  %s" % p)
        add("  %s" % self.state_path)
        if self.last_output:
            add("")
            add("Output of the last command")
            for ln in self.last_output[-80:]:
                add("  | %s" % ln)
        if upd:
            out.extend(self.update_tables(st))
        tmp = self.report_path + ".tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            f.write("\n".join(out) + "\n")
        os.replace(tmp, self.report_path)
        return self.report_path

    def update_tables(self, st):
        """The update report's end: the routes as proven (or not) on this keyboard, and the firmware lane's numbers."""
        out = ["", "Routes on this keyboard (m80fw %s)" % self.update_version]
        routes = st.get("routes", {})
        for key, what in ROUTE_NAMES:
            tries = [dict(t) for t in routes.get(key, [])]
            for t in tries:                       # recorded before "0 lines" counted as a console that came back
                if key == "restart_console" and t["result"] == "failed" and console_came_back(t["seen"]):
                    t["result"], t["seen"] = "proven", t["seen"] + " (re-read: the console came back)"
            verdict = ("PROVEN" if any(t["result"] == "proven" for t in tries) else "FAILED" if tries else
                       "not tried")
            out.append("  %-10s %s" % (verdict, what))
            for t in tries:
                out.append("             %s %s: %s" % (t["step"], t["result"], t["seen"]))
        out.append("  catch.sh needs nothing from the firmware: it stays the way back whatever is PROVEN above.")
        facts = st.get("facts", {})
        out += ["", "Numbers for the firmware lane"]
        rows = [("touch first report", [("U6.4", "touch first report"), ("U6.8", "touch first report"),
                                        ("U7.5", "touch first report"), ("U7.6", "touch first report")]),
                ("finger held (U7.5)", [("U7.5", "touch at start-up"), ("U7.5", "hold")]),
                ("m80d 'link lost' after reboot", [("U7.1", "link lost"), ("U7.2", "link lost"),
                                                   ("U7.3", "link lost"), ("U7.4", "link lost")]),
                ("m80d linked again", [("U7.1", "linked again"), ("U7.2", "linked again"), ("U7.3", "linked again")]),
                ("console after the command", [("U7.1", "console appeared"), ("U7.2", "console appeared"),
                                               ("U7.3", "console appeared")]),
                ("USB layer that acted", [("U6.4", "USB layer that acted"), ("U7.1", "USB layer that acted"),
                                          ("U7.2", "USB layer that acted"), ("U7.3", "USB layer that acted"),
                                          ("U7.4", "USB layer that acted")]),
                ("USB host reset the console", [("U7.1", "USB host"), ("U7.2", "USB host"), ("U7.4", "USB host")]),
                ("start-up time", [("U6.4", "start-up time"), ("U7.6", "start-up time")]),
                ("catch.sh", [("U2.2", "catch.sh")])]
        for name, sources in rows:
            out.append("  %s" % name)
            for sid, key in sources:
                v = facts.get(sid, {}).get(key)
                out.append("    %-6s %s" % (sid, v if v is not None else "not seen"))
        return out

    def status_text(self):
        self.state = None
        if not os.path.isfile(self.state_path):
            return "No session yet (%s does not exist). Run %s to start." % (self.state_path, self.command())
        with open(self.state_path, encoding="utf-8") as f:
            st = json.load(f)
        lines = ["State: %s (started %s)" % (self.state_path, st.get("started"))]
        if st.get("stop"):
            lines.append("STOPPED at step %s: %s" % (st["stop"]["step"], st["stop"]["reason"]))
        if st.get("back_to_stock"):
            lines.append("BACK TO STOCK at step %s: run %s --restore" % (st["back_to_stock"]["step"], self.command()))
        if st.get("restored"):
            lines.append("Restored to stock at %s." % st["restored"])
        for sid in self.ids():
            r = st.get("done", {}).get(sid)
            lines.append("  %-6s %-8s %s" % (sid, r["result"] if r else "-", ALL_STEPS[sid].title))
        nxt = next((s for s in self.ids() if s not in st.get("done", {})), None)
        lines.append("Next: %s" % (("step %s" % nxt) if nxt else "nothing; %s are done" % (
            "U1-U7" if self.flow == "update" else "sections 1-6")))
        for k in ("PORT", "SHA", "BUILD", "VERSION"):
            if k in st.get("values", {}):
                lines.append("  %s=%s" % (k, st["values"][k]))
        return "\n".join(lines)

    # the first flash's steps the update flow runs as they are, under its own numbers (UPDATE_ALIAS)
    s_U1_2, s_U1_3, s_U1_4, s_U1_5, s_U1_6 = s_1_2, s_1_3, s_1_4, s_1_5, s_1_6
    s_U5_2, s_U5_3 = s_3_2, s_3_3
    s_U6_1, s_U6_2, s_U6_3, s_U6_4, s_U6_5 = s_4_1, s_4_2, s_4_3, s_4_4, s_4_5
    s_U6_6, s_U6_7, s_U6_8, s_U6_9, s_U6_10 = s_5_1, s_5_2, s_5_3, s_5_5, s_5_6


def main(argv=None):
    ap = argparse.ArgumentParser(prog="first-flash.sh", description="The guided first flash (docs/FIRST-FLASH.md); "
                                 "with --update, Part 2: flash a newer m80fw over m80fw and prove it.")
    ap.add_argument("--tools-dir", help="the tools directory (default tools/hw; for tests)")
    ap.add_argument("--update", action="store_true", help="Part 2: an m80fw is installed; flash a newer one and prove "
                    "its fixes (state in ~/m80-update-<version>)")
    g = ap.add_mutually_exclusive_group()
    g.add_argument("--status", action="store_true", help="where the session stands; runs nothing")
    g.add_argument("--restore", action="store_true", help="section 7: back to stock")
    g.add_argument("--from-start", action="store_true", help="begin again (the old state is moved aside)")
    a = ap.parse_args(argv)
    guide = Guide(a.tools_dir, transcript=not a.status, flow="update" if a.update else "first")
    if a.status:
        print(guide.status_text())
        return EXIT_OK
    if a.from_start:
        t = stamp()
        for p in (guide.state_path, guide.report_path):
            if os.path.exists(p):
                base, ext = os.path.splitext(p)
                os.replace(p, "%s.%s%s" % (base, t, ext))
                guide.say("Moved aside: %s -> %s.%s%s (nothing deleted)" % (p, base, t, ext))
    old = {}

    def interrupt(signum, _frame):
        raise KeyboardInterrupt
    for s in (signal.SIGTERM, signal.SIGHUP):
        old[s] = signal.signal(s, interrupt)
    status, rc = "unfinished", EXIT_PAUSED
    try:
        rc = guide.run_restore() if a.restore else guide.run_main()
        status = {EXIT_OK: "finished" if not a.restore else "restored to stock", EXIT_STOP: "STOPPED",
                  EXIT_BACK: "BACK TO STOCK needed"}.get(rc, "rc %d" % rc)
    except (KeyboardInterrupt, Interrupted):
        rc, status = EXIT_INTERRUPTED, "interrupted (Ctrl-C)"
        guide.say("")
        guide.say("Interrupted. Stopping what the guide started.", "warn")
    except Paused as e:
        rc, status = EXIT_PAUSED, "paused: %s" % e
        guide.say("Paused (%s). Nothing more was run. Run %s%s again to go on." % (
            e, guide.command(), " --restore" if a.restore else ""))
    finally:
        for s in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            signal.signal(s, signal.SIG_IGN)       # cleanup and report are not interrupted
        try:
            guide.cleanup()
        finally:
            if guide.state is not None:
                if guide.rec is not None:
                    guide.rec.update(result="INTERRUPTED" if rc == EXIT_INTERRUPTED else "PAUSED", ended=now_iso(),
                                     reason=status)
                    guide.state["history"].append(guide.rec)
                    guide.rec = None
                guide.save()
            path = guide.report(status)
            guide.say("")
            guide.say("Report: %s" % path, "bold")
    return rc


if __name__ == "__main__":
    sys.exit(main())
