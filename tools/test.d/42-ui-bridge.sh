#!/bin/sh
# suite: ui bridge (src-tauri cargo test)
# lane: ui
# speed: slow
# Its own cargo workspace (Tauri); the first build in a fresh checkout takes several minutes.
command -v cargo >/dev/null 2>&1 || { echo "cargo not installed"; exit 77; }
cd host/ui/src-tauri && exec cargo test
