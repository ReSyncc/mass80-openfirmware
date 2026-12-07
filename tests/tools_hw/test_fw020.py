"""bootlog verdicts on m80fw 0.2.0 output (fw020.py, the firmware's own formats): the power-on finger check without a
reset and its touch trace, the cut to Home as the start-up time, the reprint of safe mode's start-up lines (one start,
not two), the USB notes on their own line and the start after layer (b), Flash mode that changes the screen only, the
home hold. 0.1.1 and 0.1.0 output: test_fw011.py, test_bootlog.py, test_unit_20261114.py."""
import fw020 as X
import hw_bootlog as B
from test_bootlog import facts, levels

SAFE_ENDED = [(0.0, "bootlog session x: console c"), (0.0, "ended: recorded for --max 25 s (the console was still there)")]


def v(vs, name):
    return next((x for x in vs if x.name == name), None)


def test_power_on_020_not_reset_and_its_trace():
    f = facts(X.normal_boot())
    b = f.sm_boots[0]
    assert b["timing"] == {"ready": 4, "finger": None, "id": "64/31/11", "reset": False}
    assert f.fw_version == "0.2.0" and f.cut_ms == 2352
    vs = B.verdicts(f)
    assert "STOP" not in levels(vs).values(), [(x.level, x.name, x.value) for x in vs]
    assert "not reset" in v(vs, "touch at start-up").value
    assert "after the check began (not reset" in v(vs, "touch first report").value
    t = v(vs, "touch trace")
    assert t.level == "NOTE" and t.value.startswith("52 reads, 0 no answer; first answer 0 ms, first id 0 ms")
    assert v(vs, "start-up time").value.startswith("home screen (the cut) 2352 ms after the reset")
    assert len(f.touch_trace) == 1 and f.touch_trace[0]["kind"] == "not_reset"


def test_a_software_restart_resets_the_controller():
    f = facts(X.normal_boot(reset="sw"))
    assert f.sm_boots[0]["timing"]["reset"] is True and f.touch_trace[0]["kind"] == "reset"


def test_safe_mode_reprint_is_one_start():
    f = facts(X.safe_boot(), SAFE_ENDED)
    assert len(f.sm_boots) == 1 and f.reprints == 1 and len(f.usb_starts) == 1 and f.boots == 1
    vs = B.verdicts(f, expect="requested")
    assert v(vs, "safe-mode decision").level == "OK"


def test_two_real_starts_are_two():
    f = facts(X.normal_boot(cut=None) + X.normal_boot(cut=None))
    assert len(f.sm_boots) == 2 and f.reprints == 0


def test_layer_b_note_on_its_own_line_and_explained():
    """The USB line too long for the link's 180 bytes with its notes: they follow on "USB at start-up, also:"."""
    lines = X.safe_boot(reset="wdt", reprint=False).splitlines()
    i = next(k for k, l in enumerate(lines) if "USB at start-up:" in l)
    lines.insert(i + 1, X.esp("I", 1013, "safemode", X.R("usb_also").render("after a full reset (layer b)")))
    lines.insert(i + 2, X.esp("I", 1013, "safemode", X.R("usb_after_b").render(3000)))
    f = facts("\n".join(lines) + "\n", SAFE_ENDED)
    assert f.usb_starts[0]["layer_b"] and f.usb_starts[0]["layer"] == "b" and f.usb_after_b
    vs = B.verdicts(f, expect="requested")
    assert v(vs, "start after layer b").level == "NOTE"
    assert v(vs, "USB at start-up").level == "NOTE" and "layer b" in v(vs, "USB at start-up").value


def test_layer_b_note_on_the_same_line():
    f = facts(X.safe_boot(reset="wdt", reprint=False, layer_b=True), SAFE_ENDED)
    assert f.usb_starts[0]["layer_b"] and f.usb_after_b


def test_flash_button_020_changes_the_screen_only():
    f = facts(X.safe_boot() + X.flash_button_line(), SAFE_ENDED)
    assert f.flash_tapped == "a host has it" and f.flash_button is None and f.flash_screen == "up"
    b = v(B.verdicts(f, expect="requested"), "Flash mode button")
    assert b.level == "OK" and "no restart and no USB change" in b.meaning
    f2 = facts(X.safe_boot() + X.flash_button_line(host=False), SAFE_ENDED)
    assert v(B.verdicts(f2, expect="requested"), "Flash mode button").level == "WARN"


def test_home_hold_fired_and_its_safe_mode():
    f = facts(X.normal_boot() + X.home_hold_lines())
    assert f.home_hold["fired"] == ("3010", "1200", "2") and f.restarts[-1] == "into safe mode: home hold"
    h = v(B.verdicts(f, expect="home_hold"), "home hold")
    assert h.level == "OK" and "held 3010 ms" in h.value
    f2 = facts(X.safe_boot(decision="home_hold", reset="sw"), SAFE_ENDED)
    assert f2.sm_boots[0]["decision"] == "home_hold"
    assert v(B.verdicts(f2, expect="home_hold"), "safe-mode decision").level == "OK"
    d = v(B.verdicts(f2), "safe-mode decision")
    assert d.level == "WARN" and "home screen" in d.meaning


def test_home_hold_window_over():
    f = facts(X.normal_boot() + X.home_hold_lines(fired=False))
    h = v(B.verdicts(f), "home hold")
    assert h.level == "OK" and h.value.startswith("window over, no hold (1 presses")
    assert v(B.verdicts(f, expect="home_hold"), "home hold").level == "WARN"
