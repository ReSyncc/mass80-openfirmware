"""Golden frames for channel 2, files (docs/protocol/chan-2-files.md) -> docs/protocol/vectors/files.json.

These two also exercise COBS: a payload full of zeros and a zero-free run longer than one COBS block.
"""
from m80link import CH_FILES, REQ

CASES = [
    ('zeros_payload', CH_FILES, REQ, 0, 4, {'xfer': 0, 'off': 0, 'data': bytes(40)}),
    ('long_run_no_zero', CH_FILES, REQ, 300, 4, {'xfer': 1, 'off': 512, 'data': bytes([0xAB]) * 600}),
]
