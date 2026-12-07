#!/usr/bin/env python3
"""hw_prove.py (tools/hw/prove.sh): the proofs worth doing once on m80fw 0.2.0 after `tools/hw/update.sh`. Optional.
Each proof is a recorded result -- PROVEN, FAILED (with what was seen) or SKIPPED -- and none is a STOP unless the
keyboard is unhealthy: no link even after a replug, a start that did not finish (boot loop), or another build running
than the one update.sh wrote. Tested against fakes; not confirmed on hardware.

The proofs, in this order (each starts from a normal start with the session m80d linked, and ends there again):
  1. flash_settings  Enter flash mode from Settings, tapped by the owner -- 0.1.1-0.2.x: Settings -> About -> Enter
                     flash mode; 0.3.0 and later: Settings -> Keyboard -> About -> Enter flash mode (the prompt names
                     the path of the version running) -- the one USB console settles on the bus, info.sh reads m80fw
                     through it (the tool resets the chip into the downloader itself); then unplug and plug in -- a
                     power-on.
  2. touch_trace     `ctl.sh get dbg.safemode` on that power-on start: the finger check without a reset (touch_reset
                     false), its reads and the trace the hardware lane asked for (recorded, never a STOP).
  3. flash_button    `ctl.sh reboot --mode safe` -> SAFE MODE; the owner taps Flash mode: FLASH MODE at once, no
                     restart, the console on the bus the whole time; then Leave flash mode -> the link again.
  4. touch_plug_in   unplug; plug in, then at once a finger on the screen, held 5 s: SAFE MODE ("A finger was on the
                     screen at start-up"); Start normally -> the link again.
  5. home_hold       `ctl.sh reboot`; a finger held still on the home screen for 3 s within 10 s of it appearing:
                     SAFE MODE ("A finger was held on the home screen"); Start normally -> the link again.

What it reuses: hw_update's Host (child processes, the USB enumeration, esptool, the terminal) and its session,
link and console helpers; hw_info in this process for the read through the way back. Results and everything shown go
to ~/m80-updates/<time>/ (prove.log, prove.json, m80d-session.log).

Exit codes: 0 every proof ran (whatever each proved), 1 STOP (the keyboard is unhealthy), 2 refused before anything
(another m80d, no m80fw linked, a version before 0.2.0, the stock firmware). Test hooks as update.sh's.
"""
import argparse
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import hw_common as C  # noqa: E402
import hw_fwlog as FW  # noqa: E402
import hw_info  # noqa: E402
import hw_update as UP  # noqa: E402
from hw_guide import mk  # noqa: E402

EXIT_DONE, EXIT_STOP, EXIT_REFUSED = 0, 1, 2
PROVE_FROM = (0, 2, 0)                   # the first m80fw with these behaviours (hw-fix2's safe mode)
KEYBOARD_ABOUT_FROM = (0, 3, 0)          # About moved under Settings -> Keyboard (docs/contracts/clock/ C-D1)
PROOFS = ("flash_settings", "touch_trace", "flash_button", "touch_plug_in", "home_hold")
LINK_WAIT_S = 40
DBG_RE = re.compile(r"^dbg\.safemode = (\{.*\})\s*$", re.M)


def flash_mode_path(ver):
    """Where Enter flash mode is on the keyboard running m80fw `ver`: Settings -> About -> Enter flash mode on 0.1.1 to
    0.2.x; Settings -> Keyboard -> About -> Enter flash mode from 0.3.0 (About moved under Keyboard)."""
    about = "Keyboard -> About" if (FW.version_tuple(ver) or (0, 0, 0)) >= KEYBOARD_ABOUT_FROM else "About"
    return "Settings (the last page: swipe left until you reach it) -> %s -> Enter flash mode" % about


class Prover(UP.Updater):
    def __init__(self, host, home=None, out=print, only=None):
        super().__init__(host, None, home, out)
        self.results = {}
        self.only = only
        self.ver = None                  # the m80fw version running (healthy(), at the start)

    # -- bookkeeping ---------------------------------------------------------------------------------------------------

    def record(self, name, result, seen):
        self.results[name] = {"result": result, "seen": seen}
        self.say("%-14s %-7s %s" % (name, result.upper(), seen))
        with open(os.path.join(self.dir, "prove.json"), "w", encoding="utf-8") as f:
            json.dump(self.results, f, indent=1)

    def yes(self, question):
        return self.host.ask(question + " [y/N] ").strip().lower() in ("y", "yes")

    def enter(self, what):
        self.host.ask("%s, then press Enter. " % what)

    def linked_again(self, why):
        """Back to a normal start with the link: the session again, then one replug if it does not link; no link even
        then is the one unhealthy state every proof can end in (a STOP)."""
        self.start_session()
        if self.wait_linked(LINK_WAIT_S):
            return
        self.say("No link. Unplug the keyboard, wait 5 seconds, plug it in, hands off the screen.")
        self.enter("Plugged in again")
        self.start_session()
        if self.wait_linked(LINK_WAIT_S * 2):
            return
        raise UP.Stop("no link after %s, not even after a replug: the keyboard is not healthy" % why,
                      "look at the screen; keep it plugged in and send the log (%s). The way back: %s" % (
                          self.dir, UP.GUIDED))

    def healthy(self, want_build):
        """The link's device: m80fw, this version or later, the build update.sh wrote (when known)."""
        fw, ver = self.status()
        if fw != "m80fw" or (FW.version_tuple(ver) or (0, 0, 0)) < PROVE_FROM:
            raise UP.Stop("the keyboard reports %s %s, not m80fw %s or later" % (
                fw, ver, ".".join(map(str, PROVE_FROM))), "run tools/hw/update.sh first", EXIT_REFUSED)
        _v, build = self.device_build(5)
        if want_build and build and build != want_build:
            raise UP.Stop("another build runs (%s) than at the start (%s)" % (build, want_build),
                          "send the log (%s)" % self.dir)
        return ver, build

    def dbg_safemode(self):
        rc, text = self.tool("ctl.sh", ["get", "dbg.safemode"])
        m = DBG_RE.search(text or "")
        try:
            return json.loads(m.group(1)) if rc == 0 and m else None
        except ValueError:
            return None

    def read_way_back(self, port):
        rc, text = self.in_process("info.sh %s" % port, lambda: C.run_cli(
            lambda a: hw_info.main(a, tool_factory=self.factory()), [port]))
        app = next((ln.split(":", 1)[1].strip() for ln in text.splitlines() if ln.startswith(mk("installed_app"))), "")
        return rc == 0 and app.startswith("m80fw "), app or "info.sh exit %s" % rc

    def console_stays(self, seconds):
        """The one USB console is on the bus at every look for `seconds` (no restart, no USB change)."""
        end = self.host.now() + seconds
        while self.host.now() < end:
            if not self.one_console():
                return False
            self.host.sleep(0.5)
        return True

    # -- the proofs ----------------------------------------------------------------------------------------------------

    def p_flash_settings(self):
        self.say("1. On the keyboard: %s -> Enter flash mode." % flash_mode_path(self.ver))
        self.enter("Tapped the second 'Enter flash mode'")
        self.host.stop_session()
        port = self.settled_console(UP.CONSOLE_WAIT_S)
        flash = self.yes("Is FLASH MODE ('%s') on the screen?" % FW.T("flash_title"))
        if not port:
            self.record("flash_settings", "failed", "no USB console within %d s%s" % (
                UP.CONSOLE_WAIT_S, "; FLASH MODE on the screen" if flash else ""))
        else:
            ok, app = self.read_way_back(port)
            self.record("flash_settings", "proven" if ok and flash else "failed", "%sconsole %s; info.sh: %s" % (
                "FLASH MODE; " if flash else "no FLASH MODE seen; ", port, app))
        self.say("Unplug the keyboard, wait 5 seconds, plug it in, hands off the screen (a power-on).")
        self.enter("Plugged in again")
        self.linked_again("Enter flash mode")

    def p_touch_trace(self):
        d = self.dbg_safemode()
        if d is None:
            self.record("touch_trace", "skipped", "dbg.safemode could not be read")
            return
        if d.get("reason") == "boot_loop" or d.get("failed_starts", 0) >= 3:
            raise UP.Stop("dbg.safemode says the starts do not finish (%s)" % d.get("reason"),
                          "keep it plugged in and send the log (%s)" % self.dir)
        trace = d.get("touch_trace") or []
        seen = "reset %s, touch %s, ready %s ms, %s reads, %s no answer, trace %s" % (
            d.get("reset_reason"), d.get("touch"), d.get("touch_ready_ms"), d.get("touch_reads"),
            d.get("touch_nacks"), json.dumps(trace, separators=(",", ":")))
        power_on = d.get("reset_reason") == "poweron"
        good = power_on and d.get("touch_reset") is False and bool(trace)
        self.record("touch_trace", "proven" if good else "failed" if power_on else "skipped",
                    seen + ("" if power_on else " (not a power-on start)"))

    def p_flash_button(self):
        self.say("3. Safe mode by command, then the safe-mode screen's Flash mode button.")
        rc, _ = self.tool("ctl.sh", ["reboot", "--mode", "safe"])
        self.host.stop_session()
        if rc != 0:
            self.record("flash_button", "failed", "ctl.sh reboot --mode safe failed (exit %s)" % rc)
            self.linked_again("the safe-mode command")
            return
        port = self.settled_console(UP.CONSOLE_WAIT_S)
        if not self.yes("Is SAFE MODE ('%s') on the screen?" % FW.T("title_requested")):
            self.record("flash_button", "failed", "no SAFE MODE after reboot --mode safe (console %s)" % (port or "none"))
            self.linked_again("the safe-mode command")
            return
        self.say("Tap '%s' on the screen." % FW.T("btn_flash"))
        self.enter("Tapped %s" % FW.T("btn_flash"))
        stays = bool(port) and self.console_stays(6)
        flash = self.yes("Is FLASH MODE ('%s') on the screen now, without a restart (the screen never went dark)?" %
                         FW.T("flash_title"))
        self.say("Tap '%s' on the screen." % FW.T("btn_leave"))
        self.enter("Tapped %s" % FW.T("btn_leave"))
        self.linked_again("Leave flash mode")
        seen = "%s; the console %s" % ("FLASH MODE at once" if flash else "no FLASH MODE (or a restart)",
                                       "stayed on the bus" if stays else "left the bus" if port else "never came")
        self.record("flash_button", "proven" if flash and stays else "failed", seen + "; Leave flash mode linked again")

    def p_touch_plug_in(self):
        self.say("4. A finger at plug-in. Unplug the keyboard now.")
        self.enter("Unplugged it")
        self.host.stop_session()
        self.say("Plug the keyboard in, then at once put one finger flat on the middle of the screen and keep it there "
                 "5 seconds; then lift it. (A finger already resting on the glass before the plug goes in is not seen "
                 "on this unit.)")
        self.enter("Plugged in, finger held 5 s and lifted")
        safe = self.yes("Is SAFE MODE ('%s') on the screen?" % FW.T("title_finger"))
        if safe:
            self.say("Tap '%s' on the screen." % FW.T("btn_start"))
            self.enter("Tapped %s" % FW.T("btn_start"))
        self.linked_again("the finger at plug-in")
        self.record("touch_plug_in", "proven" if safe else "failed",
                    "SAFE MODE (finger held); Start normally linked again" if safe else "the home screen came")

    def p_home_hold(self):
        self.say("5. A finger held on the home screen.")
        rc, _ = self.tool("ctl.sh", ["reboot"])
        if rc != 0:
            self.record("home_hold", "failed", "ctl.sh reboot failed (exit %s)" % rc)
            return
        self.say("The keyboard restarts. As soon as the home screen is back, put one finger flat on the middle of the "
                 "screen and keep it still until the screen changes (about 3 seconds); then lift it.")
        self.enter("Lifted the finger")
        safe = self.yes("Is SAFE MODE ('%s') on the screen?" % FW.T("title_home"))
        self.host.stop_session()
        if safe:
            self.say("Tap '%s' on the screen (a finger left on the glass is ignored by the next start)." %
                     FW.T("btn_start"))
            self.enter("Tapped %s" % FW.T("btn_start"))
        self.linked_again("the home hold")
        self.record("home_hold", "proven" if safe else "failed",
                    "SAFE MODE (home hold); Start normally linked again" if safe else "the home screen stayed")

    # -- the run -------------------------------------------------------------------------------------------------------

    def _run(self):
        self.say("m80fw 0.2.0 proofs (tools/hw/prove.sh), optional. Not confirmed on hardware.")
        self.check_tools()
        self.check_keyboard()
        self.check_service()
        self.start_session()
        if not self.wait_linked(UP.LINK_WAIT_S):
            raise UP.Stop("m80fw is not linked", "plug the keyboard in and run tools/hw/prove.sh again; it is for "
                          "after tools/hw/update.sh", EXIT_REFUSED)
        ver, build = self.healthy(None)
        self.ver = ver
        self.say("Running: m80fw %s (build %s). Each proof is recorded; none stops unless the keyboard is unhealthy."
                 % (ver, build or "not reported"))
        for name in PROOFS:
            if self.only and name not in self.only:
                self.record(name, "skipped", "not asked for (--only)")
                continue
            getattr(self, "p_" + name)()
            self.healthy(build)
        n = sum(1 for r in self.results.values() if r["result"] == "proven")
        self.say("DONE: %d of %d proven (%s)." % (n, len(PROOFS), os.path.join(self.dir, "prove.json")))
        return EXIT_DONE

    def run(self):
        os.makedirs(self.dir, exist_ok=True)
        self.logf = open(os.path.join(self.dir, "prove.log"), "a", encoding="utf-8")
        try:
            return self._run()
        except UP.Stop as e:
            self.say("STOP: %s" % e.what)
            self.say("  Next: %s" % e.step)
            return e.code
        finally:
            self.host.stop_session()
            self.say("Log: %s" % self.dir)
            self.logf.close()


def main(argv=None, host=None, out=print):
    ap = argparse.ArgumentParser(prog="prove.sh", description="The proofs worth doing on m80fw 0.2.0 after update.sh.")
    ap.add_argument("--only", action="append", choices=PROOFS, help="run only this proof (repeatable)")
    a = ap.parse_args(argv)
    return Prover(host or UP.Host(), out=out, only=a.only).run()


if __name__ == "__main__":
    sys.exit(main())
