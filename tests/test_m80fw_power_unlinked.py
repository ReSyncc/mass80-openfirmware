"""power: the screen's timer without a computer, `power.unlinked_off_s` (docs/contracts/clock/ "Screen off without a
computer", C10, "Keys"; lane clock-power-fw), its Screen off row and page under Settings -> Keyboard, and the ambient
clock's 12-hour form and time-unknown look, on the custom firmware in the emulator, virtual time, the test acting as the
computer where there is one. Every expected value comes from the clock contract's fixtures
(docs/contracts/clock/fixtures/unlinked_cases.json, vectors.json clock_*) and its reference model (gen_fixtures.py).

* While no computer is linked (appstate_linked: a HELLO and a frame within 15 s) the inactivity timers are T - min(60,
  T / 2) (DIM) and T (OFF), T = power.unlinked_off_s (default 1800); T = 0: none, the static watchdog still latches
  AMBIENT; while linked the computer's policy applies; a link that goes silent applies the unlinked timers from the
  last activity.
* control GET / SET power.unlinked_off_s with the vectors; ERR 2 for 30, 90 and the fixture's other refused values;
  NVS across a restart.
* Settings -> Keyboard -> Screen off ("WITHOUT A COMPUTER", value "30 MIN", About after it at y 288); the Screen off
  page: five Choice rows (SD_ROW_CHOICE), the check on the value in force, none for a value a computer set, the
  caption's two forms; a pick stores, moves the check and reports CHANGED (vector shape) when attached, nothing
  without a computer; a tap on the row in force does nothing; any answer leaves the keyboard's value.
* The ambient clock: 12-hour ("9:41", no AM / PM) after clock.h12, "--:--" in fixed.ambient-clock and type.clock-s
  while the time is unknown.

Screens for review: build/screens/power_unlinked_*.png; goldens tests/golden/m80fw_settings_screen_off*.png (compared
by eye with design/reference/png/keyboard/graphite/settings-screen-off.png and settings-screen-off-custom.png).
"""
import calendar
import json
import os
import cbor2
import pytest
from m80fw_util import (ROOT, FW, Mass80, requires_fw, boot, hello, hold_lit, assert_healthy, check_golden,
                        theme_colors, m80link, LinkError, CONTROL, INFO, TIME_SET, PING, SET, GET)
from test_m80fw_power import (CHAN, POLICY_SET, fresh, policy, dbg, events, wait_display, no_display, duty,
                              settle_on, MIDDLE)
from test_m80fw_settings_device import (hello_named, show_settings, ui, row_center, page_rows, check_stacked,
                                        settings, hide_dock, save, changed_reqs, wait_changed, answer, px, has_color,
                                        has_near, check_tokens_only, BACK)
from test_m80fw_type import asset_id, expected_box, check_box, ink

pytestmark = requires_fw

FIX = os.path.join(ROOT, 'docs', 'contracts', 'clock', 'fixtures')
with open(os.path.join(FIX, 'unlinked_cases.json')) as f:
    CASES = json.load(f)
KEY = 'power.unlinked_off_s'
CHANGED = 8
CHOICES = CASES['choices']                                  # page order: 300, 900, 1800, 3600, 0
ROW_IDS = [c['row'] for c in CHOICES]
LONG = {'dim_after_s': 86400, 'off_after_s': 86400, 'pixel_shift': False, 'static_limit_s': 86400}
TZ = 60
T0 = calendar.timegm((2026, 11, 12, 9, 41, 0)) * 1000      # 10:41 at UTC+1


def _fixed(name):
    """A fixed colour (never themed) from the generated ui_tokens.h: UI_FIXED_<NAME>_RGB888."""
    import re
    with open(os.path.join(ROOT, 'firmware', 'components', 'ui', 'include', 'ui_tokens.h')) as f:
        v = int(re.search(r'#define UI_FIXED_%s_RGB888\s+0x([0-9a-fA-F]+)u' % name, f.read()).group(1), 16)
    return (v >> 16, (v >> 8) & 0xFF, v & 0xFF)


AMBIENT_CLOCK = _fixed('AMBIENT_CLOCK')                     # fixed.ambient-clock (design/components/keyboard/ambient-clock.md)


def vec(name):
    return m80link.vector(name)


def vec_payload(name):
    return cbor2.loads(bytes.fromhex(vec(name)['payload_hex']))


def text_of(value):
    return next(a['text'] for a in CASES['accepted'] if a['value'] == value)


def unlinked(kb):
    return kb.link_get(KEY)


def run_quiet(kb, ms, step_ms=60000):
    """ms of virtual time with no frame from the computer."""
    end = kb.ms + ms
    while kb.ms < end:
        kb.run_ms(min(step_ms, end - kb.ms))


def run_linked(kb, ms, every_ms=5000):
    """ms of virtual time while the computer keeps the link up (a PING every 5 s; a USER_STATE is not sent, so the
    computer's word on the user is not activity)."""
    end = kb.ms + ms
    while kb.ms < end:
        kb.run_ms(min(every_ms, end - kb.ms))
        assert kb.link_request(CONTROL, PING, b'k') == b'k'


def first_event(kb, cursor):
    ev = events(kb)
    return ev[cursor] if len(ev) > cursor else None


def activity_ms(kb):
    """The device ms of the last activity as the timers see it (dbg.power now_ms - idle_ms)."""
    p = dbg(kb)
    return p['now_ms'] - p['idle_ms']


def no_computer(**kw):
    """A keyboard with no computer: never a HELLO; a stored policy (set over the link once: the link needs no HELLO
    for that) whose timers are not the ones that apply."""
    kb = Mass80(FW, sdcard='', **kw).boot()
    assert kb.link_request(CHAN, POLICY_SET, LONG) == {}
    kb.power_cursor = len(events(kb))
    return kb


# ------------------------------------------------------------------------------------------------ the timers
def test_without_a_computer_dim_at_29_min_off_at_30():
    """A stored policy with long timers (and the static watchdog out of the way), no link: Home stays ON until 29 min
    after the last activity, DIM at 29 min, OFF at 30 min, `why` timer -- the policy's 86400 s do not apply."""
    kb = no_computer()
    assert unlinked(kb) == CASES['default'] == 1800
    d = dbg(kb)
    assert d['linked'] is False and (d['timer_dim_s'], d['timer_off_s']) == (1740, 1800)
    a = activity_ms(kb)
    run_quiet(kb, 1740_000 - (kb.ms - a) - 5000)            # 5 s before 29 min
    assert events(kb)[kb.power_cursor:] == [] and dbg(kb)['state'] == 'on'
    e = wait_display(kb, 'dim', 'timer', timeout_ms=10_000)
    assert abs(e['t_ms'] - (a + 1740_000)) <= 200, (e, a)
    e = wait_display(kb, 'off', 'timer', timeout_ms=70_000)
    assert abs(e['t_ms'] - (a + 1800_000)) <= 200, (e, a)
    assert_healthy(kb)


def test_never_without_a_computer():
    """SET power.unlinked_off_s 0: no DIM or OFF for 45 min; then 0 with the default static limit (600 s): AMBIENT
    static_watchdog at 10 min and nothing after."""
    kb = no_computer()
    assert kb.link_request(CONTROL, SET, {'key': KEY, 'value': 0}) == {}
    d = dbg(kb)
    assert (d['timer_dim_s'], d['timer_off_s']) == (None, None)
    run_quiet(kb, 45 * 60_000)
    assert events(kb)[kb.power_cursor:] == [] and dbg(kb)['state'] == 'on'
    assert_healthy(kb)


def test_never_still_lets_the_static_watchdog_latch_ambient():
    kb = Mass80(FW, sdcard='').boot()
    assert kb.link_request(CHAN, POLICY_SET, {'pixel_shift': False}) == {}   # the defaults: static_limit_s 600
    assert kb.link_request(CONTROL, SET, {'key': KEY, 'value': 0}) == {}
    kb.power_cursor = len(events(kb))
    a = activity_ms(kb)
    e = wait_display(kb, 'ambient', 'static_watchdog', timeout_ms=11 * 60_000)
    assert 570_000 <= e['t_ms'] - a <= 660_000, (e, a)        # ~600 s of static content (sampled every 2 s)
    run_quiet(kb, 5 * 60_000)                               # and nothing after
    assert events(kb)[kb.power_cursor:] == [] and dbg(kb)['state'] == 'ambient'
    assert_healthy(kb)


def test_linked_the_computers_policy_then_silent_the_unlinked_timers():
    """Linked with power_policy_set_req (the defaults): DIM at 120 s. Then a link that goes silent for 15 s applies the
    unlinked timers from the last activity: with T = 600 set meanwhile, after a touch no DIM at 120 s but at 540 s."""
    kb = boot()
    hello(kb)
    assert kb.link_call(CHAN, POLICY_SET, raw_payload=bytes.fromhex(vec('power_policy_set_req')['payload_hex']))[
        'kind'] == m80link.RSP
    assert kb.link_request(CHAN, POLICY_SET, {'pixel_shift': False, 'static_limit_s': 86400}) == {}
    kb.tap(*MIDDLE)
    a = activity_ms(kb)
    kb.power_cursor = len(events(kb))
    assert dbg(kb)['linked'] is True and (dbg(kb)['timer_dim_s'], dbg(kb)['timer_off_s']) == (120, 300)
    run_linked(kb, 125_000)
    e = first_event(kb, kb.power_cursor)
    assert e and (e['state'], e['why']) == ('dim', 'timer') and abs(e['t_ms'] - (a + 120_000)) <= 300, e
    kb.power_cursor += 1
    assert kb.link_request(CONTROL, SET, {'key': KEY, 'value': 600}) == {}  # (linked: the policy's still apply)
    assert (dbg(kb)['timer_dim_s'], dbg(kb)['timer_off_s']) == (120, 300)
    # silence: the link lapses after 15 s; the unlinked timers from the last activity (a touch now). Nothing in this
    # stretch may send a frame: any frame after the HELLO -- a GET too -- is the link (appstate_linked) for 15 s.
    kb.tap(*MIDDLE)
    wait_display(kb, 'on', 'touch', timeout_ms=1000)
    a = activity_ms(kb)
    run_quiet(kb, 20_000)
    d = dbg(kb)                                             # (this GET links it again for 15 s: harmless here)
    assert d['linked'] is False and (d['timer_dim_s'], d['timer_off_s']) == (540, 600)
    run_quiet(kb, 310_000 - (kb.ms - a))                    # past the policy's 120 and 300 s: still ON
    assert events(kb)[kb.power_cursor:] == [] and kb.m.ledc.duty(0) == duty(80)   # (no frame: no GET here)
    run_quiet(kb, 540_000 - (kb.ms - a) - 5000)
    e = wait_display(kb, 'dim', 'timer', timeout_ms=10_000)
    assert abs(e['t_ms'] - (a + 540_000)) <= 200, (e, a)
    e = wait_display(kb, 'off', 'timer', timeout_ms=70_000)
    assert abs(e['t_ms'] - (a + 600_000)) <= 200, (e, a)
    assert_healthy(kb)


def test_a_link_lost_while_dimmed_never_brightens():
    """DIM by the computer's policy, then the link lapses: the unlinked timers are longer, but without activity the
    display never gets brighter; it goes OFF at T after the last activity."""
    kb = boot()
    hello(kb)
    assert kb.link_request(CHAN, POLICY_SET, {'dim_after_s': 30, 'off_after_s': 86400, 'pixel_shift': False,
                                              'static_limit_s': 86400}) == {}
    kb.tap(*MIDDLE)
    a = activity_ms(kb)
    kb.power_cursor = len(events(kb))
    run_linked(kb, 31_000)
    wait_display(kb, 'dim', 'timer', timeout_ms=1000)
    assert kb.link_request(CONTROL, SET, {'key': KEY, 'value': 300}) == {}
    run_quiet(kb, 30_000)
    assert dbg(kb)['linked'] is False and dbg(kb)['state'] == 'dim'   # not back to ON (T - 60 = 240 s not reached)
    e = wait_display(kb, 'off', 'timer', timeout_ms=300_000)
    assert abs(e['t_ms'] - (a + 300_000)) <= 300, (e, a)
    assert [x['state'] for x in events(kb)[kb.power_cursor:]] == []
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ the key
def test_get_and_set_with_the_vectors():
    kb = boot()
    hello(kb)
    kb.run_ms(300)                                          # (the power tick reads the link every 100 ms)
    for req, rsp in (('clock_get_unlinked_off_req', 'clock_get_unlinked_off_rsp'),
                     ('clock_set_unlinked_off_req', 'clock_set_unlinked_off_rsp')):
        v = vec(req)
        f = kb.link_call(v['chan'], v['method'], raw_payload=bytes.fromhex(v['payload_hex']))
        assert f['kind'] == vec(rsp)['kind'] and f['raw'].hex() == vec(rsp)['payload_hex'], (req, f)
    assert unlinked(kb) == 900
    d = dbg(kb)
    assert d['linked'] is True and (d['timer_dim_s'], d['timer_off_s']) == (120, 300)   # linked: the policy's
    err = vec('clock_set_unlinked_off_err')
    for bad in (30, 90):
        f = kb.link_call(CONTROL, SET, {'key': KEY, 'value': bad})
        assert f['kind'] == err['kind'] and f['raw'].hex() == err['payload_hex']
    for r in CASES['refused']:
        with pytest.raises(LinkError) as e:
            kb.link_request(CONTROL, SET, {'key': KEY, 'value': r['value']})
        assert (e.value.code, e.value.msg) == (r['error']['code'], r['error']['msg']), r
    assert unlinked(kb) == 900
    for a in CASES['accepted']:
        assert kb.link_request(CONTROL, SET, {'key': KEY, 'value': a['value']}) == {}
        assert unlinked(kb) == a['value']
        d = dbg(kb)
        assert d['unlinked_off_s'] == a['value']
    # stored: a restart keeps the last one
    assert kb.link_request(CONTROL, SET, {'key': KEY, 'value': 600}) == {}
    kb2 = boot(flash_data=bytes(kb.m.flash.data))
    assert unlinked(kb2) == 600
    d = dbg(kb2)
    assert d['linked'] is False and (d['timer_dim_s'], d['timer_off_s']) == (540, 600)
    assert_healthy(kb)
    assert_healthy(kb2)


# ------------------------------------------------------------------------------------------------ the Settings rows
def open_keyboard(kb):
    kb.link_set('dbg.settings', {'close': True})
    show_settings(kb)
    kb.tap(*row_center(kb, 'keyboard'))
    kb.run_ms(500)
    assert ui(kb)['frames'] == ['keyboard']


def open_screen_off(kb):
    open_keyboard(kb)
    kb.tap(*row_center(kb, 'power_unlinked'))
    kb.run_ms(500)
    assert settings(kb)['open'] == 'power_unlinked' and ui(kb)['frames'] == ['keyboard', 'power_unlinked']


def so_rows(kb):
    return page_rows(ui(kb)['rows'], 2)


def levels(kb):
    r = so_rows(kb)
    return [r[i]['level'] for i in ROW_IDS]


def caption(kb):
    return dbg(kb)['screen_off_caption']


@pytest.fixture(scope='module')
def kp():
    """A keyboard with a computer attached (a HELLO with a host_id), held lit."""
    kb = Mass80(FW, sdcard='').boot()
    hello_named(kb)
    hold_lit(kb)
    show_settings(kb)
    return kb


def test_keyboard_page_has_screen_off_before_about(kp):
    """Settings -> Keyboard: Screen off at y 216 ("WITHOUT A COMPUTER", moon in purple, value "30 MIN", chevron), About
    after it at y 288 (design "Keyboard (sub-page)")."""
    kb = kp
    open_keyboard(kb)
    hide_dock(kb)
    r = page_rows(ui(kb)['rows'], 1)
    order = sorted(r, key=lambda k: r[k]['y'])
    assert order == ['clock_time', 'clock_state', 'clock_tz', 'clock_h12', 'power_unlinked', 'about'], order
    assert (r['power_unlinked']['y'], r['power_unlinked']['h']) == (216, 72)
    assert (r['about']['y'], r['about']['h']) == (288, 72)
    assert r['power_unlinked']['value'] == text_of(1800) == '30 MIN' and r['power_unlinked']['enabled']
    img = kb.image()
    t = theme_colors('graphite')
    save(img, 'power_unlinked_keyboard')
    check_stacked(img, t, r)
    y = 216
    assert px(img, 36, y + 19) == t['hue-purple-fill']                     # Screen off's tile
    assert has_near(img, (26, y + 26, 46, y + 46), t['hue-purple'])         # and its moon
    assert has_color(img, (72, y + 38, 260, y + 58), t['muted'])            # WITHOUT A COMPUTER
    assert has_color(img, (360, y + 26, 436, y + 46), t['muted'])           # 30 MIN, muted (a link row's value)
    assert has_near(img, (444, y + 26, 464, y + 46), t['muted'])            # chevron


def test_screen_off_page_layout(kp):
    """Five Choice rows of 72 px at y 48 ... 336, titles at x 16 with no icon tile, the check (accent, 20 px, right edge
    448) on "After 30 minutes" only; the caption at y 424 "APPLIES WHILE NO COMPUTER IS CONNECTED."."""
    kb = kp
    open_screen_off(kb)
    hide_dock(kb)
    r = so_rows(kb)
    assert sorted(r, key=lambda k: r[k]['y']) == ROW_IDS
    assert [(r[i]['y'], r[i]['h']) for i in ROW_IDS] == [(48, 72), (120, 72), (192, 72), (264, 72), (336, 72)]
    assert levels(kb) == [0, 0, 1, 0, 0]
    assert all(r[i]['value'] is None and r[i]['enabled'] for i in ROW_IDS)
    assert caption(kb) == 'APPLIES WHILE NO COMPUTER IS CONNECTED.'
    img = kb.image()
    t = theme_colors('graphite')
    save(img, 'power_unlinked_screen_off')
    check_stacked(img, t, r)
    for i, rid in enumerate(ROW_IDS):
        y = r[rid]['y']
        assert has_color(img, (16, y + 24, 60, y + 48), t['text'])          # the title from x 16: no tile before it
        assert not has_color(img, (16, y + 16, 56, y + 56), t['hue-purple-fill'])
        checked = has_near(img, (444, y + 26, 464, y + 46), t['accent'], tol=24)
        assert checked == (rid == 'power_unlinked_1800'), rid
    assert has_color(img, (16, 424, 400, 444), t['muted'])                  # the caption
    assert not has_color(img, (16, 408, 464, 424), t['text'])
    check_golden(img, 'm80fw_settings_screen_off')


def test_screen_off_tokens_and_paper(kp):
    """Every filled area a theme token, in every built-in theme (the settings-device audit); paper's golden."""
    kb = kp
    try:
        for theme_id in ('graphite', 'slate', 'midnight', 'ember', 'paper'):
            kb.link_set('dbg.theme', {'id': theme_id})
            kb.run_ms(600)
            img = kb.image()
            check_tokens_only(img, theme_id, 'screen off')
            if theme_id == 'paper':
                save(img, 'power_unlinked_screen_off_paper')
                check_golden(img, 'm80fw_settings_screen_off_paper')
    finally:                                                # (also when a golden was just created: the next test's
        kb.link_set('dbg.theme', {'id': 'graphite'})        #  frames are graphite's)
        kb.run_ms(600)


def test_pick_stores_moves_the_check_and_reports(kp):
    """A tap on "After 15 minutes": stored at once (GET 900), the check moves (one repaint), a CHANGED shaped like
    clock_changed_unlinked_off_req with 900 goes to the computer, which acknowledges; "Never" sends the vector's own
    payload; an answer from an older service (ERR 4) changes nothing and shows nothing."""
    kb = kp
    changed_reqs(kb)
    kb.tap(*row_center(kb, 'power_unlinked_900'))
    kb.run_ms(300)
    assert unlinked(kb) == 900 and levels(kb) == [0, 1, 0, 0, 0]
    assert caption(kb) == 'APPLIES WHILE NO COMPUTER IS CONNECTED.'
    reqs = wait_changed(kb)
    want = dict(vec_payload('clock_changed_unlinked_off_req'), value=900)
    assert len(reqs) == 1 and reqs[0]['payload'] == want
    answer(kb, reqs[0], 'clock_changed_h12_rsp')                            # {"ok": true}: the time feature's ack
    assert settings(kb)['pending'] == [] and unlinked(kb) == 900
    kb.tap(*row_center(kb, 'power_unlinked_0'))
    kb.run_ms(300)
    reqs = wait_changed(kb)
    assert reqs[0]['raw'].hex() == vec('clock_changed_unlinked_off_req')['payload_hex']
    answer(kb, reqs[0], 'settings_device_changed_unknown_key_err')          # a service before the clock contract
    assert unlinked(kb) == 0 and levels(kb) == [0, 0, 0, 0, 1]
    assert settings(kb)['toast'] is None
    d = dbg(kb)
    assert d['unlinked_off_s'] == 0
    # a tap on the row in force does nothing (the pressed look, nothing else)
    kb.tap(*row_center(kb, 'power_unlinked_0'))
    kb.run_ms(2000)
    assert changed_reqs(kb) == [] and unlinked(kb) == 0 and levels(kb) == [0, 0, 0, 0, 1]
    # Back: the Keyboard row reads the new value
    kb.tap(*BACK)
    kb.run_ms(500)
    assert ui(kb)['frames'] == ['keyboard'] and page_rows(ui(kb)['rows'], 1)['power_unlinked']['value'] == 'NEVER'


def test_a_value_set_from_a_computer_marks_no_row(kp):
    """SET 600 from the computer while the page is open: no check, the caption "NOW 10 MIN, SET FROM A COMPUTER.",
    the Keyboard row "10 MIN" (reference settings-screen-off-custom)."""
    kb = kp
    open_screen_off(kb)
    assert kb.link_request(CONTROL, SET, {'key': KEY, 'value': 600}) == {}
    kb.run_ms(600)
    assert levels(kb) == [0, 0, 0, 0, 0]
    assert caption(kb) == 'NOW 10 MIN, SET FROM A COMPUTER.'
    hide_dock(kb)
    img = kb.image()
    t = theme_colors('graphite')
    save(img, 'power_unlinked_screen_off_custom')
    for rid in ROW_IDS:
        y = so_rows(kb)[rid]['y']
        assert not has_near(img, (444, y + 26, 464, y + 46), t['accent'], tol=24), rid
    check_golden(img, 'm80fw_settings_screen_off_custom')
    assert changed_reqs(kb) == []                                           # a SET is never reported back
    # a pick from here checks a row again
    kb.tap(*row_center(kb, 'power_unlinked_3600'))
    kb.run_ms(300)
    assert levels(kb) == [0, 0, 0, 1, 0] and caption(kb) == 'APPLIES WHILE NO COMPUTER IS CONNECTED.'
    reqs = wait_changed(kb)
    assert reqs[0]['payload'] == {'key': KEY, 'value': 3600}
    answer(kb, reqs[0], 'clock_changed_h12_rsp')
    kb.link_set('dbg.settings', {'close': True})
    kb.run_ms(300)
    assert caption(kb) == ''
    assert_healthy(kb)


def test_no_computer_pick_is_stored_and_never_reported():
    kb = no_computer()
    assert settings(kb)['attached'] is False
    kb.link_set('dbg.settings', {'open': 'power_unlinked'})
    kb.run_ms(500)
    kb.tap(*row_center(kb, 'power_unlinked_300'))
    kb.run_ms(500)
    assert unlinked(kb) == 300 and settings(kb)['sent'] == 0 and settings(kb)['pending'] == []
    d = dbg(kb)
    assert (d['timer_dim_s'], d['timer_off_s']) == (240, 300)
    kb.run_ms(2000)
    assert changed_reqs(kb) == []
    kb2 = boot(flash_data=bytes(kb.m.flash.data))
    assert unlinked(kb2) == 300
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ the ambient clock
def ambient_kb(time_ms=None, h12=False):
    """AMBIENT by the timers with always_on_clock, the link kept up meanwhile (so the policy's timers apply)."""
    kb = boot()
    hello(kb)
    if time_ms is not None:
        assert kb.link_request(CONTROL, TIME_SET, {'unix_ms': time_ms, 'tz_min': TZ}) == {}
    assert kb.link_request(CONTROL, SET, {'key': 'clock.h12', 'value': h12}) == {}
    assert policy(kb, dim_after_s=5, off_after_s=10, always_on_clock=True, pixel_shift=False,
                  static_limit_s=86400) == {}
    kb.power_cursor = len(events(kb))
    wait_display(kb, 'ambient', 'timer', timeout_ms=15_000)
    kb.run_ms(3000)                                         # (the refresh pass runs first: 1.5 s)
    return kb


def ambient_box(kb, text):
    d = dbg(kb)
    assert d['ambient'] and d['ambient_text'] == text, d
    x, y = d['ambient_x'], d['ambient_y']
    want, _ = expected_box(asset_id('clock-s', 'geist'), text, ('centre', x, y, 208))
    got, _ = ink(kb.image(), (0, 0, 480, 480))
    check_box(got, want, 'ambient ' + text)
    return got


def test_ambient_clock_in_12_hour_time():
    """clock.h12 true: the ambient clock reads "1:07" at 13:07 (no AM or PM), in type.clock-s, centred in its block;
    back to "13:07" at once when the setting changes (one repaint of the block)."""
    kb = ambient_kb(calendar.timegm((2026, 11, 12, 12, 7, 0)) * 1000, h12=True)
    ambient_box(kb, '1:07')
    save(kb.image(), 'power_unlinked_ambient_12h')
    assert kb.link_request(CONTROL, SET, {'key': 'clock.h12', 'value': False}) == {}
    kb.run_ms(600)
    ambient_box(kb, '13:07')
    assert_healthy(kb)


def test_ambient_clock_time_unknown():
    """No time: "--:--" in fixed.ambient-clock and type.clock-s (the clock glyph set's hyphen), same block and walk
    (reference ambient-unknown); a TIME_SET replaces it with the time."""
    kb = ambient_kb()
    got = ambient_box(kb, '--:--')
    img = kb.image()
    save(img, 'power_unlinked_ambient_unknown')
    assert has_near(img, got, AMBIENT_CLOCK, tol=8)                     # fixed.ambient-clock, not muted or text
    assert kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0, 'tz_min': TZ}) == {}
    kb.run_ms(600)
    ambient_box(kb, '10:41')
    assert_healthy(kb)
