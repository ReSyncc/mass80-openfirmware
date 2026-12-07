"""Golden frames for channel @chan@, @name@ (docs/contracts/@name@/channel.md) -> fixtures/vectors.json.

Discovered by tools/m80link.py; the C, Rust and Python conformance tests load the generated file. Append only:
an existing vector's bytes never change. Names must be unique across all vector files (prefix them with @name@_).
Each case: (name, chan, kind, seq, method, payload).
"""
from m80link import REQ, RSP, EVT, ERR  # noqa: F401

CHAN = @chan@

CASES = [
    # ('@name@_example_req', CHAN, REQ, 1, 1, {'key': 1}),
]
