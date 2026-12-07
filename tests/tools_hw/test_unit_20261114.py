"""The guided update on the unit, 2026-11-14 (m80fw 0.1.1): what its logs showed, and what the tools now make of it.

* U7.4: Flash mode tapped, FLASH MODE on the screen, then m80fw's own full-reset fallback (USB layer b) restarted the
  chip back into SAFE MODE (`boot: reset wdt ... -> requested`, `USB at start-up: ... untouched; after a full reset
  (layer b)`). The recorder called the `wdt` reset a STOP and the guide stopped. It is the designed fallback.
* U7.1: the console came back after a plain reboot, but its start-up lines were printed before the port was open
  (`console after the restart: appeared, 0 lines`): the route was recorded FAILED. The console came back: PROVEN.
* update.sh: a console that leaves and comes back (a layer-b reset) is still the console to use.
The log lines are the unit's own, verbatim (unit_20261114.py)."""
import json

import pytest

import hw_bootlog as B
import hw_guide as G
import hw_report as R
from guide_world import VERSION, World, ctl
from test_bootlog import CONSOLE, FakeWorld, boot_timeline
from unit_20261114 import BUTTON_LAYER_B, RESTART_ZERO_LINES

U = ["--update"]


def judged(tmp_path, text, **kw):
    p = tmp_path / "x.log"
    p.write_text(text)
    vs = B.verdicts(B.parse_log_file(str(p)), **kw)
    return {v.name: v for v in vs}, vs


# ---- 1. bootlog: the designed full reset is a NOTE, never a STOP -------------------------------------------------------

def test_the_real_layer_b_start_is_not_a_stop(tmp_path):
    rows, vs = judged(tmp_path, BUTTON_LAYER_B, expect="requested", restart=True)
    r = rows["reset reason"]
    assert r.level == "NOTE" and "full-reset fallback (USB layer b)" in r.meaning and "stock" not in r.action
    assert rows["USB layer that acted"].value.startswith("b (the full-reset fallback)")
    assert rows["safe-mode decision"].level == "OK"
    assert R.worst(vs) != "STOP", [(v.level, v.name) for v in vs if v.level == "STOP"]
    out = []
    R.render("x", vs, out.append)
    assert not any(ln.startswith("RESULT: STOP") for ln in out)


def test_a_wdt_without_the_layer_b_marker_stays_a_stop_but_says_reflash_not_stock(tmp_path):
    text = BUTTON_LAYER_B.replace("; after a full reset (layer b)", "")
    rows, _ = judged(tmp_path, text, expect="requested")
    r = rows["reset reason"]
    assert r.level == "STOP" and "not by m80fw's full-reset fallback" in r.meaning
    assert r.action.startswith("Keep the keyboard plugged in and send this output") and "catch.sh" in r.action


def test_no_verdict_sends_the_owner_to_stock_first():
    for v in (R.reset_verdict("panic", "x"), R.reset_verdict("wdt", "x"), R.decision_verdict("boot_loop", "x")):
        assert not v.action.lower().startswith(("get back to stock", "send this output and get back to stock")), v
    out = []
    R.render("x", [R.reset_verdict("wdt", "x")], out.append)
    assert "catch.sh" in "\n".join(out) and "If the keyboard misbehaves, follow" not in "\n".join(out)


# ---- 3. "appeared, 0 lines" is a console that came back ----------------------------------------------------------------

def test_the_real_zero_line_restart_is_a_console_that_came_back(tmp_path):
    rows, _ = judged(tmp_path, RESTART_ZERO_LINES, restart=True)
    c = rows["console after the restart"]
    assert c.value == "appeared, 0 lines" and c.level == "NOTE" and "came back" in c.meaning
    assert G.console_came_back(c.value) and not G.console_came_back("did not appear (no USB console appeared)")


def proof(w, until, **kw):
    w.seed_update(until, installed=VERSION)
    w.plan = {}
    w.respond("pgrep", *[w.pgrep()] * 4)
    w.respond("m80d-session.sh", *[w.sim_session(before=VERSION, **kw)] * 4)


def test_u7_1_zero_lines_is_proven(tmp_path):
    w = World(tmp_path)
    proof(w, "U7.1")
    w.respond("bootlog.sh", w.bootlog("restart.log", "", image=False, wait=["ctl.sh", ["reboot"]], restart=True))
    w.respond("ctl.sh", ctl("device restarting (normal)"))
    p = w.run(["", "1"], U)
    assert p.returncode == G.EXIT_PAUSED, p.stdout[-3000:]
    tries = w.state()["routes"]["restart_console"]
    assert [t["result"] for t in tries] == ["proven"] and "before the port could be opened" in tries[0]["seen"]


# ---- 2. U7.4: the button falls back to safe mode; recorded, and the flow goes on ---------------------------------------

def layer_b_recorder(w):
    """button.log as the recorder would write it: the requested safe mode (layer a), the tap, the console off the bus,
    back after 0.68 s with the unit's own layer-b start (verbatim), the table only on Ctrl-C."""
    import fw011 as W
    unit = [ln.split("] ", 1)[1] for ln in BUTTON_LAYER_B.splitlines() if ln.startswith("[")]
    first = W.safe_boot()
    tl = boot_timeline(start=5.0, text=first, gone_after=None, link_after=None)
    back = B.PortInfo(CONSOLE.path, 0x303A, 0x1001, "USB JTAG/serial debug unit")
    tl += [(12.0, "gone", CONSOLE), (12.68, "appear", back)]
    tl += [(12.8 + 0.01 * i, "data", (CONSOLE.path, (ln + "\n").encode())) for i, ln in enumerate(unit)]
    argv = [G.PORT_GLOB, w.log("button.log"), "--expect", "requested", "--max", "120", "--restart"]
    out = []
    rc = B.main(argv, ports=FakeWorld(tl), out=out.append)
    k = next(j for j, ln in enumerate(out) if ln.startswith("== bootlog verdicts"))
    j = next(j for j, ln in enumerate(out) if ln.startswith(G.mk("bl_appeared")))
    acts = [["out", x] for x in out[:j]] + [["wait_call", "ctl.sh", ["reboot", "--mode", "safe"], 1],
                                            ["out", out[j]], ["sleep", 0.3]]
    acts += [["out", x] for x in out[j + 1:k]] + [["sleep", 60]]    # console gone / back; the table on Ctrl-C
    return {"do": acts, "rc": rc, "on_int": "\n".join(out[k:]) + "\n", "int_rc": rc}


def plan_u74(w):
    w.respond("bootlog.sh", layer_b_recorder(w))
    w.respond("ctl.sh", ctl("device restarting (safe)"))
    w.respond("ports.sh", w.ports())
    w.respond("info.sh", w.info(w.m80_flash))


@pytest.mark.parametrize("seen", ["1", "3"])       # FLASH MODE with its button / "FLASH MODE, then ... SAFE MODE"
def test_u7_4_the_button_falls_back_by_a_full_reset(tmp_path, seen):
    w = World(tmp_path)
    proof(w, "U7.4")
    plan_u74(w)
    p = w.run(["", "1", "", seen, "1", "", "", "y"], U)
    assert p.returncode == G.EXIT_PAUSED, p.stdout[-4000:]           # U7.5 is next; the answers ran out there
    st = w.state()
    assert st["stop"] is None and st["done"]["U7.4"]["result"] == "GO ON" and st["pending"] == "U7.5"
    b = st["routes"]["button"]
    assert [t["result"] for t in b] == ["failed"]
    assert b[0]["seen"].startswith("FLASH MODE appeared, then a full reset (layer b) back to safe mode after")
    assert [t["result"] for t in st["routes"]["after_button"]] == ["proven"]
    assert "safe" not in st["routes"]                               # recorded on its own, not as U7.2's route
    assert "Start normally" in p.stdout and "reset reason: wdt" in p.stdout and "STOP  reset reason" not in p.stdout
    assert [t for t in w.tools_called() if t in ("ports.sh", "info.sh")] == ["ports.sh", "info.sh"]


def test_resume_at_the_real_u7_4_stop_with_continue(tmp_path):
    """The state the unit's session left (its shape: ~/m80-update-0.1.1/guide-state.json, read-only): everything to
    U7.3 done, U7.1 recorded FAILED on 'appeared, 0 lines', a STOP at U7.4 for 'reset reason: wdt'. CONTINUE runs U7.4
    with this code: the button's fallback recorded, no STOP; the report re-reads U7.1 as PROVEN."""
    w = World(tmp_path)
    w.seed_update("U7.4", installed="0.1.0")
    st = w.state()
    st.update({
        "stop": {"instruction": "Do nothing more. Keep the keyboard plugged in. Send the report and the output above.",
                 "reason": "The recorder said STOP: reset reason: wdt (start-up log).", "step": "U7.4",
                 "time": "2026-11-14T22:35:43"},
        "stop_history": [], "pending": None, "nexts": [], "restore_done": {}, "back_to_stock": None, "restored": None,
        "counters": {"U2.2 catch tries": 1},
        "flags": {"U6.1 console present": True, "app slot partly written": False, "download route": "present",
                  "flashed": "2026-11-14T20:29:00", "installed fw_ver": "0.1.0", "plugged": 1794713397.3181472},
        "routes": {
            "bootloader": [{"result": "proven", "seen": "screen: FLASH MODE, 'Ready to install firmware', one button "
                            "'Leave flash mode'; ports.sh listed the console and info.sh read m80fw 0.1.1",
                            "step": "U7.3", "time": "2026-11-14T22:32:14"}],
            "catch": [{"result": "proven", "seen": "caught on try 1 of 5; reset sent 216 ms after the console "
                       "appeared (console was open to it).", "step": "U2.2", "time": "2026-11-14T20:20:18"}],
            "restart_console": [{"result": "failed", "seen": "appeared, 0 lines", "step": "U7.1",
                                 "time": "2026-11-14T22:30:29"}],
            "safe": [{"result": "proven", "seen": "SAFE MODE; grey line 'USB console: back on the cable after 1.0 s "
                      "off, host connected'; ports.sh lists the console", "step": "U7.2",
                      "time": "2026-11-14T22:31:06"}],
            "start_normally": [{"result": "proven", "seen": "the home screen came", "step": "U7.2",
                                "time": "2026-11-14T22:31:09"}]},
    })
    json.dump(st, open(w.update_dir / "guide-state.json", "w"))
    w.plan = {}
    w.respond("pgrep", *[w.pgrep()] * 4)
    w.respond("m80d-session.sh", *[w.sim_session(before=VERSION)] * 4)
    plan_u74(w)
    p = w.run(["CONTINUE", "", "1", "", "1", "1", "", "", "y"], U)
    assert p.returncode == G.EXIT_PAUSED, p.stdout[-4000:]
    st = w.state()
    assert st["stop"] is None and st["stop_history"][-1]["step"] == "U7.4" and st["done"]["U7.4"]["result"] == "GO ON"
    tail = w.report().split("Routes on this keyboard", 1)[1]
    assert "PROVEN     the console after a plain ctl.sh reboot (U7.1)" in tail and "(re-read: the console came back)" \
        in tail
    assert "FAILED     the safe-mode screen's Flash mode button" in tail and "PROVEN     the flashing tool gets in from " \
        "the safe mode the button fell back to" in tail
    assert "PROVEN     ctl.sh reboot --mode bootloader" in tail
