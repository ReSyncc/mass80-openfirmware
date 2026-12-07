"""bootlog / firstboot-check verdicts on m80fw 0.1.1 output (lines rendered from the firmware's formats, fw011.py):
the boot line's touch timing, the USB line and which layer acted, the full-reset fallback, the safe-mode screen's USB
line, flash mode and its button, the start-up time, the console after a software restart (--restart), and the new
dbg.safemode keys through the link. 0.1.0's forms are covered in test_bootlog / test_fwlog."""
import pytest

import fw011 as W
import hw_bootlog as B
import hw_firstboot as F
from test_bootlog import LINK, FakeWorld, boot_timeline, facts, levels
from test_firstboot import dbg, status, write_reads

SAFE_ENDED = [(0.0, "bootlog session x: console c"), (0.0, "ended: recorded for --max 25 s (the console was still there)")]


def v(vs, name):
    return next((x for x in vs if x.name == name), None)


# ---- the boot line's touch timing -----------------------------------------------------------------------------------

def test_power_on_011():
    f = facts(W.normal_boot())
    b = f.sm_boots[0]
    assert b["timing"] == {"ready": 302, "finger": None, "id": "55/10/79", "reset": True} and b["touch_ms"] == 1312
    vs = B.verdicts(f)
    lv = levels(vs)
    assert "STOP" not in lv.values() and "WARN" not in lv.values(), [(x.level, x.name, x.value) for x in vs]
    t = v(vs, "touch at start-up")
    assert t.level == "OK" and "first report 302 ms" in t.value and "1.65 s" in t.meaning
    r = v(vs, "touch first report")
    assert r.level == "OK" and r.value.startswith("302 ms after its reset, id 55/10/79") and "600 ms" in r.meaning
    u = v(vs, "USB at start-up")
    assert u.level == "OK" and u.value.startswith("power_on -> untouched") and "no USB layer" in u.meaning
    assert v(vs, "USB layer that acted").value.startswith("- (nothing to do")
    assert v(vs, "start-up time").value.startswith("home screen %d ms after the reset; touch check 1312 ms" % (1300 + 700))


@pytest.mark.parametrize("touch,kw,level,needle", [
    ("not_ready", {"ready": None}, "WARN", "no valid report within 600 ms"),
    ("no_finger", {"touch_ms": 1700}, "NOTE", "longer than the contract's 1.65 s"),
    ("held", {"finger": 0, "decision": "finger_held"}, "NOTE", "held 1500 ms"),
    ("no_controller", {}, "WARN", "finger-hold"),
])
def test_touch_outcomes_011(touch, kw, level, needle):
    f = facts(W.normal_boot(touch=touch, **kw))
    t = v(B.verdicts(f), "touch at start-up")
    assert t.level == level and needle in t.meaning, (t.level, t.meaning)
    if touch == "no_controller":
        assert v(B.verdicts(f), "touch first report") is None     # no timing on that line


def test_010_touch_line_keeps_its_old_reading():
    f = facts(W.normal_boot(fw="0.1.0", version="0.1.0"))
    t = v(B.verdicts(f), "touch at start-up")
    assert t.level == "OK" and "0.1.0" in t.meaning and v(B.verdicts(f), "touch first report") is None
    assert f.usb_starts == []


# ---- USB at start-up, the layers ------------------------------------------------------------------------------------

def test_restart_re_attach_is_layer_a():
    f = facts(W.normal_boot(reset="sw", record="kept", usb=W.usb_line("released", 1003), seen="0xDF", armed="yes"))
    vs = B.verdicts(f, restart=True)
    u = v(vs, "USB at start-up")
    assert u.level == "OK" and "attached 1003 ms later" in u.value and "layer a" in u.meaning
    assert v(vs, "USB layer that acted").value.startswith("a (the re-attach)")
    assert v(vs, "console after the restart").level == "OK"


def test_full_reset_fallback_is_layer_b():
    text = W.safe_boot(reset="sw", host_ms=None, usb_texts=[W.usb_text("back", host=False)])   # no host comes
    text += W.escalation_lines()
    text += W.safe_boot(reset="wdt", usb=W.usb_line("power_on", layer_b=True), usb_texts=[W.usb_text("full")])
    f = facts(text, SAFE_ENDED)
    assert f.escalated and [x["layer"] for x in f.usb_starts] == ["a", "b"]
    vs = B.verdicts(f, expect="requested")
    lay = v(vs, "USB layer that acted")
    assert lay.level == "NOTE" and lay.value.startswith("b (the full-reset fallback)")
    assert v(vs, "USB at start-up").level == "NOTE" and "layer b" in v(vs, "USB at start-up").meaning
    line = v(vs, "safe-mode USB line")
    assert line.value == W.usb_text("full") and line.level == "NOTE"


def test_stale_force_download_flag_is_reported():
    f = facts(W.normal_boot(reset="sw", usb=W.usb_line("released", 1001, fdl=True)))
    u = v(B.verdicts(f), "USB at start-up")
    assert u.level == "NOTE" and "force-download flag" in u.meaning


def test_a_usb_line_cut_short_by_the_link_is_still_read():
    long = W.usb_line("handed_back", 1000)[:150] + "..."
    lf = F.link_facts([(3, "safemode", long)])
    assert lf.usb_starts[0]["found"] == "handed_back" and lf.usb_starts[0]["truncated"]


# ---- safe mode and flash mode -----------------------------------------------------------------------------------------

def test_safe_mode_after_reboot_safe():
    f = facts(W.safe_boot(), SAFE_ENDED)
    vs = B.verdicts(f, expect="requested", restart=True)
    lv = levels(vs)
    assert lv["safe-mode decision"] == "OK" and v(vs, "safe mode").value.startswith("requested")
    assert v(vs, "USB host").value == "reset the console 180 ms after it was attached"
    line = v(vs, "safe-mode USB line")
    assert line.level == "OK" and line.value == "USB console: back on the cable after 1.0 s off, host connected"
    assert len(line.lines) == 2                                    # "no host yet" first, then connected
    assert "STOP" not in lv.values()


def test_safe_mode_without_a_host_warns():
    f = facts(W.safe_boot(host_ms=None, usb_texts=[W.usb_text("back", host=False)]), SAFE_ENDED)
    line = v(B.verdicts(f, expect="requested"), "safe-mode USB line")
    assert line.level == "WARN" and "no host" in line.value


def test_flash_mode_by_command_and_by_button():
    f = facts(W.safe_boot(flash=True), SAFE_ENDED)
    assert f.flash_mode and f.safe_mode == "requested, flash mode" and f.flash_screen == "up"
    vs = B.verdicts(f, expect="requested")
    assert v(vs, "flash mode").value == "screen up with the 'Leave flash mode' button"
    assert v(vs, "safe-mode decision").level == "OK"
    f = facts(W.safe_boot(flash=True, no_touch=True), SAFE_ENDED)
    assert v(B.verdicts(f), "flash mode").value == "screen up without the button (no touch)"
    f = facts(W.safe_boot() + W.flash_button_lines(), SAFE_ENDED)
    vs = B.verdicts(f, expect="requested")
    b = v(vs, "Flash mode button")
    assert b.level == "OK" and b.value == "the console off the bus for 1000 ms, then attached again"
    assert f.usb_host == [180, 150] and f.flash_mode


# ---- --restart: the console must come back --------------------------------------------------------------------------

def test_restart_without_a_console_is_a_specific_warn():
    ev = [(0.0, "bootlog session x: console -"), (0.0, "ended: no USB console appeared within 30 s")]
    vs = B.verdicts(facts("", ev), restart=True)
    c = v(vs, "console after the restart")
    assert c.level == "WARN" and "re-attach (USB layer a) did not reach this Mac" in c.meaning
    assert "catch.sh" in c.action
    ev = [(0.0, "bootlog session x: console c"), (0.0, "ended: the console went away")]
    assert v(B.verdicts(facts("", ev), restart=True), "console after the restart").value == "appeared, 0 lines"
    assert v(B.verdicts(facts("", ev)), "console after the restart") is None       # only with --restart


def test_main_restart_waits_30_s_and_says_so(tmp_path):
    out = []
    w = FakeWorld([(40.0, "appear", LINK)])
    rc = B.main(["/dev/cu.usbmodem*", str(tmp_path / "r.log"), "--restart"], ports=w, out=out.append)
    text = "\n".join(out)
    assert rc == 0 and "up to 30 s" in text and "WARN  console after the restart: did not appear" in text
    assert 30 <= w.t < 32
    out = []
    rc = B.main(["/dev/cu.usbmodem*", str(tmp_path / "s.log"), "--restart", "--expect", "requested"],
                ports=FakeWorld([]), out=out.append)
    assert rc == B.EXIT_STOP                                         # a safe-mode test without a console: STOP
    out = []
    tl = boot_timeline(text=W.normal_boot(reset="sw", usb=W.usb_line("released", 1003)))
    rc = B.main(["/dev/cu.usbmodem*", str(tmp_path / "t.log"), "--restart"], ports=FakeWorld(tl), out=out.append)
    assert rc == 0 and any(x.startswith("OK    console after the restart: appeared") for x in out)


# ---- firstboot-check: the 0.1.1 keys of dbg.safemode, the link log ----------------------------------------------------

def test_firstboot_reads_the_011_dbg_keys(tmp_path):
    d1 = dbg(touch_ms=1312)
    d1["value"].update(W.dbg011())
    d2 = dbg(touch_ms=1312, boot_count=0, confirmed=True)
    d2["value"].update(W.dbg011())
    d = write_reads(str(tmp_path / "r"), status(6, 1, fw_ver="0.1.1"), status(41, 0, fw_ver="0.1.1"), d1, d2)
    vs = F.verdicts(F.load_read(d, 1), F.load_read(d, 2), 35, "0.1.1")
    assert v(vs, "firmware").level == "OK"
    t = v(vs, "touch at start-up")
    assert t.level == "OK" and "first report 302 ms" in t.value
    assert v(vs, "touch first report").value.startswith("302 ms after its reset, id 55/10/79 (dbg.safemode)")
    assert v(vs, "USB at start-up").value.startswith("power_on -> untouched (dbg.safemode)")
    assert v(vs, "USB layer that acted").level == "OK"
    # the image says 0.1.1 but 0.1.0 runs: STOP
    d = write_reads(str(tmp_path / "s"), status(6, 1), status(41, 0), dbg(), dbg(boot_count=0, confirmed=True))
    assert v(F.verdicts(F.load_read(d, 1), F.load_read(d, 2), 35, "0.1.1"), "firmware").level == "STOP"


def test_firstboot_after_a_restart_reports_the_layer_from_dbg(tmp_path):
    d1 = dbg(reset="sw")
    d1["value"].update(W.dbg011(found="released", acted=True, gap=1004, host=210, layer="a"))
    d = write_reads(str(tmp_path / "r"), status(6, 1, reset="sw"), status(41, 0, reset="sw"), d1, d1)
    vs = F.verdicts(F.load_read(d, 1), F.load_read(d, 2), 35)
    assert "attached 1004 ms later" in v(vs, "USB at start-up").value
    assert v(vs, "USB layer that acted").value.startswith("a (the re-attach)")
    assert v(vs, "USB host").value.startswith("reset the console 210 ms")


def test_link_log_011_without_dbg(tmp_path):
    import json
    msgs = W.link_msgs("a0a1a2a3a4a5a6a7-hw", usb=W.usb_line("released", 1002), reset="sw")
    log = "\n".join("device.log %s" % json.dumps({"lvl": 3, "tag": t, "msg": m}) for t, m in msgs) + "\n"
    d = write_reads(str(tmp_path / "r"), status(6, 1), status(41, 0), None, None)
    p = tmp_path / "log.txt"
    p.write_text(log)
    vs = F.verdicts(F.load_read(d, 1), F.load_read(d, 2), 35, None, None, "", None, F.load_link_log(str(p)))
    assert "first report 302 ms" in v(vs, "touch at start-up").value
    assert v(vs, "USB layer that acted").value.startswith("a (the re-attach) (link log)")
