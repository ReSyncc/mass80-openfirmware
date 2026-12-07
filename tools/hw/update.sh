#!/bin/sh
# update.sh [IMAGE|BUILD_DIR] : flash a newer m80fw over the installed m80fw, asking only what a person must do (one
# question, and the unplug / plug-in of the catch when the firmware cannot be asked for flash mode). Checks silently,
# writes the app slot only through flash-app.sh's guards, confirms the new version and build over the link. For
# anything unexpected it STOPs and points to the guided flow (tools/hw/first-flash.sh --update). Logs in
# ~/m80-updates/<time>/. See tools/hw/README.md "Updating later". Run on one keyboard only (through scripts/update.sh); written and tested against fakes first.
here=$(cd "$(dirname "$0")" && pwd)
PY=${PY:-$here/../../.venv/bin/python}
[ -x "$PY" ] || PY=python3
exec "$PY" "$here/hw_update.py" "$@"
