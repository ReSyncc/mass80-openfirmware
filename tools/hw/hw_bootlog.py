#!/usr/bin/env python3
"""bootlog.py 'PORT_GLOB' OUT.log : record the keyboard's start-up log from the chip's USB-Serial-JTAG console and
print a verdict table (docs/FIRST-FLASH.md). bootlog.py --parse OUT.log : the verdict table for a recorded log.

What it does, in order:
  1. If a USB-Serial-JTAG device (303a:1001) matching the pattern is on the bus already (download mode after
     flashing, or safe mode), wait for it to go away: unplug the keyboard.
  2. Wait for one to appear (plug the keyboard in), open it READ-ONLY and record every line with a timestamp
     (seconds since it appeared) into OUT.log (appended, never overwritten), until it has been gone for a few seconds
     (a normal boot moves USB to the link port within seconds) or --max seconds have passed (safe mode keeps it).
  3. Note whether the m80fw link port (303a:4001) appeared afterwards (enumeration only; it is never opened).
  4. Print the verdict table for the start-up lines (seen / not seen / value) and append it to OUT.log.

Safety: the port is opened O_RDONLY, so nothing can be written to it; the terminal settings are switched to raw
input immediately (no echo, no XON/XOFF, which would otherwise send bytes back) and HUPCL is cleared (closing the
port does not drop the control lines). The code makes no modem-control-line calls at all and does not use a serial
library to open the port (those set DTR/RTS on open, and on this chip DTR/RTS drive the reset and boot-mode logic).
What the operating system itself does to the control lines when a port is opened cannot be controlled from here:
on some computers just opening the console resets the chip once; the verdict table reports it ("restarts while
recording", reset reason usb). Ports are found by name pattern and pyserial's enumeration (list_ports, which never
opens a port). Only 303a:1001 devices are ever opened. Ctrl-C stops recording and still prints the table.

It reads m80fw 0.1.0's and 0.1.1's lines (the formats are hw_fwlog's, checked against the firmware sources): 0.1.1's
touch timing, "USB at start-up" and the USB layer that acted, the safe-mode screen's USB line, flash mode. --restart:
the recording follows a software restart, after which m80fw 0.1.1 puts the console back on the bus; no console (or
no line) is then a WARN of its own, and the recorder waits 30 s for it instead of 300.
"""
import argparse
import datetime
import errno
import glob
import os
import re
import select
import sys
import time
from dataclasses import dataclass, field

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hw_fwlog as L
import hw_report as R
from hw_report import NOTE, OK, STOP, UNKNOWN, WARN, Verdict

CONSOLE_ID = (0x303A, 0x1001)      # the chip's USB-Serial-JTAG ("USB JTAG/serial debug unit")
LINK_ID = (0x303A, 0x4001)         # m80fw's TinyUSB CDC link port (and the vendor firmware's)
POLL_S = 0.02
OPEN_RETRY_S = 2.0
RESTART_WAIT_S = 30.0              # --restart: the console comes back 2-3 s after the command (m80fw 0.1.1)
EXIT_STOP = 1


class PortGone(Exception):
    """The device behind an open port went away."""


@dataclass
class PortInfo:
    path: str
    vid: int | None
    pid: int | None
    product: str = ""
    serial: str = ""

    def ident(self):
        return "%s %04x:%04x %s" % (self.path, self.vid or 0, self.pid or 0, ("\"%s\"" % self.product)
                                    if self.product else "")

    def is_console(self):
        return (self.vid, self.pid) == CONSOLE_ID

    def is_link(self):
        return (self.vid, self.pid) == LINK_ID


# ---- the real ports (POSIX) --------------------------------------------------------------------------------------

def raw_attrs(attrs, termios_mod):
    """Terminal attributes for passive reading: no echo or other output processing, no software flow control (which
    would transmit XON/XOFF), non-canonical, receiver on, modem status ignored, control lines left as they are on
    close (HUPCL off). The speed is kept unless it is 0, which would mean 'hang up'."""
    t = termios_mod
    iflag, oflag, cflag, lflag, ispeed, ospeed, cc = attrs
    iflag &= ~(t.IXON | t.IXOFF | t.IXANY | t.ICRNL | t.INLCR | t.IGNCR | t.ISTRIP | t.BRKINT | t.PARMRK)
    oflag &= ~t.OPOST
    lflag &= ~(t.ECHO | t.ECHOE | t.ECHOK | t.ECHONL | t.ICANON | t.ISIG | t.IEXTEN)
    cflag |= t.CREAD | t.CLOCAL
    cflag &= ~t.HUPCL
    cc = list(cc)
    cc[t.VMIN] = 1
    cc[t.VTIME] = 0
    if ispeed == t.B0:
        ispeed = t.B115200
    if ospeed == t.B0:
        ospeed = t.B115200
    return [iflag, oflag, cflag, lflag, ispeed, ospeed, cc]


def open_readonly(path):
    """Open a tty read-only and make it raw at once. Returns the file descriptor."""
    import termios
    fd = os.open(path, os.O_RDONLY | os.O_NOCTTY | os.O_NONBLOCK)
    try:
        termios.tcsetattr(fd, termios.TCSANOW, raw_attrs(termios.tcgetattr(fd), termios))
    except (termios.error, OSError):
        os.close(fd)
        raise
    return fd


class PosixReader:
    def __init__(self, path):
        self.path = path
        self.fd = open_readonly(path)

    def read(self, timeout):
        if not os.path.exists(self.path):
            raise PortGone("device node removed")
        try:
            r, _, _ = select.select([self.fd], [], [], timeout)
        except (OSError, ValueError) as e:
            raise PortGone(str(e))
        if not r:
            return b""
        try:
            b = os.read(self.fd, 4096)
        except BlockingIOError:
            return b""
        except OSError as e:
            raise PortGone(e.strerror or str(e))
        if not b:
            raise PortGone("end of file")
        return b

    def close(self):
        try:
            os.close(self.fd)
        except OSError:
            pass


class PosixPorts:
    """Ports by name pattern; USB identity from pyserial's enumeration (it never opens a port)."""

    def __init__(self, pattern):
        self.pattern = pattern
        self._info = {}

    def now(self):
        return time.monotonic()

    def sleep(self, s):
        time.sleep(s)

    def paths(self):
        ps = sorted(glob.glob(self.pattern))
        for gone in set(self._info) - set(ps):
            del self._info[gone]
        return ps

    def describe_all(self):
        from serial.tools import list_ports
        return [PortInfo(p.device, p.vid, p.pid, p.product or p.description or "", p.serial_number or "")
                for p in list_ports.comports()]

    def describe(self, path):
        if path not in self._info:
            for p in self.describe_all():
                if p.path == path:
                    self._info[path] = p
                    break
            else:
                return None
        return self._info[path]

    def open(self, path):
        return PosixReader(path)


# ---- recording ---------------------------------------------------------------------------------------------------

ANSI_RE = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")


@dataclass
class Session:
    console: PortInfo | None = None
    lines: list = field(default_factory=list)       # (t, text)
    events: list = field(default_factory=list)      # (t, text)
    ended: str = ""
    link: PortInfo | None = None
    gone_after: float | None = None


class LogWriter:
    def __init__(self, path):
        d = os.path.dirname(os.path.abspath(path))
        os.makedirs(d, exist_ok=True)
        self.f = open(path, "a", encoding="utf-8")

    def write(self, s):
        self.f.write(s + "\n")
        self.f.flush()

    def close(self):
        self.f.close()


def _consoles(ports, ignored, say):
    found = []
    for p in ports.paths():
        info = ports.describe(p)
        if info is not None and info.is_console():
            found.append(info)
        elif p not in ignored:
            ignored.add(p)
            say("  (ignoring %s: %s)" % (p, "not the chip's USB console" if info is None or info.vid is None
                                          else "%04x:%04x %s, not the chip's USB console" % (
                                              info.vid, info.pid, info.product)))
    return found


def record(ports, log, max_s=60.0, wait_s=300.0, grace_s=3.0, link_wait_s=10.0, say=print):
    """Wait for the console, record it into `log` (a LogWriter-like object), return a Session."""
    s = Session()
    ignored = set()
    t0 = ports.now()
    try:
        if _consoles(ports, ignored, say):
            say("A USB console is on the bus already (download mode or safe mode).")
            say("Unplug the keyboard now (or start it the way this step says).")
            while _consoles(ports, ignored, say):
                if ports.now() - t0 > wait_s:
                    s.ended = "the console already present did not go away within %d s" % wait_s
                    return s
                ports.sleep(POLL_S * 5)
            say("Gone.")
        say("Waiting for the keyboard's USB console to appear (up to %d s). Plug the keyboard in now." % wait_s)
        while True:
            c = _consoles(ports, ignored, say)
            if c:
                break
            if ports.now() - t0 > wait_s:
                s.ended = "no USB console appeared within %d s" % wait_s
                return s
            ports.sleep(POLL_S)
    except KeyboardInterrupt:
        s.ended = "stopped with Ctrl-C before the console appeared"
        return s
    s.console = c[0]
    ta = ports.now()
    stamp = datetime.datetime.now().isoformat(timespec="seconds")
    log.write("=== bootlog session %s: console %s ===" % (stamp, s.console.ident()))
    say("Console appeared: %s. Recording (read-only)..." % s.console.ident())

    reader, err = None, None
    while reader is None and ports.now() - ta < OPEN_RETRY_S:
        try:
            reader = ports.open(s.console.path)
        except OSError as e:
            err = e
            ports.sleep(POLL_S)
    if reader is None:
        s.ended = "could not open %s (%s); is another program using it?" % (s.console.path, err)
        log.write("=== ended: %s ===" % s.ended)
        return s

    buf = b""

    def emit(text, t):
        text = ANSI_RE.sub("", text.decode("utf-8", "replace")).rstrip("\r")
        s.lines.append((t, text))
        log.write("[%8.3f] %s" % (t, text))

    def event(text):
        t = ports.now() - ta
        s.events.append((t, text))
        log.write("=== %s ===" % text)
        say("  %s" % text)

    try:
        while True:
            now = ports.now()
            if now - ta >= max_s:
                s.ended = "recorded for --max %d s (the console was still there)" % max_s
                break
            try:
                chunk = reader.read(min(0.1, max(0.0, max_s - (now - ta))))
            except PortGone:
                reader.close()
                reader = None
                gone_at = ports.now()
                if s.gone_after is None:
                    s.gone_after = gone_at - ta
                event("console gone after %.2f s" % (gone_at - ta))
                while ports.now() - gone_at < grace_s:
                    ports.sleep(POLL_S)
                    back = [x for x in _consoles(ports, ignored, say) if x.path == s.console.path] or \
                        _consoles(ports, ignored, say)
                    if back:
                        try:
                            reader = ports.open(back[0].path)
                        except OSError:
                            continue
                        event("console back after %.2f s (%s)" % (ports.now() - gone_at, back[0].path))
                        break
                if reader is None:
                    s.ended = "the console went away"
                    break
                continue
            if chunk:
                t = ports.now() - ta
                buf += chunk
                while b"\n" in buf:
                    line, buf = buf.split(b"\n", 1)
                    emit(line, t)
    except KeyboardInterrupt:
        s.ended = "stopped with Ctrl-C"
    finally:
        if reader is not None:
            reader.close()
        if buf:
            emit(buf, ports.now() - ta)

    if s.gone_after is not None and s.ended == "the console went away":
        tw = ports.now()
        try:
            while ports.now() - tw < link_wait_s:
                links = [p for p in ports.describe_all() if p.is_link()]
                if links:
                    s.link = links[0]
                    break
                ports.sleep(0.25)
        except KeyboardInterrupt:
            pass
        log.write("=== link port: %s ===" % (s.link.ident() if s.link else "none within %d s" % link_wait_s))
    log.write("=== ended: %s ===" % s.ended)
    return s


# ---- parsing a recorded log --------------------------------------------------------------------------------------

LINE_RE = re.compile(r"^\[\s*(\d+\.\d+)\] ?(.*)$")
EVENT_RE = re.compile(r"^=== (.*) ===$")
LOGTAG_RE = re.compile(r"^[IWEDV] \((\d+)\) ([\w.]+): (.*)$")         # esp_log: level, ms since the reset, tag
# The firmware's own log formats come from hw_fwlog (checked against the C sources by tests/tools_hw/test_fwlog.py).
# The USB line can reach the link's 180-byte log capture cut short ("..."): then only its head is read.
USB_HEAD_RE = re.compile(r"^%s(\w+) \(.*?\) -> (.*?)(?:\.\.\.)?$" % re.escape(L.F("usb").fmt.split("%s")[0]))
# The SAFE MODE line's head (the format up to its first conversion), for a line cut short or worded differently
SAFE_HEAD_RE = re.compile(r"^%s([^)]*)\)" % re.escape(L.F("safe").fmt.split("%s")[0]))
ROM_RST_RE = re.compile(r"rst:0x([0-9a-fA-F]+) \(([^)]*)\)(?:,boot:0x([0-9a-fA-F]+) \(([^)]*)\))?")
# sm_reason_text() -> sm_reason_id(), for when only a safe-mode line (not the boot line) was captured
SAFE_TEXT_ID = ((L.T("why_requested"), "requested"), (L.T("why_finger"), "finger_held"),
                (L.T("why_panel"), "panel_removed"), (L.T("why_home"), "home_hold"), ("failed starts", "boot_loop"))
APP_RE = {
    "project": re.compile(r"Project name:\s+(\S+)"),
    "version": re.compile(r"App version:\s+(\S+)"),
    "compile": re.compile(r"Compile time:\s+(.+)$"),
    "elf": re.compile(r"ELF file SHA256:\s+([0-9a-fA-F]{8,})"),
    "idf": re.compile(r"ESP-IDF:\s+(\S+)"),
}
CRASH_MARKS = ("Guru Meditation", "abort() was called", "Backtrace:", "Task watchdog got triggered",
               "ESP_ERROR_CHECK failed", "assert failed", "Rebooting...", "panic'ed", "Stack smashing",
               "Interrupt wdt timeout")


@dataclass
class BootFacts:
    lines: list = field(default_factory=list)
    events: list = field(default_factory=list)
    console: str = ""
    boots: int = 0
    rom_resets: list = field(default_factory=list)       # names from "rst:0x.. (NAME)"
    download_mode: bool = False
    sm_boots: list = field(default_factory=list)         # dicts from the safemode "boot:" line
    sm_panel: dict | None = None                         # last "M-Panel at start-up" line
    safe_mode: str | None = None
    safe_screen: str | None = None                       # "up", "up (no touch)", "no display", ...
    lcd_id: str | None = None
    lcd_failed: bool = False
    display_up: bool = False
    pogo: int | None = None
    pogo_text: str = ""
    usb_switch_t: float | None = None
    usj_restored: bool = False
    touch_init_failed: bool = False
    sd: str | None = None
    build: str | None = None                             # "<16 hex>-<profile>" from m80fw's first line
    fw_version: str | None = None
    sm_panel_late: dict | None = None                    # the "M-Panel at confirmation" line (30 s)
    confirmed: str | None = None                         # the "boot confirmed (...)" line
    armed_now: int | None = None                         # "M-Panel trigger armed: panel_seen 0x.." (this boot)
    dropped: int = 0                                     # lines the device reported lost (link log drop markers)
    # m80fw 0.1.1 (docs/contracts/safemode "USB in safe mode", "Finger held")
    usb_starts: list = field(default_factory=list)      # dicts from "USB at start-up: ..." (one per start)
    usb_host: list = field(default_factory=list)         # ms from "USB: a host reset the console N ms after ..."
    escalated: bool = False                              # "USB: no host reset the console within ...: one full reset"
    record_lost: bool = False                            # cause 0x10 and no boot record: safe mode anyway
    safe_usb: list = field(default_factory=list)         # the safe-mode screen's USB line, as logged ("USB console: ...")
    flash_mode: bool = False                             # SAFE MODE (..., flash mode) / the flash-mode screen
    flash_screen: str | None = None                      # "up" / "up (no touch)" (the flash-mode screen)
    flash_button: int | None = None                      # 0.1.1: Flash mode tapped: ms the console was off the bus
    flash_attached: bool = False                         # ... and attached again
    flash_tapped: str | None = None                      # 0.2.0: Flash mode tapped (screen only): "a host has it" / ...
    # m80fw 0.2.0 (hw-fix2's safe mode)
    reprints: int = 0                                    # safe mode's start-up lines printed again (after a host reset)
    touch_trace: list = field(default_factory=list)      # parse_touch_trace() dicts, this start's
    usb_after_b: bool = False                            # "USB: this start follows layer (b): ..."
    home_hold: dict = field(default_factory=dict)        # armed / over / fired lines of trigger 5
    cut_ms: int | None = None                            # "boot: cut to Home at N ms": the home screen appears
    restarts: list = field(default_factory=list)         # "restart (...)": into safe mode / into flash mode ... / normal
    reboot_requested: list = field(default_factory=list)  # "reboot requested by host (mode X)"
    start_normally: bool = False
    leave_flash: bool = False
    home_ms: int | None = None                           # esp-log ms of the first "screen: home" (since the reset)
    ui_ready_ms: int | None = None
    app: dict = field(default_factory=dict)
    crash_lines: list = field(default_factory=list)
    error_lines: list = field(default_factory=list)
    gone_after: float | None = None
    link: str | None = None
    ended: str = ""


def _sample(txt):
    """'0xDF' -> ('stable', 0xDF, []); '- (unstable: 0xDF 0xDD 0xDF)' -> ('unstable', None, [..]); ..."""
    if txt.startswith("0x"):
        return "stable", int(txt, 16), []
    if "unstable" in txt:
        return "unstable", None, [int(x, 16) for x in re.findall(r"0x([0-9A-Fa-f]{2})", txt)]
    if "no LDO" in txt:
        return "no_power", None, []
    if "not sampled" in txt:
        return "not_sampled", None, []
    return "", None, []


def usb_start_facts(msg, t=0.0):
    """'USB at start-up: ...' (m80fw 0.1.1) -> a dict, or None. found: power_on | link_port | handed_back | released |
    usj_off; how: attached (with gap_ms) | untouched | released; layer: '-' (nothing to do), 'a' (the re-attach),
    'b' (this start follows the full-reset fallback)."""
    m = L.F("usb").match(msg) if not msg.rstrip().endswith("...") else None
    if m:                                      # 0.2.0's format; 0.1.1's one line (notes after the action) matches too
        found, ctrl, conf0, otg, dctl, otgc, action = m.groups()
        action, b, c = L.usb_action_notes(action)
        lb, fdl = L.T("usb_layer_b") if b else "", L.T("usb_fdl_cleared") if c else ""
        truncated = False
    else:
        mh = USB_HEAD_RE.match(msg.rstrip())
        if not mh:
            return None
        found, action = mh.groups()
        ctrl = conf0 = otg = dctl = otgc = None
        lb = L.T("usb_layer_b") if L.T("usb_layer_b") in msg else ""
        fdl = L.T("usb_fdl_cleared") if L.T("usb_fdl_cleared") in msg else ""
        action = action.split(";")[0]
        truncated = True
    how, gap = L.parse_usb_action(action)
    if truncated and how == action:            # the action itself was cut: its head still says what was done
        head = L.F("usb_attached").fmt.split("%u")[0].rstrip()
        how = "attached" if action.startswith(head) else next(
            (k for k in (L.T("usb_released"), L.T("usb_untouched")) if action.startswith(k)), action)
    layer = "b" if lb else "a" if how in ("attached", "released") else "-"
    return dict(found=found, usb_ctrl=int(ctrl) if ctrl else None, usj_conf0=conf0, otg_clock=otg, otg_dctl=dctl,
                otg_conf=otgc, action=action, how=how, gap_ms=gap, layer_b=bool(lb), fdl_cleared=bool(fdl),
                layer=layer, truncated=truncated, t=t)


def parse_lines(lines, events=()):
    f = BootFacts(lines=list(lines), events=list(events))
    banners = app_starts = 0
    in_reprint = False
    for t, raw in f.lines:
        text = ANSI_RE.sub("", raw)
        m = LOGTAG_RE.match(text)
        esp_ms, tag, msg = (int(m.group(1)), m.group(2), m.group(3)) if m else (None, "", text)
        if text.startswith("ESP-ROM:"):
            banners += 1
        mr = ROM_RST_RE.search(text)
        if mr and not m:
            f.rom_resets.append(mr.group(2))
            if mr.group(4) and "DOWNLOAD" in mr.group(4).upper():
                f.download_mode = True
        if "waiting for download" in text:
            f.download_mode = True
        if any(k in text for k in CRASH_MARKS):
            f.crash_lines.append(text)
        if text.startswith("E ("):
            f.error_lines.append(text)
        if tag == "safemode":
            mb = L.F("boot").match(msg)
            if mb:
                g = mb.groups()
                prev = f.sm_boots[-1] if f.sm_boots else None
                # 0.2.0's safe mode prints its start-up lines once more after the host reset the console (the first
                # print went while it was off the bus): the same line, later on the same clock, no start between
                reprint = (prev is not None and prev["msg"] == msg and esp_ms is not None and prev["esp_ms"] is not None
                           and esp_ms > prev["esp_ms"] and (banners, app_starts) == prev["starts"])
                if reprint:
                    f.reprints += 1
                    in_reprint = True
                else:
                    in_reprint = False
                    f.touch_trace = []
                    f.sm_boots.append(dict(reset=g[0], record=g[1], failed=int(g[2]), bypassed=bool(g[3]),
                                           decision=g[4], pogo=int(g[5], 16), panel_ms=int(g[6]), touch=g[7],
                                           touch_ms=int(g[8]), timing=L.parse_touch_suffix(g[9]), t=t, msg=msg,
                                           esp_ms=esp_ms, starts=(banners, app_starts)))
            tt = L.parse_touch_trace(msg)
            if tt and not in_reprint:
                f.touch_trace.append(tt)
            ma2 = L.F("usb_also").match(msg)
            if ma2 and f.usb_starts and not in_reprint:
                f.usb_starts[-1]["layer_b"] = f.usb_starts[-1]["layer_b"] or L.T("usb_layer_b").lstrip("; ") in msg
                f.usb_starts[-1]["fdl_cleared"] = (f.usb_starts[-1]["fdl_cleared"] or
                                                   L.T("usb_fdl_cleared").lstrip("; ") in msg)
                if f.usb_starts[-1]["layer_b"]:
                    f.usb_starts[-1]["layer"] = "b"
            if L.F("usb_after_b").match(msg):
                f.usb_after_b = True
            for key in ("home_armed", "home_over", "home_fired"):
                mh2 = L.F(key).match(msg)
                if mh2:
                    f.home_hold[key[5:]] = mh2.groups()
            mp = L.F("panel").match(msg)
            if mp and mp.group(1) == L.T("at_start_up"):
                st, val, raws = _sample(mp.group(2))
                f.sm_panel = dict(early_state=st, early=val, raws=raws,
                                  seen=None if mp.group(4) == "-" else int(mp.group(4), 16),
                                  armed=mp.group(5) == "yes", t=t)
            elif mp:
                st, val, raws = _sample(mp.group(2))
                lst, lval, _ = _sample(mp.group(3))
                f.sm_panel_late = dict(early_state=st, early=val, raws=raws, late_state=lst, late=lval,
                                       seen=None if mp.group(4) == "-" else int(mp.group(4), 16),
                                       armed=mp.group(5) == "yes", t=t)
            if L.F("confirmed").match(msg):
                f.confirmed = msg
            mm = L.F("armed").match(msg)
            if mm:
                f.armed_now = int(mm.group(1), 16)
            ms = L.F("safe").match(msg) or L.LEGACY_010["safe"].match(msg) or SAFE_HEAD_RE.match(msg)
            if ms:
                f.safe_mode = "".join(x for x in ms.groups() if x)
                if L.T("safe_flash_suffix") in f.safe_mode:
                    f.flash_mode = True
            mw = L.F("safe_wait").match(msg)
            if mw:
                f.safe_mode = mw.group(1)
                if L.T("safe_flash_suffix").lstrip(", ") in mw.group(1):
                    f.flash_mode = True
            mu = L.F("screen_up").match(msg)
            m0 = L.LEGACY_010["screen_up"].match(msg)
            if mu and mu.group(1) == L.T("screen_flash"):
                f.flash_mode = True
                f.flash_screen = "up (no touch)" if mu.group(2) else "up"
            elif (mu and mu.group(1) == L.T("screen_safe")) or m0:
                f.safe_screen = "up (no touch)" if (mu or m0).groups()[-1] else "up"
            elif msg == L.T("flash_screen_up"):
                f.flash_mode = True
                f.flash_screen = f.flash_screen or "up"
            elif "safe mode: no display" in msg or "did not come up" in msg:
                f.safe_screen = "no display"
            elif "safe mode: no touch" in msg:
                f.safe_screen = "no touch"
            if L.LEGACY_010["usj_restored"].match(msg):
                f.usj_restored = True
            us = usb_start_facts(msg, t)
            if us and not in_reprint:
                f.usb_starts.append(us)
            mh = L.F("usb_host").match(msg)
            if mh:
                f.usb_host.append(int(mh.group(1)))
            if L.F("usb_escalate").match(msg):
                f.escalated = True
            if L.F("record_lost").match(msg):
                f.record_lost = True
            ml = L.F("safe_usb").match(msg)
            if ml:
                f.safe_usb.append(ml.group(1))
            mf = L.LEGACY_011["flash_button"].match(msg)
            if mf:
                f.flash_button = int(mf.group(1))
            if msg == L.LEGACY_011_TEXTS["flash_attached"][0]:
                f.flash_attached = True
            mf2 = L.F("flash_button").match(msg)
            if mf2:
                f.flash_tapped = mf2.group(1)
            mr2 = L.F("restart").match(msg)
            if mr2:
                f.restarts.append(mr2.group(1))
            if L.F("start_normally").match(msg):
                f.start_normally = True
            if msg == L.T("leave_flash"):
                f.leave_flash = True
        if tag == "svc.control":
            mq = L.F("reboot_requested").match(msg)
            if mq:
                f.reboot_requested.append(mq.group(1))
        if tag == "boot":
            mc = L.F("boot_cut").match(msg)
            if mc and f.cut_ms is None:
                f.cut_ms = int(mc.group(1))
        if tag == "ui":
            msc = L.F("screen").match(msg)
            if msc and msc.group(1) == "home" and f.home_ms is None:
                f.home_ms = esp_ms
            if L.F("ui_ready").match(msg) and f.ui_ready_ms is None:
                f.ui_ready_ms = esp_ms
        ml = L.F("lcd_id").match(text)
        if ml:
            f.lcd_id = " ".join(x.upper() for x in ml.groups())
        if "read ID failed" in text:
            f.lcd_failed = True
        if L.F("display_up").match(msg):
            f.display_up = True
        mg = L.F("pogo").match(msg)
        if mg:
            f.pogo, f.pogo_text = int(mg.group(1), 16), mg.group(2)
        if tag == "m80fw":
            mv = L.F("version").match(msg)
            if mv:
                f.fw_version, f.build = mv.group(1), mv.group(2)
        if tag == "logfwd":
            md = L.F("dropped").match(msg)
            if md:
                f.dropped += int(md.group(1))
        if msg == L.T("usb_switch"):
            f.usb_switch_t = t
        if "touch init failed" in text:
            f.touch_init_failed = True
        if tag == "board.sd":
            f.sd = msg
        for k, rx in APP_RE.items():
            if tag == "app_init":
                ma = rx.search(msg)
                if ma:
                    f.app[k] = ma.group(1).strip()
                    if k == "project":
                        app_starts += 1
    f.boots = max(banners, len(f.rom_resets), len(f.sm_boots), app_starts)
    for t, ev in f.events:
        mg = re.match(r"console gone after ([\d.]+) s", ev)
        if mg and f.gone_after is None:
            f.gone_after = float(mg.group(1))
        if ev.startswith("link port: "):
            v = ev[len("link port: "):]
            f.link = None if v.startswith("none") else v
        if ev.startswith("ended: "):
            f.ended = ev[len("ended: "):]
        if ev.startswith("bootlog session"):
            f.console = ev.split("console ", 1)[-1]
    return f


def parse_log_file(path):
    """The last session of a log written by record() (lines after the last '=== bootlog session' header)."""
    lines, events = [], []
    for raw in open(path, encoding="utf-8", errors="replace"):
        raw = raw.rstrip("\n")
        me = EVENT_RE.match(raw)
        if me and me.group(1).startswith("bootlog session"):
            lines, events = [], [(0.0, me.group(1))]
            continue
        if me:                    # (the verdict table appended after a session matches neither pattern)
            events.append((0.0, me.group(1)))
            continue
        ml = LINE_RE.match(raw)
        if ml:
            lines.append((float(ml.group(1)), ml.group(2)))
    return parse_lines(lines, events)


def panel_facts(f):
    """hw_report.PanelFacts from the start-up log: early/seen/armed from the safemode line, the later read from
    main.c's 'pogo contacts' line (taken seconds later with LDO 4 long on: the vendor's conditions)."""
    p = R.PanelFacts()
    if f.sm_panel:
        p.early_state, p.early, p.early_raws = f.sm_panel["early_state"], f.sm_panel["early"], f.sm_panel["raws"]
        p.seen, p.seen_known, p.armed = f.sm_panel["seen"], True, f.sm_panel["armed"]
        p.armed_source = "start-up log: before this boot's 30 s arming"
    if f.pogo is not None:
        p.late, p.late_source = f.pogo, "'pogo contacts' line"
    return p


# ---- verdicts ----------------------------------------------------------------------------------------------------

def restart_verdict(f):
    """--restart: the recording follows a software restart (ctl.sh reboot ...). m80fw 0.1.1 takes the connector back
    from the link port at every deliberate restart: the console is off the bus for about a second, then appears and
    carries the restart's start-up lines (about 2-3 s after the command). m80fw 0.1.0 never did."""
    n = len(f.lines)
    if f.console in ("", "-"):
        return Verdict(WARN, "console after the restart", "did not appear (%s)" % (f.ended or "?"),
                       "No USB console appeared after the software restart. m80fw 0.1.1 hands the connector back to "
                       "the console at every restart (about 1 s off the bus, then the console for the start-up "
                       "lines); 0.1.0 never did. So the re-attach (USB layer a) did not reach this Mac.",
                       "Go on; report it. tools/hw/catch.sh at power-on does not depend on it.")
    if n == 0:
        return Verdict(NOTE, "console after the restart", "appeared, 0 lines",
                       "The console came back after the restart (m80fw 0.1.1's re-attach worked). Its start-up lines "
                       "were printed before this Mac could open it; the link forwards a copy (m80d's log).",
                       "Report it.")
    return Verdict(OK, "console after the restart", "appeared, %d line(s)" % n,
                   "The restart handed the connector back to the console and this Mac enumerated it (m80fw 0.1.1).")


def usb_verdicts(f, source):
    """0.1.1's USB facts: the connector at start-up, which layer acted, when a host reset (enumerated) the console,
    layer (b) being decided, the safe-mode screen's USB line, flash mode and its button."""
    vs = []
    u = f.usb_starts[-1] if f.usb_starts else None
    if u:
        vs.append(R.usb_start_verdict(u, source))
    layer = "b" if any(x["layer_b"] for x in f.usb_starts) else (u["layer"] if u else None)
    lv = R.usb_layer_verdict(layer, source, f.escalated)
    if lv:
        vs.append(lv)
    elif f.escalated:
        vs.append(Verdict(NOTE, "USB layer that acted", "b decided (%s)" % source,
                          "No host reset the console within %d ms: safe mode restarts once through the RTC watchdog "
                          "(the full-reset fallback)." % L.const("SM_USB_HOST_WAIT_MS"), "Report it."))
    if f.usb_host:
        vs.append(Verdict(OK, "USB host", "reset the console %s ms after it was attached" % ", then ".join(
            str(x) for x in f.usb_host), "This Mac enumerated the console the firmware put on the bus."))
    if f.record_lost:
        vs.append(Verdict(NOTE, "boot record", "lost after an RTC-watchdog reset",
                          "Safe mode anyway (the contract's rule for a lost record after the full reset).", "Report it."))
    if f.safe_usb:
        last = f.safe_usb[-1]
        k = L.usb_line_kind(last)
        v = Verdict(OK, "safe-mode USB line", last, "What the safe-mode screen's grey line says.")
        if k is None:
            v.level, v.meaning, v.action = WARN, "Not a line the tools know.", "Send this output."
        elif not k[2]:
            v.level = WARN
            v.meaning = "No host has enumerated the console (yet): the flashing tool cannot reach it now."
            v.action = "Wait 10 seconds (the full-reset fallback may follow), then look again; report it."
        elif k[0] == "full":
            v.level, v.meaning = NOTE, "On the bus after the full-reset fallback (USB layer b)."
        if len(f.safe_usb) > 1:
            v.lines = list(f.safe_usb)
        vs.append(v)
    if f.flash_mode:
        scr = f.flash_screen
        vs.append(Verdict(OK if scr else NOTE, "flash mode", "screen %s" % (
            "up with the '%s' button" % L.T("btn_leave") if scr == "up" else
            "up without the button (no touch)" if scr else "not seen"),
            "Flash mode: the console stays on the bus for the flashing tool, which resets the chip into the "
            "downloader itself."))
    if f.flash_button is not None:                         # m80fw 0.1.1's button: the console off the bus and back
        vs.append(Verdict(OK if f.flash_attached else NOTE, "Flash mode button", "the console off the bus for %d ms%s" % (
            f.flash_button, ", then attached again" if f.flash_attached else ", not seen attached again"),
            "The safe-mode screen's Flash mode button: flash mode in place, no restart."))
    if f.flash_tapped is not None:                         # 0.2.0: the screen only, the console as it was
        ok = f.flash_tapped == L.T("flash_host_yes")
        vs.append(Verdict(OK if ok else WARN, "Flash mode button", "the flash-mode screen; console unchanged (%s)" %
                          f.flash_tapped, "The safe-mode screen's Flash mode button: the flash-mode screen in place, no "
                          "restart and no USB change." + ("" if ok else " No host had the console when it was tapped: "
                                                          "the flashing tool cannot reach the chip yet."),
                          "" if ok else "Wait 10 seconds and look at the grey line; report it."))
    if f.usb_after_b:
        vs.append(Verdict(NOTE, "start after layer b", "this start follows the full-reset fallback",
                          "The previous start attached the console and no host reset it within %d ms, so it restarted "
                          "through the RTC watchdog (m80fw's designed fallback, not a fault)." %
                          L.const("SM_USB_HOST_WAIT_MS"), "Report it."))
    return vs


def touch_trace_verdict(f):
    """0.2.0: the finger check's raw reads ("touch trace" lines): when the touch chip first answered and first reported,
    and how often it gave no answer -- the numbers the hardware lane asks for."""
    if not f.touch_trace:
        return None
    first = f.touch_trace[0]
    entries = [e for t in f.touch_trace for e in t["entries"]]
    last = f.touch_trace[-1]
    acks = [ms for ms, e in entries if e is not None]
    ids = [ms for ms, e in entries if e is not None and e[1] != "00/00/00"]
    since = "the reset" if first["kind"] == "reset" else "the check's start (not reset)"
    val = "%d reads, %d no answer; first answer %s, first id %s (ms after %s)" % (
        last["reads"], last["nacks"], "%d ms" % acks[0] if acks else "none", "%d ms" % ids[0] if ids else "none", since)
    return Verdict(NOTE, "touch trace", val, "The finger check's reads of the touch chip, as m80fw logged them.",
                   "Report it (the firmware lane reads these).")


def home_hold_verdict(f, expect=None):
    """0.2.0: trigger 5 on the normal start's home screen -- armed when Home appeared, then fired or the window over."""
    h = f.home_hold
    if not h:
        return None
    if "fired" in h:
        held, down, moved = h["fired"]
        v = Verdict(OK if expect == "home_hold" else NOTE, "home hold", "fired: held %s ms, down %s ms after Home "
                    "appeared, moved %s px" % (held, down, moved), "A finger held still on Home for 3 s in its first "
                    "10 s: safe mode (home_hold) follows.")
        if expect != "home_hold":
            v.action = "Tap Start normally if nobody meant it."
        return v
    if "over" in h:
        presses, longest, last = h["over"]
        return Verdict(OK if expect != "home_hold" else WARN, "home hold", "window over, no hold (%s presses, longest "
                       "%s ms, last %s)" % (presses, longest, last), "Home's 10 s window passed without a 3 s hold.",
                       "" if expect != "home_hold" else "Hold a finger still on Home for 3 s within 10 s of it "
                       "appearing; report this line.")
    return Verdict(OK, "home hold", "armed", "Home appeared; the 10 s window for a 3 s hold started.")


def startup_verdict(f):
    """How long the start took until the home screen, by the chip's own clock (esp_log ms since its reset). 0.2.0: the
    start-up screen's cut to Home (its "screen: home" line comes earlier, while Home is built under the start-up
    screen)."""
    if f.cut_ms is not None:
        b = f.sm_boots[-1] if f.sm_boots else None
        extra = "; touch check %d ms" % b["touch_ms"] if b else ""
        return Verdict(OK, "start-up time", "home screen (the cut) %d ms after the reset%s" % (f.cut_ms, extra),
                       "Report it.")
    if f.home_ms is None:
        return None
    b = f.sm_boots[-1] if f.sm_boots else None
    extra = ""
    if b:
        extra = "; touch check %d ms" % b["touch_ms"]
    if f.gone_after is not None:
        extra += "; console on the bus %.2f s" % f.gone_after
    return Verdict(OK, "start-up time", "home screen %d ms after the reset%s" % (f.home_ms, extra),
                   "Report it (m80fw 0.1.1's finger window adds about a second to a start).")


def verdicts(f, expect=None, image_desc=None, restart=False):
    vs = []
    add = vs.append
    n = len(f.lines)
    cap = Verdict(OK, "recording", "%d line(s) from %s; %s" % (n, f.console or "?", f.ended or "?"))
    if f.console in ("", "-") and f.ended.startswith("the console already present"):
        cap.level = WARN
        cap.meaning = "The keyboard was not unplugged, so no new start was recorded."
        cap.action = "Run the step again and unplug the keyboard when bootlog asks for it."
    elif f.console in ("", "-"):
        cap.level = WARN
        cap.meaning = "No USB console appeared, so nothing was recorded."
        cap.action = ("Check the cable (direct port, no hub) and the step's instructions. If the screen stays "
                      "dark: tools/hw/catch.sh reaches the ROM downloader at power-up (docs/FIRST-FLASH.md 7.1 f).")
        if expect and expect != "none" and not f.ended.startswith("stopped"):
            cap.level = STOP
            cap.meaning = ("No USB console appeared although this test expects safe mode, which must keep it on "
                           "the bus: the way back is not proven.")
            cap.action = "Do not go on. Leave the keyboard plugged in and send this output."
    elif n == 0:
        cap.level = UNKNOWN
        cap.meaning = ("Nothing was received. The console may have closed before it could be opened "
                       "(a normal boot moves USB to the link port within seconds). Not a failure by itself.")
    else:
        cap.meaning = "Lines printed before the console was opened are missing; 'not seen' is not a failure."
    add(cap)
    if restart:
        add(restart_verdict(f))
    if f.boots > 1:
        reasons = [b["reset"] for b in f.sm_boots] or [R.rom_reset_kind(x) for x in f.rom_resets]
        v = Verdict(NOTE, "restarts while recording", "%d start(s): %s" % (f.boots, ", ".join(reasons) or "?"))
        if reasons and all(r in ("usb", "poweron", "sw") for r in reasons):
            v.meaning = ("Opening the console can restart the chip once on some computers (reason usb). "
                         "Harmless.")
        else:
            v.level = WARN
            v.meaning = "The keyboard restarted on its own while recording."
            v.action = "Send this log."
        add(v)
    if f.build:
        add(build_verdict(f.build, "start-up log", image_desc))
    if f.app:
        v = Verdict(OK, "running firmware", "%s %s, built %s, ELF %s" % (
            f.app.get("project", "?"), f.app.get("version", "?"), f.app.get("compile", "?"), f.app.get("elf", "?")))
        if image_desc is not None and f.app.get("elf"):
            if image_desc.elf_sha256.startswith(f.app["elf"].lower()):
                v.meaning = "The same build as the image preflight checked."
            else:
                v.level = STOP
                v.meaning = "A different build is running than the image you checked."
                v.action = "Send this log."
        add(v)
    last = f.sm_boots[-1] if f.sm_boots else None
    layer_b = any(u["layer_b"] for u in f.usb_starts)
    if last:
        add(R.reset_verdict(last["reset"], "start-up log", layer_b))
        fs = Verdict(OK, "earlier failed starts", "%d (record %s%s)" % (
            last["failed"], last["record"], ", checks skipped" if last["bypassed"] else ""))
        if last["failed"] == 0:
            fs.meaning = "No earlier start was left unfinished."
        else:
            fs.level = NOTE if last["reset"] in ("usb", "sw") else WARN
            fs.meaning = ("%d earlier start(s) ended before 30 s of healthy running%s. Safe mode follows after 3."
                          % (last["failed"], " (here: cut short by opening the console)" if last["reset"] == "usb"
                             else ""))
            if fs.level == WARN:
                fs.action = "Send this log."
        add(fs)
        add(R.decision_verdict(last["decision"], "start-up log", expect))
        add(R.touch_verdict(last["touch"], last["touch_ms"], "start-up log", last["timing"]))
        tr = R.touch_report_verdict(last["timing"], last["touch"], "start-up log")
        if tr:
            add(tr)
    else:
        if f.rom_resets:
            add(R.reset_verdict(R.rom_reset_kind(f.rom_resets[-1]), "ROM banner", layer_b))
        inferred = next((rid for txt, rid in SAFE_TEXT_ID if f.safe_mode and txt in f.safe_mode), None)
        if inferred:
            add(R.decision_verdict(inferred, "safe-mode line", expect))
        elif expect:
            add(R.decision_verdict(None, "start-up log", expect))
        else:
            add(Verdict(UNKNOWN, "safe-mode boot line", "not seen",
                        "Printed in the first second; often missed. dbg.safemode (firstboot-check) has the same "
                        "facts."))
    if f.safe_mode is not None:
        v = Verdict(NOTE, "safe mode", f.safe_mode, "Safe mode: USB stays on the console for the flashing tool.")
        if f.safe_screen:
            v.value += "; screen %s" % f.safe_screen
            if f.safe_screen != "up":
                v.level = WARN
                v.meaning += " The screen or its touch did not come up: the buttons may not work."
                v.action = "Use the flashing tool path (info.sh / restore-stock.sh), which does not need them."
        add(v)
    vs.extend(usb_verdicts(f, "start-up log"))
    for v in (touch_trace_verdict(f), home_hold_verdict(f, expect)):
        if v:
            add(v)
    vs.extend(R.panel_verdicts(panel_facts(f), "start-up log"))
    lcd = Verdict(OK, "LCD ID", f.lcd_id or "not seen")
    if f.lcd_failed:
        lcd.level = STOP
        lcd.meaning = "The display did not answer its ID read: the display start failed."
        lcd.action = "Send this log."
    elif f.lcd_id is None:
        lcd.level = UNKNOWN
        lcd.meaning = "Not seen (maybe printed before the console was open)."
    else:
        lcd.meaning = "The display answered (report the value)."
    add(lcd)
    if f.display_up:
        add(Verdict(OK, "display start", "ST7701 up", "Display initialised."))
    if f.pogo is not None:
        add(Verdict(OK if f.pogo_text == "M-Panel present" else NOTE, "pogo contacts line",
                    "%s (%s)" % (R.hx(f.pogo), f.pogo_text),
                    "" if f.pogo_text == "M-Panel present" else "Reads 'no panel' although it is fitted. Report."))
    else:
        add(Verdict(UNKNOWN, "pogo contacts line", "not seen"))
    if f.touch_init_failed:
        add(Verdict(WARN, "touch driver", "init failed", "Touch will not respond in normal use.", "Send this log."))
    if f.usj_restored:
        add(Verdict(NOTE, "USB routing", "restored at start-up",
                    "The previous run had moved USB to the link port and then restarted; m80fw put it back."))
    if f.safe_mode is None and not f.download_mode:
        if f.usb_switch_t is not None:
            add(Verdict(OK, "USB switch to the link port", "after %.1f s" % f.usb_switch_t,
                        "The console goes away now and the link port appears."))
        else:
            add(Verdict(UNKNOWN, "USB switch to the link port", "not seen"))
        if f.gone_after is not None:
            if f.link:
                add(Verdict(OK, "link port", f.link, "m80fw's USB link port appeared (it was not opened)."))
            else:
                add(Verdict(WARN, "link port", "did not appear", "The USB link port did not show up.",
                            "Check the screen; send this log."))
    st = startup_verdict(f)
    if st:
        add(st)
    if f.download_mode:
        add(Verdict(NOTE, "ROM download mode", "reached",
                    "The chip is waiting for the flashing tool (esptool) on this port."))
    if f.error_lines:
        add(Verdict(NOTE, "error lines", "%d" % len(f.error_lines), "Report them.", lines=f.error_lines))
    if f.crash_lines:
        add(Verdict(STOP, "crash", "%d line(s)" % len(f.crash_lines),
                    "The firmware crashed. It retries; after 3 failed starts it enters safe mode by itself.",
                    R.REFLASH_REF[0].upper() + R.REFLASH_REF[1:] + ".", lines=f.crash_lines))
    return vs


def build_verdict(build, source, image_desc=None):
    """The build the keyboard reported ("<16 hex>-<profile>") against the image that was flashed, if known."""
    import hw_espimage
    v = Verdict(OK, "build id", "%s (%s)" % (build, source))
    parts = hw_espimage.split_build(build)
    want = hw_espimage.build_id(image_desc)
    if parts is None:
        v.level, v.meaning = WARN, "Not a build id the tools understand."
        v.action = "Send this output."
    elif parts[1] == "test":
        v.level = STOP
        v.meaning = "The crash-injection TEST build is running. It must never be on the keyboard."
        v.action = ("Flash the hw image over it (tools/hw/update.sh, or tools/hw/first-flash.sh --update), or get "
                    "back to stock: %s." % R.RESTORE_REF)
    elif want is not None and parts[0] != want:
        v.level = STOP
        v.meaning = "A different build runs than the image you checked (%s)." % want
        v.action = "Send this output."
    elif want is not None:
        v.meaning = "The image you checked and flashed is the one running."
        if parts[1] != "hw":
            v.level, v.meaning = WARN, v.meaning + " Its profile is %s, not hw." % parts[1]
            v.action = "Send this output."
    else:
        v.level = NOTE
        v.meaning = "No image to compare it with (--image)."
        v.action = "Report it."
    return v


def _image_desc(path):
    if not path:
        return None
    import hw_espimage
    try:
        return hw_espimage.parse_app_image(open(path, "rb").read()).desc
    except (OSError, hw_espimage.ImageError):
        return None


def main(argv=None, ports=None, out=print):
    ap = argparse.ArgumentParser(description="Record the keyboard's start-up log (read-only) and judge it.")
    ap.add_argument("args", nargs="+", metavar="'PORT_GLOB' OUT.log | --parse LOG")
    ap.add_argument("--parse", action="store_true", help="only print the verdicts for an existing log")
    ap.add_argument("--max", type=float, default=60.0, help="stop recording after this many seconds (default 60)")
    ap.add_argument("--wait", type=float, default=None, help="how long to wait for the console (default 300; "
                                                             "with --restart 30)")
    ap.add_argument("--expect", default=None, help="safe-mode reason this step should produce "
                                                   "(requested, finger_held)")
    ap.add_argument("--image", default=None, help="the image you flashed: compare the running build with it")
    ap.add_argument("--restart", action="store_true", help="the recording follows a software restart (ctl.sh "
                    "reboot ...): m80fw 0.1.1 puts the console back on the bus, so its absence is a WARN")
    a = ap.parse_args(argv)
    if a.parse:
        if len(a.args) != 1:
            ap.error("--parse takes one log file")
        f = parse_log_file(a.args[0])
        lv = R.render("bootlog verdicts: %s" % a.args[0], verdicts(f, a.expect, _image_desc(a.image), a.restart), out)
        return EXIT_STOP if lv == STOP else 0
    if len(a.args) != 2:
        ap.error("expected 'PORT_GLOB' OUT.log -- put the port pattern in single quotes: '/dev/cu.usbmodem*'")
    pattern, path = a.args
    wait = a.wait if a.wait is not None else (RESTART_WAIT_S if a.restart else 300.0)
    log = LogWriter(path)
    try:
        s = record(ports or PosixPorts(pattern), log, max_s=a.max, wait_s=wait, say=out)
        f = parse_lines(s.lines, [(0.0, "bootlog session x: console %s" % (s.console.ident() if s.console else "-"))]
                        + s.events + ([(0.0, "link port: %s" % (s.link.ident() if s.link else "none"))]
                                      if s.gone_after is not None and s.ended == "the console went away" else [])
                        + [(0.0, "ended: %s" % s.ended)])
        table = []

        def both(line):
            out(line)
            table.append(line)
        lv = R.render("bootlog verdicts: %s" % path, verdicts(f, a.expect, _image_desc(a.image), a.restart), both)
        for line in table:
            log.write(line)
    finally:
        log.close()
    out("Log: %s" % path)
    return EXIT_STOP if lv == STOP else 0


if __name__ == "__main__":
    sys.exit(main())
