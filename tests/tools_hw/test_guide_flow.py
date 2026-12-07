"""The guided first flash (tools/hw/hw_guide.py) driven end to end against stub tools (tests/tools_hw/guide_world.py):
the happy path through section 6 with the exact argv of every call, the write gate, an interrupted write, every
screen answer of 4.3, the resume rules, Ctrl-C with the m80d session reaped, and --restore."""
import json
import os
import re
import signal
import subprocess
import time

import pytest

import hw_guide as G
from guide_world import (CTL_STATUS, HAPPY, PORT, World, alive, answers, ctl, say, wait_for)  # noqa: F401


@pytest.fixture
def w(tmp_path):
    return World(tmp_path)


def done(w):
    return w.state()["done"]


def ok(p):
    return "exit %d\n%s" % (p.returncode, p.stdout[-6000:])


# ---- the whole session ----------------------------------------------------------------------------------------------

def test_happy_path_through_section_6(w):
    w.happy_plan()
    p = w.run(answers(w))
    assert p.returncode == 0, ok(p)
    assert w.calls() == w.happy_calls()                     # exactly the checklist's commands, in its order
    st = w.state()
    assert set(st["done"]) == set(G.MAIN_IDS)
    assert st["done"]["5.6"]["result"] == "SKIPPED" and st["stop"] is None
    assert st["values"]["PORT"] == PORT and st["values"]["SHA"] == w.sha8 and st["values"]["BUILD"] == w.bid + "-hw"
    rep = w.report()
    assert "Status: finished" in rep
    assert "LCD ID: OK 00 00 00" in rep and "touch at start-up: OK no_finger, 1312 ms (start-up log; first report 302 ms)" in rep
    assert re.search(r"4\.4 +touch first report +OK 302 ms after its reset, id 55/10/79 \(start-up log\)", rep)
    assert re.search(r"5\.4 +console after the restart +OK appeared", rep)
    assert re.search(r"6A +grey line +USB console: back on the cable after 1\.0 s off, host connected", rep)
    assert re.search(r"5\.4 +USB layer that acted +OK a \(the re-attach\)", rep)
    assert "Unknowns to settle on first boot" in rep and "Does the display start after power-on" in rep
    assert str(w.first / "boot1.log") in rep and str(w.first / "m80d-session.log") in rep
    assert p.stdout.rstrip().splitlines()[-1] == "Report: %s" % (w.first / "guide-report.txt")
    # the m80d session the guide started is gone
    pid = int((w.stub / "session.pid").read_text())
    assert wait_for(lambda: not alive(pid), 10)
    # everything shown and typed is in the transcript
    tr = st["transcripts"][0]
    text = open(tr).read()
    assert "> %s" % w.sha8 in text and "| PREFLIGHT: OK TO FLASH" in text


def test_status_runs_nothing(w):
    p = w.run([], ["--status"])
    assert p.returncode == 0 and "No session yet" in p.stdout and w.calls() == []
    w.happy_plan()
    w.run(answers(w, until="2.4"))
    p = w.run([], ["--status"])
    assert "Next: step 2.4" in p.stdout and "PORT=%s" % PORT in p.stdout


def test_only_listed_tools_and_no_builds(w, tmp_path):
    """1.4 / 1.5 check, never build: without the binaries the guide prints the build command and stops."""
    w.happy_plan()
    w.extra_env = {"M80D": str(tmp_path / "missing-m80d")}
    p = w.run(answers(w, until="1.6"))
    assert p.returncode == G.EXIT_PAUSED
    assert G.BUILD_HINT_HOST in p.stdout
    assert w.tools_called() == ["pgrep", "esptool"]
    w.extra_env = {"M80_GUIDE_IMAGE": str(tmp_path / "no-image.bin")}
    p = w.run(answers(w, start="1.4", until="1.6"))
    assert p.returncode == G.EXIT_PAUSED and G.BUILD_HINT_FW in p.stdout and "Never run that" in p.stdout
    assert w.tools_called() == ["pgrep", "esptool"]


# ---- the write gate --------------------------------------------------------------------------------------------------

@pytest.mark.parametrize("typed", ["", "nope", "00000000", "UPPER", "short", "SHA ", "RESTORE"])
def test_write_gate_refuses_anything_else(w, typed):
    w.seed_state("3.1")
    w.backup("written")
    w.plan = {"flash-app.sh": [w.flash()]}
    t = {"UPPER": w.sha8.upper(), "short": w.sha8[:7], "SHA ": w.sha8 + "x"}.get(typed, typed)
    assert t != w.sha8 and (typed != "UPPER" or t.lower() == w.sha8)
    p = w.run(["n", t])
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert "flash-app.sh" not in w.tools_called()
    assert "Nothing was run and nothing was written" in p.stdout
    assert "3.2" not in done(w)
    # what is shown before the gate
    for s in ("THIS STEP WRITES TO THE KEYBOARD", w.img, "To port:  %s" % PORT, w.sha8, w.bid + "-hw", w.bak):
        assert s in p.stdout


def test_write_gate_accepts_the_prefix_and_resumes_at_3_1(w):
    w.happy_plan()
    w.run(answers(w, until="3.2") + ["nope"])
    p = w.run(["n", w.sha8, "q"])                    # 3.1 again (a break before 3.2), the gate, quit at 3.3
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert w.calls()[-1] == ("flash-app.sh", w.argv("flash"))
    assert done(w)["3.2"]["result"] == "PASS"


def test_write_interrupted_runs_the_same_command_once_more_then_back_to_stock(w):
    w.happy_plan()
    w.plan["flash-app.sh"] = [w.flash("interrupted"), w.flash("verify")]
    p = w.run(answers(w, until="3.2") + [w.sha8, w.sha8, "n"])
    assert p.returncode == G.EXIT_BACK, ok(p)
    assert [c for c in w.calls() if c[0] == "flash-app.sh"] == [("flash-app.sh", w.argv("flash"))] * 2
    st = w.state()
    assert st["back_to_stock"]["step"] == "3.2" and "--restore" in p.stdout
    assert "Do not unplug" in p.stdout


def test_write_interrupted_then_ok_goes_on(w):
    w.happy_plan()
    w.plan["flash-app.sh"] = [w.flash("interrupted"), w.flash("ok")]
    p = w.run(answers(w, until="3.2") + [w.sha8, w.sha8, "q"])     # the retry asks for the prefix again
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert done(w)["3.2"]["result"] == "PASS"


def test_interrupted_write_resume_never_goes_back_to_2_1(w):
    w.happy_plan()
    w.plan["flash-app.sh"] = [w.flash("interrupted"), w.flash("ok")]
    w.run(answers(w, until="3.2") + [w.sha8, "nope"])           # the retry is cancelled at the gate
    p = w.run([w.sha8, "q"])
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert "The last write was interrupted" in p.stdout
    assert [t for t in w.tools_called() if t == "flash-app.sh"] == ["flash-app.sh"] * 2
    assert w.tools_called().count("ports.sh") == 1                # no 2.1-2.3 again


def test_sha_mismatch_refusal_sends_back_to_1_6(w):
    w.happy_plan()
    w.plan["flash-app.sh"] = [w.flash("sha"), w.flash("ok")]
    w.plan["preflight.sh"] = [w.preflight_ok(), w.preflight_ok()]
    p = w.run(answers(w, until="3.2") + [w.sha8, "", "n", w.sha8, "q"])
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert w.tools_called()[-3:] == ["flash-app.sh", "preflight.sh", "flash-app.sh"]
    assert done(w)["3.2"]["result"] == "PASS"


# ---- section 2 and 3 rules -------------------------------------------------------------------------------------------

def test_backup_already_exists_goes_on(w):
    w.happy_plan()
    w.plan["backup.sh"] = [w.backup("exists")]
    p = w.run(answers(w, until="3.1") + ["q"])
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert done(w)["2.4"]["result"] == "GO ON" and "earlier try" in done(w)["2.4"]["reason"]


def test_backup_failed_once_repeats_2_1_to_2_4(w):
    w.happy_plan()
    w.plan["backup.sh"] = [w.backup("failed"), w.backup("written")]
    w.plan["ports.sh"] = [w.ports(), w.ports()]
    w.plan["info.sh"] = [w.info(), w.info()]
    p = w.run(answers(w, until="2.5") + ["", ""] + answers(w, start="2.1", until="3.1") + ["q"])
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert w.tools_called()[3:] == ["ports.sh", "info.sh", "backup.sh", "ports.sh", "info.sh", "backup.sh"]
    assert done(w)["2.4"]["result"] == "PASS"


def test_unplugged_since_backup_repeats_2_1_to_2_3(w):
    w.happy_plan()
    w.plan["ports.sh"] = [w.ports(), w.ports()]
    w.plan["info.sh"] = [w.info(), w.info()]
    p = w.run(answers(w, until="3.1") + ["y"] + answers(w, start="2.1", until="2.4") + [w.sha8, "q"])
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert w.tools_called()[3:] == ["ports.sh", "info.sh", "backup.sh", "ports.sh", "info.sh", "flash-app.sh"]
    assert w.tools_called().count("backup.sh") == 1


def test_resume_before_3_2_asks_about_unplugging(w):
    w.happy_plan()
    w.plan["ports.sh"] = [w.ports(), w.ports()]
    w.plan["info.sh"] = [w.info(), w.info()]
    w.run(answers(w, until="3.2") + ["q"])
    p = w.run(["y"] + answers(w, start="2.1", until="2.4") + ["q"])     # 3.1 again: yes -> 2.1-2.3 again
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert "Was the keyboard unplugged (or restarted) since step 2.4" in p.stdout
    assert w.tools_called()[-2:] == ["ports.sh", "info.sh"]


def test_image_changed_after_1_6_sends_back_to_1_6(w):
    w.happy_plan()
    w.plan["preflight.sh"] = [w.preflight_ok(), w.preflight_ok()]
    w.run(answers(w, until="2.1") + ["q"])
    data = open(w.img, "rb").read()
    open(w.img, "wb").write(data[:-1] + bytes([data[-1] ^ 1]))
    p = w.run([""])                                   # 1.6 again: preflight's SHA is not the file's now
    assert p.returncode == G.EXIT_STOP, ok(p)
    assert "changed since step 1.6" in p.stdout and w.tools_called().count("preflight.sh") == 2
    assert w.state()["stop"]["step"] == "1.6"


def test_image_changed_after_the_write_is_a_stop(w):
    w.seed_state("4.1")
    w.plan = {}
    data = open(w.img, "rb").read()
    open(w.img, "wb").write(data[:-1] + bytes([data[-1] ^ 1]))
    p = w.run([])
    assert p.returncode == G.EXIT_STOP and "changed after step 3.2" in p.stdout and w.calls() == []


# ---- 4.3: every screen answer ----------------------------------------------------------------------------------------

@pytest.mark.parametrize("ans,extra,rc,result", [
    ("1", [], None, "PASS"),
    ("2", ["y"], None, "GO ON"),
    ("2", ["n"], G.EXIT_STOP, None),
    ("3", [], G.EXIT_STOP, None),
    ("4", [], G.EXIT_STOP, None),
    ("5", ["1"], None, "GO ON"),                        # dark, then the home screen after waiting
    ("5", ["5", "n"], G.EXIT_BACK, None),               # still dark after 2 minutes: back to stock (7.1 d), not now
    ("6 a blue square", [], G.EXIT_STOP, None),
])
def test_screen_answers_at_4_3(w, ans, extra, rc, result):
    w.seed_state("4.1")
    w.happy_plan()
    w.plan = {"bootlog.sh": [w.boot1()]}
    p = w.run(["", ans] + extra + ["n", "q"])
    if rc is None:
        assert p.returncode == G.EXIT_PAUSED, ok(p)
        assert done(w)["4.3"]["result"] == result
        assert done(w)["4.4"]["result"] in ("PASS", "GO ON")
    else:
        assert p.returncode == rc, ok(p)
    if rc == G.EXIT_BACK:
        assert w.state()["back_to_stock"]["route"] == "d"
    if ans.startswith("6"):
        assert "a blue square" in w.report()


def test_unexpected_finger_safe_mode_twice_is_a_stop(w):
    w.seed_state("4.1")
    w.plan = {"bootlog.sh": [w.boot1()]}
    st = w.state()
    st["counters"] = {"unexpected finger safe mode": 1}
    json.dump(st, open(w.first / "guide-state.json", "w"))
    p = w.run(["", "2"])
    assert p.returncode == G.EXIT_STOP and w.state()["stop"]["step"] == "4.3"


# ---- STOP is final for that run; CONTINUE repeats the step -----------------------------------------------------------

def test_stop_then_continue_repeats_the_step(w):
    w.happy_plan()
    w.plan["info.sh"] = [w.info(mac="aa:bb:cc:dd:ee:ff", chip="ESP32-S3"), w.info()]
    p = w.run(answers(w, until="2.4"))
    assert p.returncode == G.EXIT_STOP, ok(p)
    assert w.state()["stop"]["step"] == "2.3" and "STOP at step 2.3" in w.report()
    n = len(w.calls())
    p = w.run(["no"])                                    # anything but CONTINUE: nothing runs
    assert p.returncode == G.EXIT_STOP and len(w.calls()) == n and "STOPPED at step 2.3" in p.stdout
    p = w.run(["CONTINUE", "n", "", "q"])                # not unplugged since 2.1 -> 2.3 again, then quit at 2.4
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert w.calls()[n:] == [("info.sh", w.argv("info"))]
    assert done(w)["2.3"]["result"] == "PASS" and w.state()["stop_history"][0]["step"] == "2.3"


def test_from_start_keeps_backup_and_logs(w):
    w.happy_plan()
    w.run(answers(w, until="2.5") + ["q"])
    assert os.path.exists(w.bak)
    p = w.run(["q"], ["--from-start"])
    assert p.returncode == G.EXIT_PAUSED
    assert os.path.exists(w.bak) and os.path.exists(w.bak + ".json")
    moved = [f for f in os.listdir(w.first) if f.startswith("guide-state.") and f != "guide-state.json"]
    assert len(moved) == 1 and "Moved aside" in p.stdout
    assert len([f for f in os.listdir(w.first) if f.startswith("guide-transcript-")]) >= 1
    assert w.state()["done"] == {}


# ---- Ctrl-C: the m80d session is reaped; the next run goes on at the same step ---------------------------------------

def test_ctrl_c_reaps_the_session_and_resume_goes_on(w):
    w.seed_state("5.1")
    w.plan = {}
    w.respond("pgrep", w.pgrep(), w.pgrep())
    w.respond("m80d-session.sh", w.session(), w.session())
    w.respond("ctl.sh", ctl(CTL_STATUS % "linked"), ctl(CTL_STATUS % "linked"))
    w.respond("firstboot-check.sh", w.firstboot("plug"), w.firstboot())
    p = w.start(["", "", ""])                            # 5.1, 5.2, 5.3; the check then waits
    assert wait_for(lambda: "firstboot-check.sh" in w.tools_called(), 30), p.stdout.read() if p.poll() else ""
    pid = int((w.stub / "session.pid").read_text())
    assert alive(pid)
    time.sleep(0.5)
    p.send_signal(signal.SIGINT)
    out, _ = p.communicate(timeout=60)
    assert p.returncode == G.EXIT_INTERRUPTED, out
    assert wait_for(lambda: not alive(pid), 10)
    fb = w.pids("firstboot-check.sh")[0]
    assert wait_for(lambda: not alive(fb), 10)
    st = w.state()
    assert "5.3" not in st["done"] and st["history"][-1]["result"] == "INTERRUPTED"
    assert "interrupted" in w.report() and out.rstrip().splitlines()[-1].startswith("Report: ")
    # the next run starts m80d again (5.1's command) and repeats 5.3
    p = w.run(["", "q"])
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert w.tools_called()[-3:] == ["pgrep", "m80d-session.sh", "firstboot-check.sh"]
    assert done(w)["5.3"]["result"] in ("PASS", "GO ON")


def test_ctrl_c_during_the_write_does_not_stop_it(w):
    w.happy_plan()
    slow = w.flash("ok")
    slow["do"] = [["sleep", 1.5]] + slow["do"]
    w.plan["flash-app.sh"] = [slow]
    p = w.start(answers(w, until="3.2") + [w.sha8, ""])
    assert wait_for(lambda: "flash-app.sh" in w.tools_called(), 30)
    time.sleep(0.3)
    p.send_signal(signal.SIGINT)
    out, _ = p.communicate(timeout=60)
    assert "A write is running" in out and "OK: app written and verified by read-back" in out, out
    assert p.returncode == G.EXIT_INTERRUPTED
    assert w.state()["done"]["3.2"]["result"] == "PASS"


# ---- concurrent pieces: recorder + command ---------------------------------------------------------------------------

def test_recorder_is_ready_before_the_reboot(w):
    """5.4: the reboot is sent only after bootlog says it waits; the stub records only after the reboot call."""
    w.seed_state("5.4")
    w.plan = {}
    w.respond("pgrep", w.pgrep())
    w.respond("m80d-session.sh", w.session())
    w.respond("bootlog.sh", w.boot2())
    w.respond("ctl.sh", ctl("device restarting (normal)"))
    p = w.run(["", "1", "q"])
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert w.calls() == [("pgrep", w.argv("pgrep")), ("m80d-session.sh", []), ("bootlog.sh", w.argv("boot2")),
                         ("ctl.sh", w.argv("reboot"))]
    assert done(w)["5.4"]["result"] == "PASS"
    assert done(w)["5.4"]["values"]["M-Panel trigger armed"].startswith("OK yes, stored id 0xDF")


def test_forget_runs_only_when_a_table_asked_and_with_its_gate(w):
    w.seed_state("5.6")
    st = w.state()
    st["nexts"] = ["NEXT: Once the link is up, run: %s. Send this output." % "tools/hw/ctl.sh set dbg.safemode_panel "
                   "'{\"forget\": true}'"]
    json.dump(st, open(w.first / "guide-state.json", "w"))
    w.plan = {}
    w.respond("pgrep", w.pgrep(), w.pgrep())
    w.respond("m80d-session.sh", w.session(), w.session())
    w.respond("ctl.sh", ctl("ok"))
    p = w.run(["forget"])
    assert p.returncode == G.EXIT_PAUSED and "ctl.sh" not in w.tools_called()
    p = w.run(["FORGET", "q"])
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert w.calls()[-1] == ("ctl.sh", w.argv("forget"))


# ---- section 7 -------------------------------------------------------------------------------------------------------

def test_restore_with_its_gate(w):
    w.backup("written")
    w.plan = {}
    w.respond("ports.sh", w.ports(), w.ports())
    w.respond("restore-stock.sh", w.restore("ok"))
    p = w.run(["5", "", "", "restore"], ["--restore"])            # route e, 7.2, the gate: wrong case
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert "restore-stock.sh" not in w.tools_called()
    assert "THIS STEP WRITES EVERYTHING" in p.stdout and w.bak in p.stdout
    p = w.run(["5", "", "", "RESTORE", "", "", "y"], ["--restore"])
    assert p.returncode == 0, ok(p)
    assert w.calls()[-1] == ("restore-stock.sh", w.argv("restore"))
    assert w.state()["restored"]
    p = w.run([])
    assert p.returncode == 0 and "restored to stock" in p.stdout


def test_restore_via_route_f_catch(w):
    w.backup("written")
    w.plan = {}
    w.respond("catch.sh", w.catch("ok"))                           # route f: catch the console at power-on
    w.respond("ports.sh", w.ports())
    w.respond("restore-stock.sh", w.restore("ok"))
    p = w.run(["6", "", "", "RESTORE", "", "", "y"], ["--restore"])  # route f, catch, 7.2, gate, 7.3, 7.4
    assert p.returncode == 0, ok(p)
    assert ("catch.sh", []) in w.calls() and "Caught it" in p.stdout
    assert w.calls()[-1] == ("restore-stock.sh", w.argv("restore"))
    assert w.state()["restored"] and w.state()["facts"]["7.1"]["route"] == "f"


def test_restore_interrupted_repeats_until_ok(w):
    w.backup("written")
    w.plan = {}
    w.respond("ports.sh", w.ports())
    w.respond("restore-stock.sh", w.restore("interrupted"), w.restore("ok"))
    p = w.run(["2", "", "", "RESTORE", "RESTORE", "", "", "y"], ["--restore"])
    assert p.returncode == 0, ok(p)
    assert [c for c in w.calls() if c[0] == "restore-stock.sh"] == [("restore-stock.sh", w.argv("restore"))] * 2


def test_back_to_stock_offer_runs_section_7_from_route_d(w):
    w.seed_state("4.1")
    w.backup("written")
    w.plan = {"bootlog.sh": [w.boot1()], "ports.sh": [w.ports()], "restore-stock.sh": [w.restore("ok")]}
    p = w.run(["", "5", "5", "y", "", "RESTORE", "", "", "y"])
    assert p.returncode == 0, ok(p)
    assert "start at 7.1 d" in p.stdout
    assert w.tools_called() == ["bootlog.sh", "ports.sh", "restore-stock.sh"]


def test_restore_route_a_with_m80fw_010_says_use_f(w):
    """7.1 a needs m80fw 0.1.1: 0.1.0's reboot --mode bootloader restarts it normally (the first flash showed it)."""
    from guide_world import OLD, ctl_status
    w.backup("written")
    w.plan = {}
    w.respond("pgrep", w.pgrep())
    w.respond("m80d-session.sh", w.session(ver=OLD))
    w.respond("ctl.sh", ctl(ctl_status("linked", OLD)))
    w.respond("catch.sh", w.catch("ok"))
    w.respond("ports.sh", w.ports())
    w.respond("restore-stock.sh", w.restore("ok"))
    p = w.run(["1", "5", "", "", "RESTORE", "", "", "y"], ["--restore"])   # a (refused: 0.1.0), then f
    assert p.returncode == 0, ok(p)
    assert "m80fw 0.1.0 runs: its 'reboot --mode bootloader' restarts it normally" in p.stdout
    assert ("ctl.sh", ["reboot", "--mode", "bootloader"]) not in w.calls()
    assert ("catch.sh", []) in w.calls() and w.state()["restored"]


def test_write_interrupted_then_refused_is_back_to_stock_by_route_f(w):
    """3.2: the first try started writing, the retry was REFUSED with nothing written (the port changed): the app slot
    is partly written, so neither 'Do not unplug' nor 'the stock screen comes back' is true. Back to stock at 7.1 f."""
    w.happy_plan()
    w.plan["flash-app.sh"] = [w.flash("interrupted"), w.flash("port")]
    p = w.run(answers(w, until="3.2") + [w.sha8, w.sha8, "n"])
    assert p.returncode == G.EXIT_BACK, ok(p)
    st = w.state()
    assert st["back_to_stock"]["step"] == "3.2" and st["back_to_stock"]["route"] == "f"
    assert "partly written" in p.stdout and "catch.sh" in p.stdout
    assert "brings the stock screen back" not in p.stdout.split("Step 3.2: AGAIN", 1)[1]


def test_restore_route_f_is_retried_after_a_lost_race(w):
    w.backup("written")
    w.plan = {}
    w.respond("catch.sh", w.catch("lost"), w.catch("ok"))
    w.respond("ports.sh", w.ports())
    w.respond("restore-stock.sh", w.restore("ok"))
    p = w.run(["6", "", "6", "", "", "RESTORE", "", "", "y"], ["--restore"])   # f (lost), f again (caught), 7.2..
    assert p.returncode == 0, ok(p)
    assert w.tools_called().count("catch.sh") == 2 and "That is normal" in p.stdout
    assert w.state()["restored"]


def test_restore_route_f_with_a_console_on_the_bus_goes_on(w):
    w.backup("written")
    w.plan = {}
    w.respond("catch.sh", w.catch("present"))
    w.respond("ports.sh", w.ports())
    w.respond("restore-stock.sh", w.restore("ok"))
    p = w.run(["6", "", "", "RESTORE", "", "", "y"], ["--restore"])
    assert p.returncode == 0, ok(p)
    assert "route f: a USB console was on the bus already" in p.stdout and "did not win" not in p.stdout


def test_restore_route_f_with_two_consoles_is_a_stop(w):
    w.backup("written")
    w.plan = {"catch.sh": [w.catch("many")]}
    p = w.run(["6", ""], ["--restore"])
    assert p.returncode == G.EXIT_STOP, ok(p)
    assert "another Espressif device" in w.state()["stop"]["instruction"]
    assert "restore-stock.sh" not in w.tools_called()


def test_no_route_left_says_try_f_again_until_f_is_ruled_out(w):
    w.backup("written")
    w.plan = {}
    p = w.run(["7"], ["--restore"])                              # "none of these works": f was never even tried
    assert p.returncode == G.EXIT_STOP and "Route f is still the way back" in w.state()["stop"]["instruction"]
    assert "Do not try anything else" not in w.state()["stop"]["instruction"]
    w2 = World(w.root / "w2")
    w2.backup("written")
    w2.plan = {"catch.sh": [w2.catch("never")] * 3}
    p = w2.run(["6", "", "6", "", "6", "", "6"], ["--restore"])   # three failures that are not a lost race
    assert p.returncode == G.EXIT_STOP, ok(p)
    assert "Do not try anything else" in w2.state()["stop"]["instruction"]
    assert w2.tools_called().count("catch.sh") == 3 and "no longer offered" in p.stdout
