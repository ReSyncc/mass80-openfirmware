"""m80fw log lines for the tests, rendered from the firmware's own formats (tools/hw/hw_fwlog.py, which
tests/tools_hw/test_fwlog.py checks against the C sources): a change in the firmware's wording changes these lines, and
the parsers and the guide's stubs see what the keyboard would print. 0.1.1 by default; fw="0.1.0" gives the first
flash's forms (no touch timing, no USB line). 0.1.1's forms that 0.2.0 no longer prints come from hw_fwlog.LEGACY_011
(what the unit on 0.1.1 printed); fw020.py renders 0.2.0's."""
import hw_fwlog as L

R = L.F


def esp(level, ms, tag, msg):
    return "%s (%d) %s: %s" % (level, ms, tag, msg)


def touch_suffix(ready=302, finger=None, ident="55/10/79"):
    r = L.F("touch_ms").render(ready) if ready is not None else L.T("ready_none")
    f = L.F("touch_ms").render(finger) if finger is not None else "-"
    i = L.F("touch_id").render(*(int(x, 16) for x in ident.split("/"))) if ident else ""
    return L.LEGACY_011["touch_suffix"].render(r, f, i)


def touch_ms_for(touch, ready=302, finger=None):
    """The check's time as sm_finger_held() measures it (reset 10 ms + ...)."""
    rst = L.const("SM_TOUCH_RESET_MS")
    if touch == "no_finger":
        return rst + ready + L.const("SM_TOUCH_WINDOW_MS")
    if touch == "not_ready":
        return rst + L.const("SM_TOUCH_READY_MAX_MS") + L.const("SM_TOUCH_WINDOW_MS")
    if touch == "held":
        return rst + finger + L.const("SM_TOUCH_HOLD_MS")
    if touch == "no_controller":
        return 104
    return 0


def boot_line(reset="poweron", record="new", failed=0, decision="none", touch="no_finger", touch_ms=None, ready=302,
              finger=None, ident="55/10/79", pogo=0xDF, panel_ms=41, fw="0.1.1", bypassed=False):
    if touch_ms is None:
        touch_ms = touch_ms_for(touch, ready if ready is not None else 0, finger) if fw != "0.1.0" else 20
    if fw == "0.1.0" or touch in ("not_checked", "no_controller"):
        suffix = ""
    else:
        suffix = touch_suffix(ready, finger, ident if ready is not None else None)
    return R("boot").render(reset, record, failed, L.T("checks_skipped") if bypassed else "", decision, pogo, panel_ms,
                            touch, touch_ms, suffix)


def usb_line(found="power_on", gap=None, layer_b=False, fdl=False, usb_ctrl=0, conf0=0x4200, otg="off", dctl=0,
             otg_conf=0):
    if found == "power_on":
        action = L.T("usb_untouched")
    elif gap is None:
        action = L.T("usb_released")
    else:
        action = L.F("usb_attached").render(gap)
    if found != "power_on":
        usb_ctrl, otg = 3, "on"
    return L.LEGACY_011["usb"].render(found, usb_ctrl, conf0, otg, dctl, otg_conf, action,
                                      L.T("usb_layer_b") if layer_b else "",
                                      L.T("usb_fdl_cleared") if fdl else "")


def usb_text(kind="back", host=True, gap_s="1.0"):
    h = L.T("host_yes") if host else L.T("host_no")
    a, b = gap_s.split(".")
    return {"back": lambda: R("usb_line_back").render(int(a), int(b), h),
            "full": lambda: R("usb_line_full").render(h),
            "plain": lambda: R("usb_line_plain").render(h),
            "button": lambda: L.LEGACY_011["usb_line_button"].render(int(a), int(b), h)}[kind]()


def panel_line(seen="-", armed="no", when="at start-up", late="- (not sampled)", early="0xDF"):
    return R("panel").render(when, early, late, seen, armed)


def normal_boot(reset="poweron", build="0123456789abcdef-hw", version="0.1.1", usb=None, seen="-", armed="no",
                home=True, **boot_kw):
    """A normal start's console lines (0.1.1: the USB line after the panel line), as esp_log prints them."""
    fw = boot_kw.get("fw", version)
    boot_kw.setdefault("fw", fw)
    t = 1300 if fw != "0.1.0" else 1012
    out = ["I (912) app_init: Application information:",
           "I (915) app_init: Project name:     m80fw",
           "I (919) app_init: App version:      %s" % version,
           "I (928) app_init: ELF file SHA256:  %s..." % build[:9],
           esp("I", t, "safemode", boot_line(reset=reset, **boot_kw)),
           esp("I", t + 1, "safemode", panel_line(seen, armed))]
    if fw != "0.1.0":
        out.append(esp("I", t + 1, "safemode", usb if usb is not None else usb_line()))
    out += [esp("I", t + 2, "m80fw", R("version").render(version, build)),
            "I (%d) st7701_mipi: LCD ID: 00 00 00" % (t + 300),
            esp("I", t + 450, "board.lcd", R("display_up").render(480, 480, 46))]
    if home:
        out += [esp("I", t + 700, "ui", R("screen").render("home")), esp("I", t + 700, "ui", R("ui_ready").render(2))]
    out += [esp("I", t + 1100, "m80fw", R("pogo").render(0xDF, L.T("pogo_present"))),
            esp("I", t + 1500, "board.usb", L.T("usb_switch"))]
    return "\n".join(out) + "\n"


def safe_boot(decision="requested", why=None, flash=False, reset="sw", usb=None, usb_texts=None, host_ms=180,
              touch="not_checked", screen=True, no_touch=False, **boot_kw):
    """Safe mode's console lines (0.1.1): the decision, the USB line, SAFE MODE (...), the USB line on the screen, the
    host's reset, the screen. A requested safe mode skips the touch check."""
    why = why or {"requested": L.T("why_requested"), "finger_held": L.T("why_finger")}.get(decision, decision)
    if usb is None:
        usb = usb_line("released", 1003) if reset == "sw" else usb_line()
    if usb_texts is None:
        kind = "back" if reset == "sw" else "plain"
        usb_texts = [usb_text(kind, host=False), usb_text(kind, host=True)] if kind == "back" else [usb_text(kind)]
    if decision == "requested":                        # no trigger is evaluated: no panel sample, no touch check
        boot_kw.setdefault("pogo", 0)
        boot_kw.setdefault("panel_ms", 0)
    early = "- (not sampled)" if decision == "requested" else "0xDF"
    out = [esp("I", 1012, "safemode", boot_line(reset=reset, record="kept", decision=decision, touch=touch, **boot_kw)),
           esp("I", 1013, "safemode", panel_line("0xDF", "yes", early=early)),
           esp("I", 1013, "safemode", usb),
           esp("W", 1014, "safemode", R("safe").render(why, L.T("safe_flash_suffix") if flash else "")),
           esp("I", 1014, "safemode", R("safe_usb").render(usb_texts[0]))]
    if host_ms is not None:
        out.append(esp("I", 1200, "safemode", R("usb_host").render(host_ms)))
    for t in usb_texts[1:]:
        out.append(esp("I", 1200, "safemode", R("safe_usb").render(t)))
    if screen:
        out.append(esp("I", 1400, "safemode", R("screen_up").render(L.T("screen_flash") if flash else L.T("screen_safe"),
                                                                    L.T("no_touch") if no_touch else "")))
    return "\n".join(out) + "\n"


def flash_button_lines(host_ms=150):
    return "\n".join([esp("W", 9000, "safemode", L.LEGACY_011["flash_button"].render(L.const("SM_USB_GAP_MS"))),
                      esp("I", 9001, "safemode", L.T("flash_screen_up")),
                      esp("W", 10001, "safemode", L.LEGACY_011_TEXTS["flash_attached"][0]),
                      esp("I", 10150, "safemode", R("usb_host").render(host_ms))]) + "\n"


def escalation_lines():
    return esp("W", 4100, "safemode", R("usb_escalate").render(L.const("SM_USB_HOST_WAIT_MS"))) + "\n"


def link_msgs(build, version="0.1.1", reset="poweron", usb=None, confirm=True, **boot_kw):
    """What `m80ctl watch --log` carries for a 0.1.1 start: [(tag, msg)]."""
    boot_kw.setdefault("fw", version)
    msgs = [("safemode", boot_line(reset=reset, **boot_kw)), ("safemode", panel_line()),
            ("safemode", usb if usb is not None else usb_line()),
            ("m80fw", R("version").render(version, build)),
            ("m80fw", R("pogo").render(0xDF, L.T("pogo_present"))),
            ("board.usb", L.T("usb_switch")),
            ("svc.control", "HELLO from m80d 0.1.0 (proto 1, max_frame 4096, name studio)")]
    if confirm:
        msgs += [("safemode", R("confirmed").render(30)), ("safemode", R("armed").render(0xDF, "-")),
                 ("safemode", panel_line("0xDF", "yes", "at confirmation", "0xDF"))]
    return msgs


def dbg011(ready=302, finger=None, ident=(0x55, 0x10, 0x79), found="power_on", acted=False, gap=0, host=None,
           layer="-", **kw):
    """The 0.1.1 keys of GET dbg.safemode (added to test_firstboot.dbg()'s 0.1.0 ones)."""
    d = {"touch_ready_ms": ready, "touch_finger_ms": finger, "touch_window_ms": L.const("SM_TOUCH_WINDOW_MS"),
         "touch_id": list(ident) if ident else None, "reset_raw": 1, "escalated": layer == "b",
         "force_download_cleared": False,
         "usb": {"found": found, "usb_ctrl": 0, "usj_conf0": 0x4200, "otg_clock": False, "otg_dctl": 0, "otg_conf": 0,
                 "acted": acted, "gap_ms": gap, "host_ms": host, "layer": layer}}
    d.update(kw)
    return d
