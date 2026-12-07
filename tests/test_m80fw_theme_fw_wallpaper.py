"""theme-fw's wallpaper keys and the surfaces a theme must not reach (docs/contracts/theme/README.md "Wallpaper keys",
"Applying a theme on the device"), in the emulator:

* wallpaper: dbg.theme "wp" starts at the first usable entry of the section's "wp", advances once per wp_rotate_s of
  virtual time while the display is ON or DIM (power_core_state), skips missing or invalid files, never advances with
  wp_rotate_s 0, treats 1-59 as 60, is null with no usable entry. Home draws the selection (the imaging contract's
  amendment T1 of this contract: "Home shows the selected image"; home-fw asks imaging-fw for it while a computer is
  linked): each step is one full repaint to the next entry's image and nothing else. The cache clean-up needs
  profile_each_section, which the profile stub does not provide: host tests (test_host/test_theme_core.c).
* the ambient clock and the safe-mode screen render identical pixels with paper active (from a section, and as the
  stored neutral-profile theme), with graphite active and with no SD card;
* the pixel-shift margin is the active theme's bg (paper from a section, graphite).
"""
import cbor2
import pytest
from m80fw_util import (FW, requires_fw, Mass80, hello, hold_lit, assert_healthy, theme_colors, CONTROL, REBOOT)
from test_m80fw_files import make_sd, discard_sd
from test_m80fw_theme_seam import Flushes, assert_one_full_repaint, check_points, flat_colors, MIDDLE
from test_m80fw_theme_seam_protect import check_margin, fixed_colors, rgb, blends_of
from test_m80fw_power import user, dbg, wait_display, policy, events
from test_m80fw_theme_fw import builtin, section, section_bytes, act, nvs_set_str, theme_of, DEFAULT

pytestmark = requires_fw

POWER, OVERRIDE = 6, 5


def sha(i):
    return bytes([0xA0 + i]) * 32


def name(i):
    return sha(i).hex()


def image(w=480, h=480, fmt=0, colour=0xF800):
    """An image file (contract "Image files"): header, then the pixels (a solid colour, alpha 255)."""
    px = w * h
    body = colour.to_bytes(2, 'little') * px if fmt in (0, 1) else b''
    body += b'\xff' * px if fmt in (1, 2) else b''
    return b'M80I' + w.to_bytes(2, 'little') + h.to_bytes(2, 'little') + bytes([fmt, 0, 0, 0]) + body


# wp entries: 0 missing, 1 valid, 2 not 32 bytes, 3 invalid (479 wide), 4 valid, 5 valid (fmt 1 is not a wallpaper:
# entry 6), 7 a truncated file
WP = [sha(0), sha(1), b'\x01' * 31, sha(3), sha(4), sha(5), sha(6), sha(7)]
FILES = {f'/cache/wallpapers/{name(1)}': image(colour=0xF800), f'/cache/wallpapers/{name(3)}': image(w=479),
         f'/cache/wallpapers/{name(4)}': image(colour=0x07E0), f'/cache/wallpapers/{name(5)}': image(colour=0x001F),
         f'/cache/wallpapers/{name(6)}': image(fmt=1), f'/cache/wallpapers/{name(7)}': image()[:-2],
         '/cache/wallpapers/unreferenced': b'x'}
PAPER = builtin('paper')
CARD = dict(FILES)
CARD.update({
    '/t/wp0.cbor': section(PAPER, wp=WP, wp_rotate_s=0),
    '/t/wp60.cbor': section(PAPER, wp=WP, wp_rotate_s=60),
    '/t/wp1.cbor': section(PAPER, wp=WP, wp_rotate_s=1),
    '/t/wpnone.cbor': section(PAPER, wp=[sha(0), sha(3), b'', sha(6)], wp_rotate_s=60),
    '/t/wpv2.cbor': section(PAPER, wp=WP, wp_rotate_s=60, v=2),
    '/t/paper.cbor': section_bytes('paper'),
})


@pytest.fixture(scope='module')
def card(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('theme-fw-wp-sd')), CARD)
    yield img
    discard_sd(None, img)


def lit_machine(card):
    k = Mass80(FW, sdcard=card).boot()
    hello(k)
    hold_lit(k)
    k.run_ms(500)
    return k


def wp(k):
    return k.link_get('dbg.theme')['wp']


def run_until(k, ms):
    """Run to `ms` virtual ms after the mark (k.mark) in steps, keeping the host's link fresh."""
    while k.ms < k.mark + ms:
        k.run_ms(min(10_000, k.mark + ms - k.ms))
        k.link_request(CONTROL, 2, {})                                     # PING


# ------------------------------------------------------------------------------------------------- wallpaper
COLOUR = {1: (255, 0, 0), 4: (0, 255, 0), 5: (0, 0, 255)}                 # the entries' solid colours (image())


def shows(k, i):
    """Home draws entry i of WP (imaging-fw's background, asked by home-fw): its file and its colour behind Home."""
    k.run_ms(1500)                                                         # (loaded and committed by itself)
    assert k.link_get('dbg.imaging')['shown'] == name(i)
    img = k.image()
    assert img.getpixel((5, 5)) == COLOUR[i] and img.getpixel((474, 474)) == COLOUR[i]
    return img


def test_wallpaper_selection_and_rotation(card):
    k = lit_machine(card)
    t = act(k, 'cache', '/t/wp0.cbor')
    assert (t['id'], t['source'], t['wp']) == ('paper', 'section', 1)      # 0 missing: the first usable is 1
    shows(k, 1)
    k.mark = k.ms
    run_until(k, 70_000)
    assert wp(k) == 1                                                      # wp_rotate_s 0: never

    t = act(k, 'sync', '/t/wp60.cbor')
    assert t['wp'] == 1
    k.mark = k.ms                                                          # (the 60 s count from the activation)
    home = shows(k, 1)                                                     # (the dock has auto-hidden by now)
    with Flushes(k) as f:
        run_until(k, 59_000)
        assert wp(k) == 1 and f.rects == []                                # nothing before the step
        run_until(k, 61_000)
        assert wp(k) == 4                                                  # 2 (31 bytes) and 3 (479 wide) skipped
        shows(k, 4)
    assert_one_full_repaint(f.rects, 'a rotation step')                   # the step: one full repaint, nothing else
    run_until(k, 121_000)
    assert wp(k) == 5
    shows(k, 5)

    k.link_request(POWER, OVERRIDE, {'mode': 'sleep'})                     # display off: no rotation
    k.run_ms(3000)
    assert dbg(k)['state'] == 'off'
    k.mark = k.ms
    run_until(k, 70_000)
    assert wp(k) == 5
    k.link_request(POWER, OVERRIDE, {'mode': 'awake'})
    k.run_ms(1500)
    assert dbg(k)['state'] == 'on'
    k.mark = k.ms - 1500
    run_until(k, 62_000)
    assert wp(k) == 1                                                      # 6 (fmt 1), 7 (truncated), 0 skipped: wraps
    shows(k, 1)
    assert k.image().tobytes() == home.tobytes()
    assert_healthy(k)


def test_wallpaper_short_interval_none_usable_and_ignored_sections(card):
    k = lit_machine(card)
    assert act(k, 'cache', '/t/wp1.cbor')['wp'] == 1                       # wp_rotate_s 1 acts as 60
    k.mark = k.ms
    run_until(k, 58_000)
    assert wp(k) == 1
    run_until(k, 61_000)
    assert wp(k) == 4
    t = act(k, 'cache', '/t/wpnone.cbor')
    assert (t['source'], t['wp']) == ('section', None)
    t = act(k, 'cache', '/t/wpv2.cbor')                                    # v 2: everything ignored
    assert theme_of(t) == dict(DEFAULT, why='version')
    t = act(k, 'cache', '/t/paper.cbor')
    assert (t['id'], t['wp']) == ('paper', None)
    assert_healthy(k)


# ------------------------------------------------------------------------------------------------- fixed surfaces
def ambient(sd, setup):
    """A device whose timers end in the ambient clock, set up by setup(k) before, 3 s into ambient."""
    k = Mass80(FW, sdcard=sd).boot()
    hello(k)
    k.power_cursor = len(events(k))
    assert policy(k, dim_after_s=5, off_after_s=10, always_on_clock=True) == {}
    setup(k)
    wait_display(k, 'dim', 'timer', timeout_ms=6000)
    wait_display(k, 'ambient', 'timer', timeout_ms=6000)
    k.run_ms(3000)
    d = dbg(k)
    assert d['ambient'] and d['state'] == 'ambient'
    return k


def test_ambient_clock_ignores_section_themes(card):
    fixed = fixed_colors()

    def paper(k):
        assert act(k, 'cache', '/t/paper.cbor')['id'] == 'paper'

    def graphite(k):
        assert act(k, 'cache', None)['id'] == 'graphite'

    a, b, c = ambient(card, paper), ambient(card, graphite), ambient('', graphite)
    pos = lambda k: (dbg(k)['ambient_x'], dbg(k)['ambient_y'])
    assert pos(a) == pos(b) == pos(c)
    img = a.image()
    assert img.tobytes() == b.image().tobytes() == c.image().tobytes()
    assert blends_of(img, fixed['ambient_clock'], fixed['bg'])
    assert set(flat_colors(img)) <= {rgb(fixed['bg']), rgb(fixed['ambient_clock'])}
    assert_healthy(a)


def safe_mode(sd, stored=None, section_path=None):
    k = Mass80(FW, sdcard=sd)
    if stored:
        nvs_set_str(k, 'theme', 'neutral', stored)
    k.boot()
    hello(k)
    if stored:
        assert k.link_get('dbg.theme')['id'] == stored
    if section_path:
        assert act(k, 'cache', section_path)['source'] == 'section'
    k.run_ms(300)
    assert k.link_request(CONTROL, REBOOT, {'mode': 'safe'}) == {}
    k.wait_reset(timeout_ms=2000)
    k.wait_log(r'safemode: safe mode screen up')
    k.run_ms(500)
    return k.image()


def test_safe_mode_screen_ignores_stored_and_section_themes(card):
    fixed = fixed_colors()
    a = safe_mode(card, stored='paper', section_path='/t/paper.cbor')     # paper stored and active from a section
    b = safe_mode('')                                                      # graphite, no SD card
    assert a.tobytes() == b.tobytes()
    assert set(flat_colors(a)) <= {rgb(fixed['bg']), rgb(fixed['text']), rgb(fixed['muted'])}


# ------------------------------------------------------------------------------------------------- pixel shift
def test_pixel_shift_margin_is_the_section_themes_bg(card):
    """Default policy (pixel shift on): the margin revealed by the shift is the active theme's bg, for paper from a
    section and for graphite (a profile without one) applied while shifted."""
    k = Mass80(FW, sdcard=card).boot()
    hello(k)
    assert act(k, 'cache', '/t/paper.cbor')['id'] == 'paper'
    while dbg(k)['shift_steps'] == 0:                                      # the first step comes 60 s after boot
        assert k.ms < 75_000, 'no pixel-shift step'
        user(k, 'active')
        k.run_ms(1000)
    user(k, 'active')
    k.run_ms(1000)
    d = dbg(k)
    assert (d['offset_x'], d['offset_y']) != (0, 0)
    check_margin(k.image(), 'paper')
    assert act(k, 'cache', None)['id'] == 'graphite'
    user(k, 'active')
    k.run_ms(500)
    d2 = dbg(k)
    assert (d2['offset_x'], d2['offset_y']) == (d['offset_x'], d['offset_y'])
    check_margin(k.image(), 'graphite')
    k.tap(*MIDDLE)
    k.run_ms(600)
    check_points(k.image(), 'graphite', 'home', d['offset_x'], d['offset_y'])
    assert_healthy(k)
