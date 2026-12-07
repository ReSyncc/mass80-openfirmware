"""Golden frames for the gaps1 contract (docs/contracts/gaps1/README.md) -> fixtures/vectors.json.

Discovered by tools/m80link.py; the C, Rust and Python conformance tests load the generated file. Append only:
an existing vector's bytes never change. Names are unique across all vector files (prefix gaps1_<channel>_).
Each case: (name, chan, kind, seq, method, payload).

New methods and keys on existing channels:
  control (0)  GET key "ui.page" (method 7), PAGE_SHOWN (method 9, dev->host EVT)      README "Row 3"
  system (1)   SUBSCRIBE (method 2) as the device sends it from the stats section     README "Rows 10 and 11"
  files (2)    RENAME (method 9)                                                     README "Row 24"
  power (6)    REFRESH (method 7); the policy key "brightness" in POLICY_SET / _GET   README "Row 9", "Row 6"
"""
from m80link import CH_CONTROL, CH_SYSTEM, CH_FILES, REQ, RSP, EVT, ERR

CH_POWER = 6

GET, PAGE_SHOWN = 7, 9
SUBSCRIBE = 2
RENAME = 9
POLICY_SET, POLICY_GET, REFRESH = 2, 3, 7

POLICY = {'dim_after_s': 120, 'off_after_s': 300, 'dim_level': 15, 'on_lock': 'off', 'wake_on_touch': True,
          'touch_awake_s': 30, 'always_on_clock': False, 'pixel_shift': True, 'static_limit_s': 600}

CASES = [
    # ---- control: the page shown now (row 3)
    ('gaps1_control_get_ui_page_req', CH_CONTROL, REQ, 0x0301, GET, {'key': 'ui.page'}),
    ('gaps1_control_get_ui_page_rsp', CH_CONTROL, RSP, 0x0301, GET, {'value': 'home'}),
    ('gaps1_control_get_ui_page_old_err', CH_CONTROL, ERR, 0x0302, GET, {'code': 4, 'msg': 'unknown key'}),
    ('gaps1_control_page_shown_evt', CH_CONTROL, EVT, 0x0310, PAGE_SHOWN, {'page': 'stats'}),
    ('gaps1_control_page_shown_settings_evt', CH_CONTROL, EVT, 0x0311, PAGE_SHOWN, {'page': 'settings'}),

    # ---- system: the cadence of the stats section, asked for by the device (rows 10, 11)
    ('gaps1_system_subscribe_req', CH_SYSTEM, REQ, 0x0320, SUBSCRIBE, {'interval_ms': 2000}),
    ('gaps1_system_subscribe_default_req', CH_SYSTEM, REQ, 0x0321, SUBSCRIBE, {'interval_ms': 1000}),
    ('gaps1_system_subscribe_rsp', CH_SYSTEM, RSP, 0x0320, SUBSCRIBE, {}),

    # ---- files: rename and move (row 24)
    ('gaps1_files_rename_req', CH_FILES, REQ, 0x0330, RENAME, {'from': '/pictures/desk.jpg', 'to': '/wallpapers/desk.jpg'}),
    ('gaps1_files_rename_rsp', CH_FILES, RSP, 0x0330, RENAME, {}),
    ('gaps1_files_rename_not_found_err', CH_FILES, ERR, 0x0331, RENAME, {'code': 4, 'msg': 'not found'}),
    ('gaps1_files_rename_exists_err', CH_FILES, ERR, 0x0332, RENAME, {'code': 2, 'msg': 'to: already exists'}),
    ('gaps1_files_rename_no_parent_err', CH_FILES, ERR, 0x0333, RENAME, {'code': 4, 'msg': 'parent directory does not exist'}),
    ('gaps1_files_rename_inside_err', CH_FILES, ERR, 0x0334, RENAME, {'code': 2, 'msg': 'to: inside from'}),
    ('gaps1_files_rename_root_err', CH_FILES, ERR, 0x0335, RENAME, {'code': 5, 'msg': 'cannot rename the root'}),
    ('gaps1_files_rename_reserved_err', CH_FILES, ERR, 0x0336, RENAME, {'code': 5, 'msg': 'reserved path'}),
    ('gaps1_files_rename_old_err', CH_FILES, ERR, 0x0337, RENAME, {'code': 1, 'msg': 'unknown method'}),

    # ---- power: clear ghosting (row 9)
    ('gaps1_power_refresh_req', CH_POWER, REQ, 0x0340, REFRESH, None),
    ('gaps1_power_refresh_rsp', CH_POWER, RSP, 0x0340, REFRESH, {}),
    ('gaps1_power_refresh_not_on_err', CH_POWER, ERR, 0x0341, REFRESH, {'code': 3, 'msg': 'display not on'}),
    ('gaps1_power_refresh_busy_err', CH_POWER, ERR, 0x0342, REFRESH, {'code': 3, 'msg': 'busy'}),
    ('gaps1_power_refresh_old_err', CH_POWER, ERR, 0x0343, REFRESH, {'code': 1, 'msg': 'unknown method'}),

    # ---- power: brightness in the policy (row 6)
    ('gaps1_power_policy_set_brightness_req', CH_POWER, REQ, 0x0350, POLICY_SET, dict(POLICY, brightness=55)),
    ('gaps1_power_policy_set_brightness_err', CH_POWER, ERR, 0x0351, POLICY_SET, {'code': 2, 'msg': 'brightness'}),
    ('gaps1_power_policy_get_brightness_rsp', CH_POWER, RSP, 0x0352, POLICY_GET, dict(POLICY, brightness=80)),

    # ---- control: the power feature's answer to a keyboard brightness report it refuses (row 6; the request is
    # settings_device_changed_brightness_req, seq 0x0206; the ok answer is settings_device_changed_ok_rsp)
    ('gaps1_control_changed_brightness_refused_rsp', CH_CONTROL, RSP, 0x0206, 8, {'ok': False, 'reason': 'not a brightness'}),
]
