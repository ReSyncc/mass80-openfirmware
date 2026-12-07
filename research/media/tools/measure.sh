#!/bin/sh
# Idle/active cost of each working macOS read path, 60 s windows (CPU time + wake-ups from
# proc_pid_rusage via tools/cost.c). Uses only the local test player (silent) as a media session.
# Prerequisites: mediaremote/run.sh build, testplayer/build.sh, clang -O1 -o build/tools/cost tools/cost.c.
# Output: one block per scenario.
set -u
HERE="$(cd "$(dirname "$0")/.." && pwd)"
B="$HERE/build"
W="${WINDOW:-60}"
COST="$B/tools/cost"
player() { "$B/testplayer/testplayer" "$B/testplayer/silent.wav" "$1" > "$B/tp-measure.log" 2>&1 & echo $!; }
# The helper's parent must outlive the measurement (the helper exits with its parent): a detached sh.
helper() { (sh -c "sleep $(($W + 15)) | $HERE/mediaremote/run.sh helper > $B/np-measure.log 2>&1" > /dev/null 2>&1 &); sleep 2; pgrep -x perl | tail -1; }

echo "== A. perl helper, nothing playing"
pkill -f testplayer/testplayer; sleep 1
H=$(helper); sleep 2; "$COST" "$W" "$H"; pkill -f np_helper.dylib; sleep 1

echo "== B. perl helper, test player playing steadily (no changes)"
P=$(player $(($W + 20))); sleep 2
H=$(helper); sleep 2; "$COST" "$W" "$H" "$P"; pkill -f np_helper.dylib

echo "== C. perl helper, a track change every 10 s"
H=$(helper); sleep 2
( for i in $(seq $(($W / 10))); do sleep 10; "$B/mediaremote/mr_probe" cmd next > /dev/null; done ) &
"$COST" "$W" "$H"; wait; echo "   lines emitted: $(wc -l < "$B/np-measure.log")"; pkill -f np_helper.dylib

echo "== D. JXA one-shot osascript every 1 s (spawn per poll), test player playing"
/usr/bin/time -p sh -c "for i in \$(seq $W); do /usr/bin/osascript -l JavaScript '$HERE/mediaremote/now_playing.jxa.js' > /dev/null; sleep 1; done" 2>&1 | grep -E "^(user|sys)"

echo "== E. JXA persistent osascript polling every 1 s, test player playing"
/usr/bin/osascript -l JavaScript "$HERE/mediaremote/now_playing_loop.jxa.js" $(($W + 10)) 1 > /dev/null & J=$!
sleep 3; "$COST" "$W" "$J"; kill $J 2>/dev/null

echo "== F. unentitled in-process presence poll (bundle id only) every 1 s"
"$B/mediaremote/mr_probe" presence $(($W + 10)) > "$B/presence.log" & Q=$!
sleep 3; "$COST" "$W" "$Q"; kill $Q 2>/dev/null; grep worst "$B/presence.log"
pkill -f testplayer/testplayer
