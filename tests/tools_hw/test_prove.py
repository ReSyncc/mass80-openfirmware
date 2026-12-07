"""tools/hw/prove.sh (hw_prove.py): the optional proofs on m80fw 0.2.0 after update.sh, against test_update's fake
keyboard taught what 0.2.0 does -- Enter flash mode from Settings, safe mode by command, the Flash mode button that
changes the screen only, Leave flash mode, a finger at plug-in, the home hold, dbg.safemode's touch trace. The fake
answers the owner's questions from its own state, as the owner would from the screen. Nothing opens a port."""
import json
import os

import pytest

import hw_fwlog as FW
import hw_prove as P
from test_update import CONSOLE, LINKP, MATRIX, Keyboard

DBG = {"reason": "none", "failed_starts": 0, "reset_reason": "poweron", "touch": "no_finger", "touch_reset": False,
       "touch_ready_ms": 4, "touch_reads": 52, "touch_nacks": 0, "touch_trace": [[0, True, 0, 0x64, 0x31, 0x11]]}


class K020(Keyboard):
    """m80fw 0.2.0 installed and running; screen: home | safe (why) | flash | off."""

    def __init__(self, tmp, version="0.2.0", **kw):
        super().__init__(tmp, installed=version, image=version)
        self.screen, self.why = "home", None
        self.works = {"settings": True, "button": True, "finger": True, "home_hold": True, "relink": True}
        self.works.update(kw)
        self.dbg = dict(DBG)
        self.restarted = False

    # the keyboard's state -> what the Mac sees
    def ports(self):
        if self.screen == "off":
            return [MATRIX]
        if self.screen in ("safe", "flash") or self.mode == "rom":
            if self.restarted:                   # a layer-b style restart: off the bus for a moment
                self.restarted = False
                return [MATRIX]
            return [CONSOLE, MATRIX]
        return [LINKP, MATRIX]

    def start_session(self, log_path):
        self.mode = "app" if self.screen == "home" and self.works["relink"] else "safe"
        super().start_session(log_path)

    def tool(self, name, args, timeout=300):
        if name != "ctl.sh" or args == ["--json", "status"]:
            return super().tool(name, args, timeout)
        self.calls.append((name, list(args)))
        if not (self.session and self.mode == "app"):
            return 1, "m80ctl: device not linked"
        if args == ["get", "dbg.safemode"]:
            return 0, "dbg.safemode = %s" % json.dumps(self.dbg)
        if args == ["reboot", "--mode", "safe"]:
            self.screen, self.why, self.mode = "safe", "requested", "safe"
            return 0, "device restarting (safe)"
        if args == ["reboot"]:
            return 0, "device restarting (normal)"
        raise AssertionError("ctl.sh %s is not something prove.sh sends" % args)

    def ask(self, prompt):
        self.asked.append(prompt)
        s = prompt
        if s.startswith("Tapped the second 'Enter flash mode'"):
            if self.works["settings"]:
                self.screen, self.mode = "flash", "flash"
        elif s.startswith("Plugged in again"):
            self.screen, self.mode, self.dbg["reset_reason"] = "home", "app", "poweron"
        elif s.startswith("Tapped " + FW.T("btn_flash")):
            if self.works["button"]:
                self.screen = "flash"
            else:
                self.screen, self.restarted = "safe", True
        elif s.startswith("Tapped " + FW.T("btn_leave")) or s.startswith("Tapped " + FW.T("btn_start")):
            self.screen, self.mode = "home", "app"
        elif s.startswith("Unplugged it"):
            self.screen = "off"
        elif s.startswith("Plugged in, finger held"):
            self.screen, self.why = ("safe", "finger") if self.works["finger"] else ("home", None)
        elif s.startswith("Lifted the finger"):
            self.screen, self.why = ("safe", "home") if self.works["home_hold"] else ("home", None)
        elif s.startswith("Is FLASH MODE"):
            return "y" if self.screen == "flash" else "n"
        elif s.startswith("Is SAFE MODE"):
            want = {FW.T("title_requested"): "requested", FW.T("title_finger"): "finger",
                    FW.T("title_home"): "home"}
            return "y" if self.screen == "safe" and any(t in s and self.why == w for t, w in want.items()) else "n"
        return ""

    def prove(self, *argv):
        out = []
        p = P.Prover(self, home=str(self.home), out=out.append, only=None)
        if argv:
            p.only = list(argv)
        rc = p.run()
        self.out, self.dir = "\n".join(out), p.dir
        return rc, p.results


def results(res):
    return {k: v["result"] for k, v in res.items()}


@pytest.fixture
def kb(tmp_path):
    return K020(tmp_path)


def test_every_proof_proven(kb):
    rc, res = kb.prove()
    assert rc == P.EXIT_DONE, kb.out
    assert results(res) == {n: "proven" for n in P.PROOFS}, kb.out
    assert "DONE: 5 of 5 proven" in kb.out
    assert json.load(open(os.path.join(kb.dir, "prove.json")))["home_hold"]["result"] == "proven"
    assert "info.sh: m80fw 0.2.0" in res["flash_settings"]["seen"]
    assert '"touch_trace"' not in res["touch_trace"]["seen"] and "52 reads" in res["touch_trace"]["seen"]
    assert ("ctl.sh", ["reboot", "--mode", "safe"]) in kb.calls and ("ctl.sh", ["reboot"]) in kb.calls
    assert not any(c[0] == "flash-app.sh" for c in kb.calls)        # nothing is written


def test_a_button_that_restarts_is_recorded_not_a_stop(tmp_path):
    kb = K020(tmp_path, button=False)
    rc, res = kb.prove()
    assert rc == P.EXIT_DONE, kb.out
    assert res["flash_button"]["result"] == "failed" and "left the bus" in res["flash_button"]["seen"]
    assert res["home_hold"]["result"] == "proven"


def test_a_home_hold_that_does_nothing_is_recorded(tmp_path):
    kb = K020(tmp_path, home_hold=False, finger=False)
    rc, res = kb.prove()
    assert rc == P.EXIT_DONE
    assert (res["home_hold"]["result"], res["touch_plug_in"]["result"]) == ("failed", "failed")


def test_a_touch_check_that_reset_the_chip_after_a_power_on_is_failed(kb):
    kb.dbg["touch_reset"] = True
    rc, res = kb.prove("touch_trace")
    assert rc == P.EXIT_DONE and res["touch_trace"]["result"] == "failed"
    assert results(res) == {"flash_settings": "skipped", "touch_trace": "failed", "flash_button": "skipped",
                            "touch_plug_in": "skipped", "home_hold": "skipped"}


def test_no_link_even_after_a_replug_is_a_stop(tmp_path):
    kb = K020(tmp_path)
    orig = kb.ask

    def ask(prompt):
        a = orig(prompt)
        if prompt.startswith("Plugged in again"):
            kb.works["relink"] = False              # the start after Enter flash mode never links
        return a
    kb.ask = ask
    rc, res = kb.prove()
    assert rc == P.EXIT_STOP and "STOP: no link after Enter flash mode" in kb.out
    assert res["flash_settings"]["result"] == "proven" and "flash_button" not in res


def test_a_boot_loop_is_a_stop(kb):
    kb.dbg.update(reason="boot_loop", failed_starts=3)
    rc, _ = kb.prove("touch_trace")
    assert rc == P.EXIT_STOP and "do not finish" in kb.out


def test_the_prompt_names_the_path_of_the_version_running(tmp_path):
    """Enter flash mode is Settings -> About -> Enter flash mode on 0.1.1 to 0.2.x and Settings -> Keyboard -> About ->
    Enter flash mode from 0.3.0 (About moved under Keyboard): the owner is told the one the keyboard has."""
    old = "On the keyboard: Settings (the last page: swipe left until you reach it) -> About -> Enter flash mode -> Enter flash mode."
    new = ("On the keyboard: Settings (the last page: swipe left until you reach it) -> Keyboard -> About -> Enter flash mode -> Enter flash "
           "mode.")
    for version, want, not_want in (("0.2.0", old, new), ("0.2.7", old, new), ("0.3.0", new, old),
                                     ("0.4.1", new, old)):
        kb = K020(tmp_path / version, version=version)
        rc, res = kb.prove("flash_settings")
        assert rc == P.EXIT_DONE and res["flash_settings"]["result"] == "proven", kb.out
        assert want in kb.out and not_want not in kb.out, (version, kb.out)
    assert P.flash_mode_path(None).endswith("-> About -> Enter flash mode")      # unknown: the older path


def test_older_firmware_is_refused(tmp_path):
    kb = Keyboard(tmp_path, installed="0.1.1")
    out = []
    rc = P.Prover(kb, home=str(kb.home), out=out.append).run()
    assert rc == P.EXIT_REFUSED and "run tools/hw/update.sh first" in "\n".join(out)
    assert not any(c[0] == "ctl.sh" and c[1][:1] == ["reboot"] for c in kb.calls)


def test_wrapper_is_there():
    here = os.path.join(os.path.dirname(P.__file__), "prove.sh")
    assert os.access(here, os.X_OK) and "hw_prove.py" in open(here).read()
