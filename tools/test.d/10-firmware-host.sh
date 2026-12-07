#!/bin/sh
# suite: firmware host tests (C, ASan/UBSan)
# lane: firmware
# speed: quick
# Every firmware/components/*/test_host/ suite plus all golden vectors (discovered by firmware/test/host/Makefile).
exec make -C firmware/test/host test
