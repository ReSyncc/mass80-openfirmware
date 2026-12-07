"""The theme seam with the display layers around it (docs/contracts/theme "Applying a theme on the device"): the
pixel-shift margin is the active theme's bg; the chrome still auto-hides and returns, and sleep / wake still work,
after a theme change (a change while asleep is drawn on waking, not before); the ambient clock and the safe-mode
screen use the fixed colours (UI_FIXED_* in firmware/components/ui/include/ui_tokens.h) whatever the theme.
Helpers and the repaint assertions: test_m80fw_theme_seam.py."""
import os, re
import numpy as np
import pytest
from m80fw_util import (ROOT, FW, requires_fw, Mass80, hello, assert_healthy, theme_colors, CONTROL, REBOOT, SYSTEM,
                        STATS)
from test_m80fw_power import fresh, user, dbg, wait_display, settle_on, settle_off, duty
from test_m80fw_theme_seam import (Flushes, apply, assert_one_full_repaint, check_points, flat_colors, show,
                                   MIDDLE, STATS_SAMPLE, W, H)

pytestmark = requires_fw


def fixed_colors():
    """{'bg', 'text', 'muted', 'ambient_clock'}: (r, g, b) of the generated UI_FIXED_*_RGB888 constants."""
    with open(os.path.join(ROOT, 'firmware', 'components', 'ui', 'include', 'ui_tokens.h')) as f:
        src = f.read()
    return {m.group(1).lower(): tuple(int(m.group(2)[i:i + 2], 16) for i in (0, 2, 4))
            for m in re.finditer(r'#define UI_FIXED_(\w+)_RGB888\s+0x([0-9a-fA-F]{6})u', src)}


def keep_active(kb, ms, every_ms=20000):
    """Run ms of virtual time while the host keeps saying "active" (so the display stays ON)."""
    end = kb.ms + ms
    while kb.ms < end:
        user(kb, 'active')
        kb.run_ms(min(every_ms, end - kb.ms))


def check_margin(img, theme_id, r=3):
    """The outer r px of the frame -- where the pixel shift uncovers the screen -- is entirely the theme's bg."""
    a = np.asarray(img.convert('RGB'))
    bg = np.array(theme_colors(theme_id)['bg'])
    ring = np.ones((H, W), dtype=bool)
    ring[r:H - r, r:W - r] = False
    wrong = ~(a == bg).all(axis=2) & ring
    assert not wrong.any(), f'{theme_id}: {int(wrong.sum())} margin pixels are not bg, e.g. ' \
                            f'{[(int(x), int(y), tuple(a[y, x])) for y, x in zip(*np.nonzero(wrong))][:5]}'


def tap_dock_back(kb):
    kb.tap(*MIDDLE)
    keep_active(kb, 600)
    assert not dbg(kb)['chrome_hidden']


# ------------------------------------------------------------------------------------------------- pixel shift ...
def test_margin_dock_and_sleep_follow_the_theme():
    """One device with the default display policy (pixel shift on): a theme applied before the first shift step
    and one applied while shifted both show in the uncovered margin; the chrome (the page indicator) auto-hides and
    returns in the theme's colours; a theme applied while the display is off is not drawn until it wakes, and then it
    is."""
    kb = fresh(touch_awake_s=5)                            # (a touch holds the display on for 5 s, not 30)
    kb.link_event(SYSTEM, STATS, STATS_SAMPLE)
    assert apply(kb, 'paper') != []
    while dbg(kb)['shift_steps'] == 0:                     # the first step comes 60 s after boot
        assert kb.ms < 75000, 'no pixel-shift step'
        keep_active(kb, 1000)
    keep_active(kb, 1000)                                  # (redrawn)
    d = dbg(kb)
    dx, dy = d['offset_x'], d['offset_y']
    assert (dx, dy) != (0, 0) and max(abs(dx), abs(dy)) <= 3
    check_margin(kb.image(), 'paper')

    # a theme change while shifted: one full repaint, margin and everything else in the new theme
    tap_dock_back(kb)
    assert_one_full_repaint(apply(kb, 'midnight'), 'apply midnight while shifted')
    assert (dbg(kb)['offset_x'], dbg(kb)['offset_y']) == (dx, dy)
    img = kb.image()
    check_margin(img, 'midnight')
    check_points(img, 'midnight', 'home', dx, dy)

    # the chrome (the indicator) still hides 10 s after the last touch (the whole bottom shows bg), back on a touch
    t_touch = kb.ms
    while not dbg(kb)['chrome_hidden']:
        assert kb.ms - t_touch < 11000, 'indicator still shown 10 s after the last touch'
        keep_active(kb, 250)
    keep_active(kb, 500)
    bg = theme_colors('midnight')['bg']
    img = kb.image()
    assert all(img.getpixel((x + dx, y + dy)) == bg for x in range(100, 380, 20) for y in (424, 446, 468))
    tap_dock_back(kb)
    check_points(kb.image(), 'midnight', 'home', dx, dy)

    # display off: a theme applied now is not drawn ...
    keep_active(kb, 5500)                                  # (past touch_awake_s since the tap)
    user(kb, 'display_off')
    wait_display(kb, 'off', 'host_display_off', timeout_ms=500)
    settle_off(kb)
    assert dbg(kb)['paused'] and kb.m.panel.display_on    # off = backlight only (docs/contracts/hw-align B5)
    frame = kb.m.panel.frame
    with Flushes(kb) as f:
        assert kb.link_set('dbg.theme', {'id': 'ember'}) == {}
        kb.run_ms(1000)
    assert f.rects == [] and kb.m.panel.frame == frame
    assert kb.link_get('dbg.theme')['id'] == 'ember'
    # ... until the display wakes: the resumed frame is in the new theme
    user(kb, 'active')
    wait_display(kb, 'on', 'host_active', timeout_ms=500)
    settle_on(kb)
    assert kb.m.ledc.duty(0) == duty(80) and kb.m.panel.display_on and not dbg(kb)['paused']
    d = dbg(kb)
    dx, dy = d['offset_x'], d['offset_y']
    img = kb.image()
    check_margin(img, 'ember')
    assert img.getpixel((240 + dx, 330 + dy)) == theme_colors('ember')['bg']
    tap_dock_back(kb)
    d = dbg(kb)
    check_points(kb.image(), 'ember', 'home', d['offset_x'], d['offset_y'])
    show(kb, 'stats')
    d = dbg(kb)
    check_points(kb.image(), 'ember', 'stats', d['offset_x'], d['offset_y'])
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------- fixed surfaces
def rgb(c):
    return (c[0] << 16) | (c[1] << 8) | c[2]


def blends_of(img, fg, bg):
    """True if every pixel is bg, fg or an anti-aliasing blend of the two (within RGB565 rounding)."""
    a = np.asarray(img.convert('RGB'), dtype=np.float64).reshape(-1, 3)
    fg, bg = np.array(fg, dtype=np.float64), np.array(bg, dtype=np.float64)
    d = fg - bg
    t = np.clip(((a - bg) @ d) / (d @ d), 0, 1)
    return np.abs(a - (bg + t[:, None] * d)).max() <= 8


def ambient(theme_id):
    """A device whose timers end in the ambient clock, with theme_id applied before (graphite: the same request,
    a no-op), 3 s into ambient."""
    kb = fresh(dim_after_s=5, off_after_s=10, always_on_clock=True)
    assert kb.link_set('dbg.theme', {'id': theme_id}) == {}
    wait_display(kb, 'dim', 'timer', timeout_ms=6000)
    wait_display(kb, 'ambient', 'timer', timeout_ms=6000)
    kb.run_ms(3000)
    d = dbg(kb)
    assert d['ambient'] and d['state'] == 'ambient' and not d['paused']
    return kb


def test_ambient_clock_ignores_the_theme():
    fixed = fixed_colors()
    kb_g, kb_p = ambient('graphite'), ambient('paper')
    pos = lambda kb: (dbg(kb)['ambient_x'], dbg(kb)['ambient_y'])
    assert pos(kb_g) == pos(kb_p)                          # (the same virtual timeline)
    img = kb_p.image()
    assert img.tobytes() == kb_g.image().tobytes()         # identical pixels with paper and with graphite
    assert blends_of(img, fixed['ambient_clock'], fixed['bg'])   # fixed bg, the fixed clock colour, their blends
    assert fixed['ambient_clock'] in {c for _, c in img.getcolors(W * H)}
    assert set(flat_colors(img)) <= {rgb(fixed['bg']), rgb(fixed['ambient_clock'])}
    # a theme applied while the ambient clock shows: the repaint happens (one), the pixels do not change
    p = pos(kb_p)
    assert_one_full_repaint(apply(kb_p, 'ember'), 'apply ember under the ambient clock')
    assert pos(kb_p) == p and kb_p.image().tobytes() == img.tobytes()
    assert_healthy(kb_p)


def safe_mode(theme_id):
    """Apply theme_id, then REBOOT safe (no SD card): the safe-mode screen."""
    kb = Mass80(FW, sdcard='').boot()
    hello(kb)
    assert kb.link_set('dbg.theme', {'id': theme_id}) == {}
    kb.run_ms(300)
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'safe'}) == {}
    kb.wait_reset(timeout_ms=2000)
    kb.wait_log(r'safemode: safe mode screen up')
    kb.run_ms(500)
    return kb.image()


def test_safe_mode_screen_ignores_the_theme():
    fixed = fixed_colors()
    a, b = safe_mode('paper'), safe_mode('graphite')
    assert a.tobytes() == b.tobytes()
    assert set(flat_colors(a)) <= {rgb(fixed['bg']), rgb(fixed['text']), rgb(fixed['muted'])}
    px = {c for _, c in a.getcolors(W * H)}
    assert fixed['text'] in px and fixed['muted'] in px and fixed['bg'] in px
