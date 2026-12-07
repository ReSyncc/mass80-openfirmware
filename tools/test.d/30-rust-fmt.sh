#!/bin/sh
# suite: rust fmt
# lane: service
# speed: quick
command -v cargo >/dev/null 2>&1 || { echo "cargo not installed"; exit 77; }
cd host && exec cargo fmt --all --check
