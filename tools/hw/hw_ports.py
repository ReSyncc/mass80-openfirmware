#!/usr/bin/env python3
"""ports.py : list the serial ports with their USB ids and mark the keyboard's two (docs/FIRST-FLASH.md).
Enumeration only (pyserial's list_ports): no port is opened."""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hw_bootlog import PosixPorts


def describe(ports):
    lines = []
    consoles = [p for p in ports if p.is_console()]
    for p in sorted(ports, key=lambda p: p.path):
        mark = ""
        if p.is_console():
            mark = "  <- the chip's USB console: use this as PORT"
        elif p.is_link():
            mark = "  <- m80fw link port (m80d uses it; never pass it to the esptool scripts)"
        lines.append("%-40s %s %s%s" % (p.path, "%04x:%04x" % (p.vid, p.pid) if p.vid is not None else "---------",
                                         p.product or "", mark))
    if not ports:
        lines.append("no serial ports")
    if len(consoles) == 1:
        lines.append("")
        lines.append("PORT=%s" % consoles[0].path)
    elif len(consoles) > 1:
        lines.append("")
        lines.append("More than one USB console (303a:1001) is connected: unplug the other device.")
    else:
        lines.append("")
        lines.append("No USB console (303a:1001): the keyboard is not in download mode, safe mode or start-up.")
    return lines


def main(argv=None, ports=None, out=print):
    for line in describe(ports if ports is not None else PosixPorts("").describe_all()):
        out(line)
    return 0


if __name__ == "__main__":
    sys.exit(main())
