"""Cross-stack, settings_device (docs/contracts/settings-device): a setting changed on the emulated keyboard's Settings
page is reported to the real m80d (control method 8, CHANGED), which applies it through the owning feature's handler
and answers -- the contract's two v1 paths that need no SD card:

* Brightness: since gaps1 "Row 6" the power feature owns it: m80d applies the reported level to the active power
  slot (`power.get` `policy.brightness`) and answers ok; the keyboard keeps its value, the desktop also sees it in
  `status` (INFO, refreshed every 10 s). (Before row 6 nobody owned it and m80d answered ERR 4 "unknown key".)
* Keep awake (P6 end to end, docs/contracts/power/README.md): the keyboard's awake of 3600 s is reported as
  power.override; m80d's handler sends OVERRIDE awake inside `apply` and answers ok within the device's 10 s; the
  device's override becomes the link's; Cancel on the desktop (power.override none) turns the keyboard's switch off.

Uses the session-wide `stack` and restores its display state (harness.SESSION_POLICY + `awake`, Home) afterwards,
also after a failure. Taps go through the emulated touch controller; row positions come from the firmware
(dbg.settings_ui: each row's y and h on the page now showing)."""
import pytest

from harness import backlight_duty, now_ms


def _settings_page(stack):
    d = stack.m80d
    d.ipc.call('settings.set', {'key': 'dbg.screen', 'value': 'settings'})
    stack.wait(lambda: d.get('dbg.screen') == 'settings', 'the Settings page shows')
    return stack.wait(lambda: d.get('dbg.settings_ui')['rows'], 'the Settings rows built')


def _home(stack):
    d = stack.m80d
    d.ipc.call('settings.set', {'key': 'dbg.screen', 'value': 'home'})
    stack.wait(lambda: d.get('dbg.screen') == 'home', 'Home shows')


@pytest.fixture(autouse=True)
def _session_state(request, stack):
    yield
    try:
        _home(stack)
        stack.hold_session_power_state()
    except Exception as e:  # noqa: BLE001 - the test's own failure is the one to report
        print(f'could not restore the session state: {e!r}')


def _tap(stack, xy):
    with stack.device.locked() as kb:
        kb.tap(*xy)


def _reports(d):
    return d.ipc.call('settings_device.get')['recent']


def _new_report(stack, n, key):
    d = stack.m80d
    def got():
        r = _reports(d)
        return r[0] if len(r) > n and r[0]['key'] == key else None
    return stack.wait(got, f'm80d answered a {key} report')


def test_brightness_from_the_keyboard_goes_to_the_power_policy(stack):
    """gaps1 "Row 6": the power feature owns brightness. A Brightness change on the keyboard is reported (CHANGED
    `brightness`) and m80d applies it to the active slot as `power.set_policy {"policy": {"brightness"}}` would:
    answered ok, `power.get` `policy.brightness` holds it, the keyboard keeps its value and the backlight duty is that
    level. This firmware's POLICY_GET has no `brightness` (the firmware half of row 6 is not built), so m80d also
    tells it the level with control SET `brightness` after the POLICY_SET (the hand-off for an earlier firmware); the
    level stays the keyboard's either way. The `{"policy"}` notification is not checked (the harness's IPC client
    skips notifications)."""
    d = stack.m80d
    assert 'brightness' in d.ipc.call('settings_device.get')['keys']          # the power feature's handler
    slot0 = d.ipc.call('power.get')['policy']['brightness']                  # the session's slot: null (sets none)
    level0 = d.get('brightness')
    rows = _settings_page(stack)
    band = rows['brightness']['y'] + 76                                       # the slider band (row y + 48 .. 104)
    n, sent0 = len(_reports(d)), d.get('dbg.settings')['sent']
    try:
        _tap(stack, (100, band))                                              # a lower level than the session's
        r = _new_report(stack, n, 'brightness')
        level = d.get('brightness')
        assert level != level0 and r['value'] == level, (level0, level, r)
        assert (r['outcome'], r['reason']) == ('ok', None), r
        s = d.get('dbg.settings')
        assert (s['pending'], s['sent'], s['toast']) == ([], sent0 + 1, None), s  # answered in time, no retry
        p = stack.wait(lambda: (lambda p: p if p['policy']['brightness'] == level else None)(d.ipc.call('power.get')),
                       'power.get policy.brightness is the keyboard level')
        assert p['scope'] == p['slot'], p                                     # the active slot
        assert d.get('dbg.settings_ui')['rows']['brightness']['level'] == level   # the keyboard keeps its value
        stack.wait(lambda: d.status()['link']['device']['status'].get('brightness') == level,
                   'status shows the new level (INFO)', timeout=15)
        _home(stack)
        stack.settle_lit()                                                    # (power limit 100: duty = user level)
        with stack.device.locked() as kb:
            assert kb.m.ledc.duty(0) == backlight_duty(level)
    finally:
        d.ipc.call('power.set_policy', {'policy': {'brightness': slot0}})    # the slot sets none again
        d.ipc.call('settings.set', {'key': 'brightness', 'value': level0})    # the session's level again
    assert d.ipc.call('power.get')['policy']['brightness'] == slot0 and d.get('brightness') == level0


def test_keep_awake_on_the_keyboard_goes_through_m80d_p6(stack):
    d = stack.m80d
    d.ipc.call('power.override', {'mode': 'none'})                           # the session's awake off first
    stack.wait(lambda: d.get('dbg.power')['override'] == 'none', 'no override on the device')
    rows = _settings_page(stack)
    stack.wait(lambda: d.get('dbg.settings_ui')['rows']['keep_awake']['level'] == 0, 'Keep awake off')
    ka = rows['keep_awake']
    n, sent0 = len(_reports(d)), d.get('dbg.settings')['sent']
    _tap(stack, (240, ka['y'] + ka['h'] // 2))                                # on: a keyboard awake of 3600 s
    r = _new_report(stack, n, 'power.override')
    t = now_ms()
    assert r['outcome'] == 'ok' and r['value']['mode'] == 'awake', r
    assert set(r['value']) == {'mode', 'for_s'} and 3500 <= r['value']['for_s'] <= 3600, r
    s = d.get('dbg.settings')
    assert (s['pending'], s['sent']) == ([], sent0 + 1), s                   # answered in time: one request
    p = stack.wait(lambda: (lambda p: p if p['ovr_origin'] == 'link' else None)(d.get('dbg.power')),
                   "the device's override is the link's (OVERRIDE from m80d)")
    assert (p['override'], p['state']) == ('awake', 'on'), p
    o = d.ipc.call('power.get')['override']
    assert o['mode'] == 'awake' and abs(o['until_ms'] - (t + r['value']['for_s'] * 1000)) < 30_000, (o, t, r)
    assert d.get('dbg.settings_ui')['rows']['keep_awake']['level'] == 1
    d.ipc.call('power.override', {'mode': 'none'})                           # Cancel on the desktop
    stack.wait(lambda: d.get('dbg.settings_ui')['rows']['keep_awake']['level'] == 0, 'the switch turned off')
    p = d.get('dbg.power')
    assert (p['override'], p['ovr_origin']) == ('none', None), p
    assert d.ipc.call('power.get')['override'] is None
    assert len(_reports(d)) == n + 1                                         # the cancel was not reported back
