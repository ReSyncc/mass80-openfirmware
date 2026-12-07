#!/bin/sh
# suite: rust tests (cargo test --workspace)
# lane: service
# speed: quick
command -v cargo >/dev/null 2>&1 || { echo "cargo not installed"; exit 77; }
cd host && exec cargo test --workspace
