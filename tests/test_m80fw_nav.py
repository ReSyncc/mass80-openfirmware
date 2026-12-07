"""The navigation on the custom firmware in the emulator (components/ui/ui_nav.c; design/patterns/navigation.md,
design/screens/keyboard/navigation.md, design/components/keyboard/{page-indicator,navigation-strip}.md): the page
indicator and the navigation strip that replaced the four-button dock, and the swipe that cuts between pages.

* dbg.nav's geometry for this image's four pages (Home, Stats, Quick Actions, Settings): the indicator row at 204, 460,
  72 x 4; strip targets of 112 px from x 16; pills of 72 x 48;
* the indicator on every page in the theme's tokens: the current mark 24 x 4 in accent, the others 8 x 4 in track, on
  Home over a wallpaper in image.track (24 % white over the image) with the current one still accent; it hides with the
  chrome (10 s after the last touch) and comes back on a touch;
* a swipe is a cut: no presented frame during or after the swipe shows anything but the old page or the new one; it
  never wraps; a short drag, a vertical one, or a drag that LVGL keeps on the page (a slider) changes no page and the
  button under the finger never acts;
* the strip: a swipe up from the bottom edge opens it on every page (and a tap on the indicator band on Home only);
  body surface-2 with a line rim, the current page's pill in raise with its glyph in accent, the other glyphs text-2;
  a pressed target shows its pill and a text glyph and repaints only the pill's box; a tap on a target cuts to that page
  and closes it, on the current target only closes it; a tap outside closes it and is not delivered; a swipe while it is
  open changes page and keeps it open with the pill moved; it closes 10 s after the last touch with the chrome, when
  the level bar or a toast takes the bottom box (the test build raises the toast) and when the display dims, whose
  first touch only wakes; never on a sub-page (Settings -> Theme), and a Quick Actions folder page is a sub-page
  (ui_screen_t.sub_page): no indicator, no strip;
* the look in graphite, slate (round radius set) and paper, and goldens of the open strip.

M80_NAV_SHOTS=<dir> also writes the frames as 960 x 960 PNGs there (for review on a phone)."""
import os

import numpy as np
import pytest
from PIL import Image

from m80fw_util import (FW, requires_fw, Mass80, hold_lit, assert_healthy, check_golden, theme_colors, CONTROL,
                        SYSTEM, TIME_SET, STATS)
from test_m80fw_files import make_sd, discard_sd
from test_m80fw_theme_seam import Flushes
from test_m80fw_theme_fw import builtin, section
from test_m80fw_home import hello, home, act, time_set, DEFAULT, STRIP
import test_m80fw_deck as D

pytestmark = requires_fw

W = H = 480
N = 4
PAGES = ['home', 'stats', 'deck', 'settings']
GLYPHS = ['home', 'chart', 'grid', 'cog']
SHOTS = os.environ.get('M80_NAV_SHOTS')
SAMPLE = {'cpu': 123, 'cpu_mhz': 3200, 'cpu_temp': 455, 'gpu': 310, 'mem_used': 8123, 'mem_total': 32768,
          'net_up': 1024, 'net_down': 1048576}
WP_COLOUR = 0x2945                                         # a dark blue-grey wallpaper (RGB565)
WP = bytes([0xA7]) * 32
IMAGE_TRACK_OPA = 61                                       # ui_tokens.h UI_IMAGE_TRACK_*: white at 24 %


# ------------------------------------------------------------------------------------------------ geometry (the spec)
def row(n=N):
    return 236 - 8 * n, 460, 16 * n + 8, 4


def mark(cur, k, n=N):
    x = row(n)[0]
    for j in range(k):
        x += (24 if j == cur else 8) + 8
    return x, 460, 24 if k == cur else 8, 4


def target(k, n=N):
    a, b = k * 448 // n, (k + 1) * 448 // n
    return 16 + a, 400, b - a, 64


def pill(k, n=N):
    x, y, w, h = target(k, n)
    pw = min(72, w - 8)
    return x + (w - pw) // 2, 408, pw, 48


def centre(r):
    x, y, w, h = r
    return x + w // 2, y + h // 2


def glyph_box(k):
    x, y, w, h = target(k)
    return x + (w - 28) // 2, y + (h - 28) // 2, 28, 28


# ------------------------------------------------------------------------------------------------ helpers
def image_file(colour):
    return b'M80I' + W.to_bytes(2, 'little') + H.to_bytes(2, 'little') + bytes([0, 0, 0, 0]) + \
        colour.to_bytes(2, 'little') * (W * H)


def rgb(w):
    r5, g6, b5 = w >> 11, (w >> 5) & 63, w & 31
    return ((r5 << 3) | (r5 >> 2), (g6 << 2) | (g6 >> 4), (b5 << 3) | (b5 >> 2))


def nav(kb):
    return kb.link_get('dbg.nav')


def screen(kb):
    return kb.link_get('dbg.screen')


def shot(kb, name):
    img = kb.image().convert('RGB')
    if SHOTS:
        os.makedirs(SHOTS, exist_ok=True)
        img.resize((960, 960), Image.NEAREST).save(os.path.join(SHOTS, f'nav-{name}.png'))
    return img


def touch(kb, at=(240, 240)):
    """A touch on a plain part of the page: the chrome (and the indicator) shows."""
    kb.tap(*at)
    kb.run_ms(400)


def go(kb, page):
    kb.link_set('dbg.screen', page)
    kb.run_ms(400)
    assert screen(kb) == page


def open_strip(kb, x=240):
    """A swipe up from the bottom edge (design: start at y 440 or below, 24 px of travel)."""
    kb.swipe(x, 470, x, 400, ms=150, steps=6)
    kb.run_ms(200)
    assert nav(kb)['nav'] == 'strip'


def close_strip(kb):
    if nav(kb)['nav'] == 'strip':
        kb.tap(240, 120)                                   # a tap outside: withheld, closes it
        kb.run_ms(300)
    assert nav(kb)['nav'] != 'strip'


def wait_chrome_hidden(kb, timeout_ms=15_000):
    end = kb.ms + timeout_ms
    while not kb.link_get('dbg.power')['chrome_hidden']:
        assert kb.ms < end, 'the chrome did not hide'
        kb.run_ms(500)
    kb.run_ms(300)


def px(img, p):
    return img.getpixel(p)


def box_pixels(img, r):
    x, y, w, h = r
    return np.asarray(img.crop((x, y, x + w, y + h)).convert('RGB'), dtype=np.int16)


def count(img, r, colour, tol=2):
    a = box_pixels(img, r)
    return int((np.abs(a - np.array(colour, dtype=np.int16)).max(axis=2) <= tol).sum())


def check_marks(img, cur, t, other=None):
    """Each mark filled in its colour along its middle (the 2 px corners aside), and the row's ends clear of it."""
    other = other or t['track']
    for k in range(N):
        x, y, w, h = mark(cur, k)
        want = t['accent'] if k == cur else other
        for xx in range(x + 2, x + w - 2):
            for yy in (y + 1, y + 2):
                assert px(img, (xx, yy)) == want, (k, xx, yy, px(img, (xx, yy)), want)
        if k + 1 < N:                                      # the 8 px gap after it: not a mark colour
            assert px(img, (x + w + 4, y + 2)) not in (t['accent'], other)
    rx, ry, rw, rh = row()
    assert px(img, (rx - 2, ry + 2)) not in (t['accent'], other)
    assert px(img, (rx + rw + 1, ry + 2)) not in (t['accent'], other)


def check_strip(img, cur, t, pressed=None):
    """The open strip in the theme's tokens (navigation-strip.md "Anatomy")."""
    assert px(img, (240, 400)) == t['line'] and px(img, (240, 463)) == t['line']          # the rim, top and bottom
    assert px(img, (16, 432)) == t['line'] and px(img, (463, 432)) == t['line']           # left and right
    for k in range(N):
        tx, ty, tw, th = target(k)
        assert px(img, (tx + 3, 404)) == t['surface-2'] or k == 0          # body between the pills (corner: k 0)
        p = pill(k)
        inside = (p[0] + 6, 432)                                          # left of the glyph, inside the pill
        lit = k == cur or k == pressed
        assert px(img, inside) == (t['raise'] if lit else t['surface-2']), (k, px(img, inside))
        g = glyph_box(k)
        colour = t['accent'] if k == cur else t['text'] if k == pressed else t['text-2']
        assert count(img, g, colour) >= 20, (k, colour)                    # the glyph, drawn in its colour
        if k != cur:
            assert count(img, g, t['accent'], tol=8) == 0
    rx, ry, rw, rh = row()
    assert all(px(img, (x, 461)) != t['accent'] for x in range(rx, rx + rw)) or cur is None   # (the indicator: gone)


class Frames:
    """Every presented frame (the panel's RGB565 buffer) while recording."""
    def __init__(self, kb):
        self.kb, self.frames = kb, []

    def __call__(self, panel):
        self.frames.append(np.frombuffer(bytes(panel.frame), dtype='<u2').reshape(H, W).copy())

    def __enter__(self):
        self.kb.m.panel.listeners.append(self)
        return self

    def __exit__(self, *exc):
        self.kb.m.panel.listeners.remove(self)


def raw(kb):
    """The presented frame now, as the panel holds it."""
    return np.frombuffer(bytes(kb.m.panel.frame), dtype='<u2').reshape(H, W).copy()


def same_outside_nav(a, b):
    """Two frames equal apart from the navigation's band (y 400..464) -- the indicator and the strip."""
    return np.array_equal(a[:398], b[:398]) and np.array_equal(a[466:], b[466:])


def rows_of(fr, a, b):
    """Every row of frame fr (the navigation's band aside) is that row of frame a or of frame b: a full repaint drawn
    in strips of the draw buffer can be presented half done, but a slide moves rows sideways and matches neither."""
    keep = [y for y in range(H) if not 398 <= y < 466]
    return all(np.array_equal(fr[y], a[y]) or np.array_equal(fr[y], b[y]) for y in keep)


# ------------------------------------------------------------------------------------------------ the machine
@pytest.fixture(scope='module')
def card(tmp_path_factory):
    files = {f'/cache/wallpapers/{WP.hex()}': image_file(WP_COLOUR),
             '/t/wp.cbor': section(builtin('graphite'), wp=[WP], wp_rotate_s=3600),
             '/t/nowp.cbor': section(builtin('graphite')),
             '/t/strip.cbor': STRIP, '/t/default.cbor': DEFAULT, '/deck/example.cbor': D.EXAMPLE}
    files.update({D.icon_path(h): b for h, b in D.ICONS.items()})
    img = make_sd(str(tmp_path_factory.mktemp('nav-sd')), files)
    yield img
    discard_sd(None, img)


@pytest.fixture(scope='module')
def kb(card):
    kb = Mass80(FW, sdcard=card).boot()
    hello(kb)
    hold_lit(kb)
    time_set(kb)
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(800)
    yield kb
    if kb.m.sdcard is not None:
        kb.m.sdcard.f.close()


@pytest.fixture(autouse=True)
def graphite_home(kb):
    """Every test starts on Home in graphite with the strip closed."""
    kb.link_set('dbg.theme', {'id': 'graphite'})
    close_strip(kb)
    go(kb, 'home')
    yield


# ------------------------------------------------------------------------------------------------ tests
def test_dbg_nav_and_the_spec_geometry(kb):
    d = nav(kb)
    assert d['pages'] == PAGES and d['glyphs'] == GLYPHS
    assert d['row'] == list(row()) == [204, 460, 72, 4]
    assert d['targets'] == [[target(k)[0], target(k)[2]] for k in range(N)] == [[16, 112], [128, 112], [240, 112],
                                                                                [352, 112]]
    assert d['pill'] == [72, 48]
    assert d['current'] == 0 and d['pressed'] == -1 and d['sub_page'] is False
    touch(kb)
    assert nav(kb)['nav'] == 'indicator'
    u = kb.link_get('dbg.ui')
    assert u['nav'] == 'indicator' and u['dock'] == 'shown'              # (the old key kept: navigation drawn)


def test_the_indicator_on_every_page(kb):
    t = theme_colors('graphite')
    for i, page in enumerate(PAGES):
        go(kb, page)
        kb.link_event(SYSTEM, STATS, SAMPLE)
        touch(kb, (240, 30) if page != 'home' else (240, 240))
        assert nav(kb)['current'] == i and nav(kb)['nav'] == 'indicator'
        img = shot(kb, f'indicator-{page}')
        check_marks(img, i, t)
    assert_healthy(kb)


def test_the_indicator_hides_with_the_chrome_and_returns_on_a_touch(kb):
    t = theme_colors('graphite')
    touch(kb)
    wait_chrome_hidden(kb)
    d = nav(kb)
    assert d['nav'] == 'hidden' and kb.link_get('dbg.ui')['dock'] == 'hidden'
    img = kb.image()
    rx, ry, rw, rh = row()
    assert all(px(img, (x, 461)) == t['bg'] for x in range(rx - 4, rx + rw + 4))
    touch(kb)
    assert nav(kb)['nav'] == 'indicator'
    check_marks(kb.image(), 0, t)


def test_a_swipe_is_a_cut(kb):
    """No frame between the old page and the new one: every row of every presented frame is that row of the old page or
    of the new one (the navigation's band aside, where the current mark moves; a repaint is flushed in strips, so a
    frame may be presented half drawn), and once the new page is whole the old one never comes back."""
    touch(kb)
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(300)
    home_frame = raw(kb)
    with Frames(kb) as f:
        kb.swipe(420, 200, 60, 200, ms=300)
        kb.run_ms(600)
    assert screen(kb) == 'stats' and nav(kb)['current'] == 1
    stats_frame = raw(kb)
    assert not same_outside_nav(home_frame, stats_frame)
    assert f.frames, 'no frame presented'
    for i, fr in enumerate(f.frames):
        assert rows_of(fr, home_frame, stats_frame), f'frame {i} matches neither page row by row: a slide'
    first = next(i for i, fr in enumerate(f.frames) if same_outside_nav(fr, stats_frame))
    assert all(same_outside_nav(fr, stats_frame) for fr in f.frames[first:])    # Stats, whole: no way back
    assert all(same_outside_nav(fr, home_frame) for fr in f.frames[:max(first - 3, 0)])  # Home until the cut
    check_marks(kb.image(), 1, theme_colors('graphite'))
    assert_healthy(kb)


def test_swipes_never_wrap_and_go_both_ways(kb):
    kb.swipe(60, 200, 420, 200, ms=300)                    # right on Home: nothing before it
    kb.run_ms(400)
    assert screen(kb) == 'home'
    for page in PAGES[1:]:
        kb.swipe(420, 200, 60, 200, ms=300)
        kb.run_ms(400)
        assert screen(kb) == page
    kb.swipe(420, 200, 60, 200, ms=300)                    # left on Settings: nothing after it
    kb.run_ms(400)
    assert screen(kb) == 'settings'
    kb.swipe(60, 200, 420, 200, ms=300)
    kb.run_ms(400)
    assert screen(kb) == 'deck'
    assert nav(kb)['swipes'] >= 4


def test_a_short_or_vertical_drag_changes_nothing_and_presses_nothing(kb):
    """On Settings, a drag that starts on the Theme row (a tap there opens its sub-page): 40 px sideways (under the
    48 px of a page swipe) or mostly vertical -- the page stays and the row never acts; a drag on the Brightness slider
    stays the slider's."""
    go(kb, 'settings')
    rows = kb.link_get('dbg.settings_ui')['rows']
    y = rows['theme_row']['y'] + rows['theme_row']['h'] // 2
    for (x0, y0, x1, y1) in ((260, y, 220, y), (240, y, 250, y - 60 if y > 200 else y + 60)):
        kb.swipe(x0, y0, x1, y1, ms=200)
        kb.run_ms(500)
        assert screen(kb) == 'settings'
        assert kb.link_get('dbg.settings')['open'] in (None, '', [])           # no sub-page opened
    # a sideways drag on the Brightness slider (band y 96..152) is the slider's, never a page swipe
    level = kb.link_get('dbg.settings_ui')['rows']['brightness']['level']
    kb.swipe(400, 124, 120, 124, ms=300)
    kb.run_ms(500)
    assert screen(kb) == 'settings' and nav(kb)['current'] == 3
    assert kb.link_get('dbg.settings_ui')['rows']['brightness']['level'] != level
    assert_healthy(kb)


def test_the_strip_opens_with_a_swipe_up_on_every_page(kb):
    t = theme_colors('graphite')
    for i, page in enumerate(PAGES):
        go(kb, page)
        kb.link_event(SYSTEM, STATS, SAMPLE)
        open_strip(kb)
        d = nav(kb)
        assert d['current'] == i and kb.link_get('dbg.ui')['dock'] == 'shown'
        img = shot(kb, f'strip-{page}')
        check_strip(img, i, t)
        close_strip(kb)
    assert_healthy(kb)


def test_a_swipe_up_that_starts_too_high_or_is_too_short_opens_nothing(kb):
    go(kb, 'stats')
    kb.swipe(240, 430, 240, 360, ms=150, steps=6)          # starts above y 440
    kb.run_ms(200)
    assert nav(kb)['nav'] != 'strip'
    kb.swipe(240, 470, 240, 450, ms=150, steps=6)          # 20 px
    kb.run_ms(200)
    assert nav(kb)['nav'] != 'strip'


def test_a_tap_on_a_target_cuts_to_its_page_and_closes(kb):
    t = theme_colors('graphite')
    open_strip(kb)
    selects = nav(kb)['selects']
    kb.tap(*centre(target(3)))
    kb.run_ms(300)
    d = nav(kb)
    assert screen(kb) == 'settings' and d['nav'] == 'indicator' and d['selects'] == selects + 1
    check_marks(kb.image(), 3, t)
    open_strip(kb)
    kb.tap(*centre(target(1)))
    kb.run_ms(300)
    assert screen(kb) == 'stats' and nav(kb)['nav'] == 'indicator'


def test_a_tap_on_the_current_target_only_closes(kb):
    go(kb, 'stats')
    open_strip(kb)
    kb.tap(*centre(target(1)))
    kb.run_ms(300)
    assert screen(kb) == 'stats' and nav(kb)['nav'] == 'indicator'


def test_a_tap_outside_closes_and_is_not_delivered(kb):
    """Settings with the strip open: a tap on the Theme row closes the strip and opens nothing."""
    go(kb, 'settings')
    rows = kb.link_get('dbg.settings_ui')['rows']
    theme_row = (240, rows['theme_row']['y'] + rows['theme_row']['h'] // 2)
    assert theme_row[1] < 400
    open_strip(kb)
    withheld = nav(kb)['withheld']
    kb.tap(*theme_row)
    kb.run_ms(400)
    d = nav(kb)
    assert d['nav'] == 'indicator' and d['withheld'] == withheld + 1
    assert screen(kb) == 'settings' and kb.link_get('dbg.settings')['open'] in (None, '', [])
    kb.tap(*theme_row)                                     # closed: the same tap is the row's again
    kb.run_ms(500)
    assert kb.link_get('dbg.settings')['open'] not in (None, '', [])
    kb.link_set('dbg.settings', {'close': True})
    kb.run_ms(400)


def test_a_swipe_while_open_changes_page_and_keeps_it_open(kb):
    t = theme_colors('graphite')
    go(kb, 'stats')
    open_strip(kb)
    kb.swipe(420, 200, 60, 200, ms=300)
    kb.run_ms(400)
    d = nav(kb)
    assert screen(kb) == 'deck' and d['nav'] == 'strip' and d['current'] == 2
    img = shot(kb, 'strip-swiped-to-deck')
    check_strip(img, 2, t)                                 # the pill moved with the page
    kb.swipe(60, 200, 420, 200, ms=300)
    kb.run_ms(400)
    assert screen(kb) == 'stats' and nav(kb)['nav'] == 'strip'


def test_a_pressed_target_shows_its_pill_and_repaints_only_it(kb):
    t = theme_colors('graphite')
    open_strip(kb)
    kb.run_ms(300)
    with Flushes(kb) as f:
        kb.touch_down(*centre(target(2))).run_ms(150)
    assert nav(kb)['pressed'] == 2
    img = shot(kb, 'strip-pressed')
    check_strip(img, 0, t, pressed=2)
    px_, py_, pw, ph = pill(2)
    assert f.rects
    for _, x, y, w, h in f.rects:                          # the press repainted the pill's box only (1,456 px:
        # +1 as the other flush checks allow -- tests/test_m80fw_home.py)
        assert px_ <= x and x + w <= px_ + pw + 1 and py_ <= y and y + h <= py_ + ph + 1, (x, y, w, h)
    assert sum(w * h for _, _, _, w, h in f.rects) <= (pw + 1) * (ph + 1)
    kb.touch_up().run_ms(300)
    assert screen(kb) == 'deck' and nav(kb)['nav'] == 'indicator'


def test_the_strip_closes_with_the_chrome(kb):
    t = theme_colors('graphite')
    go(kb, 'stats')
    open_strip(kb)
    wait_chrome_hidden(kb)
    assert nav(kb)['nav'] == 'hidden'
    img = kb.image()
    assert px(img, (240, 400)) != t['line'] and px(img, (130, 432)) != t['surface-2']


def test_a_tap_on_the_indicator_band_opens_it_on_home_only(kb):
    kb.tap(240, 452)
    kb.run_ms(300)
    assert nav(kb)['nav'] == 'strip'
    close_strip(kb)
    go(kb, 'stats')
    kb.tap(240, 452)
    kb.run_ms(300)
    assert nav(kb)['nav'] != 'strip'


def test_no_strip_on_a_sub_page(kb):
    go(kb, 'settings')
    kb.link_set('dbg.settings', {'open': 'theme_row'})
    kb.run_ms(500)
    assert kb.link_get('dbg.settings')['open'] not in (None, '', [])
    assert nav(kb)['can_open'] is False
    kb.swipe(240, 470, 240, 400, ms=150, steps=6)
    kb.run_ms(300)
    assert nav(kb)['nav'] != 'strip'
    kb.swipe(420, 470, 60, 470, ms=300)                    # a swipe does nothing on a sub-page (below the cards: a
    kb.run_ms(400)                                         # swipe over them is the picker's, it may pick)
    assert screen(kb) == 'settings'
    kb.link_set('dbg.settings', {'close': True})
    kb.run_ms(400)
    assert nav(kb)['can_open'] is True


def test_a_quick_actions_folder_is_a_sub_page(kb):
    d = D.act(kb, 'cache', '/deck/example.cbor', settle_ms=400)
    assert d['page'] == 'main'
    go(kb, 'deck')
    touch(kb, (125, 60))                                   # a gap between tiles: dead space, the indicator shows
    assert nav(kb)['nav'] == 'indicator' and nav(kb)['sub_page'] is False
    D.press_tile(kb, D.centre(4, 4, 3, 3))                 # More: a folder
    kb.run_ms(400)
    assert D.deck(kb)['page'] == 'media'
    d = nav(kb)
    assert d['sub_page'] is True and d['can_open'] is False and d['nav'] == 'hidden'
    assert not kb.link_get('dbg.power')['chrome_hidden']   # (the chrome is shown: the indicator is away for the folder)
    kb.swipe(240, 470, 240, 400, ms=150, steps=6)          # no strip on a folder page
    kb.run_ms(300)
    assert nav(kb)['nav'] == 'hidden' and D.deck(kb)['page'] == 'media'
    shot(kb, 'deck-folder')
    D.press_tile(kb, D.centre(4, 4, 0, 0))                 # Back
    kb.run_ms(400)
    assert D.deck(kb)['page'] == 'main' and nav(kb)['nav'] == 'indicator'
    shot(kb, 'indicator-deck-layout')


def test_the_level_bar_closes_the_strip(kb):
    from test_m80fw_sound import state as sound_state, FULL
    open_strip(kb)
    assert sound_state(kb, dict(FULL, vol=40), settle=100) == {}
    assert sound_state(kb, dict(FULL, vol=58), settle=300) == {}
    lb = kb.link_get('dbg.sound').get('level_bar')
    assert lb == '58%', kb.link_get('dbg.sound')
    assert nav(kb)['nav'] == 'hidden'                      # the strip closed; the bar covers the indicator's place
    shot(kb, 'level-bar')
    kb.run_ms(2500)


def test_the_indicator_over_a_wallpaper(kb):
    t = theme_colors('graphite')
    hello(kb)                                              # a new session: the computer's profile activations anew
    hold_lit(kb)
    act(kb, '/t/default.cbor')
    assert kb.link_set('dbg.theme_act', {'source': 'cache', 'path': '/t/wp.cbor'}) == {}
    end = kb.ms + 5000
    while not home(kb)['on_image']:
        assert kb.ms < end, (home(kb), kb.link_get('dbg.imaging'), kb.link_get('dbg.theme'))
        kb.run_ms(100)
    touch(kb)
    assert nav(kb)['on_image'] is True
    img = shot(kb, 'indicator-home-wallpaper')
    wp = rgb(WP_COLOUR)
    track = tuple(round((255 * IMAGE_TRACK_OPA + c * (255 - IMAGE_TRACK_OPA)) / 255) for c in wp)
    for k in range(1, N):
        x, y, w, h = mark(0, k)
        got = px(img, (x + 4, y + 2))
        assert all(abs(a - b) <= 8 for a, b in zip(got, track)), (k, got, track)
    x, y, w, h = mark(0, 0)
    assert px(img, (x + 12, y + 2)) == t['accent']
    open_strip(kb)                                         # the strip is opaque and keeps the theme's tokens
    check_strip(shot(kb, 'strip-home-wallpaper'), 0, t)
    close_strip(kb)
    go(kb, 'stats')                                        # off Home: the theme's track again
    touch(kb, (240, 30))
    assert nav(kb)['on_image'] is False
    check_marks(kb.image(), 1, t)
    go(kb, 'home')
    assert kb.link_set('dbg.theme_act', {'source': 'cache', 'path': '/t/nowp.cbor'}) == {}
    kb.run_ms(800)


@pytest.mark.parametrize('theme_id', ['slate', 'paper'])
def test_the_look_follows_the_theme(kb, theme_id):
    t = theme_colors(theme_id)
    kb.link_set('dbg.theme', {'id': theme_id})
    kb.run_ms(600)
    go(kb, 'stats')
    kb.link_event(SYSTEM, STATS, SAMPLE)
    touch(kb, (240, 30))
    check_marks(shot(kb, f'indicator-stats-{theme_id}'), 1, t)
    open_strip(kb)
    img = shot(kb, f'strip-stats-{theme_id}')
    check_strip(img, 1, t)
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(200)
    check_golden(kb.image(), f'm80fw_nav_strip_stats_{theme_id}')
    close_strip(kb)


def test_golden_strip_on_home_graphite(kb):
    act(kb, '/t/default.cbor')
    time_set(kb)                                           # 10:41, whatever ran before
    kb.run_ms(400)
    open_strip(kb)
    check_golden(shot(kb, 'strip-home'), 'm80fw_nav_strip_home')
    close_strip(kb)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ machines of their own
def test_the_strip_closes_when_the_display_dims_and_the_first_touch_only_wakes():
    """navigation-strip.md "Dimmed": the strip is closed when the screen dims (here 5 s without a touch, before the
    chrome's 10 s); navigation.md "Waking": the first touch on the dimmed screen only wakes -- a swipe up does not open
    the strip, a tap on the band does not either; the next one does."""
    from test_m80fw_power import fresh, wait_display, settle_on
    k = fresh(dim_after_s=5, off_after_s=600, touch_awake_s=5)   # (a touch holds the display on for 5 s, not 30)
    k.run_ms(300)
    open_strip(k)
    wait_display(k, 'dim', 'timer', timeout_ms=7000)
    k.run_ms(400)
    assert nav(k)['nav'] != 'strip' and not k.link_get('dbg.power')['chrome_hidden']   # (closed by the dim, not 10 s)
    k.swipe(240, 470, 240, 400, ms=150, steps=6)          # wakes, swallowed: no strip
    wait_display(k, 'on', 'touch', timeout_ms=1000)
    settle_on(k)
    assert nav(k)['nav'] != 'strip' and k.link_get('dbg.power')['swallowed'] == 1
    k.tap(240, 452)                                       # delivered: the band on Home opens it
    k.run_ms(300)
    assert nav(k)['nav'] == 'strip'
    assert_healthy(k)


TEST_FW = os.path.join(os.path.dirname(FW), '..', 'build-test', 'm80fw.bin')


@pytest.mark.skipif(not os.path.exists(TEST_FW),
                    reason='firmware/build-test/m80fw.bin not built (firmware/build.sh test)')
def test_a_toast_closes_the_strip_and_covers_the_indicator():
    """toast.md: a toast closes the navigation strip if it is open and covers the page indicator while shown (the test
    build's dbg.sd_test raises one)."""
    t = theme_colors('graphite')
    k = Mass80(TEST_FW, sdcard='').boot()
    hello(k)
    hold_lit(k)
    k.run_ms(300)
    go(k, 'stats')
    open_strip(k)
    k.link_set('dbg.sd_test', {'toast': [2, 'Lock needs the computer']})
    k.run_ms(400)
    assert k.link_get('dbg.settings')['toast'] == 'Lock needs the computer'
    assert nav(k)['nav'] == 'hidden'
    img = shot(k, 'toast')
    assert img.getpixel((240, 461)) == t['surface-2'] and img.getpixel((40, 412)) == t['surface-2']   # the toast
    k.run_ms(3500)                                        # (information: 3 s) gone; the chrome hidden till a touch
    assert k.link_get('dbg.settings')['toast'] is None
    touch(k, (240, 30))
    assert nav(k)['nav'] == 'indicator'
    check_marks(k.image(), 1, t)
    assert_healthy(k)
