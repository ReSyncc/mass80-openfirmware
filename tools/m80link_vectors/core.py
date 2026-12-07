"""Golden frames for rules that belong to no single channel (docs/protocol/README.md) -> docs/protocol/vectors/core.json."""
from m80link import ERR

CASES = [
    # v1 clarifications: a REQ on a channel nobody serves gets ERR 1 "unknown channel".
    ('err_unknown_channel', 42, ERR, 5, 1, {'code': 1, 'msg': 'unknown channel'}),
]
