#!/bin/sh
# Create a feature worktree with the untracked local assets it needs.
#   tools/worktree.sh <branch-name>        -> ../mass80-wt/<branch-name> on a new branch from main
# Untracked-but-required material (python venv, vendor firmware, SD assets, ROM/vendor downloads, the built
# SD image) is symlinked from the main checkout so emulator tests behave the same; build output stays
# per-worktree so parallel worktrees never share a build directory.
set -eu
[ $# -eq 1 ] || { echo "usage: $0 <branch-name>" >&2; exit 2; }
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
NAME="$1"; DEST="$(dirname "$ROOT")/mass80-wt/$NAME"
mkdir -p "$(dirname "$DEST")"
git -C "$ROOT" worktree add -q -b "$NAME" "$DEST" main
link() { [ -e "$ROOT/$1" ] && { mkdir -p "$(dirname "$DEST/$1")"; ln -sfn "$ROOT/$1" "$DEST/$1"; } || true; }
link .venv
for f in "$ROOT"/smartKeyboard_*.bin; do [ -e "$f" ] && ln -sfn "$f" "$DEST/$(basename "$f")"; done
link third_party/vendor_rom
link third_party/vendor_themes
link sdcard/themes
link sdcard/wallpaper
link third_party/device_dump
for f in "$ROOT"/tests/golden/stock_*.png; do [ -e "$f" ] && ln -sfn "$f" "$DEST/tests/golden/$(basename "$f")"; done
mkdir -p "$DEST/build"
[ -e "$ROOT/build/sdcard.img" ] && cp -c "$ROOT/build/sdcard.img" "$DEST/build/sdcard.img" 2>/dev/null || cp "$ROOT/build/sdcard.img" "$DEST/build/sdcard.img" 2>/dev/null || true
echo "$DEST"
