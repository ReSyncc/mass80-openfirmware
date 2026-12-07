#!/bin/sh
# suite: rust clippy -D warnings
# lane: service
# speed: quick
command -v cargo >/dev/null 2>&1 || { echo "cargo not installed"; exit 77; }
cd host && cargo clippy --workspace --all-targets -- -D warnings &&
    cargo clippy --workspace --all-targets --all-features -- -D warnings &&
    exec cargo check -p m80-proto --no-default-features
