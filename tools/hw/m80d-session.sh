#!/bin/sh
# m80d-session.sh : run m80d in the foreground for the first-flash session (docs/FIRST-FLASH.md). Leave it running in
# its own window; stop it with Ctrl-C.
#
# Every file it uses lives in $M80_SESSION_DIR (default /tmp/m80-first): config, IPC socket, lock file, plugin store,
# and HOME (so the theme store and anything else under the data directory land there too). The owner's real m80d
# config, socket and data are never read or written. The config sets:
#   [link] endpoint = "auto"     only a USB serial port reporting 303a:4001 AND the product "MASS80 Screen (m80fw)" is
#                                opened -- never the chip's USB-Serial-JTAG console (303a:1001)
#   [power] idle_source = "none" the computer's idle state does not switch the keyboard's display off mid-test
# The exact command is printed before it runs.
here=$(cd "$(dirname "$0")" && pwd)
. "$here/hw_session.sh"
M80D=$(find_bin m80d) || exit 2
if pgrep -x m80d >/dev/null 2>&1; then
    echo "Another m80d is already running (see: pgrep -lx m80d). Quit it first: two services would fight over" >&2
    echo "the keyboard's port. Nothing was started." >&2
    exit 2
fi
mkdir -p "$SESSION_DIR/home" || exit 2
if [ ! -f "$SESSION_DIR/config.toml" ]; then
    cat > "$SESSION_DIR/config.toml" <<EOF
# first-flash session config (tools/hw/m80d-session.sh); this whole directory is safe to delete afterwards
[link]
endpoint = "auto"

[power]
idle_source = "none"

[plugins]
store_dir = "$SESSION_DIR/plugins"
EOF
fi
echo "+ HOME=$SESSION_DIR/home $M80D --config $SESSION_DIR/config.toml run --socket $SOCK --lock-file $SESSION_DIR/m80d.lock"
exec env HOME="$SESSION_DIR/home" "$M80D" --config "$SESSION_DIR/config.toml" run --socket "$SOCK" \
    --lock-file "$SESSION_DIR/m80d.lock"
