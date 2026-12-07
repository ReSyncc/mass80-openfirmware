#!/bin/sh
# ports.sh : list serial ports with their USB ids; marks the chip's USB console (303a:1001, the esptool PORT) and the
# m80fw link port (303a:4001). Enumeration only -- no port is opened. See docs/FIRST-FLASH.md.
here=$(cd "$(dirname "$0")" && pwd)
PY=${PY:-$here/../../.venv/bin/python}
[ -x "$PY" ] || PY=python3
exec "$PY" "$here/hw_ports.py" "$@"
