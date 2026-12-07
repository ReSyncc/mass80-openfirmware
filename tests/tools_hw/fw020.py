"""m80fw 0.2.0 console lines for the tests, rendered from the firmware's own formats (tools/hw/hw_fwlog.py, checked
against the C sources by test_fwlog.py): what 0.2.0's safe mode (hw-fix2's, never flashed as 0.1.2) adds to 0.1.1's
output -- the boot line's ", not reset", the touch trace, the USB notes on a line of their own, the explanation of a
start after layer (b), the reprint of safe mode's start-up lines after the host's reset, Flash mode that changes the
screen only, the home hold, the start-up screen's cut to Home. 0.1.1's forms: fw011.py."""
import fw011 as W
import hw_fwlog as L

R = L.F
esp = W.esp


def touch_suffix(ready=4, finger=None, ident="64/31/11", ctl_reset=False):
    r = R("touch_ms").render(ready) if ready is not None else L.T("ready_none")
    f = R("touch_ms").render(finger) if finger is not None else "-"
    i = R("touch_id").render(*(int(x, 16) for x in ident.split("/"))) if ident else ""
    return R("touch_suffix").render(r, f, i, "" if ctl_reset else L.T("touch_not_reset"))


def boot_line(reset="poweron", record="new", failed=0, decision="none", touch="no_finger", touch_ms=1004, pogo=0xDF,
              panel_ms=41, suffix=None, bypassed=False, **kw):
    if suffix is None:
        suffix = touch_suffix(**kw) if touch not in ("not_checked", "no_controller") else ""
    return R("boot").render(reset, record, failed, L.T("checks_skipped") if bypassed else "", decision, pogo, panel_ms,
                            touch, touch_ms, suffix)


def trace_line(entries=((0, 0x00, "643111"), (1180, 0x01, "643111")), reads=52, nacks=0, reset=False, more=False,
               so_far=False):
    parts = []
    for i, e in enumerate(entries):
        sep = ", " if i else ""
        parts.append(R("trace_nack").render(sep, e[0]) if e[1] is None else
                     R("trace_ack").render(sep, e[0], e[1], int(e[2][0:2], 16), int(e[2][2:4], 16),
                                           int(e[2][4:6], 16)))
    kind = L.T("trace_more") if more else L.T("trace_reset") if reset else L.T("trace_not_reset")
    return R("touch_trace").render(kind, "".join(parts), "; " if entries else "", reads, nacks,
                                   L.T("trace_so_far") if so_far else "")


def usb_line(found="power_on", gap=None, notes=""):
    action = (L.T("usb_untouched") if found == "power_on" else L.T("usb_released") if gap is None else
              R("usb_attached").render(gap))
    ctrl, otg = (0, "off") if found == "power_on" else (3, "on")
    return R("usb").render(found, ctrl, 0x4200, otg, 0, 0, action) + notes


def normal_boot(version="0.2.0", build="0123456789abcdef-hw", reset="poweron", cut=2352, **kw):
    """A normal start's console lines: after a power-on the controller is not reset (option A), otherwise it is."""
    kw.setdefault("ctl_reset", reset != "poweron")
    out = ["I (912) app_init: Project name:     m80fw", "I (919) app_init: App version:      %s" % version,
           esp("I", 1004, "safemode", boot_line(reset=reset, **kw)),
           esp("I", 1004, "safemode", trace_line(reset=reset != "poweron")),
           esp("I", 1005, "safemode", W.panel_line()),
           esp("I", 1005, "safemode", usb_line()),
           esp("I", 1006, "m80fw", R("version").render(version, build)),
           esp("I", 1986, "ui", R("screen").render("home")),
           esp("I", 1986, "ui", R("ui_ready").render(3)),
           esp("I", 1990, "m80fw", R("pogo").render(0xDF, L.T("pogo_present")))]
    if cut is not None:
        out.append(esp("I", cut, "boot", R("boot_cut").render(cut, 501, 340)))
    return "\n".join(out) + "\n"


def safe_boot(decision="requested", why=None, flash=False, reset="sw", host_ms=180, reprint=True, layer_b=False,
              **kw):
    """Safe mode after a software restart (0.2.0): the start-up lines while the console is off the bus, the host's
    reset, then the same lines again 1 s later (REPRINT_AFTER_HOST_MS) -- the console sees them that time."""
    why = why or {"requested": L.T("why_requested"), "home_hold": L.T("why_home")}.get(decision, decision)
    kw.setdefault("touch", "not_checked")
    kw.setdefault("touch_ms", 0)
    notes = L.T("usb_layer_b") if layer_b else ""
    start = [esp("I", 1012, "safemode", boot_line(reset=reset, record="kept", decision=decision, pogo=0, panel_ms=0,
                                                    **kw)),
             esp("I", 1013, "safemode", W.panel_line("0xDF", "yes", early="- (not sampled)")),
             esp("I", 1013, "safemode", usb_line("link_port", 1003, notes))]
    if layer_b:
        start.append(esp("I", 1013, "safemode", R("usb_after_b").render(L.const("SM_USB_HOST_WAIT_MS"))))
    safe = esp("W", 1014, "safemode", R("safe").render(why, L.T("safe_flash_suffix") if flash else ""))
    out = start + [safe, esp("I", 1014, "safemode", R("safe_usb").render(W.usb_text("back", host=False)))]
    if host_ms is not None:
        out += [esp("I", 1200, "safemode", R("usb_host").render(host_ms)),
                esp("I", 1200, "safemode", R("safe_usb").render(W.usb_text("back", host=True)))]
        if reprint:
            out += [l.replace("I (1012)", "I (2200)").replace("I (1013)", "I (2200)") for l in start]
            out.append(safe.replace("W (1014)", "W (2200)"))
    out.append(esp("I", 1400, "safemode", R("screen_up").render(L.T("screen_flash") if flash else L.T("screen_safe"),
                                                                "")))
    return "\n".join(out) + "\n"


def flash_button_line(host=True):
    return esp("W", 9000, "safemode", R("flash_button").render(L.T("flash_host_yes") if host else
                                                               L.T("flash_host_no"))) + "\n" + \
        esp("I", 9001, "safemode", L.T("flash_screen_up")) + "\n"


def home_hold_lines(fired=True, held=3010, down=1200, moved=2, presses=1, longest=900, last="released",
                    lift_first=False):
    out = [esp("I", 2366, "safemode", R("home_armed").render(10, 3000, 8, L.T("home_lift_first") if lift_first else ""))]
    if fired:
        out += [esp("W", 2366 + down + held, "safemode", R("home_fired").render(held, down, moved)),
                esp("W", 2366 + down + held, "safemode", R("restart").render(L.T("restart_home_hold")))]
    else:
        out.append(esp("I", 12366, "safemode", R("home_over").render(presses, longest, last)))
    return "\n".join(out) + "\n"
