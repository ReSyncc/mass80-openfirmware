"""Trigger 5, the home hold (docs/contracts/safemode, components/safemode/safemode_home.c): on the normal start's home
screen, a finger held still (within 8 px) for 3 s, put down within 10 s of Home first appearing, restarts into safe
mode with reason "home_hold". Anything shorter, later, moved, elsewhere or while the display is asleep behaves
exactly as before; after "Start normally" out of a home-hold safe mode a resting finger cannot loop.

The decision itself is host-tested (firmware/components/safemode/test_host/test_safemode.c test_sm_home_hold_*);
these run it on the firmware's real input path. Home's own gestures (the navigation strip, swipes) and their goldens
are the UI suites' (test_m80fw_ui*.py, test_m80fw_nav.py), unchanged.

0.2.0's Home (the wave-2/3 one: the start-up screen before it, a three-button dock, burn-in protection, Settings
sub-pages on lv_layer_top(), Home's corner seam) adds cases hw-fix2's Home did not have: "Home first appeared" is the
cut from the start-up screen, a hold on a button of Home's navigation counts (since the navigation strip replaced the
dock: a strip target, which acts on release, which never comes), a swipe
to another page started in the window never counts, nor a dimmed display, a refresh pass or a full-screen page over
Home; the corner's place is Home while no corner item is built (the home-fw stub).

The hold cue (design/components/keyboard/hold-cue.md; the contract's trigger 5, amended 2026-11-15;
components/safemode/safemode_cue.c): from 1 s held an overlay at the top -- "Keep holding to restart in safe mode"
over an 8-segment bar -- with one more segment every 250 ms, all 8 at 2.75 s, the restart look at 3 s; gone in one
frame when the press stops counting; never for a press that does not count. dbg.safemode home_hold "cue" is its
segments lit (0 = not shown)."""
import os, re, sys
import numpy as np
import pytest
from PIL import Image

sys.path.insert(0, os.path.dirname(__file__))
from m80fw_util import FW, ROOT, requires_fw, Mass80, hello, image_diff, check_golden, theme_colors  # noqa: E402
from test_m80fw_safemode import decision, in_safe_mode, START_NORMALLY  # noqa: E402

pytestmark = requires_fw

HOLD_MS, WINDOW_MS, SLOP_PX = 3000, 10_000, 8      # safemode_core.h SM_HOME_HOLD_MS / _WINDOW_MS / _HOLD_SLOP_PX
MIDDLE = (240, 200)                                # Home's clock, no control under it
# the navigation (components/ui/ui_nav.c): on Home a tap on the indicator band (16, 424, 448 x 56) opens the strip, whose
# second target (128, 400, 112 x 64; Home, Stats, Quick Actions, Settings) is Stats
BAND = (240, 452)
STRIP_STATS = (184, 432)
CORNER = (392 + 36, 10 + 28)                       # home_corner.h HOME_CORNER_X/Y/W/H: the corner item's place
POWER, OVERRIDE, POLICY_SET = 6, 5, 2
# the hold cue (hold-cue.md "Anatomy", "Timing"; ui_tokens.h UI_MOTION_HOLD_CUE_MS)
CUE_MS, STEP_MS, SEGMENTS = 1000, 250, 8
CUE_BOX = (16, 16, 464, 72)                        # the body 16, 16, 448 x 56 (x1, y1 exclusive)
BAR_X, BAR_Y, BAR_W, BAR_H = 32, 56, 416, 6
CUE_FILL_AT = ((440, 36), (452, 66), (24, 64))     # inside the body, clear of the text and the bar
# from a change of the finger to the frame that shows it: LVGL's next read of the touch controller (every 33 ms), the
# read where the cue's step is due (every 33 ms) and the next frame (33 ms) -- the cue itself changes in one frame
SLACK_MS = 100
AT_4, AT_7 = CUE_MS + 3 * STEP_MS + SLACK_MS, CUE_MS + 6 * STEP_MS + SLACK_MS   # 4 of 8 by 1.85 s, 7 of 8 by 2.6 s
REFERENCE = os.path.join(ROOT, 'design', 'reference', 'png', 'keyboard', 'graphite')


def machine():
    return Mass80(FW, sdcard='')


def home_up(kb, timeout_ms=15_000):
    """Run until the home hold is armed (Home first shown); returns the virtual ms."""
    kb.wait_log(r'safemode: home hold: armed for 10 s on Home', timeout_ms=timeout_ms)
    return kb.ms


def scanning(kb, timeout_ms=3000):
    """The touch controller reports (it does not right after a reset: ~1.6 s, emu/periph/i2c.py READY_MS)."""
    end = kb.ms + timeout_ms
    while not kb.m.touch.scanning():
        assert kb.ms < end, 'the touch controller never started'
        kb.run_ms(10)


def home_dbg(kb):
    return kb.link_get('dbg.safemode')['home_hold']


def segment_span(k):
    """Segment k (from 0) of the cue's bar on screen, x0 included, x1 excluded (bar.md "Segmented")."""
    return BAR_X + k * (BAR_W + 4) // SEGMENTS, BAR_X + (k + 1) * (BAR_W + 4) // SEGMENTS - 4


def cue_lit(img, theme='graphite'):
    """The cue as drawn: None when its body is not on the screen, else the segments lit (segmented bar: the lit ones
    are the first ones, every other one is the track)."""
    t = theme_colors(theme)
    if any(img.getpixel(p) != t['surface-2'] for p in CUE_FILL_AT):
        return None
    lit = [img.getpixel(((x0 + x1) // 2, BAR_Y + BAR_H // 2)) for x0, x1 in map(segment_span, range(SEGMENTS))]
    n = sum(c == t['accent'] for c in lit)
    assert lit == [t['accent']] * n + [t['track']] * (SEGMENTS - n), lit
    return n


def outside_cue_equal(a, b):
    """Every pixel outside the cue's box is the same in a and b."""
    x = np.asarray(a.convert('RGB'), dtype=np.int16)
    y = np.asarray(b.convert('RGB'), dtype=np.int16)
    x0, y0, x1, y1 = CUE_BOX
    keep = np.ones(x.shape[:2], dtype=bool)
    keep[y0:y1, x0:x1] = False
    return bool((x == y).all(axis=2)[keep].all())


def test_hold_3s_on_home_restarts_into_safe_mode():
    kb = machine()
    home_up(kb)
    kb.run_ms(1000)
    t0 = kb.ms
    kb.touch_down(*MIDDLE)
    kb.run_ms(HOLD_MS - 100)
    assert kb.reset_count == 0                                       # not yet
    r = kb.wait_reset(timeout_ms=400)
    held = r['ms'] - t0
    assert HOLD_MS <= held <= HOLD_MS + 150, held
    assert (r['kind'], r['reason']) == ('cpu', 0x0C)                  # safemode_restart(): esp_restart()
    line = next(l for l in kb.lines if 'home hold: a finger held' in l)
    ms = int(re.search(r'held (\d+) ms on Home \(down (\d+) ms after Home appeared, moved (\d+) px\)', line).group(1))
    assert HOLD_MS <= ms <= HOLD_MS + 100
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert (d['reset'], d['reason'], d['failed']) == ('sw', 'home_hold', 0)   # its own reason, not a failed start
    in_safe_mode(kb, 'held on Home', after=n)
    kb.touch_up()


def test_shorter_hold_tap_and_late_hold_do_nothing_and_home_is_unchanged():
    """2.9 s does nothing; Home's frame is the same before and after; a hold put down 11 s after Home appeared never
    counts, however long."""
    kb = machine()
    hello(kb)
    t_home = home_up(kb)
    kb.run_ms(800)
    before = kb.image()
    t0 = kb.ms
    kb.touch_down(*MIDDLE)
    kb.run_ms(CUE_MS + SLACK_MS)
    assert cue_lit(kb.image()) == 1                                    # the cue from 1 s held ...
    kb.run_ms(t0 + HOLD_MS - 100 - kb.ms)
    assert cue_lit(kb.image()) == SEGMENTS
    kb.touch_up()
    kb.run_ms(SLACK_MS)
    assert home_dbg(kb)['cue'] == 0                                    # ... gone at the lift
    assert image_diff(before, kb.image()) == (0.0, 0.0)
    kb.run_ms(600)
    assert kb.reset_count == 0
    assert image_diff(before, kb.image()) == (0.0, 0.0)               # nothing left, nothing moved
    h = home_dbg(kb)
    assert (h['state'], h['last'], h['presses']) == ('armed', 'released', 1)
    # the longest the firmware saw of the 2.9 s held: LVGL reads the touch every 40 ms, at times 50 (a 33 ms timer on
    # a 10 ms tick), so the press is seen up to one read late and the last read before the lift up to one read early.
    # (On main this read 2840, exactly the old bound HOLD_MS - 160; with the cue drawing during the hold the reads
    # fall 10 ms earlier and it reads 2830.)
    assert HOLD_MS - 100 - 2 * 50 <= h['longest_ms'] < HOLD_MS
    kb.tap(*MIDDLE)                                                    # a tap: nothing either
    kb.run_ms(t_home + 11_000 - kb.ms)
    assert home_dbg(kb)['state'] == 'over'
    assert any('home hold: window over, no hold (2 presses' in l for l in kb.lines)
    kb.touch_down(*MIDDLE)                                             # 11 s after Home appeared
    kb.run_ms(2000)
    assert home_dbg(kb)['cue'] == 0 and cue_lit(kb.image()) is None    # not counted: no cue
    kb.run_ms(HOLD_MS - 500)
    assert home_dbg(kb)['cue'] == 0 and cue_lit(kb.image()) is None
    kb.touch_up()
    kb.run_ms(200)
    assert kb.reset_count == 0
    assert home_dbg(kb)['state'] == 'over'
    assert kb.link_get('dbg.safemode')['reason'] == 'none'


def test_moved_finger_and_other_screens_do_not_count():
    kb = machine()
    hello(kb)
    home_up(kb)
    kb.run_ms(500)
    kb.touch_down(*MIDDLE)
    kb.run_ms(1000)
    kb.touch_down(MIDDLE[0], MIDDLE[1] + SLOP_PX + 4)                 # a drag of 12 px (up/down: Home does not scroll)
    kb.run_ms(HOLD_MS + 500)
    assert kb.reset_count == 0
    h = home_dbg(kb)
    assert (h['state'], h['last']) == ('armed', 'moved') and h['moved_px'] == SLOP_PX + 4
    kb.touch_up()
    kb.run_ms(200)
    # within the slop it still counts as still -- checked on the host; here: another screen never counts
    kb.swipe(420, 200, 60, 200, ms=300)                                # a swipe to Stats (a press on Home)
    kb.wait_log(r'ui: screen: stats', timeout_ms=2000)
    kb.run_ms(600)
    kb.touch_down(*MIDDLE)
    kb.run_ms(HOLD_MS + 500)
    kb.touch_up()
    kb.run_ms(200)
    assert kb.reset_count == 0
    h = home_dbg(kb)
    assert h['last'] == 'left_home' and h['presses'] == 2              # the drag and the swipe (on Home), not this


def test_display_asleep_does_not_count():
    """A press while the display is off wakes it and is swallowed until lifted (power): never a hold."""
    kb = machine()
    hello(kb)
    home_up(kb)
    assert kb.link_request(POWER, OVERRIDE, {'mode': 'sleep'}) == {}
    kb.run_ms(2600)                                                    # backlight off, refresh pass, paused
    assert kb.link_get('dbg.power')['paused']
    kb.touch_down(*MIDDLE)
    kb.run_ms(2000)
    assert home_dbg(kb)['cue'] == 0                                    # (nothing on the panel to look at)
    kb.run_ms(HOLD_MS - 1200)
    kb.touch_up()
    kb.run_ms(200)
    assert kb.reset_count == 0
    h = home_dbg(kb)
    assert h['presses'] == 0 and h['state'] in ('armed', 'over') and h['cue'] == 0
    assert kb.link_request(POWER, OVERRIDE, {'mode': 'none'}) == {}


def test_no_loop_after_start_normally_out_of_a_home_hold():
    """Hold -> safe mode (home_hold) -> Start normally -> the hand rests on the glass again through the restart: that
    boot's home hold needs the finger seen and lifted first; then a new 3 s hold counts again."""
    kb = machine()
    home_up(kb)
    kb.touch_down(*MIDDLE)
    kb.wait_reset(timeout_ms=HOLD_MS + 500)
    n = len(kb.lines)
    in_safe_mode(kb, 'held on Home', after=n)
    kb.touch_up()
    kb.wait_log(r'safemode: safe mode screen up', timeout_ms=10_000)
    scanning(kb)
    kb.run_ms(300)
    kb.tap(*START_NORMALLY)
    kb.wait_reset(timeout_ms=3000, since=1)
    kb.touch_down(*MIDDLE)                                             # resting again, before Home appears
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert d['bypassed'] and d['reason'] == 'none'
    home_up(kb)
    assert any('a finger must be lifted first' in l for l in kb.lines[n:])
    kb.run_ms(1500)
    assert cue_lit(kb.image()) is None                                 # not counted: no cue either
    kb.run_ms(HOLD_MS + 1000)
    assert kb.reset_count == 2                                         # no loop
    assert cue_lit(kb.image()) is None
    hello(kb)
    s = kb.link_get('dbg.safemode')
    assert s['lift_first'] and s['home_hold']['last'] == 'not_lifted' and s['home_hold']['presses'] == 0
    assert s['home_hold']['cue'] == 0
    kb.touch_up()
    kb.run_ms(300)
    t0 = kb.ms
    kb.touch_down(*MIDDLE)                                             # lifted, then held: it counts again
    r = kb.wait_reset(timeout_ms=HOLD_MS + 500, since=2)
    assert r['ms'] - t0 >= HOLD_MS
    n = len(kb.lines)
    assert decision(kb, after=n)['reason'] == 'home_hold'
    kb.touch_up()


# ------------------------------------------------------------------------------------------------ 0.2.0's Home
def cut_ms(kb):
    """The device ms of the cut from the start-up screen to Home (components/boot): Home first appears."""
    return int(next(re.search(r'cut to Home at (\d+) ms', l).group(1) for l in kb.lines if 'boot: cut to Home at' in l))


def test_home_first_appears_at_the_cut_from_the_start_up_screen():
    """A finger put on the start-up screen (after the start-up finger check) and kept there: the start-up screen does
    nothing with it, and the hold counts from the cut -- 3 s after Home appeared, not 3 s after it went down."""
    kb = machine()
    kb.wait_log(r'boot: start-up done', timeout_ms=15_000)
    assert not any('boot: cut to Home' in l for l in kb.lines)        # the start-up screen is still up
    kb.touch_down(*MIDDLE)
    r = kb.wait_reset(timeout_ms=10_000)
    cut = cut_ms(kb)
    assert HOLD_MS <= r['ms'] - cut <= HOLD_MS + 150, (r['ms'], cut)
    assert any('home hold: a finger held' in l and '(down 0 ms after Home appeared' in l for l in kb.lines)
    n = len(kb.lines)
    assert decision(kb, after=n)['reason'] == 'home_hold'
    kb.touch_up()


def test_a_hold_on_a_strip_target_counts_and_a_tap_still_navigates():
    """The navigation strip is part of Home: a 3 s hold on its Stats target restarts into safe mode and the target never
    acts (lv_indev_wait_release: no release reaches it). A tap on it, before that, still goes to Stats and back."""
    kb = machine()
    hello(kb)
    home_up(kb)
    kb.run_ms(500)
    kb.tap(*BAND)                                                      # the strip opens
    kb.run_ms(300)
    kb.tap(*STRIP_STATS)
    kb.wait_log(r'ui: screen: stats', timeout_ms=2000)
    kb.run_ms(600)
    kb.link_set('dbg.screen', 'home')
    kb.wait_log(r'ui: screen: home', timeout_ms=2000)
    kb.run_ms(600)
    kb.tap(*BAND)
    kb.run_ms(300)
    assert kb.link_get('dbg.nav')['nav'] == 'strip'
    n_stats = sum('ui: screen: stats' in l for l in kb.lines)
    t0 = kb.ms
    kb.touch_down(*STRIP_STATS)
    r = kb.wait_reset(timeout_ms=HOLD_MS + 500)
    assert HOLD_MS <= r['ms'] - t0 <= HOLD_MS + 150
    assert sum('ui: screen: stats' in l for l in kb.lines) == n_stats  # the button did not act
    assert decision(kb, after=len(kb.lines))['reason'] == 'home_hold'
    kb.touch_up()


def test_a_swipe_to_another_page_started_in_the_window_does_not_count():
    """Put down on Home and dragged to the next page, then held still there past 3 s: a swipe, never a hold."""
    kb = machine()
    hello(kb)
    home_up(kb)
    kb.run_ms(500)
    x, y = 400, 220
    kb.touch_down(x, y)
    kb.run_ms(40)
    while x > 60:                                                      # a slow drag to the left, 30 px every 20 ms
        x -= 30
        kb.touch_down(x, y)
        kb.run_ms(20)
    kb.run_ms(HOLD_MS + 800)                                           # then still, on the page it moved to
    assert kb.reset_count == 0
    h = home_dbg(kb)
    assert h['last'] in ('moved', 'left_home') and h['state'] == 'armed', h
    kb.touch_up()
    kb.run_ms(800)
    assert kb.link_get('dbg.screen') == 'stats'                        # the swipe did what it always did
    assert kb.reset_count == 0


def test_a_dimmed_display_does_not_count():
    """dim_after_s 5: 6 s after Home appeared the display is dimmed; a press then only brings it back (power reports it
    released until it is lifted), however long it stays -- inside the window."""
    kb = machine()
    hello(kb)
    t_home = home_up(kb)
    assert kb.link_request(POWER, POLICY_SET, {'dim_after_s': 5, 'off_after_s': 3600}) == {}
    kb.run_ms(t_home + 6000 - kb.ms)
    assert kb.link_get('dbg.power')['state'] == 'dim'
    kb.touch_down(*MIDDLE)
    kb.run_ms(2000)
    assert home_dbg(kb)['cue'] == 0 and cue_lit(kb.image()) is None   # brought back, never a cue
    kb.run_ms(HOLD_MS - 1500)                                          # 9.5 s after Home appeared: in the window
    assert kb.reset_count == 0 and home_dbg(kb)['presses'] == 0
    assert cue_lit(kb.image()) is None
    kb.touch_up()
    kb.run_ms(300)
    assert kb.reset_count == 0


def test_a_refresh_pass_during_a_hold_ends_it():
    """A burn-in refresh pass (dbg.power refresh: protect's "clear ghosting", 1.5 s) that starts during a hold ends it
    (Home is not what the screen shows); the finger has to be lifted before a new hold counts, which then fires."""
    kb = machine()
    hello(kb)
    home_up(kb)
    kb.run_ms(300)
    kb.touch_down(*MIDDLE)
    kb.run_ms(800)
    kb.link_set('dbg.power', {'refresh': True})
    kb.run_ms(700)                                                     # 1.5 s held, the pass on the screen
    assert home_dbg(kb)['cue'] == 0
    kb.run_ms(HOLD_MS - 700)
    assert kb.reset_count == 0
    h = home_dbg(kb)
    assert (h['last'], h['presses'], h['cue']) == ('left_home', 1, 0), h
    assert cue_lit(kb.image()) is None
    kb.touch_up()
    kb.run_ms(300)
    t0 = kb.ms
    kb.touch_down(*MIDDLE)                                             # after the pass, still in the window
    r = kb.wait_reset(timeout_ms=HOLD_MS + 500)
    assert HOLD_MS <= r['ms'] - t0 <= HOLD_MS + 150
    kb.touch_up()


def test_a_full_screen_page_over_home_does_not_count():
    """A Settings sub-page opened over Home (dbg.settings open: a full-screen frame on lv_layer_top, the pager still
    on Home under it) is not Home; closed again, Home counts: a hold fires."""
    kb = machine()
    hello(kb)
    home_up(kb)
    assert kb.link_set('dbg.settings', {'open': 'about'}) == {}
    kb.run_ms(300)
    assert kb.link_get('dbg.screen') == 'home'
    kb.touch_down(*MIDDLE)                                             # on About's Storage detail row: no action
    kb.run_ms(2000)
    assert home_dbg(kb)['cue'] == 0 and cue_lit(kb.image()) is None
    kb.run_ms(HOLD_MS - 1700)
    assert kb.reset_count == 0
    h = home_dbg(kb)
    assert h['presses'] == 0 and h['last'] == 'left_home' and h['cue'] == 0, h
    kb.touch_up()
    kb.run_ms(300)
    assert kb.link_set('dbg.settings', {'close': True}) == {}
    kb.run_ms(300)
    t0 = kb.ms
    kb.touch_down(*MIDDLE)
    r = kb.wait_reset(timeout_ms=HOLD_MS + 500)
    assert HOLD_MS <= r['ms'] - t0 <= HOLD_MS + 150
    kb.touch_up()


def test_the_corner_place_is_home_while_no_corner_item_is_built():
    """Home's corner (home_corner.h, the sound entry's place) builds no target on this firmware (the home-fw stub):
    a hold there is a hold on Home. (While a corner item's panel is open the hold does not count --
    safemode_home.c asks home_corner_panel_open(); the stub's is never open.)"""
    kb = machine()
    hello(kb)
    home_up(kb)
    d = kb.link_get('dbg.home')
    assert d['corner'] is None or not d['corner']['panel']
    kb.run_ms(300)
    t0 = kb.ms
    kb.touch_down(*CORNER)
    r = kb.wait_reset(timeout_ms=HOLD_MS + 500)
    assert HOLD_MS <= r['ms'] - t0 <= HOLD_MS + 150
    kb.touch_up()


# ------------------------------------------------------------------------------------------------ the hold cue
def cue_up(theme=None):
    """A machine on Home in the window (theme: applied first), with `before`, Home's frame before any press."""
    kb = machine()
    hello(kb)
    home_up(kb)
    if theme:
        assert kb.link_set('dbg.theme', {'id': theme}) == {}
    kb.run_ms(500)
    return kb, kb.image()


def check_cue_box(img, before, theme='graphite'):
    """hold-cue.md "Anatomy": the body 16, 16, 448 x 56, opaque surface-2 with a 1 px line rim; nothing else on the
    screen changed."""
    t = theme_colors(theme)
    x0, y0, x1, y1 = CUE_BOX
    for x in range(x0 + 16, x1 - 16, 8):                               # the rim, clear of the rounded corners
        assert img.getpixel((x, y0)) == t['line'] and img.getpixel((x, y1 - 1)) == t['line'], x
    for y in range(y0 + 16, y1 - 16, 4):
        assert img.getpixel((x0, y)) == t['line'] and img.getpixel((x1 - 1, y)) == t['line'], y
    assert all(img.getpixel(p) == t['surface-2'] for p in CUE_FILL_AT)
    assert outside_cue_equal(img, before)


def text_ink(img, theme='graphite'):
    """The ink box of the cue's text (x 20..460, y 20..54): pixels away from surface-2."""
    a = np.asarray(img.convert('RGB'), dtype=np.int32)[20:54, 20:460]
    ys, xs = np.nonzero(np.abs(a - np.array(theme_colors(theme)['surface-2'])).max(axis=2) > 30)
    return (20 + int(xs.min()), 20 + int(ys.min()), 20 + int(xs.max()) + 1, 20 + int(ys.max()) + 1)


def bar_runs(img, theme='graphite'):
    """[(x0, x1, 'accent' | 'track')] along the bar's middle row, x 24..456."""
    t = theme_colors(theme)
    out, x, y = [], 24, BAR_Y + BAR_H // 2
    while x < 456:
        c = img.getpixel((x, y))
        kind = 'accent' if c == t['accent'] else 'track' if c == t['track'] else None
        x1 = x + 1
        while x1 < 456 and img.getpixel((x1, y)) == c: x1 += 1
        if kind: out.append((x, x1, kind))
        x = x1
    return out


def test_the_cue_from_1s_held_one_more_segment_every_250ms():
    """Nothing at 0.9 s; at 1 s the cue appears in one frame with 1 segment lit -- the body at 16, 16, 448 x 56, the
    rest of the screen untouched -- then k segments at 1000 + (k - 1) x 250 ms, all 8 at 2.75 s, and the restart look
    at 3 s as before. Each step repaints the bar only (416 x 6; LVGL adds a column and a row)."""
    from test_m80fw_boot_screen import Watch
    kb, before = cue_up()
    w = Watch(kb)
    t0 = kb.ms
    kb.touch_down(*MIDDLE)
    kb.run_ms(900)
    assert image_diff(before, kb.image()) == (0.0, 0.0) and home_dbg(kb)['cue'] == 0
    for k in range(1, SEGMENTS + 1):
        t_k = t0 + CUE_MS + (k - 1) * STEP_MS
        kb.run_ms(t_k - 5 - kb.ms)
        assert cue_lit(kb.image()) == (k - 1 if k > 1 else None), k   # not before its time ...
        kb.run_ms(t_k + SLACK_MS - kb.ms)
        img = kb.image()
        assert cue_lit(img) == k, k                                    # ... and on the panel within a frame or so
        check_cue_box(img, before)
        if k in (1, SEGMENTS):
            assert home_dbg(kb)['cue'] == k
    t_1, t_8 = t0 + CUE_MS, t0 + CUE_MS + (SEGMENTS - 1) * STEP_MS
    flushes = w.flushes_of(0, t_1, t_8 + SLACK_MS)
    x0, y0, x1, y1 = CUE_BOX
    appear = [f for f in flushes if f[0] < t_1 + SLACK_MS]
    assert appear and all(x0 <= x and y0 <= y and x + fw <= x1 + 1 and y + fh <= y1 + 1 for _, x, y, fw, fh in appear)
    steps = [f for f in flushes if f[0] >= t_1 + SLACK_MS]
    assert len(steps) >= SEGMENTS - 1
    assert all((x, y) == (BAR_X, BAR_Y) and fw <= BAR_W + 1 and fh <= BAR_H + 1 for _, x, y, fw, fh in steps), steps
    r = kb.wait_reset(timeout_ms=HOLD_MS)
    assert HOLD_MS <= r['ms'] - t0 <= HOLD_MS + 150
    assert decision(kb, after=len(kb.lines))['reason'] == 'home_hold'
    kb.touch_up()


def test_the_cue_golden_and_the_design_reference():
    """Idle Home with 4 of 8 lit (1.85 s held: the 4th segment's time and SLACK_MS): the golden, and the cue part by
    part against the design's reference home-hold-cue -- the body's fill and rim, the text's ink box (tops, bottoms
    and left edges within a pixel, the right edge within 6 px: LVGL places glyphs on whole pixels, the browser on
    fractions) and every segment's colour and edges (within a pixel: the browser lays the 48.5 px segments out on
    fractions, bar.md's formula on whole pixels). Only the cue is compared: the Home under it differs from the
    reference's (no wallpaper here, the time not set). Then 7 of 8 (2.6 s) against home-hold-cue-widgets the same
    way."""
    kb, before = cue_up()
    t0 = kb.ms
    kb.touch_down(*MIDDLE)
    for lit, at_ms, ref_name in ((4, AT_4, 'home-hold-cue'), (7, AT_7, 'home-hold-cue-widgets')):
        kb.run_ms(t0 + at_ms - kb.ms)
        img = kb.image()
        assert cue_lit(img) == lit
        if lit == 4:
            check_golden(img, 'm80fw_home_hold_cue')
        ref = Image.open(os.path.join(REFERENCE, ref_name + '.png')).convert('RGB')
        assert cue_lit(ref) == lit
        t = theme_colors('graphite')
        for p in ((240, 16), (240, 71), (16, 44), (463, 44)):
            assert img.getpixel(p) == ref.getpixel(p) == t['line'], p
        got, want = text_ink(img), text_ink(ref)
        assert abs(got[0] - want[0]) <= 1 and abs(got[1] - want[1]) <= 1 and abs(got[3] - want[3]) <= 1 \
            and abs(got[2] - want[2]) <= 6, (ref_name, got, want)
        g, r = bar_runs(img), bar_runs(ref)
        g = [b for b in g if b[0] >= BAR_X and b[1] <= BAR_X + BAR_W]  # (the rim's track-coloured column apart)
        r = [b for b in r if b[0] >= BAR_X and b[1] <= BAR_X + BAR_W]
        assert len(g) == len(r) == SEGMENTS, (g, r)
        for (gx0, gx1, gk), (rx0, rx1, rk) in zip(g, r):
            assert gk == rk and abs(gx0 - rx0) <= 1 and abs(gx1 - rx1) <= 1, (ref_name, g, r)
        # the rest of the body -- fill, rim, bar -- pixel for pixel but for the bar's edges (the text's band apart:
        # compared by its ink box above; the rounded corners apart: the reference's wallpaper shows through them)
        a = np.asarray(img.convert('L'), dtype=np.float64)
        b = np.asarray(ref.convert('L'), dtype=np.float64)
        keep = np.zeros(a.shape, dtype=bool)
        keep[16:72, 30:450] = True
        keep[26:50, :] = False
        assert np.abs(a - b)[keep].mean() < 1.0, (ref_name, np.abs(a - b)[keep].mean())
    kb.touch_up()


def test_the_cue_in_paper():
    """Paper (segmented bar, Geist): its own tokens, the same geometry -- the golden at 4 of 8."""
    kb, before = cue_up('paper')
    t0 = kb.ms
    kb.touch_down(*MIDDLE)
    kb.run_ms(AT_4)
    img = kb.image()
    assert cue_lit(img, 'paper') == 4
    check_cue_box(img, before, 'paper')
    check_golden(img, 'm80fw_home_hold_cue_paper')
    kb.touch_up()


def test_the_cue_with_a_solid_bar():
    """Slate (bar-style solid, Alexandria, the round radius set): the bar is a track with a fill of one more eighth per
    step (bar.md "Solid": round(k / 8 x 416)), and the text is still one line inside the body."""
    kb, before = cue_up('slate')
    t = theme_colors('slate')
    t0 = kb.ms
    kb.touch_down(*MIDDLE)
    for lit, at_ms in ((1, CUE_MS + SLACK_MS), (4, AT_4), (8, 2750 + SLACK_MS)):
        kb.run_ms(t0 + at_ms - kb.ms)
        img = kb.image()
        assert all(img.getpixel(p) == t['surface-2'] for p in CUE_FILL_AT)
        assert outside_cue_equal(img, before)
        y = BAR_Y + BAR_H // 2
        row = [img.getpixel((x, y)) for x in range(BAR_X, BAR_X + BAR_W)]
        fill = round(lit / SEGMENTS * BAR_W)
        assert row[3:fill - 3] == [t['accent']] * (fill - 6), lit     # (the rounded ends apart)
        if lit < SEGMENTS:
            assert row[fill + 3:BAR_W - 3] == [t['track']] * (BAR_W - 3 - fill - 3), lit
        assert home_dbg(kb)['cue'] == lit
        x0, y0, x1, y1 = text_ink(img, 'slate')
        assert x0 >= 32 and x1 <= 448 and y0 >= 24 and y1 <= 50
    kb.touch_up()


def test_a_finger_moved_12px_removes_the_cue_at_once():
    """At 1.5 s (the cue showing) the finger moves 12 px: the press stops counting, the cue goes in one frame and Home is as it
    was; nothing restarts however long the finger stays."""
    kb, before = cue_up()
    t0 = kb.ms
    kb.touch_down(*MIDDLE)
    kb.run_ms(1500)
    assert cue_lit(kb.image()) in (2, 3)                               # (the third is due now)
    kb.touch_down(MIDDLE[0] + SLOP_PX + 4, MIDDLE[1])
    kb.run_ms(SLACK_MS)
    assert image_diff(before, kb.image()) == (0.0, 0.0)
    h = home_dbg(kb)
    assert (h['cue'], h['last'], h['state']) == (0, 'moved', 'armed'), h
    kb.run_ms(t0 + HOLD_MS + 800 - kb.ms)
    assert kb.reset_count == 0 and image_diff(before, kb.image()) == (0.0, 0.0)
    kb.touch_up()
