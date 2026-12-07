"""power: overrides and lost contact, and the keyboard's power rows, on the custom firmware in the emulator, virtual
time (docs/contracts/power/README.md "Overrides and lost contact" D1-D6, the firmware runs of the parity scenarios
P1-P6 and P11, "Follow-up lanes" power-fw2; docs/contracts/settings-device/README.md, the rows Sleep now, Keep awake,
Clear ghosting and the key power.override).

The rows are tapped on the real Settings page (settings-device, merged at integration): Sleep now and Keep awake on
the main page, Clear ghosting on About; where each row sits comes from the firmware (dbg.settings_ui), so other
features' rows may sit between them. With a computer attached (a HELLO with a host_id) a keyboard override is reported
as CHANGED and the test answers it as m80d would (P6). Nothing here sends a frame during a stretch that must have
none: the harness sends nothing on its own, and every GET is itself a frame (contact)."""
import pytest
from m80fw_util import (requires_fw, boot, assert_healthy, theme_colors, image_diff, m80link, LinkError, CONTROL, HELLO,
                        PING, SET)
from test_m80fw_power import (CHAN, OVERRIDE, fresh, user, dbg, events, wait_display, no_display, duty, settle_on,
                              settle_off, MIDDLE)
from test_m80fw_power_protect import FrameLog

pytestmark = requires_fw

CHANGED = 8                                                 # control method 8 (settings-device channel.md)
HOST_A = bytes(range(0xA0, 0xB0))
HOST_B = bytes(range(0xB0, 0xC0))
GRAPHITE = theme_colors('graphite')

ROWS = ('sleep_now', 'keep_awake', 'clear_ghosting')       # main 200, main 300, about 500


PILL_X = 436                                                # a BUTTON / ACTION row's pill (its tap target), right-aligned


def row_at(kb, name):
    """Where a built row on the page or sub-page showing now takes a tap (dbg.settings_ui: y, h): its pill for Sleep now
    and Clear ghosting (button.md: the pill is the target), the row's middle for the switch row."""
    r = kb.link_get('dbg.settings_ui')['rows'][name]
    return (PILL_X if name in ('sleep_now', 'clear_ghosting') else 240, r['y'] + r['h'] // 2)


def show_rows(kb):
    """The Settings page (the last pager page), its main rows built: Sleep now, Keep awake."""
    kb.link_set('dbg.screen', 'settings')
    kb.run_ms(600)
    assert kb.link_get('dbg.screen') == 'settings'


def open_about(kb):
    """About, by taps on its rows (Clear ghosting is there): Settings -> Keyboard -> About since 0.3.0
    (docs/contracts/clock/ C-D1)."""
    kb.tap(*row_at(kb, 'keyboard'))
    kb.run_ms(600)
    kb.tap(*row_at(kb, 'about'))
    kb.run_ms(600)
    assert kb.link_get('dbg.settings')['open'] == 'about'


def switch_on(kb):
    """Keep awake's switch as the page shows it (polled every UI_REFRESH_MS): the level drawn, and the knob's fill --
    the accent when on, the off token when off (switch.md)."""
    kb.run_ms(400)
    r = kb.link_get('dbg.settings_ui')['rows']['keep_awake']
    assert r['level'] in (0, 1), r
    return r['level'] == 1


def override(kb, mode, for_s=None):
    p = {'mode': mode} if for_s is None else {'mode': mode, 'for_s': for_s}
    assert kb.link_request(CHAN, OVERRIDE, p) == {}


def hello_as(kb, host_id):
    return kb.link_request(CONTROL, HELLO, {'proto': 1, 'host': 'pytest', 'host_ver': '0.0.1', 'max_frame': 4096,
                                            'host_id': host_id})


def changed_requests(kb):
    """CHANGED requests the device sent (chan 0, REQ, method 8), taken off the receive queue."""
    kb.link_poll()
    got = [f for f in kb.link_rx if f['chan'] == CONTROL and f['kind'] == m80link.REQ and f['method'] == CHANGED]
    kb.link_rx[:] = [f for f in kb.link_rx if f not in got]
    return got


def start_dark(kb):
    """The host says display_off: OFF, backlight 0 (its user state then lapses 90 s later: D6)."""
    user(kb, 'display_off')
    wait_display(kb, 'off', 'host_display_off', timeout_ms=500)
    settle_off(kb)


UNLINKED_LIKE_THE_POLICY = 180   # power.unlinked_off_s whose DIM (T - 60) is the default policy's dim_after_s (120)


def unlinked_like_the_policy(kb):
    """These scenarios stop every frame from the host, so after 15 s no computer is linked and the timers are
    power.unlinked_off_s's, not the policy's (docs/contracts/clock/ "Screen off without a computer", which came after
    them): T = 180 dims 120 s after the last activity as the default policy does (and turns off at 180 s, not 300)."""
    assert kb.link_request(CONTROL, SET, {'key': 'power.unlinked_off_s', 'value': UNLINKED_LIKE_THE_POLICY}) == {}


def run_until(kb, t_ms, step_ms=5000):
    while kb.ms < t_ms:
        kb.run_ms(min(step_ms, t_ms - kb.ms))


def new_events(kb):
    return events(kb)[getattr(kb, 'power_cursor', 0):]


# ------------------------------------------------------------------------------------------------- the rows
def test_rows_are_registered_in_page_order():
    kb = boot()
    rows = kb.link_get('dbg.settings')['rows']
    assert all(r in rows for r in ROWS), rows
    assert rows.index('sleep_now') < rows.index('keep_awake') < rows.index('clear_ghosting')   # main 200, 300; about


def test_sleep_now_row_tap_turns_the_display_off_at_once():
    """A real tap on Sleep now: the press is a touch, and a sleep ends the touch window (the simulator's rule), so the
    display goes OFF at once instead of after touch_awake_s, with the Settings page showing; the override is the
    keyboard's (D1); with no computer attached (no HELLO) nothing is reported. A touch then wakes and ends it, and is
    swallowed."""
    kb = boot()
    kb.power_cursor = len(events(kb))
    show_rows(kb)
    assert kb.link_get('dbg.settings')['attached'] is False
    t0 = kb.ms
    kb.tap(*row_at(kb, 'sleep_now'))
    e = wait_display(kb, 'off', 'override', timeout_ms=1000)
    assert e['at_ms'] - t0 < 1000                           # not touch_awake_s (30 s) later
    settle_off(kb)
    d = dbg(kb)
    assert (d['state'], d['override'], d['ovr_origin'], d['limit']) == ('off', 'sleep', 'keyboard', 0)
    assert kb.m.ledc.duty(0) == 0
    no_display(kb, 35000, step_ms=5000)                     # past touch_awake_s: still off, nothing else happened
    assert changed_requests(kb) == []                       # no computer attached: not reported
    assert kb.link_get('dbg.settings')['pending'] == []
    swallowed = dbg(kb)['swallowed']
    kb.tap(*row_at(kb, 'keep_awake'))                       # dark: only wakes (the row underneath is not pressed)
    wait_display(kb, 'on', 'touch', timeout_ms=1000)
    settle_on(kb)
    d = dbg(kb)
    assert (d['override'], d['ovr_origin'], d['swallowed']) == ('none', None, swallowed + 1)
    assert kb.m.ledc.duty(0) == duty(80)
    assert_healthy(kb)


def test_keep_awake_row_follows_either_origin_and_clear_ghosting_runs_once():
    """No computer attached (no HELLO): the switch reads an awake of either origin, so it turns off by itself when
    the computer cancels; Clear ghosting on About runs one refresh pass over the sub-page, with protect's overlay
    above the Settings frame, and the sub-page is back afterwards."""
    kb = boot()
    kb.power_cursor = len(events(kb))
    show_rows(kb)
    assert not switch_on(kb)
    kb.tap(*row_at(kb, 'keep_awake'))                           # on: a keyboard awake of 3600 s
    kb.run_ms(200)
    d = dbg(kb)
    assert (d['override'], d['ovr_origin']) == ('awake', 'keyboard')
    assert switch_on(kb)
    override(kb, 'none')                                    # cancelled from the computer: the switch turns off
    assert not switch_on(kb)
    override(kb, 'awake')                                   # an awake from the computer: the switch reads on
    assert switch_on(kb)
    assert dbg(kb)['ovr_origin'] == 'link'
    kb.tap(*row_at(kb, 'keep_awake'))                           # off: "none", whatever the origin
    kb.run_ms(200)
    d = dbg(kb)
    assert (d['override'], d['ovr_origin']) == ('none', None)
    assert not switch_on(kb)
    assert dbg(kb)['state'] == 'on'                         # (ending an awake never darkens at once)

    open_about(kb)
    ghost = row_at(kb, 'clear_ghosting')
    before = kb.image().copy()                              # the About sub-page in the Settings frame
    log = FrameLog(kb)
    n = dbg(kb)['refresh_passes']
    kb.tap(*ghost)                                          # Run: one refresh pass while ON
    kb.run_ms(500)
    assert dbg(kb)['refreshing']
    kb.tap(*ghost)                                          # disabled (and covered) while the pass runs
    kb.run_ms(2500)
    log.close()
    d = dbg(kb)
    assert (d['refresh_passes'], d['refreshing'], d['state']) == (n + 1, False, 'on')
    kinds = [k for _, k, _ in log.frames]
    assert 'white' in kinds and 'black' in kinds and 'gray' in kinds and kinds[-1] == 'ui'   # ... then the page
    assert all(dt == duty(80) for _, _, dt in log.frames)  # the backlight stayed on
    # the pass covered the frame (protect's overlay above the Settings frame on lv_layer_top), then About is back as
    # it was, still open
    assert kb.link_get('dbg.settings')['open'] == 'about'
    assert image_diff(kb.image(), before) == (0.0, 0.0)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------- parity scenarios
def test_p1_keepalives_hold_a_link_override():
    """P1: awake without for_s, then only PING every 10 s (no USER_STATE) for 5 min: the override holds and the
    display stays ON, although the host's user state lapsed after 90 s (D2, D6)."""
    kb = fresh()
    start_dark(kb)
    override(kb, 'awake')
    wait_display(kb, 'on', 'override', timeout_ms=500)
    settle_on(kb)
    t0 = kb.ms
    while kb.ms < t0 + 300000:
        kb.run_ms(10000)
        assert kb.link_request(CONTROL, PING, 'keepalive') == 'keepalive'
    assert new_events(kb) == []
    assert kb.m.ledc.duty(0) == duty(80)
    d = dbg(kb)
    assert (d['state'], d['why'], d['override'], d['ovr_origin'], d['host']) == ('on', 'override', 'awake', 'link',
                                                                                 'lost')
    assert d['contact_ms'] < 11000
    assert_healthy(kb)


def test_p1b_answers_to_the_devices_own_requests_are_contact():
    """P1b (added at integration, parity with m80-sim): awake without for_s from the link, then nothing from the host
    but one answer to the device's own request -- a Brightness change on the Settings page is reported (CHANGED) and
    the test answers it ERR 3 "busy" 9.5 s later, inside the device's 10 s -- so the 90 s of D2 count from that answer:
    the override ends 90 s after it (not after the OVERRIDE), and DIM follows 120 s later with why host_lost (P2's
    timing, shifted by the answer). The device's retry 5 s later goes unanswered and its link lapses after 15 s (it
    reports only while attached), so no other frame reaches it."""
    kb = boot()
    hello_as(kb, HOST_A)                                    # a computer attached: reports go out
    unlinked_like_the_policy(kb)
    show_rows(kb)
    start_dark(kb)
    override(kb, 'awake')
    t_ovr = kb.ms
    wait_display(kb, 'on', 'override', timeout_ms=500)
    band = kb.link_get('dbg.settings_ui')['rows']['brightness']
    kb.tap(100, band['y'] + 76)                             # the slider band (row y + 48 .. 104): a lower level
    [req] = [f for f in changed_requests(kb) if f['payload']['key'] == 'brightness'] or [None]
    while req is None:
        kb.run_ms(50)
        req = next((f for f in changed_requests(kb) if f['payload']['key'] == 'brightness'), None)
    t_sent = kb.ms
    kb.run_ms(9500)
    kb.link_send(m80link.encode(CONTROL, m80link.ERR, req['seq'], CHANGED, {'code': 3, 'msg': 'busy'}))
    t_ans = kb.ms                                           # the last frame from the host from here on
    while kb.ms < t_ans + 60000:
        kb.run_ms(1000)
        changed_requests(kb)                                # (the retry at +5 s, never answered)
    assert new_events(kb) == []
    e = wait_display(kb, 'dim', 'host_lost', timeout_ms=200000, step_ms=1000)
    assert 209000 <= e['at_ms'] - t_ans <= 212000, (e['at_ms'] - t_ans, e['at_ms'] - t_ovr)   # from the answer
    assert e['at_ms'] - t_ovr >= 219000                     # (counted from the OVERRIDE it would come ~10 s sooner)
    assert t_sent - t_ovr < 1500
    assert_healthy(kb)


def test_p2_link_override_ends_after_90_s_without_any_frame():
    """P2: awake without for_s, then no frame at all: ON with why "override" at 89 s; the override has ended at 90 s
    (dbg.power); DIM at 90 + 120 s with why "host_lost"; OFF at 90 + 180 s (the timers without a computer, T = 180:
    unlinked_like_the_policy; 90 + 300 s with the policy's before docs/contracts/clock/). P11: contact_ms counts the
    silence."""
    kb = fresh()
    unlinked_like_the_policy(kb)
    start_dark(kb)
    override(kb, 'awake')
    t0 = kb.ms
    wait_display(kb, 'on', 'override', timeout_ms=500)
    run_until(kb, t0 + 89000)
    assert new_events(kb) == [] and kb.m.ledc.duty(0) == duty(80)      # still ON, why "override"
    run_until(kb, t0 + 90500, step_ms=500)
    d = dbg(kb)                                             # (this GET is the first frame since the OVERRIDE)
    assert (d['state'], d['why'], d['override'], d['ovr_origin']) == ('on', 'override', 'none', None)
    assert 90000 <= d['contact_ms'] <= 91000
    e = wait_display(kb, 'dim', 'host_lost', timeout_ms=125000, step_ms=1000)
    assert 209000 <= e['at_ms'] - t0 <= 212000
    e = wait_display(kb, 'off', 'host_lost', timeout_ms=185000, step_ms=1000)
    assert 269000 <= e['at_ms'] - t0 <= 272000
    settle_off(kb)
    assert kb.m.ledc.duty(0) == 0
    assert_healthy(kb)


def test_p3_sleep_ends_after_90_s_and_the_display_stays_off():
    """P3: sleep, then no frame at all: the override ends at 90 s and the display stays OFF (no transition, although
    the timers alone would say ON, then DIM); a touch wakes it as usual."""
    kb = fresh()
    user(kb, 'active')
    override(kb, 'sleep')
    t0 = kb.ms
    wait_display(kb, 'off', 'override', timeout_ms=500)
    run_until(kb, t0 + 90500)
    d = dbg(kb)
    assert (d['state'], d['why'], d['override'], d['ovr_origin']) == ('off', 'override', 'none', None)
    run_until(kb, t0 + 130000)                              # past dim_after_s since the host's last input
    assert new_events(kb) == [] and kb.m.ledc.duty(0) == 0
    kb.tap(*MIDDLE)
    wait_display(kb, 'on', 'touch', timeout_ms=1000)
    settle_on(kb)
    assert kb.m.ledc.duty(0) == duty(80)
    assert_healthy(kb)


@pytest.mark.parametrize('second', [HOST_A, HOST_B], ids=['same_host_id', 'another_host_id'])
def test_p4_hello_ends_the_override(second):
    """P4 (device run): awake for 3600 s, then a HELLO (the same host_id, or another) with nothing re-sent: the
    override has ended and the display stays ON until DIM 120 s after the HELLO, with the usual reason (D3, D4)."""
    kb = boot()
    hello_as(kb, HOST_A)
    unlinked_like_the_policy(kb)                            # (nothing follows the HELLO: no computer after 15 s)
    kb.power_cursor = len(events(kb))
    start_dark(kb)
    override(kb, 'awake', 3600)
    wait_display(kb, 'on', 'override', timeout_ms=500)
    kb.run_ms(5000)
    hello_as(kb, second)
    t_hello = kb.ms
    kb.run_ms(300)
    d = dbg(kb)
    assert (d['state'], d['why'], d['override'], d['ovr_origin'], d['host']) == ('on', 'override', 'none', None,
                                                                                 'none')
    run_until(kb, t_hello + 118000)
    assert new_events(kb) == []
    e = wait_display(kb, 'dim', 'timer', timeout_ms=4000, step_ms=200)
    assert 119000 <= e['at_ms'] - t_hello <= 121500
    assert_healthy(kb)


def test_awake_resent_right_after_the_handshake_is_kept():
    """The device side of S1 (P4's service run): an awake the service re-sends at once after a HELLO -- before the
    link task's next tick -- survives the HELLO that ended the previous one (D3)."""
    kb = boot()
    hello_as(kb, HOST_A)
    override(kb, 'awake', 3600)
    hello_as(kb, HOST_A)
    override(kb, 'awake', 3590)
    kb.run_ms(1000)
    d = dbg(kb)
    assert (d['override'], d['ovr_origin'], d['state']) == ('awake', 'link', 'on')
    assert_healthy(kb)


def test_p5_keyboard_awake_without_a_link():
    """P5: a keyboard awake with no link: holds through 5 min without any frame (D5: lost contact does not end a
    keyboard override); ends at the next HELLO; ends at its end (the row's 3600 s is host-tested; here a shorter end
    through dbg.power's keyboard hook, which calls the same function)."""
    kb = boot()                                             # no HELLO: no computer
    kb.power_cursor = len(events(kb))
    show_rows(kb)
    kb.tap(*row_at(kb, 'keep_awake'))
    kb.run_ms(200)
    d = dbg(kb)
    assert (d['override'], d['ovr_origin']) == ('awake', 'keyboard')
    t0 = kb.ms
    run_until(kb, t0 + 300000)                              # 5 min without any frame
    assert new_events(kb) == [] and kb.m.ledc.duty(0) == duty(80)
    d = dbg(kb)
    assert (d['state'], d['override'], d['ovr_origin']) == ('on', 'awake', 'keyboard')
    assert d['contact_ms'] >= 300000
    hello_as(kb, HOST_A)                                    # the next HELLO ends it
    kb.run_ms(300)
    d = dbg(kb)
    assert (d['state'], d['override'], d['ovr_origin']) == ('on', 'none', None)
    assert changed_requests(kb) == []                       # made with no computer: never reported later
    assert kb.link_set('dbg.power', {'keyboard': {'mode': 'awake', 'for_s': 60}}) == {}
    t1 = kb.ms
    assert dbg(kb)['ovr_origin'] == 'keyboard'
    run_until(kb, t1 + 59000)
    assert dbg(kb)['override'] == 'awake'
    run_until(kb, t1 + 60500, step_ms=500)
    d = dbg(kb)
    assert (d['state'], d['override'], d['ovr_origin']) == ('on', 'none', None)   # ended, activity until then
    assert new_events(kb) == []
    assert_healthy(kb)


def test_p6_keyboard_awake_with_a_computer_attached():
    """P6 (firmware run, the test acting as the host): Keep awake on the keyboard; once a real settings-device reports
    it (CHANGED with settings_device_changed_awake_req's payload, for_s <= 3600) the test answers ok -- with the stub
    nothing is attached and nothing is sent (integration checks the exchange); then the test sends OVERRIDE awake
    with the time left, as m80d does: dbg.power origin "link"; then P2 holds (ends 90 s after the last frame, DIM 120 s
    later with why "host_lost")."""
    kb = boot()
    hello_as(kb, HOST_A)                                    # a computer attached: the session has a host_id
    unlinked_like_the_policy(kb)
    kb.power_cursor = len(events(kb))
    show_rows(kb)
    assert kb.link_get('dbg.settings')['attached'] is True
    kb.tap(*row_at(kb, 'keep_awake'))
    kb.run_ms(1000)
    got = changed_requests(kb)
    assert len(got) == 1, got
    p = got[0]['payload']
    want = m80link.vector('settings_device_changed_awake_req')
    assert p['key'] == 'power.override' and p['value']['mode'] == 'awake', p
    assert set(p['value']) == {'mode', 'for_s'} and 3590 <= p['value']['for_s'] <= 3600, (p, want)
    for_s = p['value']['for_s']
    assert kb.link_get('dbg.settings')['pending'] == ['power.override']
    kb.link_send(m80link.encode(CONTROL, m80link.RSP, got[0]['seq'], CHANGED, {'ok': True}))
    kb.run_ms(300)
    assert kb.link_get('dbg.settings')['pending'] == []
    assert dbg(kb)['ovr_origin'] == 'keyboard'
    override(kb, 'awake', for_s)                            # what m80d sends inside apply
    t0 = kb.ms
    d = dbg(kb)
    assert (d['override'], d['ovr_origin']) == ('awake', 'link')
    run_until(kb, t0 + 89000)
    assert new_events(kb) == []
    run_until(kb, t0 + 90500, step_ms=500)
    d = dbg(kb)
    assert (d['state'], d['override'], d['ovr_origin']) == ('on', 'none', None)
    e = wait_display(kb, 'dim', 'host_lost', timeout_ms=125000, step_ms=1000)
    assert 209000 <= e['at_ms'] - t0 <= 212000
    assert_healthy(kb)


def test_p11_dbg_power_reports_origin_and_contact():
    """P11: dbg.power "ovr_origin" ("link" | "keyboard" | null) and "contact_ms" (ms since the last valid host frame,
    null before any)."""
    kb = boot()
    d = dbg(kb)                                             # the first frame since boot
    assert d['contact_ms'] is None and d['ovr_origin'] is None
    kb.run_ms(2000)
    assert 1900 <= dbg(kb)['contact_ms'] <= 2300
    hello_as(kb, HOST_A)
    override(kb, 'awake')
    kb.run_ms(30000)
    d = dbg(kb)
    assert 29900 <= d['contact_ms'] <= 30500
    assert (d['override'], d['ovr_origin']) == ('awake', 'link')
    assert kb.link_set('dbg.power', {'keyboard': {'mode': 'sleep'}}) == {}
    d = dbg(kb)
    assert (d['override'], d['ovr_origin'], d['state']) == ('sleep', 'keyboard', 'off')
    assert kb.link_set('dbg.power', {'keyboard': {'mode': 'none'}}) == {}
    assert dbg(kb)['ovr_origin'] is None
    for bad in ({'keyboard': {'mode': 'nap'}}, {'keyboard': {'mode': 'awake', 'for_s': 30 * 86400 + 1}},
                {'keyboard': 'awake'}):
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.power', bad)
        assert e.value.code == 2, bad
    assert_healthy(kb)
