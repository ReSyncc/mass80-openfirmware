"""Golden frames for channel 255, log (docs/protocol/chan-255-log.md) -> docs/protocol/vectors/log.json."""
from m80link import CH_LOG, EVT

CASES = [
    ('log_evt', CH_LOG, EVT, 42, 1, {'lvl': 3, 'tag': 'main', 'msg': 'hello'}),
]
