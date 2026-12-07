#!/usr/bin/env python3
"""catch.py : wait for the chip's USB-Serial-JTAG console to appear at power-on and put the chip into the ROM
downloader before m80fw takes the USB connector away (docs/FIRST-FLASH.md section 7.1 f).

Why this exists: on this keyboard, with m80fw 0.1.0 running, neither designed way into download mode works -- a
software restart into safe mode brings up no USB at all, the finger-hold safe mode does not trigger, and `ctl.sh reboot
--mode bootloader` restarts into m80fw normally (it never reaches the downloader). m80fw 0.1.1 is meant to fix those
(docs/FIRST-FLASH.md Part 2 proves them); this tool stays the route that needs nothing from the installed firmware. What is always there is the ROM's own
USB-Serial-JTAG console (303a:1001): at every power-on it is on the bus, from the ROM, until m80fw switches the
connector to its own link port (303a:4001). In the first-hardware session it was readable for 1.10 s after it was
opened. This tool opens it in that window and sends esptool's USB-Serial-JTAG reset-into-download sequence, which
restarts the chip into the ROM downloader before m80fw's switch -- so the existing tools (info.sh, flash-app.sh,
restore-stock.sh) can run next, as they are.

It reads the chip's identity at most (chip description + MAC, over register reads). It never writes flash, never
erases, never touches eFuses: there is no write path in this file and the console link in hw_esptool_wrapper.py
uploads no stub and sends no flash command. Ctrl-C at any point leaves the keyboard untouched (unplug and plug in
returns it to m80fw regardless).

On the keyboard (the first session, run by its owner, m80fw 0.1.0 installed, the console behind a dock as
/dev/cu.usbmodem21401): it caught the console and sent the reset 218 ms after it appeared; the chip stayed in the
downloader. A given try can still lose the race (one unplug/plug-in per run). It was also tested against fakes.

Standard library only; esptool is reached only through hw_esptool_wrapper.ConsoleLink. The only child process is
`pgrep -lx m80d` (step 1.2's check). Test hooks: ports world, link and pgrep are injected by the tests.
"""
import argparse
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hw_esptool_wrapper import (CONSOLE_VID_PID, LINK_VID_PID, ConsoleLink, PortIdentity, list_port_identities)

POLL_S = 0.02                       # <= 20 ms between polls while watching for the console
DEFAULT_PLUG_TIMEOUT = 60.0         # wait for the console after "plug it in"
DEFAULT_UNPLUG_TIMEOUT = 120.0      # wait for the keyboard to be unplugged
RESETTLE_S = 8.0                    # after the reset: wait this long for the console node to come (back) under its name
KEYBOARD_VID = 0x4D57              # the key-matrix controller (Milkywaykeys); present whenever the keyboard is plugged
EXIT_OK, EXIT_FAILED, EXIT_REFUSED, EXIT_INTERRUPTED = 0, 1, 2, 130

NEXT_STEPS = ("Next, with that PORT:\n"
              "  tools/hw/info.sh $PORT            (read-only identity)\n"
              "  then, to flash m80fw:   tools/hw/flash-app.sh $PORT $IMG --backup $BAK --yes-flash ...\n"
              "  or to restore stock:    tools/hw/restore-stock.sh $PORT $BAK --yes-flash\n"
              "  (docs/FIRST-FLASH.md sections 3 and 7). Unplug and plug in at any time to return to m80fw.")


class Interrupted(Exception):
    pass


# ---- the real port world (POSIX): enumeration only, never opens a port ----------------------------------------------

class Ports:
    def now(self):
        import time
        return time.monotonic()

    def sleep(self, s):
        import time
        time.sleep(s)

    def list_ports(self):
        return list_port_identities()


def default_pgrep():
    """(running, detail) for m80d, from `pgrep -lx m80d` -- the same check as checklist step 1.2."""
    import subprocess          # the only child process this tool runs; see the module docstring and test_catch
    try:
        p = subprocess.run(["pgrep", "-lx", "m80d"], capture_output=True, text=True)
    except OSError as e:
        return False, "could not run pgrep (%s)" % e
    text = (p.stdout or "").strip()
    if p.returncode == 0 and text:
        return True, text
    return False, ""


# ---- helpers --------------------------------------------------------------------------------------------------------

def consoles(ports):
    return [p for p in ports.list_ports() if p.vid_pid() == CONSOLE_VID_PID]


def links(ports):
    return [p for p in ports.list_ports() if p.vid_pid() == LINK_VID_PID]


def keyboard_present(ports):
    """Any port that means the keyboard is plugged in: its console, its link port, or the key-matrix controller."""
    return [p for p in ports.list_ports()
            if p.vid_pid() in (CONSOLE_VID_PID, LINK_VID_PID) or p.vid == KEYBOARD_VID]


def port_tag(p):
    return "%s %s%s" % (p.path, "%04x:%04x" % (p.vid, p.pid) if p.vid is not None else "--------",
                        ' "%s"' % p.product if p.product else "")


# ---- the catch ------------------------------------------------------------------------------------------------------

class Catcher:
    def __init__(self, ports=None, link=None, pgrep=None, out=print,
                 plug_timeout=DEFAULT_PLUG_TIMEOUT, unplug_timeout=DEFAULT_UNPLUG_TIMEOUT, resettle=RESETTLE_S):
        self.ports = ports or Ports()
        self.link = link if link is not None else ConsoleLink()
        self.pgrep = pgrep or default_pgrep
        self.out = out
        self.plug_timeout = plug_timeout
        self.unplug_timeout = unplug_timeout
        self.resettle = resettle
        self.t_seen = None          # when the console was first seen after "plug it in"
        self.latency = None         # t_seen -> first reset line toggled (the measured catch latency)
        self.reset_latency = None   # t_seen -> reset state (DTR off, RTS on) applied

    def say(self, text=""):
        self.out(text)

    # -- guards (nothing to catch / the link is held) ------------------------------------------------------------------

    def refuse_if_already_console(self):
        cs = consoles(self.ports)
        if len(cs) == 1:
            self.say("A USB console (303a:1001) is already on the bus: the chip is already in download mode or safe "
                     "mode. Nothing to catch.")
            self.say("Run the next command directly:")
            self.say("  tools/hw/info.sh $PORT")
            self.say(NEXT_STEPS)
            self.say("")
            self.say("PORT=%s" % cs[0].path)
            return EXIT_REFUSED
        if len(cs) > 1:
            self.say("More than one USB console (303a:1001) is on the bus: unplug the other device, then run this "
                     "again. Nothing was done.")
            return EXIT_REFUSED
        return None

    def refuse_if_m80d(self):
        running, detail = self.pgrep()
        if running:
            self.say("m80d is running (%s)." % (detail or "pgrep found it"))
            self.say("It holds the keyboard's link port, so the catch cannot work. Quit it first (as in checklist "
                     "step 1.2), then run this again. Nothing was done.")
            return EXIT_REFUSED
        return None

    # -- wait for unplug, then the console at plug-in ------------------------------------------------------------------

    def wait_unplugged(self):
        present = keyboard_present(self.ports)
        if not present:
            return True
        self.say("The keyboard is on the bus (%s)." % ", ".join(port_tag(p) for p in present))
        self.say("Unplug the keyboard now.")
        t0 = self.ports.now()
        while keyboard_present(self.ports):
            if self.ports.now() - t0 > self.unplug_timeout:
                self.say("It is still on the bus after %d s. Nothing was done." % int(self.unplug_timeout))
                return False
            self.ports.sleep(POLL_S * 5)
        self.say("Gone.")
        return True

    def wait_for_console(self):
        """Poll fast for the console to appear; return the PortIdentity identified as 303a:1001, or None on timeout."""
        self.say("Plug it in now. Watching for the console (303a:1001)...")
        t0 = self.ports.now()
        while True:
            cs = consoles(self.ports)
            if cs:
                self.t_seen = self.ports.now()
                return cs[0]
            if self.ports.now() - t0 > self.plug_timeout:
                return None
            self.ports.sleep(POLL_S)

    # -- the reset, confirm, final port --------------------------------------------------------------------------------

    def catch(self, console):
        """The moment the console is there: esptool's USB-Serial-JTAG reset into the downloader, in this process."""
        self.say("Console appeared: %s. Resetting into the downloader..." % port_tag(console))
        attempt = self.link.connect(console.path, reset=True)
        if attempt.lines:
            self.latency = attempt.lines[0][0] - self.t_seen
        if attempt.t_reset is not None:
            self.reset_latency = attempt.t_reset - self.t_seen
        return attempt

    def confirm_port(self):
        """After the reset the chip stays in the downloader; find the console again (its name may have changed)."""
        t0 = self.ports.now()
        while True:
            cs = consoles(self.ports)
            if len(cs) == 1:
                return cs[0], None
            if len(cs) > 1:
                return None, "more than one USB console (303a:1001) is on the bus"
            if self.ports.now() - t0 > self.resettle:
                return None, "no USB console (303a:1001) came back within %d s" % int(self.resettle)
            self.ports.sleep(POLL_S)

    def succeed(self, attempt, port):
        self.say("")
        self.say("Caught it: the chip is in the ROM downloader and stays there (no reset on exit).")
        if attempt.chip:
            self.say("  %s%s" % (attempt.chip, ("   MAC %s" % attempt.mac) if attempt.mac else ""))
        if self.reset_latency is not None:
            self.say("  reset sent %.0f ms after the console appeared (console was open to it)."
                     % (self.reset_latency * 1000))
        self.say(NEXT_STEPS)
        self.say("")
        self.say("PORT=%s" % port.path)
        return EXIT_OK

    # -- outcomes when it did not work ---------------------------------------------------------------------------------

    def never_appeared(self):
        self.say("")
        self.say("The console (303a:1001) never appeared within %d s. Nothing was done; the keyboard is untouched."
                 % int(self.plug_timeout))
        self.say("Check the cable (straight into the Mac, no hub if you can) and that it is the screen module you "
                 "plugged in, then run this again. Each run is one unplug/plug-in.")
        return EXIT_FAILED

    def lost_race(self, attempt):
        self.say("")
        self.say("The console appeared but was gone before the reset could take: m80fw won the race and is running "
                 "normally. Nothing was changed on the keyboard.")
        if attempt.error:
            self.say("  (%s)" % attempt.error)
        self.say("Try again -- run this once more and unplug/plug in when it says so. There is no limit; a hub or dock "
                 "in the path adds delay, so a direct port helps.")
        return EXIT_FAILED

    def sync_failed(self, attempt):
        self.say("")
        self.say("The reset was sent but the chip did not answer the downloader's sync.")
        if attempt.error:
            self.say("  (%s)" % attempt.error)
        self.say("The chip may now be sitting in the downloader, or it may have started normally. Either way nothing "
                 "was written. Run tools/hw/ports.sh: if it shows a USB console, try tools/hw/info.sh $PORT; "
                 "otherwise unplug and plug in to return to m80fw, then try this again.")
        return EXIT_FAILED

    # -- the run -------------------------------------------------------------------------------------------------------

    def run(self):
        try:
            return self._run()
        except (KeyboardInterrupt, Interrupted):
            self.say("")
            self.say("Stopped. Nothing was done to the keyboard; unplug and plug in if the screen is blank, and it "
                     "returns to m80fw.")
            return EXIT_INTERRUPTED

    def _run(self):
        self.say("Catch the console at power-on (docs/FIRST-FLASH.md 7.1 f, U2.2). It worked once on the keyboard "
                 "(m80fw 0.1.0); one unplug/plug-in per run.")
        rc = self.refuse_if_m80d()
        if rc is not None:
            return rc
        rc = self.refuse_if_already_console()
        if rc is not None:
            return rc
        self.say("Getting esptool ready before the wait (so nothing slow happens inside the window)...")
        self.link.prepare()
        if not self.wait_unplugged():
            return EXIT_FAILED
        console = self.wait_for_console()
        if console is None:
            return self.never_appeared()
        attempt = self.catch(console)
        if not attempt.ok:
            if attempt.t_reset is None:
                return self.lost_race(attempt)
            return self.sync_failed(attempt)
        port, problem = self.confirm_port()
        if port is None:
            self.say("")
            self.say("The chip answered the downloader (%s), but %s." % (attempt.chip or "sync ok", problem))
            self.say("Run tools/hw/ports.sh; if it shows one USB console, use that as $PORT. If not, unplug and plug "
                     "in to return to m80fw and try again.")
            return EXIT_FAILED
        return self.succeed(attempt, port)


def main(argv=None, ports=None, link=None, pgrep=None, out=print):
    ap = argparse.ArgumentParser(prog="catch.sh", description="Catch the chip's USB console at power-on and put the "
                                 "chip into the ROM downloader (docs/FIRST-FLASH.md 7.1 f).")
    ap.add_argument("--timeout", type=float, default=DEFAULT_PLUG_TIMEOUT,
                    help="seconds to wait for the console after 'plug it in' (default 60)")
    ap.add_argument("--unplug-timeout", type=float, default=DEFAULT_UNPLUG_TIMEOUT,
                    help="seconds to wait for the keyboard to be unplugged (default 120)")
    a = ap.parse_args(argv)
    c = Catcher(ports=ports, link=link, pgrep=pgrep, out=out,
                plug_timeout=a.timeout, unplug_timeout=a.unplug_timeout)
    return c.run()


if __name__ == "__main__":
    sys.exit(main())
