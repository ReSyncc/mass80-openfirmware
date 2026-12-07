#!/bin/sh
# suite: protocol vectors up to date
# lane: protocol
# speed: quick
# docs/protocol/vectors/*.json and docs/contracts/*/fixtures/vectors.json match their definitions (tools/m80link.py).
exec "$PY" tools/m80link.py --check
