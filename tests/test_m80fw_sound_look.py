"""The sound entry point, panel and level bar as drawn in the emulator (docs/contracts/sound/README.md "Acceptance
tests" firmware; design/components/keyboard/sound-entry.md, sound-panel.md, level-bar.md), on Home itself (home-fw's
corner seam H3) and in dbg.sound's frame:

* against the design's reference renders (design/reference/png/keyboard/): with no image the panel's output block and
  microphone row of sound-panel-rows (graphite, slate, paper) and sound-panel-fixed, the level bar's box of level-bar;
  the entry point's glyphs where home-sound-idle has them;
* every look's golden (tests/golden/m80fw_sound_*.png, M80_UPDATE_GOLDEN=1 retakes them): home-sound-idle,
  home-sound-widgets (with the media widget, over its artwork), sound-panel (over a wallpaper), sound-panel-muted (over
  artwork), sound-panel-fixed, sound-panel-rows (the test build's further row: 272 high), level-bar; dbg.sound's frame
  on an image;
* every filled area a theme token without an image (the seam's audit), the on-image set over one;
* the repaint budget: a drag step repaints only the band's changed parts and the value box; the echo of a mute the
  mute button, the band, the value and the entry point's box; a mute from elsewhere with the panel closed the speaker's
  box only; the microphone glyph its 20 x 20; the level bar's box.

M80_SOUND_SHOTS=<dir> also writes each look as a 960 x 960 PNG there (for review on a phone).
"""
import os

import numpy as np
import pytest
from PIL import Image

from m80fw_util import ROOT, FW, requires_fw, Mass80, hold_lit, assert_healthy, check_golden, image_diff, \
    theme_colors
from test_m80fw_files import make_sd, discard_sd, upload
from test_m80fw_theme_seam import Flushes, flat_colors
from test_m80fw_theme_fw import builtin, section
from test_m80fw_home import hello, home, time_set, wait_dock_hidden
from test_m80fw_media import fixture as media_fixture, m80i, rgb565
from test_m80fw_sound import (FULL, vec, state, dbg, sound_requests, answer, open_panel, close_panel, band_x, ink_box,
                              count, TARGET, BAND_Y, MUTE_BTN, PILL, CHAN)

pytestmark = requires_fw

REF = os.path.join(ROOT, 'design', 'reference', 'png', 'keyboard')
TEST_FW = os.path.join(ROOT, 'firmware', 'build-test', 'm80fw.bin')
SHOTS = os.environ.get('M80_SOUND_SHOTS')
G = theme_colors('graphite')
W = H = 480
PANEL = (16, 132, 464, 332)                      # the panel's body, two rows
OUTPUT = (16, 132, 464, 260)                     # its output block
MIC_ROW = (16, 261, 464, 332)                    # the microphone row
ENTRY = (384, 10, 464, 66)                       # the corner (the target and its clear gap)
LEVEL = (16, 408, 464, 464)                      # the level bar's box
BAND = (100, 188, 448, 244)                      # the slider band (screen, x1 / y1 excluded)
VALUE = (376, 148, 448, 184)                     # the value box
MUTE = (32, 188, 88, 244)                        # the mute button
SPEAKER = (420, 16, 464, 60)                     # the entry point's open box
MIC_GLYPH = (392, 28, 412, 48)                   # the entry point's microphone glyph
REFDATA = dict(FULL, name='Studio Display', vol=62)   # the references' story (screens.js): Studio Display at 62 %
WP = bytes([0xB3]) * 32


def ref_image(theme, name):
    return Image.open(os.path.join(REF, theme, name + '.png')).convert('RGB')


def shot(k, name):
    img = k.image().convert('RGB')
    if SHOTS:
        os.makedirs(SHOTS, exist_ok=True)
        img.resize((960, 960), Image.NEAREST).save(os.path.join(SHOTS, f'{name}.png'))
    return img


def dusk():
    """A 480 x 480 wallpaper like the references' dusk: a vertical gradient from deep blue-purple to plum with a darker
    band of hills at the bottom (RGB565)."""
    y = np.linspace(0, 1, H)[:, None]
    x = np.linspace(0, 1, W)[None, :]
    r = 30 + 140 * y ** 1.4
    g = 22 + 40 * y
    b = 70 + 30 * (1 - y)
    hills = y > 0.62 + 0.06 * np.sin(x * 7.0)
    r = np.where(hills, r * 0.45, r) + 0 * x
    g = np.where(hills, g * 0.45, g) + 0 * x
    b = np.where(hills, b * 0.55, b) + 0 * x
    words = ((r.astype(np.uint32) >> 3) << 11) | ((g.astype(np.uint32) >> 2) << 5) | (b.astype(np.uint32) >> 3)
    return m80i(words, W, H)


def artwork():
    """A 480 x 480 blurred artwork like home-media's: soft red, yellow and blue blobs (RGB565)."""
    yy, xx = np.mgrid[0:H, 0:W].astype(float)
    img = np.zeros((H, W, 3)) + np.array([40, 30, 45])
    for (cx, cy, s, c) in ((140, 120, 160, (190, 50, 45)), (360, 160, 150, (150, 40, 60)),
                           (240, 420, 140, (190, 160, 40)), (60, 380, 120, (30, 50, 120)),
                           (420, 400, 110, (40, 90, 140))):
        w = np.exp(-((xx - cx) ** 2 + (yy - cy) ** 2) / (2 * s * s))[..., None]
        img = img * (1 - 0.8 * w) + np.array(c) * 0.8 * w
    img = img.clip(0, 255).astype(np.uint32)
    return m80i(((img[..., 0] >> 3) << 11) | ((img[..., 1] >> 2) << 5) | (img[..., 2] >> 3), W, H)


def cover():
    """The reference's cover art (home-media, graphite): 84 x 84 RGB565."""
    c = np.asarray(ref_image('graphite', 'home-media').crop((32, 148, 116, 232)), dtype=np.uint32)
    return m80i(((c[..., 0] >> 3) << 11) | ((c[..., 1] >> 2) << 5) | (c[..., 2] >> 3), 84, 84)


@pytest.fixture(scope='module')
def card(tmp_path_factory):
    files = {f'/cache/wallpapers/{WP.hex()}': dusk(),
             '/t/wp.cbor': section(builtin('graphite'), wp=[WP], wp_rotate_s=3600),
             '/t/nowp.cbor': section(builtin('graphite')),
             '/cache/media': None}
    img = make_sd(str(tmp_path_factory.mktemp('sound-look-sd')), files)
    yield img
    discard_sd(None, img)


def theme_act(kb, path):
    assert kb.link_set('dbg.theme_act', {'source': 'cache', 'path': path}) == {}
    kb.run_ms(1500)


def machine(card, fw=FW):
    kb = Mass80(fw, sdcard=card).boot()
    hello(kb)
    hold_lit(kb)
    time_set(kb)
    kb.run_ms(300)
    return kb


@pytest.fixture(scope='module')
def kb(card):
    k = machine(card)
    full = media_fixture('state_full.json')
    assert upload(k, f'/cache/media/{full["cover"].hex()}', cover()) == {}
    assert upload(k, f'/cache/media/{full["bg"].hex()}', artwork()) == {}
    wait_dock_hidden(k)
    yield k
    if k.m.sdcard is not None:
        k.m.sdcard.f.close()


def media_on(kb, on=True):
    """The media widget (media-fw, channel 8) with the reference's track and its artwork, or gone."""
    full = media_fixture('state_full.json')
    p = dict(full, title='Low Tide at Noon', artist='The Paper Lanterns', source='MUSIC', dur_ms=238000,
             pos_ms=102000, rate=0, playing=True) if on else {'form': 'absent'}
    assert kb.link_request(8, 1, p) == {}
    kb.run_ms(1500)


def fresh(kb, payload=REFDATA, theme='/t/nowp.cbor'):
    """The state discarded (a HELLO closes the panel), the theme and its wallpaper, then this STATE; the chrome hidden."""
    hello(kb)
    hold_lit(kb)
    time_set(kb)
    kb.link_set('dbg.screen', 'home')
    theme_act(kb, theme)
    sound_requests(kb)
    if payload is not None:
        assert state(kb, payload, settle=500) == {}
    if not kb.link_get('dbg.power')['chrome_hidden']:
        wait_dock_hidden(kb)


def check_all_filled_areas_are_tokens(img, theme_id, what, min_flat=0.70):
    """The seam's audit (test_m80fw_theme_seam.py): every filled area of the frame is one of the theme's token colours.
    (Its own check also wants 78 % of Home flat; the panel's segments, thumb and glyphs, and the page indicator that a
    touch brings back, leave less: the stray colours are the point, the share only proves the check saw the frame.)"""
    tokens = {(r << 16) | (g << 8) | b for r, g, b in theme_colors(theme_id).values()}
    flats = flat_colors(img)
    stray = {f'#{v:06x}': n for v, n in flats.items() if v not in tokens}
    assert not stray, f'{theme_id}/{what}: filled areas in colours that are not {theme_id} tokens: {stray}'
    assert sum(flats.values()) > min_flat * W * H


def crop_diff(img, ref, box):
    return image_diff(img.crop(box), ref.crop(box))


# ------------------------------------------------------------------------------------------------ Home's entry point
def test_home_sound_idle(kb):
    """Idle, the microphone in use (home-sound-idle): the speaker at 428, 24 and the microphone at 392, 28 where the
    reference has them; without an image every filled area a token; over the wallpaper the on-image set."""
    fresh(kb, dict(REFDATA, mic_use=True))
    img = shot(kb, 'home-sound-idle')
    check_golden(img, 'm80fw_sound_home_idle')
    check_all_filled_areas_are_tokens(img, 'graphite', 'home')
    ref = ref_image('graphite', 'home-sound-idle')
    a, b = ink_box(img, ENTRY, (0xFF, 0x9A, 0x39)), ink_box(ref, ENTRY, (0xFF, 0x9A, 0x39))   # (ref: image.hue-orange)
    a = ink_box(img, ENTRY, G['warn'])
    assert a and b and all(abs(p - q) <= 2 for p, q in zip(a, b)), (a, b)
    # over the wallpaper: the speaker in image.text, the microphone in image.hue-orange
    fresh(kb, dict(REFDATA, mic_use=True), theme='/t/wp.cbor')
    assert home(kb)['on_image']
    img = shot(kb, 'home-sound-idle-wallpaper')
    check_golden(img, 'm80fw_sound_home_idle_wp')
    spk_img, spk_ref = ink_box(img, ENTRY, (255, 255, 255)), ink_box(ref, ENTRY, (255, 255, 255))
    assert spk_img and spk_ref and all(abs(p - q) <= 2 for p, q in zip(spk_img, spk_ref)), (spk_img, spk_ref)
    mic = ink_box(img, ENTRY, (0xFF, 0x9A, 0x39), tol=12)
    assert mic and all(abs(p - q) <= 2 for p, q in zip(mic, b)), (mic, b)
    assert_healthy(kb)


def test_home_sound_widgets(kb):
    """With the media widget over its artwork, the output muted, the microphone not in use (home-sound-widgets):
    volx in image.muted at the same place, no microphone glyph."""
    fresh(kb, dict(REFDATA, muted=True))
    media_on(kb)
    h = home(kb)
    assert h['state'] == 'widgets' and h['bg'] == 'artwork' and h['corner']['visible'], h
    img = shot(kb, 'home-sound-widgets')
    check_golden(img, 'm80fw_sound_home_widgets')
    ref = ref_image('graphite', 'home-sound-widgets')
    a, b = ink_box(img, SPEAKER, (0xC6, 0xC7, 0xCE), tol=6), ink_box(ref, SPEAKER, (0xC6, 0xC7, 0xCE), tol=6)
    assert a and b and all(abs(p - q) <= 2 for p, q in zip(a, b)), (a, b)
    assert ink_box(img, MIC_GLYPH, (0xC6, 0xC7, 0xCE), tol=6) is None
    # the microphone in use and the output on, the media widget still there: both glyphs, image.text and hue-orange
    assert state(kb, dict(REFDATA, mic_use=True), settle=500) == {}
    img = shot(kb, 'home-sound-widgets-mic')
    assert ink_box(img, MIC_GLYPH, (0xFF, 0x9A, 0x39), tol=12) and count(img, SPEAKER, (255, 255, 255), tol=4) > 40
    assert [w['kind'] for w in home(kb)['widgets']] == ['media']
    media_on(kb, False)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ the panel
def test_sound_panel_without_an_image_against_the_reference(kb):
    """The output block and the microphone row (not in use) of sound-panel-rows, graphite: the same layout; every
    filled area a token."""
    fresh(kb)
    open_panel(kb)
    kb.run_ms(300)
    img = shot(kb, 'sound-panel-no-image')
    check_golden(img, 'm80fw_sound_panel_noimg')
    check_all_filled_areas_are_tokens(img, 'graphite', 'home')
    ref = ref_image('graphite', 'sound-panel-rows')
    for box in (OUTPUT, MIC_ROW):
        mean, frac = crop_diff(img, ref, box)
        assert mean <= 4.5 and frac <= 0.06, (box, mean, frac)
    for box in (MUTE, (32, 276, 72, 316), (378, 276, 448, 316)):   # the mute button, the tile, the pill
        mean, frac = crop_diff(img, ref, box)
        assert mean <= 4.5, (box, mean, frac)
    # "100%" fits its box whole: the percent sign's ink reaches the right edge
    assert state(kb, dict(REFDATA, vol=100), settle=400) == {}
    pct = ink_box(kb.image(), VALUE, G['text'])
    assert pct and pct[2] >= 440 and pct[0] >= VALUE[0], pct
    shot(kb, 'sound-panel-100')
    close_panel(kb)
    assert_healthy(kb)


@pytest.mark.parametrize('theme', ['slate', 'paper'])
def test_sound_panel_in_other_themes(kb, theme):
    """The theme changed while the panel is open: it stays open and follows (everything is drawn from the theme)."""
    fresh(kb)
    open_panel(kb)
    try:
        kb.link_set('dbg.theme', {'id': theme})
        kb.run_ms(800)
        assert home(kb)['corner']['panel']
        img = shot(kb, f'sound-panel-{theme}')
        check_golden(img, f'm80fw_sound_panel_{theme}')
        check_all_filled_areas_are_tokens(img, theme, 'home')
        ref = ref_image(theme, 'sound-panel-rows')
        for box in (OUTPUT, MIC_ROW):
            mean, frac = crop_diff(img, ref, box)
            assert mean <= 5.5 and frac <= 0.07, (theme, box, mean, frac)
        close_panel(kb)
    finally:
        kb.link_set('dbg.theme', {'id': 'graphite'})
        kb.run_ms(800)
    assert_healthy(kb)


def test_sound_panel_fixed(kb):
    """An HDMI output with no volume control (mute supported), the microphone muted and not in use: the line in place
    of the slider, "—" as the value, the reference's sound-panel-fixed."""
    fresh(kb, {'on': True, 'hud': True, 'name': 'HDMI Display', 'muted': False, 'mic': True, 'mic_muted': True,
               'mic_use': False})
    open_panel(kb)
    kb.run_ms(300)
    img = shot(kb, 'sound-panel-fixed')
    check_golden(img, 'm80fw_sound_panel_fixed')
    check_all_filled_areas_are_tokens(img, 'graphite', 'home')
    ref = ref_image('graphite', 'sound-panel-fixed')
    for box in (OUTPUT, MIC_ROW):
        mean, frac = crop_diff(img, ref, box)
        assert mean <= 4.5 and frac <= 0.06, (box, mean, frac)
    assert ink_box(img, BAND, G['accent']) is None
    close_panel(kb)
    assert_healthy(kb)


def test_sound_panel_over_the_wallpaper(kb):
    """sound-panel: over the wallpaper, the microphone in use; the on-image set (image.panel at 46 %, image.control
    tiles, image.text values, accent segments, image.hue-orange for the microphone in use)."""
    fresh(kb, dict(REFDATA, mic_use=True), theme='/t/wp.cbor')
    open_panel(kb)
    kb.run_ms(300)
    img = shot(kb, 'sound-panel')
    check_golden(img, 'm80fw_sound_panel_wp')
    ref = ref_image('graphite', 'sound-panel')
    for rgb in (G['accent'], (0xFF, 0x9A, 0x39)):
        a, b = ink_box(img, PANEL, rgb, tol=6), ink_box(ref, PANEL, rgb, tol=6)
        assert a and b and all(abs(p - q) <= 3 for p, q in zip(a, b)), (rgb, a, b)
    assert count(img, VALUE, (255, 255, 255), tol=4) > 60           # 62% in image.text
    close_panel(kb)
    assert_healthy(kb)


def test_sound_panel_muted_over_artwork(kb):
    """sound-panel-muted: over the artwork the media widget asks for (kept while the panel is open), the output and
    the microphone muted, the microphone in use: MUTED, volx, the lit segments in image.muted, UNMUTE."""
    fresh(kb, dict(REFDATA, muted=True, mic_muted=True, mic_use=True))
    media_on(kb)
    open_panel(kb)
    kb.run_ms(300)
    h = home(kb)
    assert h['bg'] == 'artwork' and h['widgets'] == [] and h['corner']['panel'], h
    img = shot(kb, 'sound-panel-muted')
    check_golden(img, 'm80fw_sound_panel_muted')
    assert ink_box(img, BAND, G['accent']) is None
    assert count(img, (100, 206, 312, 226), (0xC6, 0xC7, 0xCE), tol=4) > 1000     # lit in image.muted
    close_panel(kb)
    media_on(kb, False)
    assert_healthy(kb)


def test_more_panel_states(kb):
    """No microphone; the longest state (every key, a 64-byte name); a name cut with "..."; the in-use fact unknown;
    the pressed mute button and pill; the open box while pressed."""
    fresh(kb, vec('sound_state_no_mic_req'))
    open_panel(kb)
    kb.run_ms(300)
    img = shot(kb, 'sound-panel-no-mic')
    assert count(img, (360, 268, 448, 324), G['surface-2']) < 10      # no pill
    for name, p in (('sound-panel-longest', vec('sound_state_longest_req')),
                    ('sound-panel-long-name', dict(REFDATA, name='A Rather Long Output Device Name That Never Ends')),
                    ('sound-panel-use-unknown', vec('sound_state_use_unknown_req')),
                    ('sound-panel-mic-muted', dict(REFDATA, mic_muted=True, mic_use=False))):
        assert state(kb, p, settle=400) == {}
        shot(kb, name)
    check_golden(kb.image().convert('RGB'), 'm80fw_sound_panel_mic_muted')
    assert state(kb, REFDATA, settle=400) == {}
    for name, xy in (('sound-panel-pressed-mute', MUTE_BTN), ('sound-panel-pressed-pill', PILL),
                     ('sound-panel-pressed-entry', TARGET)):
        kb.touch_down(*xy)
        try:
            kb.run_ms(150)
            img = shot(kb, name)
            box = {'sound-panel-pressed-mute': MUTE, 'sound-panel-pressed-pill': (378, 276, 448, 316),
                   'sound-panel-pressed-entry': SPEAKER}[name]
            assert count(img, box, G['raise']) > 600, name
        finally:
            if xy != TARGET:
                kb.touch_down(240, 300)                                 # slide off: a press lost, no tap
                kb.run_ms(60)
            kb.touch_up()                                               # (on the target: a tap, the panel closes)
            kb.run_ms(400)
    assert not sound_requests(kb) and not home(kb)['corner']['panel']   # nothing asked
    assert_healthy(kb)


def test_dbg_sound_frame_on_an_image(kb):
    """SET dbg.sound: the entry point and the panel alone, on a black backdrop with the on-image look."""
    fresh(kb, dict(REFDATA, mic_use=True))
    assert kb.link_set('dbg.sound', {'entry': True, 'panel': True, 'on_image': True}) == {}
    kb.run_ms(500)
    d = dbg(kb)
    img = shot(kb, 'dbg-frame-on-image')
    if not (d['panel'] and d['entry'] == 'volu' and img.getpixel((240, 100)) == (0, 0, 0)):
        kb.link_set('dbg.sound', {'entry': False, 'panel': False})
        pytest.fail(f'the frame: {d}')
    assert count(img, SPEAKER, (24, 28, 24), tol=2) > 1000             # image.control (13 % white) over black, RGB565
    try:
        kb.tap(*TARGET)                                                 # its target toggles its panel
        kb.run_ms(400)
        assert not dbg(kb)['panel']
    finally:
        assert kb.link_set('dbg.sound', {'entry': False, 'panel': False}) == {}
    kb.run_ms(400)
    assert not dbg(kb)['panel'] and kb.image().getpixel((240, 100)) != (0, 0, 0)
    assert_healthy(kb)
    check_golden(img, 'm80fw_sound_dbg_img')                           # (last: a new golden skips the test)


# ------------------------------------------------------------------------------------------------ the level bar
def test_level_bar_against_the_reference(kb):
    fresh(kb, dict(REFDATA, vol=60))
    kb.link_set('dbg.screen', 'stats')
    kb.run_ms(800)
    assert state(kb, dict(REFDATA, vol=62), settle=200) == {}
    assert dbg(kb)['level_bar'] == '62%'
    img = shot(kb, 'level-bar')
    check_golden(img, 'm80fw_sound_level_bar', max_frac=0.01)
    ref = ref_image('graphite', 'level-bar')
    mean, frac = crop_diff(img, ref, LEVEL)
    assert mean <= 5 and frac <= 0.07, (mean, frac)
    check_all_filled_areas_are_tokens(img, 'graphite', 'stats')
    kb.run_ms(2300)
    assert state(kb, dict(REFDATA, vol=62, muted=True), settle=200) == {}
    shot(kb, 'level-bar-muted')
    kb.run_ms(2300)
    assert state(kb, {'on': True, 'hud': True, 'name': 'HDMI', 'muted': False}, settle=200) == {}
    assert state(kb, {'on': True, 'hud': True, 'name': 'HDMI', 'muted': True}, settle=200) == {}
    assert dbg(kb)['level_bar'] == 'MUTED'
    shot(kb, 'level-bar-no-volume')
    kb.run_ms(2300)
    assert state(kb, dict(REFDATA, vol=100), settle=200) == {}
    assert state(kb, dict(REFDATA, vol=99), settle=200) == {}
    assert state(kb, dict(REFDATA, vol=100), settle=200) == {}
    img = shot(kb, 'level-bar-100')
    pct = ink_box(img, (376, 418, 448, 454), G['text'])
    assert pct and pct[2] >= 440, pct                                   # "100%" whole
    kb.link_set('dbg.screen', 'home')
    kb.run_ms(2300)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ repaint budget
def inside(r, box):
    """A flush inside box (x0, y0, x1, y1): the emulator's flushes end 1 px past an area on the right and the bottom."""
    _, x, y, w, h = r
    return box[0] <= x and box[1] <= y and x + w <= box[2] + 1 and y + h <= box[3] + 1


def test_repaint_budget(kb):
    fresh(kb, dict(REFDATA, hud=False))
    open_panel(kb)
    kb.run_ms(600)
    # one drag step: the changed segments, the old and new thumb, the value box -- never more than band and value
    kb.touch_down(band_x(62), BAND_Y)
    kb.run_ms(200)
    with Flushes(kb) as fl:
        kb.touch_down(band_x(66), BAND_Y)
        kb.run_ms(150)
    assert fl.rects and all(inside(r, BAND) or inside(r, VALUE) for r in fl.rects), fl.rects
    assert sum(w * h for _, _, _, w, h in fl.rects) <= 348 * 56 + 72 * 36
    kb.touch_up()
    kb.run_ms(150)
    for r in sound_requests(kb):
        answer(kb, r, {'ok': True, 'vol': r['payload']['vol'], 'muted': False}, settle=50)
    kb.run_ms(300)
    # the echo of a mute: the mute button, the band, the value and the entry point's box
    kb.tap(*MUTE_BTN)
    kb.run_ms(300)
    reqs = sound_requests(kb)
    with Flushes(kb) as fl:
        answer(kb, reqs[0], {'ok': True, 'muted': True}, settle=400)
    assert fl.rects and all(inside(r, MUTE) or inside(r, BAND) or inside(r, VALUE) or inside(r, SPEAKER)
                            for r in fl.rects), fl.rects
    close_panel(kb)
    kb.run_ms(400)
    # from elsewhere with the panel closed (no level bar: hud off): the speaker's box only; the microphone's 20 x 20
    with Flushes(kb) as fl:
        assert state(kb, dict(REFDATA, hud=False, vol=66, muted=False), settle=500) == {}
    assert fl.rects and all(inside(r, SPEAKER) for r in fl.rects), fl.rects
    with Flushes(kb) as fl:
        assert state(kb, dict(REFDATA, hud=False, vol=66, mic_use=True), settle=500) == {}
    assert fl.rects and all(inside(r, MIC_GLYPH) for r in fl.rects), fl.rects
    with Flushes(kb) as fl:                                              # nothing changes: nothing is drawn
        assert state(kb, dict(REFDATA, hud=False, vol=66, mic_use=True), settle=500) == {}
    assert fl.rects == [], fl.rects
    # the level bar appears and leaves: its box (the dock hidden first: a level bar closes it, as a toast does)
    wait_dock_hidden(kb)
    with Flushes(kb) as fl:
        assert state(kb, dict(REFDATA, vol=66, mic_use=True), settle=300) == {}
        assert state(kb, dict(REFDATA, vol=70, mic_use=True), settle=300) == {}
    assert fl.rects and all(inside(r, LEVEL) for r in fl.rects), fl.rects
    kb.run_ms(2300)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ the test build
requires_test_fw = pytest.mark.skipif(not os.path.exists(TEST_FW),
                                      reason='firmware/build-test/m80fw.bin not built (firmware/build.sh test)')


@requires_test_fw
@pytest.mark.parametrize('theme', ['graphite', 'slate', 'paper'])
def test_sound_panel_rows(card, theme):
    """With the test build's further row (dbg.sound_test): the panel 272 high, the row at 32, 332 under its hairline,
    dbg.sound row; against sound-panel-rows."""
    k = Mass80(TEST_FW, sdcard=card).boot()
    hello(k)
    hold_lit(k)
    time_set(k)
    k.link_set('dbg.theme', {'id': theme})
    assert state(k, REFDATA, settle=500) == {}
    assert k.link_set('dbg.sound_test', {'row': True}) == {}
    wait_dock_hidden(k)
    open_panel(k)
    k.run_ms(400)
    d = dbg(k)
    assert d['row'] == 'test_brightness' and d['panel']
    t = theme_colors(theme)
    img = shot(k, f'sound-panel-rows-{theme}')
    check_golden(img, f'm80fw_sound_panel_rows_{theme}')
    assert img.getpixel((240, 400))[:3] == t['surface'] and img.getpixel((240, 410))[:3] == t['bg']   # 272 high
    assert img.getpixel((240, 332))[:3] == t['line']                    # the further row's hairline
    ref = ref_image(theme, 'sound-panel-rows')
    mean, frac = crop_diff(img, ref, (16, 132, 464, 404))
    assert mean <= 5.5 and frac <= 0.07, (mean, frac)
    check_all_filled_areas_are_tokens(img, theme, 'home')
    s = k.link_get('dbg.sound_test')
    assert s['builds'] == 1 and s['refreshes'] > 0
    close_panel(k)
    assert k.link_get('dbg.sound_test')['releases'] == 1
    assert_healthy(k)
    k.m.sdcard.f.close()
