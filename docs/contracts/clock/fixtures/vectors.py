"""Golden frames for the clock contract (docs/contracts/clock/channel.md) -> fixtures/vectors.json.

Discovered by tools/m80link.py; the C, Rust and Python conformance tests load the generated file. Append only: an
existing vector's bytes never change. Names are unique across all vector files (prefix clock_).
Each case: (name, chan, kind, seq, method, payload). Everything is on control channel 0:
  INFO (4)       the optional key "clock" in m80fw's answer          channel.md "INFO"
  TIME_SET (3)   the unchanged answer; a time before the floor         channel.md "TIME_SET"
  SET (6), GET (7)  the keyboard-wide keys clock.h12, power.unlinked_off_s
  CHANGED (8)    device REQs for the two keys (the device's own seq), and the acknowledgement
fixtures/gen_fixtures.py writes the same payloads readable into wire_examples.json.
"""
from m80link import CH_CONTROL, REQ, RSP, ERR

TIME_SET, INFO, SET, GET, CHANGED = 3, 4, 6, 7, 8


def info(reset_reason, uptime_ms, clock):
    """INFO as m80fw 0.3.0 sends it (the keys of info_rsp_panel, without `build`), plus `clock`."""
    return {'uptime_ms': uptime_ms, 'heap_free': 336919, 'psram_free': 33054836, 'sd_total': 0, 'sd_free': 0,
            'brightness': 80, 'boot_id': 7, 'boot_count': 1, 'reset_reason': reset_reason,
            'panel': {'early': 0xDF, 'late': None, 'seen': 0xDF, 'armed': True}, 'fw_ver': '0.3.0', 'pogo': 0xDF,
            'clock': clock}


CASES = [
    # ---- INFO "clock" (channel.md "INFO")
    ('clock_info_rsp_none', CH_CONTROL, RSP, 0x0401, INFO,
     info('poweron', 4200, {'state': 'none', 'set_ms': None, 'skew_ms': None, 'span_s': None})),
    ('clock_info_rsp_kept', CH_CONTROL, RSP, 0x0402, INFO,
     info('sw', 4800, {'state': 'kept', 'set_ms': 1794413598750, 'skew_ms': 35, 'span_s': 3600})),
    ('clock_info_rsp_synced', CH_CONTROL, RSP, 0x0403, INFO,
     info('sw', 5100, {'state': 'synced', 'set_ms': 1794500000000, 'skew_ms': -1250, 'span_s': 86400})),

    # ---- TIME_SET: the answer as a frame (unchanged) and a time before the floor (applied, not kept)
    ('clock_time_set_rsp', CH_CONTROL, RSP, 7, TIME_SET, {}),
    ('clock_time_set_before_floor', CH_CONTROL, REQ, 0x0410, TIME_SET, {'unix_ms': 1735689600000, 'tz_min': 0}),

    # ---- clock.h12 (channel.md "Settings keys")
    ('clock_get_h12_req', CH_CONTROL, REQ, 0x0420, GET, {'key': 'clock.h12'}),
    ('clock_get_h12_rsp', CH_CONTROL, RSP, 0x0420, GET, {'value': False}),
    ('clock_set_h12_req', CH_CONTROL, REQ, 0x0421, SET, {'key': 'clock.h12', 'value': True}),
    ('clock_set_h12_rsp', CH_CONTROL, RSP, 0x0421, SET, {}),
    ('clock_set_h12_err', CH_CONTROL, ERR, 0x0422, SET, {'code': 2, 'msg': 'clock.h12'}),

    # ---- power.unlinked_off_s
    ('clock_get_unlinked_off_req', CH_CONTROL, REQ, 0x0430, GET, {'key': 'power.unlinked_off_s'}),
    ('clock_get_unlinked_off_rsp', CH_CONTROL, RSP, 0x0430, GET, {'value': 1800}),
    ('clock_set_unlinked_off_req', CH_CONTROL, REQ, 0x0431, SET, {'key': 'power.unlinked_off_s', 'value': 900}),
    ('clock_set_unlinked_off_rsp', CH_CONTROL, RSP, 0x0431, SET, {}),
    ('clock_set_unlinked_off_err', CH_CONTROL, ERR, 0x0432, SET, {'code': 2, 'msg': 'power.unlinked_off_s'}),

    # ---- CHANGED from the keyboard (device REQs, the device's own seq) and the acknowledgement (README R4)
    ('clock_changed_h12_req', CH_CONTROL, REQ, 0x0440, CHANGED, {'key': 'clock.h12', 'value': True}),
    ('clock_changed_h12_rsp', CH_CONTROL, RSP, 0x0440, CHANGED, {'ok': True}),
    ('clock_changed_unlinked_off_req', CH_CONTROL, REQ, 0x0441, CHANGED, {'key': 'power.unlinked_off_s', 'value': 0}),
]
