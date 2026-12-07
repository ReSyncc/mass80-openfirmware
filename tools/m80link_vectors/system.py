"""Golden frames for channel 1, system (docs/protocol/chan-1-system.md) -> docs/protocol/vectors/system.json."""
from m80link import CH_SYSTEM, EVT

CASES = [
    ('stats_evt', CH_SYSTEM, EVT, 65535, 1, {'cpu': 123, 'cpu_mhz': 3200, 'cpu_temp': 455, 'gpu': 0, 'mem_used': 8123,
                                             'mem_total': 32768, 'net_up': 1024, 'net_down': 1048576}),
]
