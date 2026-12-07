"""Golden frames for the device-diagnostics additions -> docs/protocol/vectors/diag.json: the optional keys of the
channel 255 LINE event and its drop marker (docs/protocol/chan-255-log.md), and the optional "build" key of the
control HELLO response and INFO (docs/protocol/chan-0-control.md).

They are not in log.json / control.json: those files' typed round-trip tests (host/crates/m80-proto/tests/
golden_log.rs, golden_control.rs) need a typed mapping for every vector there, and the typed host decoders do not model
these keys -- hosts ignore them (forward compatibility), which is the point of making them optional. The framing
conformance tests of every implementation discover this file like any other.

Append only: an existing vector's bytes never change. Each case: (name, chan, kind, seq, method, payload).
"""
from m80link import CH_CONTROL, CH_LOG, EVT, RSP

BUILD = '5e2ef88e1234abcd-hw'      # first 16 hex digits of the image's ELF SHA-256, '-', the build profile

CASES = [
    ('log_line_ms', CH_LOG, EVT, 7, 1, {'lvl': 3, 'tag': 'safemode', 'ms': 30012,
                                         'msg': 'boot confirmed (30 s healthy: UI and link tasks alive)'}),
    ('log_line_trunc', CH_LOG, EVT, 8, 1, {'lvl': 2, 'tag': 'flood', 'ms': 1234, 'trunc': True,
                                           'msg': 'x' * 177 + '...'}),
    ('log_dropped', CH_LOG, EVT, 9, 1, {'lvl': 2, 'tag': 'logfwd', 'msg': '37 log lines dropped here', 'dropped': 37}),
    ('hello_rsp_build', CH_CONTROL, RSP, 4, 1, {'proto': 1, 'fw': 'm80fw', 'fw_ver': '0.1.0',
                                                'device_id': bytes(range(6)), 'max_frame': 4096, 'caps': ['stats'],
                                                'boot_id': 0x8E3A0001, 'build': BUILD}),
    ('info_rsp_build', CH_CONTROL, RSP, 5, 4, {'uptime_ms': 41000, 'heap_free': 312000, 'psram_free': 29360128,
                                               'sd_total': 536870912, 'sd_free': 268435456, 'brightness': 80,
                                               'boot_id': 0x8E3A0001, 'boot_count': 0, 'reset_reason': 'poweron',
                                               'build': BUILD}),
]
