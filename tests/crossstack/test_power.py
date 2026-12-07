"""Cross-stack, power: the real m80d drives the emulated firmware's display sleep (contract docs/contracts/power).

The harness runs m80d with `[power] idle_source = "none"`, so nothing here depends on this machine's real idle
state: the device follows its own timers, and policy and overrides still go through m80d (they do not depend on
idle detection). The session holds harness.SESSION_POLICY plus an `awake` override (conftest); each test here
changes them and restores them before it ends -- also when it fails half-way (`_session_state_after_failure`), so a
failure here is reported here and not as "device lit and still" timeouts in the files that run after this one.

Display off is the board's display-off path (docs/contracts/hw-align/README.md B5): the backlight alone by default
(the panel is told nothing and keeps refreshing, as the vendor firmware does); DCS display-off + sleep-in, and a
panel re-initialisation on wake, only with the run-time switch `dbg.panel_sleep` on.
"""
import pytest

from harness import SESSION_POLICY, backlight_duty

SLPIN, SLPOUT, DISPOFF, DISPON = 0x10, 0x11, 0x28, 0x29


def _panel_sleep(stack, on):
    stack.m80d.ipc.call('settings.set', {'key': 'dbg.panel_sleep', 'value': {'on': on}})


@pytest.fixture(autouse=True)
def _session_state_after_failure(request, stack):
    yield
    rep = getattr(request.node, 'rep_call', None)
    if rep is not None and rep.failed:
        try:
            _panel_sleep(stack, False)
            stack.hold_session_power_state()
        except Exception as e:  # noqa: BLE001 - the test's own failure is the one to report
            print(f'could not restore the session power state after the failure: {e!r}')


def _display(stack):
    return (stack.m80d.ipc.call('power.get').get('display') or {}).get('state')


def _dbg(stack):
    return stack.m80d.get('dbg.power')


def _applied_policy_line(stack):
    """The device logs the policy it applied whenever it changes (power_esp.c on_policy)."""
    lines = stack.device.uart_lines('power: policy:')
    return lines[-1] if lines else ''


def _dcs_since(kb, t_ms):
    """Panel sleep/wake DCS commands the firmware sent since virtual time t_ms, in order."""
    return [d[0] for ms, _dt, d in kb.m.panel.commands
            if ms >= t_ms and d and d[0] in (SLPIN, SLPOUT, DISPOFF, DISPON)]


def test_brightness_in_the_policy_reaches_the_backlight(stack):
    """gaps1 "Row 6" from the desktop: `power.set_policy {"policy": {"brightness": 30}}` -> the device's level is 30
    (control GET, INFO) and the backlight duty is that level. This firmware's POLICY_GET has no `brightness` (the
    firmware half of row 6 is not built; POLICY_SET ignores the unknown key, power channel.md), so the level arrives
    through m80d's hand-off for an earlier firmware: control SET `brightness` after each POLICY_SET whose policy has
    one -- also after a later POLICY_SET for another key (the slot keeps it; m80d sends POLICY_SET only when the policy
    in effect changes). `{"brightness": null}` makes the slot set none again."""
    d = stack.m80d
    level0 = d.get('brightness')
    assert d.ipc.call('power.get')['policy']['brightness'] is None          # the session's slot sets none
    want = 30 if level0 != 30 else 31
    try:
        r = d.ipc.call('power.set_policy', {'policy': {'brightness': want}})
        assert r['policy']['brightness'] == want and r['slot'] == d.ipc.call('power.get')['scope'], r
        stack.wait(lambda: d.get('brightness') == want, f'the device level {want}')
        stack.wait(lambda: d.status()['link']['device']['status'].get('brightness') == want, 'INFO brightness',
                   timeout=15)
        stack.settle_lit()                                                  # (power limit 100: duty = user level)
        with stack.device.locked() as kb:
            assert kb.m.ledc.duty(0) == backlight_duty(want)
        d.ipc.call('settings.set', {'key': 'brightness', 'value': level0})  # a raw device setting, not stored ...
        assert d.ipc.call('power.get')['policy']['brightness'] == want
        # ... the next POLICY_SET (sent when the policy in effect changes) restores it
        d.ipc.call('power.set_policy', {'policy': {'dim_after_s': SESSION_POLICY['dim_after_s'] - 1}})
        stack.wait(lambda: d.get('brightness') == want, 'the slot level after the next POLICY_SET')
    finally:
        d.ipc.call('power.set_policy', {'policy': SESSION_POLICY})
        d.ipc.call('power.set_policy', {'policy': {'brightness': None}})
        d.ipc.call('settings.set', {'key': 'brightness', 'value': level0})
    assert d.ipc.call('power.get')['policy']['brightness'] is None and d.get('brightness') == level0


def _refresh(d):
    """power.refresh: None when answered, else the error text."""
    try:
        d.ipc.call('power.refresh')
        return None
    except RuntimeError as e:
        return str(e)


def test_clear_ghosting_on_a_firmware_without_refresh(stack):
    """gaps1 "Row 9" against this firmware, whose channel 6 has no REFRESH (the firmware half of row 9 is not built):
    `power.refresh` answers -32003 "the keyboard's firmware cannot clear ghosting" and nothing else changes. The pass
    itself (`dbg.power` `refresh_passes` + 1, and -32001 device_code 3 with the display off) waits for that firmware:
    test_clear_ghosting_runs_one_refresh_pass."""
    d = stack.m80d
    passes = _dbg(stack)['refresh_passes']
    err = _refresh(d)
    if err is None:
        pytest.skip('this firmware answers REFRESH: test_clear_ghosting_runs_one_refresh_pass covers it')
    assert "'code': -32003" in err and "the keyboard's firmware cannot clear ghosting" in err, err
    assert _dbg(stack)['refresh_passes'] == passes and d.link()['state'] == 'linked'


def test_clear_ghosting_runs_one_refresh_pass(stack):
    """gaps1 "Row 9" with the firmware half: `power.refresh` -> `dbg.power` `refresh_passes` + 1; with the display
    off -> -32001 device_code 3. (Unverified until that firmware exists.)"""
    d = stack.m80d
    # the test before this one probes with a real REFRESH: on this firmware that started a pass, and a second request
    # while it runs is refused (ERR 3 `busy`), so this one starts when the panel is idle
    stack.wait(lambda: not _dbg(stack).get('refreshing'), 'no refresh pass running')
    passes = _dbg(stack)['refresh_passes']
    err = _refresh(d)
    if err is not None and "'code': -32003" in err:
        pytest.skip('waits for the firmware half of gaps1 "Row 9" (channel 6 REFRESH)')
    assert err is None, err
    stack.wait(lambda: _dbg(stack)['refresh_passes'] == passes + 1, 'one refresh pass')
    stack.wait(lambda: not _dbg(stack)['refreshing'], 'the pass ended')
    try:
        d.ipc.call('power.override', {'mode': 'sleep'})
        stack.wait(lambda: _display(stack) == 'off', 'display off')
        err = _refresh(d)
        assert err and "'code': -32001" in err and "'device_code': 3" in err, err
    finally:
        stack.hold_session_power_state()


def test_policy_reaches_the_device_and_reads_back(stack):
    d = stack.m80d
    got = d.ipc.call('power.get')
    before = got['policy']
    assert {k: before[k] for k in SESSION_POLICY} == SESSION_POLICY, before        # set by the session fixture
    assert got['scope'] in ('global', 'this_computer')
    assert got['override'] == {'mode': 'awake', 'until_ms': None}
    assert got['display']['state'] == 'on'

    # a change through IPC is validated, persisted and pushed (POLICY_SET); power.get reads it back
    new = d.ipc.call('power.set_policy', {'policy': {'dim_after_s': 5, 'dim_level': 20, 'touch_awake_s': 45}})['policy']
    assert (new['dim_after_s'], new['dim_level'], new['touch_awake_s']) == (5, 20, 45)
    assert d.ipc.call('power.get')['policy'] == new
    # the device applied exactly that policy ...
    want = ('dim 5s off 86400s level 20% lock off touch 1/45s clock 0 shift 0 static 86400s')
    stack.wait(lambda: want in _applied_policy_line(stack), f'device applied the pushed policy ({want})')

    # ... and acts on it: once the session's `awake` override is lifted it dims after 5 s, to dim_level, and the
    # brightness arbiter caps the user's level with it (duty = min(user level, limit))
    level = d.get('brightness')
    d.ipc.call('power.override', {'mode': 'none'})
    assert d.ipc.call('power.get')['override'] is None
    stack.wait(lambda: _display(stack) == 'dim', 'DISPLAY dim after dim_after_s', timeout=60)
    assert d.ipc.call('power.get')['display']['why'] == 'timer'
    p = stack.wait(lambda: (lambda p: p if p['limit'] == 20 else None)(_dbg(stack)), 'backlight limit at dim_level')
    assert (p['state'], p['panel_awake'], p['paused']) == ('dim', True, False)
    with stack.device.locked() as kb:
        assert kb.m.ledc.duty(0) == backlight_duty(min(level, 20))

    # back to the session state: the policy as it was, `awake` (activity: brightens again)
    restored = d.ipc.call('power.set_policy', {'policy': before})['policy']
    assert restored == before
    stack.wait(lambda: 'dim 86400s' in _applied_policy_line(stack), 'device applied the restored policy')
    stack.hold_session_power_state()
    with stack.device.locked() as kb:
        assert kb.m.ledc.duty(0) == backlight_duty(level)


def test_sleep_override_turns_the_display_off_and_awake_restores_it(stack):
    d = stack.m80d
    assert d.get('dbg.panel_sleep') == {'on': False}           # B5: the default, never persisted
    p0 = stack.settle_lit()                                   # session state: `awake` held, ON, limit 100
    level = d.get('brightness')
    with stack.device.locked() as kb:
        lit, t0, pulses = kb.m.ledc.duty(0), kb.ms, len(kb.m.panel.reset_pulses)
    assert lit == backlight_duty(level)

    d.ipc.call('power.override', {'mode': 'sleep'})
    # DISPLAY off is sent when the device decides; its OFF sequence follows (backlight 0, a refresh pass of ~1.6 s,
    # the display-off path, rendering paused), so wait for the device's own view of the panel
    stack.wait(lambda: _display(stack) == 'off', 'service sees DISPLAY off')
    p = stack.wait(lambda: (lambda p: p if not p['panel_awake'] and p['paused'] else None)(_dbg(stack)),
                   'display off and rendering paused')
    assert (p['state'], p['limit'], p['refresh_passes']) == ('off', 0, p0['refresh_passes'] + 1)
    with stack.device.locked() as kb:
        assert kb.m.ledc.duty(0) == 0
        assert _dcs_since(kb, t0) == []                       # backlight only: no DCS command reached the panel ...
        assert kb.m.panel.display_on                          # ... which is still on and refreshing
    assert d.ipc.call('power.get')['override']['mode'] == 'sleep'

    d.ipc.call('power.override', {'mode': 'awake'})
    stack.wait(lambda: _display(stack) == 'on', 'display back on')
    stack.settle_lit()
    with stack.device.locked() as kb:
        assert kb.m.ledc.duty(0) == lit
        assert _dcs_since(kb, t0) == []                       # nothing to wake: no DCS, no reset, no init
        assert len(kb.m.panel.reset_pulses) == pulses
    hist = d.ipc.call('power.history')['events']
    assert [(e['state'], e['why']) for e in hist[:2]] == [('on', 'override'), ('off', 'override')], hist
    assert hist[0]['t_ms'] >= hist[1]['t_ms']
    assert d.ipc.call('power.get')['override'] == {'mode': 'awake', 'until_ms': None}   # the session state again


def test_with_dbg_panel_sleep_display_off_sleeps_the_panel_and_the_wake_reinitialises_it(stack):
    d = stack.m80d
    p0 = stack.settle_lit()
    _panel_sleep(stack, True)
    assert d.get('dbg.panel_sleep') == {'on': True}
    with stack.device.locked() as kb:
        lit, t0, pulses = kb.m.ledc.duty(0), kb.ms, len(kb.m.panel.reset_pulses)

    d.ipc.call('power.override', {'mode': 'sleep'})
    stack.wait(lambda: _display(stack) == 'off', 'service sees DISPLAY off')
    p = stack.wait(lambda: (lambda p: p if not p['panel_awake'] and p['paused'] else None)(_dbg(stack)),
                   'panel asleep and rendering paused')
    assert (p['state'], p['limit'], p['refresh_passes']) == ('off', 0, p0['refresh_passes'] + 1)
    with stack.device.locked() as kb:
        assert kb.m.ledc.duty(0) == 0
        assert _dcs_since(kb, t0) == [DISPOFF, SLPIN]         # display-off + sleep-in reached the panel, in order
        assert not kb.m.panel.display_on

    d.ipc.call('power.override', {'mode': 'awake'})
    stack.wait(lambda: _display(stack) == 'on', 'display back on')
    stack.settle_lit()
    with stack.device.locked() as kb:
        assert kb.m.ledc.duty(0) == lit
        # the wake from a DCS sleep: reset pulse, the whole init table (its sleep-out ... display-on), backlight
        assert _dcs_since(kb, t0) == [DISPOFF, SLPIN, SLPOUT, DISPON]
        assert len(kb.m.panel.reset_pulses) == pulses + 1 and kb.m.panel.ready and kb.m.panel.display_on
    _panel_sleep(stack, False)
    assert d.get('dbg.panel_sleep') == {'on': False}
    assert d.ipc.call('power.get')['override'] == {'mode': 'awake', 'until_ms': None}   # the session state again


@pytest.mark.disruptive
def test_p10_a_new_m80d_process_finds_no_override_on_the_device(stack):
    """P10 (docs/contracts/power/README.md "Overrides and lost contact"): a new m80d process with A's config
    handshakes -> the device's override has ended (D3: every override ends at an accepted HELLO; power-fw2) and the new
    process has no record of it (power-host2)."""
    d = stack.m80d
    stack.hold_session_power_state()
    assert d.get('dbg.power')['override'] == 'awake'
    hellos0 = len(stack.device.uart_lines('HELLO from m80d'))
    times0 = len(stack.device.uart_lines('time set:'))
    try:
        d.stop()
        d.start()
        d.wait_linked(60, diag=stack.diagnostics)
        stack.wait(lambda: len(stack.device.uart_lines('HELLO from m80d')) > hellos0, 'new HELLO on the device')
        stack.wait(lambda: len(stack.device.uart_lines('time set:')) > times0, 'the handshake done (TIME_SET)')
        assert d.ipc.call('power.get')['override'] is None    # the new process has no record (m80d side, built)
        assert d.get('dbg.power')['override'] == 'none'       # D3: the HELLO ended the device's override
    finally:
        stack.hold_session_power_state()                     # the session state again, for the tests after this
