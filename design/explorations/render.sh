#!/bin/zsh
# usage: render.sh <query> <w> <h> <outfile> [scale]
CH="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
D="$(cd "$(dirname "$0")" && pwd)"
"$CH" --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=${5:-2} --window-size=$2,$3 --virtual-time-budget=6000 --screenshot="$D/out/$4" "file://$D/directions.html?$1" >/dev/null 2>&1
