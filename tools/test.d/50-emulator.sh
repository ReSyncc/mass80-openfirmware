#!/bin/sh
# suite: emulator tests (stock + m80fw)
# lane: firmware
# speed: slow
# tests/test_*.py: the stock image and the custom firmware in the emulator (custom-firmware tests skip themselves
# when firmware/build/m80fw.bin is missing; use tools/test-all.sh --build).
if [ ! -f build/sdcard.img ]; then
    "$PY" tools/mksdcard.py sdcard build/sdcard.img 512 || exit 1
fi
[ -f firmware/build/m80fw.bin ] || echo "NOTE: firmware/build/m80fw.bin missing -> custom-firmware tests skip (use --build)"
[ -f firmware/build-test/m80fw.bin ] || echo "NOTE: firmware/build-test/m80fw.bin missing -> safe-mode crash/hang tests skip (firmware/build.sh test)"
exec "$PY" -m pytest tests -q -p no:warnings --ignore=tests/crossstack
