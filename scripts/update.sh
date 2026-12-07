#!/bin/sh
# scripts/update.sh [VERSION] [--list] : put a released m80fw on the keyboard, from this repository's release store
# (releases/firmware/<version>/). Run it in the repository folder, with the keyboard plugged in:
#
#   scripts/update.sh            shows what is in the store, proposes the newest (Enter), asks once, installs it
#   scripts/update.sh 0.1.1      that version (an older one asks one more question: settings may reset)
#   scripts/update.sh --list     only the list
#
# It needs no build folder: each release carries a manifest that lets it be checked without one. The first time it
# builds the service tools (m80d, m80ctl) itself, which takes a few minutes. It writes only the keyboard's app slot,
# through the same guarded path as tools/hw/update.sh, and ends with "UPDATED: m80fw X (build ...)" or one "STOP:"
# with the next step. Logs: ~/m80-updates/<time>/. See tools/hw/README.md "scripts/update.sh".
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd)
PY=${PY:-$repo/.venv/bin/python}
[ -x "$PY" ] || PY=python3
exec "$PY" "$repo/tools/hw/hw_store_update.py" "$@"
