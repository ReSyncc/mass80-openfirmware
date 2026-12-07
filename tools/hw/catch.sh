#!/bin/sh
# catch.sh : wait for the chip's USB-Serial-JTAG console to appear at power-on and put the chip into the ROM
# downloader before m80fw takes the USB connector away, then leave it there with a stable console so the esptool
# scripts (info.sh / flash-app.sh / restore-stock.sh) can be run next. It unplugs/plugs in once per run: run it, then
# unplug and plug the keyboard in when it says so. Read-only identification at most; it never writes flash, erases or
# touches eFuses. Ctrl-C leaves the keyboard untouched. See docs/FIRST-FLASH.md section 7.1 f and tools/hw/README.md.
# Run once on the keyboard by its owner (m80fw 0.1.0 installed): it caught the console 218 ms after it appeared.
here=$(cd "$(dirname "$0")" && pwd)
PY=${PY:-$here/../../.venv/bin/python}
[ -x "$PY" ] || PY=python3
exec "$PY" "$here/hw_catch.py" "$@"
