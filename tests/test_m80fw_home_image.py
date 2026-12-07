"""Home over an image in the emulator (docs/contracts/home/README.md "Background", "Acceptance tests" firmware:
"with imaging-fw merged and a wallpaper selected, Home draws over it with the on-image set";
design/components/keyboard/image-background.md, widget-panel.md), with imaging-fw's real background and theme-fw's
wallpaper selection (a theme section with "wp" activated through dbg.theme_act, the files on the card):

* linked, the wallpaper selected: dbg.home bg "wallpaper", on_image true; the image drawn behind Home; the clock in
  image.text, the date and the chip in image.text-2 (the dot stays color.ok); the selection appearing is one full
  repaint, Home's restyle inside it;
* a strip over it: the panel image.panel at its 46 % over the image, the rim image.line, the hue squares the fixed
  on-image hues, labels image.muted, values image.text;
* no wallpaper selected: no image, every filled area a theme token; 15 s without a frame: no image (bg none);
* goldens over a wallpaper (idle, a strip); the idle text placed as the design's home-idle places it."""
import numpy as np
import pytest
from m80fw_util import FW, requires_fw, Mass80, hold_lit, assert_healthy, check_golden, theme_colors, SYSTEM, STATS
from test_m80fw_files import make_sd, discard_sd
from test_m80fw_theme_seam import Flushes, assert_one_full_repaint, check_all_filled_areas_are_tokens
from test_m80fw_theme_fw import builtin, section
from test_m80fw_home import (hello, home, ui, act, time_set, wait_dock_hidden, colours_in, ref_image, SAMPLE, STRIP,
                             DEFAULT, COL_X, value_box)

pytestmark = requires_fw

W = H = 480
WP_COLOUR = 0x2945                                         # a dark blue-grey wallpaper (RGB565)
WP = bytes([0xA7]) * 32


def image_file(colour):
    return b'M80I' + W.to_bytes(2, 'little') + H.to_bytes(2, 'little') + bytes([0, 0, 0, 0]) + \
        colour.to_bytes(2, 'little') * (W * H)


def rgb(w):
    r5, g6, b5 = w >> 11, (w >> 5) & 63, w & 31
    return ((r5 << 3) | (r5 >> 2), (g6 << 2) | (g6 >> 4), (b5 << 3) | (b5 >> 2))


def hexrgb(v):
    """An RGB888 token as the panel shows it: through RGB565 and back (bit replication)."""
    r, g, b = v >> 16, (v >> 8) & 255, v & 255
    return rgb(((r * 31 + 127) // 255) << 11 | ((g * 63 + 127) // 255) << 5 | ((b * 31 + 127) // 255))


IMG_TEXT, IMG_TEXT_2, IMG_MUTED = hexrgb(0xffffff), hexrgb(0xe7ebef), hexrgb(0xc6c7ce)   # ui_tokens.h UI_IMAGE_*
IMG_HUE = {'blue': hexrgb(0x5aa6ff), 'green': hexrgb(0x4adb7b), 'red': hexrgb(0xff5d5a)}
PANEL_RGB, PANEL_OPA, LINE_OPA = (8, 8, 8), 117, 41


@pytest.fixture(scope='module')
def card(tmp_path_factory):
    files = {f'/cache/wallpapers/{WP.hex()}': image_file(WP_COLOUR),
             '/t/wp.cbor': section(builtin('graphite'), wp=[WP], wp_rotate_s=3600),
             '/t/wp_paper.cbor': section(builtin('paper'), wp=[WP], wp_rotate_s=3600),
             '/t/nowp.cbor': section(builtin('graphite')),
             '/t/strip.cbor': STRIP, '/t/default.cbor': DEFAULT}
    img = make_sd(str(tmp_path_factory.mktemp('home-image-sd')), files)
    yield img
    discard_sd(None, img)


def theme_act(kb, path):
    """theme-fw's own activation (dbg.theme_act): its section with the wallpaper selection."""
    assert kb.link_set('dbg.theme_act', {'source': 'cache', 'path': path}) == {}
    kb.run_ms(300)


def settle_image(kb, on_image, timeout_ms=5000):
    end = kb.ms + timeout_ms
    while home(kb)['on_image'] != on_image:
        assert kb.ms < end, f'on_image never {on_image}: {home(kb)} {kb.link_get("dbg.imaging")}'
        kb.run_ms(100)
    kb.run_ms(300)


@pytest.fixture(scope='module')
def kb(card):
    kb = Mass80(FW, sdcard=card).boot()
    hello(kb)
    hold_lit(kb)
    time_set(kb)
    kb.run_ms(300)
    yield kb
    if kb.m.sdcard is not None:
        kb.m.sdcard.f.close()


def blend(fg, bg, opa):
    return tuple((f * opa + b * (255 - opa)) / 255 for f, b in zip(fg, bg))


def near(px, want, tol=8):
    return all(abs(p - w) <= tol for p, w in zip(px, want))


def test_the_wallpaper_shows_with_the_on_image_set_in_one_repaint(kb):
    act(kb, '/t/default.cbor')
    wait_dock_hidden(kb)
    d = home(kb)
    assert (d['state'], d['bg'], d['on_image']) == ('idle', 'wallpaper', False)
    t = theme_colors('graphite')
    assert kb.image().getpixel((5, 5)) == t['bg']
    r0 = d['repaints']
    with Flushes(kb) as fl:
        theme_act(kb, '/t/wp.cbor')                        # a selection appears: imaging-fw commits it by itself
        settle_image(kb, True)
    assert_one_full_repaint(fl.rects, 'the wallpaper and the on-image set')
    d = home(kb)
    assert (d['bg'], d['on_image'], d['repaints']) == ('wallpaper', True, r0 + 1), d
    assert kb.link_get('dbg.imaging')['shown'] == WP.hex()
    img = kb.image()
    assert img.getpixel((5, 5)) == rgb(WP_COLOUR) and img.getpixel((470, 470)) == rgb(WP_COLOUR)
    clock, date, chip = (colours_in(img, b) for b in ((16, 140, 464, 276), (16, 288, 464, 308), (16, 16, 464, 40)))
    assert IMG_TEXT in clock and t['text'] not in clock
    assert IMG_TEXT_2 in date and t['text-2'] not in date
    assert t['ok'] in chip and t['text-2'] not in chip
    time_set(kb)                                           # 10:41, whatever ran before
    kb.run_ms(400)
    check_golden(kb.image(), 'm80fw_home_wallpaper')
    assert_healthy(kb)


def test_a_strip_over_the_wallpaper(kb):
    theme_act(kb, '/t/wp.cbor')
    settle_image(kb, True)
    act(kb, '/t/strip.cbor')
    kb.link_event(SYSTEM, STATS, SAMPLE)
    wait_dock_hidden(kb, sample=SAMPLE)
    time_set(kb)
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    d = home(kb)
    assert (d['state'], d['on_image']) == ('widgets', True)
    img, wp = kb.image(), rgb(WP_COLOUR)
    fill = blend(PANEL_RGB, wp, PANEL_OPA)
    assert near(img.getpixel((240, 140)), fill), (img.getpixel((240, 140)), fill)      # image.panel at 46 %
    assert near(img.getpixel((240, 132)), blend((255, 255, 255), fill, LINE_OPA))      # image.line, the rim
    for k, hue in enumerate(('blue', 'green', 'red')):
        assert img.getpixel((COL_X[k] + 16 + 4, 132 + 18 + 4)) == IMG_HUE[hue], k
        assert IMG_TEXT in colours_in(img, value_box(132, k)), k
    assert IMG_MUTED in colours_in(img, (16 + 16, 132 + 12, 16 + 120, 132 + 32))       # the label
    assert IMG_TEXT_2 in colours_in(img, (16, 100, 464, 120))                          # the date line
    check_golden(img, 'm80fw_home_wallpaper_strip')
    act(kb, '/t/default.cbor')
    assert_healthy(kb)


def test_the_idle_text_sits_where_home_idle_has_it(kb):
    """Over the reference's own wallpaper the text is white (image.text) and near-white (image.text-2): the bright ink
    of the chip, the clock and the date is where the design's home-idle has it (within a few px: the browser's
    fractional advances)."""
    theme_act(kb, '/t/wp.cbor')
    settle_image(kb, True)
    act(kb, '/t/default.cbor')
    wait_dock_hidden(kb)
    time_set(kb)
    kb.run_ms(400)
    img = np.asarray(kb.image().convert('RGB'), dtype=np.int32)
    ref = np.asarray(ref_image('graphite', 'home-idle'), dtype=np.int32)
    for region, tol in (((16, 16, 360, 40), 6), ((16, 140, 464, 276), 4), ((16, 288, 464, 308), 6)):
        x0, y0, x1, y1 = region
        boxes = []
        for a in (img, ref):
            m = (a[y0:y1, x0:x1] >= 200).all(axis=2)
            ys, xs = np.nonzero(m)
            assert len(xs), region
            boxes.append((x0 + xs.min(), y0 + ys.min(), x0 + xs.max() + 1, y0 + ys.max() + 1))
        assert all(abs(int(g) - int(w)) <= tol for g, w in zip(*boxes)), (region, boxes)


def test_no_selection_is_no_image_and_the_link_going_hides_it(kb):
    theme_act(kb, '/t/nowp.cbor')                          # no wallpaper: no image, theme tokens again
    settle_image(kb, False)
    act(kb, '/t/strip.cbor')
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    img = kb.image()
    assert img.getpixel((5, 5)) == theme_colors('graphite')['bg']
    check_all_filled_areas_are_tokens(img, 'graphite', 'home')
    theme_act(kb, '/t/wp.cbor')
    settle_image(kb, True)
    kb.run_ms(16_000)                                      # 15 s without a frame: no computer, no image
    img = kb.image()
    d = home(kb)                                           # (a frame: linked again from here)
    assert (d['state'], d['bg'], d['on_image']) == ('none', 'none', False), d
    assert img.getpixel((5, 5)) == theme_colors('graphite')['bg'] and img.getpixel((470, 470)) == \
        theme_colors('graphite')['bg']
    settle_image(kb, True)                                 # linked again: the wallpaper returns
    assert home(kb)['bg'] == 'wallpaper'
    act(kb, '/t/default.cbor')
    assert_healthy(kb)


def test_paper_over_the_wallpaper_keeps_the_on_image_set(kb):
    """The on-image set is fixed: paper's light tokens never reach text over an image (only the accent, on-accent, ok
    and the bar style come from the theme)."""
    theme_act(kb, '/t/wp_paper.cbor')
    settle_image(kb, True)
    act(kb, '/t/strip.cbor')
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    img, t = kb.image(), theme_colors('paper')
    assert IMG_TEXT in colours_in(img, (16, 16, 464, 94)) and t['text'] not in colours_in(img, (16, 16, 464, 94))
    assert img.getpixel((COL_X[0] + 16 + 4, 132 + 18 + 4)) == IMG_HUE['blue']
    assert t['ok'] in colours_in(img, (16, 100, 464, 120))
    theme_act(kb, '/t/wp.cbor')
    act(kb, '/t/default.cbor')
    assert_healthy(kb)
