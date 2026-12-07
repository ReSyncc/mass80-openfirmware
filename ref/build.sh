#!/bin/sh
# usage: ./build.sh og|o2|os   (run from the host; builds inside the espressif/idf:v5.5.1 container)
V=${1:-og}
cd "$(dirname "$0")"
docker run --rm -v "$PWD":/project -w /project -e REF_UNDEFS="${REF_UNDEFS:-}" espressif/idf:v5.5.1 \
  idf.py -B build_$V -D IDF_TARGET=esp32p4 -D SDKCONFIG=build_$V/sdkconfig \
  -D "SDKCONFIG_DEFAULTS=sdkconfig.defaults;sdkconfig.$V" build
