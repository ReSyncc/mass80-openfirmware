#!/bin/sh
# Build testplayer and generate its silent WAV (10 s, 8 kHz mono, all zero samples) with system tools only.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$HERE/../build/testplayer"
mkdir -p "$OUT"
swiftc -O -o "$OUT/testplayer" "$HERE/testplayer.swift"
# A plain 16-bit PCM WAV of silence: header + zero samples (the repo's .venv Python, standard library only).
"$HERE/../../../.venv/bin/python" - "$OUT/silent.wav" <<'EOF'
import struct, sys
rate, secs = 8000, 10
data = b"\0\0" * rate * secs
hdr = b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, rate, rate * 2, 2, 16) + b"data" + struct.pack("<I", len(data))
open(sys.argv[1], "wb").write(hdr + data)
EOF
ls -l "$OUT"
