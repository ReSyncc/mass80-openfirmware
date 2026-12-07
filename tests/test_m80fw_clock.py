"""The clock (docs/contracts/clock/, firmware lane clock-fw) on the custom firmware in the emulator, the test acting as
the computer: time that survives restarts (the record in RTC memory, its restore at start-up, one test per reset
kind), the states and INFO "clock", TIME_SET before the floor, dbg.clock_keep, the keyboard-wide 12-hour setting
(control GET / SET, NVS, the CHANGED report), Home's time-unknown look, and the Settings page's Keyboard row and page
with About under it (amended 2026-11-15, design C-D1 and C-D3).

The emulator's LP timer (emu/periph/lp_timer.py, seam CK4) counts at 136 kHz from the last power cycle and is carried
by emu/soc.py through chip resets; `kb.m.lp_timer.rate_hz` / `.advance_s(s)` and the board switch
`kb.m.board.lp_timer_on_rtc` are the test hooks. Crashes and hangs need the test build: test_m80fw_clock_crash.py.

Every expected value comes from the contract's fixtures and golden frames (docs/contracts/clock/fixtures/, its reference
model gen_fixtures.py). Screens for review: build/screens/clock_*.png; goldens tests/golden/m80fw_clock_unknown*.png and
m80fw_settings_keyboard*.png (compared by eye with design/reference/png/keyboard/<theme>/home-time-unknown.png,
settings-keyboard.png, settings-keyboard-unset.png)."""
import datetime
import importlib.util
import os
import re
import pytest
from m80fw_util import (ROOT, FW, requires_fw, Mass80, hold_lit, assert_healthy, check_golden, theme_colors, LinkError,
                        CONTROL, INFO, TIME_SET, REBOOT, m80link)
from test_m80fw_settings_device import (hello_named, show_settings, ui, row_center, page_rows, check_stacked, settings,
                                        hide_dock, save, changed_reqs, wait_changed, answer, px, has_color, has_near,
                                        check_tokens_only, BACK, CANCEL_BTN, FLASH_CANCEL)
from test_m80fw_type import asset_id, CORE

pytestmark = requires_fw

FIX = os.path.join(ROOT, 'docs', 'contracts', 'clock', 'fixtures')
_spec = importlib.util.spec_from_file_location('clock_model', os.path.join(FIX, 'gen_fixtures.py'))
MODEL = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(MODEL)              # the contract's reference model: pack / parse / restore / row texts

TZ_MST = 'MST7MDT,M3.2.0,M11.1.0'
MST = datetime.timezone(datetime.timedelta(hours=-7))   # November: no DST
U0 = 1794500000000                           # fixtures' time: 2026-11-12 09:13:20 MST (vector time_set_posix_tz)
GOLD_MS = 1794505260000                      # 2026-11-12 10:41:00 MST: the design references' "10:41 · THU 12 NOV"
POLICY = {'dim_after_s': 86400, 'off_after_s': 86400, 'pixel_shift': False, 'static_limit_s': 86400}
POWER, POLICY_SET = 6, 2


# ------------------------------------------------------------------------------------------------ helpers
def vector_payload(name):
    import cbor2
    return cbor2.loads(bytes.fromhex(m80link.vector(name)['payload_hex']))


def keep(kb):
    return kb.link_get('dbg.clock_keep')


def rtc_bytes(kb):
    """clock_rtc[2] as RTC memory holds it (240 bytes)."""
    return bytes(kb.m.read(kb.m.sym_by_name['clock_rtc'], 2 * MODEL.SIZE))


def rtc_slots(kb):
    b = rtc_bytes(kb)
    return [b[:MODEL.SIZE], b[MODEL.SIZE:]]


def clock_record(kb, s0, s1):
    """Write the two slots (bytes, from MODEL.pack or as read), as rtc_record() does for the safe-mode record."""
    kb.m.write(kb.m.sym_by_name['clock_rtc'], bytes(s0) + bytes(s1))


def newest(kb):
    """(slot index, parsed fields) of the newest valid slot, by the reference model."""
    best = None
    for i, b in enumerate(rtc_slots(kb)):
        f, _ = MODEL.parse(b)
        if f is not None and (best is None or MODEL.newer(f['seq'], best[1]['seq'])):
            best = (i, f)
    return best


class Clock:
    """The computer's clock: what a TIME_SET set, and the virtual instant it was set at."""
    def __init__(self, kb, unix_ms):
        self.kb, self.unix_ms, self.at = kb, unix_ms, kb.ms

    def now_ms(self):
        return self.unix_ms + (self.kb.ms - self.at)


def time_set(kb, unix_ms=U0, tz=TZ_MST, tz_min=-420):
    p = {'unix_ms': unix_ms, 'tz_min': tz_min}
    if tz is not None:
        p['tz'] = tz
    assert kb.link_request(CONTROL, TIME_SET, p) == {}
    return Clock(kb, unix_ms)


def device_ms(kb):
    return kb.link_get('dbg.time')['unix_ms']


def assert_time(kb, clock, tol_ms=5):
    """dbg.time = the time set + the virtual time elapsed since (+- tol_ms)."""
    got, want = device_ms(kb), clock.now_ms()
    assert abs(got - want) <= tol_ms, f'device {got}, expected {want:.0f} ({got - want:+.1f} ms)'


def clock_lines(kb):
    return [l.split('clock: ', 1)[1] for l in kb.lines if re.search(r'\bclock: (not )?kept \(', l)]


def boot_after_reset(kb):
    """Run the restarted chip until start-up has finished."""
    kb.boot()
    return kb


def reboot(kb, mode='normal'):
    n = kb.reset_count
    assert kb.link_request(CONTROL, REBOOT, {'mode': mode}) == {}
    kb.wait_reset(since=n)
    return kb


def chip_reset(kb, kind, cause, why):
    """A chip reset of `kind` with the ROM cause `cause`, now (emu/soc.py chip_reset), then start-up."""
    kb.m.request_reset(kind, cause, why)
    kb.m.apply_reset()
    return boot_after_reset(kb)


def settle(kb):
    """Let the boot be confirmed (30 s): resets the firmware did not announce count as failed starts for safe mode."""
    kb.wait_log(r'safemode: boot confirmed', timeout_ms=40_000)


def check_kept(kb, clock, reset_reason, tol_ms=5):
    k = keep(kb)
    assert (k['state'], k['why']) == ('kept', 'kept'), k
    assert k['slot'] in (0, 1) and k['gap_ms'] is not None
    assert clock_lines(kb)[-1] == f"kept (reset {reset_reason}, gap {k['gap_ms']} ms)"
    assert_time(kb, clock, tol_ms)
    info = kb.link_request(CONTROL, INFO)
    assert info['clock']['state'] == 'kept' and info['reset_reason'] == reset_reason
    assert kb.link_get('dbg.time')['tz'] == TZ_MST
    return k


def check_none(kb, why, reset_reason):
    k = keep(kb)
    assert (k['state'], k['why'], k['slot'], k['gap_ms']) == ('none', why, None, None), k
    assert clock_lines(kb)[-1] == f'not kept (reset {reset_reason}: {why})'
    assert kb.link_request(CONTROL, INFO)['clock'] == vector_payload('clock_info_rsp_none')['clock']
    assert kb.link_get('dbg.clock') == '--:--' and kb.link_get('dbg.time')['valid'] is False
    return k


def local(ms):
    return datetime.datetime.fromtimestamp(ms / 1000, MST)


def model_tm(d):
    return {'year': d.year, 'month': d.month, 'day': d.day, 'wday': (d.weekday() + 1) % 7, 'hour': d.hour,
            'minute': d.minute}


def lit_without_computer(kb):
    """No HELLO: long timers so the display stays on (the power policy needs no computer)."""
    assert kb.link_request(POWER, POLICY_SET, POLICY) == {}


def open_keyboard_by_taps(kb):
    kb.link_set('dbg.settings', {'close': True})
    show_settings(kb)
    kb.tap(*row_center(kb, 'keyboard'))
    kb.run_ms(500)
    assert settings(kb)['open'] == 'keyboard' and ui(kb)['frames'] == ['keyboard']


def kb_rows(kb):
    return page_rows(ui(kb)['rows'], 1)


# ------------------------------------------------------------------------------------------------ one keyboard
@pytest.fixture(scope='module')
def kb():
    kb = Mass80(FW, sdcard='').boot()        # power-on, no computer yet
    lit_without_computer(kb)
    return kb


def test_power_on_dashes_everywhere(kb):
    k = check_none(kb, 'power_loss', 'poweron')
    assert k['writes'] == 0 and k['h12'] is False and k['lp_sys_rst'] is False
    assert [s['valid'] for s in k['slots']] == [False, False]
    assert k['cal'] == pytest.approx(MODEL.CAL_136K, abs=20)      # this boot's calibration of the 136 kHz RC
    assert 0 < k['lp_now'] < 136000 * 10                          # the LP timer runs from the power-on
    ui_text = kb.link_get('dbg.ui')
    assert ui_text['date'] == 'TIME NOT SET'
    labels = kb.link_get('dbg.type')['labels']
    assert labels['clock'] == [asset_id('clock-l', 'geist'), CORE['type']['clock-l']['tracking']]
    assert labels['date'] == [asset_id('mono-s', 'geist'), CORE['type']['mono-s']['tracking']]
    assert_healthy(kb)


def test_home_time_unknown_look(kb):
    """clock.md "Time unknown": "--:--" in color.muted in the large time box, centred, in type.clock-l; "TIME NOT SET"
    in place of the date (y 288, mono-s, muted); nothing in the time's colour (reference home-time-unknown)."""
    kb.link_set('dbg.screen', 'home')
    kb.run_ms(600)
    hide_dock(kb)
    for theme_id in ('graphite', 'paper'):
        kb.link_set('dbg.theme', {'id': theme_id})
        kb.run_ms(600)
        img = kb.image()
        t = theme_colors(theme_id)
        save(img, f'clock_unknown_{theme_id}')
        assert has_color(img, (16, 140, 464, 276), t['muted'])                 # the dashes and the colon
        assert not has_color(img, (16, 140, 464, 276), t['text'])              # not drawn as a time
        assert has_color(img, (16, 288, 464, 308), t['muted'])                 # "TIME NOT SET"
        assert not has_color(img, (16, 286, 464, 310), t['text-2'])            # no date
        # centred like a time: the run is 245 px (clock.md), its ink inside x 117..363 and around the centre
        xs = [x for x in range(16, 464) for y in range(150, 270, 4) if px(img, x, y) == t['muted']]
        assert xs and 110 <= min(xs) and max(xs) <= 370 and abs((min(xs) + max(xs)) / 2 - 240) <= 8, (min(xs), max(xs))
        check_golden(img, 'm80fw_clock_unknown' + ('' if theme_id == 'graphite' else '_paper'))
    kb.link_set('dbg.theme', {'id': 'graphite'})
    kb.run_ms(600)


def test_no_computer_switch_is_stored_and_never_reported(kb):
    """24-hour time works with no computer: stored on the keyboard (NVS), nothing is sent then or later."""
    open_keyboard_by_taps(kb)
    r = kb_rows(kb)
    assert r['clock_h12']['level'] == 1 and keep(kb)['h12'] is False             # 24-hour by default
    kb.tap(*row_center(kb, 'clock_h12'))
    kb.run_ms(500)
    assert kb_rows(kb)['clock_h12']['level'] == 0
    assert kb.link_get('clock.h12') is True and keep(kb)['h12'] is True
    assert settings(kb)['attached'] is False and settings(kb)['sent'] == 0
    kb.run_ms(2000)
    assert changed_reqs(kb) == []


def test_keyboard_page_with_nothing_set(kb):
    """Reference settings-keyboard-unset: "—", "NOT SET", "—" in muted; 24-hour off; chip NO COMPUTER."""
    hide_dock(kb)
    u = ui(kb)
    r = page_rows(u['rows'], 1)
    assert (r['clock_time']['value'], r['clock_state']['value'], r['clock_tz']['value']) == ('—', 'NOT SET', '—')
    assert u['chip'] == 'NO COMPUTER'
    img = kb.image()
    t = theme_colors('graphite')
    save(img, 'clock_keyboard_unset')
    for k in ('clock_time', 'clock_state', 'clock_tz'):                         # the values in muted, not text
        y = r[k]['y']
        assert has_near(img, (300, y + 6, 464, y + 26), t['muted'], tol=24), k
        assert not has_near(img, (300, y + 6, 464, y + 26), t['text'], tol=24), k
    check_golden(img, 'm80fw_settings_keyboard_unset')


def test_time_set_replaces_the_dashes(kb):
    hello_named(kb)
    hold_lit(kb)
    changed_reqs(kb)
    kb.link_set('clock.h12', False)                                             # (the computer may set it)
    v = vector_payload('time_set_posix_tz')
    c = time_set(kb, v['unix_ms'], v['tz'], v['tz_min'])
    kb.run_ms(300)                                                              # one refresh
    assert kb.link_get('dbg.clock') == '09:13'
    k = keep(kb)
    assert (k['state'], k['why']) == ('synced', 'power_loss')                  # (this boot's restore outcome)
    kb.run_ms(800)                                                              # within 1.1 s of the TIME_SET
    k = keep(kb)
    assert k['writes'] >= 1
    i, f = newest(kb)
    assert f['tz'] == TZ_MST and f['set_ms'] == U0 and f['flags'] == 0
    assert abs(f['anchor_unix_us'] // 1000 - c.now_ms()) <= 1100
    assert k['slots'][i]['valid'] and k['slots'][i]['seq'] == f['seq']
    assert kb.link_request(CONTROL, INFO)['clock'] == {'state': 'synced', 'set_ms': U0, 'skew_ms': None,
                                                       'span_s': None}
    r = kb_rows(kb)
    now = local(c.now_ms())
    assert r['clock_time']['value'] == MODEL.row_time('synced', model_tm(now), False)
    assert r['clock_state']['value'] == 'SYNCED 09:13'
    assert r['clock_tz']['value'] == 'MST · UTC-07:00'
    assert kb.link_get('dbg.ui')['date'] == 'THURSDAY 12 NOVEMBER'    # (Home's large date: docs/contracts/home/)


def test_anchors_every_second_alternate_slots(kb):
    seqs = []
    for _ in range(4):
        kb.run_ms(1000)
        i, f = newest(kb)
        seqs.append((i, f['seq'], f['anchor_lp']))
    assert [s[0] for s in seqs[1:]] == [1 - s[0] for s in seqs[:-1]]           # alternating slots
    assert [s[1] for s in seqs[1:]] == [s[1] + 1 for s in seqs[:-1]]           # seq + 1 each
    assert all(abs((b[2] - a[2]) - 136000) <= 13600 for a, b in zip(seqs, seqs[1:]))   # ~1 s of LP ticks apart


def test_keyboard_page_synced_golden(kb):
    """Reference settings-keyboard: the time synced today, 24-hour on (Screen off is clock-power-fw's row: About,
    the page's last row, sits right after the switch until it lands)."""
    c = time_set(kb, GOLD_MS)
    open_keyboard_by_taps(kb)
    hide_dock(kb)
    u = ui(kb)
    r = page_rows(u['rows'], 1)
    assert (r['clock_time']['value'], r['clock_state']['value'], r['clock_tz']['value']) == (
        '10:41 · THU 12 NOV', 'SYNCED 10:41', 'MST · UTC-07:00')
    assert [(r[k]['y'], r[k]['h']) for k in ('clock_time', 'clock_state', 'clock_tz', 'clock_h12')] == [
        (48, 32), (80, 32), (112, 32), (144, 72)]
    order = sorted(r, key=lambda k: r[k]['y'])
    assert order[-1] == 'about' and r['about']['h'] == 72                       # About: the last row
    assert r['about']['y'] == (288 if 'power_unlinked' in r else 216)
    assert r['about']['value'] == 'm80fw ' + kb.link_request(CONTROL, INFO)['fw_ver']
    assert r['clock_h12']['level'] == 1 and all(v['enabled'] for v in r.values())
    img = kb.image()
    t = theme_colors('graphite')
    save(img, 'clock_keyboard')
    check_stacked(img, t, r)
    for k in ('clock_time', 'clock_state', 'clock_tz'):                         # known values in text
        y = r[k]['y']
        assert has_color(img, (250, y + 6, 464, y + 26), t['text']), k
        assert has_color(img, (16, y + 6, 120, y + 26), t['muted']), k           # the key in mono caps, muted
    sy = r['clock_h12']['y']
    assert px(img, 36, sy + 19) == t['hue-teal-fill']                           # 24-hour time's tile
    assert has_near(img, (26, sy + 26, 46, sy + 46), t['hue-teal'])             # and its clock glyph
    assert px(img, 410, sy + 36) == t['accent']                                 # the switch on: accent track
    ay = r['about']['y']
    assert px(img, 36, ay + 19) == t['hue-blue-fill'] and has_near(img, (444, ay + 26, 464, ay + 46), t['muted'])
    assert has_near(img, (16, 18, 36, 38), t['text-2']) and has_color(img, (44, 18, 130, 38), t['text-2'])  # back
    assert kb.ms - c.at < 50_000                                                # (still 10:41)
    check_golden(img, 'm80fw_settings_keyboard')


def test_keyboard_page_tokens_and_paper_golden(kb):
    for theme_id in ('graphite', 'slate', 'midnight', 'ember', 'paper'):
        kb.link_set('dbg.theme', {'id': theme_id})
        kb.run_ms(600)
        img = kb.image()
        check_tokens_only(img, theme_id, 'keyboard', covered=0.75)
        if theme_id == 'paper':
            save(img, 'clock_keyboard_paper')
            check_golden(img, 'm80fw_settings_keyboard_paper')
    kb.link_set('dbg.theme', {'id': 'graphite'})
    kb.run_ms(600)


def test_main_page_keyboard_row(kb):
    """Main page: five rows, no scroll, Keyboard at y 368 in About's old slot (green tile, the caption, a chevron, no
    value); About is not on it."""
    kb.link_set('dbg.settings', {'close': True})
    show_settings(kb)
    hide_dock(kb)
    rows = page_rows(ui(kb)['rows'], 0)
    assert 'about' not in rows and rows['keyboard']['value'] is None and rows['keyboard']['h'] == 72
    if {'sleep_now', 'keep_awake', 'theme'} <= set(rows):                      # every v1 row: the design's page
        order = sorted(rows, key=lambda k: rows[k]['y'])
        assert order == ['brightness', 'sleep_now', 'keep_awake', 'theme', 'keyboard']
        assert rows['keyboard']['y'] == 368 and rows['keyboard']['y'] + 72 <= 464   # fits: no scrolling
    img = kb.image()
    save(img, 'clock_settings_main')
    t = theme_colors('graphite')
    y = rows['keyboard']['y']
    assert px(img, 36, y + 19) == t['hue-green-fill'], (y, rows)
    assert has_near(img, (26, y + 26, 46, y + 46), t['hue-green'])              # the kbd glyph
    assert has_color(img, (72, y + 10, 200, y + 34), t['text'])                 # "Keyboard" at y + 14
    assert has_color(img, (72, y + 38, 300, y + 58), t['muted'])                # "SAME ON EVERY COMPUTER"
    assert has_near(img, (444, y + 26, 464, y + 46), t['muted'])                # chevron


def test_about_under_keyboard_and_back(kb):
    open_keyboard_by_taps(kb)
    kb.tap(*row_center(kb, 'about'))
    kb.run_ms(500)
    assert settings(kb)['open'] == 'about' and ui(kb)['frames'] == ['keyboard', 'about']
    r = page_rows(ui(kb)['rows'], 2)
    assert {'about_firmware', 'restart', 'flash_mode'} <= set(r) and r['about_firmware']['y'] == 48
    kb.tap(*row_center(kb, 'restart'))                                          # a third level: the confirmation
    kb.run_ms(500)
    assert settings(kb)['open'] == 'restart' and ui(kb)['frames'] == ['keyboard', 'about', 'restart']
    kb.tap(*CANCEL_BTN)                                                         # back to the page it came from
    kb.run_ms(500)
    assert settings(kb)['open'] == 'about' and ui(kb)['frames'] == ['keyboard', 'about']
    kb.tap(*row_center(kb, 'flash_mode'))
    kb.run_ms(500)
    assert ui(kb)['frames'] == ['keyboard', 'about', 'flash_mode']
    kb.tap(*FLASH_CANCEL)
    kb.run_ms(500)
    assert ui(kb)['frames'] == ['keyboard', 'about']
    kb.tap(*BACK)                                                               # About's back: the Keyboard page
    kb.run_ms(500)
    assert settings(kb)['open'] == 'keyboard' and ui(kb)['frames'] == ['keyboard']
    kb.tap(*BACK)
    kb.run_ms(500)
    assert settings(kb)['open'] is None and ui(kb)['depth'] == 0
    assert kb.reset_count == 0
    for row in ('keyboard', 'about'):                                           # dbg.settings opens either directly
        assert kb.link_set('dbg.settings', {'open': row}) == {}
        kb.run_ms(300)
        assert ui(kb)['frames'] == [row]
    kb.link_set('dbg.settings', {'close': True})


def test_h12_get_set_vectors(kb):
    def call(name):
        v = m80link.vector(name)
        return kb.link_call(CONTROL, v['method'], raw_payload=bytes.fromhex(v['payload_hex']))
    kb.link_set('clock.h12', False)
    f = call('clock_get_h12_req')
    assert (f['kind'], f['raw'].hex()) == (m80link.RSP, m80link.vector('clock_get_h12_rsp')['payload_hex'])
    f = call('clock_set_h12_req')
    assert (f['kind'], f['raw'].hex()) == (m80link.RSP, m80link.vector('clock_set_h12_rsp')['payload_hex'])
    assert kb.link_get('clock.h12') is True
    for bad in ('yes', 1, None, {'v': True}):
        f = kb.link_call(CONTROL, 6, {'key': 'clock.h12', 'value': bad})
        assert (f['kind'], f['raw'].hex()) == (m80link.ERR, m80link.vector('clock_set_h12_err')['payload_hex'])
    assert kb.link_get('clock.h12') is True                                     # changed nothing


def test_h12_shows_in_the_rows(kb):
    c = time_set(kb, GOLD_MS)
    open_keyboard_by_taps(kb)
    kb.run_ms(300)
    r = kb_rows(kb)
    assert r['clock_h12']['level'] == 0                                         # the switch off
    now = local(c.now_ms())
    assert r['clock_time']['value'] == MODEL.row_time('synced', model_tm(now), True) == '10:41 AM · THU 12 NOV'
    assert r['clock_state']['value'] == 'SYNCED 10:41 AM'
    kb.link_set('clock.h12', False)
    kb.run_ms(400)
    assert kb_rows(kb)['clock_time']['value'] == '10:41 · THU 12 NOV' and kb_rows(kb)['clock_h12']['level'] == 1


def test_h12_switch_reported_while_attached(kb):
    """The switch with a computer attached: one CHANGED equal to clock_changed_h12_req; whatever the answer the
    keyboard keeps its value and shows no toast (it owns the value)."""
    changed_reqs(kb)
    assert settings(kb)['attached'] is True and kb.link_get('clock.h12') is False
    kb.tap(*row_center(kb, 'clock_h12'))                                        # 24-hour off: clock.h12 true
    reqs = wait_changed(kb)
    assert len(reqs) == 1
    assert reqs[0]['raw'].hex() == m80link.vector('clock_changed_h12_req')['payload_hex']
    answer(kb, reqs[0], 'settings_device_changed_unknown_key_err')             # a service without the key
    s = settings(kb)
    assert (s['pending'], s['toast']) == ([], None) and kb.link_get('clock.h12') is True
    kb.tap(*row_center(kb, 'clock_h12'))                                        # back on: reported as false
    reqs = wait_changed(kb)
    assert reqs[0]['payload'] == {'key': 'clock.h12', 'value': False}
    answer(kb, reqs[0], 'clock_changed_h12_rsp')                               # the time feature's acknowledgement
    s = settings(kb)
    assert (s['pending'], s['toast']) == ([], None) and kb.link_get('clock.h12') is False
    kb.tap(*row_center(kb, 'clock_h12'))
    reqs = wait_changed(kb)
    answer(kb, reqs[0], 'clock_changed_h12_rsp')
    assert kb.link_get('clock.h12') is True
    kb.run_ms(2000)
    assert changed_reqs(kb) == []                                               # one report each, nothing retried
    kb.link_set('dbg.settings', {'close': True})


def test_power_cycle_loses_the_time_keeps_h12(kb):
    assert kb.link_get('clock.h12') is True
    kb.power_cycle().boot()
    check_none(kb, 'power_loss', 'poweron')
    assert kb.link_get('clock.h12') is True and keep(kb)['h12'] is True         # NVS
    c = time_set(kb)
    kb.run_ms(1100)
    assert keep(kb)['state'] == 'synced' and keep(kb)['writes'] >= 1
    assert_time(kb, c)
    kb.link_set('clock.h12', False)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ restarts
@pytest.fixture(scope='module')
def kr():
    """A keyboard for the restarts: a computer sets the time (time_set_posix_tz) and stays attached."""
    kb = Mass80(FW, sdcard='').boot()
    hello_named(kb)
    hold_lit(kb)
    kb.clock = time_set(kb)
    kb.run_ms(1500)
    return kb


def test_reboot_ten_minutes_after_the_time_set(kr):
    """REBOOT normal (0x0C) 10 min after the TIME_SET: kept; the time = the time set + the virtual time elapsed;
    Home shows the time from its first frame; the next TIME_SET measures skew and span (600 s)."""
    kb = kr
    for _ in range(12):
        kb.run_ms(50_000)
        kb.link_request(CONTROL, 2, 'ping')
    assert kb.ms - kb.clock.at >= 600_000
    first = len(kb.lines)
    reboot(kb)
    kb.wait_log(r'boot: cut to Home', timeout_ms=20_000)
    home_first = kb.link_get('dbg.clock')                                       # Home as the start-up screen cuts to it
    boot_after_reset(kb)
    assert re.fullmatch(r'\d\d:\d\d', home_first), home_first
    boot_lines = kb.lines[first:]
    at = lambda pat: next(i for i, l in enumerate(boot_lines) if re.search(pat, l))
    assert at(r'clock: kept \(') < at(r'ui: screen: home')                     # restored before the UI exists
    k = check_kept(kb, kb.clock, 'sw')
    assert 200 <= k['gap_ms'] <= 5000
    info = kb.link_request(CONTROL, INFO)['clock']
    assert info == {'state': 'kept', 'set_ms': U0, 'skew_ms': None, 'span_s': None}
    hello_named(kb)
    truth = int(kb.clock.now_ms())
    c = time_set(kb, truth)
    info = kb.link_request(CONTROL, INFO)['clock']
    assert info['state'] == 'synced' and info['set_ms'] == truth
    assert abs(info['skew_ms']) <= 5, info
    assert info['span_s'] in ((truth - U0) // 1000, (truth - U0) // 1000 + 1) and 600 <= info['span_s'] <= 640
    kb.clock = c


@pytest.mark.parametrize('kind,cause,reason', [
    ('system', 0x09, 'wdt'),          # RWDT core reset
    ('system', 0x03, 'sw'),           # core software reset (LP_SYS.SYS_SW_RST)
    ('system', 0x17, 'usb'),          # the flashing tool's USB-Serial-JTAG reset
    ('system', 0x07, 'wdt'),          # MWDT core reset
    ('rtc', 0x10, 'wdt'),             # RWDT system reset, LP SRAM and the LP timer kept (lp_timer_on_rtc 'keep')
])
def test_reset_kinds_that_keep_the_time(kr, kind, cause, reason):
    kb = kr
    kb.run_ms(2000)
    chip_reset(kb, kind, cause, f'test: {kind} {cause:#04x}')
    check_kept(kb, kb.clock, reason)
    settle(kb)


def test_newest_slot_broken_older_one_restores(kr):
    kb = kr
    kb.run_ms(1500)
    kb.m.request_reset('cpu', 0x0C, 'test: restart')
    kb.m.apply_reset()
    s = rtc_slots(kb)
    i, f = newest(kb)
    broken = bytearray(s[i])
    broken[-1] ^= 0xFF                                                          # its CRC
    s[i] = bytes(broken)
    clock_record(kb, *s)
    boot_after_reset(kb)
    k = check_kept(kb, kb.clock, 'sw')
    assert k['slot'] == 1 - i
    settle(kb)


def test_rtc_reset_with_the_counter_restarted(kr):
    kb = kr
    kb.m.board.lp_timer_on_rtc = 'zero'
    try:
        chip_reset(kb, 'rtc', 0x10, 'test: RWDT system reset, LP timer zeroed')
    finally:
        kb.m.board.lp_timer_on_rtc = 'keep'
    check_none(kb, 'counter_reset', 'wdt')
    settle(kb)
    kb.clock = time_set(kb)


def test_rtc_reset_with_the_lp_ram_lost(kr):
    kb = kr
    kb.run_ms(1500)
    kb.m.request_reset('rtc', 0x10, 'test: RWDT system reset, LP SRAM lost')
    kb.m.apply_reset()
    clock_record(kb, bytes(MODEL.SIZE), bytes(MODEL.SIZE))
    boot_after_reset(kb)
    check_none(kb, 'no_record', 'wdt')
    settle(kb)
    kb.clock = time_set(kb)


def test_both_slots_broken(kr):
    kb = kr
    kb.run_ms(1500)
    kb.m.request_reset('cpu', 0x0C, 'test: restart')
    kb.m.apply_reset()
    s = [bytearray(b) for b in rtc_slots(kb)]
    for b in s:
        b[-1] ^= 0xFF
    clock_record(kb, *s)
    boot_after_reset(kb)
    check_none(kb, 'no_record', 'sw')
    settle(kb)
    kb.clock = time_set(kb)


@pytest.mark.parametrize('cause,reason', [(0x0F, 'brownout'), (0x13, 'pwr_glitch')])
def test_brownout_and_power_glitch_are_power_loss(kr, cause, reason):
    kb = kr
    kb.run_ms(1500)
    assert newest(kb) is not None                                               # a valid record is there ...
    chip_reset(kb, 'system', cause, f'test: {reason}')
    check_none(kb, 'power_loss', reason)                                        # ... and not trusted
    settle(kb)
    kb.clock = time_set(kb)
    kb.run_ms(1100)
    assert keep(kb)['state'] == 'synced'


def test_time_set_before_the_floor(kr):
    """Applied for the running boot, not kept: why not_kept at once, both slots invalid, dashes after a restart."""
    kb = kr
    v = vector_payload('clock_time_set_before_floor')
    c = time_set(kb, v['unix_ms'], None, v['tz_min'])
    assert abs(device_ms(kb) - v['unix_ms']) <= 50 and kb.link_get('dbg.time')['valid'] is True
    k = keep(kb)
    assert (k['state'], k['why']) == ('synced', 'not_kept') and [s['valid'] for s in k['slots']] == [False, False]
    assert kb.link_request(CONTROL, INFO)['clock'] == {'state': 'synced', 'set_ms': v['unix_ms'], 'skew_ms': None,
                                                       'span_s': None}
    w = k['writes']
    kb.run_ms(2500)
    assert keep(kb)['writes'] == w and newest(kb) is None                       # no anchors before the floor
    assert c.unix_ms < MODEL.FLOOR_MS
    reboot(kb)
    boot_after_reset(kb)
    check_none(kb, 'no_record', 'sw')
    kb.clock = time_set(kb)


def test_forget(kr):
    kb = kr
    kb.run_ms(1500)
    assert newest(kb) is not None
    assert kb.link_set('dbg.clock_keep', {'forget': True}) == {}
    k = keep(kb)
    assert k['state'] == 'synced' and [s['valid'] for s in k['slots']] == [False, False]
    w = k['writes']
    kb.run_ms(2500)
    assert keep(kb)['writes'] == w                                             # no anchors until a TIME_SET
    for bad in ({'forget': 'yes'}, {'nothing': 1}, 'forget'):
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.clock_keep', bad)
        assert (e.value.code, e.value.msg) == (2, 'forget')
    with pytest.raises(LinkError) as e:                                         # not a test build
        kb.link_set('dbg.clock_keep', {'reset': 'cpu'})
    assert (e.value.code, e.value.msg) == (2, 'reset')
    reboot(kb)
    boot_after_reset(kb)
    check_none(kb, 'no_record', 'sw')
    kb.clock = time_set(kb)
    kb.run_ms(1100)
    assert newest(kb) is not None


def test_safe_mode_round_trip(kr):
    """REBOOT safe -> safe mode (the record is not touched while it runs) -> 5 min -> Start normally: kept, with the
    5 minutes measured by the LP timer; 61 min (the counter advanced): gap_too_long."""
    from test_m80fw_safemode import in_safe_mode, touch_ready, START_NORMALLY
    kb = kr
    hello_named(kb)
    kb.run_ms(1500)
    for minutes, want in ((5, 'kept'), (61, 'gap_too_long')):
        n = len(kb.lines)
        reboot(kb, 'safe')
        in_safe_mode(kb, 'requested', after=n, timeout_ms=20_000)
        kb.wait_log(r'safemode: safe mode screen up', timeout_ms=10_000)
        before = rtc_bytes(kb)
        if minutes == 5:
            kb.run_ms(300_000)
        else:
            kb.run_ms(5_000)
            kb.m.lp_timer.advance_s(61 * 60)
        assert rtc_bytes(kb) == before                                          # safe mode runs no clock code
        touch_ready(kb)
        n = kb.reset_count
        kb.tap(*START_NORMALLY)
        kb.wait_reset(since=n)
        boot_after_reset(kb)
        if want == 'kept':
            k = check_kept(kb, kb.clock, 'sw')
            assert 300_000 <= k['gap_ms'] <= 320_000
        else:
            check_none(kb, 'gap_too_long', 'sw')
    kb.clock = time_set(kb)


def test_flash_mode_and_the_flashing_tool_reset(kr):
    """Settings -> Keyboard -> About -> Enter flash mode -> flash mode -> the flashing tool's reset into the ROM
    downloader -> its reset after writing (0x17): kept."""
    kb = kr
    hello_named(kb)
    kb.run_ms(1500)
    open_keyboard_by_taps(kb)
    kb.tap(*row_center(kb, 'about'))
    kb.run_ms(400)
    kb.tap(*row_center(kb, 'flash_mode'))
    kb.run_ms(400)
    assert ui(kb)['frames'] == ['keyboard', 'about', 'flash_mode']
    n = kb.reset_count
    kb.tap(240, 296)                                                            # "Enter flash mode"
    kb.wait_reset(since=n)
    kb.wait_log(r'safemode: flash mode screen up', timeout_ms=15_000)
    kb.run_ms(500)                                                              # (as test_m80fw_settings_device does)
    assert kb.usb.usj_present and kb.esptool_reset()                            # the flashing tool's reset
    kb.wait_reset(timeout_ms=2000, since=n + 1)
    assert kb.m.download_mode
    kb.run_ms(5000)                                                             # the tool writes
    chip_reset(kb, 'system', 0x17, 'flashing tool: reset after writing')
    assert not kb.m.download_mode
    check_kept(kb, kb.clock, 'usb')
    assert_healthy(kb)


def test_drift_of_the_slow_clock_counts_only_the_last_second():
    """The RC 1 % faster than its calibration, a TIME_SET, 30 min, REBOOT: within 100 ms (anchored every second, only
    the last anchor's second and the restart are measured with the slow clock)."""
    kb = Mass80(FW, sdcard='').boot()
    hello_named(kb)
    hold_lit(kb)
    kb.m.lp_timer.rate_hz = 136000 * 101 // 100
    c = time_set(kb)
    for _ in range(36):
        kb.run_ms(50_000)
        kb.link_request(CONTROL, 2, 'ping')
    reboot(kb)
    boot_after_reset(kb)
    k = check_kept(kb, c, 'sw', tol_ms=100)
    assert k['gap_ms'] > 0
    assert_healthy(kb)


def test_profile_activation_after_a_kept_restart_is_stamped(tmp_path_factory):
    """A handshake activation of a cached profile after a kept restart is stamped with the kept time (profiles
    "Device storage": before the clock is known it is recorded as 0)."""
    from test_m80fw_files import make_sd, discard_sd
    from test_m80fw_profile import STORY, WORK, LIST, hello as hello_host, rq, actives
    img = make_sd(str(tmp_path_factory.mktemp('clock-sd')), STORY)
    kb = None
    try:
        kb = Mass80(FW, sdcard=img).boot()
        hello_host(kb, WORK)
        actives(kb)
        used = {p['host_id']: p['last_used'] for p in rq(kb, LIST)['profiles']}
        assert used[WORK] == 0                                                  # the clock not known yet
        c = time_set(kb)
        kb.run_ms(60_000)
        reboot(kb)
        boot_after_reset(kb)
        assert keep(kb)['state'] == 'kept'
        hello_host(kb, WORK)                                                    # no TIME_SET in this boot
        actives(kb)
        used = {p['host_id']: p['last_used'] for p in rq(kb, LIST)['profiles']}
        assert U0 // 1000 + 60 <= used[WORK] <= c.now_ms() // 1000, (used[WORK], c.now_ms())
    finally:
        discard_sd(kb, img)


def test_lp_timer_sys_rst_bit_is_left_zero():
    """LP_TIMER_UPDATE_REG.MAIN_TIMER_SYS_RST (bit 31, reset value 0): found set at start-up it is cleared, and
    dbg.clock_keep says it was found set."""
    kb = Mass80(FW, sdcard='').boot()
    assert keep(kb)['lp_sys_rst'] is False
    kb.m.lp_timer.reg[0x10] = 1 << 31                                           # as if an earlier image had set it
    reboot(kb)
    boot_after_reset(kb)
    assert keep(kb)['lp_sys_rst'] is True
    assert kb.m.lp_timer.reg.get(0x10, 0) & (1 << 31) == 0
    assert any('LP timer: MAIN_TIMER_SYS_RST was set; cleared' in l for l in kb.lines)
    reboot(kb)
    boot_after_reset(kb)
    assert keep(kb)['lp_sys_rst'] is False
