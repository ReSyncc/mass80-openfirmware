"""power: the user's brightness in the policy and REFRESH (docs/contracts/gaps1/ "Row 6", "Row 9"; lane gaps1-power-fw)
on the custom firmware in the emulator, the test acting as the computer, against that contract's golden frames
(docs/contracts/gaps1/fixtures/vectors.json, gaps1_power_*) and the settings-device ones for the keyboard's report:

* POLICY_SET `brightness` sets the user's level exactly as control SET `brightness` (the backlight duty under the power
  state's cap, GET and INFO `brightness`, NVS: kept across a restart); without the key the level is unchanged; a bad
  level is ERR 2 "brightness" and nothing of the request applies; POLICY_GET reports the level in force.
* While the keyboard's own Brightness report is pending (dragged and released with a computer attached, CHANGED not
  answered yet) a POLICY_SET's level is held back -- the rest of the policy applies -- and after the answer the next
  POLICY_SET applies its level.
* REFRESH (channel 6 method 7): answered at once while ON and one refresh pass runs; ERR 3 "display not on" in DIM, OFF
  and AMBIENT; ERR 3 "busy" during a pass; a retry with the same seq gets the cached answer and starts nothing.
* The UI is never kept waiting by the link: a touch that wakes the display while the computer does not read the port
  (hardware build, USB) starts the wake at once and the DISPLAY EVT follows when the computer reads again; the power
  lock is never held across a send or an NVS write (dbg.power lock_max_us).
* REFRESH does not starve the task watchdog: back-to-back passes for 20 s on the test build (USB, a task watchdog that
  panics after 5 s) and on the emulator build, with the link answering throughout.
"""
import os
import cbor2
import pytest
from m80fw_util import (ROOT, FW, Mass80, requires_fw, boot, hello, hold_lit, assert_healthy, m80link, LinkError,
                        CONTROL, INFO, PING)
from test_m80fw_power import (CHAN, POLICY_SET, POLICY_GET, fresh, policy, dbg, events, wait_display, no_display, duty,
                              settle_on, settle_off, MIDDLE)
from test_m80fw_power_protect import FrameLog, keep_active
from test_m80fw_settings_device import (hello_named, show_settings, ui, drag, level_x, wait_changed, changed_reqs,
                                        answer, settings)

pytestmark = requires_fw

REFRESH = 7
TEST_FW = os.path.join(ROOT, 'firmware', 'build-test', 'm80fw.bin')
PASS_MS = 12 * 125                                          # one refresh pass (protect: 12 phases of 125 ms)


def vec(name):
    return m80link.vector(name)


def vec_payload(name):
    return cbor2.loads(bytes.fromhex(vec(name)['payload_hex'])) if vec(name)['payload_hex'] else None


def send_vec(kb, name, seq=None):
    """The vector's request, its payload byte for byte (under its own seq unless one is given)."""
    v = vec(name)
    return kb.link_call(v['chan'], v['method'], raw_payload=bytes.fromhex(v['payload_hex']),
                        seq=v['seq'] if seq is None else seq)


def refresh(kb, seq=None):
    return kb.link_call(CHAN, REFRESH, seq=seq)


def is_vec(f, name):
    """The answer frame is the vector's (kind and payload bytes; the seq is the request's)."""
    v = vec(name)
    return f['kind'] == v['kind'] and f['raw'].hex() == v['payload_hex']


def watchdog_lines(kb):
    return [l for l in kb.lines if 'task_wdt' in l or 'Task watchdog' in l]


# ------------------------------------------------------------------------------------------------ row 6
def test_policy_get_reports_the_level_in_force():
    """POLICY_GET answers the policy and `brightness`: a fresh keyboard (level 80, the default policy) answers exactly
    the vector's payload."""
    kb = fresh()
    f = kb.link_call(CHAN, POLICY_GET)
    assert f['kind'] == m80link.RSP and is_vec(f, 'gaps1_power_policy_get_brightness_rsp')
    assert kb.link_get('brightness') == 80
    assert_healthy(kb)


def test_policy_set_brightness_is_the_user_level():
    """The vector's POLICY_SET (the default policy with brightness 55): the duty at 55 under the ON cap, control GET and
    INFO 55, POLICY_GET 55; no display transition; without the key nothing changes; DIM still caps the duty; kept across
    a restart (NVS)."""
    kb = fresh()
    settle_on(kb)
    assert kb.m.ledc.duty(0) == duty(80)
    f = send_vec(kb, 'gaps1_power_policy_set_brightness_req')
    assert f['kind'] == m80link.RSP and f['payload'] == {}
    kb.run_ms(100)
    assert kb.m.ledc.duty(0) == duty(55)
    assert kb.link_get('brightness') == 55 and kb.link_request(CONTROL, INFO)['brightness'] == 55
    want = vec_payload('gaps1_power_policy_get_brightness_rsp')
    assert kb.link_request(CHAN, POLICY_GET) == dict(want, brightness=55)
    no_display(kb, 500)                                     # setting the level is no transition
    # without the key: the level stays
    assert policy(kb, dim_level=20) == {}
    assert kb.link_get('brightness') == 55 and kb.m.ledc.duty(0) == duty(55)
    # DIM caps it (min(level, dim_level)); a new level while dimmed is applied under the cap, the state unchanged
    assert policy(kb, dim_after_s=5, off_after_s=86400) == {}
    wait_display(kb, 'dim', 'timer', timeout_ms=6000)
    kb.run_ms(800)
    assert kb.m.ledc.duty(0) == duty(20)
    assert policy(kb, brightness=10) == {}
    kb.run_ms(100)
    assert kb.m.ledc.duty(0) == duty(10) and dbg(kb)['state'] == 'dim'
    assert policy(kb, brightness=55) == {}
    kb.run_ms(100)
    assert kb.m.ledc.duty(0) == duty(20)
    no_display(kb, 300)
    # a restart keeps it: the settings key is the level's only store
    kb2 = boot(flash_data=bytes(kb.m.flash.data))
    hello(kb2)
    kb2.run_ms(1000)
    assert kb2.link_get('brightness') == 55 and kb2.link_request(CONTROL, INFO)['brightness'] == 55
    assert kb2.m.ledc.duty(0) == duty(55)
    assert kb2.link_request(CHAN, POLICY_GET)['brightness'] == 55
    assert_healthy(kb)
    assert_healthy(kb2)


def test_policy_set_bad_brightness_applies_nothing():
    """101 -> ERR 2 "brightness" (the vector's frame), and nothing of that request applies, not the other keys either;
    brightness is checked after every other key."""
    kb = fresh()
    assert policy(kb, dim_after_s=60, off_after_s=600) == {}
    v = vec('gaps1_power_policy_set_brightness_err')
    f = kb.link_call(CHAN, POLICY_SET, {'dim_after_s': 30, 'off_after_s': 300, 'brightness': 101}, seq=v['seq'])
    assert is_vec(f, 'gaps1_power_policy_set_brightness_err')
    p = kb.link_request(CHAN, POLICY_GET)
    assert (p['dim_after_s'], p['off_after_s'], p['brightness']) == (60, 600, 80)
    for bad in (-1, 1000, 'x', True, None, 55.5):
        with pytest.raises(LinkError) as e:
            policy(kb, dim_level=30, brightness=bad)
        assert (e.value.code, e.value.msg) == (2, 'brightness')
    with pytest.raises(LinkError) as e:
        policy(kb, dim_level=0, brightness=101)               # another bad key is named first
    assert (e.value.code, e.value.msg) == (2, 'dim_level')
    p = kb.link_request(CHAN, POLICY_GET)
    assert (p['dim_level'], p['brightness']) == (15, 80) and kb.link_get('brightness') == 80
    assert policy(kb, brightness=0) == {} and kb.link_get('brightness') == 0      # 0 and 100 are levels
    assert policy(kb, brightness=100) == {} and kb.link_get('brightness') == 100
    assert_healthy(kb)


def test_a_pending_keyboard_report_holds_the_policy_level_back():
    """Brightness dragged on the keyboard and released with a computer attached: its CHANGED is pending; a POLICY_SET
    with another level then applies the rest of the policy but not the level (the person's stays on the screen); after
    the answer the next POLICY_SET applies its level."""
    kb = boot()
    hello_named(kb)
    hold_lit(kb)
    show_settings(kb)
    assert settings(kb)['attached'] is True
    changed_reqs(kb)
    drag(kb, level_x(80), level_x(35))
    reqs = wait_changed(kb)
    assert reqs[0]['payload'] == {'key': 'brightness', 'value': 35}
    assert settings(kb)['pending'] == ['brightness']
    held0 = dbg(kb)['brightness_held']
    # the computer's POLICY_SET while the report is pending (its own, for that very value, may be one of these)
    assert policy(kb, brightness=70, dim_level=25) == {}
    kb.run_ms(300)
    assert kb.link_get('brightness') == 35 and kb.m.ledc.duty(0) == duty(35)
    assert ui(kb)['rows']['brightness']['level'] == 35
    p = kb.link_request(CHAN, POLICY_GET)
    assert (p['brightness'], p['dim_level']) == (35, 25)    # the rest of the policy applied
    assert dbg(kb)['brightness_held'] == held0 + 1
    f = send_vec(kb, 'gaps1_power_policy_set_brightness_req')   # (55, the defaults otherwise)
    assert f['kind'] == m80link.RSP and kb.link_get('brightness') == 35
    assert dbg(kb)['brightness_held'] == held0 + 2
    # the report is answered ok: the slot clears; the next POLICY_SET applies its level
    answer(kb, reqs[0], 'settings_device_changed_ok_rsp')
    assert settings(kb)['pending'] == []
    assert policy(kb, brightness=70) == {}
    kb.run_ms(300)
    assert kb.link_get('brightness') == 70 and kb.m.ledc.duty(0) == duty(70)
    assert ui(kb)['rows']['brightness']['level'] == 70
    assert dbg(kb)['brightness_held'] == held0 + 2
    assert changed_reqs(kb) == []                           # (a level from the computer is never reported back)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ row 9
def test_refresh_while_on_runs_one_pass_and_answers_at_once():
    kb = fresh()
    hold_lit(kb)
    settle_on(kb)
    log = FrameLog(kb)
    n0, replayed0 = dbg(kb)['refresh_passes'], kb.link_get('dbg.link')['replayed']
    v = vec('gaps1_power_refresh_req')
    t0 = kb.ms
    f = send_vec(kb, 'gaps1_power_refresh_req')
    assert is_vec(f, 'gaps1_power_refresh_rsp')
    assert kb.ms - t0 < 200                                 # at once, not after the pass
    # the same seq again while the pass runs: the cached answer, no second pass (the handler would say "busy")
    f2 = kb.link_call(CHAN, REFRESH, raw_payload=b'', seq=v['seq'])
    assert f2['raw'] == f['raw'] and kb.link_get('dbg.link')['replayed'] == replayed0 + 1
    # a new request during the pass: ERR 3 "busy" (the vector's payload)
    busy = refresh(kb)
    assert is_vec(busy, 'gaps1_power_refresh_busy_err')
    kb.run_ms(PASS_MS + 500)
    log.close()
    d = dbg(kb)
    assert d['refresh_passes'] == n0 + 1 and not d['refreshing'], d
    kinds = [k for ms, k, _ in log.frames if ms >= t0]
    assert {'white', 'black', 'gray'} <= set(kinds) and kinds[-1] == 'ui', kinds   # the pass, then the UI again
    assert kb.m.ledc.duty(0) == duty(80)                    # the backlight stays on: the person watches it
    # done: the next one runs (a map payload is ignored)
    f3 = kb.link_call(CHAN, REFRESH, {'x': 1})
    assert f3['kind'] == m80link.RSP and f3['payload'] == {}
    kb.run_ms(PASS_MS + 500)
    assert dbg(kb)['refresh_passes'] == n0 + 2
    assert_healthy(kb)


def test_refresh_is_refused_unless_the_display_is_on():
    """DIM, OFF and AMBIENT: ERR 3 "display not on" (the vector's payload) and no pass."""
    kb = fresh(dim_after_s=5, off_after_s=10, pixel_shift=False)
    wait_display(kb, 'dim', 'timer', timeout_ms=6000)
    n0 = dbg(kb)['refresh_passes']
    assert is_vec(refresh(kb), 'gaps1_power_refresh_not_on_err')
    kb.run_ms(500)
    assert dbg(kb)['refresh_passes'] == n0
    wait_display(kb, 'off', 'timer', timeout_ms=6000)
    settle_off(kb)                                          # (the pass before display-off)
    n1 = dbg(kb)['refresh_passes']
    f = refresh(kb)
    assert is_vec(f, 'gaps1_power_refresh_not_on_err')
    kb.run_ms(PASS_MS + 300)
    assert dbg(kb)['refresh_passes'] == n1
    # AMBIENT (always_on_clock): woken, then it times out into the ambient clock
    assert policy(kb, always_on_clock=True) == {}
    kb.tap(*MIDDLE)
    wait_display(kb, 'on', 'touch', timeout_ms=1000)
    wait_display(kb, 'ambient', 'timer', timeout_ms=45000, alive=True)   # (the policy's timers)
    kb.run_ms(PASS_MS + 1000)
    n2 = dbg(kb)['refresh_passes']
    assert is_vec(refresh(kb), 'gaps1_power_refresh_not_on_err')
    kb.run_ms(PASS_MS + 300)
    assert dbg(kb)['refresh_passes'] == n2 and dbg(kb)['state'] == 'ambient'
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ the UI and the link
def test_the_power_lock_is_never_held_long():
    """Policy changes (an NVS write of the policy and of the level), REFRESH, DISPLAY transitions and touches: the
    power lock -- which the LVGL task's touch hook takes -- is never held for more than a few ms."""
    kb = fresh()
    hold_lit(kb)
    kb.link_set('dbg.power', {'lock_max_reset': True})
    for i in range(10):
        assert policy(kb, dim_level=10 + i, brightness=40 + i) == {}
        assert kb.link_request(CHAN, 5, {'mode': 'sleep' if i % 2 else 'awake'}) == {}
        kb.tap(*MIDDLE)
        kb.run_ms(300)
    assert kb.link_request(CHAN, 5, {'mode': 'awake'}) == {}
    settle_on(kb)
    assert refresh(kb)['kind'] == m80link.RSP
    kb.run_ms(PASS_MS + 500)
    d = dbg(kb)
    assert d['lock_max_us'] < 3000, d['lock_max_us']
    assert d['evt_dropped'] == 0
    assert_healthy(kb)


def test_a_touch_wakes_at_once_while_the_computer_does_not_read():
    """Hardware build (USB): the computer keeps the port open and stops reading, the link task waits for room in the
    full TX FIFO (holding the port). A touch then wakes the dimmed display at once -- the backlight ramp starts within
    60 ms (the transition's DISPLAY EVT is queued, not sent from the LVGL task) -- and the LVGL task keeps drawing.
    Once the computer reads again the EVTs arrive, in order."""
    from usb_util import HW_FW, wait_configured, usb_stats
    if not os.path.exists(HW_FW):
        pytest.skip('firmware/build-hw/m80fw.bin not built (firmware/build.sh hw)')
    kb = wait_configured(Mass80(HW_FW).boot())
    hello(kb)
    kb.run_ms(200)
    assert policy(kb, dim_after_s=5, off_after_s=86400, pixel_shift=False, static_limit_s=86400) == {}
    kb.power_cursor = len(events(kb))
    wait_display(kb, 'dim', 'timer', timeout_ms=7000)
    kb.run_ms(800)
    dim_duty = kb.m.ledc.duty(0)
    assert dim_duty == duty(15)
    kb.link_set('dbg.power', {'lock_max_reset': True})
    c = kb.usb.cdc
    s0 = usb_stats(kb)
    kb.link_poll()
    kb.link_rx.clear()
    c.pause()                                               # the port stays open; nobody reads it
    try:
        for i in range(6):                                  # 5 replies of ~1.5 KB fill the 8 KB FIFO; the 6th waits
            kb.link_send(m80link.encode(CONTROL, m80link.REQ, 0x7200 + i, PING, b'\xcc' * 1500))
        end = kb.ms + 400
        while usb_stats(kb)['tx_waits'] == s0['tx_waits']:  # until the link task waits for room (holding the port)
            assert kb.ms < end, usb_stats(kb)
            kb.run_ms(2)
        kb.run_ms(20)
        flushes = []
        kb.m.panel.listeners.append(lambda p: flushes.append(kb.ms))
        t_touch = kb.ms
        kb.touch_down(*MIDDLE)
        kb.run_ms(60)
        assert kb.m.ledc.duty(0) > dim_duty, kb.m.ledc.duty(0)   # the wake ramp is running already
        kb.run_ms(300)
        assert kb.m.ledc.duty(0) == duty(80)                # ON at the user's level within the ramp's 250 ms
        kb.touch_up()
        kb.link_send(m80link.encode(CONTROL, m80link.REQ, 0x7300, PING, b'x'))   # (queued behind the stalled ones)
        kb.run_ms(200)
    finally:
        c.resume()
    kb.run_ms(800)
    ev = [e for e in events(kb)[kb.power_cursor:]]
    assert [(e['state'], e['why']) for e in ev][:1] == [('on', 'touch')], ev
    assert abs(ev[0]['t_ms'] - t_touch) <= 50, (ev[0], t_touch)   # its time is the touch's, though sent later
    d = dbg(kb)
    assert d['state'] == 'on' and d['evt_dropped'] == 0
    assert d['lock_max_us'] < 3000, d['lock_max_us']
    assert_healthy(kb)


def _refresh_storm(kb, seconds):
    """REFRESH as fast as the display allows for `seconds` of virtual time (a new one whenever the last pass ended),
    PINGing between them; returns (passes started, the longest PING round trip in ms)."""
    n0 = dbg(kb)['refresh_passes']
    end = kb.ms + seconds * 1000
    worst = 0
    while kb.ms < end:
        f = refresh(kb)
        assert f['kind'] == m80link.RSP or (f['kind'] == m80link.ERR and f['payload']['msg'] == 'busy'), f
        for _ in range(4):
            t = kb.ms
            assert kb.link_request(CONTROL, PING, b'p') == b'p'
            worst = max(worst, kb.ms - t)
            kb.run_ms(100)
    kb.run_ms(PASS_MS + 300)
    return dbg(kb)['refresh_passes'] - n0, worst


def test_refresh_does_not_starve_the_task_watchdog():
    """Back-to-back refresh passes for 20 s on the emulator build (the task watchdog watches both idle tasks; it
    reports, not resets, here): no watchdog report, the link answers within 250 ms throughout."""
    kb = fresh()
    hold_lit(kb)
    settle_on(kb)
    passes, worst = _refresh_storm(kb, 20)
    assert passes >= 10, passes
    assert worst <= 250, worst
    assert not watchdog_lines(kb), watchdog_lines(kb)
    assert_healthy(kb)


@pytest.mark.skipif(not os.path.exists(TEST_FW), reason='firmware/build-test/m80fw.bin not built (firmware/build.sh test)')
def test_refresh_does_not_starve_the_task_watchdog_on_the_test_build():
    """The hardware profile (USB link, a task watchdog that panics after 5 s): 20 s of back-to-back passes, no reset."""
    from usb_util import wait_configured
    kb = wait_configured(Mass80(TEST_FW, faults='firmware').boot())
    hello(kb)
    hold_lit(kb)
    settle_on(kb)
    passes, worst = _refresh_storm(kb, 20)
    assert kb.reset_count == 0, kb.resets
    assert not watchdog_lines(kb), watchdog_lines(kb)
    assert passes >= 10 and worst <= 250, (passes, worst)
    assert_healthy(kb)
