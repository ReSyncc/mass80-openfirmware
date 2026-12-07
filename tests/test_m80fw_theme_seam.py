"""The theme seam (docs/contracts/theme "Applying a theme on the device", firmware/components/ui/include/ui_theme.h)
on the custom firmware in the emulator: the UI's colours are a runtime token table, Graphite at boot; applying a
built-in (control SET dbg.theme {"id"}) restyles Home, Stats and the navigation to that theme's tokens with exactly one
full repaint, re-applying it draws nothing, and nothing in the frame is left to LVGL's default (dark) theme.

Observed on the presented frames (exact colours: the panel model expands RGB565 the way the contract's resolution
step 5 does, so a token drawn as a solid fill reads back as its resolved #rrggbb from
docs/contracts/theme/fixtures/resolved_<id>.json) and on every flush into the frame buffer (each LVGL flush is one
2D-DMA copy; its destination rectangle is read from the copy's descriptor).

Ambient, safe mode, pixel shift, sleep/wake and the chrome's auto-hide under a theme: test_m80fw_theme_seam_protect.py.
"""
import calendar
import numpy as np
import pytest
from m80fw_util import (requires_fw, boot, hello, hold_lit, assert_healthy, check_golden, theme_colors, LinkError,
                        CONTROL, SYSTEM, TIME_SET, STATS)
from emu.periph.dma2d import parse_desc  # noqa: E402  (emu/ is on sys.path through m80fw_util)

pytestmark = requires_fw

W = H = 480
STATS_SAMPLE = {'cpu': 123, 'cpu_mhz': 3200, 'cpu_temp': 455, 'gpu': 0, 'mem_used': 8123, 'mem_total': 32768,
                'net_up': 1024, 'net_down': 1048576}
MIDDLE = (240, 200)          # nothing to press there on Home or Stats (a tap only brings the chrome back)
# switches in effect (ui_theme.h): every built-in's own, slate's typeface "alexandria" (1) included
SW_IN_EFFECT = {'graphite': [1, 1, 0, 0], 'slate': [0, 2, 1, 1], 'midnight': [1, 1, 0, 0], 'ember': [1, 1, 0, 0],
                'paper': [0, 1, 0, 0]}
SCHEME = {'graphite': 'dark', 'slate': 'dark', 'midnight': 'dark', 'ember': 'dark', 'paper': 'light'}

# Solid areas of the two screens and the navigation (components/home/screen_home.c, components/ui/ui_nav.c;
# components/stats: screen_stats.c) -> token. The navigation (design/components/keyboard/page-indicator.md,
# navigation-strip.md), four pages: with the chrome shown the page indicator at 204, 460, 72 x 4 -- the current page's
# mark 24 x 4 in accent, the others 8 x 4 in track, 8 apart; with the strip open (16, 400, 448 x 64) its body in
# surface-2 with a line rim and the current page's pill (72 x 48, centred in its 112 px target, y 408) in raise.
# Stats (design/screens/keyboard/stats.md; gaps1-stats-fw): the
# default positions CPU, GPU active, memory, network from y 48 -- `tinted` themes: cards 448 x 96 at y 48 / 152 / 256 /
# 360 in hue.fill, bars at card y 76 with their tracks in hue.edge; `glyph` themes: rows 102 high at y 48 / 150 / 252 /
# 354 with a line hairline at the top, the hue square at (16, row + 18), bars at row y 80 on color.track. Only points
# that keep their token whether the values are live, stale or absent (no lit segment): the samples are old by then.
INDICATOR = {'home': {'accent': [(210, 461), (222, 461)], 'track': [(240, 461), (256, 461), (272, 461)]},
             'stats': {'accent': [(226, 461), (238, 461)], 'track': [(208, 461), (256, 461), (272, 461)]}}
STRIP = {screen: {'surface-2': [(130, 404), (350, 404), (240, 458)],
                  'line': [(240, 400), (240, 463), (16, 432), (463, 432)],
                  'raise': [(pill_x + 6, 432), (pill_x + 64, 432)]}           # the pill, either side of the glyph
         for screen, pill_x in (('home', 36), ('stats', 148))}
_STATS_BG = [(5, 5), (240, 146), (240, 250), (10, 410), (474, 240), (474, 474)]
_STATS_TRACKS = [(440, 130), (440, 233), (440, 336)]                 # CPU, GPU, memory: unlit at x 440
POINTS = {
    'home': {
        'bg': [(5, 5), (474, 240), (5, 400), (240, 330), (474, 474), (18, 446), (240, 471)],
        'ok': [(198, 28)],                                         # the chip's dot (linked: "COMPUTER" from x 196)
    },
    'stats': {
        'bg': _STATS_BG,
    },
    'stats tinted': {
        'hue-blue-fill': [(240, 100), (100, 56)], 'hue-purple-fill': [(240, 200)],
        'hue-green-fill': [(240, 300)], 'hue-orange-fill': [(240, 380)],
        'hue-blue-edge': [_STATS_TRACKS[0]], 'hue-purple-edge': [_STATS_TRACKS[1]], 'hue-green-edge': [_STATS_TRACKS[2]],
    },
    'stats glyph': {
        'bg': [(240, 100), (240, 200), (240, 300), (240, 380)],
        'track': _STATS_TRACKS,
        'line': [(240, 48), (240, 150), (240, 252), (240, 354)],   # the rows' hairlines
        'hue-blue': [(20, 70)], 'hue-purple': [(20, 172)], 'hue-green': [(20, 274)], 'hue-orange': [(20, 376)],
    },
}


def expected_points(screen, theme_id='graphite'):
    pts = {k: list(v) for k, v in POINTS[screen].items()}
    if screen == 'stats':                                          # the theme's tile-style decides the form
        for k, v in POINTS['stats tinted' if SW_IN_EFFECT[theme_id][0] == 1 else 'stats glyph'].items():
            pts[k] = pts.get(k, []) + list(v)
    for k, v in INDICATOR[screen].items():                         # the page indicator (chrome shown)
        pts[k] = pts.get(k, []) + list(v)
    return pts


def check_points(img, theme_id, screen, dx=0, dy=0):
    """Every sample point of `screen` shows exactly its token's colour in theme_id (frame moved by dx, dy)."""
    tk = theme_colors(theme_id)
    bad = [(key, xy, img.getpixel((xy[0] + dx, xy[1] + dy)), tk[key])
           for key, pts in expected_points(screen, theme_id).items() for xy in pts
           if img.getpixel((xy[0] + dx, xy[1] + dy)) != tk[key]]
    assert not bad, f'{theme_id}/{screen}: (token, point, shown, expected) {bad}'


def flat_colors(img, r=2):
    """{0xRRGGBB: n} of the pixels whose whole (2r+1)^2 neighbourhood has their colour: the inside of every filled
    area, never an anti-aliased edge or a thin text stroke."""
    a = np.asarray(img.convert('RGB'), dtype=np.int32)
    c = (a[..., 0] << 16) | (a[..., 1] << 8) | a[..., 2]
    core = c[r:H - r, r:W - r]
    flat = np.ones(core.shape, dtype=bool)
    for dy in range(-r, r + 1):
        for dx in range(-r, r + 1):
            flat &= c[r + dy:H - r + dy, r + dx:W - r + dx] == core
    vals, counts = np.unique(core[flat], return_counts=True)
    return dict(zip(vals.tolist(), counts.tolist()))


def check_all_filled_areas_are_tokens(img, theme_id, what):
    """Explicit styling: every filled area of the frame -- not just the sampled points -- is one of the theme's
    token colours. Anything left to LVGL's default theme (dark #15171a screens, #282b30 cards, blue buttons, grey
    scrollbars ...) or to a hard-coded colour shows up as a flat area of another colour."""
    tokens = {(r << 16) | (g << 8) | b for r, g, b in theme_colors(theme_id).values()}
    flats = flat_colors(img)
    stray = {f'#{v:06x}': n for v, n in flats.items() if v not in tokens}
    assert not stray, f'{theme_id}/{what}: filled areas in colours that are not {theme_id} tokens: {stray}'
    # (the check saw most of the frame: Home with the page indicator is more than 78 % flat; Stats more than 72 %:
    # its four 448 x 96 cards with their 2 px edge bands, the 44 px numerals
    # and the 24-segment bars with 4 px gaps are not flat at r = 2 -- 75 to 77 % of it is, in every built-in)
    assert sum(flats.values()) > (0.72 if what == 'stats' else 0.78) * W * H


class Flushes:
    """Records every flush into the frame buffer: (virtual ms, x, y, w, h) of each 2D-DMA copy's destination."""
    def __init__(self, kb):
        self.kb, self.rects, self.dma = kb, [], kb.m.dma2d
        self.orig = self.dma._copy

    def _copy(self, out, inn):
        d = parse_desc(self.kb.m, inn[1])                          # inn: (channel base, in-descriptor address)
        self.rects.append((self.kb.ms, d['x'], d['y'], d['hb'], d['vb']))
        self.orig(out, inn)

    def __enter__(self):
        self.dma._copy = self._copy
        return self

    def __exit__(self, *exc):
        del self.dma._copy


def full_passes(rects):
    """How many complete full-screen repaints the flushes contain: runs of full-width strips, each starting where
    the previous one ended, from y 0 to y 480 (LVGL renders a full-screen area in strips of its draw buffer)."""
    n, y = 0, None
    for _, x, ry, w, h in rects:
        if x != 0 or w != W:
            y = None
            continue
        if ry == 0:
            y = 0
        if y is not None and ry == y:
            y += h
            if y == H:
                n, y = n + 1, None
        else:
            y = None
    return n


def assert_one_full_repaint(rects, what):
    """Exactly one full repaint and nothing else: the flushes tile the screen once."""
    assert full_passes(rects) == 1 and sum(w * h for _, _, _, w, h in rects) == W * H, \
        f'{what}: expected one full repaint, got flushes {[r[1:] for r in rects]}'


def show(kb, screen):
    kb.link_set('dbg.screen', screen)
    kb.run_ms(600)
    assert kb.link_get('dbg.screen') == screen


def dock_back(kb):
    """Bring the chrome back -- the page indicator, hidden 10 s after the last touch -- and let that redraw finish."""
    kb.tap(*MIDDLE)
    kb.run_ms(600)
    assert not kb.link_get('dbg.power')['chrome_hidden']


def check_strip_points(kb, theme_id, screen):
    """Open the navigation strip (a swipe up from the bottom edge), check its tokens, close it (a tap outside)."""
    kb.swipe(240, 470, 240, 400, ms=150, steps=6)
    kb.run_ms(300)
    assert kb.link_get('dbg.nav')['nav'] == 'strip'
    tk, img = theme_colors(theme_id), kb.image()
    bad = [(key, xy, img.getpixel(xy), tk[key]) for key, pts in STRIP[screen].items() for xy in pts
           if img.getpixel(xy) != tk[key]]
    assert not bad, f'{theme_id}/{screen} strip: (token, point, shown, expected) {bad}'
    kb.tap(*MIDDLE)
    kb.run_ms(400)
    assert kb.link_get('dbg.nav')['nav'] == 'indicator'


def apply(kb, theme_id, settle_ms=600):
    """SET dbg.theme {"id"} and the redraw it causes; returns the flushes from the request on."""
    with Flushes(kb) as f:
        assert kb.link_set('dbg.theme', {'id': theme_id}) == {}
        kb.run_ms(settle_ms)
    return f.rects


# ------------------------------------------------------------------------------------------------- one device
@pytest.fixture(scope='module')
def kb():
    kb = boot()
    hello(kb)
    hold_lit(kb)                       # ON, no pixel shift, no static watchdog (m80fw_util)
    kb.link_event(SYSTEM, STATS, STATS_SAMPLE)
    kb.run_ms(1000)                    # (no TIME_SET: the clock stays "--:--", so nothing redraws on its own)
    return kb


def test_default_theme_is_graphite(kb):
    assert_healthy(kb)
    t = kb.link_get('dbg.theme')
    assert (t['id'], t['scheme'], t['sw'], t['source'], t['why']) == ('graphite', 'dark', SW_IN_EFFECT['graphite'],
                                                                       'default', 'no_section')
    assert (t['colors'], t['alt'], t['stored'], t['wp'], t['repaints']) == (0, 0, None, None, 0)
    assert any('ui.theme: theme graphite' in l for l in kb.lines)
    for screen in ('home', 'stats'):
        show(kb, screen)
        dock_back(kb)
        img = kb.image()
        check_points(img, 'graphite', screen)
        check_all_filled_areas_are_tokens(img, 'graphite', screen)
        check_strip_points(kb, 'graphite', screen)
    show(kb, 'home')


@pytest.mark.parametrize('theme_id', ['slate', 'midnight', 'ember', 'paper', 'graphite'])
def test_apply_builtin(kb, theme_id):
    """Each built-in: one full repaint, then Home, Stats and the navigation in exactly that theme's tokens."""
    show(kb, 'home')
    dock_back(kb)
    before = kb.link_get('dbg.theme')
    assert before['id'] != theme_id
    rects = apply(kb, theme_id)
    assert_one_full_repaint(rects, f'apply {theme_id}')
    t = kb.link_get('dbg.theme')
    assert (t['id'], t['scheme'], t['sw']) == (theme_id, SCHEME[theme_id], SW_IN_EFFECT[theme_id])
    assert t['repaints'] == before['repaints'] + 1
    assert (t['source'], t['why']) == (('default', 'no_section') if theme_id == 'graphite' else ('pick', None))
    img = kb.image()
    check_points(img, theme_id, 'home')
    check_all_filled_areas_are_tokens(img, theme_id, 'home')
    show(kb, 'stats')
    img = kb.image()
    check_points(img, theme_id, 'stats')
    check_all_filled_areas_are_tokens(img, theme_id, 'stats')
    check_strip_points(kb, theme_id, 'stats')
    show(kb, 'home')
    assert_healthy(kb)


def test_reapplying_is_a_no_op(kb):
    """The same theme again flushes nothing at all; so does every further repeat."""
    dock_back(kb)
    assert apply(kb, 'ember') != []
    n = kb.link_get('dbg.theme')['repaints']
    frame = kb.image().tobytes()
    for _ in range(3):
        assert apply(kb, 'ember', settle_ms=400) == []
    assert kb.link_get('dbg.theme')['repaints'] == n
    assert kb.image().tobytes() == frame


def test_paper_is_light_everywhere(kb):
    """The light theme is where anything left to LVGL's dark defaults would show (besides the filled-area check of
    test_apply_builtin): Home, Stats and the navigation are light apart from text."""
    dock_back(kb)
    apply(kb, 'paper')
    for screen in ('home', 'stats'):
        show(kb, screen)
        dock_back(kb)
        lum = np.asarray(kb.image().convert('L'), dtype=np.int32)
        assert (lum >= 0xC0).mean() > 0.9, f'{screen}: {(lum < 0xC0).mean():.3f} of the frame is not light'
    show(kb, 'home')


@pytest.mark.parametrize('theme_id', ['paper', 'graphite'])
def test_pressed_strip_target_is_themed(kb, theme_id):
    """A pressed strip target is the theme's `raise` pill with `text` content (not LVGL's darkening filter), in light
    and dark."""
    apply(kb, theme_id)
    show(kb, 'home')
    dock_back(kb)
    kb.swipe(240, 470, 240, 400, ms=150, steps=6)                  # the strip opens
    kb.run_ms(300)
    kb.touch_down(184, 432)                                        # the Stats target, held
    kb.run_ms(300)
    img, tk = kb.image(), theme_colors(theme_id)
    assert img.getpixel((154, 432)) == tk['raise'] and img.getpixel((212, 432)) == tk['raise']   # its pill
    glyph = np.asarray(img.crop((170, 418, 198, 446)).convert('RGB'), dtype=np.int16)
    assert (np.abs(glyph - np.array(tk['text'])).max(axis=2) <= 2).sum() >= 20                   # its glyph in text
    kb.touch_up()
    kb.run_ms(800)
    assert kb.link_get('dbg.screen') == 'stats'                    # (released inside: it was a click)
    check_points(kb.image(), theme_id, 'stats')
    show(kb, 'home')


def test_bad_requests(kb):
    t = kb.link_get('dbg.theme')
    for bad in ({'id': 'Paper'}, {'id': 'nope'}, {'id': ''}):
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.theme', bad)
        assert e.value.code == 4
    for bad in ('paper', {'theme': 'paper'}, {'id': 3}, {'id': 'x' * 40}):
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.theme', bad)
        assert e.value.code == 2
    assert kb.link_get('dbg.theme') == t
    assert_healthy(kb)


def test_golden_paper(kb):
    """Home and Stats in paper, the same scene as the graphite goldens of test_m80fw_ui.py (reviewed by eye)."""
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': calendar.timegm((2026, 11, 12, 9, 41, 5)) * 1000, 'tz_min': 60})
    kb.link_event(SYSTEM, STATS, STATS_SAMPLE)
    apply(kb, 'paper')
    show(kb, 'home')
    dock_back(kb)
    assert kb.link_get('dbg.clock') == '10:41'
    check_golden(kb.image(), 'm80fw_home_paper')
    show(kb, 'stats')
    kb.link_event(SYSTEM, STATS, STATS_SAMPLE)                     # a fresh sample: values go stale after 3 s
    kb.run_ms(300)
    check_golden(kb.image(), 'm80fw_stats_paper')
    show(kb, 'home')


# ------------------------------------------------------------------------------------------------- determinism
def test_deterministic():
    """Two machines, the same inputs: the same frames, flushes and diagnostics after a series of theme changes."""
    def run():
        kb = boot()
        hello(kb)
        hold_lit(kb)
        kb.link_event(SYSTEM, STATS, STATS_SAMPLE)
        kb.run_ms(500)
        out = []
        for theme_id, screen in (('slate', 'stats'), ('paper', 'home'), ('midnight', 'stats')):
            rects = apply(kb, theme_id)
            show(kb, screen)
            out.append((theme_id, [r[1:] for r in rects], kb.image().tobytes(), kb.link_get('dbg.theme')))
        return out, kb.m.dma2d.copies, kb.m.panel.frames
    a, b = run(), run()
    assert a[1:] == b[1:]
    for x, y in zip(a[0], b[0]):
        assert x == y, f'{x[0]}: runs differ'
