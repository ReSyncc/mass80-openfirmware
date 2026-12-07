"""Verdicts for the first-flash tools (preflight, bootlog, firstboot-check): one line per fact, with what it means
and what to do next, in words a careful non-expert can act on without judgement (docs/FIRST-FLASH.md).

Pure functions only: nothing here reads a device, a port or a file.

The rules for the M-Panel, touch, reset reason and safe-mode reason come from docs/contracts/hw-align/README.md,
docs/contracts/safemode/README.md and firmware/components/safemode/ (safemode_core.c, safemode_esp.c): the value
spellings below are the firmware's own (sm_touch_id, sm_reason_id, reset_text).
"""
from dataclasses import dataclass, field

import hw_fwlog as L

OK, NOTE, WARN, STOP, UNKNOWN = "OK", "NOTE", "WARN", "STOP", "??"
_ORDER = {OK: 0, UNKNOWN: 1, NOTE: 2, WARN: 3, STOP: 4}
PANEL_NONE = 0xFF          # vendor 0.13.4 rule: every contact high = no M-Panel
PANEL_DARK = 0xDF          # the "dark" M-Panel id (re/FINDINGS.md 10.2 (a)); the owner's panel is expected to read it
FORGET_CMD = "tools/hw/ctl.sh set dbg.safemode_panel '{\"forget\": true}'"
RESTORE_REF = "docs/FIRST-FLASH.md section 7 (Getting back to stock)"
# With m80fw 0.1.1 and catch.sh proven on the unit (the guided update, 2026-11-14), a firmware problem is not a reason to
# go back to stock first: the keyboard can be reflashed through the ROM downloader whatever the firmware does.
REFLASH_REF = ("keep the keyboard plugged in and send this output. It can be reflashed whatever the firmware does: "
               "tools/hw/catch.sh reaches the ROM downloader at power-up (docs/FIRST-FLASH.md 7.1 f); back to stock "
               "stays possible (section 7)")


@dataclass
class Verdict:
    level: str                 # OK / NOTE / WARN / STOP / ??
    name: str                  # short label, e.g. "boot count"
    value: str = ""            # what was seen
    meaning: str = ""          # one or two short sentences
    action: str = ""           # what to do next ("" = nothing)
    lines: list = field(default_factory=list)   # extra evidence lines (log excerpts)


def worst(verdicts):
    return max((v.level for v in verdicts), key=lambda lv: _ORDER[lv], default=OK)


def render(title, verdicts, out=print):
    """Print a verdict table that stays readable on a narrow terminal. Returns the overall level."""
    out("")
    out("== %s ==" % title)
    for v in verdicts:
        out("%-4s  %s: %s" % (v.level, v.name, v.value or "-"))
        if v.meaning:
            out("      %s" % v.meaning)
        if v.action:
            out("      NEXT: %s" % v.action)
        for ln in v.lines[:12]:
            out("        | %s" % ln)
        if len(v.lines) > 12:
            out("        | ... %d more line(s) in the log" % (len(v.lines) - 12))
    lv = worst(verdicts)
    out("")
    if lv == STOP:
        out("RESULT: STOP. Do not go on with the checklist. Keep this output and send it.")
        out("        If the keyboard misbehaves: %s." % REFLASH_REF)
    elif lv == WARN:
        out("RESULT: SAFE TO CONTINUE, but send the WARN lines above.")
    else:
        out("RESULT: SAFE TO CONTINUE.")
    return lv


def hx(v):
    return "0x%02X" % v if isinstance(v, int) else "-"


# ---- reset reason ---------------------------------------------------------------------------------------------

def rom_reset_kind(name):
    """The ROM banner's reset name (e.g. POWERON, SW_SYS_RESET, USB_UART_CHIP_RESET) -> the firmware's spelling."""
    n = (name or "").upper()
    if "POWERON" in n:
        return "poweron"
    if "USB" in n:
        return "usb"
    if "BROWN" in n:
        return "brownout"
    if "WDT" in n:
        return "wdt"
    if "SW" in n:
        return "sw"
    return n.lower() or "unknown"


def reset_verdict(reason, source, layer_b=False):
    """layer_b: this start's USB line says it follows m80fw's full-reset fallback (`after a full reset (layer b)`):
    a `wdt` reset is then the firmware's own, on purpose."""
    r = (reason or "").strip()
    v = Verdict(OK, "reset reason", "%s (%s)" % (r or "-", source))
    if not r:
        v.level, v.meaning = UNKNOWN, "Not reported."
    elif r == "poweron":
        v.meaning = "Started from power-on (a replug). Expected."
    elif r == "sw":
        v.level = NOTE
        v.meaning = ("Restarted by the firmware itself (a reboot command or Start normally). "
                     "Expected right after such a step.")
    elif r == "usb":
        v.level = NOTE
        v.meaning = ("Reset through the USB console. Opening the console (bootlog, esptool) can do this on some "
                     "computers. Harmless.")
        v.action = "For a clean reading, unplug and replug with nothing attached to the console."
    elif r in ("panic", "task_wdt", "int_wdt", "cpu_lockup"):
        v.level = STOP
        v.meaning = "The previous run crashed or hung (%s). After 3 failed starts it enters safe mode." % r
        v.action = REFLASH_REF[0].upper() + REFLASH_REF[1:] + "."
    elif r == "wdt" and layer_b:
        v.level = NOTE
        v.meaning = ("Reset by m80fw's own RTC watchdog on purpose: the full-reset fallback (USB layer b), after the "
                     "re-attached console got no host reset within 3 s. Designed; the USB line below says so.")
        v.action = "Report it."
    elif r == "wdt":
        v.level = STOP
        v.meaning = ("Reset by the RTC watchdog, and not by m80fw's full-reset fallback: the 9 s bootloader watchdog "
                     "problem (FINDINGS 10.3 row 15) or m80fw's own 20 s backstop.")
        v.action = REFLASH_REF[0].upper() + REFLASH_REF[1:] + "."
    elif r in ("brownout", "pwr_glitch"):
        v.level = STOP
        v.meaning = "The supply voltage dipped."
        v.action = "Use a different USB port or cable (no hub), replug, run this step again. Send this output."
    else:
        v.level = WARN
        v.meaning = "Unexpected reset reason."
        v.action = "Send this output."
    return v


# ---- safe-mode decision ---------------------------------------------------------------------------------------

def decision_verdict(reason, source, expect=None):
    """reason: sm_reason_id() spelling. expect: the reason a deliberate test step should produce, if any."""
    v = Verdict(OK, "safe-mode decision", "%s (%s)" % (reason or "-", source))
    if not reason:
        v.level, v.meaning = UNKNOWN, "Not seen."
        if expect:
            v.meaning += " Trust the screen: it must show SAFE MODE for this test."
        return v
    if expect and reason == expect:
        v.meaning = "Entered safe mode as this test intends."
        return v
    if reason == "none":
        if expect:
            v.level = WARN
            v.meaning = "Normal start; this test expected safe mode (%s)." % expect
            v.action = "See the 'If not' line of this test in docs/FIRST-FLASH.md."
        else:
            v.meaning = "Normal start (no safe-mode trigger fired)."
    elif reason == "boot_loop":
        v.level = STOP
        v.meaning = "3 failed starts in a row: the firmware keeps crashing. Safe mode keeps the way back open."
        v.action = ("Keep it plugged in and send this output. Safe mode keeps the console for the flashing tool: a "
                    "good image can go on (tools/hw/update.sh or tools/hw/first-flash.sh --update); back to stock is "
                    "%s." % RESTORE_REF)
    elif reason in ("requested", "finger_held", "home_hold"):
        v.level = WARN
        v.meaning = "Safe mode because %s, which this step did not ask for." % (
            "a reboot command asked for it" if reason == "requested" else "a finger was on the screen at power-up"
            if reason == "finger_held" else "a finger was held still on the home screen for 3 s (m80fw 0.2.0)")
        v.action = "Tap Start normally. If it happens again without a reason, send this output."
    elif reason == "panel_removed":
        v.level = WARN
        v.meaning = ("The M-Panel trigger fired although the panel is fitted: the early contact read is unreliable.")
        v.action = "Tap Start normally, then run: %s. Send this output." % FORGET_CMD
    else:
        v.level = WARN
        v.meaning = "Unknown reason."
        v.action = "Send this output."
    return v


# ---- touch at start-up ----------------------------------------------------------------------------------------

def touch_verdict(touch, ms, source, timing=None):
    """touch: sm_touch_id() spelling; ms: the whole check. timing: m80fw 0.1.1's {"ready", "finger", "id"} (the boot
    line's '; touch first report ...' or dbg.safemode's touch_ready_ms / touch_finger_ms / touch_id); None for 0.1.0,
    which read the chip once about 20 ms after its reset."""
    t = (touch or "").strip()
    val = "%s, %s ms (%s)" % (t or "-", ms if ms is not None else "?", source)
    v = Verdict(OK, "touch at start-up", val)
    if timing is not None and t in ("no_finger", "held", "released", "not_ready"):
        return _touch_011(v, t, ms, timing)
    if not t:
        v.level, v.meaning = UNKNOWN, "Not seen."
    elif t == "no_finger":
        v.meaning = ("The touch chip answered after its reset; no finger. (m80fw 0.1.0: one read about 20 ms after "
                     "the reset, before the chip reports anything, so its finger hold never sees a finger.)")
        if isinstance(ms, int) and ms > 80:
            v.level, v.meaning = NOTE, "Answered, but slower than the expected ~20 ms. Report the time."
    elif t == "no_controller":
        v.level = WARN
        v.meaning = ("The touch chip did not answer within ~100 ms of its reset. Normal use is not affected, "
                     "but the finger-hold safe-mode entry will NOT work on this unit.")
        v.action = "Use 'tools/hw/ctl.sh reboot --mode safe' for safe mode instead. Report the time."
    elif t == "held":
        v.level, v.meaning = NOTE, "A finger was held at power-up: safe mode (test C)."
    elif t == "released":
        v.level, v.meaning = NOTE, "A short touch at power-up, too short for safe mode. Harmless."
    elif t == "not_checked":
        v.level, v.meaning = NOTE, "Not checked this boot (an earlier trigger fired, or Start normally)."
    else:
        v.level, v.meaning = WARN, "The touch chip failed during the check (%s)." % t
        v.action = "Send this output."
    return v


def hold_ms(ms, timing):
    """How long the finger stayed down (0.1.1): the check's time minus the reset pulse and the finger's first sample."""
    f = (timing or {}).get("finger")
    if isinstance(ms, int) and isinstance(f, int):
        return ms - L.const("SM_TOUCH_RESET_MS") - f
    return None


def _touch_011(v, t, ms, timing):
    """docs/contracts/safemode trigger 4 (m80fw 0.1.1): reset, wait for the first valid report (<= 600 ms), a 1 s
    finger window, a finger seen there must stay down 1.5 s."""
    window, bound = L.const("SM_TOUCH_WINDOW_MS"), L.TOUCH_NO_FINGER_MAX_MS
    ready = timing.get("ready")
    v.value = v.value[:-1] + "; first report %s%s)" % ("%d ms" % ready if isinstance(ready, int) else "none",
                                                      "" if timing.get("reset", True) else ", not reset")
    if t == "no_finger":
        v.meaning = ("No finger. The check took the reset, the chip's first report and the %d ms finger window "
                     "(contract: about 1.3 s, at most %.2f s): about a second more than m80fw 0.1.0's single read."
                     % (window, bound / 1000.0))
        if isinstance(ms, int) and ms > bound:
            v.level = NOTE
            v.meaning = "No finger, but the check took longer than the contract's %.2f s." % (bound / 1000.0)
            v.action = "Report the time."
    elif t == "held":
        h = hold_ms(ms, timing)
        if h is not None:
            v.value = v.value[:-1] + "; finger %d ms, held %d ms)" % (timing["finger"], h)
        v.level = NOTE
        v.meaning = "A finger was held at power-up: safe mode%s." % (
            " (seen %d ms after the reset, held %d ms; the contract asks %d ms)" % (
                timing["finger"], h, L.const("SM_TOUCH_HOLD_MS")) if h is not None else "")
    elif t == "released":
        v.level, v.meaning = NOTE, "A finger in the window, lifted before 1.5 s (a tap): a normal start. Harmless."
    else:                                                   # not_ready
        v.level = WARN
        v.meaning = ("The touch chip answered but gave no valid report within %d ms of its reset (the contract's "
                     "bound): the finger hold cannot see a finger on this unit." % L.const("SM_TOUCH_READY_MAX_MS"))
        v.action = "Use 'tools/hw/ctl.sh reboot --mode safe' for safe mode instead. Report this line."
    return v


def touch_report_verdict(timing, touch, source):
    """m80fw 0.1.1: when the touch chip gave its first valid report after its reset (None for 0.1.0)."""
    if timing is None:
        return None
    ready, bound = timing.get("ready"), L.const("SM_TOUCH_READY_MAX_MS")
    ident = timing.get("id")
    since = "after its reset" if timing.get("reset", True) else "after the check began (not reset: a power-on)"
    v = Verdict(OK, "touch first report", "%s %s%s (%s)" % (
        "%d ms" % ready if isinstance(ready, int) else "none", since, ", id %s" % ident if ident else "", source))
    if not isinstance(ready, int):
        v.level = NOTE if touch != "not_ready" else WARN
        v.meaning = "No valid report from the touch chip (identification registers still 0, no touch)."
        v.action = "Report this line."
    elif ready <= bound:
        v.meaning = ("Within the contract's %d ms bound (FT5x06 datasheets: 200-300 ms). Report the number: the "
                     "firmware lane asked for it." % bound)
    else:
        v.level = NOTE
        v.meaning = "Later than the contract's %d ms bound (the chip started during the finger window)." % bound
        v.action = "Report the number."
    return v


# ---- USB at start-up (m80fw 0.1.1, docs/contracts/safemode "USB in safe mode") ---------------------------------

LAYER_TEXT = {"-": "- (nothing to do: the connector was as at power-on)", "a": "a (the re-attach)",
              "b": "b (the full-reset fallback)"}


def usb_start_verdict(u, source):
    """u: hw_bootlog.usb_start_facts() (or the same built from dbg.safemode's "usb")."""
    if not u:
        return None
    suffix = (L.T("usb_layer_b") if u.get("layer_b") else "") + (L.T("usb_fdl_cleared") if u.get("fdl_cleared") else "")
    v = Verdict(OK, "USB at start-up", "%s -> %s%s (%s)" % (u["found"], u["action"], suffix, source))
    how = u.get("how")
    if u.get("layer_b"):
        v.level = NOTE
        v.meaning = ("This start follows the full-reset fallback (USB layer b): after the re-attach no host reset the "
                     "console within %d ms, so safe mode restarted once through the RTC watchdog."
                     % L.const("SM_USB_HOST_WAIT_MS"))
        v.action = "Report it: the firmware lane asked which layer acted."
    elif how == "untouched" and u["found"] == "power_on":
        v.meaning = "Power-on: the console was where the ROM puts it; no USB layer had to act."
    elif how == "attached":
        v.meaning = ("This start took the connector back from the link port and put the console on the bus %s ms "
                     "later (USB layer a, the re-attach)." % (u.get("gap_ms") if u.get("gap_ms") is not None else "?"))
    elif how == "released":
        v.level = NOTE
        v.meaning = "The connector was released, but the console was not attached again when this line was printed."
        v.action = "Report it."
    else:
        v.level = WARN
        v.meaning = "Not a state the tools know (%s)." % u["found"]
        v.action = "Send this output."
    if u.get("fdl_cleared"):
        v.level = NOTE if v.level == OK else v.level
        v.meaning += " A force-download flag left by m80fw 0.1.0's 'reboot --mode bootloader' was found and cleared."
    if u.get("truncated"):
        v.meaning += " (The line came cut short; only its head was read.)"
    return v


def usb_layer_verdict(layer, source, escalated=False):
    """Which USB layer acted on this start: '-', 'a' or 'b'."""
    if layer is None:
        return None
    v = Verdict(OK if layer in ("-", "a") else NOTE, "USB layer that acted", "%s (%s)" % (
        LAYER_TEXT.get(layer, layer), source))
    if layer == "b":
        v.meaning = "The re-attach (a) alone was not enough on this unit: the full reset (b) was needed."
        v.action = "Report it."
    elif escalated:
        v.level = NOTE
        v.meaning = "This recording also shows layer b being decided (no host within %d ms): a full reset followed." % (
            L.const("SM_USB_HOST_WAIT_MS"))
        v.action = "Report it."
    elif layer == "a":
        v.meaning = "The re-attach was enough (no full reset)."
    else:
        v.meaning = "No layer was needed."
    return v


# ---- M-Panel ----------------------------------------------------------------------------------------------------

@dataclass
class PanelFacts:
    early_state: str = ""      # "stable" | "unstable" | "no_power" | "not_sampled" | "" (unknown)
    early: int | None = None   # value if stable
    early_raws: list = field(default_factory=list)
    late: int | None = None    # a later read under the vendor's conditions (LDO 4 long on)
    late_source: str = ""      # where `late` came from
    seen: int | None = None    # stored panel id (None = none stored / unknown)
    seen_known: bool = False
    armed: bool | None = None
    armed_source: str = ""     # "start-up log" (state before this boot's arming) or "INFO"
    after_confirm: bool = False  # the armed/seen values are from after this boot's 30 s confirmation


def panel_verdicts(p, source):
    """docs/contracts/hw-align "Self-arming": early = late, stable, not 0xFF -> armed after 30 s (good);
    early = late = 0xFF -> never arms (harmless, report); early unstable or != late -> settle time too short."""
    out = []
    v = Verdict(OK, "M-Panel contacts", "", "")
    early_txt = {"stable": hx(p.early),
                 "unstable": "unstable (%s)" % " ".join(hx(x) for x in p.early_raws) if p.early_raws else
                 "null (unstable or unreadable)",
                 "no_power": "not read (LDO 4 off)", "not_sampled": "not sampled"}.get(p.early_state, "unknown")
    v.value = "early %s, later %s%s (%s)" % (
        early_txt, hx(p.late) if p.late is not None else "unknown",
        " [%s]" % p.late_source if p.late is not None and p.late_source else "", source)
    if not p.early_state:
        v.level = UNKNOWN
        v.meaning = "The early sample was not seen."
        v.action = "Run bootlog on a later boot (docs/FIRST-FLASH.md section 5)."
    elif p.early_state == "not_sampled":
        v.level, v.meaning = NOTE, "Not sampled this boot (safe mode fired earlier, or Start normally)."
    elif p.early_state == "no_power":
        v.level = WARN
        v.meaning = "LDO channel 4 could not be switched on: the panel trigger is not evaluated."
        v.action = "Send this output."
    elif p.early_state == "unstable":
        v.level = WARN
        v.meaning = ("The three early reads disagree: the 20 ms settle time is too short. Harmless: the "
                     "panel trigger cannot arm from an unstable read.")
        v.action = "Once the link is up, run: %s. Send this output." % FORGET_CMD
    elif p.late is not None and p.late != p.early:
        v.level = WARN
        v.meaning = ("The early read differs from the later one: the 20 ms settle time is too short%s." % (
            "; the unit may store a wrong panel id at 30 s" if p.early != PANEL_NONE else ""))
        v.action = "Wait until the keyboard has run 30 s, then run: %s. Send this output." % FORGET_CMD
    elif p.early == PANEL_NONE:
        v.level = NOTE
        v.meaning = ("Reads 'no panel' although the panel is fitted, so the panel trigger never arms. "
                     "Harmless.")
        v.action = "Report the value."
    elif p.late is None:
        v.level = NOTE
        v.meaning = "Early read is stable, but there was no later read to compare it with."
        v.action = "Run bootlog on a later boot, or send this output."
    else:
        v.meaning = "Early and later reads agree: the contacts read correctly 20 ms after power-up."
        if p.early != PANEL_DARK:
            v.level = NOTE
            v.meaning += " The value is not the expected dark-panel id 0xDF."
            v.action = "Report the value (not a problem by itself)."
    out.append(v)

    if p.armed is not None:
        a = Verdict(OK, "M-Panel trigger armed", "%s, stored id %s (%s)" % (
            "yes" if p.armed else "no", hx(p.seen) if p.seen is not None else "none", p.armed_source or source))
        good_early = p.early_state == "stable" and p.early not in (None, PANEL_NONE)
        if p.armed and p.early_state == "stable" and p.seen is not None and p.early is not None and \
                p.seen != p.early:
            a.level = WARN
            a.meaning = "The stored id differs from this boot's read."
            a.action = "Send this output."
        elif p.armed:
            a.meaning = "Armed: starting with the M-Panel removed would enter safe mode (never test that)."
        elif good_early and not p.after_confirm:
            a.level = NOTE
            a.meaning = "Not armed yet; it arms 30 s after this start (check: the next boot's log says 'armed yes')."
        elif good_early and p.after_confirm:
            a.level = WARN
            a.meaning = "Should be armed 30 s after start-up but is not (the NVS write may have failed)."
            a.action = "Send this output."
        else:
            a.level = NOTE
            a.meaning = "Not armed (expected while the early read is 0xFF, unstable or missing)."
        out.append(a)
    return out
