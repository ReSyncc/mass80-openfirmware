#!/bin/sh
# Derives the icon files Tauri needs that the design's final exports do not include
# (icon.icns, icon.ico, the Windows Store/Square logos) from design/assets/app-icon/final.
# macOS only (sips, iconutil). Copied verbatim by hand: 32x32, 64x64, 128x128, 128x128@2x, icon.png, source.png.
set -eu
cd "$(dirname "$0")/.."
F=../../design/assets/app-icon/final
I=src-tauri/icons
R() { echo "$F/app-icon-rounded-$1.png"; }

# Windows Store / Square logos: downscaled from the 512 px rounded export
for s in 30 44 71 89 107 142 150 284 310; do
  sips -z $s $s "$(R 512)" --out "$I/Square${s}x${s}Logo.png" >/dev/null
done
sips -z 50 50 "$(R 512)" --out "$I/StoreLogo.png" >/dev/null

# icon.icns: rounded PNGs; 512 and 512@2x use the full-bleed exports (macOS applies its own mask), per the design README
S=$(mktemp -d)/icon.iconset; mkdir -p "$S"
cp "$(R 16)"  "$S/icon_16x16.png";      cp "$(R 32)"  "$S/icon_16x16@2x.png"
cp "$(R 32)"  "$S/icon_32x32.png";      cp "$(R 64)"  "$S/icon_32x32@2x.png"
cp "$(R 128)" "$S/icon_128x128.png";    cp "$(R 256)" "$S/icon_128x128@2x.png"
cp "$(R 256)" "$S/icon_256x256.png";    cp "$F/app-icon-full-512.png"  "$S/icon_256x256@2x.png"
cp "$F/app-icon-full-512.png" "$S/icon_512x512.png"; cp "$F/app-icon-full-1024.png" "$S/icon_512x512@2x.png"
iconutil -c icns "$S" -o "$I/icon.icns"

# icon.ico: PNG-compressed entries 16, 24, 32, 48, 64, 256
python3 -I - "$F" "$I/icon.ico" <<'PY'
import struct, sys
f, out = sys.argv[1:3]
sizes = [16, 24, 32, 48, 64, 256]
data = [open(f"{f}/app-icon-rounded-{s}.png", "rb").read() for s in sizes]
hdr = struct.pack("<HHH", 0, 1, len(sizes))
off = 6 + 16 * len(sizes)
ents = b""
for s, d in zip(sizes, data):
    ents += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(d), off)
    off += len(d)
open(out, "wb").write(hdr + ents + b"".join(data))
PY
