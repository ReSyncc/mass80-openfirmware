"""The media widget in the emulator (docs/contracts/media/README.md "On the device: the media widget", "Acceptance
tests" firmware; design/components/keyboard/media-widget.md), built alone with the home seam's test hook
SET dbg.home {"widget": "media"} (with and without on_image) until home-fw merges, as the contract says:

* the forms: state_full.json with both files on the card (written by the test from images it builds) -> shown full,
  the cover drawn with rounded corners, background() naming the artwork; the same without the background file ->
  no_artwork; state_no_artwork.json -> the placeholder, no progress row; state_transport.json and _bare -> 188 high,
  the app's name or no head text; state_absent.json -> height 0; state_can.json -> previous and next in the disabled
  look, play or pause as usual; state_can_empty.json -> the transport-only form with all three disabled;
* against the design's reference renders (design/reference/png/keyboard/): with no image the whole panel of
  home-noart and home-media-disabled (graphite, paper); on an image (the hook's backdrop is black, the references'
  are artwork or a wallpaper) the opaque parts -- the accent button and the placeholder's note -- of home-media,
  home-media-noart, home-transport and home-media-limited;
* goldens of every look (tests/golden/m80fw_media_*.png, M80_UPDATE_GOLDEN=1 retakes them);
* the repaint budget: a second of playback flushes only the elapsed box (and a progress segment when the lit count
  changes); a playing change only the play/pause button; a new track in no_artwork only the head and progress row
  (416 x 120); a change of `can` only the buttons that changed; nothing at all while paused.

M80_MEDIA_SHOTS=<dir> also writes each look as a 960 x 960 PNG there (for review on a phone).
"""
import os

import numpy as np
import pytest
from PIL import Image

from m80fw_util import ROOT, FW, requires_fw, Mass80, hello, hold_lit, assert_healthy, check_golden, image_diff, \
    theme_colors, CONTROL
from test_m80fw_files import make_sd, discard_sd, upload
from test_m80fw_theme_seam import Flushes
from test_m80fw_media import (fixture, state, dbg, ui, show_widget, solid, m80i, rgb565, button_rect, PANEL_X,
                              PANEL_Y, PING)

pytestmark = requires_fw

REF = os.path.join(ROOT, 'design', 'reference', 'png', 'keyboard')
PANEL = (16, 132, 464, 352)                    # the large panel on screen (x0, y0, x1, y1)
PANEL_T = (16, 132, 464, 320)                  # transport only
HEAD_ROW = (32, 148, 448, 268)                 # the head and the progress row: 416 x 120
# The reference renders' data (design/reference/keyboard/screens.js D.media): 1:42 of 3:58, held still (rate 0)
REFDATA = {'title': 'Low Tide at Noon', 'artist': 'The Paper Lanterns', 'source': 'MUSIC', 'dur_ms': 238000,
           'pos_ms': 102000, 'rate': 0, 'playing': True}
G = theme_colors('graphite')
RED = (200, 30, 30)
SHOTS = os.environ.get('M80_MEDIA_SHOTS')


def ref_image(theme, name):
    return Image.open(os.path.join(REF, theme, name + '.png')).convert('RGB')


def shot(k, name):
    img = k.image().convert('RGB')
    if SHOTS:
        os.makedirs(SHOTS, exist_ok=True)
        img.resize((960, 960), Image.NEAREST).save(os.path.join(SHOTS, f'media-{name}.png'))
    return img


def ref_cover():
    """The reference's cover art (home-media, graphite), as the computer would send it: 84 x 84 RGB565."""
    c = np.asarray(ref_image('graphite', 'home-media').crop((32, 148, 116, 232)), dtype=np.uint32)
    return m80i(((c[..., 0] >> 3) << 11) | ((c[..., 1] >> 2) << 5) | (c[..., 2] >> 3), 84, 84)


@pytest.fixture(scope='module')
def kb(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('media-widget-sd')), {'/cache/media': None})
    k = Mass80(FW, sdcard=img).boot()
    try:
        hello(k)
        hold_lit(k)
        full = fixture('state_full.json')
        assert upload(k, f'/cache/media/{full["cover"].hex()}', ref_cover()) == {}
        assert upload(k, f'/cache/media/{full["bg"].hex()}', solid(480, 480, (30, 40, 60))) == {}
        k.red = bytes([0xA5]) * 32                         # a plain red cover, for its corners
        assert upload(k, f'/cache/media/{k.red.hex()}', solid(84, 84, RED)) == {}
        k.run_ms(11_000)                                   # the dock hides
        k.link_request(CONTROL, PING, {})
        yield k
    finally:
        discard_sd(k, img)


def look(k, payload, on_image=False, theme='graphite', settle_ms=700):
    """Apply a state and show the widget alone in that look; returns dbg.media_ui."""
    k.link_set('dbg.theme', {'id': theme})
    assert state(k, payload) == {}
    show_widget(k, on_image, settle_ms)
    return ui(k)


def px(img, x, y):
    return img.getpixel((x, y))


def close(a, b, tol=6):
    return all(abs(x - y) <= tol for x, y in zip(a, b))


def crop_diff(img, ref, box):
    return image_diff(img.crop(box), ref.crop(box))


def bbox_of(img, box, rgb, tol=10):
    """The bounding box (screen) of the pixels of colour rgb inside box, or None."""
    a = np.asarray(img.crop(box), dtype=np.int16)
    m = (np.abs(a - np.array(rgb, dtype=np.int16)).max(axis=2) <= tol)
    ys, xs = np.nonzero(m)
    if not len(xs):
        return None
    return box[0] + xs.min(), box[1] + ys.min(), box[0] + xs.max(), box[1] + ys.max()


# ------------------------------------------------------------------------------------------------ the forms
def test_full_with_both_files(kb):
    full = dict(fixture('state_full.json'), **REFDATA)
    u = look(kb, full, on_image=True)
    d = dbg(kb)
    assert (d['form'], d['shown'], d['cover_ok'], d['bg_ok']) == ('full', 'full', True, True)
    assert (u['built'], u['shown'], u['cover_image'], u['has_pos']) == (True, 'full', True, True)
    assert u['background'] == full['bg'].hex()              # Home's background: the artwork
    assert (u['elapsed'], u['total'], u['lit'], u['pp']) == ('1:42', '3:58', 10, 'pause')
    img = shot(kb, 'full-on-image')
    check_golden(img, 'm80fw_media_full_img')
    # the cover drawn with rounded corners: a plain red cover is red inside, not in its corners
    assert state(kb, dict(full, track=2, cover=kb.red)) == {}
    kb.run_ms(700)
    assert ui(kb)['cover_image']
    img = kb.image().convert('RGB')
    x0, y0 = PANEL_X + 16, PANEL_Y + 16
    for x, y in ((42, 42), (42, 0), (0, 42), (83, 42), (42, 83), (5, 5), (78, 78)):
        assert close(px(img, x0 + x, y0 + y), RED, 8), (x, y, px(img, x0 + x, y0 + y))
    for x, y in ((0, 0), (83, 0), (0, 83), (83, 83), (1, 1)):
        assert not close(px(img, x0 + x, y0 + y), RED, 60), (x, y, px(img, x0 + x, y0 + y))
    # the same without the background file on the card: no_artwork, the placeholder, no artwork background
    assert state(kb, dict(full, track=3, bg=bytes([0x5B]) * 32)) == {}
    kb.run_ms(700)
    d, u = dbg(kb), ui(kb)
    assert (d['form'], d['shown'], d['cover_ok'], d['bg_ok']) == ('full', 'no_artwork', True, False)
    assert (u['shown'], u['cover_image'], u['background']) == ('no_artwork', False, None)
    assert_healthy(kb)


def test_no_artwork_has_the_placeholder_and_no_progress_row(kb):
    u = look(kb, fixture('state_no_artwork.json'))
    assert (u['shown'], u['cover_image'], u['has_pos'], u['background']) == ('no_artwork', False, False, None)
    assert (u['title'], u['artist'], u['source']) == ('Night radio – live', 'Radio Café', 'CHROME')
    img = kb.image().convert('RGB')
    for x in range(40, 440, 25):                           # the progress row is the bare panel
        assert px(img, x, PANEL_Y + 126) == G['surface'], x
    note = bbox_of(img, (32, 148, 116, 232), G['hue-pink'])
    assert note and 52 <= note[0] and note[2] <= 96         # the note, centred on the tile
    # the reference's data in this form: the whole panel against home-noart
    look(kb, dict(fixture('state_no_artwork.json'), **REFDATA))
    img = shot(kb, 'no-artwork')
    check_golden(img, 'm80fw_media_noart')
    mean, frac = crop_diff(img, ref_image('graphite', 'home-noart'), PANEL)
    assert mean <= 3.5 and frac <= 0.04, (mean, frac)
    mean, frac = crop_diff(img, ref_image('graphite', 'home-noart'), (84, 280, 396, 336))   # the transport row
    assert mean <= 1.5, mean
    # on an image (the wallpaper's look): the accent button and the note where home-media-noart has them
    look(kb, dict(fixture('state_no_artwork.json'), **REFDATA), on_image=True)
    img = shot(kb, 'no-artwork-on-image')
    check_golden(img, 'm80fw_media_noart_img')
    ref = ref_image('graphite', 'home-media-noart')
    for rgb in (G['accent'], (0xFF, 0x75, 0xB5)):            # accent, image.hue-pink
        a, b = bbox_of(img, PANEL, rgb), bbox_of(ref, PANEL, rgb)
        assert a and b and all(abs(p - q) <= 2 for p, q in zip(a, b)), (rgb, a, b)
    assert_healthy(kb)


def test_transport_only_is_188_high(kb):
    for name, app in (('state_transport.json', 'Spotify'), ('state_transport_bare.json', '')):
        u = look(kb, fixture(name))
        assert (u['shown'], u['app'], u['has_pos'], u['cover_image']) == ('transport', app, False, False)
        img = kb.image().convert('RGB')
        assert px(img, 240, PANEL_Y + 186) == G['surface']    # inside the 188 px panel ...
        assert px(img, 240, PANEL_Y + 190) == G['bg']         # ... and not below it
        if not app:
            assert all(px(img, x, PANEL_Y + 58) == G['surface'] for x in range(132, 440, 4))   # no head text
        shot(kb, 'transport' if app else 'transport-bare')
    check_golden(kb.image().convert('RGB'), 'm80fw_media_transport_bare')
    # on a wallpaper (home-transport, the app's name "Music"): the button row at y 248 as the reference has it
    look(kb, dict(fixture('state_transport.json'), app='Music', playing=True), on_image=True)
    img = shot(kb, 'transport-on-image')
    check_golden(img, 'm80fw_media_transport_img')
    ref = ref_image('graphite', 'home-transport')
    for rgb in (G['accent'], (0xFF, 0x75, 0xB5)):
        a, b = bbox_of(img, PANEL_T, rgb), bbox_of(ref, PANEL_T, rgb)
        assert a and b and all(abs(p - q) <= 2 for p, q in zip(a, b)), (rgb, a, b)
    assert_healthy(kb)


def test_absent_has_no_panel(kb):
    look(kb, fixture('state_transport.json'))
    assert ui(kb)['built']
    u = look(kb, fixture('state_absent.json'))
    assert not u['built']
    img = kb.image().convert('RGB')
    assert all(px(img, x, y) == G['bg'] for x in (20, 240, 460) for y in (135, 240, 350))
    assert_healthy(kb)


def test_disabled_buttons_look(kb):
    # state_can.json: previous and next disabled (fill and rim kept, the glyph in off), play or pause as usual
    u = look(kb, fixture('state_can.json'))
    assert (u['enabled'], dbg(kb)['can']) == (['play_pause'], ['play_pause'])
    img = kb.image().convert('RGB')
    for name in ('previous', 'next'):
        x0, y0, x1, y1 = button_rect(name)
        assert bbox_of(img, (x0, y0, x1, y1), G['off'], 4)               # the glyph in off
        assert not bbox_of(img, (x0, y0, x1, y1), G['text'], 4)          # not in text
        assert px(img, x0 + 8, (y0 + y1) // 2) == G['surface-2']         # the fill kept
    x0, y0, x1, y1 = button_rect('play_pause')
    assert px(img, x0 + 8, (y0 + y1) // 2) == G['accent']
    # state_can_empty.json: transport only, all three disabled: play or pause loses the accent
    u = look(kb, fixture('state_can_empty.json'))
    assert (u['shown'], u['enabled']) == ('transport', [])
    img = kb.image().convert('RGB')
    for name in ('previous', 'play_pause', 'next'):
        x0, y0, x1, y1 = button_rect(name, 'transport')
        assert px(img, x0 + 8, (y0 + y1) // 2) == G['surface-2'], name
        assert bbox_of(img, (x0, y0, x1, y1), G['off'], 4), name
    shot(kb, 'transport-all-disabled')
    check_golden(img, 'm80fw_media_can_empty')
    # home-media-disabled (no artwork, no wallpaper, all three disabled, paused): the whole panel, graphite and paper
    for theme in ('graphite', 'paper'):
        look(kb, dict(dict(fixture('state_no_artwork.json'), **REFDATA), can=[], playing=False), theme=theme,
             settle_ms=900)
        img = shot(kb, f'disabled-{theme}')
        check_golden(img, f'm80fw_media_disabled_{theme}')
        mean, frac = crop_diff(img, ref_image(theme, 'home-media-disabled'), PANEL)
        assert mean <= 3.5 and frac <= 0.04, (theme, mean, frac)
        mean, frac = crop_diff(img, ref_image(theme, 'home-media-disabled'), (84, 280, 396, 336))
        assert mean <= 1.5, (theme, mean)
    # home-media-limited (full on the artwork, a player that cannot skip): play or pause keeps its accent where the
    # reference has it, previous and next in image.track
    look(kb, dict(dict(fixture('state_full.json'), **REFDATA), can=['play_pause']), on_image=True)
    img = shot(kb, 'limited-on-image')
    check_golden(img, 'm80fw_media_limited_img')
    a, b = bbox_of(img, PANEL, G['accent']), bbox_of(ref_image('graphite', 'home-media-limited'), PANEL, G['accent'])
    assert a and b and all(abs(p - q) <= 2 for p, q in zip(a, b)), (a, b)
    look(kb, fixture('state_absent.json'))
    assert_healthy(kb)


def test_full_on_image_against_home_media(kb):
    look(kb, dict(fixture('state_full.json'), **REFDATA), on_image=True)
    img = kb.image().convert('RGB')
    ref = ref_image('graphite', 'home-media')
    a, b = bbox_of(img, PANEL, G['accent']), bbox_of(ref, PANEL, G['accent'])
    assert a and b and all(abs(p - q) <= 2 for p, q in zip(a, b)), (a, b)
    # the cover: the reference's own pixels where it has them (16 points inside the rounded corners)
    pts = [(x, y) for x in (40, 60, 80, 100) for y in (160, 180, 200, 220)]
    bad = [(p, px(img, *p), px(ref, *p)) for p in pts if not close(px(img, *p), px(ref, *p), 10)]
    assert not bad, bad
    assert_healthy(kb)


def test_long_texts_are_cut_with_dots(kb):
    u = look(kb, dict(fixture('state_longest.json'), rate=0))
    assert u['title'].endswith('...') and u['title'].startswith('TTTT') and len(u['title']) < 60
    assert u['artist'].endswith('...') and u['source'] == 'S' * 24     # (24 mono letters fit in 316 px)
    assert (u['total'], u['elapsed']) == ('99:59:59', '99:59:59')
    img = shot(kb, 'longest')
    # nothing drawn past the head's 316 px (x 132 to 448)
    a = np.asarray(img.crop((449, 160, 458, 232)).convert('RGB'))   # (clear of the panel's corner and rim)
    assert (a == np.array(G['surface'], dtype=np.uint8)).all()
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ repaint budget
def inside(r, box):
    """A flush inside box (x0, y0, x1, y1): the emulator's flushes of an area end 1 px past it on the right and at the
    bottom (as tests/test_m80fw_home.py allows for Home's own boxes)."""
    _, x, y, w, h = r
    return box[0] <= x and box[1] <= y and x + w <= box[2] + 1 and y + h <= box[3] + 1


def test_repaint_one_second_of_playback(kb):
    look(kb, dict(fixture('state_no_artwork.json'), **dict(REFDATA, pos_ms=101500, rate=1000)))
    kb.run_ms(1500)
    u = ui(kb)
    tw = u['tw']
    elapsed = (32, 248, 32 + tw, 268)
    bar = (32 + tw + 12, 254, 32 + tw + 12 + u['bar_w'], 262)
    lit = u['lit']
    with Flushes(kb) as fl:
        kb.run_ms(1000)
    assert fl.rects and all(inside(r, elapsed) for r in fl.rects), fl.rects
    # until the lit count changes (about every 10 s at 3:58): the elapsed box each second, one segment once
    seen_segment = False
    for _ in range(12):
        with Flushes(kb) as fl:
            kb.run_ms(1000)
        kb.link_request(CONTROL, PING, {})
        assert all(inside(r, elapsed) or (inside(r, bar) and r[3] <= 15) for r in fl.rects), fl.rects
        seen_segment |= any(inside(r, bar) for r in fl.rects)
    assert seen_segment and ui(kb)['lit'] > lit
    assert_healthy(kb)


def test_repaint_solid_bar(kb):
    """slate's bar style is solid (bar.md): a second of playback repaints the elapsed box and the span between the fill's
    old and new end (plus the bar's height for the rounded end), nothing else."""
    look(kb, dict(fixture('state_no_artwork.json'), **dict(REFDATA, pos_ms=101500, rate=1000)), theme='slate',
         settle_ms=900)
    kb.run_ms(1500)
    u = ui(kb)
    tw = u['tw']
    elapsed = (32, 248, 32 + tw, 268)
    bar = (32 + tw + 12, 254, 32 + tw + 12 + u['bar_w'], 262)
    fill = u['fill']
    with Flushes(kb) as fl:
        kb.run_ms(3000)
    assert ui(kb)['fill'] > fill
    assert fl.rects and all(inside(r, elapsed) or (inside(r, bar) and r[3] <= 2 * 8 + 4 + 1) for r in fl.rects), \
        fl.rects
    assert any(inside(r, bar) for r in fl.rects)
    kb.link_set('dbg.theme', {'id': 'graphite'})
    kb.run_ms(600)
    look(kb, fixture('state_absent.json'))
    assert_healthy(kb)


def test_repaint_playing_change_and_pause(kb):
    paused = dict(fixture('state_no_artwork.json'), **dict(REFDATA, playing=False))
    look(kb, paused)
    with Flushes(kb) as fl:                                # paused: nothing at all
        kb.run_ms(3000)
    assert fl.rects == []
    pp = button_rect('play_pause')
    with Flushes(kb) as fl:                                # playing changes (still held at 1:42): the button only
        assert state(kb, dict(paused, playing=True)) == {}
        kb.run_ms(700)
    assert ui(kb)['pp'] == 'pause'
    assert fl.rects and all(inside(r, pp) for r in fl.rects), fl.rects
    assert_healthy(kb)


def test_repaint_new_track_in_no_artwork(kb):
    a = dict(fixture('state_no_artwork.json'), **REFDATA)
    look(kb, a)
    b = dict(a, track=a['track'] + 1, title='Another Song', artist='Somebody Else', source='SPOTIFY', dur_ms=300000,
             pos_ms=5000)
    gen = ui(kb)['gen']
    with Flushes(kb) as fl:
        assert state(kb, b) == {}
        kb.run_ms(700)
    u = ui(kb)
    assert (u['title'], u['total'], u['elapsed'], u['gen'], u['builds']) == \
        ('Another Song', '5:00', '0:05', gen, ui(kb)['builds'])
    assert fl.rects and all(inside(r, HEAD_ROW) for r in fl.rects), fl.rects
    assert_healthy(kb)


def test_repaint_can_change(kb):
    a = dict(fixture('state_no_artwork.json'), **REFDATA)
    look(kb, a)
    prev, nxt = button_rect('previous'), button_rect('next')
    with Flushes(kb) as fl:
        assert state(kb, dict(a, can=['play_pause'])) == {}
        kb.run_ms(700)
    assert ui(kb)['enabled'] == ['play_pause']
    assert fl.rects and all(inside(r, prev) or inside(r, nxt) for r in fl.rects), fl.rects
    assert any(inside(r, prev) for r in fl.rects) and any(inside(r, nxt) for r in fl.rects)
    with Flushes(kb) as fl:                                # the same `can` again: nothing
        assert state(kb, dict(a, can=['play_pause'])) == {}
        kb.run_ms(700)
    assert fl.rects == []
    look(kb, fixture('state_absent.json'))
    assert_healthy(kb)


def test_theme_change_restyles_the_widget(kb):
    """A theme change is the theme seam's one repaint; the widget follows it (paper's surface, its radius set)."""
    look(kb, dict(fixture('state_no_artwork.json'), **REFDATA))
    look(kb, dict(fixture('state_no_artwork.json'), **REFDATA), theme='paper', settle_ms=900)
    P = theme_colors('paper')
    img = kb.image().convert('RGB')
    assert px(img, 240, PANEL_Y + 126) == P['surface']
    x0, y0, x1, y1 = button_rect('previous')
    assert px(img, x0 + 8, (y0 + y1) // 2) == P['surface-2']
    kb.link_set('dbg.theme', {'id': 'graphite'})
    kb.run_ms(600)
    look(kb, fixture('state_absent.json'))
    assert_healthy(kb)
