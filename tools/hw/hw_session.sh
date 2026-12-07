# Sourced by m80d-session.sh, ctl.sh and firstboot-check.sh (not run on its own).
# The first-flash session keeps every m80d file in one throw-away directory, never the owner's real m80d setup:
#   SESSION_DIR  ($M80_SESSION_DIR, default /tmp/m80-first -- short, because a Unix socket path must stay <= 103 bytes)
#   SOCK         the session's IPC socket ($M80_SOCKET overrides)
# find_bin NAME: m80d / m80ctl from $M80D / $M80CTL, else host/target/release, host/target/debug, else $PATH.
SESSION_DIR=${M80_SESSION_DIR:-/tmp/m80-first}
SOCK=${M80_SOCKET:-$SESSION_DIR/m80d.sock}
_repo=$(cd "$(dirname "$0")/../.." && pwd)

find_bin() {
    case "$1" in
        m80d) _want=${M80D:-} ;;
        *) _want=${M80CTL:-} ;;
    esac
    if [ -n "$_want" ]; then
        [ -x "$_want" ] && { echo "$_want"; return 0; }
        echo "$1 not executable: $_want" >&2
        return 1
    fi
    for _c in "$_repo/host/target/release/$1" "$_repo/host/target/debug/$1"; do
        [ -x "$_c" ] && { echo "$_c"; return 0; }
    done
    _c=$(command -v "$1" 2>/dev/null) && { echo "$_c"; return 0; }
    echo "$1 not found. Build it once with:  (cd host && cargo build --release -p m80d -p m80ctl)" >&2
    return 1
}
