"""Every STOP branch of the guided first flash (tools/hw/hw_guide.py), against stub tools whose output comes from the
real tools (tests/tools_hw/guide_world.py). Each case starts where an earlier run would have left the session (a
seeded state), plays the step, and checks: exit 1, the STOP recorded at the right step, the report written, the
tools called (exact argv) and, from section 5 on, the m80d session the guide started stopped again."""
import os

import pytest

import hw_guide as G
from guide_world import CTL_STATUS, World, alive, answers, ctl, say, wait_for

CASES = {}


def case(name):
    def deco(fn):
        CASES[name] = fn
        return fn
    return deco


def session(w, n=1):
    w.respond("pgrep", *[w.pgrep()] * n)
    w.respond("m80d-session.sh", *[w.session()] * n)


# ---- section 1 -------------------------------------------------------------------------------------------------------

@case("1.2 another m80d")
def _(w):
    w.respond("pgrep", w.pgrep(other=True))
    return None, ["", ""], "1.2", [("pgrep", w.argv("pgrep"))]


@case("1.3 no esptool v5")
def _(w):
    w.respond("pgrep", w.pgrep())
    w.respond("esptool", w.esptool(ok=False))
    return None, ["", "", ""], "1.3", [("pgrep", w.argv("pgrep")), ("esptool", w.argv("esptool"))]


@case("1.6 do not flash")
def _(w):
    w.respond("preflight.sh", w.preflight_no())
    return "1.6", [""], "1.6", [("preflight.sh", [])]


@case("1.6 preflight checked another image")
def _(w):
    w.respond("preflight.sh", w.preflight_ok())
    w.extra_env = {"M80_GUIDE_IMAGE": str(w.root / "other.bin")}
    open(w.root / "other.bin", "wb").write(b"\xe9 another image")
    return "1.6", [""], "1.6", [("preflight.sh", [])]


# ---- section 2 -------------------------------------------------------------------------------------------------------

@case("2.1 no restart, twice")
def _(w):
    return "2.1", ["", "n", "", "n"], "2.1", []


@case("2.2 more than one console")
def _(w):
    w.respond("ports.sh", w.ports("many"))
    return "2.1", ["", "y", ""], "2.2", [("ports.sh", [])]


@case("2.2 no console, three times")
def _(w):
    w.respond("ports.sh", w.ports("none"), w.ports("none"), w.ports("none"))
    return "2.1", ["", "y", ""] * 3, "2.2", [("ports.sh", [])] * 3


@case("2.3 security not disabled")
def _(w):
    w.respond("ports.sh", w.ports())
    w.respond("info.sh", w.info(secure_boot=True))
    return "2.1", ["", "y", "", ""], "2.3", [("ports.sh", []), ("info.sh", w.argv("info"))]


@case("2.3 not the stock app")
def _(w):
    w.respond("ports.sh", w.ports())
    w.respond("info.sh", w.info(w.m80_flash))
    return "2.1", ["", "y", "", ""], "2.3", [("ports.sh", []), ("info.sh", w.argv("info"))]


@case("2.4 failed twice")
def _(w):
    w.respond("ports.sh", w.ports(), w.ports())
    w.respond("info.sh", w.info(), w.info())
    w.respond("backup.sh", w.backup("failed"), w.backup("refused"))
    once = ["", "y", "", "", ""]
    return "2.1", once + ["", ""] + once, "2.4", [("ports.sh", []), ("info.sh", w.argv("info")),
                                                   ("backup.sh", w.argv("backup"))] * 2


@case("2.4 earlier backup incomplete")
def _(w):
    w.respond("ports.sh", w.ports())
    w.respond("info.sh", w.info())
    w.respond("backup.sh", w.backup("exists"))
    os.unlink(w.bak + ".json")                         # test data in the fake home
    return "2.1", ["", "y", "", "", ""], "2.4", [("ports.sh", []), ("info.sh", w.argv("info")),
                                             ("backup.sh", w.argv("backup"))]


@case("2.4 result not readable")
def _(w):
    w.respond("ports.sh", w.ports())
    w.respond("info.sh", w.info())
    w.respond("backup.sh", say("something else entirely"))
    return "2.1", ["", "y", "", "", ""], "2.4", [("ports.sh", []), ("info.sh", w.argv("info")),
                                             ("backup.sh", w.argv("backup"))]


# ---- section 3 -------------------------------------------------------------------------------------------------------

@case("3.2 refused")
def _(w):
    w.respond("flash-app.sh", w.flash("refused"))
    return "3.1", ["n", w.sha8], "3.2", [("flash-app.sh", w.argv("flash"))]


@case("3.2 failed before WRITING")
def _(w):
    w.respond("flash-app.sh", w.flash("failed"))
    return "3.1", ["n", w.sha8], "3.2", [("flash-app.sh", w.argv("flash"))]


@case("3.2 no backup")
def _(w):
    os.unlink(w.bak)
    return "3.1", ["n"], "3.2", []


@case("3.2 result not readable")
def _(w):
    w.respond("flash-app.sh", say("WRITING 1000 bytes at 0x10000 (app only). Do not unplug the keyboard.", 9))
    return "3.1", ["n", w.sha8], "3.2", [("flash-app.sh", w.argv("flash"))]


# ---- section 4 -------------------------------------------------------------------------------------------------------

@case("4.1 recorder not ready")
def _(w):
    w.respond("bootlog.sh", say("usage: bootlog.py ...", 2))
    return "4.1", [""], "4.1", [("bootlog.sh", w.argv("boot1"))]


@case("4.4 RESULT STOP (crash)")
def _(w):
    w.respond("bootlog.sh", w.bootlog("boot1.log", w.boot_text(extra="Guru Meditation Error: Core 0 panic'ed\n"),
                                      initially=True))
    return "4.1", ["", "1"], "4.4", [("bootlog.sh", w.argv("boot1"))]


@case("4.4 RESULT STOP (another build)")
def _(w):
    w.respond("bootlog.sh", w.bootlog("boot1.log", w.boot_text(build="%s-hw" % ("1" * 16)), initially=True))
    return "4.1", ["", "1"], "4.4", [("bootlog.sh", w.argv("boot1"))]


@case("4.3 something else after waiting in the dark")
def _(w):
    w.respond("bootlog.sh", w.boot1())
    return "4.1", ["", "5", "3"], "4.4", [("bootlog.sh", w.argv("boot1"))]


# ---- section 5 -------------------------------------------------------------------------------------------------------

@case("5.1 another m80d")
def _(w):
    w.respond("pgrep", w.pgrep(other=True))
    return "5.1", [""], "5.1", [("pgrep", w.argv("pgrep"))]


@case("5.1 session refuses")
def _(w):
    w.respond("pgrep", w.pgrep())
    w.respond("m80d-session.sh", w.session_refused())
    return "5.1", [""], "5.1", [("pgrep", w.argv("pgrep")), ("m80d-session.sh", [])]


@case("5.1 never linked")
def _(w):
    w.respond("pgrep", w.pgrep())
    w.respond("m80d-session.sh", w.session(linked=False))
    w.respond("ctl.sh", ctl("endpoint auto (usb filter 303a:4001 \"MASS80 Screen (m80fw)\")"))
    return "5.1", [""], "5.1", [("pgrep", w.argv("pgrep")), ("m80d-session.sh", []), ("ctl.sh", w.argv("devices"))]


@case("5.2 not linked")
def _(w):
    session(w)
    w.respond("ctl.sh", ctl(CTL_STATUS % "waiting"))
    return "5.2", [""], "5.2", [("ctl.sh", w.argv("status"))]


@case("5.3 RESULT STOP")
def _(w):
    session(w)
    w.respond("firstboot-check.sh", w.firstboot("stop"))
    return "5.3", [""], "5.3", [("firstboot-check.sh", w.argv("firstboot"))]


@case("5.3 plugged in all along but not linked")
def _(w):
    session(w)
    w.respond("firstboot-check.sh", w.firstboot("plug"))
    return "5.3", ["", "y"], "5.3", [("firstboot-check.sh", w.argv("firstboot"))]


@case("5.3 too early, three times")
def _(w):
    session(w)
    w.respond("firstboot-check.sh", w.firstboot("early"), w.firstboot("early"), w.firstboot("early"))
    return "5.3", ["", "", ""], "5.3", [("firstboot-check.sh", w.argv("firstboot"))] * 3


@case("5.4 screen stays dark")
def _(w):
    session(w)
    w.respond("bootlog.sh", w.boot2())
    w.respond("ctl.sh", ctl("device restarting (normal)"))
    return "5.4", ["", "2"], "5.4", [("bootlog.sh", w.argv("boot2")), ("ctl.sh", w.argv("reboot"))]


@case("5.4 reboot command fails")
def _(w):
    session(w)
    w.respond("bootlog.sh", w.boot2())
    w.respond("ctl.sh", ctl("m80ctl: device not linked", 1))
    return "5.4", [""], "5.4", [("bootlog.sh", w.argv("boot2")), ("ctl.sh", w.argv("reboot"))]


@case("5.4 RESULT STOP")
def _(w):
    session(w)
    w.respond("bootlog.sh", w.bootlog("boot2.log", w.boot_text(reset="panic"), image=False,
                                      wait=["ctl.sh", ["reboot"]]))
    w.respond("ctl.sh", ctl("device restarting (normal)"))
    return "5.4", ["", "1"], "5.4", [("bootlog.sh", w.argv("boot2")), ("ctl.sh", w.argv("reboot"))]


@case("5.5 picture garbled after the touch")
def _(w):
    session(w)
    w.respond("ctl.sh", ctl('dbg.panel_sleep = {"on":false}'), ctl("ok"))
    return "5.5", ["", "", "y", "2"], "5.5", [("ctl.sh", w.argv("get")), ("ctl.sh", w.argv("power"))]


@case("5.5 display-off command fails")
def _(w):
    session(w)
    w.respond("ctl.sh", ctl('dbg.panel_sleep = {"on":false}'), ctl("m80ctl: cannot connect to m80d", 1))
    return "5.5", ["", ""], "5.5", [("ctl.sh", w.argv("get")), ("ctl.sh", w.argv("power"))]


@case("5.6 the write does not answer ok")
def _(w):
    session(w)
    w.seed_extra = {"nexts": ["NEXT: Once the link is up, run: tools/hw/ctl.sh set dbg.safemode_panel "
                              "'{\"forget\": true}'. Send this output."]}
    w.respond("ctl.sh", ctl("m80ctl: unknown key", 1))
    return "5.6", ["FORGET"], "5.6", [("ctl.sh", w.argv("forget"))]


# ---- section 6 -------------------------------------------------------------------------------------------------------

@case("6A starts normally")
def _(w):
    session(w)
    w.respond("bootlog.sh", w.safeA())
    w.respond("ctl.sh", ctl("device restarting (safe)"))
    return "6A", ["", "2"], "6A", [("bootlog.sh", w.argv("safeA")), ("ctl.sh", w.argv("safe"))]


@case("6A RESULT STOP: no USB console")
def _(w):
    session(w)
    w.respond("bootlog.sh", w.bootlog("safeA.log", "", image=False, expect="requested", max_s=25, no_console=True))
    w.respond("ctl.sh", ctl("device restarting (safe)"))
    # SAFE MODE on the screen, no grey line (option 7: after the six lines 0.2.0 can show): the recorder's STOP decides
    return "6A", ["", "1", "7"], "6A", [("bootlog.sh", w.argv("safeA")), ("ctl.sh", w.argv("safe"))]


@case("6A the grey line says no host yet, twice")
def _(w):
    session(w)
    w.respond("bootlog.sh", w.safeA())
    w.respond("ctl.sh", ctl("device restarting (safe)"))
    return "6A", ["", "1", "2", "1.0", "4"], "6A", [("bootlog.sh", w.argv("safeA")), ("ctl.sh", w.argv("safe"))]


@case("6A no picture and no safe mode in the log")
def _(w):
    session(w)
    w.respond("bootlog.sh", w.bootlog("safeA.log", w.boot_text(), image=False, expect="requested", max_s=25,
                                      wait=["ctl.sh", ["reboot", "--mode", "safe"]]))
    w.respond("ctl.sh", ctl("device restarting (safe)"))
    return "6A", ["", "3"], "6A", [("bootlog.sh", w.argv("safeA")), ("ctl.sh", w.argv("safe"))]


@case("6B B1 no console in safe mode")
def _(w):
    session(w)
    w.respond("ports.sh", w.ports("none"))
    return "6B.B1", [""], "6B.B1", [("ports.sh", [])]


@case("6B B3 buttons dead and info fails")
def _(w):
    session(w)
    w.respond("ports.sh", w.ports(), w.ports())
    w.respond("info.sh", w.info())                       # the stock app, not m80fw
    return "6B.B1", ["", "", "5", ""], "6B.B3", [("ports.sh", []), ("ports.sh", []), ("info.sh", w.argv("info"))]


@case("6B B3 info fails both ways")
def _(w):
    session(w)
    w.respond("ports.sh", w.ports(), w.ports(), w.ports())
    w.respond("info.sh", w.info(), w.info())
    w.respond("ctl.sh", ctl("device restarting (safe)"))
    return "6B.B1", ["", "", "1", "", "", "", "y"], "6B.B3", [
        ("ports.sh", []), ("ports.sh", []), ("info.sh", w.argv("info")), ("ctl.sh", w.argv("safe")),
        ("ports.sh", []), ("info.sh", w.argv("info"))]


@case("6B B4 no home screen")
def _(w):
    session(w)
    w.respond("ports.sh", w.ports(), w.ports())
    w.respond("info.sh", w.info(w.m80_flash))
    return "6B.B1", ["", "", "1", "", "", "", "n"], "6B.B4", [("ports.sh", []), ("ports.sh", []),
                                                              ("info.sh", w.argv("info"))]


@case("6C RESULT STOP: no USB console")
def _(w):
    session(w)
    w.respond("bootlog.sh", w.bootlog("safeC.log", "", image=False, expect="finger_held", max_s=25, no_console=True))
    return "6C", ["", "", "2"], "6C", [("bootlog.sh", w.argv("safeC"))]


@case("6C no home screen after Start normally")
def _(w):
    session(w)
    w.respond("bootlog.sh", w.safeC())
    return "6C", ["", "", "1", "n"], "6C", [("bootlog.sh", w.argv("safeC"))]


@case("6D not as in B3")
def _(w):
    session(w)
    w.respond("ctl.sh", ctl("device restarting (bootloader)"))
    w.respond("ports.sh", w.ports())
    w.respond("info.sh", w.info())
    return "6D", ["y", "", "1"], "6D", [("ctl.sh", w.argv("bootloader")), ("ports.sh", []),
                                        ("info.sh", w.argv("info"))]


# ---- section 7 (--restore) -------------------------------------------------------------------------------------------

@case("7.3 refused")
def _(w):
    w.respond("ports.sh", w.ports())
    w.respond("restore-stock.sh", w.restore("refused"))
    return "restore", ["5", "", "", "RESTORE"], "7.3", [("ports.sh", []), ("restore-stock.sh", w.argv("restore"))]


@case("7.3 failed twice")
def _(w):
    w.respond("ports.sh", w.ports(), w.ports())
    w.respond("restore-stock.sh", w.restore("failed"), w.restore("failed"))
    return "restore", ["5", "", "", "RESTORE", "", "RESTORE"], "7.3", [
        ("ports.sh", []), ("restore-stock.sh", w.argv("restore"))] * 2


@case("7.1 no route works")
def _(w):
    return "restore", ["7"], "7.5", []     # routes a,b,c,d,e,f then "none" (option 7)


@case("7.2 no console on any route")
def _(w):
    w.respond("ports.sh", *[w.ports("none")] * 5)
    # routes b, e, d (+ d2), c, f (the catch loses), then a: a needs m80d and gets no link; then nothing is left: 7.5
    w.respond("pgrep", w.pgrep())
    w.respond("m80d-session.sh", w.session(linked=False))
    w.respond("ctl.sh", ctl("endpoint auto"))
    w.respond("catch.sh", w.catch("lost"))
    # ... f stays offered after its lost race (a race); the owner then says none works: 7.5 (try f again)
    ans = (["2", "", ""] + ["4", "", ""] + ["3", "", "", "", "y"] + ["2", "", "", "y", ""] + ["2", ""] + ["1"] + ["2"])
    return "restore", ans, "7.5", [("ports.sh", [])] * 5 + [("catch.sh", []), ("pgrep", w.argv("pgrep")),
                                                             ("m80d-session.sh", []), ("ctl.sh", w.argv("devices"))]


@case("7.4 no stock screen")
def _(w):
    w.respond("ports.sh", w.ports())
    w.respond("restore-stock.sh", w.restore("ok"))
    return "restore", ["5", "", "", "RESTORE", "", "", "n"], "7.4", [("ports.sh", []),
                                                                      ("restore-stock.sh", w.argv("restore"))]


@pytest.mark.parametrize("name", list(CASES))
def test_stop_branch(tmp_path, name):
    w = World(tmp_path)
    w.backup("written")
    w.plan = {}
    seed, ans, step, calls = CASES[name](w)
    args = []
    if seed == "restore":
        args = ["--restore"]
    elif seed is not None:
        w.seed_state(seed)
    p = w.run(ans, args)
    out = p.stdout
    assert p.returncode == G.EXIT_STOP, "%s\n%s" % (name, out[-5000:])
    st = w.state()
    assert st["stop"]["step"] == step, (st["stop"], out[-3000:])
    rep = w.report()
    assert "Status: STOPPED" in rep and "STOP at step %s" % step in rep
    assert "STOP at step %s." % step in out and "CONTINUE" in out
    assert out.rstrip().splitlines()[-1] == "Report: %s" % (w.first / "guide-report.txt")
    if calls is not None:
        made = [c for c in w.calls() if c[0] not in ("pgrep", "m80d-session.sh") or c in calls]
        assert made == calls, made
    if (w.stub / "session.pid").exists():
        pid = int((w.stub / "session.pid").read_text())
        assert wait_for(lambda: not alive(pid), 10), "the m80d session is still running"
    assert "flash-app.sh" not in w.tools_called() or step.startswith("3")
    assert "restore-stock.sh" not in w.tools_called() or step.startswith("7")


def test_power_error_skips_5_5(tmp_path):
    w = World(tmp_path)
    w.seed_state("5.5")
    w.plan = {}
    session(w)
    w.respond("ctl.sh", ctl('dbg.panel_sleep = {"on":false}'), ctl("m80ctl: unknown method power.override", 1))
    p = w.run(["", "", "q"])
    assert p.returncode == G.EXIT_PAUSED, p.stdout[-3000:]
    assert w.state()["done"]["5.5"]["result"] == "SKIPPED"


def test_too_early_once_runs_the_same_command_again(tmp_path):
    w = World(tmp_path)
    w.seed_state("5.3")
    w.plan = {}
    session(w)
    w.respond("firstboot-check.sh", w.firstboot("early"), w.firstboot())
    p = w.run(["", "", "q"])
    assert p.returncode == G.EXIT_PAUSED, p.stdout[-3000:]
    assert [c for c in w.calls() if c[0] == "firstboot-check.sh"] == [("firstboot-check.sh",
                                                                       w.argv("firstboot"))] * 2
    assert w.state()["done"]["5.3"]["result"] in ("PASS", "GO ON")
