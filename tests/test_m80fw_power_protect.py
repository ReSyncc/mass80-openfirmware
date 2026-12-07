"""Screen protection (docs/DESIGN-sleep.md "Display protection") on the custom firmware in the emulator, virtual
time: pixel shift moves the presented frame within +-3 px over time, the chrome (the page indicator) auto-hides, the
static-content watchdog forces ambient mode (a refresh pass first), the ambient clock walks, and the refresh pass
precedes display-off. Observed on the presented frames (emu Panel.listeners), the DCS commands and the backlight
duty."""
import struct
import numpy as np
import pytest
from m80fw_util import requires_fw, assert_healthy, theme_colors
from test_m80fw_power import (fresh, user, policy, dbg, events, wait_display, no_display, dcs_since, duty,
                              settle_on, settle_off, DOCK_STATS, MIDDLE, DISPOFF, SLPIN, SLPOUT, DISPON)

pytestmark = requires_fw

W = H = 480
INDICATOR_HOME = (216, 461)                                # the indicator's current mark on Home (204, 460, 24 x 4)
ACCENT = theme_colors('graphite')['accent']                # (the default theme)


def keep_active(kb, ms, every_ms=20000):
    """Run ms of virtual time while the host keeps saying "active" (its 30 s heartbeat, a bit faster)."""
    end = kb.ms + ms
    while kb.ms < end:
        user(kb, 'active')
        kb.run_ms(min(every_ms, end - kb.ms))


def gray(img):
    return np.asarray(img.convert('L'), dtype=np.int16)


def best_shift(a, b, box=(40, 80, 440, 380), r=3):
    """The (dx, dy) in [-r, r]^2 that best maps frame a onto frame b inside box, and its mean abs error."""
    x0, y0, x1, y1 = box
    ref = a[y0:y1, x0:x1]
    best = None
    for dy in range(-r, r + 1):
        for dx in range(-r, r + 1):
            err = float(np.abs(b[y0 + dy:y1 + dy, x0 + dx:x1 + dx] - ref).mean())
            if best is None or err < best[2]:
                best = (dx, dy, err)
    return best


class FrameLog:
    """Classifies every presented frame from a grid of sampled pixels: 'white', 'black', 'gray' (the refresh pass's
    flat #808080), or 'ui' (anything else -- also a frame flat in another colour: Home with no time to show can miss
    every grid point); with the virtual ms and the backlight duty at that moment."""
    POINTS = [(x, y) for y in range(24, H, 72) for x in range(24, W, 72)]
    GRAY = 0x8410                                          # #808080 in RGB565 (protect_ui.c refresh_phase)

    def __init__(self, kb):
        self.kb, self.frames = kb, []
        kb.m.panel.listeners.append(self)

    def __call__(self, panel):
        px = {struct.unpack_from('<H', panel.frame, 2 * (y * W + x))[0] for x, y in self.POINTS}
        kind = 'ui'
        if len(px) == 1:
            v = px.pop()
            kind = 'white' if v == 0xFFFF else 'black' if v == 0 else 'gray' if v == self.GRAY else 'ui'
        if not self.frames or self.frames[-1][1] != kind:
            self.frames.append((self.kb.ms, kind, self.kb.m.ledc.duty(0)))

    def close(self):
        self.kb.m.panel.listeners.remove(self)


# ------------------------------------------------------------------------------------------------- one device, ON
@pytest.fixture(scope='module')
def kb():
    return fresh()


def test_chrome_auto_hides_and_returns_on_touch(kb):
    """The chrome (the page indicator) hides PROTECT_CHROME_HIDE_MS (10 s) after the last touch while ON, and comes back
    on a touch."""
    def indicator_visible():
        return kb.image().getpixel(INDICATOR_HOME) == ACCENT   # the current page's mark
    kb.run_ms(500)
    assert indicator_visible() and not dbg(kb)['chrome_hidden']
    # no touch since boot: still there at 9 s of uptime, gone by 10 s after the protect layer started (< 2 s)
    keep_active(kb, max(9000 - kb.ms, 0))
    assert not dbg(kb)['chrome_hidden']
    while not dbg(kb)['chrome_hidden']:
        assert kb.ms < 12500, 'indicator still shown 10 s after boot'
        keep_active(kb, 250)
    kb.run_ms(500)
    assert dbg(kb)['chrome_hidden'] and not indicator_visible()
    kb.tap(*MIDDLE)                                        # (ON: delivered, nothing to press there)
    kb.run_ms(600)
    assert not dbg(kb)['chrome_hidden'] and indicator_visible()
    assert dbg(kb)['swallowed'] == 0


def test_pixel_shift_moves_the_frame(kb):
    """Every minute the whole UI moves one pixel along the +-3 px orbit; the presented frame moves with it."""
    keep_active(kb, 1000)
    d = dbg(kb)
    off0, steps0 = (d['offset_x'], d['offset_y']), d['shift_steps']
    before = gray(kb.image())
    seen = [off0]
    for _ in range(2):                                     # two orbit steps
        for _ in range(70):
            keep_active(kb, 1000)
            d = dbg(kb)
            if d['shift_steps'] != steps0:
                break
        assert d['shift_steps'] == steps0 + 1, 'no pixel-shift step within 70 s'
        steps0 = d['shift_steps']
        off = (d['offset_x'], d['offset_y'])
        assert max(abs(off[0]), abs(off[1])) <= 3
        assert abs(off[0] - seen[-1][0]) + abs(off[1] - seen[-1][1]) == 1   # one pixel at a time
        keep_active(kb, 1000)                              # let LVGL redraw
        after = gray(kb.image())
        dx, dy, err = best_shift(before, after)
        assert (dx, dy) == (off[0] - seen[-1][0], off[1] - seen[-1][1]) and err < 2.0, (dx, dy, err, off)
        seen.append(off)
        before = after
    assert len(set(seen)) == 3
    assert dbg(kb)['state'] == 'on'


def test_pixel_shift_off_recentres(kb):
    assert dbg(kb)['offset_x'] or dbg(kb)['offset_y']
    policy(kb, pixel_shift=False)
    keep_active(kb, 1000)
    d = dbg(kb)
    assert (d['offset_x'], d['offset_y']) == (0, 0)
    policy(kb, pixel_shift=True)


def test_manual_refresh_pass(kb):
    """dbg.power {"refresh": true}: a "clear ghosting" pass while ON, backlight left on."""
    log = FrameLog(kb)
    n = dbg(kb)['refresh_passes']
    kb.link_set('dbg.power', {'refresh': True})
    keep_active(kb, 2500)
    log.close()
    kinds = [k for _, k, _ in log.frames]
    assert dbg(kb)['refresh_passes'] == n + 1
    assert 'white' in kinds and 'black' in kinds and 'gray' in kinds and kinds[-1] == 'ui'
    assert all(dt == duty(80) for _, k, dt in log.frames)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------- sleep paths
def test_refresh_pass_precedes_display_off():
    """Going OFF: backlight 0 first, then full-screen moving greys / inversions, then display off + sleep in. The DCS
    display-off path is behind dbg.panel_sleep since docs/contracts/hw-align B5 (default: backlight only, see
    test_m80fw_hwalign.py); it is turned on here so the order of the pass and the DCS commands stays observable."""
    kb = fresh()
    assert kb.link_set('dbg.panel_sleep', {'on': True}) == {}
    kb.run_ms(500)
    log = FrameLog(kb)
    t0 = kb.ms
    user(kb, 'display_off')
    wait_display(kb, 'off', 'host_display_off', timeout_ms=500)
    settle_off(kb)
    log.close()
    dcs = dcs_since(kb, t0)
    assert [c for _, c in dcs] == [DISPOFF, SLPIN]
    t_dispoff = dcs[0][0]
    pass_frames = [(ms, k, dt) for ms, k, dt in log.frames if t0 <= ms < t_dispoff and k != 'ui']
    kinds = {k for _, k, _ in pass_frames}
    assert {'white', 'black', 'gray'} <= kinds, log.frames
    assert all(dt == 0 for _, _, dt in pass_frames)        # the backlight was already off
    first = min(ms for ms, _, _ in pass_frames)
    assert 1000 <= t_dispoff - first <= 2500               # a ~1.5 s pass, then display off
    assert dbg(kb)['refresh_passes'] == 1
    # waking skips nothing: sleep out, display on, then the backlight
    t1 = kb.ms
    user(kb, 'active')
    wait_display(kb, 'on', 'host_active', timeout_ms=500)
    settle_on(kb)
    assert [c for _, c in dcs_since(kb, t1)] == [SLPOUT, DISPON]
    assert kb.m.ledc.duty(0) == duty(80)


def test_always_on_clock_ambient_instead_of_off():
    """always_on_clock: the timers end in AMBIENT (dim clock on black, panel awake) instead of OFF."""
    kb = fresh(dim_after_s=5, off_after_s=10, always_on_clock=True)
    wait_display(kb, 'dim', 'timer', timeout_ms=6000)
    t0 = kb.ms
    wait_display(kb, 'ambient', 'timer', timeout_ms=6000)
    kb.run_ms(3000)
    d = dbg(kb)
    assert d['ambient'] and d['panel_awake'] and not d['paused']
    assert dcs_since(kb, t0) == []                         # never display off / sleep in
    assert kb.m.ledc.duty(0) == duty(15) and kb.m.panel.display_on
    img = gray(kb.image())
    assert (img < 8).mean() > 0.9 and img.max() > 60      # black, with a clock on it
    assert d['ambient_text'] == '--:--'
    kb.tap(*DOCK_STATS)
    wait_display(kb, 'on', 'touch', timeout_ms=1000)
    settle_on(kb)
    assert not dbg(kb)['ambient'] and kb.link_get('dbg.screen') == 'home'   # swallowed
    assert kb.link_get('dbg.nav')['nav'] != 'strip'
    assert kb.m.ledc.duty(0) == duty(80)


def test_static_watchdog_forces_ambient_and_the_clock_walks():
    """A frame (nearly) unchanged for static_limit_s while ON forces AMBIENT, even with the host active the whole
    time; a refresh pass runs first; the ambient clock moves every 30 s; a touch brings the UI back."""
    kb = fresh(static_limit_s=60, dim_after_s=3600, off_after_s=3600)
    log = FrameLog(kb)
    end = kb.ms + 80000
    e = None
    while kb.ms < end and e is None:
        keep_active(kb, 2000)
        e = next((x for x in events(kb)[kb.power_cursor:] if x['state'] == 'ambient'), None)
    assert e is not None and e['why'] == 'static_watchdog', events(kb)
    assert 58000 <= e['t_ms'] <= 70000
    kb.power_cursor = len(events(kb))
    keep_active(kb, 3000)
    log.close()
    d = dbg(kb)
    assert d['ambient'] and d['wd_fired'] == 1 and d['refresh_passes'] == 1 and d['state'] == 'ambient'
    assert kb.m.ledc.duty(0) == duty(15)
    kinds = [k for ms, k, _ in log.frames if ms >= e['t_ms'] - 100]   # (t_ms: device uptime = virtual ms)
    assert 'white' in kinds and 'gray' in kinds            # the refresh pass ran ...
    img = gray(kb.image())
    assert (img < 8).mean() > 0.9 and img.max() > 60      # ... then the ambient screen: a clock on black
    # host heartbeats of the same active spell do not end it; the clock walks
    pos = (d['ambient_x'], d['ambient_y'])
    keep_active(kb, 31000)
    d = dbg(kb)
    assert d['state'] == 'ambient' and (d['ambient_x'], d['ambient_y']) != pos
    no_display(kb, 100)
    kb.tap(*DOCK_STATS)
    wait_display(kb, 'on', 'touch', timeout_ms=1000)
    keep_active(kb, 1000)
    d = dbg(kb)
    assert not d['ambient'] and d['state'] == 'on' and kb.link_get('dbg.screen') == 'home'
    assert kb.link_get('dbg.nav')['nav'] != 'strip'        # (swallowed: the band tap opened nothing)
    assert kb.m.ledc.duty(0) == duty(80)
    assert_healthy(kb)
