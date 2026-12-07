#!/bin/sh
# suite: design tokens
# lane: protocol
# speed: quick
# design/tokens/** resolve and validate (pytest, design/tools/tests); the generated ui_tokens.h, tokens.css and
# docs/contracts/theme/fixtures/* are up to date; design docs and reference CSS name only existing tokens; the
# keyboard bitmap fonts measured from design/assets/fonts fit the flash budget and match measured.json; the
# generated design/assets/icons/lucide-icons.js is up to date. Python that opens vendored files runs isolated (-I).
set -e
cd "$(dirname "$0")/../.."
PY=${PY:-.venv/bin/python}
"$PY" -I -m pytest design/tools/tests -q -p no:cacheprovider
"$PY" tools/gen_tokens.py --check
"$PY" tools/gen_tokens.py --lint
"$PY" -I tools/gen_tokens.py --font-budget
"$PY" -I design/tools/build_icons.py --check
