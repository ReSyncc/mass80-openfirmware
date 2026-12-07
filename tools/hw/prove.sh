#!/bin/sh
# prove.sh [--only PROOF]... : after tools/hw/update.sh put m80fw 0.2.0 on the keyboard, the proofs worth doing once,
# each a recorded result (PROVEN / FAILED / SKIPPED), none a STOP unless the keyboard is unhealthy: Enter flash mode
# from Settings (0.1.1-0.2.x: Settings -> About -> Enter flash mode; 0.3.0 and later: Settings -> Keyboard -> About ->
# Enter flash mode), the touch trace of a power-on, safe mode's Flash mode button, a finger at plug-in, a finger held on
# the home screen. Optional. Logs and prove.json in ~/m80-updates/<time>/. See tools/hw/README.md "Proving 0.2.0".
# Not confirmed on hardware (tested against fakes).
here=$(cd "$(dirname "$0")" && pwd)
PY=${PY:-$here/../../.venv/bin/python}
[ -x "$PY" ] || PY=python3
exec "$PY" "$here/hw_prove.py" "$@"
