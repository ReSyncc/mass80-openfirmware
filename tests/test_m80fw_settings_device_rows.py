"""Contributed rows and report keys on the Settings page (docs/contracts/settings-device/README.md "Seams", "Acceptance
tests", firmware), with the test build's rows and keys (firmware/build.sh test: CONFIG_M80_SD_TEST_ROWS,
components/settings_device/sd_test_rows.c) registered exactly as theme-fw and power-fw2 register theirs:

  main   tst_button (BUTTON "Press": reports tst.key), tst_switch (SWITCH, caption), tst_link (LINK, sub-page)
  about  tst_action (ACTION "Run")
  keys   tst.key (label "Test"), tst.quiet (no label); a duplicate row id, a duplicate key, an invalid key

The test acts as the computer and answers CHANGED with the contract's golden vectors. Skipped when
firmware/build-test/m80fw.bin is not built (this image must never be flashed).
"""
import os
import pytest
from m80fw_util import ROOT, Mass80, hold_lit, assert_healthy, check_golden, theme_colors, CONTROL, HELLO, m80link
from test_m80fw_settings_device import (hello_named, show_settings, ui, row_center, page_rows, in_order, check_stacked,
                                        settings, hide_dock, save, changed_reqs,
                                        wait_changed, answer, idle, px, has_color, has_near, check_tokens_only, HOST_ID)

TEST_FW = os.path.join(ROOT, 'firmware', 'build-test', 'm80fw.bin')
pytestmark = pytest.mark.skipif(not os.path.exists(TEST_FW),
                                reason='firmware/build-test/m80fw.bin not built (firmware/build.sh test)')

ROWS = ['brightness', 'tst_button', 'tst_switch', 'keyboard', 'tst_link',
        'about_firmware', 'about_keyboard', 'about_storage', 'about_computer', 'tst_action', 'restart',
        'about']                  # About: the Keyboard page's last row (docs/contracts/clock/ C-D1)
# main page: with every feature merged (power's Sleep now and Keep awake, theme's Theme) the test rows make more rows
# than fit, so the main page scrolls (README "The Settings page": "if more are contributed later the main page
# scrolls"): the tests take positions from dbg.settings_ui and drag the list until the rows they use are on screen
CLOSE = (60, 116)           # the test sub-page's "Close" pill at body (0, 40): screen 16, 96
VISIBLE = (48, 464)         # the list's area: below the header, above the page's bottom margin


def sdt(kb):
    return kb.link_get('dbg.sd_test')


def scroll_into_view(kb, *row_ids):
    """Drag the page's list (a press on a row that travels is a scroll, never a tap) until every row in row_ids lies
    inside VISIBLE; returns dbg.settings_ui's rows then. The finger rests before it lifts: no throw."""
    for _ in range(10):
        rows = ui(kb)['rows']
        top = min(rows[r]['y'] for r in row_ids)
        bottom = max(rows[r]['y'] + rows[r]['h'] for r in row_ids)
        if top >= VISIBLE[0] and bottom <= VISIBLE[1]:
            return rows
        dy = bottom - VISIBLE[1] + 8 if bottom > VISIBLE[1] else top - VISIBLE[0] - 8   # > 0: the content goes up
        dy = max(-160, min(160, dy))
        y0 = 320 if dy > 0 else 140
        kb.touch_down(240, y0).run_ms(60)
        for i in range(1, 13):
            kb.touch_down(240, y0 - (dy + (12 if dy > 0 else -12)) * i / 12).run_ms(40)   # (+ LVGL's scroll limit)
        kb.run_ms(300)
        kb.touch_up().run_ms(600)
    raise AssertionError(f'could not bring {row_ids} on screen: {ui(kb)["rows"]}')


def row_center_visible(kb, row_id, x=240):
    """row_center of a row brought on screen first."""
    scroll_into_view(kb, row_id)
    return row_center(kb, row_id, x)


@pytest.fixture(scope='module')
def kb():
    kb = Mass80(TEST_FW, sdcard='').boot()
    hello_named(kb)
    hold_lit(kb)
    show_settings(kb)
    kb.link_set('dbg.sd_test', {'clear': True})
    return kb


def test_contributed_rows_in_order(kb):
    assert in_order(settings(kb)['rows'], ROWS)   # (rows of features merged later may sit between)
    u = ui(kb)
    assert {'brightness', 'tst_button', 'tst_switch', 'keyboard', 'tst_link'} <= set(page_rows(u['rows'], 0))
    assert 'about' not in u['rows']
    ys = [u['rows'][k]['y'] for k in ('brightness', 'tst_button', 'tst_switch', 'keyboard', 'tst_link')]
    assert ys == sorted(ys) and ys[0] == 48
    assert u['rows']['tst_link']['value'] == 'Sub-page'
    assert u['rows']['tst_switch']['level'] == 0


def test_second_registrations_reported_and_ignored(kb):
    log = '\n'.join(kb.lines)
    assert 'registry conflict: settings_device: row "tst_button" registered by tst_button and tst_button; ' \
           'tst_button ignored' in log
    assert 'registry conflict: settings_device: key "tst.key" registered by tst_key' in log
    assert 'registry conflict: settings_device: key "Tst Key" of tst_bad_key is not a valid wire key' in log
    assert settings(kb)['rows'].count('tst_button') == 1


def test_contributed_rows_drawn(kb):
    # (tst_link, order 450, sorts after the clock's Keyboard row, 450: the three no longer fit one view; tst_link's
    # tile is checked after a second drag)
    scroll_into_view(kb, 'tst_button', 'tst_switch')
    hide_dock(kb)
    img = kb.image()
    save(img, 'settings_rows')
    t = theme_colors('graphite')
    rows = ui(kb)['rows']
    main = page_rows(rows, 0)
    if max(r['y'] + r['h'] for r in main.values()) <= 464:  # (all on screen: no scrolling)
        check_stacked(img, t, main)
    by, sy = rows['tst_button']['y'], rows['tst_switch']['y']
    assert px(img, 36, by + 19) == t['hue-purple-fill']     # tst_button's moon tile
    assert px(img, 36, sy + 19) == t['hue-orange-fill']     # tst_switch's awake tile
    assert has_color(img, (380, by + 16, 464, by + 56), t['surface-2'])   # the "PRESS" pill
    # switch off (switch.md): track 400, y + 18, 64 x 36 in surface-2 with a line rim, the knob at the left in off
    assert px(img, 450, sy + 36) == t['surface-2'] and px(img, 400, sy + 36) == t['line']
    assert px(img, 418, sy + 36) == t['off']
    assert has_color(img, (72, sy + 38, 200, sy + 58), t['muted'])   # the caption "FOR TESTS" at y + 38
    check_golden(img, 'm80fw_settings_rows')
    check_tokens_only(img, 'graphite', 'rows', covered=0.77)   # (this view: the slider and five 72 px rows of text)
    rows = scroll_into_view(kb, 'tst_link')
    assert px(kb.image(), 36, rows['tst_link']['y'] + 19) == t['hue-pink-fill']   # tst_link's theme tile


def test_switch_row_toggles_on_release(kb):
    kb.tap(*row_center_visible(kb, 'tst_switch'))
    kb.run_ms(400)
    assert sdt(kb)['switch'] == 1 and ui(kb)['rows']['tst_switch']['level'] == 1
    t = theme_colors('graphite')
    img = kb.image()
    sy = ui(kb)['rows']['tst_switch']['y'] + 36
    assert px(img, 410, sy) == t['accent'] and px(img, 450, sy) == t['on-accent']   # on: accent, knob right
    kb.tap(*row_center_visible(kb, 'tst_switch'))
    kb.run_ms(400)
    assert sdt(kb)['switch'] == 0


def test_disabled_rows_do_nothing(kb):
    scroll_into_view(kb, 'tst_switch')
    kb.link_set('dbg.sd_test', {'disabled': True})
    kb.run_ms(600)
    assert ui(kb)['rows']['tst_switch']['enabled'] is False
    t = theme_colors('graphite')
    img = kb.image()
    sy = ui(kb)['rows']['tst_switch']['y']
    assert px(img, 450, sy + 36) == t['surface']            # disabled track
    assert has_color(img, (72, sy + 12, 200, sy + 38), t['off'])   # the title in off
    kb.tap(*row_center_visible(kb, 'tst_switch'))
    kb.run_ms(400)
    assert sdt(kb)['switch'] == 0
    kb.link_set('dbg.sd_test', {'disabled': False})
    kb.run_ms(600)
    assert ui(kb)['rows']['tst_switch']['enabled'] is True


def test_link_row_opens_its_sub_page_and_close(kb):
    kb.tap(*row_center_visible(kb, 'tst_link'))
    kb.run_ms(500)
    assert settings(kb)['open'] == 'tst_link' and sdt(kb)['subpages'] == 1
    img = kb.image()
    save(img, 'settings_rows_subpage')
    t = theme_colors('graphite')
    assert has_color(img, (44, 18, 140, 38), t['text-2'])   # "TEST PAGE" by the back arrow
    assert has_color(img, (16, 56, 200, 76), t['muted'])    # the body at (16, 56): "TEST SUB-PAGE"
    kb.tap(*CLOSE)                                          # sd_subpage_close() from the sub-page's own pill
    kb.run_ms(500)
    assert settings(kb)['open'] is None
    assert_healthy(kb)


def test_action_row_on_about(kb):
    kb.tap(*row_center_visible(kb, 'keyboard', x=200))      # Settings -> Keyboard -> About
    kb.run_ms(500)
    kb.tap(*row_center_visible(kb, 'about', x=200))
    kb.run_ms(500)
    assert settings(kb)['open'] == 'about'
    assert 'tst_action' in ui(kb)['rows']
    save(kb.image(), 'settings_rows_about')
    kb.tap(*row_center_visible(kb, 'tst_action', x=436))
    kb.run_ms(300)
    assert sdt(kb)['actions'] == 1
    kb.link_set('dbg.sd_test', {'disabled': True})
    kb.run_ms(500)
    kb.tap(*row_center_visible(kb, 'tst_action', x=436))
    kb.run_ms(300)
    assert sdt(kb)['actions'] == 1                     # disabled: a tap does nothing
    kb.link_set('dbg.sd_test', {'disabled': False})
    kb.link_set('dbg.settings', {'close': True})
    kb.run_ms(500)


def test_refused_report_outcome_and_toast(kb):
    changed_reqs(kb)
    kb.tap(*row_center_visible(kb, 'tst_button', x=430))
    reqs = wait_changed(kb)
    d = sdt(kb)
    assert d['presses'] == 1 and d['reported'] == 1
    assert len(reqs) == 1 and reqs[0]['payload'] == {'key': 'tst.key', 'value': 'paper'}
    assert settings(kb)['pending'] == ['tst.key']
    answer(kb, reqs[0], 'settings_device_changed_rejected_rsp')
    t0 = kb.ms
    assert sdt(kb)['outcomes'] == [[1, 'unknown theme']]   # SD_OUTCOME_REJECTED with the reason
    assert settings(kb)['toast'] == 'Test failed: unknown theme'
    assert settings(kb)['pending'] == []
    kb.run_ms(4500 - (kb.ms - t0))
    assert settings(kb)['toast'] == 'Test failed: unknown theme'
    kb.run_ms(800)
    assert settings(kb)['toast'] is None                        # for 5 s


def test_toast_kinds_replace_and_tap(kb):
    """toast.md: Finished and Information hold 3 s (Failed 5 s); a new toast replaces the shown one; a tap hides it
    at once and is not delivered to the page underneath (here whichever row lies under the toast)."""
    t = theme_colors('graphite')
    kb.link_set('dbg.sd_test', {'toast': [0, 'Deploy finished']})
    kb.run_ms(400)
    t0 = kb.ms
    img = kb.image()
    assert has_near(img, (32, 426, 52, 446), t['ok']) and px(img, 40, 412) == t['surface-2']   # check glyph
    save(img, 'settings_toast_finished')
    kb.run_ms(2400 - (kb.ms - t0))
    assert settings(kb)['toast'] == 'Deploy finished'
    kb.run_ms(800)
    assert settings(kb)['toast'] is None                        # 3 s
    kb.link_set('dbg.sd_test', {'toast': [2, 'Lock needs the computer']})
    kb.run_ms(300)
    assert has_near(kb.image(), (32, 426, 52, 446), t['text-2'])   # alert glyph
    kb.link_set('dbg.sd_test', {'toast': [1, 'Mute failed: no reply']})
    kb.run_ms(300)
    assert settings(kb)['toast'] == 'Mute failed: no reply'    # replaced in place
    assert has_near(kb.image(), (32, 426, 52, 446), t['error'])
    kb.tap(240, 436)
    kb.run_ms(300)
    s = settings(kb)
    assert s['toast'] is None and s['open'] is None             # hidden; the row under it did not get the tap


def test_no_label_no_toast(kb):
    kb.link_set('dbg.sd_test', {'change': 'tst.quiet'})
    reqs = wait_changed(kb)
    assert reqs[0]['payload'] == {'key': 'tst.quiet', 'value': 'paper'}
    answer(kb, reqs[0], 'settings_device_changed_rejected_rsp')
    assert sdt(kb)['quiet'] == [[1, 'unknown theme']]
    assert settings(kb)['toast'] is None


def test_ok_and_err4(kb):
    kb.link_set('dbg.sd_test', {'clear': True, 'value': 'slate', 'change': 'tst.key'})
    reqs = wait_changed(kb)
    assert reqs[0]['payload'] == {'key': 'tst.key', 'value': 'slate'}
    answer(kb, reqs[0], 'settings_device_changed_ok_rsp')
    kb.link_set('dbg.sd_test', {'change': 'tst.key'})
    answer(kb, wait_changed(kb)[0], 'settings_device_changed_unknown_key_err')
    assert sdt(kb)['outcomes'] == [[0, None], [2, None]]   # OK, DROPPED
    assert settings(kb)['toast'] is None and settings(kb)['pending'] == []


def test_busy_is_retried(kb):
    kb.link_set('dbg.sd_test', {'clear': True, 'change': 'tst.key'})
    r1 = wait_changed(kb)[0]
    answer(kb, r1, 'settings_device_changed_busy_err')
    t = kb.ms
    r2 = wait_changed(kb, timeout_ms=6000)[0]
    assert 4500 <= kb.ms - t <= 5600 and r2['seq'] != r1['seq']   # 5 s later, a new REQ
    answer(kb, r2, 'settings_device_changed_ok_rsp')
    assert sdt(kb)['outcomes'] == [[0, None]]


def test_old_service_stops_reports_until_hello(kb):
    kb.link_set('dbg.sd_test', {'clear': True, 'change': 'tst.key'})
    answer(kb, wait_changed(kb)[0], 'settings_device_changed_old_service_err')
    s = settings(kb)
    assert s['attached'] is False and s['pending'] == []
    assert sdt(kb)['outcomes'] == [[2, None]]
    kb.link_set('dbg.sd_test', {'change': 'tst.key'})
    assert sdt(kb)['reported'] == 0                        # not attached: the caller's no-computer rule
    kb.run_ms(3000)
    assert changed_reqs(kb) == []                               # no further CHANGED until the next HELLO
    hello_named(kb)
    assert settings(kb)['attached'] is True
    kb.link_set('dbg.sd_test', {'change': 'tst.key'})
    answer(kb, wait_changed(kb)[0], 'settings_device_changed_ok_rsp')


def test_link_lost_then_same_computer_gets_the_report(kb):
    kb.link_set('dbg.sd_test', {'clear': True, 'value': 'ember', 'change': 'tst.key'})
    wait_changed(kb)                                            # not answered: the link goes silent
    kb.run_ms(20000)
    changed_reqs(kb)
    hello_named(kb)                                             # the same computer comes back
    reqs = wait_changed(kb, timeout_ms=400)                     # sent in the first tick after the HELLO response
    assert reqs[-1]['payload'] == {'key': 'tst.key', 'value': 'ember'}
    answer(kb, reqs[-1], 'settings_device_changed_ok_rsp')
    assert sdt(kb)['outcomes'] == [[0, None]]


def test_another_computer_never_gets_it(kb):
    kb.link_set('dbg.sd_test', {'clear': True, 'change': 'tst.key'})
    wait_changed(kb)
    kb.run_ms(20000)
    changed_reqs(kb)
    hello_named(kb, host_id=bytes(range(16, 32)), name='Laptop')
    kb.run_ms(2000)
    assert changed_reqs(kb) == []
    assert sdt(kb)['outcomes'] == [[2, None]]              # DROPPED
    assert settings(kb)['pending'] == []
    hello_named(kb)
    assert_healthy(kb)
