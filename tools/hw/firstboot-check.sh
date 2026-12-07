#!/bin/sh
# firstboot-check.sh [--replug] [--bootlog LOG] [--image IMG] : read the keyboard's INFO (through the session's m80d, see
# m80d-session.sh) twice, 35 s apart, plus GET dbg.safemode, and print verdicts for the link, firmware version and build,
# restart between the reads, reset reason, boot count, safe-mode decision, touch and M-Panel (docs/FIRST-FLASH.md
# section 5). Read-only: it sends only status/GET requests (with --replug it also listens to the log). Leave the
# keyboard alone while it runs (about 40 s).
# --replug: first start recording the keyboard's log through m80d (m80ctl watch --log), then ask for the keyboard to be
#   unplugged and plugged in again. The new start's log -- its start-up lines at once, the lines printed when the start
#   is confirmed at 30 s later -- comes through the link (docs/protocol/chan-255-log.md) and is judged too: M-Panel
#   facts, boot confirmation and the build id, which the console cannot show after the first seconds.
# m80ctl does not show INFO's "panel" field (m80d drops it); without --replug the M-Panel facts come from a bootlog log
# (--bootlog).
here=$(cd "$(dirname "$0")" && pwd)
. "$here/hw_session.sh"
PY=${PY:-$here/../../.venv/bin/python}
[ -x "$PY" ] || PY=python3
CTL=$(find_bin m80ctl) || exit 2
GAP=${M80_FIRSTBOOT_GAP:-35}
WAIT=${M80_FIRSTBOOT_WAIT:-90}
out=$(mktemp -d "${TMPDIR:-/tmp}/m80-firstboot.XXXXXX") || exit 2

REPLUG=
n=$#
while [ "$n" -gt 0 ]; do                       # take --replug out; everything else goes on to hw_firstboot.py
    a=$1
    shift
    n=$((n - 1))
    if [ "$a" = "--replug" ]; then REPLUG=1; else set -- "$@" "$a"; fi
done

grab() {
    date +%s > "$out/t$1"
    "$CTL" --socket "$SOCK" --json status > "$out/status$1.json" 2> "$out/status$1.err"
    echo $? > "$out/status$1.rc"
    "$CTL" --socket "$SOCK" --json get dbg.safemode > "$out/dbg$1.json" 2> "$out/dbg$1.err"
    echo $? > "$out/dbg$1.rc"
}

linked() {
    "$CTL" --socket "$SOCK" --json status > "$out/wait.json" 2> "$out/wait.err" &&
        "$PY" "$here/hw_firstboot.py" --is-linked "$out/wait.json"
}

WATCH=
if [ -n "$REPLUG" ]; then
    "$CTL" --socket "$SOCK" watch --log > "$out/log.txt" 2> "$out/log.err" &
    WATCH=$!
    trap 'kill "$WATCH" 2>/dev/null' EXIT INT TERM
    sleep 1
    if linked; then
        echo "Recording the keyboard's log through m80d. Unplug the keyboard now (waiting up to $WAIT s)..."
        waited=0
        while linked; do
            if [ "$waited" -ge "$WAIT" ]; then
                echo "The link did not go down: the check goes on with the start that is running."
                break
            fi
            sleep 1
            waited=$((waited + 1))
        done
        echo "Unplugged. Wait 5 seconds, then plug it in again. Hands off the screen."
    else
        echo "Recording the keyboard's log through m80d. Plug the keyboard in now. Hands off the screen."
    fi
fi

echo "Waiting for m80d to be linked to the keyboard (up to $WAIT s)..."
waited=0
while :; do
    "$CTL" --socket "$SOCK" --json status > "$out/wait.json" 2> "$out/wait.err" || break   # m80d not running
    "$PY" "$here/hw_firstboot.py" --is-linked "$out/wait.json" && break
    [ "$waited" -ge "$WAIT" ] && break
    sleep 2
    waited=$((waited + 2))
done
grab 1
echo "First read done. Second read in $GAP s -- leave the keyboard alone."
sleep "$GAP"
grab 2
if [ -n "$WATCH" ]; then
    sleep 1                                    # lines still in flight
    kill "$WATCH" 2>/dev/null
    wait "$WATCH" 2>/dev/null
    trap - EXIT INT TERM
    set -- "$@" --log "$out/log.txt"
fi
exec "$PY" "$here/hw_firstboot.py" --dir "$out" --socket "$SOCK" "$@"
