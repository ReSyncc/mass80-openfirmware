"""The firmware's own words that the hardware tools read: its log line formats, the texts on its safe-mode and
flash-mode screens, the ids it reports, the dbg.safemode keys and the timing constants of the safe-mode contract --
in one table, each entry with the C file under firmware/ (or ref/components/) that prints it.

Why one table: bootlog.sh, firstboot-check.sh and the guide judge what m80fw prints. If the firmware changes a
sentence, a parser that matched the old one silently reports "not seen". Here each format is the C format string itself
(the adjacent literal pieces concatenated, PRIu32 / PRId32 / PRIX32 written as the conversion they expand to), the
parsers' regular expressions are built from it, and tests/tools_hw/test_fwlog.py checks every entry against the C
source -- so a change in the firmware's wording fails a test here instead of turning a verdict into "??". The tests'
stub tools render their log lines from the same table (Fmt.render).

The few formats of m80fw 0.1.0 that 0.1.1 no longer prints are kept (LEGACY_010) so that logs of the first flash
still parse; the tests check those against the lines the unit really printed (~/m80-first/boot1.log, copied into the
test) and that the current sources no longer contain them. 0.2.0 carries hw-fix2's safe mode (the line of 0.1.2, never
flashed on its own): the formats 0.1.1 printed and 0.2.0 no longer does are kept the same way (LEGACY_011), checked
against the unit's own 0.1.1 lines (tests/tools_hw/unit_20261114.py); 0.2.0 adds the touch trace, ", not reset", the
home hold (trigger 5), "USB at start-up, also:", the layer (b) explanation and the USB line's off time cut past four
characters. 0.3.0 (polish-fw, the design hand-off of 2026-11-15) writes an off time of 100 s or more as ">99" instead
of that cut, and has no "Asked for flash mode" copy (that start always shows the flash-mode screen): the two 0.2.0
forms are kept the same way again (LEGACY_020), so a log of a keyboard on 0.2.0 (the released image) still reads.

Pure data and string functions; nothing here reads a device, a port or a file.
"""
import re

# firmware/CMakeLists.txt  set(PROJECT_VER "...")  -- the version these tables describe (tests check it)
PROJECT_VER = "0.4.0"
CMAKELISTS = "CMakeLists.txt"

_CONV = re.compile(r"%(?P<flags>[-0 #+]*)(?P<width>\d*)(?:\.(?P<prec>\d+))?(?P<len>hh|h|ll|l|z)?(?P<conv>[sduxXc%])")
_DEFAULT = {"s": r".*?", "d": r"-?\d+", "u": r"\d+", "x": r"[0-9a-f]+", "X": r"[0-9A-F]+", "c": r"."}


def conversions(fmt):
    """The printf conversions of `fmt` in order (without '%%')."""
    return [m.group("conv") for m in _CONV.finditer(fmt) if m.group("conv") != "%"]


def compile_fmt(fmt, groups=None, anchored=True):
    """A regular expression for the text `fmt` prints: the literal parts escaped, each conversion a capturing group --
    groups[i] if given (and not None), else a default for its type. anchored: the whole message must match."""
    out, pos, i = [], 0, 0
    for m in _CONV.finditer(fmt):
        out.append(re.escape(fmt[pos:m.start()]))
        pos = m.end()
        if m.group("conv") == "%":
            out.append("%")
            continue
        g = groups[i] if groups is not None and i < len(groups) and groups[i] is not None else _DEFAULT[m.group("conv")]
        out.append("(%s)" % g)
        i += 1
    out.append(re.escape(fmt[pos:]))
    body = "".join(out)
    return re.compile("^%s$" % body if anchored else body)


def alt(*texts):
    """A regex alternative of fixed texts (for a %s that prints one of them)."""
    return "|".join(re.escape(t) for t in texts)


class Fmt:
    """One log line format: key, the C file that prints it (relative to firmware/), the format, the regex groups."""

    def __init__(self, key, src, fmt, groups=None, tag=None, anchored=True):
        self.key, self.src, self.fmt, self.groups, self.tag = key, src, fmt, groups, tag
        self.rx = compile_fmt(fmt, groups, anchored)

    def match(self, msg):
        return self.rx.search(msg.rstrip()) if msg is not None else None

    def render(self, *args):
        return self.fmt % args

    def __repr__(self):
        return "Fmt(%r, %r)" % (self.key, self.fmt)


SM = "components/safemode/"

# ---- fixed texts: key -> (text, source) -------------------------------------------------------------------------------
TEXTS = {
    # boot line pieces (safemode_esp.c)
    "checks_skipped": (", checks skipped (start normally)", SM + "safemode_esp.c"),
    "ready_none": ("none", SM + "safemode_esp.c"),
    "at_start_up": ("at start-up", SM + "safemode_esp.c"),
    "at_confirmation": ("at confirmation", SM + "safemode_esp.c"),
    "usb_untouched": ("untouched", SM + "safemode_esp.c"),
    "usb_released": ("released", SM + "safemode_esp.c"),
    "usb_layer_b": ("; after a full reset (layer b)", SM + "safemode_esp.c"),
    "usb_fdl_cleared": ("; stale force-download flag cleared", SM + "safemode_esp.c"),
    "touch_not_reset": (", not reset", SM + "safemode_esp.c"),          # 0.2.0: the power-on check without a reset
    "touch_not_reset_nc": ("; touch not reset", SM + "safemode_esp.c"),  # ... and no controller answered
    "trace_reset": ("ms after reset", SM + "safemode_esp.c"),
    "trace_not_reset": ("ms, not reset", SM + "safemode_esp.c"),
    "trace_more": ("more", SM + "safemode_esp.c"),
    "trace_so_far": (" (so far)", SM + "safemode_esp.c"),
    "restart_safe": ("into safe mode", SM + "safemode_esp.c"),
    "restart_flash": ("into flash mode: safe mode, USB console for the flashing tool", SM + "safemode_esp.c"),
    "restart_home_hold": ("into safe mode: home hold", SM + "safemode_esp.c"),
    "restart_normal": ("normal", SM + "safemode_esp.c"),
    # the connector's state at start-up (safemode_usb.c sm_usb_found_id)
    "found_power_on": ("power_on", SM + "safemode_usb.c"),
    "found_link_port": ("link_port", SM + "safemode_usb.c"),
    "found_handed_back": ("handed_back", SM + "safemode_usb.c"),
    "found_released": ("released", SM + "safemode_usb.c"),
    "found_usj_off": ("usj_off", SM + "safemode_usb.c"),
    # safe-mode loop and screens (safemode_ui.c)
    "safe_flash_suffix": (", flash mode", SM + "safemode_ui.c"),
    "screen_safe": ("safe mode", SM + "safemode_ui.c"),
    "screen_flash": ("flash mode", SM + "safemode_ui.c"),
    "no_touch": (" (no touch)", SM + "safemode_ui.c"),
    "flash_screen_up": ("flash mode screen up", SM + "safemode_ui.c"),
    "flash_host_yes": ("a host has it", SM + "safemode_ui.c"),          # 0.2.0: Flash mode changes the screen only
    "flash_host_no": ("no host yet", SM + "safemode_ui.c"),
    "leave_flash": ("leave flash mode: restarting normally", SM + "safemode_ui.c"),
    "hdr_safe": ("SAFE MODE", SM + "safemode_ui.c"),
    "hdr_flash": ("FLASH MODE", SM + "safemode_ui.c"),
    "btn_start": ("Start normally", SM + "safemode_ui.c"),
    "btn_flash": ("Flash mode", SM + "safemode_ui.c"),
    "btn_leave": ("Leave flash mode", SM + "safemode_ui.c"),
    # the screens' words (safemode_copy.c)
    "host_yes": ("host connected", SM + "safemode_copy.c"),
    "host_no": ("no host yet", SM + "safemode_copy.c"),
    "title_finger": ("A finger was on the screen at start-up", SM + "safemode_copy.c"),
    "title_home": ("A finger was held on the home screen", SM + "safemode_copy.c"),
    "home_start_line": ("Start normally restarts; a finger left on the screen is ignored.", SM + "safemode_copy.c"),
    "title_requested": ("Asked to start in safe mode", SM + "safemode_copy.c"),
    "title_panel": ("M-Panel removed", SM + "safemode_copy.c"),
    "title_one_failed": ("The last start did not finish", SM + "safemode_copy.c"),
    "title_plain": ("Started in safe mode", SM + "safemode_copy.c"),
    "flash_title": ("Ready to install firmware", SM + "safemode_copy.c"),
    "flash_usb": ("USB is in flashing mode: the flashing tool can connect.", SM + "safemode_copy.c"),
    "flash_leave_line": ("Leave flash mode restarts the keyboard normally.", SM + "safemode_copy.c"),
    "flash_stays_line": ("The screen stays like this until the keyboard restarts.", SM + "safemode_copy.c"),
    # sm_reason_text (safemode_core.c): the words in "SAFE MODE (...)"
    "why_requested": ("requested", SM + "safemode_core.c"),
    "why_finger": ("finger held", SM + "safemode_core.c"),
    "why_panel": ("M-Panel removed", SM + "safemode_core.c"),
    "why_home": ("held on Home", SM + "safemode_core.c"),
    # trigger 5, the home hold (safemode_home.c)
    "home_lift_first": ("; after Start normally out of a home hold: a finger must be lifted first",
                        SM + "safemode_home.c"),
    "home_no_touch": ("home hold: no touch input", SM + "safemode_home.c"),
    # main.c
    "pogo_present": ("M-Panel present", "main/main.c"),
    "pogo_none": ("M-Panel not detected", "main/main.c"),
    "usb_switch": ("USB_OTG11 -> FSLS PHY 0 (GPIO24/25), USB-Serial-JTAG pads off", "components/board/board_usb.c"),
}

# ids the firmware reports (sm_reason_id, sm_touch_id, reset_text): hw_report uses these spellings
REASON_IDS = ("none", "boot_loop", "requested", "panel_removed", "finger_held", "home_hold")
TOUCH_IDS = ("not_checked", "no_controller", "no_finger", "released", "lost", "timeout", "held", "not_ready")
USB_FOUND_IDS = ("power_on", "link_port", "handed_back", "released", "usj_off")
HOME_STATE_IDS = ("waiting", "armed", "holding", "fired", "over")                        # 0.2.0, sm_home_state_id
HOME_END_IDS = ("none", "released", "moved", "left_home", "not_lifted", "late")          # sm_home_end_id
ID_SOURCES = {"reason": SM + "safemode_core.c", "touch": SM + "safemode_core.c", "usb_found": SM + "safemode_usb.c",
              "home_state": SM + "safemode_core.c", "home_end": SM + "safemode_core.c"}

# GET dbg.safemode keys (safemode_esp.c get_dbg) and those inside its "usb" map
DBG_KEYS = ("reason", "failed_starts", "boot_count", "confirmed", "record_valid", "bypassed", "reset_reason", "pogo",
            "touch", "panel_ms", "touch_ms", "touch_ready_ms", "touch_finger_ms", "touch_window_ms", "touch_id",
            "touch_reset", "touch_reads", "touch_nacks", "touch_trace", "safe_entries", "reset_raw", "escalated",
            "lift_first", "force_download_cleared", "usb")
# 0.2.0: the "home_hold" map (safemode_home.c safemode_home_dbg, put into the same reply)
DBG_HOME_KEYS = ("home_hold", "hooked", "state", "lift_first", "lifted", "home_ms", "presses", "longest_ms",
                 "moved_px", "last", "cue", "hold_ms", "window_ms")   # "cue": the hold cue (0.3.0)
DBG_HOME_SRC = SM + "safemode_home.c"
DBG_USB_KEYS = ("found", "usb_ctrl", "usj_conf0", "otg_clock", "otg_dctl", "otg_conf", "acted", "gap_ms", "host_ms",
                "layer")
DBG_SRC = SM + "safemode_esp.c"

# ---- the safe-mode contract's timing: name -> (value in ms, header) ---------------------------------------------------
CONSTANTS = {
    "SM_TOUCH_RESET_MS": (10, SM + "include/safemode_core.h"),
    "SM_TOUCH_ABSENT_MS": (100, SM + "include/safemode_core.h"),
    "SM_TOUCH_READY_MAX_MS": (600, SM + "include/safemode_core.h"),
    "SM_TOUCH_WINDOW_MS": (1000, SM + "include/safemode_core.h"),
    "SM_TOUCH_HOLD_MS": (1500, SM + "include/safemode_core.h"),
    "SM_TOUCH_POLL_MS": (20, SM + "include/safemode_core.h"),
    "SM_USB_HOST_WAIT_MS": (3000, SM + "include/safemode_core.h"),
    "SM_CONFIRM_MS": (30000, SM + "include/safemode_core.h"),
    "SM_USB_GAP_MS": (1000, SM + "safemode_internal.h"),
    "SM_HOME_HOLD_MS": (3000, SM + "include/safemode_core.h"),
    "SM_HOME_WINDOW_MS": (10000, SM + "include/safemode_core.h"),
    "SM_HOME_HOLD_SLOP_PX": (8, SM + "include/safemode_core.h"),
    "REPRINT_AFTER_HOST_MS": (1000, SM + "safemode_ui.c"),
    "USB_LINE_MAX": (180, SM + "safemode_esp.c"),
}


def const(name):
    return CONSTANTS[name][0]


# SM_TOUCH_NO_FINGER_MAX_MS = RESET + READY_MAX + WINDOW + 2 * POLL (safemode_core.h): the check without a finger
TOUCH_NO_FINGER_MAX_MS = (const("SM_TOUCH_RESET_MS") + const("SM_TOUCH_READY_MAX_MS") + const("SM_TOUCH_WINDOW_MS")
                          + 2 * const("SM_TOUCH_POLL_MS"))
TOUCH_NO_FINGER_MAX_EXPR = ("(SM_TOUCH_RESET_MS + SM_TOUCH_READY_MAX_MS + SM_TOUCH_WINDOW_MS + 2u * "
                            "SM_TOUCH_POLL_MS)")


def T(key):
    return TEXTS[key][0]


_HOSTS = alt(T("host_yes"), T("host_no"))
_SAMPLE = r"0x[0-9A-Fa-f]{2}|- \([^)]*\)|-"

# ---- log line formats ---------------------------------------------------------------------------------------------------
_F = [
    # the safe-mode decision, first thing in every boot; 0.1.1 adds the touch timing after the parenthesis
    Fmt("boot", SM + "safemode_esp.c",
        "boot: reset %s, record %s, failed starts %u%s -> %s (M-Panel 0x%02X, %u ms; touch %s, %u ms)%s",
        [r"\S+", r"\S+", None, "|" + re.escape(T("checks_skipped")), r"\S+", r"[0-9A-Fa-f]{2}", None, r"\S+", None,
         r"|;.*"], tag="safemode"),
    Fmt("touch_suffix", SM + "safemode_esp.c", "; touch first report %s, finger %s%s%s",
        [r"none|-?\d+ ms", r"-|-?\d+ ms", r"|, id [0-9A-F]{2}/[0-9A-F]{2}/[0-9A-F]{2}",
         "|" + re.escape(T("touch_not_reset"))]),
    # 0.2.0: the finger check's raw reads, every change of outcome (ms after the reset or after the check began)
    Fmt("touch_trace", SM + "safemode_esp.c", "touch trace, %s: %s%s%u reads, %u no answer%s",
        [alt(T("trace_more"), T("trace_reset"), T("trace_not_reset")), r".*?", r"|; ", None, None,
         "|" + re.escape(T("trace_so_far"))], tag="safemode"),
    Fmt("trace_ack", SM + "safemode_esp.c", "%s%u %02X %02X%02X%02X", [r"|, ", None, r"[0-9A-F]{2}",
                                                                          r"[0-9A-F]{2}", r"[0-9A-F]{2}", r"[0-9A-F]{2}"]),
    Fmt("trace_nack", SM + "safemode_esp.c", "%s%u nack", [r"|, ", None]),
    Fmt("touch_ms", SM + "safemode_esp.c", "%d ms"),
    Fmt("touch_id", SM + "safemode_esp.c", ", id %02X/%02X/%02X", [r"[0-9A-F]{2}"] * 3),
    Fmt("panel", SM + "safemode_esp.c", "M-Panel %s: early %s, late %s, seen %s, armed %s",
        [alt(T("at_start_up"), T("at_confirmation")), _SAMPLE, _SAMPLE, r"0x[0-9A-Fa-f]{2}|-", "yes|no"],
        tag="safemode"),
    # 0.1.1: what the USB connector looked like at start-up and what this boot did about it
    # (0.2.0: the notes after the action, "; after a full reset (layer b)" / "; stale force-download flag cleared",
    # are on the same line when it fits the link's 180 bytes, else on "USB at start-up, also: ..."; the action group
    # carries them -- usb_action_notes() splits them off. It reads 0.1.1's one line as well.)
    Fmt("usb", SM + "safemode_esp.c",
        "USB at start-up: %s (USB_CTRL %u, USJ CONF0 0x%04X, OTG11 %s, DCTL 0x%08X, OTG_CONF 0x%05X) -> %s",
        [r"\w+", None, None, "on|off", None, None, r".*?"], tag="safemode"),
    Fmt("usb_also", SM + "safemode_esp.c", "USB at start-up, also: %s", [r".*"], tag="safemode"),
    Fmt("usb_after_b", SM + "safemode_esp.c", "USB: this start follows layer (b): the previous boot attached the "
        "console again, no host reset it within %u ms, so it restarted through the RTC watchdog", tag="safemode"),
    Fmt("usb_attached", SM + "safemode_esp.c", "released, USB-Serial-JTAG attached %u ms later"),
    Fmt("usb_host", SM + "safemode_usb.c",
        "USB: a host reset the console %d ms after it was attached (enumerating 303a:1001)", tag="safemode"),
    Fmt("usb_escalate", SM + "safemode_esp.c", "USB: no host reset the console within %u ms: one full reset (RTC "
        "watchdog) to put the USB back as at power-on", tag="safemode"),
    Fmt("record_lost", SM + "safemode_esp.c", "an RTC-watchdog reset and no boot record: safe mode, in case it was the "
        "safe-mode USB reset", tag="safemode"),
    Fmt("restart", SM + "safemode_esp.c", "restart (%s)",
        [alt(T("restart_home_hold"), T("restart_safe"), T("restart_flash"), T("restart_normal"),
             "into ROM download mode")],                                                     # (0.1.0: ROM)
        tag="safemode"),
    Fmt("start_normally", SM + "safemode_esp.c", "start normally: restarting without the safe-mode checks for one boot",
        tag="safemode"),
    Fmt("confirmed", SM + "safemode_esp.c", "boot confirmed (%u s healthy: UI and link tasks alive)", tag="safemode"),
    Fmt("armed", SM + "safemode_esp.c", "M-Panel trigger armed: panel_seen 0x%02X (was %s)",
        [r"[0-9A-Fa-f]{2}", None], tag="safemode"),
    # safe mode and flash mode (safemode_ui.c)
    Fmt("safe", SM + "safemode_ui.c", "SAFE MODE (%s%s): USB-Serial-JTAG on the connector, no SD / link / NVS. Flash "
        "with the flashing tool now, or use the screen: Start normally / Flash mode",
        [r"[^)]*?", "|" + re.escape(T("safe_flash_suffix"))], tag="safemode"),
    Fmt("safe_wait", SM + "safemode_ui.c", "safe mode (%s): waiting for the flashing tool or a button", [r"[^)]*"],
        tag="safemode"),
    Fmt("safe_usb", SM + "safemode_ui.c", "safe mode: %s", [r"USB console: .*"], tag="safemode"),
    Fmt("screen_up", SM + "safemode_ui.c", "%s screen up%s",
        [alt(T("screen_flash"), T("screen_safe")), "|" + re.escape(T("no_touch"))], tag="safemode"),
    Fmt("flash_button", SM + "safemode_ui.c", "Flash mode: the flash-mode screen; USB console unchanged (%s)",
        [alt(T("flash_host_yes"), T("flash_host_no"))], tag="safemode"),
    # trigger 5, the home hold (safemode_home.c)
    Fmt("home_armed", SM + "safemode_home.c", "home hold: armed for %u s on Home (hold %u ms, %d px)%s",
        [None, None, None, "|" + re.escape(T("home_lift_first"))], tag="safemode"),
    Fmt("home_over", SM + "safemode_home.c", "home hold: window over, no hold (%u presses, longest %u ms, last %s)",
        [None, None, r"\w+"], tag="safemode"),
    Fmt("home_fired", SM + "safemode_home.c", "home hold: a finger held %u ms on Home (down %u ms after Home "
        "appeared, moved %d px): restarting into safe mode", tag="safemode"),
    # the USB line on the safe-mode screen (safemode_copy.c sm_usb_line), as the screen and the log show it
    Fmt("usb_line_full", SM + "safemode_copy.c", "USB console: on the cable after a full reset, %s", [_HOSTS]),
    Fmt("usb_line_back", SM + "safemode_copy.c", "USB console: back on the cable after %u.%u s off, %s",
        [None, None, _HOSTS]),
    Fmt("usb_line_plain", SM + "safemode_copy.c", "USB console: on the cable, %s", [_HOSTS]),
    # 0.3.0: an off time that rounds to 100.0 s or more reads ">99" (safe-mode-screen.md "The USB line"; 0.2.0
    # cut it with "...": LEGACY_020)
    Fmt("usb_line_back_over", SM + "safemode_copy.c", "USB console: back on the cable after >99 s off, %s", [_HOSTS]),
    Fmt("title_failed", SM + "safemode_copy.c", "The last %u starts did not finish"),
    Fmt("why_failed", SM + "safemode_core.c", "%u failed starts"),
    # the rest of the start-up
    Fmt("version", "main/main.c", "version %s, build %s", [r"\S+", r"[0-9a-f]{16}-\w+"], tag="m80fw"),
    Fmt("pogo", "main/main.c", "pogo contacts: 0x%02X (%s)",
        [r"[0-9A-Fa-f]{2}", alt(T("pogo_present"), T("pogo_none"))], tag="m80fw"),
    Fmt("display_up", "components/board/board_display.c", "ST7701 %dx%d up (%u vendor init commands)",
        tag="board.lcd"),
    Fmt("screen", "components/ui/ui.c", "screen: %s", [r"\S+"], tag="ui"),
    # 0.2.0: the start-up screen's cut to Home (the home screen appears; "screen: home" is printed earlier, under it)
    Fmt("boot_cut", "components/boot/boot_screen.c", "cut to Home at %u ms (start-up screen lit for %u ms, %u ms after "
        "the last stage)", tag="boot"),
    Fmt("ui_ready", "components/ui/ui.c", "UI ready (%u screens)", tag="ui"),
    Fmt("reboot_requested", "components/services/svc_control.c", "reboot requested by host (mode %s)", [r"\w+"],
        tag="svc.control"),
    Fmt("dropped", "components/services/logfwd_core.c", "%lu log line%s dropped here", [None, "s?"], tag="logfwd"),
    Fmt("lcd_id", "../ref/components/espressif__esp_lcd_st7701/esp_lcd_st7701_mipi.c", "LCD ID: %02X %02X %02X",
        [r"[0-9A-Fa-f]{2}"] * 3, anchored=False),
]
FORMATS = {f.key: f for f in _F}

# m80fw 0.1.0 (the image of the first flash) printed these instead; kept so its logs still parse
LEGACY_010 = {
    "safe": Fmt("safe_010", SM + "safemode_ui.c", "SAFE MODE (%s): USB-Serial-JTAG stays on the connector, no SD / "
                "link / NVS. Flash with the flashing tool now, or use the screen: Start normally / Flash mode",
                [r"[^)]*"], tag="safemode"),
    "screen_up": Fmt("screen_up_010", SM + "safemode_ui.c", "safe mode screen up%s", ["|" + re.escape(T("no_touch"))],
                     tag="safemode"),
    "usj_restored": Fmt("usj_restored_010", SM + "safemode_esp.c",
                        "USB-Serial-JTAG was routed away by the previous boot: back on the connector", tag="safemode"),
}
LEGACY_010_TEXTS = {"restart_rom": ("into ROM download mode", SM + "safemode_esp.c")}   # 0.1.0's REBOOT "bootloader"

# m80fw 0.1.1 (on the unit since 2026-11-14) printed these; 0.2.0 does not. Kept so its logs still parse (the unit's own
# lines: tests/tools_hw/unit_20261114.py).
LEGACY_011 = {
    "touch_suffix": Fmt("touch_suffix_011", SM + "safemode_esp.c", "; touch first report %s, finger %s%s",
                        [r"none|-?\d+ ms", r"-|-?\d+ ms", r"|, id [0-9A-F]{2}/[0-9A-F]{2}/[0-9A-F]{2}"]),
    "usb": Fmt("usb_011", SM + "safemode_esp.c",
               "USB at start-up: %s (USB_CTRL %u, USJ CONF0 0x%04X, OTG11 %s, DCTL 0x%08X, OTG_CONF 0x%05X) -> %s%s%s",
               [r"\w+", None, None, "on|off", None, None, r".*?", "|" + re.escape(T("usb_layer_b")),
                "|" + re.escape(T("usb_fdl_cleared"))], tag="safemode"),
    "flash_button": Fmt("flash_button_011", SM + "safemode_ui.c", "Flash mode: USB console off the bus for %u ms, then "
                        "attached again (no restart)", tag="safemode"),
    "usb_line_button": Fmt("usb_line_button_011", SM + "safemode_copy.c", "USB console: reconnected after %u.%u s off, "
                           "%s", [None, None, _HOSTS]),
}
LEGACY_011_TEXTS = {"flash_attached": ("Flash mode: USB console attached again; run the flashing tool now",
                                       SM + "safemode_ui.c")}

# m80fw 0.2.0 printed these; 0.3.0 does not (the design hand-off of 2026-11-15, polish-fw). Kept so the
# logs and screens of a keyboard on 0.2.0 still read.
LEGACY_020 = {
    # an off time of 100 s or more, cut with "..." to four characters (now ">99": usb_line_back_over)
    "usb_line_back_cut": Fmt("usb_line_back_cut_020", SM + "safemode_copy.c",
                             "USB console: back on the cable after %c... s off, %s", [r"\d", _HOSTS]),
}
# the title sm_screen_copy() gave "requested" with the flash flag -- never drawn (that start shows the flash-mode screen)
LEGACY_020_TEXTS = {"title_flash_fallback": ("Asked for flash mode", SM + "safemode_copy.c")}


def F(key):
    return FORMATS[key]


# ---- helpers the parsers share ------------------------------------------------------------------------------------------

def parse_touch_suffix(s):
    """The boot line's tail '; touch first report 302 ms, finger -, id 55/10/79[, not reset]' -> dict(ready, finger,
    id, reset): ready / finger in ms (None = 'none' / '-'), id 'cc/ff/vv' or None, reset False when the controller was
    not reset (0.2.0 after a power-on; ms then count from the check's start). 0.1.1's tail (no ", not reset": always
    reset) as well. None if `s` is not such a tail (0.1.0: '', no controller: '' or '; touch not reset')."""
    m = F("touch_suffix").match(s or "")
    reset = True
    if m:
        reset = not m.group(4)
    else:
        m = LEGACY_011["touch_suffix"].match(s or "")
    if not m:
        return None

    def ms(txt):
        mm = F("touch_ms").match(txt)
        return int(mm.group(1)) if mm else None
    idm = F("touch_id").match(m.group(3)) if m.group(3) else None
    return {"ready": ms(m.group(1)), "finger": ms(m.group(2)), "id": "/".join(idm.groups()) if idm else None,
            "reset": reset}


def parse_touch_trace(msg):
    """'touch trace, ms after reset: 10 nack, 1600 00 641179; 77 reads, 2 no answer' -> dict(kind: 'reset' / 'not_reset'
    / 'more', entries [(ms, None) for no answer, (ms, (TD_STATUS, 'chip/fw/vendor'))], reads, nacks, so_far) or None."""
    m = F("touch_trace").match(msg or "")
    if not m:
        return None
    kind = {T("trace_more"): "more", T("trace_reset"): "reset", T("trace_not_reset"): "not_reset"}[m.group(1)]
    entries = []
    rest = m.group(2)
    while rest:
        mn = re.match(r"(?:, )?(\d+) nack", rest)
        ma = re.match(r"(?:, )?(\d+) ([0-9A-F]{2}) ([0-9A-F]{2})([0-9A-F]{2})([0-9A-F]{2})", rest)
        if ma:
            entries.append((int(ma.group(1)), (int(ma.group(2), 16), "/".join(ma.group(i) for i in (3, 4, 5)))))
            rest = rest[ma.end():]
        elif mn:
            entries.append((int(mn.group(1)), None))
            rest = rest[mn.end():]
        else:
            break
    return {"kind": kind, "entries": entries, "reads": int(m.group(4)), "nacks": int(m.group(5)),
            "so_far": bool(m.group(6))}


def usb_action_notes(action):
    """The USB line's action with its notes ('released, ... attached 1000 ms later; after a full reset (layer b)') ->
    (action, layer_b, fdl_cleared)."""
    a = action or ""
    return a.split(";")[0], T("usb_layer_b").lstrip("; ") in a, T("usb_fdl_cleared").lstrip("; ") in a


def parse_usb_action(action):
    """'released, USB-Serial-JTAG attached 1000 ms later' -> ('attached', 1000); 'untouched' -> ('untouched', None);
    'released' -> ('released', None); anything else -> (text, None)."""
    m = F("usb_attached").match(action)
    if m:
        return "attached", int(m.group(1))
    if action in (T("usb_untouched"), T("usb_released")):
        return action, None
    return action, None


def usb_line_kind(text):
    """The safe-mode screen's USB line -> (kind, gap_s or None, host bool) or None. kind: 'button' (Flash mode
    re-attached it, 0.1.1), 'full' (after layer (b)'s full reset), 'back' (layer (a): taken back from the link port),
    'plain' (where power-on put it). gap_s is None where the line has no number: 100 s or more (">99 s off"; 0.2.0
    cut it to "1... s off")."""
    for kind, fmt in (("button", LEGACY_011["usb_line_button"]), ("full", F("usb_line_full")),
                      ("back", F("usb_line_back")), ("plain", F("usb_line_plain")), ("back", F("usb_line_back_over")),
                      ("back", LEGACY_020["usb_line_back_cut"])):
        m = fmt.match(text or "")
        if m:
            g = m.groups()
            gap = float("%s.%s" % (g[0], g[1])) if len(g) == 3 else None
            return kind, gap, g[-1] == T("host_yes")
    return None


def usb_line_choices():
    """The USB line as this firmware's safe-mode screen can show it, for a fixed-choice question: [(key, text)], the
    number of seconds written as 'N.N' where the firmware prints one. (0.1.1's "reconnected after" form, after its Flash
    mode button, is gone: 0.2.0's button changes the screen only. ">99 s off" is not offered: no real start takes 100 s.)
    """
    out = []
    for kind, key in (("back", "usb_line_back"), ("full", "usb_line_full"), ("plain", "usb_line_plain")):
        fmt = F(key).fmt
        for host_key in ("host_yes", "host_no"):
            text = fmt.replace("%u.%u", "N.N").replace("%s", T(host_key))
            out.append(("%s/%s" % (kind, "host" if host_key == "host_yes" else "nohost"), text))
    return out


def version_tuple(v):
    """'0.1.1' -> (0, 1, 1); None for anything else."""
    m = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)", (v or "").strip())
    return tuple(int(x) for x in m.groups()) if m else None
