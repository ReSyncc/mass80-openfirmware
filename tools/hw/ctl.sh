#!/bin/sh
# ctl.sh ARGS... : m80ctl against the first-flash session's m80d (tools/hw/m80d-session.sh), e.g.
#   tools/hw/ctl.sh status
#   tools/hw/ctl.sh reboot --mode safe
#   tools/hw/ctl.sh get dbg.safemode
# Same as m80ctl --socket <session socket> ARGS...; the command is printed first.
here=$(cd "$(dirname "$0")" && pwd)
. "$here/hw_session.sh"
CTL=$(find_bin m80ctl) || exit 2
echo "+ m80ctl --socket $SOCK $*" >&2
exec "$CTL" --socket "$SOCK" "$@"
