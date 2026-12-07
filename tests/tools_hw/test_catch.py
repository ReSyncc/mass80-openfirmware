"""catch.sh / hw_catch.py: wait for the chip's USB-Serial-JTAG console at power-on and reset the chip into the ROM
downloader before m80fw switches the USB connector away (docs/FIRST-FLASH.md 7.1 f).

Everything runs on a fake clock: a fake port world (enumeration only, driven by the clock), a fake console link (the
esptool layer), and a fake pgrep. Nothing opens a serial port or starts esptool. One test drives the REAL
USB-Serial-JTAG reset sequence and the real reopen guard against a tiny fake pyserial port (still no device)."""
import os
import sys

import pytest

HW = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "tools", "hw"))
sys.path.insert(0, HW)

import hw_catch as K  # noqa: E402
from hw_esptool_wrapper import (CONSOLE_VID_PID, LINK_VID_PID, ConsoleAttempt, OpenOnce,  # noqa: E402
                                PortIdentity, ReopenRefused, port_problem)

NAME = "/dev/cu.usbmodem21401"           # the owner's unit: the console and the link port share this name
KB_NAME = "/dev/cu.usbmodem21403"
CONSOLE = PortIdentity(NAME, 0x303A, 0x1001, "USB JTAG/serial debug unit")
LINK = PortIdentity(NAME, 0x303A, 0x4001, "MASS80 Screen (m80fw)")
MATRIX = PortIdentity(KB_NAME, 0x4D57, 0x0080, "Mass 80")


# ---- a fake port world on a fake clock ------------------------------------------------------------------------------

class World:
    """Enumeration on a fake clock. Events (t, ports) are applied as the clock passes them; the link child can also
    install the downloader console when the reset lands (notify_reset), which cancels m80fw's USB switch."""

    def __init__(self, start_ports=()):
        self.t = 0.0
        self.ports = list(start_ports)
        self.events = []                 # (t, ports_list)
        self.switch_event = None         # the m80fw USB switch, cancelled if the reset lands first
        self.reset_landed = False
        self.download_ports = [CONSOLE]  # what the bus shows once the chip is in the downloader (overridable)

    # -- scheduling ---------------------------------------------------------------------------------------------------
    def at(self, t, ports):
        self.events.append((t, list(ports)))
        self.events.sort(key=lambda e: e[0])
        return self

    def switch_at(self, t, ports):
        self.switch_event = (t, list(ports))
        return self

    # -- the clock the catcher drives ---------------------------------------------------------------------------------
    def _apply(self):
        while self.events and self.events[0][0] <= self.t:
            _, ports = self.events.pop(0)
            self.ports = ports
        if self.switch_event and self.switch_event[0] <= self.t and not self.reset_landed:
            self.ports = self.switch_event[1]
            self.switch_event = None

    def now(self):
        return self.t

    def sleep(self, s):
        self.t += s
        self._apply()

    def list_ports(self):
        self._apply()
        return list(self.ports)

    # -- used by FakeLink ---------------------------------------------------------------------------------------------
    def console_present(self):
        self._apply()
        return any(p.vid_pid() == CONSOLE_VID_PID for p in self.ports)

    def notify_reset(self):
        self.reset_landed = True
        self.switch_event = None
        self.ports = list(self.download_ports)


# ---- a fake console link (the esptool layer) ------------------------------------------------------------------------

class FakeLink:
    """esptool's connect, faked on the world's clock. open_cost then, 0.2 s later (two 0.1 s settle waits, as in
    esp_pylib.serial_reset.usb_jtag_bootloader_reset), the reset state (DTR off, RTS on) is applied; if the console is
    gone before then, the writes 'fail' and no reset is sent (m80fw won the race)."""

    def __init__(self, world, open_cost=0.03, reset_delay=0.20, post_cost=0.10, sync_ok=True):
        self.world = world
        self.open_cost, self.reset_delay, self.post_cost, self.sync_ok = open_cost, reset_delay, post_cost, sync_ok
        self.prepared = False
        self.connects = []

    def prepare(self):
        self.prepared = True
        return "fake-5.6.0"

    def connect(self, path, reset=True):
        assert self.prepared, "prepare() must run before the wait, not inside the window"
        self.connects.append((path, reset))
        a = ConsoleAttempt(path, reset)
        w = self.world
        w.sleep(self.open_cost)
        if not w.console_present():
            a.error = "SerialException: device disconnected before it could be opened"
            a.t_done = w.now()
            return a
        a.opened, a.t_open = True, w.now()
        a.lines.append((w.now(), True, False))          # first toggle: RTS off (esptool's Idle)
        w.sleep(self.reset_delay)
        if not w.console_present():
            a.error = "FatalError: Serial data stream stopped: the console went away during the reset"
            a.t_done = w.now()
            return a
        a.t_reset = w.now()
        a.lines.append((w.now(), False, True))          # the reset state: DTR off, RTS on
        w.notify_reset()
        w.sleep(self.post_cost)
        if self.sync_ok and w.console_present():
            a.ok, a.chip, a.mac = True, "ESP32-P4 (revision v1.3)", "a0:b1:c2:d4:e5:f6"
        else:
            a.error = a.error or "FatalError: Failed to connect to ESP32-P4: no serial data received"
        a.t_done = w.now()
        return a


def pgrep_none():
    return (False, "")


def pgrep_running():
    return (True, "4242 m80d")


def run(world, link=None, pgrep=pgrep_none, **kw):
    out = []
    link = link if link is not None else FakeLink(world)
    c = K.Catcher(ports=world, link=link, pgrep=pgrep, out=out.append, **kw)
    rc = c.run()
    return rc, "\n".join(out), c


# ---- scenarios ------------------------------------------------------------------------------------------------------

def boot_then_catch(window, start_ports=(MATRIX,), appear_at=0.4, rename=False):
    """The keyboard is unplugged, then plugged in: the console appears at `appear_at` and (if no reset lands) m80fw
    switches USB to the link port `window` seconds later."""
    w = World(start_ports=start_ports)
    w.at(0.15, [])                                   # the owner unplugs
    w.at(appear_at, [CONSOLE, MATRIX])               # plug-in: ROM console on the bus
    w.switch_at(appear_at + window, [LINK, MATRIX])  # m80fw moves USB to the link port (same name)
    if rename:
        w.download_ports = [PortIdentity("/dev/cu.usbmodem21402", 0x303A, 0x1001, "USB JTAG/serial debug unit"),
                            MATRIX]
    else:
        w.download_ports = [CONSOLE, MATRIX]
    return w


def test_happy_path_catches_and_prints_port():
    w = boot_then_catch(window=1.1)
    rc, out, c = run(w)
    assert rc == K.EXIT_OK, out
    assert "Caught it" in out and "ESP32-P4 (revision v1.3)" in out
    assert out.rstrip().splitlines()[-1] == "PORT=%s" % NAME
    assert "tools/hw/info.sh $PORT" in out
    assert c.link.connects == [(NAME, True)]


@pytest.mark.parametrize("window", [1.1, 0.5, 0.3])
def test_console_present_long_enough_wins(window):
    w = boot_then_catch(window=window)
    rc, out, c = run(w)
    assert rc == K.EXIT_OK, (window, out)
    assert "PORT=%s" % NAME in out


def test_console_present_only_0_1_s_loses_the_race():
    w = boot_then_catch(window=0.1)
    rc, out, c = run(w)
    assert rc == K.EXIT_FAILED, out
    assert "m80fw won the race" in out and "Nothing was changed" in out
    assert c.link.connects == [(NAME, True)]           # the reset was attempted, but the console was gone first


def test_latency_from_port_exists_to_reset_is_well_under_the_window():
    w = boot_then_catch(window=1.1)
    rc, out, c = run(w)
    assert rc == K.EXIT_OK
    # detection delay (<= one poll) + open + the first two settle waits
    assert c.latency is not None and c.latency <= K.POLL_S + 0.05
    assert c.reset_latency is not None and c.reset_latency < 0.3       # the design budget
    assert "reset sent" in out


def test_port_renames_across_the_reset_is_followed():
    w = boot_then_catch(window=1.1, rename=True)
    rc, out, c = run(w)
    assert rc == K.EXIT_OK, out
    assert out.rstrip().splitlines()[-1] == "PORT=/dev/cu.usbmodem21402"


def test_already_in_download_mode_refuses_and_names_next_command():
    w = World(start_ports=[CONSOLE, MATRIX])
    rc, out, c = run(w)
    assert rc == K.EXIT_REFUSED, out
    assert "already" in out and "tools/hw/info.sh $PORT" in out
    assert out.rstrip().splitlines()[-1] == "PORT=%s" % NAME
    assert c.link.connects == [] and not c.link.prepared   # nothing opened; esptool not even prepared


def test_two_consoles_refuses():
    other = PortIdentity("/dev/cu.usbmodem999", 0x303A, 0x1001, "x")
    rc, out, c = run(World(start_ports=[CONSOLE, other]))
    assert rc == K.EXIT_REFUSED and "More than one USB console" in out


def test_m80d_running_refuses_before_anything():
    w = boot_then_catch(window=1.1)
    rc, out, c = run(w, pgrep=pgrep_running)
    assert rc == K.EXIT_REFUSED, out
    assert "m80d is running" in out and "link port" in out
    assert c.link.connects == [] and not c.link.prepared


def test_never_appears_times_out_and_does_nothing():
    w = World(start_ports=[MATRIX])
    w.at(0.15, [])                                     # unplugged, then never comes back
    rc, out, c = run(w, plug_timeout=2.0)
    assert rc == K.EXIT_FAILED, out
    assert "never appeared" in out and "untouched" in out
    assert c.link.connects == []


def test_sync_failure_after_the_reset_is_reported_as_maybe_either():
    w = boot_then_catch(window=1.1)
    rc, out, c = run(w, link=FakeLink(w, sync_ok=False))
    assert rc == K.EXIT_FAILED, out
    assert "did not answer the downloader's sync" in out
    assert "may now be sitting in the downloader" in out and "unplug and plug in" in out


def test_waits_for_unplug_when_link_port_is_present():
    w = World(start_ports=[LINK, MATRIX])              # m80fw running: link port on the bus
    w.at(0.3, [])                                      # the owner unplugs
    w.at(0.6, [CONSOLE, MATRIX])
    w.switch_at(0.6 + 1.1, [LINK, MATRIX])
    rc, out, c = run(w)
    assert rc == K.EXIT_OK, out
    assert "Unplug the keyboard now" in out and "Gone." in out


def test_unplug_timeout_gives_up_without_touching_anything():
    w = World(start_ports=[LINK, MATRIX])              # never unplugged
    rc, out, c = run(w, unplug_timeout=1.0)
    assert rc == K.EXIT_FAILED
    assert "still on the bus" in out and c.link.connects == []


# ---- Ctrl-C ---------------------------------------------------------------------------------------------------------

class CtrlCInWait(World):
    def sleep(self, s):
        super().sleep(s)
        if self.console_present():                     # interrupt just as the console is about to be caught
            raise KeyboardInterrupt


def test_ctrl_c_during_the_wait_leaves_nothing_behind():
    w = CtrlCInWait(start_ports=[MATRIX])
    w.at(0.15, [])
    w.at(0.3, [CONSOLE, MATRIX])
    link = FakeLink(w)
    rc, out, c = run(w, link=link)
    assert rc == K.EXIT_INTERRUPTED, out
    assert "Nothing was done to the keyboard" in out
    assert link.connects == []                         # never reached the reset


class CtrlCLink(FakeLink):
    def connect(self, path, reset=True):
        raise KeyboardInterrupt


def test_ctrl_c_during_the_reset_leaves_nothing_behind():
    w = boot_then_catch(window=1.1)
    rc, out, c = run(w, link=CtrlCLink(w))
    assert rc == K.EXIT_INTERRUPTED, out
    assert "Nothing was done to the keyboard" in out


# ---- the real reset sequence + the reopen guard (no device, no esptool) ---------------------------------------------

class FakeSerial:
    """The sliver of pyserial that esp_pylib.serial_reset.usb_jtag_bootloader_reset and OpenOnce touch: DTR/RTS state,
    open/close, is_open. Never a real port."""
    def __init__(self, *a, **k):
        self.port = None
        self.is_open = False
        self._dtr_state = True
        self._rts_state = True
        self.opens = 0

    def open(self):
        self.opens += 1
        self.is_open = True

    def close(self):
        self.is_open = False

    def setDTR(self, v):
        self._dtr_state = bool(v)
        self._update_dtr_state()

    def setRTS(self, v):
        self._rts_state = bool(v)
        self._update_rts_state()

    @property
    def dtr(self):
        return self._dtr_state

    def _update_dtr_state(self):
        pass

    def _update_rts_state(self):
        pass


def test_real_usb_jtag_reset_sequence_marks_the_reset_state(monkeypatch):
    import esp_pylib.serial_reset as sr
    monkeypatch.setattr(sr.time, "sleep", lambda s: None)       # the sequence's own settle waits (no real wait)
    PortCls = type("P", (OpenOnce, FakeSerial), {})
    p = PortCls()
    p.port = NAME
    p.open()
    sr.usb_jtag_bootloader_reset(p, settle_delay=0.0)
    assert p.line_log, "the sequence toggled no control lines"
    # the reset state esptool drives the USB-Serial-JTAG hardware with: DTR deasserted (False), RTS asserted (True)
    assert any(dtr is False and rts is True for _, dtr, rts in p.line_log)


def test_real_consolelink_prepare_imports_esptool_and_opens_nothing():
    """prepare() does the slow work (import esptool, build the port object) before the wait. It must open no port and
    enumerate nothing (both would be a real device operation)."""
    from hw_esptool_wrapper import ConsoleLink
    cl = ConsoleLink()
    version = cl.prepare()
    assert version.startswith("5.")                     # the venv's esptool
    assert OpenOnce in cl.port_class.__mro__             # a reopen of the console would be refused at connect time
    assert cl._spare is not None and cl._spare.is_open is False and cl._spare.port is None


def test_openonce_refuses_a_second_open():
    PortCls = type("P", (OpenOnce, FakeSerial), {})
    p = PortCls()
    p.port = NAME
    p.open()
    with pytest.raises(ReopenRefused):
        p.open()                                                 # esptool's retry would reopen by name: refused


# ---- the shared port guard ------------------------------------------------------------------------------------------

def test_port_problem_accepts_the_console_and_rejects_the_rest():
    assert port_problem(NAME, CONSOLE) is None
    msg = port_problem(NAME, LINK)
    assert msg and "link port" in msg and "tools/hw/catch.sh" in msg
    assert port_problem(KB_NAME, MATRIX) and "catch.sh" not in port_problem(KB_NAME, MATRIX)
    assert "not listed" in port_problem(NAME, None)


# ---- hw_catch structural guards (its own exemption, as narrow as the guide's) ---------------------------------------

def test_catch_has_no_write_path_and_reaches_esptool_only_through_the_wrapper():
    import re
    src = open(os.path.join(HW, "hw_catch.py"), encoding="utf-8").read()
    for bad in ("write-flash", "write_flash", "erase", "espefuse", "burn", "import serial", "termios", "os.open(",
                "serial_for_url", "usb_jtag", "setDTR", "setRTS"):
        hits = [ln for ln in src.splitlines() if bad in ln and "never" not in ln.lower()]
        assert not hits, (bad, hits)
    # esptool is reached only through hw_esptool_wrapper (ConsoleLink); hw_catch never imports it itself
    assert "import esptool" not in src and "from esptool" not in src
    # the only child process is pgrep -lx m80d (step 1.2's check), and it is run in exactly one place
    assert src.count("subprocess.run(") == 1 and "os.system" not in src and "shell=True" not in src
    assert re.findall(r'subprocess\.run\((\[[^\]]*\])', src) == ['["pgrep", "-lx", "m80d"]']
    assert "import subprocess" in src and src.count("import subprocess") == 1


def test_catch_connect_passes_reset_and_never_a_write():
    """The link is driven only with connect(..., reset=...): no flash/erase/eFuse method is ever called."""
    w = boot_then_catch(window=1.1)

    class RecordingLink(FakeLink):
        def __init__(self, world):
            super().__init__(world)
            self.calls = []

        def __getattribute__(self, name):
            if name in ("write_flash", "_write_flash", "erase", "read_flash", "run_stub"):
                raise AssertionError("catch used %r on the link" % name)
            return object.__getattribute__(self, name)

    rc, out, c = run(w, link=RecordingLink(w))
    assert rc == K.EXIT_OK
    assert c.link.connects == [(NAME, True)]
