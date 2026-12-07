"""Golden frames for channel 6, power (docs/contracts/power/channel.md) -> fixtures/vectors.json.

Discovered by tools/m80link.py; the C, Rust and Python conformance tests load the generated file. Append only:
an existing vector's bytes never change. Names must be unique across all vector files (prefix them with power_).
Each case: (name, chan, kind, seq, method, payload).
"""
from m80link import REQ, RSP, EVT, ERR  # noqa: F401

CHAN = 6

POLICY = {'dim_after_s': 120, 'off_after_s': 300, 'dim_level': 15, 'on_lock': 'off', 'wake_on_touch': True,
          'touch_awake_s': 30, 'always_on_clock': False, 'pixel_shift': True, 'static_limit_s': 600}

CASES = [
    ('power_user_state_active', CHAN, EVT, 10, 1, {'state': 'active', 'idle_s': 0}),
    ('power_user_state_idle', CHAN, EVT, 11, 1, {'state': 'idle', 'idle_s': 180}),
    ('power_user_state_display_off', CHAN, EVT, 12, 1, {'state': 'display_off', 'idle_s': 600}),
    ('power_policy_set_req', CHAN, REQ, 20, 2, POLICY),
    ('power_policy_set_rsp', CHAN, RSP, 20, 2, {}),
    ('power_policy_set_err', CHAN, ERR, 21, 2, {'code': 2, 'msg': 'dim_after_s'}),
    ('power_policy_get_req', CHAN, REQ, 22, 3, None),
    ('power_policy_get_rsp', CHAN, RSP, 22, 3, POLICY),
    ('power_display_evt_dim', CHAN, EVT, 30, 4, {'state': 'dim', 'why': 'timer', 't_ms': 123456}),
    ('power_display_evt_off', CHAN, EVT, 31, 4, {'state': 'off', 'why': 'host_display_off', 't_ms': 130000}),
    ('power_override_req', CHAN, REQ, 40, 5, {'mode': 'awake', 'for_s': 3600}),
    ('power_history_rsp', CHAN, RSP, 41, 6, {'events': [{'state': 'on', 'why': 'touch', 't_ms': 5000}, {'state': 'off', 'why': 'timer', 't_ms': 1000}]}),
]
