"""The single place that talks to a device: a thin wrapper around the esptool 5.x CLI, and (ConsoleLink, for
catch.sh only) esptool's own connect run in this process.

Tests substitute a fake that subclasses `EspToolBase` (so the write guard and the port guard are shared). The only
write path is `EspToolBase.write_flash`, which refuses any range outside the `allowed_writes` the caller declared.
There is deliberately no erase, eFuse, or header-rewriting method.

Port guard: esptool is only ever started on the chip's USB-Serial-JTAG console (303a:1001), identified by VID:PID at
that moment (`EspToolBase.require_console`). Never by name alone: on this keyboard the console's name
(/dev/cu.usbmodem21401) is reused a second later by m80fw's link port (303a:4001).
"""
import os
import re
import shlex
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass, field

CONSOLE_VID_PID = (0x303A, 0x1001)    # the chip's USB-Serial-JTAG ("USB JTAG/serial debug unit")
LINK_VID_PID = (0x303A, 0x4001)       # the keyboard's TinyUSB CDC link port (m80fw; the stock firmware's CDC too)


class EspToolError(Exception):
    pass


class WriteRefused(EspToolError):
    pass


class PortRefused(EspToolError):
    """The port is not the chip's USB-Serial-JTAG console: esptool is not started on it. Nothing was sent."""


@dataclass
class PortIdentity:
    path: str
    vid: int | None
    pid: int | None
    product: str = ""

    def vid_pid(self):
        return (self.vid, self.pid)


def list_port_identities():
    """Every serial port pyserial enumerates, with its USB identity. Enumeration only: no port is opened."""
    from serial.tools import list_ports
    return [PortIdentity(p.device, p.vid, p.pid, getattr(p, "description", None) or getattr(p, "product", None) or "")
            for p in list_ports.comports()]


def port_problem(port, ident):
    """None if `port` is the chip's USB-Serial-JTAG console (303a:1001) right now, else why esptool must not run on it.
    There is no legitimate other VID:PID for these tools: the screen module's only way into its ROM downloader is this
    console (the keyboard has no UART bridge), so nothing else is accepted."""
    if ident is None:
        return ("%s is not listed by the USB enumeration (unplugged, gone after a restart, or not the /dev/cu.* name). "
                "Run tools/hw/ports.sh and use the PORT= line it prints" % port)
    if ident.vid_pid() == CONSOLE_VID_PID:
        return None
    what = "%s is %s%s" % (port, "%04x:%04x" % (ident.vid, ident.pid) if ident.vid is not None else "not a USB device",
                           ' "%s"' % ident.product if ident.product else "")
    if ident.vid_pid() == LINK_VID_PID:
        return (what + ": this is the keyboard's link port (m80fw's, or the stock firmware's), not the chip's USB "
                "console (303a:1001). Get the console first: tools/hw/catch.sh (with the stock firmware: Settings -> "
                "Enter Flash Mode)")
    return (what + ": not the chip's USB console (303a:1001). These tools run esptool only on the keyboard's console: "
            "run tools/hw/ports.sh")


@dataclass
class Identity:
    chip: str            # "ESP32-P4"
    revision: int        # v1.3 -> 103
    mac: str             # lower case aa:bb:...
    flash_size: int      # bytes
    flash_id: str        # "85-2017" (manufacturer-device, hex)


@dataclass
class Security:
    chip_id: int | None
    secure_boot: bool
    flash_encryption: bool


class EspToolBase:
    chip = "esp32p4"

    def __init__(self, port, allowed_writes=()):
        self.port = port
        self.allowed_writes = tuple(allowed_writes)   # ((start, end_exclusive), ...)
        self.log = print

    # ---- guarded write -------------------------------------------------------------------------------------
    def write_flash(self, addr, data):
        data = bytes(data)
        if not data:
            raise WriteRefused("refusing an empty write")
        end = addr + len(data)
        if not any(s <= addr and end <= e for s, e in self.allowed_writes):
            raise WriteRefused("write of 0x%x..0x%x is outside the allowed regions %s" % (
                addr, end, ", ".join("0x%x..0x%x" % r for r in self.allowed_writes) or "(none)"))
        self._write_flash(addr, data)

    # ---- port guard ----------------------------------------------------------------------------------------
    def require_console(self):
        """Refuse, before esptool starts, any port that is not the chip's USB console (303a:1001) at this moment."""
        try:
            ident = self.port_identity()
        except Exception as e:  # noqa: BLE001 - cannot tell what the port is: do not start esptool on it
            raise PortRefused("could not list the USB ports to check %s (%s)" % (self.port, e))
        problem = port_problem(self.port, ident)
        if problem:
            raise PortRefused(problem)

    # ---- to implement --------------------------------------------------------------------------------------
    def port_identity(self) -> PortIdentity | None: raise NotImplementedError
    def version(self): raise NotImplementedError
    def identify(self) -> Identity: raise NotImplementedError
    def security(self) -> Security: raise NotImplementedError
    def read_flash(self, addr, size) -> bytes: raise NotImplementedError
    def _write_flash(self, addr, data): raise NotImplementedError
    def hard_reset(self): raise NotImplementedError      # leave the ROM downloader: start the app (update.sh)
    def describe_port(self) -> str: return "unknown"


class EspTool(EspToolBase):
    """Real implementation: runs `python -m esptool` and prints every command first."""

    def _base(self, before=None, after="no-reset"):
        # --after no-reset: stay in download mode between our commands; the human resets the board at the end.
        return ([sys.executable, "-m", "esptool", "--chip", self.chip, "--port", self.port] +
                (["--before", before] if before else []) + ["--after", after])

    def _run(self, args, before=None, after="no-reset"):
        self.require_console()        # before every esptool process: the port must be the console right now
        cmd = self._base(before, after) + args
        self.log("+ " + " ".join(shlex.quote(a) for a in cmd))
        p = subprocess.run(cmd, capture_output=True, text=True)
        out = (p.stdout or "") + (p.stderr or "")
        self.log(out.rstrip())
        if p.returncode != 0:
            raise EspToolError("esptool exited with status %d" % p.returncode)
        return out

    def version(self):
        from importlib.metadata import version
        return version("esptool")

    def identify(self):
        out = self._run(["flash-id"])
        m = re.search(r"Chip type:\s*(ESP32-P4)\s*\(revision v(\d+)\.(\d+)\)", out) or \
            re.search(r"Chip is\s*(ESP32-P4)\s*\(revision v(\d+)\.(\d+)\)", out)
        mac = re.search(r"MAC:\s*((?:[0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2})", out)
        size = re.search(r"Detected flash size:\s*(\d+)\s*MB", out, re.I)
        man = re.search(r"Manufacturer:\s*([0-9a-fA-F]+)", out)
        dev = re.search(r"Device:\s*([0-9a-fA-F]+)", out)
        if not (m and mac and size and man and dev):
            raise EspToolError("could not parse esptool flash-id output (refusing to guess)")
        return Identity(m.group(1), int(m.group(2)) * 100 + int(m.group(3)), mac.group(1).lower(),
                        int(size.group(1)) << 20, "%s-%s" % (man.group(1).lower(), dev.group(1).lower()))

    def security(self):
        out = self._run(["get-security-info"])
        sb = re.search(r"Secure Boot:\s*(\w+)", out, re.I)
        fe = re.search(r"Flash Encryption:\s*(\w+)", out, re.I)
        cid = re.search(r"Chip ID:\s*(\d+)", out)
        if not (sb and fe):
            raise EspToolError("could not parse esptool get-security-info output (refusing to guess)")
        return Security(int(cid.group(1)) if cid else None, sb.group(1).lower() != "disabled",
                        fe.group(1).lower() != "disabled")

    def read_flash(self, addr, size):
        with tempfile.TemporaryDirectory(prefix="m80hw-") as d:
            f = os.path.join(d, "read.bin")
            self._run(["read-flash", "0x%x" % addr, "0x%x" % size, f])
            data = open(f, "rb").read()
        if len(data) != size:
            raise EspToolError("short read: wanted %d bytes, got %d" % (size, len(data)))
        return data

    def _write_flash(self, addr, data):
        with tempfile.TemporaryDirectory(prefix="m80hw-") as d:
            f = os.path.join(d, "write.bin")
            open(f, "wb").write(data)
            # --flash-*/keep: never let esptool patch the image header. esptool verifies after writing by default.
            self._run(["write-flash", "--flash-mode", "keep", "--flash-size", "keep", "--flash-freq", "keep",
                       "0x%x" % addr, f])

    def hard_reset(self):
        """The chip is in the ROM downloader (after flash-app.sh): talk to it as it is (--before no-reset), read its MAC
        (a register read) and leave with esptool's hard reset, so the app starts. Nothing is written."""
        self._run(["read-mac"], before="no-reset", after="hard-reset")

    def port_identity(self):
        return next((p for p in list_port_identities() if p.path == self.port), None)

    def describe_port(self):
        try:
            p = self.port_identity()              # enumerates only; never opens a port
        except Exception as e:  # noqa: BLE001
            return "unknown (%s)" % e
        if p is None:
            return "%s (not listed)" % self.port
        return "%s vid:pid=%04x:%04x %s" % (p.path, p.vid or 0, p.pid or 0, p.product)


# ---- esptool in this process, over the console: catch.sh (hw_catch.py) only ---------------------------------------

class ReopenRefused(OSError):
    """A second open() of a console port object (OpenOnce). Deliberately without an errno: esptool's reset retry
    treats ENOTTY / EINVAL as "lines not supported, go on" and anything else as a failure."""


class OpenOnce:
    """Mixin for the pyserial port class ConsoleLink hands to esptool.

    * open() works once. esptool's reset strategy (esptool/reset.py, ResetStrategy.__call__) closes the port and
      reopens it BY NAME, up to twice, when a DTR/RTS change fails ("targets with internal USB peripherals can drop and
      re-enumerate"). On this keyboard the console's name is reused about a second later by m80fw's link port
      (303a:4001), so such a reopen could reach the link port. Refused: line changes and bytes only ever go to the
      device that was identified as the console just before the one open.
    * Every DTR/RTS change that reached the port is logged with its time (line_log), so catch.sh can tell whether, and
      when, the reset state (DTR off, RTS on) was sent."""
    line_log = None

    def clock(self):
        return time.monotonic()

    def open(self):
        if getattr(self, "_m80_opened", False):
            raise ReopenRefused("not reopening %s: the name may belong to another device by now" % self.port)
        self._m80_opened = True
        self.line_log = []
        super().open()

    def _update_dtr_state(self):
        super()._update_dtr_state()
        self.line_log.append((self.clock(), bool(self._dtr_state), bool(self._rts_state)))

    def _update_rts_state(self):
        super()._update_rts_state()
        self.line_log.append((self.clock(), bool(self._dtr_state), bool(self._rts_state)))


@dataclass
class ConsoleAttempt:
    path: str
    reset: bool                         # True: esptool's USB-Serial-JTAG reset; False: sync only (no-reset)
    ok: bool = False
    opened: bool = False
    error: str = ""
    chip: str = ""                      # esptool's get_chip_description(), e.g. "ESP32-P4 (revision v1.3)"
    mac: str = ""
    t_open: float | None = None
    t_reset: float | None = None        # when the reset state (DTR off, RTS on) reached the port; None: never
    t_done: float | None = None
    lines: list = field(default_factory=list)      # (t, dtr, rts) as they reached the port


class ConsoleLink:
    """esptool's own connect, run in this process, over the chip's USB-Serial-JTAG console.

    connect() does what `esptool --chip esp32p4 --before usb-reset --after no-reset` does around a command, with no
    command: ESP32P4ROM(port).connect() -- esptool's USB-Serial-JTAG reset (USBJTAGSerialReset, i.e.
    esp_pylib.serial_reset.usb_jtag_bootloader_reset), SYNC, GET_SECURITY_INFO for the chip id and, on this port,
    ESP32P4ROM._post_connect() switching the RTC watchdog off and the super watchdog to auto-feed (volatile registers;
    without that a watchdog m80fw armed could restart the chip out of the downloader) -- then get_chip_description()
    and read_mac() (READ_REG of eFuse words), then the port is closed with no reset. No stub, no flash command, no
    erase, no eFuse write. `--before usb-reset` is what esptool's default-reset picks for a 303a:1001 port anyway; naming
    it skips esptool's own look-up of the port's VID:PID by name (an enumeration inside the time window)."""

    def __init__(self, port_base=None):
        self.port_base = port_base          # pyserial's serial.Serial; tests pass a fake device's port class
        self.ready = False

    def prepare(self):
        """Import esptool and build the port object BEFORE the wait: importing esptool takes a good part of a second
        and nothing slow may happen once the console is there. Returns esptool's version."""
        import serial
        from esp_pylib.serial_reset import PIN_HIGH, set_dtr, set_rts
        from esptool.loader import DEFAULT_CONNECT_ATTEMPTS
        from esptool.logger import log
        from esptool.targets.esp32p4 import ESP32P4ROM
        from importlib.metadata import version
        log.set_verbosity("silent")           # catch.sh prints its own lines; esptool's failures arrive as exceptions
        self.rom_class = ESP32P4ROM
        self.attempts = DEFAULT_CONNECT_ATTEMPTS
        self.port_class = type("ConsolePort", (OpenOnce, self.port_base or serial.Serial), {})
        self._idle = lambda p: (set_rts(p, PIN_HIGH), set_dtr(p, PIN_HIGH))
        self._spare = self._new_port()
        self.ready = True
        return version("esptool")

    def _new_port(self):
        # as esptool opens a port by name (loader.py, ESPLoader.__init__: serial_for_url(port, exclusive=True,
        # do_not_open=True), then open()): exclusive lock, pyserial's default DTR/RTS on open
        return self.port_class(baudrate=115200, exclusive=True)

    def connect(self, path, reset=True):
        """One connection to the console at `path`, which the caller identified as 303a:1001 just now."""
        import contextlib
        import io
        a = ConsoleAttempt(path, reset)
        port, self._spare = self._spare or self._new_port(), None
        port.port = path
        try:
            port.open()
            a.opened, a.t_open = True, port.clock()
            esp = self.rom_class(port, 115200)
            # the VID:PID the caller identified at the moment of opening. esptool would look the NAME up again
            # (loader.py, get_usb_vid_pid); with it, ESP32P4ROM._post_connect switches the watchdogs off
            esp.cache["usb_vid"], esp.cache["usb_pid"] = CONSOLE_VID_PID
            with contextlib.redirect_stdout(io.StringIO()):     # keep esptool's own console text out of the window
                esp.connect(mode="usb-reset" if reset else "no-reset", attempts=self.attempts if reset else 2,
                            warnings=False)
                a.chip = esp.get_chip_description()
                a.mac = ":".join("%02x" % b for b in esp.read_mac())
            a.ok = True
        except KeyboardInterrupt:
            self._release(port)
            raise
        except Exception as e:  # noqa: BLE001 - FatalError, SerialException, OSError, termios.error: all mean "no"
            a.error = "%s: %s" % (type(e).__name__, str(e).strip().splitlines()[0] if str(e).strip() else "")
        finally:
            a.lines = list(port.line_log or [])
            a.t_reset = next((t for t, dtr, rts in a.lines if not dtr and rts), None)
            a.t_done = port.clock()
            if port.is_open:
                port.close()                  # no reset: what esptool's --after no-reset leaves
        return a

    def _release(self, port):
        """Ctrl-C mid-connect: esptool's own 'Idle' step (usb_jtag_bootloader_reset's first two calls: RTS off, then
        DTR off), which never passes through the reset state and lets go of a reset in progress. Then close."""
        try:
            if port.is_open:
                self._idle(port)
        except Exception:  # noqa: BLE001
            pass
