#!/bin/sh
# first-flash.sh : the guided first flash (docs/FIRST-FLASH.md sections 1-6, one step at a time, with questions).
#   tools/hw/first-flash.sh               start, or go on where the last run ended (state in ~/m80-first)
#   tools/hw/first-flash.sh --status      where the session stands; runs nothing
#   tools/hw/first-flash.sh --restore     section 7: back to stock (WRITES everything from the backup)
#   tools/hw/first-flash.sh --from-start  begin again (the old state file is moved aside; nothing is deleted)
#   tools/hw/first-flash.sh --update      Part 2: an m80fw is installed; flash a newer one and prove its fixes
#                                          (state in ~/m80-update-<version>; combines with the three above)
# It only runs the tools in this directory with the checklist's own arguments. See tools/hw/README.md.
# Run on one keyboard only (its owner's): the first flash (to step 6B) and a guided update (--update, m80fw 0.1.1). Not confirmed on hardware: --restore.
here=$(cd "$(dirname "$0")" && pwd)
PY=${PY:-$here/../../.venv/bin/python}
[ -x "$PY" ] || PY=python3
exec "$PY" "$here/hw_guide.py" "$@"
