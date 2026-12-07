#!/bin/sh
# suite: ui tests (vitest)
# lane: ui
# speed: quick
command -v npm >/dev/null 2>&1 || { echo "npm not installed"; exit 77; }
[ -d host/ui/node_modules ] || { echo "host/ui/node_modules missing (npm install in host/ui)"; exit 77; }
cd host/ui && exec npm test --silent
