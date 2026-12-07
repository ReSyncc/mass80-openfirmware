"""bootlog: read-only start-up log capture from the USB-Serial-JTAG console, and its verdicts
(tools/hw/hw_bootlog.py). Capture runs against a fake port object on a virtual clock; the real POSIX reader is
exercised on a pseudo-terminal (never a serial port)."""
import os
import re
import select
import termios

import pytest

import hw_bootlog as B
import hw_espimage as espimage
from conftest import build_image

HW = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "tools", "hw"))
CONSOLE = B.PortInfo("/dev/cu.usbmodem1401", 0x303A, 0x1001, "USB JTAG/serial debug unit")
LINK = B.PortInfo("/dev/cu.usbmodemM80A0B1C2D4E5F6", 0x303A, 0x4001, "MASS80 Screen (m80fw)")
KEYB = B.PortInfo("/dev/cu.usbmodem9999", 0x4D57, 0x0001, "keyboard")

FIRST_BOOT = """\
I (912) app_init: Application information:
I (915) app_init: Project name:     m80fw
I (919) app_init: App version:      0.1.0
I (923) app_init: Compile time:     Nov 13 2026 22:47:56
I (928) app_init: ELF file SHA256:  3585de60c...
I (933) app_init: ESP-IDF:          v5.5.1
I (1012) safemode: boot: reset poweron, record new, failed starts 0 -> none (M-Panel 0xDF, 41 ms; touch no_finger, 21 ms)
I (1013) safemode: M-Panel at start-up: early 0xDF, late - (not sampled), seen -, armed no
I (1300) st7701_mipi: LCD ID: 00 00 00
I (1450) board.lcd: ST7701 480x480 up (46 vendor init commands)
I (2100) m80fw: pogo contacts: 0xDF (M-Panel present)
W (2300) board.sd: no SD card mounted (ESP_ERR_TIMEOUT)
I (2500) board.usb: USB_OTG11 -> FSLS PHY 0 (GPIO24/25), USB-Serial-JTAG pads off
"""


# ---- a fake port world on a virtual clock -----------------------------------------------------------------------

class FakeReader:
    """Only read() and close() exist: anything else (a write, a line-control call) fails the test."""

    def __init__(self, world, info):
        self.world, self.info, self.closed = world, info, False

    def read(self, timeout):
        w = self.world
        if self.closed:
            raise AssertionError("read after close")
        if w.read_raises:
            raise w.read_raises
        nxt = w.next_event_time()
        w.t = min(w.t + timeout, nxt) if nxt is not None else w.t + timeout
        w.apply()
        if self.info.path not in w.present or w.present[self.info.path] is not self.info:
            raise B.PortGone("gone")
        out = b"".join(d for t, p, d in w.data if p == self.info.path and t <= w.t)
        w.data = [x for x in w.data if not (x[1] == self.info.path and x[0] <= w.t)]
        return out

    def close(self):
        self.closed = True

    def __getattr__(self, name):
        raise AssertionError("bootlog used %r on the port" % name)


class FakeWorld:
    def __init__(self, timeline, initially=()):
        self.t = 0.0
        self.timeline = sorted(timeline, key=lambda e: e[0])
        self.present = {p.path: p for p in initially}
        self.data = []
        self.opened = []
        self.read_raises = None
        self.open_error = None

    def next_event_time(self):
        ts = [e[0] for e in self.timeline if e[0] > self.t] + [t for t, _, _ in self.data if t > self.t]
        return min(ts) if ts else None

    def apply(self):
        while self.timeline and self.timeline[0][0] <= self.t:
            t, what, arg = self.timeline.pop(0)
            if what == "appear":
                self.present[arg.path] = arg
            elif what == "gone":
                self.present.pop(arg.path, None)
            elif what == "data":
                path, payload = arg
                self.data.append((t, path, payload))

    # the PosixPorts interface
    def now(self):
        return self.t

    def sleep(self, s):
        self.t += s
        self.apply()

    def paths(self):
        self.apply()
        return sorted(self.present)

    def describe(self, path):
        return self.present.get(path)

    def describe_all(self):
        self.apply()
        return list(self.present.values())

    def open(self, path):
        if self.open_error:
            raise self.open_error
        self.opened.append(path)
        return FakeReader(self, self.present[path])


def boot_timeline(start=1.0, text=FIRST_BOOT, gone_after=2.8, link_after=3.5, console=CONSOLE):
    ev = [(start, "appear", console)]
    for i, line in enumerate(text.splitlines(True)):
        ev.append((start + 0.05 + 0.1 * i, "data", (console.path, line.encode())))
    if gone_after is not None:
        ev.append((start + gone_after, "gone", console))
    if link_after is not None:
        ev.append((start + link_after, "appear", LINK))
    return ev


class MemLog:
    def __init__(self):
        self.lines = []

    def write(self, s):
        self.lines.append(s)


def run_record(world, **kw):
    log, said = MemLog(), []
    s = B.record(world, log, say=said.append, **kw)
    return s, log, said


# ---- capture ----------------------------------------------------------------------------------------------------

def test_normal_boot_recorded_until_console_goes(tmp_path):
    w = FakeWorld(boot_timeline(), initially=[KEYB])
    s, log, said = run_record(w)
    assert w.opened == [CONSOLE.path]                     # only the console, once; never the link or keyboard
    assert s.ended == "the console went away"
    assert [t for t, _ in s.lines] == sorted(t for t, _ in s.lines)
    assert any("pogo contacts: 0xDF" in x for _, x in s.lines)
    assert len(s.lines) == len(FIRST_BOOT.splitlines())
    assert abs(s.gone_after - 2.8) < 0.15
    assert s.link is not None and s.link.path == LINK.path
    assert log.lines[0].startswith("=== bootlog session") and "303a:1001" in log.lines[0]
    assert re.match(r"^\[\s*0\.\d{3}\] I \(912\) app_init", log.lines[1])
    assert any(x.startswith("=== console gone after") for x in log.lines)
    assert log.lines[-2].startswith("=== link port: /dev/cu.usbmodemM80")
    assert any("ignoring /dev/cu.usbmodem9999" in x for x in said)


def test_console_present_at_start_is_not_recorded_until_replug():
    first = B.PortInfo(CONSOLE.path, 0x303A, 0x1001, "USB JTAG/serial debug unit")      # download mode
    w = FakeWorld([(2.0, "gone", first)] + boot_timeline(start=5.0), initially=[first])
    s, log, said = run_record(w)
    assert any("on the bus already" in x for x in said)
    assert w.opened == [CONSOLE.path] and s.console is not first and s.console is CONSOLE
    assert s.lines and s.lines[0][0] < 0.2                # timestamps start at the new appearance


def test_never_opens_non_console_ports():
    w = FakeWorld([(0.5, "appear", LINK), (1.0, "appear", KEYB)])
    s, log, said = run_record(w, wait_s=3)
    assert w.opened == [] and s.console is None
    assert "no USB console appeared" in s.ended


def test_safe_mode_console_stays_until_max():
    safe = "W (1100) safemode: SAFE MODE (finger held): USB-Serial-JTAG stays on the connector\n"
    w = FakeWorld(boot_timeline(text=safe, gone_after=None, link_after=None))
    s, log, said = run_record(w, max_s=20)
    assert s.ended.startswith("recorded for --max 20 s")
    assert s.link is None and not any("link port" in x for x in log.lines)
    assert 19.5 <= w.t - 1.0 <= 21


def test_console_back_within_grace_is_same_session():
    again = B.PortInfo(CONSOLE.path, 0x303A, 0x1001, "USB JTAG/serial debug unit")
    tl = boot_timeline(text="I (1) x: one\n", gone_after=1.0, link_after=None)
    tl += [(2.5, "appear", again), (2.7, "data", (CONSOLE.path, b"I (2) x: two\n")), (4.0, "gone", again)]
    w = FakeWorld(tl)
    s, log, said = run_record(w)
    assert [x for _, x in s.lines] == ["I (1) x: one", "I (2) x: two"]
    assert any(e.startswith("console back after") for _, e in s.events)
    assert w.opened == [CONSOLE.path, CONSOLE.path]


def test_partial_last_line_and_ansi_are_kept_clean():
    tl = boot_timeline(text="\x1b[0;32mI (5) m80fw: pogo contacts: 0xDF (M-Panel present)\x1b[0m\r\nI (6) tail",
                       gone_after=1.0, link_after=None)
    s, log, said = run_record(FakeWorld(tl))
    assert [x for _, x in s.lines] == ["I (5) m80fw: pogo contacts: 0xDF (M-Panel present)", "I (6) tail"]


def test_ctrl_c_keeps_what_was_recorded():
    w = FakeWorld(boot_timeline(gone_after=None, link_after=None))
    real_read = FakeReader.read
    calls = {"n": 0}

    def read(self, timeout):
        calls["n"] += 1
        if calls["n"] > 30:
            raise KeyboardInterrupt
        return real_read(self, timeout)
    FakeReader.read = read
    try:
        s, log, said = run_record(w)
    finally:
        FakeReader.read = real_read
    assert s.ended == "stopped with Ctrl-C" and s.lines


def test_open_failure_reported():
    w = FakeWorld(boot_timeline())
    w.open_error = OSError(16, "Resource busy")
    s, log, said = run_record(w)
    assert "could not open" in s.ended and s.lines == []


# ---- parsing and verdicts ---------------------------------------------------------------------------------------

def facts(text, events=None):
    lines = [(0.1 * i, ln) for i, ln in enumerate(text.splitlines())]
    ev = events if events is not None else [
        (0.0, "bootlog session x: console " + CONSOLE.ident()), (0.0, "console gone after 2.80 s"),
        (0.0, "link port: " + LINK.ident()), (0.0, "ended: the console went away")]
    return B.parse_lines(lines, ev)


def levels(vs):
    return {v.name: v.level for v in vs}


def find(vs, name):
    return next(v for v in vs if v.name == name)


def test_first_boot_verdicts():
    f = facts(FIRST_BOOT)
    assert f.sm_boots[0]["touch"] == "no_finger" and f.sm_boots[0]["touch_ms"] == 21
    assert f.sm_panel["early_state"] == "stable" and f.sm_panel["early"] == 0xDF and f.sm_panel["armed"] is False
    assert f.lcd_id == "00 00 00" and f.pogo == 0xDF and f.usb_switch_t is not None and f.boots == 1
    vs = B.verdicts(f)
    lv = levels(vs)
    assert lv["reset reason"] == "OK" and lv["safe-mode decision"] == "OK" and lv["touch at start-up"] == "OK"
    assert lv["M-Panel contacts"] == "OK" and lv["LCD ID"] == "OK" and lv["link port"] == "OK"
    assert lv["M-Panel trigger armed"] == "NOTE" and "arms 30 s" in find(vs, "M-Panel trigger armed").meaning
    assert "STOP" not in lv.values() and "WARN" not in lv.values()


def test_second_boot_shows_armed():
    text = FIRST_BOOT.replace("seen -, armed no", "seen 0xDF, armed yes")
    vs = B.verdicts(facts(text))
    assert find(vs, "M-Panel trigger armed").level == "OK"


@pytest.mark.parametrize("early,pogo,level,needle", [
    ("- (unstable: 0xDF 0xDD 0xDF)", "0xDF", "WARN", "dbg.safemode_panel"),
    ("0xDF", "0xFF", "WARN", "settle time is too short"),
    ("0xFF", "0xFF", "NOTE", "never arms"),
    ("- (no LDO 4)", "0xDF", "WARN", "LDO channel 4"),
    ("0xEF", "0xEF", "NOTE", "not the expected dark-panel id"),
])
def test_panel_rules(early, pogo, level, needle):
    text = FIRST_BOOT.replace("early 0xDF,", "early %s," % early).replace(
        "pogo contacts: 0xDF (M-Panel present)", "pogo contacts: %s (%s)" % (
            pogo, "M-Panel not detected" if pogo == "0xFF" else "M-Panel present"))
    v = find(B.verdicts(facts(text)), "M-Panel contacts")
    assert v.level == level and needle in (v.meaning + v.action)


def test_touch_no_controller_warns():
    text = FIRST_BOOT.replace("touch no_finger, 21 ms", "touch no_controller, 104 ms")
    v = find(B.verdicts(facts(text)), "touch at start-up")
    assert v.level == "WARN" and "finger-hold" in v.meaning and "reboot --mode safe" in v.action


def test_crash_is_stop():
    text = FIRST_BOOT + "Guru Meditation Error: Core  0 panic'ed (Load access fault)\nRebooting...\n"
    vs = B.verdicts(facts(text))
    assert find(vs, "crash").level == "STOP" and len(find(vs, "crash").lines) == 2


def test_lcd_read_failure_is_stop():
    text = FIRST_BOOT.replace("I (1300) st7701_mipi: LCD ID: 00 00 00",
                              "E (1300) st7701_mipi: panel_st7701_init(225): read ID failed")
    vs = B.verdicts(facts(text))
    assert find(vs, "LCD ID").level == "STOP" and find(vs, "error lines").level == "NOTE"


def test_finger_hold_safe_mode_expected():
    text = """\
I (1012) safemode: boot: reset poweron, record new, failed starts 0 -> finger_held (M-Panel 0xDF, 41 ms; touch held, 1523 ms)
I (1013) safemode: M-Panel at start-up: early 0xDF, late - (not sampled), seen 0xDF, armed yes
W (1014) safemode: SAFE MODE (finger held): USB-Serial-JTAG stays on the connector, no SD / link / NVS. Flash with the flashing tool now, or use the screen: Start normally / Flash mode
I (2200) safemode: safe mode screen up
"""
    ev = [(0.0, "bootlog session x: console c"), (0.0, "ended: recorded for --max 20 s (the console was still there)")]
    vs = B.verdicts(facts(text, ev), expect="finger_held")
    lv = levels(vs)
    assert lv["safe-mode decision"] == "OK" and lv["safe mode"] == "NOTE" and lv["touch at start-up"] == "NOTE"
    assert "link port" not in lv and "USB switch to the link port" not in lv
    vs = B.verdicts(facts(text.replace("-> finger_held", "-> none"), ev), expect="finger_held")
    assert find(vs, "safe-mode decision").level == "WARN"


def test_usb_reset_by_console_open_is_harmless():
    second = FIRST_BOOT.replace("reset poweron, record new, failed starts 0", "reset usb, record kept, failed starts 1")
    text = "I (1012) safemode: boot: reset poweron, record new, failed starts 0 -> none (M-Panel 0xDF, 41 ms; " \
           "touch no_finger, 21 ms)\nESP-ROM:esp32p4-eco2-20240710\nrst:0x15 (USB_UART_CHIP_RESET),boot:0x30f " \
           "(SPI_FAST_FLASH_BOOT)\n" + second
    vs = B.verdicts(facts(text))
    assert find(vs, "restarts while recording").level == "NOTE"
    assert find(vs, "reset reason").level == "NOTE" and find(vs, "earlier failed starts").level == "NOTE"


def test_unexpected_restart_warns():
    text = FIRST_BOOT + FIRST_BOOT.replace("reset poweron", "reset task_wdt")
    vs = B.verdicts(facts(text))
    assert find(vs, "restarts while recording").level == "WARN" and find(vs, "reset reason").level == "STOP"


def test_download_mode_seen():
    text = "ESP-ROM:esp32p4-eco2-20240710\nrst:0xc (SW_CPU_RESET),boot:0x0 (DOWNLOAD(USB/UART0))\nwaiting for download\n"
    ev = [(0.0, "bootlog session x: console c"), (0.0, "ended: recorded for --max 20 s (the console was still there)")]
    vs = B.verdicts(facts(text, ev))
    assert find(vs, "ROM download mode").level == "NOTE" and "link port" not in levels(vs)


def test_missing_link_port_warns():
    ev = [(0.0, "bootlog session x: console c"), (0.0, "console gone after 2.80 s"),
          (0.0, "link port: none within 10 s"), (0.0, "ended: the console went away")]
    assert find(B.verdicts(facts(FIRST_BOOT, ev)), "link port").level == "WARN"


def test_nothing_received_is_not_a_failure():
    vs = B.verdicts(facts(""))
    assert find(vs, "recording").level == "??" and "STOP" not in levels(vs).values()


def test_no_console_at_all_warns():
    ev = [(0.0, "bootlog session x: console -"), (0.0, "ended: no USB console appeared within 300 s")]
    assert find(B.verdicts(facts("", ev)), "recording").level == "WARN"


def test_no_console_in_a_safe_mode_test_is_stop():
    ev = [(0.0, "bootlog session x: console -"), (0.0, "ended: no USB console appeared within 300 s")]
    v = find(B.verdicts(facts("", ev), expect="requested"), "recording")
    assert v.level == "STOP" and "way back is not proven" in v.meaning


def test_not_unplugged_is_explained():
    ev = [(0.0, "bootlog session x: console -"),
          (0.0, "ended: the console already present did not go away within 300 s")]
    v = find(B.verdicts(facts("", ev), expect="requested"), "recording")
    assert v.level == "WARN" and "not unplugged" in v.meaning


SAFE_ENDED = [(0.0, "bootlog session x: console c"),
              (0.0, "ended: recorded for --max 25 s (the console was still there)")]


@pytest.mark.parametrize("line,expect,level", [
    ("I (11200) safemode: safe mode (requested): waiting for the flashing tool or a button", "requested", "OK"),
    ("I (11200) safemode: safe mode (finger held): waiting for the flashing tool or a button", "finger_held", "OK"),
    ("I (11200) safemode: safe mode (requested): waiting for the flashing tool or a button", "finger_held", "WARN"),
    ("I (11200) safemode: safe mode (3 failed starts): waiting for the flashing tool or a button", None, "STOP"),
])
def test_decision_inferred_from_the_repeating_safe_mode_line(line, expect, level):
    vs = B.verdicts(facts(line + "\n", SAFE_ENDED), expect=expect)
    assert find(vs, "safe-mode decision").level == level
    assert find(vs, "safe mode").level == "NOTE"


def test_expected_safe_mode_not_seen_says_trust_the_screen():
    vs = B.verdicts(facts("I (2) x: something\n", SAFE_ENDED), expect="requested")
    v = find(vs, "safe-mode decision")
    assert v.level == "??" and "SAFE MODE" in v.meaning


def test_unexpected_safe_mode_warns():
    text = FIRST_BOOT.replace("-> none", "-> finger_held").replace("touch no_finger, 21 ms", "touch held, 1520 ms")
    assert find(B.verdicts(facts(text)), "safe-mode decision").level == "WARN"


def test_image_identity_compare():
    good = espimage.parse_app_image(build_image(elf_sha256=bytes.fromhex("3585de60c" + "0" * 55))).desc
    bad = espimage.parse_app_image(build_image(elf_sha256=b"\x01" * 32)).desc
    assert find(B.verdicts(facts(FIRST_BOOT), image_desc=good), "running firmware").level == "OK"
    assert find(B.verdicts(facts(FIRST_BOOT), image_desc=bad), "running firmware").level == "STOP"


# ---- the command line, end to end on the fake world -------------------------------------------------------------

def test_main_records_appends_and_reparses(tmp_path):
    log = tmp_path / "logs" / "boot1.log"
    out = []
    rc = B.main(["/dev/cu.usbmodem*", str(log)], ports=FakeWorld(boot_timeline()), out=out.append)
    assert rc == 0
    text = log.read_text()
    assert text.startswith("=== bootlog session") and "RESULT: SAFE TO CONTINUE." in text
    assert "RESULT: SAFE TO CONTINUE." in out
    # a second session is appended, never overwriting the first
    rc = B.main(["/dev/cu.usbmodem*", str(log)], ports=FakeWorld(boot_timeline(
        text=FIRST_BOOT.replace("seen -, armed no", "seen 0xDF, armed yes"))), out=[].append)
    text = log.read_text()
    assert text.count("=== bootlog session") == 2
    # --parse judges the last session only (the appended verdict tables are ignored)
    out2 = []
    assert B.main(["--parse", str(log)], out=out2.append) == 0
    assert any("M-Panel trigger armed: yes" in x for x in out2)
    f = B.parse_log_file(str(log))
    assert len(f.lines) == len(FIRST_BOOT.splitlines()) and f.link and f.gone_after


def test_main_rejects_an_unquoted_glob(tmp_path, capsys):
    with pytest.raises(SystemExit):
        B.main(["/dev/cu.usbmodem1401", "/dev/cu.usbmodem1402", str(tmp_path / "x.log")], ports=FakeWorld([]))
    assert "single quotes" in capsys.readouterr().err


def test_main_stop_exit_code(tmp_path):
    crash = FIRST_BOOT + "abort() was called at PC 0x4ff0 on core 0\n"
    rc = B.main(["/dev/cu.usbmodem*", str(tmp_path / "c.log")], ports=FakeWorld(boot_timeline(text=crash)),
                out=[].append)
    assert rc == B.EXIT_STOP


# ---- the real reader, on a pseudo-terminal ----------------------------------------------------------------------

def test_posix_reader_is_read_only_raw_and_silent():
    m, s = os.openpty()
    path = os.ttyname(s)
    try:
        r = B.PosixReader(path)
        os.close(s)
        a = termios.tcgetattr(r.fd)
        assert not a[3] & (termios.ECHO | termios.ICANON | termios.ISIG | termios.IEXTEN)
        assert not a[0] & (termios.IXON | termios.IXOFF)
        assert not a[2] & termios.HUPCL and a[2] & termios.CLOCAL
        with pytest.raises(OSError):
            os.write(r.fd, b"x")                       # opened read-only: writing is impossible
        os.write(m, b"I (1) safemode: hello\r\nsecond\n")
        got = b""
        for _ in range(50):
            got += r.read(0.05)
            if got.count(b"\n") >= 2:
                break
        assert got == b"I (1) safemode: hello\r\nsecond\n"
        rd, _, _ = select.select([m], [], [], 0.3)
        assert rd == [], "the reader echoed or sent something back"
        os.close(m)
        m = None
        with pytest.raises(B.PortGone):
            for _ in range(50):
                r.read(0.05)
        r.close()
    finally:
        if m is not None:
            os.close(m)


def test_raw_attrs_keeps_speed_unless_hangup():
    a = [0xFFFF, 0xFFFF, termios.HUPCL | termios.CS8, 0xFFFF, termios.B9600, termios.B0, [b"\0"] * termios.NCCS]
    r = B.raw_attrs(a, termios)
    assert r[4] == termios.B9600 and r[5] == termios.B115200
    assert r[6][termios.VMIN] == 1 and r[6][termios.VTIME] == 0


def test_source_never_drives_the_port():
    src = open(os.path.join(HW, "hw_bootlog.py")).read()
    for bad in ("TIOCM", "TIOCSDTR", "TIOCCDTR", "TIOCEXCL", "setDTR", "setRTS", ".dtr", ".rts", "serial.Serial",
                "os.write", "O_RDWR", "O_WRONLY", "tcsendbreak", "tcflush", "ioctl", "import esptool", "subprocess"):
        assert bad not in src, bad
    assert "os.O_RDONLY" in src


# ---- ports.sh (enumeration only) ---------------------------------------------------------------------------------

def test_ports_marks_console_and_link():
    import hw_ports
    out = []
    hw_ports.main(ports=[LINK, CONSOLE, KEYB, B.PortInfo("/dev/cu.Bluetooth-Incoming-Port", None, None)],
                  out=out.append)
    text = "\n".join(out)
    assert "usbmodem1401" in text and "use this as PORT" in text and "never pass it to the esptool" in text
    assert out[-1] == "PORT=/dev/cu.usbmodem1401"
    out = []
    hw_ports.main(ports=[LINK], out=out.append)
    assert out[-1].startswith("No USB console")
    out = []
    hw_ports.main(ports=[CONSOLE, B.PortInfo("/dev/cu.usbmodem2", 0x303A, 0x1001)], out=out.append)
    assert out[-1].startswith("More than one USB console")


def test_ports_source_never_opens():
    src = open(os.path.join(HW, "hw_ports.py")).read()
    assert ".open(" not in src and "os.open" not in src and "serial.Serial" not in src
