"""Golden frames for control method 8 CHANGED (docs/contracts/settings-device/channel.md) -> fixtures/vectors.json.

Discovered by tools/m80link.py; the C, Rust and Python conformance tests load the generated file. Append only:
an existing vector's bytes never change. Names are unique across all vector files (prefix settings_device_).
Each case: (name, chan, kind, seq, method, payload). CHANGED is a device-originated REQ on channel 0; the seq is
the device's own counter.
"""
from m80link import CH_CONTROL, REQ, RSP, ERR

CHANGED = 8

CASES = [
    ('settings_device_changed_theme_req', CH_CONTROL, REQ, 0x0201, CHANGED, {'key': 'theme', 'value': 'paper'}),
    ('settings_device_changed_ok_rsp', CH_CONTROL, RSP, 0x0201, CHANGED, {'ok': True}),
    ('settings_device_changed_rejected_rsp', CH_CONTROL, RSP, 0x0202, CHANGED, {'ok': False, 'reason': 'unknown theme'}),
    ('settings_device_changed_awake_req', CH_CONTROL, REQ, 0x0203, CHANGED,
     {'key': 'power.override', 'value': {'mode': 'awake', 'for_s': 3600}}),
    ('settings_device_changed_sleep_req', CH_CONTROL, REQ, 0x0204, CHANGED,
     {'key': 'power.override', 'value': {'mode': 'sleep'}}),
    ('settings_device_changed_none_req', CH_CONTROL, REQ, 0x0205, CHANGED,
     {'key': 'power.override', 'value': {'mode': 'none'}}),
    ('settings_device_changed_brightness_req', CH_CONTROL, REQ, 0x0206, CHANGED, {'key': 'brightness', 'value': 55}),
    ('settings_device_changed_unknown_key_err', CH_CONTROL, ERR, 0x0206, CHANGED, {'code': 4, 'msg': 'unknown key'}),
    ('settings_device_changed_bad_payload_err', CH_CONTROL, ERR, 0x0207, CHANGED, {'code': 2, 'msg': 'key'}),
    ('settings_device_changed_busy_err', CH_CONTROL, ERR, 0x0208, CHANGED, {'code': 3, 'msg': 'busy'}),
    ('settings_device_changed_old_service_err', CH_CONTROL, ERR, 0x0209, CHANGED, {'code': 1, 'msg': 'unknown method'}),
]
