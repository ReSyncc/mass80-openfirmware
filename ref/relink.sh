#!/bin/sh
# usage: ./relink.sh <undefs-file-relative-to-ref> <out.elf>   - relink build_og with another -u list
cd "$(dirname "$0")"
cp main/undefs.txt main/undefs.txt.keep
cp "$1" main/undefs.txt.new && mv main/undefs.txt.new main/undefs.txt
rm -f build_og/smartKeyboard.elf
docker run --rm -v "$PWD":/project -w /project espressif/idf:v5.5.1 sh -c \
  'cd build_og && ninja smartKeyboard.elf 2>&1 | tail -40'
RC=$?
[ -f build_og/smartKeyboard.elf ] && cp build_og/smartKeyboard.elf "$2" && cp build_og/smartKeyboard.map "$2.map"
mv main/undefs.txt.keep main/undefs.txt
exit $RC
