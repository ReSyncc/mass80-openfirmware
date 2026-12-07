#!/bin/sh
# Build m80fw inside the espressif/idf:v5.5.1 container (via tools/idf.sh).
#
#   firmware/build.sh            emulator profile (UART1 host link)  -> firmware/build/m80fw.bin
#   firmware/build.sh hw         hardware profile (USB CDC host link) -> firmware/build-hw/m80fw.bin  (runs on one real keyboard)
#   firmware/build.sh test       hw profile + safe-mode crash/hang hooks -> firmware/build-test/m80fw.bin (emulator only)
#   firmware/build.sh <idf.py args...>   e.g. "menuconfig", "fullclean", "size"
#
# tools/idf.sh bypasses the image's entrypoint, so IDF's export.sh has to be sourced explicitly.
set -e
cd "$(dirname "$0")/.."
ENV='. $IDF_PATH/export.sh >/dev/null 2>&1 && cd firmware'
case "${1:-build}" in
    build) exec tools/idf.sh "$ENV && idf.py build" ;;
    hw)    exec tools/idf.sh "$ENV && idf.py -B build-hw -D SDKCONFIG=build-hw/sdkconfig -D 'SDKCONFIG_DEFAULTS=sdkconfig.defaults;sdkconfig.hw' build" ;;
    test)  exec tools/idf.sh "$ENV && idf.py -B build-test -D SDKCONFIG=build-test/sdkconfig -D 'SDKCONFIG_DEFAULTS=sdkconfig.defaults;sdkconfig.hw;sdkconfig.test' build" ;;
    *)     exec tools/idf.sh "$ENV && idf.py $*" ;;
esac
