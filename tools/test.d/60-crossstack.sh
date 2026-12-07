#!/bin/sh
# suite: cross-stack (m80d <-> emulated m80fw)
# lane: crossstack
# speed: slow
# tests/crossstack/test_<feature>.py: the real m80d against the emulated firmware (skips without the firmware or cargo).
exec "$PY" -m pytest tests/crossstack -q -p no:warnings
