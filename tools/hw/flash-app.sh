#!/bin/sh
# Thin wrapper: flash-app.sh <args>. See tools/hw/README.md. Run on one keyboard only (its owner's: the first flash and the updates since).
here=$(cd "$(dirname "$0")" && pwd)
PY=${PY:-$here/../../.venv/bin/python}
[ -x "$PY" ] || PY=python3
exec "$PY" "$here/hw_flash_app.py" "$@"
