#!/bin/sh
# scripts/release-firmware.sh [--replace] [BUILD_DIR] : put a finished hw build into the release store
# (releases/firmware/<version>/m80fw.bin + m80fw.bin.json), from which scripts/update.sh installs it.
#
# Run it from a checkout whose firmware/build-hw/ holds a fresh `firmware/build.sh hw` build (or name a build directory
# in another checkout of this repository). It refuses anything but a clean hw-profile build that passes preflight,
# whose version is PROJECT_VER and whose checkout is clean; writes the manifest (with the source commit) and copies the
# image. An existing version is never overwritten without --replace -- and --replace is only for a build that was never
# flashed: a version that has been on the keyboard keeps its bytes (raise PROJECT_VER instead). It does not commit; it
# prints the git lines.
#
#   scripts/release-firmware.sh --import-build-dir DIR --tag fw-X.Y.Z [--expect-sha256 PREFIX]
#       a build directory whose checkout has moved on: every check the directory can answer by itself, and the
#       manifest records that the source commit is the tag's (releases/README.md).
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd)
PY=${PY:-$repo/.venv/bin/python}
[ -x "$PY" ] || PY=python3
exec "$PY" "$repo/tools/hw/hw_release.py" "$@"
