"""Custom firmware (firmware/) in the emulator: rendering, touch navigation (swipes, the navigation strip), golden
screenshots. The navigation's own tests: test_m80fw_nav.py.

Golden frames live in tests/golden/. Regenerate after an intentional UI change with
    M80_UPDATE_GOLDEN=1 .venv/bin/python -m pytest tests/test_m80fw_ui.py
"""
import calendar
import pytest
from m80fw_util import (requires_fw, boot, hello, assert_healthy, check_golden, hold_lit, display_layer, LIT_WITH_DOCK,
                        CONTROL, SYSTEM, TIME_SET, STATS)

pytestmark = requires_fw

T0_MS = calendar.timegm((2026, 11, 12, 9, 41, 5)) * 1000      # 10:41 at UTC+1
STATS_SAMPLE = {'cpu': 123, 'cpu_mhz': 3200, 'cpu_temp': 455, 'gpu': 0, 'mem_used': 8123, 'mem_total': 32768,
                'net_up': 1024, 'net_down': 1048576}

# the navigation strip (components/ui/ui_nav.c; design/components/keyboard/navigation-strip.md): 16, 400, 448 x 64, one
# 112 px target per page (Home, Stats, Quick Actions, Settings); it opens with a swipe up from the bottom edge
STRIP_HOME = (16 + 56, 432)
STRIP_STATS = (128 + 56, 432)

@pytest.fixture(scope='module')
def kb():
    kb = boot()
    hello(kb)
    hold_lit(kb)                                        # display power: ON, no pixel shift (m80fw_util)
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS, 'tz_min': 60})
    kb.link_event(SYSTEM, STATS, STATS_SAMPLE)
    kb.run_ms(1000)                                     # let refresh timers and theme transitions settle
    return kb

def screen(kb): return kb.link_get('dbg.screen')

def test_home_frame(kb):
    assert_healthy(kb)
    assert kb.m.panel.display_on and kb.m.panel.frames > 3
    img = kb.image()
    assert img.size == (480, 480)
    assert len(set(img.getdata())) > 8                  # anti-aliased text, not a blank fill
    # large clock: bright text pixels in the middle of the screen
    clock = img.crop((100, 140, 380, 260)).convert('L')
    assert max(clock.getdata()) > 200
    assert kb.link_get('dbg.clock') == '10:41'

def test_golden_home(kb):
    assert screen(kb) == 'home'
    # the goldens show the lit UI, centred, with the page indicator (it hides 10 s after the last touch)
    assert display_layer(kb) == LIT_WITH_DOCK
    check_golden(kb.image(), 'm80fw_home')

def test_swipe_left_shows_stats(kb):
    kb.swipe(420, 200, 60, 200, ms=300)
    kb.run_ms(800)
    assert screen(kb) == 'stats'

def test_golden_stats(kb):
    assert screen(kb) == 'stats'
    assert display_layer(kb) == LIT_WITH_DOCK
    kb.link_event(SYSTEM, STATS, STATS_SAMPLE)              # a fresh sample: values go stale after 3 s
    kb.run_ms(400)
    check_golden(kb.image(), 'm80fw_stats')

def test_swipe_right_back_home(kb):
    kb.swipe(60, 200, 420, 200, ms=300)
    kb.run_ms(800)
    assert screen(kb) == 'home'

def open_strip(kb):
    kb.swipe(240, 470, 240, 400, ms=150, steps=6)          # a swipe up from the bottom edge
    kb.run_ms(200)
    assert kb.link_get('dbg.nav')['nav'] == 'strip'

def test_strip_targets(kb):
    assert display_layer(kb) == LIT_WITH_DOCK              # (chrome shown: the indicator; the strip opens on demand)
    open_strip(kb)
    kb.tap(*STRIP_STATS)
    kb.run_ms(800)
    assert screen(kb) == 'stats' and kb.link_get('dbg.nav')['nav'] == 'indicator'
    open_strip(kb)
    kb.tap(*STRIP_HOME)
    kb.run_ms(800)
    assert screen(kb) == 'home'

def test_remote_screen_switch(kb):
    kb.link_set('dbg.screen', 'stats')
    kb.run_ms(400)
    assert screen(kb) == 'stats'
    kb.link_set('dbg.screen', 'home')
    kb.run_ms(400)
    assert screen(kb) == 'home'
    assert_healthy(kb)
