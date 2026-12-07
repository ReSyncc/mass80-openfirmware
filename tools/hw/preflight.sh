#!/bin/sh
# preflight.sh [BUILD_DIR | IMAGE] [--manifest | --manifest-out PATH] : read-only check of a built hw image before
# flashing (default firmware/build-hw). Reads files only; never touches the keyboard. See docs/FIRST-FLASH.md and
# tools/hw/README.md. --manifest: on OK TO FLASH (only), also write the image's manifest <image>.json beside it (or to
# PATH): its papers, so it can be accepted later without its build directory (docs/contracts/fw-update/ipc.md 4).
# The build does not record its git commit: the checkout's current HEAD and modified-file count are passed along
# (M80_GIT_HEAD / M80_GIT_DIRTY) and reported as "checkout now", never as the build's commit.
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
PY=${PY:-$here/../../.venv/bin/python}
[ -x "$PY" ] || PY=python3
if command -v git >/dev/null 2>&1 && head=$(git -C "$repo" rev-parse HEAD 2>/dev/null); then
    M80_GIT_HEAD=$head
    M80_GIT_DIRTY=$(git -C "$repo" status --porcelain --untracked-files=no -- firmware ref/components 2>/dev/null \
        | wc -l | tr -d ' ')
    export M80_GIT_HEAD M80_GIT_DIRTY
fi
exec "$PY" "$here/hw_preflight.py" --repo "$repo" "$@"
