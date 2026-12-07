"""The guide's update flow (tools/hw/first-flash.sh --update, docs/FIRST-FLASH.md Part 2) against stub tools whose
output comes from the real tools and the firmware's own log formats (guide_world.py, fw011.py): the happy path with
m80fw 0.1.0 installed (catch.sh) with the exact argv of every call, the route chosen from the installed version, each
route's failure branch, catch.sh's retries, the backup rules (never taken, must be there, must be this keyboard's), the
write gate, resume, the folders it must never touch, the report's last tables, and the doc parity of Part 2."""
import hashlib
import json
import os
import re
import shlex

import pytest

import hw_guide as G
from guide_world import OLD, PORT, VERSION, World, ctl, ctl_status, update_answers
from test_guide_docs import DOC

U = ["--update"]


@pytest.fixture
def w(tmp_path):
    return World(tmp_path)


def ok(p):
    return "exit %d\n%s" % (p.returncode, p.stdout[-6000:])


def done(w):
    return w.state()["done"]


def routes(w):
    return {k: [t["result"] for t in v] for k, v in w.state()["routes"].items()}


def sha(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


# ---- the whole update -----------------------------------------------------------------------------------------------

def test_happy_path_with_010_installed(w):
    first = w.home / "m80-first"                              # the first session's folder: must stay as it is
    first.mkdir(parents=True)
    (first / "guide-state.json").write_text('{"done": {}, "stop": {"step": "6B.B1"}}')
    (first / "boot1.log").write_text("the first session's log\n")
    w.update_plan()
    bak = (sha(w.bak), sha(w.bak + ".json"))
    before = {p.name: p.read_bytes() for p in first.iterdir()}
    p = w.run(update_answers(w), U, timeout=300)
    assert p.returncode == 0, ok(p)
    assert w.calls() == w.update_calls()                      # exactly Part 2's commands, in its order
    assert "backup.sh" not in w.tools_called() and "restore-stock.sh" not in w.tools_called()
    assert {p.name: p.read_bytes() for p in first.iterdir()} == before
    assert (sha(w.bak), sha(w.bak + ".json")) == bak          # the stock backup is read, never written
    st = w.state()
    assert st["flow"] == "update" and set(st["done"]) == set(G.UPDATE_IDS) and st["stop"] is None
    assert st["done"]["U6.10"]["result"] == "SKIPPED"
    assert all(v == ["proven"] for k, v in routes(w).items() if k != "safe"), routes(w)
    assert routes(w)["safe"] == ["proven", "proven"]           # U7.2 (the console), U7.4 (the tool gets in)
    rep = w.report()
    assert rep.startswith("MASS80 update to m80fw %s: guide report" % VERSION) and "Status: finished" in rep
    tail = rep.split("Routes on this keyboard", 1)[1]
    assert "Numbers for the firmware lane" in tail and "Output of the last command" not in tail   # the report's end
    for key, what in G.ROUTE_NAMES:
        state = "not tried" if key == "after_button" else "PROVEN"    # the button worked: no fallback to read from
        assert re.search(r"%s +%s" % (state, re.escape(what)), tail), what
    assert re.search(r"U7\.1 +\d+ ms after the device logged 'reboot requested by host'; \d+ ms after the command", tail)
    assert re.search(r"U6\.4 +OK 302 ms after its reset, id 55/10/79", tail)
    assert re.search(r"U7\.5 +1500 ms", tail) and "caught on try 1" in tail
    assert re.search(r"U7\.1 +OK a \(the re-attach\)", tail)
    # everything lives in the update's folder
    assert os.path.isfile(w.update_dir / "m80d-session.log") and st["transcripts"][0].startswith(str(w.update_dir))
    for log in ("boot1", "restart", "safe", "flash", "button", "finger", "power-on"):
        assert (w.update_dir / ("%s.log" % log)).is_file(), log


def test_status_and_from_start(w):
    p = w.run([], U + ["--status"])
    assert p.returncode == 0 and "No session yet" in p.stdout and "--update" in p.stdout and w.calls() == []
    w.seed_update("U5.1")
    p = w.run([], U + ["--status"])
    assert "Next: step U5.1" in p.stdout and "VERSION=%s" % VERSION in p.stdout
    w.backup("written")
    p = w.run(["q"], U + ["--from-start"])
    moved = [f for f in os.listdir(w.update_dir) if f.startswith("guide-state.") and f != "guide-state.json"]
    assert len(moved) == 1 and w.state()["done"] == {}


# ---- U1.7 / U4.1: the backup ----------------------------------------------------------------------------------------

def plan_until_backup(w):
    w.as_update()
    w.plan = {}
    w.respond("pgrep", w.pgrep())
    w.respond("esptool", w.esptool())
    w.respond("preflight.sh", w.preflight_ok())


def test_no_backup_is_a_stop_and_none_is_taken(w):
    plan_until_backup(w)
    p = w.run(["", "", "", ""], U)
    assert p.returncode == G.EXIT_STOP, ok(p)
    assert w.state()["stop"]["step"] == "U1.7" and "first flash's step 2.4" in p.stdout
    assert "backup.sh" not in w.tools_called() and not os.path.exists(w.bak)
    assert not (w.home / "m80-first").exists()


def test_a_backup_that_changed_is_a_stop(w):
    plan_until_backup(w)
    w.backup("written")
    meta = json.load(open(w.bak + ".json"))
    meta["sha256"] = "0" * 64
    json.dump(meta, open(w.bak + ".json", "w"))               # test data in the fake home
    p = w.run(["", "", "", ""], U)
    assert p.returncode == G.EXIT_STOP and "is not the one its .json records" in p.stdout


def test_the_backup_of_another_keyboard_is_a_stop(w):
    w.seed_update("U4.1")
    st = w.state()
    st["facts"]["U3.1"]["chip"] = "ESP32-P4 v1.3 (MAC aa:bb:cc:dd:ee:ff)"
    json.dump(st, open(w.update_dir / "guide-state.json", "w"))
    w.plan = {}
    p = w.run(["n"], U)                                         # not unplugged since U2.2
    assert p.returncode == G.EXIT_STOP and "not this keyboard's" in p.stdout and w.calls() == []
    assert "a replug is harmless" in w.state()["stop"]["instruction"]


# ---- U2: the route from the installed version -----------------------------------------------------------------------

def plan_to_u2(w, installed, linked=True):
    plan_until_backup(w)
    w.backup("written")
    w.respond("pgrep", w.pgrep())
    w.respond("m80d-session.sh", w.sim_session(before=installed) if linked else w.session(linked=False))
    if linked:
        w.respond("ctl.sh", ctl(ctl_status("linked", installed)))


def test_011_installed_takes_flash_mode_not_catch(w):
    plan_to_u2(w, VERSION)
    w.respond("ctl.sh", ctl("device restarting (bootloader)"))
    w.respond("ports.sh", w.ports())
    w.respond("info.sh", w.info(w.m80_flash))
    p = w.run(update_answers(w, until="U5.1") + ["", "1", ""], U)     # U2.2: Enter, screen 1; U3.1: Enter
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert "catch.sh" not in w.tools_called()
    assert w.calls()[-3:] == [("ctl.sh", ["reboot", "--mode", "bootloader"]), ("ports.sh", []), ("info.sh", [PORT])]
    assert done(w)["U2.2"]["result"] == "PASS" and routes(w) == {"bootloader": ["proven"]}
    assert "same version as the image" in p.stdout            # 0.1.1 over 0.1.1: shown, not refused


def test_011_route_without_a_console_falls_back_to_catch(w):
    plan_to_u2(w, VERSION)
    w.respond("ctl.sh", ctl("device restarting (bootloader)"))
    w.respond("ports.sh", *[w.ports("none")] * 3)
    w.respond("catch.sh", w.catch("ok"))
    w.respond("info.sh", w.info(w.old_flash))
    p = w.run(update_answers(w, until="U5.1") + ["", "3", "", ""], U)   # screen: the home screen; catch: Enter
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert [t for t in w.tools_called() if t in ("ports.sh", "catch.sh")] == ["ports.sh"] * 3 + ["catch.sh"]
    r = w.state()["routes"]
    assert r["bootloader"][0]["result"] == "failed" and "no USB console" in r["bootloader"][0]["seen"]
    assert r["catch"][0]["result"] == "proven"


def test_011_info_fails_after_flash_mode_then_catch(w):
    plan_to_u2(w, VERSION)
    from hw_esptool_wrapper import PortIdentity
    w.respond("ctl.sh", ctl("device restarting (bootloader)"))
    w.respond("ports.sh", w.ports())
    w.respond("info.sh", w.info(w.m80_flash, port_ident=PortIdentity(PORT, 0x303A, 0x4001, "MASS80 Screen (m80fw)")),
              w.info(w.old_flash))
    w.respond("catch.sh", w.catch("ok"))
    p = w.run(update_answers(w, until="U5.1") + ["", "1", "", "", ""], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert [t for t in w.tools_called() if t in ("info.sh", "catch.sh")] == ["info.sh", "catch.sh", "info.sh"]
    tries = w.state()["routes"]["bootloader"]
    assert tries[-1]["result"] == "failed" and "info.sh could not reach" in tries[-1]["seen"]
    assert done(w)["U3.1"]["result"] == "PASS"


def test_no_link_goes_to_catch(w):
    plan_to_u2(w, OLD, linked=False)
    w.respond("ctl.sh", ctl("endpoint auto (usb filter 303a:4001 \"MASS80 Screen (m80fw)\")"))
    w.respond("catch.sh", w.catch("ok"))
    p = w.run(update_answers(w, until="U2.1") + ["", "1", ""], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert done(w)["U2.1"]["result"] == "GO ON" and done(w)["U2.2"]["result"] == "PASS"
    assert ("ctl.sh", ["devices"]) in w.calls() and "Which m80fw runs is not known" in p.stdout


def test_no_link_and_the_stock_screen_is_the_wrong_flow(w):
    plan_to_u2(w, OLD, linked=False)
    w.respond("ctl.sh", ctl("endpoint auto"))
    p = w.run(update_answers(w, until="U2.1") + ["", "2"], U)
    assert p.returncode == G.EXIT_STOP, ok(p)
    assert w.state()["stop"]["step"] == "U2.1" and "tools/hw/first-flash.sh" in w.state()["stop"]["instruction"]
    assert "catch.sh" not in w.tools_called()


def test_010_says_why_catch_is_the_only_route(w):
    plan_to_u2(w, OLD)
    w.respond("catch.sh", w.catch("ok"))
    p = w.run(update_answers(w, until="U3.1"), U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert "m80fw 0.1.0 is installed. Its 'reboot --mode bootloader' restarts it normally" in p.stdout
    assert ("ctl.sh", ["reboot", "--mode", "bootloader"]) not in w.calls()


# ---- catch.sh's retries -----------------------------------------------------------------------------------------------

def test_lost_races_are_retried_on_the_owners_say_so_then_stop(w):
    w.seed_update("U2.2")
    w.plan = {}
    w.respond("catch.sh", *[w.catch("lost")] * 5)
    p = w.run(["", "y", "", "y", "", "y", "", "y", ""], U)
    assert p.returncode == G.EXIT_STOP, ok(p)
    assert w.tools_called().count("catch.sh") == G.CATCH_TRIES == 5
    assert "did not catch the console in 5 tries" in p.stdout and "won the race" in w.report()
    assert w.state()["routes"]["catch"][-1]["result"] == "failed"
    # CONTINUE gives catch.sh its tries again
    w.respond("catch.sh", w.catch("ok"))
    w.respond("info.sh", w.info(w.old_flash))
    p = w.run(["CONTINUE", "", ""], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert done(w)["U2.2"]["result"] == "PASS" and w.state()["routes"]["catch"][-1]["result"] == "proven"


def test_no_retry_pauses_and_the_next_run_goes_on_at_u2_2(w):
    w.seed_update("U2.2")
    w.plan = {}
    w.respond("catch.sh", w.catch("never"), w.catch("ok"))
    w.respond("info.sh", w.info(w.old_flash))
    p = w.run(["", "n"], U)
    assert p.returncode == G.EXIT_PAUSED and "never appeared" in w.report()
    p = w.run(["", ""], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert "catch.sh, try 2 of 5" in p.stdout and done(w)["U2.2"]["result"] == "PASS"


def test_a_console_on_the_bus_already_is_used(w):
    w.seed_update("U2.2")
    w.plan = {}
    w.respond("catch.sh", w.catch("present"))
    p = w.run([""], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert done(w)["U2.2"]["result"] == "GO ON" and w.state()["values"]["PORT"] == PORT


def test_two_consoles_stop_before_anything(w):
    w.seed_update("U2.2")
    w.plan = {"catch.sh": [w.catch("many")]}
    p = w.run([""], U)
    assert p.returncode == G.EXIT_STOP, ok(p)
    assert "another Espressif device" in w.state()["stop"]["instruction"] and "info.sh" not in w.tools_called()


def test_a_new_visit_to_u2_2_gets_all_its_tries_and_keeps_the_earlier_proof(w):
    w.seed_update("U5.1")
    st = w.state()
    st["counters"] = {"U2.2 catch tries": 4, "U3.1 failed": 1}
    st["routes"] = {"catch": [{"result": "proven", "seen": "caught on try 4 of 5", "step": "U2.2", "time": "t"}]}
    json.dump(st, open(w.update_dir / "guide-state.json", "w"))
    w.plan = {}
    w.respond("pgrep", w.pgrep())
    w.respond("m80d-session.sh", w.session(linked=False))
    w.respond("ctl.sh", ctl("endpoint auto"))
    w.respond("catch.sh", *[w.catch("lost")] * 5)
    p = w.run(["n", "y", "", "4", "", "y", "", "y", "", "y", "", "y", ""], U)   # U5.1: unplugged -> U2.1, U2.2
    assert p.returncode == G.EXIT_STOP, ok(p)
    assert "catch.sh, try 1 of 5" in p.stdout and w.tools_called().count("catch.sh") == 5
    tries = [t["result"] for t in w.state()["routes"]["catch"]]
    assert tries == ["proven", "failed"]
    assert re.search(r"PROVEN +catch\.sh at power-on", w.report())


def test_another_m80d_stops_catch(w):
    w.seed_update("U2.2")
    w.plan = {}
    w.respond("catch.sh", w.catch("m80d"))
    p = w.run([""], U)
    assert p.returncode == G.EXIT_STOP and "an m80d is running" in p.stdout


# ---- U3.1 and the write ----------------------------------------------------------------------------------------------

def test_the_stock_firmware_installed_is_the_wrong_flow(w):
    w.seed_update("U3.1")
    w.plan = {"info.sh": [w.info()]}
    p = w.run(["n", ""], U)
    assert p.returncode == G.EXIT_STOP, ok(p)
    assert "smartKeyboard 0.13.4" in p.stdout and "tools/hw/first-flash.sh --from-start" in w.state()["stop"][
        "instruction"]
    assert "flash-app.sh" not in w.tools_called()


@pytest.mark.parametrize("typed", ["", "nope", "RESTORE", "UPPER"])
def test_the_write_gate_refuses_anything_else(w, typed):
    w.seed_update("U5.1")
    w.plan = {"flash-app.sh": [w.flash()]}
    p = w.run(["n", "n", w.sha8.upper() if typed == "UPPER" else typed], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert "flash-app.sh" not in w.tools_called() and "Nothing was run and nothing was written" in p.stdout
    assert "THIS STEP WRITES TO THE KEYBOARD" in p.stdout and "--update --restore" in p.stdout


def test_the_write_with_its_gate(w):
    w.seed_update("U5.1")
    w.plan = {"flash-app.sh": [w.flash()]}
    p = w.run(["n", "n", w.sha8, "q"], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert w.calls() == [("flash-app.sh", w.argv("flash"))] and done(w)["U5.2"]["result"] == "PASS"


def plan_back_at_u2(w):
    """What U2.1/U2.2 run after the guide went back from U5.2: m80d (no link: the app is half written), catch.sh."""
    w.respond("pgrep", w.pgrep())
    w.respond("m80d-session.sh", w.session(linked=False))
    w.respond("ctl.sh", ctl("endpoint auto"))
    w.respond("catch.sh", w.catch("ok"))
    w.respond("info.sh", w.info(w.old_flash))


def test_a_write_that_fails_twice_goes_back_to_u2_2_not_to_stock(w):
    w.seed_update("U5.1")
    w.plan = {"flash-app.sh": [w.flash("interrupted"), w.flash("verify"), w.flash()]}
    plan_back_at_u2(w)
    p = w.run(["n", "n", w.sha8, w.sha8, "", "4", "", "", "n", w.sha8, "q"], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    st = w.state()
    assert st["back_to_stock"] is None and "BACK TO STOCK" not in p.stdout
    assert "partly written" in p.stdout and "never touches the bootloader" in p.stdout
    assert "first-flash.sh --update --restore" in p.stdout     # stays available
    assert [t for t in w.tools_called() if t in ("flash-app.sh", "catch.sh", "info.sh")] == [
        "flash-app.sh", "flash-app.sh", "catch.sh", "info.sh", "flash-app.sh"]
    assert st["done"]["U5.2"]["result"] == "PASS" and "U5.2 interrupted" not in st["counters"]


@pytest.mark.parametrize("second", ["port", "gone", "failed"])
def test_interrupted_then_nothing_written_goes_back_to_u2_2(w, second):
    """The reviewer's loop: the retry is REFUSED (or FAILED) with nothing written because the chip left the downloader.
    That is not an interrupted write: back to U2.2, the counter cleared, no 'Do not unplug' STOP."""
    w.seed_update("U5.1")
    w.plan = {"flash-app.sh": [w.flash("interrupted"), w.flash(second)]}
    p = w.run(["n", "n", w.sha8, w.sha8], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)                # back at U2.1, where the answers ran out
    st = w.state()
    assert st["stop"] is None and "U5.2 interrupted" not in st["counters"] and "U2.2" not in st["done"]
    assert "Nothing was written in this try" in p.stdout and "catch.sh" in p.stdout
    assert st["flags"]["U2.2 catch only"] is True


def test_refused_for_another_reason_is_a_stop_and_resume_asks_again(w):
    w.seed_update("U5.1")
    w.plan = {"flash-app.sh": [w.flash("interrupted"), w.flash("refused")]}
    p = w.run(["n", "n", w.sha8, w.sha8], U)
    assert p.returncode == G.EXIT_STOP, ok(p)
    ins = w.state()["stop"]["instruction"]
    assert "--update --from-start" in ins and "partly written" in ins and "stock screen" not in ins
    assert "U5.2 interrupted" not in w.state()["counters"]
    w.respond("pgrep", w.pgrep())
    w.respond("m80d-session.sh", w.session(linked=False))
    w.respond("ctl.sh", ctl("endpoint auto"))
    p = w.run(["CONTINUE", "y", "", "q"], U)                    # unplugged since U2.2: yes -> U2.1 again
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert "Was the keyboard unplugged or restarted since step U2.2" in p.stdout
    assert w.tools_called()[-3:] == ["pgrep", "m80d-session.sh", "ctl.sh"]


def test_refused_with_nothing_ever_written_says_the_installed_m80fw_comes_back(w):
    w.seed_update("U5.1")
    st = w.state()
    st["facts"]["U3.1"]["installed version"] = OLD
    json.dump(st, open(w.update_dir / "guide-state.json", "w"))
    w.plan = {"flash-app.sh": [w.flash("refused")]}
    p = w.run(["n", "n", w.sha8], U)
    assert p.returncode == G.EXIT_STOP, ok(p)
    ins = w.state()["stop"]["instruction"]
    assert "starts the installed m80fw %s again" % OLD in ins and "stock screen" not in ins


def test_resume_after_an_interrupted_write_asks_whether_it_was_touched(w):
    w.seed_update("U5.2", **{})
    st = w.state()
    st["counters"] = {"U5.2 interrupted": 1}
    json.dump(st, open(w.update_dir / "guide-state.json", "w"))
    w.plan = {}
    w.respond("pgrep", w.pgrep())
    w.respond("m80d-session.sh", w.session(linked=False))
    w.respond("ctl.sh", ctl("endpoint auto"))
    p = w.run(["n", "", "q"], U)                                # not untouched: back to U2.1, no write on a stale PORT
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert "Is the keyboard still plugged in, untouched" in p.stdout and "flash-app.sh" not in w.tools_called()
    assert "U5.2 interrupted" not in w.state()["counters"]


def test_restore_after_a_stop_says_what_continue_does(w):
    w.seed_update("U5.1")
    w.plan = {"flash-app.sh": [w.flash("refused")]}
    w.run(["n", "n", w.sha8], U)
    assert w.state()["stop"]["step"] == "U5.2"
    p = w.run(["no"], U + ["--restore"])
    assert p.returncode == G.EXIT_STOP and "To start section 7 (back to stock) anyway, type CONTINUE" in p.stdout
    assert "To repeat step U5.2" not in p.stdout and w.calls()[-1][0] == "flash-app.sh"


def test_resume_before_the_write_asks_about_unplugging(w):
    w.seed_update("U5.1")
    w.plan = {}
    w.respond("pgrep", w.pgrep())
    w.respond("m80d-session.sh", w.sim_session())
    w.respond("ctl.sh", ctl(ctl_status("linked", OLD)))
    p = w.run(["y", "", "q"], U)                                # unplugged: yes -> U2.1 again
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert "Was the keyboard unplugged or restarted since step U2.2" in p.stdout
    assert done(w)["U2.1"]["result"] == "PASS" and "U2.2" not in done(w)
    assert w.tools_called() == ["pgrep", "m80d-session.sh", "ctl.sh"]


# ---- U7: each route's failure is recorded and the flow goes on -------------------------------------------------------

def proof(w, until, **kw):
    w.seed_update(until, installed=VERSION)
    w.plan = {}
    w.respond("pgrep", *[w.pgrep()] * 4)
    w.respond("m80d-session.sh", *[w.sim_session(before=VERSION, **kw)] * 4)


def test_u7_1_without_the_console_goes_on(w):
    proof(w, "U7.1")
    w.respond("bootlog.sh", w.bootlog("restart.log", "", image=False, restart=True, no_console=True))
    w.respond("ctl.sh", ctl("device restarting (normal)"))
    p = w.run(["", "1"], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)                # U7.2 is next; the answers ran out there
    assert done(w)["U7.1"]["result"] == "GO ON" and routes(w)["restart_console"] == ["failed"]
    assert "did not appear" in w.state()["routes"]["restart_console"][0]["seen"]
    assert w.state()["pending"] == "U7.2"                           # the flow went on to the next route


def test_u7_1_the_usb_layer_from_m80ds_log_when_the_console_missed_the_boot_lines(w):
    """A normal start prints its boot and USB lines once, about when the Mac enumerates the console; the link forwards
    them, so the layer still gets recorded."""
    import fw011 as FWL
    proof(w, "U7.1", device=[("safemode", FWL.boot_line(reset="sw", record="kept")),
                             ("safemode", FWL.usb_line("released", 1004))])
    w.respond("bootlog.sh", w.bootlog("restart.log", "I (2600) ui: screen: home\n", image=False,
                                      wait=["ctl.sh", ["reboot"]], restart=True))
    w.respond("ctl.sh", ctl("device restarting (normal)"))
    p = w.run(["", "1"], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    f = w.state()["facts"]["U7.1"]
    assert f["USB layer that acted"] == "a (m80d's log of the link)"
    assert "attached 1004 ms later" in f["USB at start-up"] and routes(w)["restart_console"] == ["proven"]


def test_u7_1_dark_after_a_restart_is_a_stop(w):
    proof(w, "U7.1")
    w.respond("bootlog.sh", w.u_restart())
    w.respond("ctl.sh", ctl("device restarting (normal)"))
    p = w.run(["", "2"], U)
    assert p.returncode == G.EXIT_STOP and w.state()["stop"]["step"] == "U7.1"


def test_u7_1_a_crash_is_a_stop(w):
    proof(w, "U7.1")
    w.respond("bootlog.sh", w.bootlog("restart.log", w.boot_text(reset="sw", extra="Guru Meditation Error: Core 0 "
                                                                                    "panic'ed\n"),
                                      image=False, wait=["ctl.sh", ["reboot"]], restart=True))
    w.respond("ctl.sh", ctl("device restarting (normal)"))
    p = w.run(["", "1"], U)
    assert p.returncode == G.EXIT_STOP and "crash" in w.state()["stop"]["reason"]


def test_u7_2_started_normally_goes_on(w):
    proof(w, "U7.2")
    w.respond("bootlog.sh", w.u_safe())
    w.respond("ctl.sh", ctl("device restarting (safe)"))
    p = w.run(["", "2"], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert done(w)["U7.2"]["result"] == "GO ON" and routes(w) == {"safe": ["failed"]}


def test_u7_2_without_a_console_goes_on_after_start_normally(w):
    proof(w, "U7.2")
    w.respond("bootlog.sh", w.u_safe())
    w.respond("ctl.sh", ctl("device restarting (safe)"))
    w.respond("ports.sh", w.ports("none"))
    p = w.run(["", "1", "2", "1.0", "4", "y"], U)              # grey line: no host yet, then no host after a reset
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert done(w)["U7.2"]["result"] == "GO ON"
    assert routes(w) == {"safe": ["failed"], "start_normally": ["proven"]}
    assert "no host yet" in w.state()["facts"]["U7.2"]["grey line"]


def test_u7_3_restarted_normally_goes_on(w):
    proof(w, "U7.3")
    w.respond("bootlog.sh", w.u_flash())
    w.respond("ctl.sh", ctl("device restarting (bootloader)"))
    p = w.run(["", "4"], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert done(w)["U7.3"]["result"] == "GO ON" and routes(w) == {"bootloader": ["failed"]}


def test_u7_3_info_fails_is_recorded_and_the_keyboard_replugged(w):
    proof(w, "U7.3")
    w.respond("bootlog.sh", w.u_flash())
    w.respond("ctl.sh", ctl("device restarting (bootloader)"))
    w.respond("ports.sh", w.ports())
    w.respond("info.sh", w.info())                            # not the m80fw app
    p = w.run(["", "1", "", "", "y"], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert done(w)["U7.3"]["result"] == "GO ON" and routes(w) == {"bootloader": ["failed"]}
    assert w.tools_called().count("m80d-session.sh") == 2      # stopped for the flashing tool, started for the replug


def test_u7_4_a_button_that_does_nothing_still_reads_safe_mode(w):
    proof(w, "U7.4")
    w.respond("bootlog.sh", w.u_safe(log="button.log", until_int=True, max_s=120))
    w.respond("ctl.sh", ctl("device restarting (safe)"))
    w.respond("ports.sh", w.ports())
    w.respond("info.sh", w.info(w.m80_flash))
    p = w.run(["", "1", "", "4", "1", "", "", "y"], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert done(w)["U7.4"]["result"] == "GO ON"
    assert routes(w) == {"button": ["failed"], "safe": ["proven"]}


def test_u7_5_no_safe_mode_from_the_finger_goes_on(w):
    proof(w, "U7.5")
    w.respond("bootlog.sh", w.bootlog("finger.log", w.boot_text(touch="not_ready"), image=False,
                                      expect="finger_held", max_s=25))
    p = w.run(["", "", "2"], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert done(w)["U7.5"]["result"] == "GO ON" and routes(w) == {"finger": ["failed"]}
    assert "not_ready" in w.state()["routes"]["finger"][0]["seen"]
    assert "info.sh" not in w.tools_called()


def test_u7_6_a_crash_at_power_on_is_a_stop(w):
    proof(w, "U7.6")
    w.respond("bootlog.sh", w.bootlog("power-on.log", w.boot_text(extra="abort() was called at PC 0x4ff0\n"),
                                      initially=True))
    p = w.run(["", "1"], U)
    assert p.returncode == G.EXIT_STOP and w.state()["stop"]["step"] == "U7.6"


# ---- Part 2 of docs/FIRST-FLASH.md: the same steps, the same commands --------------------------------------------------

def part2():
    return open(DOC, encoding="utf-8").read().split("# Part 2: updating m80fw", 1)[1]


def test_every_part_2_step_has_a_guide_step_and_the_reverse():
    doc = re.findall(r"^\*\*(U\d\.\d+)\b", part2(), re.M)
    assert doc == G.UPDATE_IDS, (doc, G.UPDATE_IDS)
    for sid in G.UPDATE_IDS:
        assert hasattr(G.Guide, "s_" + sid.replace(".", "_")), sid
    assert set(G.UPDATE_ALIAS.values()) <= set(G.UPDATE_IDS)


def test_the_u8_table_is_the_reports():
    sec = part2().split("## U8. What the update proves", 1)[1].split("\n## ", 1)[0]
    rows = [ln for ln in sec.splitlines() if ln.startswith("| ") and not ln.startswith(("| Route or number", "|---"))]
    assert [(q, by) for q, by, _ in G.UPDATE_UNKNOWNS] == [tuple(c.strip() for c in r.strip("|").split("|"))
                                                         for r in rows]
    for _q, _by, sources in G.UPDATE_UNKNOWNS:
        assert sources and all(sid in G.UPDATE_IDS for sid, _ in sources)


def doc_command(w, tool, argv):
    """A call as Part 2 writes it: ~ for the home, $PORT / $IMG / $BAK / $SHA for the values."""
    sub = {PORT: "$PORT", w.bak: "$BAK", w.sha8: "$SHA"}
    out = []
    for a in argv:
        if a.startswith(str(w.update_dir)):
            a = "~/" + os.path.relpath(a, str(w.home))
        elif a == w.img:
            a = "$IMG" if tool == "flash-app.sh" else G.DEFAULT_IMAGE
        else:
            a = sub.get(a, a)
        out.append(a if a.startswith(("$", "~")) else shlex.quote(a))
    head = {"pgrep": "pgrep", "esptool": ".venv/bin/python"}.get(tool, "tools/hw/" + tool)
    return " ".join([head] + out)


def test_no_tool_is_run_with_arguments_part_2_does_not_give(w):
    w.update_plan()
    calls = w.update_calls() + [("ctl.sh", ["reboot", "--mode", "bootloader"]), ("ctl.sh", ["devices"]),
                                ("ctl.sh", ["set", "dbg.safemode_panel", '{"forget": true}'])]
    text = part2()
    for tool, argv in calls:
        cmd = doc_command(w, tool, argv)
        assert cmd in text, cmd
    assert "~/m80-update-%s/" % VERSION in text and G.UPDATE_DIR % VERSION == "m80-update-%s" % VERSION


def test_the_update_flow_has_no_write_path_of_its_own():
    src = open(os.path.join(os.path.dirname(G.__file__), "hw_guide.py"), encoding="utf-8").read()
    body = src.split("# -- Part 2: the update flow", 1)[1].split("# -- section 7", 1)[0]
    tools = set(re.findall(r'self\.(?:run|start_bg)\("([\w.-]+)"', body))
    assert tools <= {"ctl.sh", "catch.sh", "info.sh", "bootlog.sh"}, tools
    assert '"m80-first"' not in body


# ---- more resume rules, section 7 from the update flow ----------------------------------------------------------------

def test_resume_inside_u6_starts_the_recorder_again(w):
    w.seed_update("U6.3")
    w.plan = {"bootlog.sh": [w.boot1()]}
    p = w.run(["", "1", "q"], U)
    assert p.returncode == G.EXIT_PAUSED, ok(p)
    assert "U6 starts again at U6.1" in p.stdout
    assert w.calls() == [("bootlog.sh", w.update_argv("boot1"))] and done(w)["U6.4"]["result"] == "PASS"


def test_restore_from_the_update_flow_keeps_its_own_folder(w):
    w.seed_update("U6.1")
    w.plan = {}
    w.respond("catch.sh", w.catch("ok"))
    w.respond("ports.sh", w.ports())
    w.respond("restore-stock.sh", w.restore("ok"))
    p = w.run(["6", "", "", "RESTORE", "", "", "y"], U + ["--restore"])   # route f (catch.sh), 7.2, 7.3, 7.4
    assert p.returncode == 0, ok(p)
    assert w.calls()[-1] == ("restore-stock.sh", w.argv("restore")) and w.state()["restored"]
    assert not (w.home / "m80-first").exists()
