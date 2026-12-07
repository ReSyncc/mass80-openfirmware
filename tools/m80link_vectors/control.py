"""Golden frames for channel 0, control (docs/protocol/chan-0-control.md) -> docs/protocol/vectors/control.json.

Append only: an existing vector's bytes never change. Each case: (name, chan, kind, seq, method, payload).
"""
from m80link import CH_CONTROL, REQ, RSP, ERR

CASES = [
    ('ping_req', CH_CONTROL, REQ, 0x0102, 2, 'hi'),
    ('ping_empty', CH_CONTROL, REQ, 1, 2, None),
    ('hello_req', CH_CONTROL, REQ, 1, 1, {'proto': 1, 'host': 'm80d', 'host_ver': '0.1.0', 'max_frame': 4096}),
    ('hello_rsp', CH_CONTROL, RSP, 1, 1, {'proto': 1, 'fw': 'm80fw', 'fw_ver': '0.1.0', 'device_id': bytes(range(6)),
                                          'max_frame': 4096, 'caps': ['stats']}),
    ('time_set', CH_CONTROL, REQ, 7, 3, {'unix_ms': 1794500000000, 'tz_min': -480}),
    ('err_unknown_method', CH_CONTROL, ERR, 9, 999, {'code': 1, 'msg': 'unknown method'}),
    # --- v1 clarifications (docs/protocol/chan-0-control.md). ---
    ('hello_req_session', CH_CONTROL, REQ, 2, 1, {'proto': 1, 'host': 'm80d', 'host_ver': '0.2.0', 'max_frame': 4096,
                                                  'host_id': bytes(range(0xA0, 0xB0)), 'host_name': 'studio-mac',
                                                  'profile_rev': bytes(range(1, 9))}),
    ('hello_rsp_boot_id', CH_CONTROL, RSP, 2, 1, {'proto': 1, 'fw': 'm80fw', 'fw_ver': '0.2.0', 'device_id': bytes(range(6)),
                                                  'max_frame': 4096, 'caps': ['stats'], 'boot_id': 0x8E3A0001}),
    ('info_rsp_boot_id', CH_CONTROL, RSP, 3, 4, {'uptime_ms': 123456, 'heap_free': 312000, 'psram_free': 29360128,
                                                 'sd_total': 536870912, 'sd_free': 268435456, 'brightness': 80,
                                                 'boot_id': 0x8E3A0001}),
    ('time_set_posix_tz', CH_CONTROL, REQ, 8, 3, {'unix_ms': 1794500000000, 'tz_min': -420, 'tz': 'MST7MDT,M3.2.0,M11.1.0'}),
    # --- INFO as m80fw sends it: safe-mode keys, hw-align's `panel`, and the extras `fw_ver` and `pogo` (hosts keep
    # unknown keys: m80d passes them through to IPC status `extra`). ---
    ('info_rsp_panel', CH_CONTROL, RSP, 4, 4, {'uptime_ms': 31000, 'heap_free': 336919, 'psram_free': 33054836,
                                               'sd_total': 0, 'sd_free': 0, 'brightness': 80, 'boot_id': 1,
                                               'boot_count': 0, 'reset_reason': 'poweron',
                                               'panel': {'early': 0xDF, 'late': 0xDF, 'seen': 0xDF, 'armed': True},
                                               'fw_ver': '0.1.0', 'pogo': 0xDF}),
]
