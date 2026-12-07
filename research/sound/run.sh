#!/bin/sh
# Build and run the sound probes (README.md). Build output goes to $SOUND_OUT (default: a folder in $TMPDIR),
# never into the repository.
#   ./run.sh build
#   ./run.sh info | procs | tcc            read-only snapshots
#   ./run.sh watch <secs> | idle <secs>    listeners and their idle cost (idle = the baseline without listeners)
#   ./run.sh watchfn <secs>                function-pointer listeners with no run loop (the Rust FFI shape)
#   ./run.sh same-volume | same-mute       the one write: the value just read, set again (only if settable)
# SOUND_PROBE_SHOW=1 prints device names and bundle ids instead of their lengths.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="${SOUND_OUT:-${TMPDIR:-/tmp}/m80-sound-probe}"
cmd="${1:-}"; shift || true
case "$cmd" in
  build)
    mkdir -p "$OUT"
    clang -O1 -Wall -framework CoreAudio -framework AudioToolbox -framework CoreFoundation \
      "$HERE/coreaudio/sound_probe.c" -o "$OUT/sound_probe"
    clang -fobjc-arc -O1 -Wall -framework Foundation -framework AVFoundation \
      "$HERE/coreaudio/tcc_status.m" -o "$OUT/tcc_status"
    ls -l "$OUT" ;;
  tcc) exec "$OUT/tcc_status" ;;
  info|procs|watch|idle|watchfn|same-volume|same-mute) exec "$OUT/sound_probe" "$cmd" "$@" ;;
  *) sed -n '2,10p' "$0"; exit 2 ;;
esac
