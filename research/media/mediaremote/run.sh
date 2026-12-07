#!/bin/sh
# Build mr_probe as a CLI and as a dylib, then run it in a chosen host.
#   ./run.sh build
#   ./run.sh cli   <mode> [args]     # plain third-party CLI process
#   ./run.sh perl  <mode> [args]     # inside /usr/bin/perl (Apple platform binary) via DynaLoader
#   ./run.sh jxa                     # osascript JavaScript: MRNowPlayingRequest from inside osascript
#   ./run.sh helper                  # np_helper.dylib inside perl: JSON lines on stdout until stdin closes
# Build output goes to ../build/mediaremote (git-ignored).
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$HERE/../build/mediaremote"
cmd="${1:-}"; shift || true
case "$cmd" in
  build)
    mkdir -p "$OUT"
    clang -fobjc-arc -O1 -Wall -framework Foundation "$HERE/mr_probe.m" -o "$OUT/mr_probe"
    # arm64 + arm64e: an arm64e host (perl's arm64e slice) may refuse a plain arm64 image.
    clang -fobjc-arc -O1 -Wall -framework Foundation -dynamiclib -DMRPROBE_DYLIB -arch arm64 -arch arm64e \
      "$HERE/mr_probe.m" -o "$OUT/mr_probe.dylib"
    clang -fobjc-arc -O1 -Wall -framework Foundation -dynamiclib -arch arm64 -arch arm64e \
      "$HERE/np_helper.m" -o "$OUT/np_helper.dylib"
    ls -l "$OUT" ;;
  helper)
    exec /usr/bin/perl -e 'use DynaLoader;
      my $l = DynaLoader::dl_load_file($ARGV[0], 0) or die DynaLoader::dl_error();
      &{DynaLoader::dl_install_xsub("main::m80np", DynaLoader::dl_find_symbol($l, "m80np_xs"))}();' "$OUT/np_helper.dylib" ;;
  cli)  exec "$OUT/mr_probe" "$@" ;;
  perl)
    MRPROBE_ARGS="$*" exec /usr/bin/perl -e '
      use DynaLoader;
      my $lib = DynaLoader::dl_load_file($ARGV[0], 0) or die "dl_load_file: " . DynaLoader::dl_error() . "\n";
      my $sym = DynaLoader::dl_find_symbol($lib, "mrprobe_xs") or die "dl_find_symbol: " . DynaLoader::dl_error() . "\n";
      &{DynaLoader::dl_install_xsub("main::mrprobe", $sym)}();' "$OUT/mr_probe.dylib" ;;
  jxa)  exec /usr/bin/osascript -l JavaScript "$HERE/now_playing.jxa.js" "$@" ;;
  *) sed -n '2,7p' "$0"; exit 2 ;;
esac
