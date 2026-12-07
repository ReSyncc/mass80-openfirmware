"""Home with a large widget and the corner item, on the test build (firmware/build.sh test: CONFIG_M80_HOME_TEST,
components/home/home_test.c): a fake widget of kind "media" and a fake corner item, put in front of whatever is
registered and driven through dbg.home_test, so the contract's acceptance tests for them run before media-fw and
sound-fw merge (docs/contracts/home/README.md "Acceptance tests" firmware):

* the stacking table with a large widget (heights 0, 188, 220): media first, a strip under it at 364 (332 under the
  transport-only form), media and three strips configured -> media and the first strip, a 0 height and an unregistered
  kind take no room, the section's media off keeps the widget away;
* a widget's height or layout_gen change rebuilds the layout (one full repaint), its refresh runs every 250 ms;
* the background: a widget asking for artwork switches dbg.home bg to artwork and changes background and layout in one
  flush; back to the wallpaper the same way; an image that takes more than 1 s to load: the layout first, the image
  with one more repaint (decision H8);
* the corner item (seam H3, rules 1 to 8): the target at 392, 10 in both layouts and never with no computer, the idle
  chip cut at 288 px while it shows, a tap opens the panel (one full repaint; idle switches to the widgets layout, the
  widgets released, the background unchanged) and a second tap closes it (one full repaint, the widgets back), a press
  outside closes it and is not delivered (the media button under it is not pressed, the pager does not move), a press
  on it is delivered and restarts its timer, panel_close_ms without a touch, the display leaving ON, the link going and
  visible() false close it;
* the golden of media and a strip (graphite, paper), the strip and the clock and date line held against the design's
  home-noart (the media widget's own look is media-fw's, taken at integration).

Skipped when firmware/build-test/m80fw.bin is not built (this image must never be flashed)."""
import os
import numpy as np
import pytest
from m80fw_util import ROOT, Mass80, hold_lit, assert_healthy, check_golden, theme_colors, CONTROL, SYSTEM, STATS
from test_m80fw_files import make_sd, discard_sd, upload
from test_m80fw_theme_seam import Flushes, assert_one_full_repaint, full_passes
from test_m80fw_home import (hello, home, ui, act, shown, time_set, wait_dock_hidden, colours_in, value_look, ink,
                             check_reference, check_ink_like_reference, sec, fixture, SAMPLE, STRIP, THREE, DEFAULT,
                             FUTURE, COL_X, label_font)

TEST_FW = os.path.join(ROOT, 'firmware', 'build-test', 'm80fw.bin')
pytestmark = pytest.mark.skipif(not os.path.exists(TEST_FW),
                                reason='firmware/build-test/m80fw.bin not built (firmware/build.sh test)')

W = H = 480
THREE_MEDIA = sec(v=1, media=True, widgets=fixture('section_three_strips.json')['decoded']['widgets'])
TARGET = (392 + 36, 10 + 28)                               # the corner target's middle
SQUARE = (392 + 26 + 10, 10 + 18 + 10)                     # the fake target's 20 x 20 accent square
MEDIA_BUTTON = (296 + 60, 132 + 220 - 18 + 7)              # the fake media's button (panel 296, h - 18; 120 x 14)
PANEL_BUTTON = (16 + 16 + 60, 132 + 60 + 20)               # the fake panel's button (panel 16, 60; 120 x 40)
LONG_NAME = 'A Very Long Computer Name For The Chip'


def image_file(colour):
    """A 480 x 480 fmt 0 image file (theme contract "Image files"): a solid RGB565 colour."""
    return b'M80I' + W.to_bytes(2, 'little') + H.to_bytes(2, 'little') + bytes([0, 0, 0, 0]) + \
        colour.to_bytes(2, 'little') * (W * H)


def rgb(w):
    r5, g6, b5 = w >> 11, (w >> 5) & 63, w & 31
    return ((r5 << 3) | (r5 >> 2), (g6 << 2) | (g6 >> 4), (b5 << 3) | (b5 >> 2))


ART_A, ART_B = 0x2104, 0x18E6                              # two dark solid artworks
SHA_A, SHA_B = (bytes([0xC0 + i]) * 32 for i in (1, 2))


def card_files():
    return {'/t/strip.cbor': STRIP, '/t/three.cbor': THREE, '/t/default.cbor': DEFAULT, '/t/future.cbor': FUTURE,
            '/t/three_media.cbor': THREE_MEDIA,
            '/cache/media/keep': b'-'}          # so the folder exists (the file itself goes at the start)


# The firmware empties /cache/media/ at every start (media contract M6): the artworks reach the card over the link.
ARTWORKS = {f'/cache/media/{SHA_A.hex()}': image_file(ART_A), f'/cache/media/{SHA_B.hex()}': image_file(ART_B)}


def fake(kb, **v):
    assert kb.link_set('dbg.home_test', v) == {}
    kb.run_ms(400)


def counts(kb):
    return kb.link_get('dbg.home_test')


@pytest.fixture(scope='module')
def card(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('home-widgets-sd')), card_files())
    yield img
    discard_sd(None, img)


def machine(card, host_name='Studio Mac', time=True, artworks=False):
    kb = Mass80(TEST_FW, sdcard=card).boot()
    hello(kb, host_name=host_name)
    for path, data in (ARTWORKS if artworks else {}).items():
        assert upload(kb, path, data) == {}
    hold_lit(kb)
    if time:
        time_set(kb)
    kb.run_ms(300)
    return kb


@pytest.fixture(scope='module')
def kb(card):
    kb = machine(card, artworks=True)
    yield kb
    if kb.m.sdcard is not None:
        kb.m.sdcard.f.close()


def reset(kb, section='/t/default.cbor'):
    """Fakes off, the default section, nothing open: Home idle again."""
    fake(kb, media=None, corner=None, reset=True)
    act(kb, section)
    kb.run_ms(400)


# ------------------------------------------------------------------------------------------------- stacking
STACKING = [                                    # (section, fake media height, widgets shown)
    ('/t/default.cbor', 220, [('media', 132, 220)]),
    ('/t/default.cbor', 188, [('media', 132, 188)]),
    ('/t/strip.cbor', 220, [('media', 132, 220), ('stats', 364, 84)]),
    ('/t/strip.cbor', 188, [('media', 132, 188), ('stats', 332, 84)]),
    ('/t/three_media.cbor', 220, [('media', 132, 220), ('stats', 364, 84)]),   # media and the first strip only
    ('/t/three_media.cbor', 188, [('media', 132, 188), ('stats', 332, 84)]),
    ('/t/strip.cbor', 0, [('stats', 132, 84)]),                                # a 0 height takes no room
    ('/t/future.cbor', 220, [('media', 132, 220), ('stats', 364, 84)]),        # the timer (unregistered): no room
    ('/t/three.cbor', 220, [('stats', 132, 84), ('stats', 228, 84), ('stats', 324, 84)]),   # media off
]


def test_stacking_with_a_large_widget(kb):
    reset(kb)
    for path, h, want in STACKING:
        fake(kb, media={'h': h})
        d = act(kb, path)
        assert shown(d) == want, (path, h, d)
        assert d['state'] == 'widgets'
    reset(kb)
    assert home(kb)['state'] == 'idle' and counts(kb)['media']['on'] is False
    assert_healthy(kb)


def test_a_height_or_layout_gen_change_rebuilds_once(kb):
    reset(kb, '/t/strip.cbor')
    kb.link_event(SYSTEM, STATS, SAMPLE)
    fake(kb, media={'h': 220, 'gen': 1})
    wait_dock_hidden(kb, sample=SAMPLE)
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    c0 = counts(kb)['media']
    assert c0['builds'] >= 1 and c0['refreshes'] > 0
    r1 = counts(kb)['media']['refreshes']
    kb.run_ms(1000)
    assert counts(kb)['media']['refreshes'] - r1 >= 3                  # every 250 ms while built
    for change, what in (({'h': 188, 'gen': 1}, 'transport only'), ({'h': 188, 'gen': 2}, 'layout_gen'),
                         ({'h': 220, 'gen': 2}, 'full again')):
        kb.link_event(SYSTEM, STATS, SAMPLE)        # fresh values: the strip's own repaint when they go stale (3 s
        kb.run_ms(300)                              # after the last sample) must not fall into the measured window
        before, r0 = counts(kb)['media'], home(kb)['repaints']
        with Flushes(kb) as fl:
            fake(kb, media=change)
            kb.run_ms(400)
        assert_one_full_repaint(fl.rects, what)
        after = counts(kb)['media']
        assert (after['builds'], after['releases']) == (before['builds'] + 1, before['releases'] + 1), what
        assert home(kb)['repaints'] == r0 + 1, what
    assert ui(kb)['strip1'] == '12%|25%|45°'                     # the strip rebuilt with its values
    reset(kb)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------- background
def test_artwork_background_with_the_layout_in_one_flush(kb):
    reset(kb)
    wait_dock_hidden(kb)
    d = home(kb)
    assert (d['bg'], d['on_image']) == ('wallpaper', False)
    # a large widget that asks for artwork: background and layout in one flush
    r0 = d['repaints']
    with Flushes(kb) as fl:
        fake(kb, media={'h': 220, 'art': SHA_A.hex()})
        kb.run_ms(1500)
    d = home(kb)
    assert (d['bg'], d['on_image'], shown(d)) == ('artwork', True, [('media', 132, 220)]), d
    assert kb.link_get('dbg.imaging')['shown'] == SHA_A.hex()
    assert_one_full_repaint(fl.rects, 'idle -> media with artwork')
    assert d['repaints'] == r0 + 1
    img = kb.image()
    assert img.getpixel((5, 5)) == rgb(ART_A) and img.getpixel((240, 470)) == rgb(ART_A)
    assert (255, 255, 255) in colours_in(img, (16, 16, 464, 94))      # the clock in image.text
    assert label_font(kb, 'clock') == 'geist clock-s'
    # another track with other artwork: the image changes behind the same layout, one repaint
    with Flushes(kb) as fl:
        fake(kb, media={'h': 220, 'art': SHA_B.hex(), 'gen': 7})
        kb.run_ms(1500)
    assert_one_full_repaint(fl.rects, 'artwork A -> B')
    assert kb.image().getpixel((5, 5)) == rgb(ART_B)
    # the player stops: back to the wallpaper (none selected: no image) and idle, in one flush
    with Flushes(kb) as fl:
        fake(kb, media={'h': 0})
        kb.run_ms(1500)
    d = home(kb)
    assert (d['bg'], d['on_image'], d['state']) == ('wallpaper', False, 'idle'), d
    assert_one_full_repaint(fl.rects, 'media with artwork -> idle')
    assert kb.image().getpixel((5, 5)) == theme_colors('graphite')['bg']
    reset(kb)
    assert_healthy(kb)


def test_a_slow_image_lets_the_layout_go_first(kb):
    """Decision H8: the artwork takes about 2.7 s to load (the card's latency model): 1 s after Home asked for it the
    layout is built on the current background (one full repaint), and the image follows with one more (the on-image
    set with it)."""
    reset(kb)
    wait_dock_hidden(kb)
    kb.m.sdcard.latency(read_ms=1.0, block_us=3000)
    try:
        r0 = home(kb)['repaints']
        with Flushes(kb) as fl:
            fake(kb, media={'h': 220, 'art': SHA_A.hex()})
            kb.run_ms(1300)                                     # (+ fake's 400: Home asked 1.4 to 1.7 s ago)
            mid = home(kb)
            kb.run_ms(3000)
        d = home(kb)
    finally:
        kb.m.sdcard.latency()
    assert (mid['state'], mid['on_image'], mid['bg']) == ('widgets', False, 'artwork'), mid
    assert (d['on_image'], d['repaints']) == (True, r0 + 2), d
    assert full_passes(fl.rects) == 2 and sum(w * h for _, _, _, w, h in fl.rects) == 2 * W * H, fl.rects
    assert kb.image().getpixel((5, 5)) == rgb(ART_A)
    reset(kb)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------- corner
def target_shown(img):
    return img.getpixel(SQUARE) == theme_colors('graphite')['accent']


def test_the_corner_target_in_both_layouts_and_never_without_a_computer(card):
    kb = machine(card, host_name=LONG_NAME)
    fake(kb, corner={'visible': False})
    wait_dock_hidden(kb)
    d = home(kb)
    assert d['corner'] == {'id': 'test_corner', 'visible': False, 'panel': False}
    assert ui(kb)['link'] == LONG_NAME.upper()                         # the whole name: room for it
    full = ink(kb.image(), (0, 10, 480, 44), theme_colors('graphite')['bg'])
    assert full[2] > 384, full
    with Flushes(kb) as fl:
        fake(kb, corner={'visible': True})
    img = kb.image()
    assert target_shown(img) and home(kb)['corner']['visible']
    assert full_passes(fl.rects) == 0                                  # the target and the chip only (rule 2)
    link = ui(kb)['link']
    assert link.endswith('...') and LONG_NAME.upper().startswith(link[:-3]), link
    chip = ink(img, (0, 10, 392, 44), theme_colors('graphite')['bg'])
    assert chip[0] >= 96 and chip[2] <= 384, chip                      # cut at 288, centred: x 96..383 (rule 3)
    act(kb, '/t/strip.cbor')                                           # the widgets layout: the same place
    assert home(kb)['state'] == 'widgets' and target_shown(kb.image())
    kb.run_ms(16_000)                                                  # 15 s without a frame: no computer
    img = kb.image()
    assert not target_shown(img) and img.getpixel(SQUARE) == theme_colors('graphite')['bg']
    assert home(kb)['corner']['visible'] is False                     # (that GET links again)
    kb.run_ms(600)
    assert home(kb)['corner']['visible'] is True
    assert_healthy(kb)


def open_panel(kb, panel_h=200, close_ms=6000):
    """The fake corner item visible, its panel opened by a tap on the target."""
    fake(kb, corner={'visible': True, 'panel_h': panel_h, 'close_ms': close_ms})
    kb.tap(*TARGET)
    kb.run_ms(400)
    d = home(kb)
    assert d['corner']['panel'], d
    return d


def test_a_tap_opens_the_panel_and_another_closes_it(kb):
    reset(kb, '/t/strip.cbor')
    fake(kb, media={'h': 220}, corner={'visible': True, 'panel_h': 200, 'close_ms': 0})
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    assert shown(home(kb)) == [('media', 132, 220), ('stats', 364, 84)]
    before = counts(kb)
    imaging = kb.link_get('dbg.imaging')['shown']
    r0 = home(kb)['repaints']
    with Flushes(kb) as fl:
        kb.tap(*TARGET)
        kb.run_ms(400)
    d = home(kb)
    assert (d['state'], d['widgets'], d['corner']['panel'], d['bg']) == ('widgets', [], True, 'wallpaper'), d
    assert d['repaints'] == r0 + 1 and full_passes(fl.rects) == 1
    c = counts(kb)
    assert c['media']['releases'] == before['media']['releases'] + 1   # the widgets released (rule 5)
    assert c['corner']['panel_builds'] == before['corner']['panel_builds'] + 1
    assert kb.link_get('dbg.imaging')['shown'] == imaging              # the background unchanged
    img, t = kb.image(), theme_colors('graphite')
    assert img.getpixel((240, 136)) == t['surface'] and img.getpixel((240, 132)) == t['line']
    assert img.getpixel((240, 340)) == t['bg']                         # 200 high: ends at 332; no strip under it
    assert target_shown(img)
    with Flushes(kb) as fl:
        kb.tap(*TARGET)
        kb.run_ms(400)
    d = home(kb)
    assert shown(d) == [('media', 132, 220), ('stats', 364, 84)] and not d['corner']['panel']
    assert full_passes(fl.rects) == 1 and d['repaints'] == r0 + 2
    c2 = counts(kb)
    assert c2['corner']['panel_releases'] == c['corner']['panel_releases'] + 1
    assert c2['media']['builds'] == c['media']['builds'] + 1
    # from idle: the panel switches Home to the widgets layout, and back to idle on closing
    reset(kb)
    fake(kb, corner={'visible': True, 'panel_h': 272, 'close_ms': 0})
    assert home(kb)['state'] == 'idle'
    kb.tap(*TARGET)
    kb.run_ms(400)
    assert (home(kb)['state'], label_font(kb, 'clock')) == ('widgets', 'geist clock-s')
    assert kb.image().getpixel((240, 132 + 270)) == theme_colors('graphite')['surface']   # 272 high
    kb.tap(*TARGET)
    kb.run_ms(400)
    assert (home(kb)['state'], label_font(kb, 'clock')) == ('idle', 'geist clock-l')
    reset(kb)
    assert_healthy(kb)


def test_a_press_outside_closes_and_is_not_delivered(kb):
    reset(kb, '/t/strip.cbor')
    fake(kb, media={'h': 220})
    open_panel(kb, close_ms=0)
    presses = counts(kb)['media']['presses']
    kb.tap(*MEDIA_BUTTON)                                              # below the 200-high panel, on the button-to-be
    kb.run_ms(400)
    assert not home(kb)['corner']['panel'] and shown(home(kb))[0] == ('media', 132, 220)
    assert counts(kb)['media']['presses'] == presses                   # not delivered to what is now under it
    kb.tap(*MEDIA_BUTTON)                                              # (the button itself works)
    kb.run_ms(400)
    assert counts(kb)['media']['presses'] == presses + 1
    open_panel(kb, close_ms=0)
    kb.swipe(420, 400, 60, 400, ms=300)                                # a swipe from outside: closes, the pager stays
    kb.run_ms(800)
    assert not home(kb)['corner']['panel'] and kb.link_get('dbg.screen') == 'home'
    open_panel(kb, close_ms=0)
    kb.tap(*PANEL_BUTTON)                                              # a press on the panel is delivered
    kb.run_ms(400)
    assert home(kb)['corner']['panel'] and counts(kb)['corner']['panel_presses'] == 1
    kb.swipe(400, 250, 60, 250, ms=300)                                # a drag on the panel never moves the pager
    kb.run_ms(800)
    assert home(kb)['corner']['panel'] and kb.link_get('dbg.screen') == 'home'
    reset(kb)
    assert_healthy(kb)


def test_the_panel_closes_after_close_ms_without_a_touch(kb):
    reset(kb)
    open_panel(kb, close_ms=6000)
    t0 = kb.ms
    kb.run_ms(4000)
    kb.tap(*PANEL_BUTTON)                                              # a touch on the panel restarts the 6 s
    t1 = kb.ms
    kb.run_ms(t0 + 7000 - kb.ms)
    assert home(kb)['corner']['panel']                                 # 7 s after opening: still open
    kb.run_ms(t1 + 6500 - kb.ms)
    assert not home(kb)['corner']['panel']                             # 6 s after the last touch: closed
    reset(kb)
    assert_healthy(kb)


def test_dimming_the_link_and_visible_false_close_the_panel(kb):
    reset(kb)
    open_panel(kb, close_ms=0)
    fake(kb, corner={'visible': False})                                # visible() false
    assert not home(kb)['corner']['panel'] and not home(kb)['corner']['visible']
    open_panel(kb, close_ms=0)
    assert kb.link_request(6, 5, {'mode': 'sleep'}) == {}              # power OVERRIDE sleep: the display leaves ON
    kb.run_ms(1500)
    assert not home(kb)['corner']['panel']
    assert kb.link_request(6, 5, {'mode': 'awake'}) == {}
    kb.run_ms(1500)
    open_panel(kb, close_ms=0)
    kb.run_ms(16_000)                                                  # the link goes
    d = home(kb)
    assert (d['state'], d['corner']['panel']) == ('none', False), d
    kb.run_ms(600)
    assert not home(kb)['corner']['panel']
    reset(kb)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------- golden
@pytest.mark.parametrize('theme', ['graphite', 'paper'])
def test_golden_media_and_a_strip_against_home_noart(kb, theme):
    """The fake large widget and a strip at 364-448 (home-noart's place): the golden; the clock, the date line and the
    strip held against the design's home-noart (the media panel's content is media-fw's, compared at integration)."""
    reset(kb, '/t/strip.cbor')
    assert kb.link_set('dbg.theme', {'id': theme}) == {}
    fake(kb, media={'h': 220})
    wait_dock_hidden(kb, sample=SAMPLE)
    time_set(kb)                                           # 10:41, whatever ran before
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    img = kb.image()
    check_golden(img, 'm80fw_home_media_strip' + ('' if theme == 'graphite' else '_paper'))
    t = theme_colors(theme)
    assert img.getpixel((240, 136)) == t['surface'] and img.getpixel((240, 368)) == t['surface']
    for k in range(3):
        assert value_look(img, 364, k, theme) == 'live'
    # the strip (its rounded corners and rim included) and the time; the date line by its ink
    check_reference(img, theme, 'home-noart', [(0, 360, 480, 452), (16, 16, 464, 94)], max_mean=4.0, max_frac=0.04)
    for region in ((16, 96, 464, 124), (16, 16, 464, 94), (32, 376, 160, 400), (32, 400, 150, 440)):
        check_ink_like_reference(img, theme, 'home-noart', region, bg=None if region[1] < 130 else t['surface'])
    assert kb.link_set('dbg.theme', {'id': 'graphite'}) == {}
    reset(kb)
