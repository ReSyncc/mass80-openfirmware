#!/bin/sh
# Thin wrapper: restore-stock.sh <args>. See tools/hw/README.md. Not confirmed on hardware.
here=$(cd "$(dirname "$0")" && pwd)
PY=${PY:-$here/../../.venv/bin/python}
[ -x "$PY" ] || PY=python3
exec "$PY" "$here/hw_restore_stock.py" "$@"
