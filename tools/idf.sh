#!/bin/sh
# Run a command inside the ESP-IDF v5.5.1 container with the repo mounted at /work.
# The IDF environment (idf.py, toolchain) is loaded quietly first.
exec docker run --rm -v "$(cd "$(dirname "$0")/.." && pwd)":/work -w /work --entrypoint /bin/bash espressif/idf:v5.5.1 -c ". /opt/esp/idf/export.sh >/dev/null 2>&1; $*"
