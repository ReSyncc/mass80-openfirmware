#!/bin/sh
# Run every test suite and print a summary table. Exit status is non-zero if any suite fails.
#
#   tools/test-all.sh                every suite: C host tests, protocol vectors, Rust fmt/clippy/tests, UI tests + lint,
#                                    Tauri bridge tests, emulator end-to-end tests, cross-stack (m80d <-> emulated m80fw)
#   tools/test-all.sh --quick        only the quick suites (~1 min): no emulator, cross-stack or Tauri bridge
#   tools/test-all.sh --lane LANE    only that lane's suites (repeatable): protocol | firmware | service | ui | crossstack
#   tools/test-all.sh --build        (re)build the firmware in the ESP-IDF container first (combinable with the others)
#   tools/test-all.sh --list         list the discovered suites and exit
#
# Suites are discovered, not listed here: every tools/test.d/*.sh runs, in file-name order, from the repository root
# with $PY set to the Python to use. A suite file declares itself in its header comment
#     # suite: NAME        # lane: LANE        # speed: quick|slow
# and exits 77 to report SKIP, with the reason as its last output line (e.g. cargo or node_modules missing). Steps
# whose tools are missing are SKIP, not FAIL; without firmware/build/m80fw.bin the custom-firmware emulator tests and
# the cross-stack suite skip themselves (pytest reports them as skipped). Pass --build to make sure they run.
set -u
cd "$(dirname "$0")/.."
PY=${PY:-.venv/bin/python}
export PY
QUICK=0
BUILD=0
LIST=0
LANES=""
while [ $# -gt 0 ]; do
    case "$1" in
        --quick) QUICK=1 ;;
        --build) BUILD=1 ;;
        --list) LIST=1 ;;
        --lane) shift; [ $# -gt 0 ] || { echo "--lane needs a value" >&2; exit 2; }; LANES="$LANES $1" ;;
        --lane=*) LANES="$LANES ${1#--lane=}" ;;
        -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done

# meta FILE KEY: the value of "# KEY: value" in a suite file's header
meta() { sed -n "s/^# $2: *//p" "$1" | head -1; }

if [ "$LIST" -eq 1 ]; then
    for f in tools/test.d/*.sh; do
        printf '%-26s %-11s %-6s %s\n' "$(basename "$f")" "$(meta "$f" lane)" "$(meta "$f" speed)" "$(meta "$f" suite)"
    done
    exit 0
fi

SUMMARY=$(mktemp "${TMPDIR:-/tmp}/m80-test-all.XXXXXX")
trap 'rm -f "$SUMMARY" "$SUMMARY.out" "$SUMMARY.rc"' EXIT INT TERM
fail=0
t_all=$(date +%s)

# step NAME CMD... : run, stream output, record PASS/FAIL/SKIP, duration and a one-line result note
step() {
    name=$1; shift
    printf '\n==== %s\n' "$name"
    t0=$(date +%s)
    # keep the output on the terminal and in a file (for the note); exit status via a side file
    { "$@"; echo $? > "$SUMMARY.rc"; } 2>&1 | tee "$SUMMARY.out"
    rc=$(cat "$SUMMARY.rc"); rm -f "$SUMMARY.rc"
    dt=$(( $(date +%s) - t0 ))
    note=$(grep -E '^(=+ )?[0-9]+ (passed|failed|skipped|error)' "$SUMMARY.out" | tail -1 | sed 's/=//g; s/^ *//; s/ *$//')
    [ -z "$note" ] && note=$(grep -E '^[0-9]+ tests, [0-9]+ checks|^golden vectors up to date' "$SUMMARY.out" | tail -1)
    [ -z "$note" ] && note=$(grep -E '^ *Tests +[0-9]+ (passed|failed)' "$SUMMARY.out" | tail -1 | sed 's/^ *//; s/  */ /g')
    [ -z "$note" ] && note=$(grep -E '^test result:' "$SUMMARY.out" | awk '{p+=$4; f+=$6} END {if (NR) printf "%d passed, %d failed (%d binaries)", p, f, NR}')
    if [ "$rc" -eq 0 ]; then
        res=PASS
    elif [ "$rc" -eq 77 ]; then
        res=SKIP; dt=-; note=$(grep -v '^ *$' "$SUMMARY.out" | tail -1)
    else
        res=FAIL; fail=1
    fi
    printf '%s\t%s\t%ss\t%s\n' "$name" "$res" "$dt" "$note" >> "$SUMMARY"
}

skip() {
    printf '\n==== %s: SKIP (%s)\n' "$1" "$2"
    printf '%s\tSKIP\t-\t%s\n' "$1" "$2" >> "$SUMMARY"
}

if [ "$BUILD" -eq 1 ]; then
    step "firmware build (ESP-IDF container)" firmware/build.sh
fi

for f in tools/test.d/*.sh; do
    name=$(meta "$f" suite); lane=$(meta "$f" lane); speed=$(meta "$f" speed)
    [ -n "$name" ] || name=$(basename "$f")
    if [ -n "$LANES" ]; then
        case " $LANES " in *" $lane "*) ;; *) continue ;; esac
    fi
    if [ "$QUICK" -eq 1 ] && [ "$speed" = slow ]; then
        skip "$name" "--quick"
        continue
    fi
    step "$name" sh "$f"
done

printf '\n==== summary (%ss total)\n' "$(( $(date +%s) - t_all ))"
awk -F '\t' '{ printf "%-40s %-5s %6s  %s\n", $1, $2, $3, $4 }' "$SUMMARY"
if [ "$fail" -ne 0 ]; then
    echo "FAILED"
    exit 1
fi
echo "all steps passed"
