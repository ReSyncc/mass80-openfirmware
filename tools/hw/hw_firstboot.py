#!/usr/bin/env python3
"""firstboot.py --dir DIR : verdicts from two `m80ctl --json status` / `m80ctl --json get dbg.safemode` reads taken by
firstboot-check.sh about 35 s apart (docs/FIRST-FLASH.md section 5). firstboot.py --is-linked STATUS.json : exit 0
if that status says linked (used by the script's wait loop).

Inputs, per read n = 1, 2 (files written by firstboot-check.sh): tN (unix seconds), statusN.json/.rc/.err,
dbgN.json/.rc/.err; with --replug also log.txt, the keyboard's log as `m80ctl watch --log` printed it (one
`device.log {"lvl", "tag", "msg"}` line per log line, docs/protocol/chan-255-log.md). Nothing here talks to m80d or
the keyboard.

The link log carries the same start-up lines as a bootlog recording (the safe-mode decision, the M-Panel samples,
"pogo contacts", m80fw's "version ..., build ..." line) plus the ones printed when the boot is confirmed at 30 s, which
no console shows on the hardware (USB has moved to the link port by then): the M-Panel facts, the boot confirmation and
the build id come from there when INFO does not carry them.

What m80ctl gives (host/crates/m80ctl, m80-ipc api::Status): link state, generation, device fw / fw_ver / boot_id
and the latest INFO as `status` {uptime_ms, boot_count, reset_reason, ...}, refreshed by m80d's keepalive (every
10 s), so each read may be up to ~10 s old. INFO's `panel` (and the extra `pogo`) are dropped by m80d's INFO
decoder (m80-proto control::Info has no such fields), so `m80ctl` cannot show them: if a future m80ctl passes
`panel` through in link.device.status, it is used here as is; until then the M-Panel facts come from a bootlog log
(--bootlog) and GET dbg.safemode's `pogo` (the last raw read of this boot's early sample).
"""
import argparse
import json
import os
import sys
from dataclasses import dataclass, field

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hw_report as R
from hw_report import NOTE, OK, STOP, UNKNOWN, WARN, Verdict

CONFIRM_S = 30          # SM_CONFIRM_MS
STALE_S = 12            # keepalive period (10 s) + rounding of the wall clock
EXIT_STOP = 1


@dataclass
class Read:
    n: int
    t: int | None = None
    reached: bool = False        # m80ctl reached m80d
    err: str = ""
    state: str = ""
    last_error: str = ""
    generation: int | None = None
    linked: bool = False
    fw: str = ""
    fw_ver: str = ""
    build: str = ""              # HELLO's "build", if m80ctl passes it through
    boot_id: int | None = None
    info: dict | None = None     # link.device.status (the latest INFO)
    dbg: dict | None = None
    dbg_err: str = ""

    @property
    def uptime_s(self):
        return self.info["uptime_ms"] / 1000.0 if self.info and "uptime_ms" in self.info else None


def _txt(path):
    try:
        return open(path, encoding="utf-8", errors="replace").read().strip()
    except OSError:
        return ""


def _json(path):
    try:
        return json.loads(_txt(path) or "null")
    except ValueError:
        return None


def link_of(status):
    return (status or {}).get("link") or {}


def is_linked(status):
    lk = link_of(status)
    return lk.get("state") == "linked" and isinstance(lk.get("device"), dict)


def load_read(d, n):
    r = Read(n)
    t = _txt(os.path.join(d, "t%d" % n))
    r.t = int(t) if t.isdigit() else None
    st = _json(os.path.join(d, "status%d.json" % n))
    rc = _txt(os.path.join(d, "status%d.rc" % n))
    r.reached = rc == "0" and isinstance(st, dict)
    if not r.reached:
        r.err = _txt(os.path.join(d, "status%d.err" % n)) or "m80ctl failed (exit %s)" % (rc or "?")
        return r
    lk = link_of(st)
    r.state, r.last_error, r.generation = lk.get("state", ""), lk.get("last_error") or "", lk.get("generation")
    r.linked = is_linked(st)
    dev = lk.get("device") or {}
    r.fw, r.fw_ver, r.boot_id = dev.get("fw", ""), dev.get("fw_ver", ""), dev.get("boot_id")
    r.build = dev.get("build") if isinstance(dev.get("build"), str) else ""
    r.info = dev.get("status") if isinstance(dev.get("status"), dict) else None
    dj = _json(os.path.join(d, "dbg%d.json" % n))
    if _txt(os.path.join(d, "dbg%d.rc" % n)) == "0" and isinstance(dj, dict) and isinstance(dj.get("value"), dict):
        r.dbg = dj["value"]
    else:
        r.dbg_err = _txt(os.path.join(d, "dbg%d.err" % n)) or "not available"
    return r


LEVEL_LETTER = {1: "E", 2: "W", 3: "I", 4: "D", 5: "V"}


def load_link_log(path):
    """[(lvl, tag, msg)] from what `m80ctl watch --log` printed: `device.log {json}` per line (other lines ignored).
    None if the file cannot be read."""
    try:
        text = open(path, encoding="utf-8", errors="replace").read()
    except OSError:
        return None
    out = []
    for line in text.splitlines():
        line = line.strip()
        if line.startswith("device.log "):
            line = line[len("device.log "):]
        if not line.startswith("{"):
            continue
        try:
            p = json.loads(line)
        except ValueError:
            continue
        if isinstance(p, dict) and isinstance(p.get("msg"), str):
            lvl = p.get("lvl") if isinstance(p.get("lvl"), int) else 3
            out.append((lvl, str(p.get("tag") or ""), p["msg"]))
    return out


def link_facts(lines):
    """hw_bootlog.BootFacts from link log lines, as if they had been read from a console."""
    import hw_bootlog
    console = [(0.001 * i, ("%s (0) %s: %s" % (LEVEL_LETTER.get(lvl, "I"), tag, msg)) if tag else msg)
               for i, (lvl, tag, msg) in enumerate(lines)]
    return hw_bootlog.parse_lines(console)


def panel_from_link(f):
    """hw_report.PanelFacts from the link log: early / stored id from the start-up line, late / armed from the line the
    firmware prints at the 30 s confirmation (else the later 'pogo contacts' read)."""
    import hw_bootlog
    p = hw_bootlog.panel_facts(f)
    late = f.sm_panel_late
    if late:
        if p.early_state == "" and late["early_state"]:
            p.early_state, p.early, p.early_raws = late["early_state"], late["early"], late["raws"]
        if late["late_state"] == "stable":
            p.late, p.late_source = late["late"], "sampled at 30 s"
        p.seen, p.seen_known, p.armed = late["seen"], True, late["armed"]
        p.armed_source, p.after_confirm = "link log, at the 30 s confirmation", True
    return p


def link_verdicts(lines, f, confirmed):
    """What the link log itself says: lines received, the confirmation lines, losses on the device."""
    vs = []
    if lines is None:
        return [Verdict(UNKNOWN, "device log over the link", "not readable",
                        "The recording of the link log could not be read.", "Send this output.")]
    if not lines:
        return [Verdict(UNKNOWN, "device log over the link", "no lines",
                        "Nothing came through the link: m80d had linked before the recording started, or the firmware "
                        "does not send its log.", "Run this check again with --replug.")]
    seen = [n for n, ok in (("decision", f.sm_boots), ("M-Panel start-up line", f.sm_panel), ("pogo", f.pogo is not None),
                            ("build", f.build), ("confirmation", f.confirmed)) if ok]
    v = Verdict(OK, "device log over the link", "%d line(s): %s" % (len(lines), ", ".join(seen) or "none of interest"),
                "The keyboard's own log, sent through the link (the console cannot show it after the first seconds).")
    if not f.sm_boots:
        v.level = NOTE
        v.meaning += " The start-up lines are missing: the recording began after m80d had received them."
        v.action = "For the start-up lines, run this check with --replug."
    vs.append(v)
    if confirmed and not f.confirmed:
        vs.append(Verdict(NOTE, "confirmation line", "not seen",
                          "INFO says the boot was confirmed, but its log line did not come through the link."))
    elif f.confirmed:
        vs.append(Verdict(OK, "confirmation line", f.confirmed, "Printed at 30 s; seen through the link."))
    if f.dropped:
        vs.append(Verdict(NOTE, "log lines lost on the keyboard", str(f.dropped),
                          "The keyboard's log buffer overflowed (or lines came from an interrupt); the facts above "
                          "are complete if they are not '??'.", "Report the number."))
    return vs


def dbg_touch_timing(dbg):
    """m80fw 0.1.1's touch timing in GET dbg.safemode (touch_ready_ms / touch_finger_ms: ms after the controller's reset,
    null = never; touch_id [chip, firmware, vendor] or null) as hw_report's timing dict; None for 0.1.0 (no such keys)."""
    if not isinstance(dbg, dict) or "touch_ready_ms" not in dbg:
        return None
    tid = dbg.get("touch_id")
    ident = "/".join("%02X" % x for x in tid) if isinstance(tid, list) and all(isinstance(x, int) for x in tid) else None
    r, fm = dbg.get("touch_ready_ms"), dbg.get("touch_finger_ms")
    return {"ready": r if isinstance(r, int) else None, "finger": fm if isinstance(fm, int) else None, "id": ident,
            "window": dbg.get("touch_window_ms")}


def dbg_usb(dbg):
    """dbg.safemode's "usb" map (m80fw 0.1.1) in hw_bootlog.usb_start_facts()'s shape; None for 0.1.0."""
    u = (dbg or {}).get("usb") if isinstance(dbg, dict) else None
    if not isinstance(u, dict) or "found" not in u:
        return None
    acted = bool(u.get("acted"))
    gap = u.get("gap_ms") if isinstance(u.get("gap_ms"), int) else None
    layer = u.get("layer") if u.get("layer") in ("-", "a", "b") else ("a" if acted else "-")
    return dict(found=str(u["found"]), action=("released, USB-Serial-JTAG attached %s ms later" % gap) if acted else
                "untouched", how="attached" if acted else "untouched", gap_ms=gap, layer_b=layer == "b",
                fdl_cleared=bool(dbg.get("force_download_cleared")), layer=layer,
                host_ms=u.get("host_ms") if isinstance(u.get("host_ms"), int) else None, truncated=False)


def info_panel(r):
    p = (r.info or {}).get("panel")
    return p if isinstance(p, dict) else None


def panel_from_info(p, r, confirmed):
    f = R.PanelFacts()
    e = p.get("early")
    bypassed = bool((r.dbg or {}).get("bypassed"))
    if isinstance(e, int):
        f.early_state, f.early = "stable", e
    else:
        f.early_state = "not_sampled" if bypassed else "unstable"
    if isinstance(p.get("late"), int):
        f.late, f.late_source = p["late"], "INFO late, sampled at 30 s"
    f.seen = p.get("seen") if isinstance(p.get("seen"), int) else None
    f.seen_known = True
    f.armed = bool(p.get("armed"))
    f.armed_source = "INFO"
    f.after_confirm = confirmed
    return f


def verdicts(r1, r2, gap, image_version=None, boot=None, socket="", image_desc=None, link=None):
    """link: the link log's lines [(lvl, tag, msg)] (firstboot-check.sh --replug), [] for an empty one, None for none
    recorded."""
    vs = []
    add = vs.append
    if not r1.reached:
        add(Verdict(STOP, "m80d", "not reachable at %s" % (socket or "the session socket"), r1.err.splitlines()[-1]
                    if r1.err else "", "Start it in its own window: tools/hw/m80d-session.sh (leave it running), "
                    "then run this again."))
        return vs
    if not r1.linked:
        add(Verdict(STOP, "link", "%s%s" % (r1.state or "?", ", last error: %s" % r1.last_error if r1.last_error
                                            else ""),
                    "m80d is running but not linked to the keyboard.",
                    "Check the screen shows the m80fw home screen and m80d's window says 'linked'. If the screen "
                    "restarts every few seconds: %s." % R.REFLASH_REF))
        return vs
    add(Verdict(OK, "link", "linked (generation %s)" % r1.generation, "m80d talks to the keyboard."))

    fw = Verdict(OK, "firmware", "%s %s" % (r1.fw, r1.fw_ver))
    if r1.fw != "m80fw":
        fw.level, fw.meaning = STOP, "The keyboard does not run m80fw."
        fw.action = "Send this output."
    elif image_version and r1.fw_ver != image_version:
        fw.level, fw.meaning = STOP, "Not the version of the image you flashed (%s)." % image_version
        fw.action = "Send this output."
    else:
        fw.meaning = ("Matches the image." if image_version else "") + \
            " Two builds of the same version report the same fw_ver: the build id tells them apart."
        fw.meaning = fw.meaning.strip()
    add(fw)

    lf = link_facts(link) if link else None
    add(running_build_verdict(r1, r2, lf, boot, image_desc))

    restarted = False
    if not r2.reached or not r2.linked:
        add(Verdict(STOP, "second read", "not linked" if r2.reached else "m80d not reachable",
                    "The link was lost between the two reads: the keyboard probably restarted.",
                    "Watch the screen; run this again. If it keeps happening, send the output."))
        restarted = True
    else:
        u1, u2 = r1.uptime_s, r2.uptime_s
        wall = (r2.t - r1.t) if r1.t is not None and r2.t is not None else gap
        same_boot = (r1.boot_id is None or r1.boot_id == r2.boot_id) and r1.generation == r2.generation
        if u1 is None or u2 is None:
            add(Verdict(UNKNOWN, "no restart between reads", "uptime not reported"))
        elif not same_boot or u2 < u1:
            restarted = True
            v = Verdict(STOP, "no restart between reads", "RESTARTED: uptime %.0f s -> %.0f s, boot id %s -> %s" % (
                u1, u2, r1.boot_id, r2.boot_id), "The keyboard restarted between the two reads.")
            rr = (r2.info or {}).get("reset_reason")
            if rr == "wdt" or (u2 < 10 and u1 < 10):
                v.meaning += " Restarts within ~9 s point to the RTC watchdog problem."
            v.action = R.REFLASH_REF[0].upper() + R.REFLASH_REF[1:] + "."
            add(v)
            add(R.reset_verdict(rr, "INFO, second read"))
        else:
            dv = Verdict(OK, "no restart between reads", "uptime %.0f s -> %.0f s over %d s, same boot id" % (
                u1, u2, wall), "No reset in between.")
            if abs((u2 - u1) - wall) > STALE_S:
                dv.level = NOTE
                dv.meaning += " (INFO was refreshed less often than expected.)"
            add(dv)

    i1 = r1.info or {}
    add(R.reset_verdict(i1.get("reset_reason"), "INFO"))

    bc = Verdict(OK, "boot count", "")
    i2 = (r2.info or {}) if not restarted else {}
    b1, b2 = i1.get("boot_count"), i2.get("boot_count")
    u1 = r1.uptime_s
    u2 = r2.uptime_s if not restarted else None
    bc.value = "%s at %s s -> %s at %s s" % (b1, "%.0f" % u1 if u1 is not None else "?",
                                             b2 if b2 is not None else "?", "%.0f" % u2 if u2 is not None else "?")
    confirmed = False
    if b1 is None:
        bc.level, bc.meaning = UNKNOWN, "Not reported by the firmware."
    elif restarted:
        bc.level, bc.meaning = UNKNOWN, "Cannot judge: the keyboard restarted between the reads."
    elif u2 is None or u2 < CONFIRM_S + 1:
        bc.level = UNKNOWN
        bc.meaning = "Too early: the keyboard had not run 30 s at the second read."
        bc.action = "Run this check again."
    elif b2 == 0:
        confirmed = True
        if u1 is not None and u1 < CONFIRM_S and b1 == 1:
            bc.meaning = "Went from 1 to 0 at 30 s: the start was confirmed healthy (UI and link tasks alive)."
        elif b1 == 0:
            bc.meaning = "Already confirmed healthy at the first read (it had run more than 30 s)."
        else:
            bc.meaning = ("Confirmed healthy at 30 s, but the first read showed %s: %s earlier start(s) did not "
                          "finish." % (b1, b1 - 1 if isinstance(b1, int) else "?"))
            if i1.get("reset_reason") == "usb":
                bc.level = NOTE
                bc.meaning += " Here the earlier start was cut short by opening the USB console (reset reason usb)."
            else:
                bc.level = WARN
                bc.action = "Send this output."
    else:
        bc.level = STOP
        bc.meaning = ("Still %s after %.0f s: the start was not confirmed (UI or link task not healthy). After 3 "
                      "such starts the keyboard enters safe mode by itself." % (b2, u2))
        bc.action = "Send this output."
    add(bc)

    dbg = r2.dbg if (r2.dbg and not restarted) else r1.dbg
    if dbg is None:
        add(Verdict(UNKNOWN, "dbg.safemode", "not available", (r1.dbg_err or "").splitlines()[-1]
                    if r1.dbg_err else ""))
    else:
        fs = dbg.get("failed_starts")
        if isinstance(fs, int) and fs > 0:
            add(Verdict(NOTE if i1.get("reset_reason") in ("usb", "sw") else WARN, "earlier failed starts", str(fs),
                        "%d earlier start(s) ended before 30 s of healthy running." % fs,
                        "" if i1.get("reset_reason") in ("usb", "sw") else "Send this output."))
        add(R.decision_verdict(dbg.get("reason"), "dbg.safemode"))
        if dbg.get("bypassed"):
            add(Verdict(NOTE, "start-up checks", "skipped", "This start came from safe mode's Start normally."))
        timing = dbg_touch_timing(dbg)
        add(R.touch_verdict(dbg.get("touch"), dbg.get("touch_ms"), "dbg.safemode", timing))
        tr = R.touch_report_verdict(timing, dbg.get("touch"), "dbg.safemode")
        if tr:
            add(tr)
        u = dbg_usb(dbg)
        if u:
            add(R.usb_start_verdict(u, "dbg.safemode"))
            add(R.usb_layer_verdict(u["layer"], "dbg.safemode"))
            if isinstance(u.get("host_ms"), int) and u["how"] == "attached":
                add(Verdict(OK, "USB host", "reset the console %d ms after it was attached (dbg.safemode)" %
                            u["host_ms"], "This Mac enumerated the console the firmware put on the bus."))
        if confirmed and dbg.get("confirmed") is False:
            add(Verdict(WARN, "dbg.safemode confirmed", "false", "INFO says confirmed but dbg.safemode does not.",
                        "Send this output."))

    if dbg is None and lf is not None and lf.sm_boots:
        b = lf.sm_boots[-1]
        add(R.decision_verdict(b["decision"], "link log"))
        add(R.touch_verdict(b["touch"], b["touch_ms"], "link log", b["timing"]))
        tr = R.touch_report_verdict(b["timing"], b["touch"], "link log")
        if tr:
            add(tr)
    if (dbg is None or dbg_usb(dbg) is None) and lf is not None and lf.usb_starts:
        import hw_bootlog
        vs.extend(hw_bootlog.usb_verdicts(lf, "link log"))
    if link is not None:
        vs.extend(link_verdicts(link, lf, confirmed))

    # M-Panel
    p = info_panel(r2) if not restarted else None
    p = p or info_panel(r1)
    if p is not None:
        vs.extend(R.panel_verdicts(panel_from_info(p, r2 if not restarted else r1, confirmed), "INFO"))
    elif lf is not None and (lf.sm_panel or lf.sm_panel_late):
        vs.extend(R.panel_verdicts(panel_from_link(lf), "link log"))
    else:
        add(Verdict(NOTE, "INFO panel field", "not shown by m80ctl",
                    "m80d does not pass INFO's 'panel' through yet; the M-Panel facts come from the start-up log."))
        raw = (dbg or {}).get("pogo")
        if boot is not None:
            import hw_bootlog
            pf = hw_bootlog.panel_facts(boot)
            vs.extend(R.panel_verdicts(pf, "bootlog log"))
            if isinstance(raw, int) and pf.early_state == "stable" and pf.early is not None and raw != pf.early:
                add(Verdict(NOTE, "early read now vs log", "%s now, %s in the log" % (R.hx(raw), R.hx(pf.early)),
                            "This start's early read differs from the logged start's.", "Report both values."))
        else:
            add(Verdict(UNKNOWN, "M-Panel contacts", "last early read %s (dbg.safemode), stability unknown" % (
                R.hx(raw) if isinstance(raw, int) else "-"),
                "Not enough to judge the contacts.",
                "Record a start with bootlog.sh and run this again with --bootlog LOG."))
    return vs


def running_build_verdict(r1, r2, lf, boot, image_desc):
    """The build the keyboard runs -- from INFO / HELLO "build" when m80ctl shows it, else from m80fw's first log line
    (link log, then a bootlog recording) -- against the image that was flashed."""
    import hw_bootlog
    for r in (r2, r1):
        st = r.info or {}
        if isinstance(st.get("build"), str):
            return hw_bootlog.build_verdict(st["build"], "INFO", image_desc)
        if r.build:
            return hw_bootlog.build_verdict(r.build, "HELLO", image_desc)
    if lf is not None and lf.build:
        return hw_bootlog.build_verdict(lf.build, "link log", image_desc)
    if boot is not None and boot.build:
        v = hw_bootlog.build_verdict(boot.build, "bootlog log", image_desc)
        if v.level == OK:
            v.meaning += " (From the recorded start, not from this one.)"
        return v
    return Verdict(UNKNOWN, "build id", "not shown",
                   "m80ctl does not show INFO's 'build' yet and no log line with it was recorded.",
                   "Run this check with --replug (or pass --bootlog with a recording of a start).")


def main(argv=None, out=print):
    ap = argparse.ArgumentParser(description="Verdicts from two INFO reads (firstboot-check.sh).")
    ap.add_argument("--is-linked", metavar="STATUS_JSON")
    ap.add_argument("--dir")
    ap.add_argument("--gap", type=int, default=35)
    ap.add_argument("--socket", default="")
    ap.add_argument("--bootlog", help="a log recorded by bootlog.sh (for the M-Panel facts)")
    ap.add_argument("--image", help="the image you flashed (default firmware/build-hw/m80fw.bin, if present)")
    ap.add_argument("--log", help="the link log recorded by firstboot-check.sh --replug (m80ctl watch --log output)")
    a = ap.parse_args(argv)
    if a.is_linked:
        return 0 if is_linked(_json(a.is_linked)) else 1
    if not a.dir:
        ap.error("--dir is required")
    image = a.image
    if image is None:
        dflt = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "firmware", "build-hw",
                            "m80fw.bin")
        image = dflt if os.path.isfile(dflt) else None
    image_version = image_desc = None
    if image:
        import hw_espimage
        try:
            image_desc = hw_espimage.parse_app_image(open(image, "rb").read()).desc
            image_version = image_desc.version if image_desc else None
        except (OSError, hw_espimage.ImageError):
            image_version = image_desc = None
    boot = None
    if a.bootlog:
        import hw_bootlog
        try:
            boot = hw_bootlog.parse_log_file(a.bootlog)
        except OSError as e:
            out("cannot read --bootlog %s: %s" % (a.bootlog, e.strerror))
    link = load_link_log(a.log) if a.log else None
    if a.log and link is None:
        out("cannot read --log %s" % a.log)
        link = []
    r1, r2 = load_read(a.dir, 1), load_read(a.dir, 2)
    lv = R.render("first-boot check (two reads, %d s apart)" % a.gap,
                  verdicts(r1, r2, a.gap, image_version, boot, a.socket, image_desc, link), out)
    out("Raw replies kept in %s" % a.dir)
    return EXIT_STOP if lv == STOP else 0


if __name__ == "__main__":
    sys.exit(main())
