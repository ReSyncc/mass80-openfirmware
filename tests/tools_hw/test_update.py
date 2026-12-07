"""tools/hw/update.sh (hw_update.py): the short update for later firmware, against a fake keyboard built from the existing
fakes -- conftest.FakeTool for esptool (so flash-app / info / the port guard run as they are), test_catch's port world
and link for the real catch, test_preflight.Build for the real preflight, test_firstboot.status for m80ctl, and m80d's
log lines as the guide reads them. Nothing opens a port or starts a real tool."""
import datetime
import json
import os

import pytest

import hw_backup
import hw_catch as K
import hw_common as C
import hw_update as UP
from conftest import FakeTool, build_flash, build_image
from hw_esptool_wrapper import PortIdentity
from test_catch import FakeLink as CatchLink, World as CatchWorld
from test_firstboot import status
from test_preflight import Build

HW = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "tools", "hw"))
NAME = "/dev/cu.usbmodem21401"
CONSOLE = PortIdentity(NAME, 0x303A, 0x1001, "USB JTAG/serial debug unit")
LINKP = PortIdentity(NAME, 0x303A, 0x4001, UP.M80FW_PRODUCT)
STOCKP = PortIdentity(NAME, 0x303A, 0x4001, "Espressif Device")
OTHER = PortIdentity("/dev/cu.usbmodem9101", 0x303A, 0x1001, "USB JTAG/serial debug unit")
MATRIX = PortIdentity("/dev/cu.usbmodem21403", 0x4D57, 0x0080, "Mass 80")


def m80d_delay(attempt):
    """m80d's reconnect wait after failed attempt n (host/crates/m80-link supervisor.rs delay_for, LinkConfig defaults:
    backoff_initial 250 ms, doubled per attempt, backoff_max 30 s -- m80d-session.sh's config does not change it)."""
    return min(0.25 * (1 << min(attempt - 1, 16)), 30.0)


class Keyboard:
    """The keyboard and the Mac, faked: what runs (mode), what is installed, what the host's tools would answer."""

    def __init__(self, tmp, installed="0.1.1", image="0.1.2", flash_mode_works=True, catches=("win",)):
        self.tmp = tmp
        self.build = Build(tmp / "pf", version=image)                 # the real preflight's fake build directory
        self.repo = str(self.build.repo)
        self.image = self.build.image
        self.image_bid = self.build.elf_sha.hex()[:16]
        self.home = tmp / "home"
        self.bak = str(self.home / "m80-backup" / "stock-0.13.4.bin")
        os.makedirs(os.path.dirname(self.bak))
        stock = bytearray(build_flash())
        app = build_image(seed=99, seg_len=5000, project=b"smartKeyboard", version=b"0.13.4")
        stock[0x10000:0x10000 + len(app)] = app
        C.run_cli(lambda a: hw_backup.main(a, tool_factory=lambda p, allowed_writes=(): FakeTool(
            p, allowed_writes, flash=bytes(stock))), ["fake", self.bak])
        old = build_image(freq_nibble=0x0, elf_sha256=bytes(range(32)), version=installed.encode(), seed=5)
        self.flash = bytearray(stock)
        self.flash[0x10000:0x10000 + len(old)] = old
        self.installed, self.installed_bid = installed, bytes(range(32)).hex()[:16]
        self.mode = "app"                       # app (m80fw runs) | flash (flash mode) | rom (downloader) | stock
        self.flash_mode_works = flash_mode_works
        self.catches = list(catches)            # per catch.sh run: win | lost | never
        self.owner_m80d = False
        self.agent = False
        self.second_console = False
        self.mac = "a0:b1:c2:d4:e5:f6"
        self.tool_cls = FakeTool
        self.answers = []
        self.asked = []
        self.calls = []                          # (what, args)
        self.session_log = None
        self.t = 0.0
        self.session = False
        self.reset_starts_app = True
        self.runs_build = None                   # the build the restarted keyboard reports (None: the image's)
        self.layer_b = False                     # flash mode's console leaves the bus 2-3.5 s in, then comes back
        self.t_flash = None
        self.taken_at = None                     # the fake time esptool first reached the console
        # after the write: what the reset shows before m80fw's port comes (None: m80fw at once), e.g. ("rom", 1.5): the
        # ROM's console for 1.5 s, ("off", 17): nothing on the bus for 17 s
        self.reset_shows = None
        self.boot_console_s = 1.0                # the ROM's console at every power-on, before m80fw takes the connector
        self.replugs = []                        # the owner, per replug request: (after s, unplugged s, app | rom)
        self.prompts = []                        # the fake times of the replug requests the owner acted on
        self.events = []                         # (fake time, fn): the owner's hands and the keyboard's starts
        self.t_reset = None
        self.linked_at = []                      # the fake times the session m80d linked
        self.session_linked = False
        self.next_try = None                     # the session m80d's next connect attempt (fake time) and its number
        self.attempt = 0

    # -- the Host interface ---------------------------------------------------------------------------------------------
    def pgrep_m80d(self):
        return (True, "4242 m80d") if self.owner_m80d else (False, "")

    def bins_missing(self):
        return []

    def launch_agent(self):
        return self.agent

    def tool(self, name, args, timeout=300):
        self.calls.append((name, list(args)))
        if name == "preflight.sh":
            rc, out = self.build.run()
            return rc, out
        assert name == "ctl.sh", name
        linked = self.session and self.session_linked and self.mode == "app"
        if args == ["--json", "status"]:
            st = status(6, 1, fw_ver=self.installed) if linked else status(state="waiting")
            # as the real ctl.sh: the JSON on stdout, then its echoed command line from stderr
            return 0, json.dumps(st, indent=2) + "\n+ m80ctl --socket /tmp/m80-update/m80d.sock --json status\n"
        if args == ["reboot", "--mode", "bootloader"]:
            if not linked:
                return 1, "m80ctl: device not linked"
            if UP.FW.version_tuple(self.installed) >= (0, 1, 1) and self.flash_mode_works:
                self.mode, self.t_flash = "flash", self.t
            return 0, "device restarting (bootloader)"
        raise AssertionError("ctl.sh %s is not something update.sh sends" % args)

    def ts(self):
        return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ")

    def start_session(self, log_path):
        self.calls.append(("m80d-session.sh", []))
        self.session, self.session_log, self.session_linked = True, log_path, False
        self.attempt, self.next_try = 1, self.t              # a new m80d tries at once
        self.m80d_tries()

    def m80d_tries(self):
        """The session m80d's connect attempts due by now: each opens m80fw's port if it is on the bus (and links),
        else waits m80d_delay(attempt) for the next."""
        while self.session and not self.session_linked and self.next_try <= self.t:
            if self.mode == "app":
                self.session_linked = True
                self.linked_at.append(self.next_try)
                with open(self.session_log, "a") as f:
                    f.write("%s  INFO m80_link::supervisor: linked generation=1 fw=m80fw fw_ver=%s "
                            "device_id=a0b1c2d4e5f6 max_frame=4096 caps=[] boot_id=Some(1)\n" % (self.ts(), self.installed))
                    f.write("%s  INFO device: version %s, build %s-hw lvl=3 tag=m80fw\n" % (
                        self.ts(), self.installed, self.installed_bid))
                return
            self.next_try += m80d_delay(self.attempt)
            self.attempt += 1

    def session_alive(self):
        return self.session

    def stop_session(self):
        self.session = False

    # -- the keyboard's starts and the owner's hands ------------------------------------------------------------------
    def at(self, when, fn):
        self.events.append((when, fn))

    def start_app(self):
        """m80fw starts: the image's build if it is in the slot, else the old one."""
        self.calls.append(("app-start", []))
        self.mode = "app"
        if app_written(self):
            self.installed, self.installed_bid = self.build_version(), self.runs_build or self.image_bid

    def unplug(self):
        self.calls.append(("unplug", []))
        self.mode = "off"

    def plug_in(self, back="app"):
        """A power-on: the ROM's console for boot_console_s, then m80fw (back="app"), or the console stays (back="rom":
        flash mode or safe mode again)."""
        self.calls.append(("plug-in", [back]))
        self.mode = "rom"
        if back == "app":
            self.at(self.t + self.boot_console_s, self.start_app)

    def heard(self, line):
        """The owner reads every line; a replug request (not the closing Next:) is acted on per self.replugs."""
        if "wait 5 seconds" in line and not line.lstrip().startswith("Next:") and self.replugs:
            after, off, back = self.replugs.pop(0)
            self.prompts.append(self.t)
            self.at(self.t + after, self.unplug)
            self.at(self.t + after + off, lambda: self.plug_in(back))

    def ports(self):
        ps = {"app": [LINKP, MATRIX], "flash": [CONSOLE, MATRIX], "rom": [CONSOLE, MATRIX],
              "stock": [STOCKP, MATRIX], "off": [MATRIX]}[self.mode]
        if self.layer_b and self.mode == "flash" and self.t_flash + 2 <= self.t < self.t_flash + 3.5:
            ps = [MATRIX]                       # m80fw's full-reset fallback: off the bus, back as after power-on
        return ps + ([OTHER] if self.second_console else [])

    def esptool(self, port, allowed_writes=()):
        kb = self

        class Tool(self.tool_cls):
            def require_console(self):
                if kb.taken_at is None:
                    kb.taken_at = kb.t
                if kb.mode == "flash":              # the flashing tool's own reset: flash mode -> the ROM downloader
                    kb.mode = "rom"
                self.port_ident = next((p for p in kb.ports() if p.path == self.port), None)
                super().require_console()

            def _write_flash(self, addr, data):
                super()._write_flash(addr, data)
                kb.flash[:] = self.flash

            def hard_reset(self):
                super().hard_reset()
                kb.calls.append(("hard-reset", [self.port]))
                kb.t_reset = kb.t
                if kb.reset_starts_app and bytes(kb.flash[0x10000:0x10000 + len(kb.image)]) == kb.image:
                    if kb.reset_shows:
                        kb.mode = kb.reset_shows[0]
                        kb.at(kb.t + kb.reset_shows[1], kb.start_app)
                    else:
                        kb.mode = "app"
                        kb.installed, kb.installed_bid = kb.build_version(), kb.runs_build or kb.image_bid
        t = Tool(port, allowed_writes, flash=bytes(self.flash), mac=self.mac)
        return t

    def build_version(self):
        return json.load(open(os.path.join(self.repo, "firmware", "build-hw", "project_description.json")))[
            "project_version"]

    def catcher(self, out):
        kb = self
        how = self.catches.pop(0)
        self.calls.append(("catch", [how]))
        w = CatchWorld(start_ports=[LINKP, MATRIX] if self.mode == "app" else [MATRIX])
        if how == "never":
            w.at(0.15, [])
        else:
            window = 1.1 if how == "win" else 0.1
            w.at(0.15, []).at(0.4, [CONSOLE, MATRIX]).switch_at(0.4 + window, [LINKP, MATRIX])
        w.download_ports = [CONSOLE, MATRIX]
        real = K.Catcher(ports=w, link=CatchLink(w), pgrep=lambda: (False, ""), out=out)

        class Run:
            def run(self):
                rc = real.run()
                kb.mode = "rom" if rc == 0 else "app"
                return rc
        return Run()

    def now(self):
        return self.t

    def sleep(self, s):
        end = self.t + s
        while True:                                  # the owner's hands and the starts due meanwhile, in order
            due = sorted((e for e in self.events if e[0] <= end), key=lambda e: e[0])
            if not due:
                break
            self.events.remove(due[0])
            self.t = max(self.t, due[0][0])
            self.m80d_tries()
            due[0][1]()
        self.t = end
        self.m80d_tries()

    def emit(self, out):
        def line(text):
            out.append(text)
            self.heard(text)
        return line

    def ask(self, prompt):
        self.asked.append(prompt)
        return self.answers.pop(0) if self.answers else ""

    def tty(self):
        return False

    # -- running it -----------------------------------------------------------------------------------------------------
    def run(self, answers=("y",), target=None):
        self.answers = list(answers)
        out = []
        up = UP.Updater(self, target, home=str(self.home), out=self.emit(out))
        rc = up.run()
        self.out, self.dir = out, up.dir
        return rc, "\n".join(out)

    def did(self, what):
        return [c for c in self.calls if c[0] == what]


@pytest.fixture
def kb(tmp_path):
    return Keyboard(tmp_path)


def app_written(kb):
    return bytes(kb.flash[0x10000:0x10000 + len(kb.image)]) == kb.image


# ---- the happy paths ---------------------------------------------------------------------------------------------------

def test_happy_path_no_touch(kb):
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    assert out.splitlines()[-2] == "UPDATED: m80fw 0.1.2 (build %s-hw)" % kb.image_bid
    assert kb.did("catch") == [] and ("ctl.sh", ["reboot", "--mode", "bootloader"]) in kb.calls
    assert app_written(kb) and kb.did("hard-reset")
    assert kb.asked == ["Flash? [y/N] "]                          # the one question; no SHA typed
    assert "Installed: m80fw 0.1.1 (build 0001020304050607-hw)" in out
    assert len(out.splitlines()) <= 12, out
    assert os.path.isfile(os.path.join(kb.dir, "update.log")) and kb.dir.startswith(str(kb.home / "m80-updates"))
    log = open(os.path.join(kb.dir, "update.log")).read()
    assert "--expect-sha256 %s" % kb.build.run()[1].split("image SHA-256: ")[1].split()[0] in log
    print(out)


def test_from_0_1_1_to_0_2_0(tmp_path):
    """The owner's next update: 0.1.1 on the unit (flash mode by command proven there), the 0.2.0 image. No hands: flash
    mode by command, the write, the hard reset, the link, version 0.2.0 and the image's build."""
    kb = Keyboard(tmp_path, installed="0.1.1", image="0.2.0")
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    assert out.splitlines()[-2] == "UPDATED: m80fw 0.2.0 (build %s-hw)" % kb.image_bid
    assert kb.did("catch") == [] and ("ctl.sh", ["reboot", "--mode", "bootloader"]) in kb.calls
    assert kb.asked == ["Flash? [y/N] "] and "Installed: m80fw 0.1.1" in out and "New:       m80fw 0.2.0" in out


def test_a_full_reset_in_flash_mode_is_waited_out(tmp_path):
    """The unit, 2026-11-14 (after the Flash mode button): m80fw's layer-b fallback took the console off the bus and
    back a few seconds after it appeared. update.sh takes the console only once it has stayed CONSOLE_SETTLE_S."""
    kb = Keyboard(tmp_path)
    kb.layer_b = True
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    assert kb.taken_at >= kb.t_flash + 3.5 + UP.CONSOLE_SETTLE_S and kb.did("catch") == []
    assert "the console left the bus" in open(os.path.join(kb.dir, "update.log")).read()


def test_flash_mode_without_a_console_falls_back_to_the_catch(tmp_path):
    kb = Keyboard(tmp_path, flash_mode_works=False)
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    assert "Flash mode gave no USB console within 30 s: the catch at power-on instead." in out
    assert [c[1] for c in kb.did("catch")] == [["win"]] and "  Unplug the keyboard now." in out


def test_010_goes_straight_to_the_catch(tmp_path):
    kb = Keyboard(tmp_path, installed="0.1.0")
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    assert ("ctl.sh", ["reboot", "--mode", "bootloader"]) not in kb.calls
    assert "m80fw 0.1.0 has no working flash mode, so the catch at power-on" in out


def test_a_lost_race_then_a_win(tmp_path):
    kb = Keyboard(tmp_path, installed="0.1.0", catches=("lost", "win"))
    rc, out = kb.run(["y", ""])                                    # Enter = try again
    assert rc == UP.EXIT_UPDATED, out
    assert [c[1][0] for c in kb.did("catch")] == ["lost", "win"]
    assert "m80fw won the race (normal: nothing changed). Try again? [Y/n] " in kb.asked[1]


def test_a_lost_race_and_no_retry_flashes_nothing(tmp_path):
    kb = Keyboard(tmp_path, installed="0.1.0", catches=("lost",))
    rc, out = kb.run(["y", "n"])
    assert rc == UP.EXIT_NOT_FLASHED and "STOP: not flashed" in out and not app_written(kb)


# ---- refusals and STOPs --------------------------------------------------------------------------------------------------

def test_the_owner_says_no(kb):
    rc, out = kb.run(["N"])
    assert rc == UP.EXIT_NOT_FLASHED and "Not flashed. Nothing was changed." in out
    assert ("ctl.sh", ["reboot", "--mode", "bootloader"]) not in kb.calls and not kb.did("hard-reset")
    assert kb.mode == "app" and not app_written(kb)


def test_identity_refused_writes_nothing(kb):
    kb.mac = "aa:bb:cc:dd:ee:ff"                                   # not the backup's keyboard
    rc, out = kb.run()
    assert rc == UP.EXIT_STOP, out
    assert "STOP: nothing was written (REFUSED: device MAC aa:bb:cc:dd:ee:ff differs from the backup's" in out
    assert "tools/hw/first-flash.sh --update" in out and not app_written(kb)


def test_a_write_that_fails_says_what_to_do(kb):
    class Cut(FakeTool):
        def __init__(self, *a, **k):
            super().__init__(*a, **k)
            self.fail_write_after = 500
    kb.tool_cls = Cut
    rc, out = kb.run()
    assert rc == UP.EXIT_STOP, out
    assert "STOP: the write started and did not verify (WRITE INTERRUPTED" in out
    assert "do not unplug: run tools/hw/update.sh again now" in out and "never touches the bootloader" in out
    assert not kb.did("hard-reset")


def test_a_second_console_stops_before_anything(kb):
    kb.second_console = True
    kb.mode = "rom"
    rc, out = kb.run()
    assert rc == UP.EXIT_REFUSED, out
    assert "more than one USB console (303a:1001)" in out and "unplug the other Espressif device" in out
    assert [c[0] for c in kb.calls] == ["preflight.sh"] and kb.asked == []


def test_the_owners_m80d_running_is_named(kb):
    kb.owner_m80d = True
    rc, out = kb.run()
    assert rc == UP.EXIT_REFUSED and "an m80d is already running (4242 m80d)" in out and "kill 4242" in out
    assert not kb.did("m80d-session.sh") and kb.asked == []
    kb.agent = True
    rc, out = kb.run()
    assert "login agent dev.m80.m80d" in out


def test_stock_firmware_and_no_backup_are_refused(tmp_path):
    kb = Keyboard(tmp_path)
    kb.mode = "stock"
    rc, out = kb.run()
    assert rc == UP.EXIT_REFUSED and "the stock firmware runs" in out and UP.FIRST in out
    kb2 = Keyboard(tmp_path / "b")
    os.unlink(kb2.bak + ".json")
    rc, out = kb2.run()
    assert rc == UP.EXIT_REFUSED and "no usable stock backup" in out and kb2.asked == []


def test_a_stock_app_found_in_download_mode_is_refused(kb):
    kb.flash[0x10000:0x10000 + 0x2000] = build_flash()[0x10000:0x12000]   # whatever app: the stock one here
    stock = build_image(seed=99, seg_len=5000, project=b"smartKeyboard", version=b"0.13.4")
    kb.flash[0x10000:0x10000 + len(stock)] = stock
    kb.mode = "rom"                                                # no link: the console is on the bus
    rc, out = kb.run()
    assert rc == UP.EXIT_REFUSED and "the stock firmware is installed" in out and not app_written(kb)


def test_no_link_after_the_reset_asks_for_a_replug_then_stops(kb):
    kb.reset_starts_app = False
    rc, out = kb.run()
    assert rc == UP.EXIT_STOP and "Unplug the keyboard, wait 5 seconds, plug it in." in out
    assert "did not link" in out and app_written(kb)


# ---- after the write: the reset, flash mode left behind, the replug (2026-11-16 and 2026-11-19 on the unit) ----------

def lines_after_reset(out):
    lines = out.splitlines()
    return lines[lines.index("Restarting the keyboard...") + 1:-1]          # up to the Log: line


def sha_short(kb):
    sha = kb.build.run()[1].split("image SHA-256: ")[1].split()[0]
    return "%s...%s" % (sha[:8], sha[-8:])


def test_the_normal_path_is_unchanged(kb):
    """The reset brings m80fw back by itself: the session m80d links at its first try, nothing more is said or
    started -- the owner sees exactly the lines of before."""
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    assert out.splitlines()[:-1] == [
        "m80fw update (tools/hw/update.sh). Run on one keyboard only.",
        "Checks: image (preflight), backup, tools, one keyboard: ok.",
        "Installed: m80fw 0.1.1 (build 0001020304050607-hw)",
        "New:       m80fw 0.1.2 (build %s-hw, sha256 %s)" % (kb.image_bid, sha_short(kb)),
        "Into download mode: m80fw 0.1.1's flash mode, by command (no hands needed)...",
        "Download mode: /dev/cu.usbmodem21401.",
        "Writing the app slot (0x10000 only). Do not unplug the keyboard...",
        "  written and verified by read-back (0 s).",
        "Restarting the keyboard...",
        "UPDATED: m80fw 0.1.2 (build %s-hw)" % kb.image_bid]
    assert len(kb.did("m80d-session.sh")) == 2 and kb.linked_at[-1] == kb.t_reset      # no restart of the session
    assert kb.did("unplug") == [] and kb.prompts == []
    log = open(os.path.join(kb.dir, "update.log")).read()
    assert "the m80d session again" not in log and "stayed 6 s" not in log


def test_the_roms_console_at_the_start_is_not_flash_mode(kb):
    """Every start shows the ROM's console first (catch.sh lives on it); m80fw's port follows within about a second.
    That is no reason to ask for anything."""
    kb.reset_shows = ("rom", 1.5)
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    assert lines_after_reset(out) == ["UPDATED: m80fw 0.1.2 (build %s-hw)" % kb.image_bid]
    assert kb.linked_at[-1] == kb.t_reset + 1.75 and len(kb.did("m80d-session.sh")) == 2     # m80d's own 4th try


def test_a_keyboard_back_late_by_itself_does_not_wait_for_m80ds_next_try(kb):
    """m80d's reconnect wait doubles to 30 s: a keyboard back 17 s after the reset would wait until its try at 31.75 s
    (on 2026-11-18 m80d opened the port about 6 s after the keyboard was up). The run starts the session again once
    m80fw's port has been there LINK_GRACE_S: the link comes within that, and nobody is asked anything."""
    kb.reset_shows = ("off", 17)
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    assert lines_after_reset(out) == ["UPDATED: m80fw 0.1.2 (build %s-hw)" % kb.image_bid]
    took = kb.linked_at[-1] - kb.t_reset
    assert 17 + UP.LINK_GRACE_S <= took <= 17 + UP.LINK_GRACE_S + 0.5 < 31.75, took
    assert len(kb.did("m80d-session.sh")) == 3
    assert "without a link: starting the m80d session again" in open(os.path.join(kb.dir, "update.log")).read()


def test_still_in_flash_mode_then_replugged_links(kb):
    """The unit's two failed runs: the write verified, the reset left only the USB console. It is said as soon as the
    console has stayed CONSOLE_SETTLE_S (not after 30 s), with the replug; the owner replugs; the link; UPDATED."""
    kb.reset_starts_app = False                                     # the reset leaves the chip in the downloader
    kb.replugs = [(10, 5, "app")]
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    assert lines_after_reset(out) == [
        "Still in flash mode after the reset (only the USB console /dev/cu.usbmodem21401, no m80fw port). m80fw 0.1.2 "
        "is written and verified by read-back. Unplug the keyboard, wait 5 seconds, plug it in.",
        "Waiting for the replug and the link (up to 5 min)...",
        "  m80fw's port is on the bus (/dev/cu.usbmodem21401); linking...",
        "UPDATED: m80fw 0.1.2 (build %s-hw)" % kb.image_bid]
    assert kb.prompts == [kb.t_reset + UP.CONSOLE_SETTLE_S]
    back = kb.prompts[0] + 10 + 5 + kb.boot_console_s                 # m80fw's port arrives
    assert back <= kb.linked_at[-1] <= back + UP.LINK_GRACE_S + 0.5
    assert len(kb.did("hard-reset")) == 1 and app_written(kb)
    log = open(os.path.join(kb.dir, "update.log")).read()
    assert "stayed 6 s and m80fw's port (303a:4001) did not come" in log
    usb = [ln.split(": ", 1)[1] for ln in log.splitlines() if ln.startswith("USB ") and "after the reset" in ln]
    assert usb[-3:] == ["no console, no link port", "303a:1001 /dev/cu.usbmodem21401 'USB JTAG/serial debug unit'",
                        "303a:4001 /dev/cu.usbmodem21401 'MASS80 Screen (m80fw)'"], usb


def test_replugged_late_still_links(kb):
    """The owner comes back to the keyboard minutes later. The old fixed 90 s (30 s, then 60 s, with m80d's last try at
    about 62 s) could not see this; the replug wait is REPLUG_WAIT_S, and the session is started again when m80fw's
    port arrives, so the link does not wait for m80d's next try either."""
    kb.reset_starts_app = False
    kb.replugs = [(240, 5, "app")]
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    back = kb.prompts[0] + 240 + 5 + kb.boot_console_s
    assert back <= kb.linked_at[-1] <= back + UP.LINK_GRACE_S + 0.5
    assert kb.linked_at[-1] - kb.t_reset > 90                      # beyond the old 90 s
    assert len(kb.did("m80d-session.sh")) == 3                      # installed, after the reset, when the port came


def test_never_replugged_ends_bounded_and_says_the_image_is_written(kb):
    """No replug: the run ends REPLUG_WAIT_S after the request, not alarmed: the image is written and verified, and the
    next step says how to confirm it. Nothing else is written or reset meanwhile."""
    kb.reset_starts_app = False
    rc, out = kb.run()
    assert rc == UP.EXIT_STOP, out
    assert lines_after_reset(out) == [
        "Still in flash mode after the reset (only the USB console /dev/cu.usbmodem21401, no m80fw port). m80fw 0.1.2 "
        "is written and verified by read-back. Unplug the keyboard, wait 5 seconds, plug it in.",
        "Waiting for the replug and the link (up to 5 min)...",
        "NOT CONFIRMED YET: m80fw 0.1.2 is written and verified by read-back, but it did not link within 5 min of the "
        "replug request",
        "  Next: unplug the keyboard, wait 5 seconds, plug it in; then look at the screen and run "
        "tools/hw/first-flash.sh --update (it checks the first start, U6)"]
    assert "STOP" not in out
    assert UP.REPLUG_WAIT_S <= kb.t - kb.t_reset - UP.CONSOLE_SETTLE_S <= UP.REPLUG_WAIT_S + 1
    assert len(kb.did("hard-reset")) == 1 and app_written(kb) and kb.mode == "rom"


def test_back_in_flash_mode_after_a_replug_is_said_and_a_second_replug_links(kb):
    kb.reset_starts_app = False
    kb.replugs = [(10, 5, "rom"), (10, 5, "app")]                   # the first plug-in comes back with the console only
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    again = ("  Only the USB console is on the bus again (flash mode or safe mode): look at the screen, then unplug the "
             "keyboard once more, wait 5 seconds, plug it in.")
    assert out.splitlines().count(again) == 1 and len(kb.prompts) == 2
    assert kb.prompts[1] == kb.prompts[0] + 10 + 5 + UP.CONSOLE_SETTLE_S


def test_nothing_on_the_bus_after_the_reset_asks_after_30_s(kb):
    """Neither the console nor m80fw's port (a dark keyboard, say): the plain replug request once LINK_WAIT_S is over,
    which says the image is written, then the same wait."""
    kb.reset_shows = ("off", 10 ** 6)
    kb.replugs = [(20, 5, "app")]
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    assert lines_after_reset(out)[:2] == [
        "No link yet. m80fw 0.1.2 is written and verified by read-back. Unplug the keyboard, wait 5 seconds, plug it in.",
        "Waiting for the replug and the link (up to 5 min)..."]
    assert kb.prompts == [kb.t_reset + UP.LINK_WAIT_S]


def test_the_new_build_must_be_the_one_that_runs(kb):
    kb.runs_build = "1" * 16
    rc, out = kb.run()
    assert rc == UP.EXIT_STOP and "the running build is %s-hw, not the image's %s-hw" % ("1" * 16, kb.image_bid) in out


def test_the_image_must_pass_preflight(tmp_path):
    kb = Keyboard(tmp_path)
    open(os.path.join(kb.repo, "firmware", "build-hw", "sdkconfig"), "a").write("CONFIG_M80_SAFEMODE_DEBUG=y\n")
    rc, out = kb.run()
    assert rc == UP.EXIT_REFUSED and "the image did not pass preflight" in out and kb.asked == []


# ---- the words it relies on, and the wrapper -----------------------------------------------------------------------------

def test_the_catch_lines_shown_are_catch_shs():
    src = open(os.path.join(HW, "hw_catch.py")).read()
    for prefix in UP.CATCH_SHOWN:
        assert prefix in src, prefix


def test_wrapper_and_no_write_path_of_its_own():
    sh = open(os.path.join(HW, "update.sh")).read()
    assert 'exec "$PY" "$here/hw_update.py" "$@"' in sh and os.access(os.path.join(HW, "update.sh"), os.X_OK)
    src = open(os.path.join(HW, "hw_update.py")).read()
    for bad in ("write_flash(", "write-flash", "erase", "espefuse", "os.open(", "import serial"):
        assert bad not in src, bad
    assert "hw_flash_app.main" in src and "--expect-sha256" in src       # the writer and its full-SHA gate
    # child processes: pgrep, and the tools in tools/hw (preflight.sh, ctl.sh, m80d-session.sh); esptool only through
    # the wrapper (EspTool via the Host), never imported or started here
    assert "import esptool" not in src and "shell=True" not in src and "os.system" not in src
    assert src.count("subprocess.run(") == 2 and src.count("subprocess.Popen(") == 1
    assert '["pgrep", "-lx", "m80d"]' in src and 'os.path.join(self.tools_dir, name)' in src
    assert 'os.path.join(self.tools_dir, "m80d-session.sh")' in src
    import re as _re
    sent = set(_re.findall(r'self\.tool\("([\w.-]+)", (\[[^\]]*\]|args)', src))
    assert sent == {("preflight.sh", "args"), ("ctl.sh", '["--json", "status"]'),
                    ("ctl.sh", '["reboot", "--mode", "bootloader"]')}, sent



# ---- review fixes (2026-11-15): an empty slot, and the catch's retry question ------------------------------------

def test_an_empty_app_slot_is_written_again(tmp_path):
    """A write that did not finish can leave no app descriptor at 0x10000: going on is the way out (identity and boot
    region are still checked by flash-app); a stock app is still refused (test above)."""
    kb = Keyboard(tmp_path)
    kb.flash[0x10000:0x10000 + 0x2000] = b"\xff" * 0x2000
    kb.mode = "rom"
    rc, out = kb.run()
    assert rc == UP.EXIT_UPDATED, out
    assert ("No app in the slot at 0x10000 (no app descriptor at 0x10000 (blank or not an ESP app)): most likely an "
            "earlier write that did not finish. Writing it again (identity and boot region are still checked against "
            "the backup).") in out and app_written(kb)


def test_the_empty_slot_words_are_info_shs():
    src = open(os.path.join(HW, "hw_info.py")).read()
    assert all(w in src for w in UP.NO_APP)


def test_end_of_input_at_the_retry_question_means_no(tmp_path):
    kb = Keyboard(tmp_path, installed="0.1.0", catches=("lost", "win"))
    kb.eof = True                                                       # stdin closed: "" is not "try again"
    rc, out = kb.run(["y"])
    assert rc == UP.EXIT_NOT_FLASHED and "STOP: not flashed: no download mode" in out
    assert [c[1][0] for c in kb.did("catch")] == ["lost"]


def test_ctrl_c_at_the_retry_question_means_no(tmp_path):
    kb = Keyboard(tmp_path, installed="0.1.0", catches=("lost", "win"))
    asked = []

    def ask(prompt):
        asked.append(prompt)
        if "Try again" in prompt:
            raise KeyboardInterrupt
        return "y"
    kb.ask = ask
    rc, out = kb.run()
    assert rc == UP.EXIT_NOT_FLASHED and len(kb.did("catch")) == 1 and not app_written(kb)


def test_the_catch_is_retried_at_most_ten_times(tmp_path):
    kb = Keyboard(tmp_path, installed="0.1.0", catches=("lost",) * 12)
    rc, out = kb.run(["y"] + [""] * 20)
    assert rc == UP.EXIT_NOT_FLASHED and len(kb.did("catch")) == UP.MAX_CATCH_TRIES == 10
    assert "STOP: not flashed: no download mode after 10 tries (last: m80fw won the race (normal: nothing changed))" \
        in out
