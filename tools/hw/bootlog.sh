#!/bin/sh
# bootlog.sh 'PORT_GLOB' OUT.log [--max S] [--expect REASON] [--image IMG] [--restart] : record the start-up log from
# the chip's USB-Serial-JTAG console (303a:1001) READ-ONLY, then print a verdict table. Waits for the console to
# appear (start this first, then plug the keyboard in); safe to leave running across a replug. Never writes to the
# port and makes no reset-line calls. Put the pattern in single quotes, e.g. '/dev/cu.usbmodem*'. --restart: the
# recording follows a software restart (m80fw 0.1.1 puts the console back: WARN if it does not come; waits 30 s).
# bootlog.sh --parse OUT.log : the verdict table for a recorded log. See docs/FIRST-FLASH.md.
here=$(cd "$(dirname "$0")" && pwd)
PY=${PY:-$here/../../.venv/bin/python}
[ -x "$PY" ] || PY=python3
exec "$PY" "$here/hw_bootlog.py" "$@"
