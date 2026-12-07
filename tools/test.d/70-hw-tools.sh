#!/bin/sh
# suite: hardware flashing scripts (fake esptool; never touches a device)
# lane: tools
# speed: quick
exec "$PY" -m pytest tests/tools_hw -q
