"""The Home background in the emulator (docs/contracts/imaging/README.md "On the device: the Home background", seam S3,
"Acceptance tests" firmware), driven through the test hook SET dbg.imaging and checked on GET dbg.imaging and the
panel's frame:

* an artwork file (480 x 480 fmt 0 at /cache/media/<hex>) shows: the frame equals the file's words (16 sample points
  away from Home's text, and nearly the whole frame), with exactly one full-frame flush for the commit; commits + 1;
* theme-fw's selection (the imaging fixture section_theme_wp.json activated with SET dbg.theme_act, its files on the
  card) shows as the wallpaper; with wp_rotate_s 60 the second wallpaper follows after 60 s of virtual time with the
  display ON, with exactly one more full-frame flush and nothing else;
* a missing file, a 460,811-byte file and a fmt 1 file end "failed": with nothing drawn they cause no flush at all,
  over a drawn image one full repaint back to the theme's bg; two requests back to back show the second image only;
* rendering paused (display OFF): a request loads and commits with no flush; the wake's first frame shows it;
* pixel shift: the image moves with the page; the revealed edge is the theme's bg;
* PSRAM: the two background buffers are allocated once, on the first load (INFO psram_free), never again;
* safe mode with a wallpaper drawn and on the card: the safe-mode screen, pixel for pixel as with no SD card.

Home (home-fw) creates the background object from its create() and asks for its own background (the wallpaper while a
computer is linked); the hook's requests come after it and commit by themselves. Home follows the drawn image with the
on-image set in the same frame; the samples avoid its labels.
"""
import hashlib
import os
import cbor2
import numpy as np
import pytest
from m80fw_util import (FW, ROOT, requires_fw, Mass80, m80link, hello, hold_lit, assert_healthy, theme_colors, CONTROL,
                        INFO, REBOOT, SET, STILL_POLICY, POWER, POLICY_SET, OVERRIDE)
from test_m80fw_files import make_sd, discard_sd, upload
from test_m80fw_theme_seam import Flushes, full_passes, assert_one_full_repaint
from test_m80fw_theme_fw import act

pytestmark = requires_fw

W = H = 480
FIX = os.path.join(ROOT, 'docs', 'contracts', 'imaging', 'fixtures')
BG = theme_colors('graphite')['bg']
# Away from Home's labels (brand and link row y 20-40, clock y 140-260, date y 288-308, hint y 372-388) and the dock
# (hidden by then): 4 x 4 sample points.
SAMPLES = [(x, y) for x in (10, 130, 350, 470) for y in (60, 110, 320, 345)]
BG_POINTS = [(5, 5), (474, 240), (5, 400), (240, 330), (474, 474), (130, 60)]


def fixture(name):
    import json
    with open(os.path.join(FIX, name)) as f:
        return json.load(f)


def pattern(seed):
    """480 x 480 RGB565 words: a different busy picture per seed (every sample point differs between seeds)."""
    y, x = np.mgrid[0:H, 0:W].astype(np.uint32)
    return (((x * (3 + seed)) ^ (y * (5 + 2 * seed)) ^ ((x * y) >> 3)) + seed * 0x2345 + 1) & 0xFFFF


def m80i(words, fmt=0, w=W, h=H):
    """An image file (theme contract "Image files"): header, the RGB565 plane, for fmt 1 an alpha plane."""
    body = words.astype('<u2').tobytes()
    if fmt == 1:
        body += b'\xff' * (w * h)
    return b'M80I' + w.to_bytes(2, 'little') + h.to_bytes(2, 'little') + bytes([fmt, 0, 0, 0]) + body


def sha(i):
    return bytes([0xB0 + i]) * 32


PIX = {i: pattern(i) for i in range(4)}
A, B, C = sha(1).hex(), sha(2).hex(), sha(3).hex()
MISSING, SHORT, FMT1 = sha(7).hex(), sha(8).hex(), sha(9).hex()
WP = fixture('section_theme_wp.json')
W1, W2 = WP['wp']                                          # the fixture's two example hashes
WP_SECTION = bytes.fromhex(WP['cbor_hex'])                 # graphite, wp [W1, W2], wp_rotate_s 3600
WP60 = cbor2.loads(WP_SECTION)
WP60['wp_rotate_s'] = 60
WP60_SECTION = cbor2.dumps(WP60, canonical=True)
CARD = {
    f'/cache/media/{A}': m80i(PIX[1]),
    f'/cache/media/{B}': m80i(PIX[2]),
    f'/cache/media/{C}': m80i(PIX[3]),
    f'/cache/media/{SHORT}': m80i(PIX[1])[:-1],             # 460,811 bytes
    f'/cache/media/{FMT1}': m80i(PIX[1], fmt=1),            # a valid image file, but fmt 1
    f'/cache/wallpapers/{W1}': m80i(PIX[0]),
    f'/cache/wallpapers/{W2}': m80i(PIX[3]),
    '/t/wp.cbor': WP_SECTION,
    '/t/wp60.cbor': WP60_SECTION,
}
WORDS = {A: PIX[1], B: PIX[2], C: PIX[3], W1: PIX[0], W2: PIX[3]}


@pytest.fixture(scope='module')
def card(tmp_path_factory):
    assert len(CARD[f'/cache/media/{A}']) == 460_812 and len(CARD[f'/cache/media/{SHORT}']) == 460_811
    img = make_sd(str(tmp_path_factory.mktemp('imaging-sd')), CARD)
    yield img
    discard_sd(None, img)


def lit_machine(card, policy=None, make_bg=True, art=None):
    """Booted, linked, held ON and still, the dock auto-hidden (nothing else changes on screen from here); with make_bg
    the background object exists (the hook's first SET creates it on Home, which repaints Home once). The firmware
    empties /cache/media/ at every start (media contract M6), so the artwork files reach the card over the link after
    the start, as media-host's do: all of CARD's, or only the hashes in `art`."""
    k = Mass80(FW, sdcard=card).boot()
    hello(k)
    for path, data in CARD.items():
        if path.startswith('/cache/media/') and (art is None or path.rsplit('/', 1)[1] in art):
            assert upload(k, path, data) == {}
    if policy is None:
        hold_lit(k)
    else:
        assert k.link_request(POWER, POLICY_SET, policy) == {}
        assert k.link_request(POWER, OVERRIDE, {'mode': 'awake'}) == {}
    k.run_ms(11_000)
    assert k.link_get('dbg.power')['chrome_hidden']
    if make_bg:
        request(k, 'none')
        settle(k, status='failed')
    return k


def frame_words(k):
    """The panel's frame as 480 x 480 RGB565 words."""
    return np.frombuffer(bytes(k.m.panel.frame[:W * H * 2]), dtype='<u2').reshape(H, W)


def dbg(k):
    return k.link_get('dbg.imaging')


def request(k, mode, sha_hex=None):
    v = {'mode': mode}
    if sha_hex:
        v['sha'] = sha_hex
    assert k.link_set('dbg.imaging', v) == {}


def requests_at_once(k, values):
    """SET dbg.imaging with each value, all frames in one write: the link task takes them one after the other."""
    seqs = [k.next_seq() for _ in values]
    k.link_send(b''.join(m80link.encode(CONTROL, m80link.REQ, s, SET, {'key': 'dbg.imaging', 'value': v})
                         for s, v in zip(seqs, values)))
    end = k.ms + 3000
    replies = {}
    while len(replies) < len(seqs):
        assert k.ms < end, f'no replies to {seqs}: {replies}'
        k.run_ms(5)
        k.link_poll()
        for f in list(k.link_rx):
            if f['chan'] == CONTROL and f['seq'] in seqs:
                replies[f['seq']] = f
                k.link_rx.remove(f)
    assert all(f['kind'] == m80link.RSP and f['payload'] == {} for f in replies.values()), replies


def settle(k, timeout_ms=5000, **want):
    """Run until dbg.imaging is no longer pending and matches `want`, then 300 ms for the repaint."""
    end = k.ms + timeout_ms
    while True:
        d = dbg(k)
        if d['status'] != 'pending' and all(d[key] == v for key, v in want.items()):
            break
        assert k.ms < end, f'dbg.imaging never matched {want}: {d}'
        k.run_ms(50)
    k.run_ms(300)
    return dbg(k)


def assert_shows(k, sha_hex, dx=0, dy=0):
    """The frame shows the file's words at the 16 sample points (moved by dx, dy) and on nearly the whole frame."""
    f, words = frame_words(k), WORDS[sha_hex]
    bad = [(x, y, int(f[y + dy, x + dx]), int(words[y, x])) for x, y in SAMPLES if f[y + dy, x + dx] != words[y, x]]
    assert not bad, f'(x, y, shown, file) {bad}'
    same = (f[dy:, dx:] == words[:H - dy, :W - dx]).mean()
    assert same > 0.85, f'only {same:.3f} of the frame is the image'


def assert_bg(k, points=BG_POINTS):
    img = k.image()
    bad = [(xy, img.getpixel(xy)) for xy in points if img.getpixel(xy) != BG]
    assert not bad, f'not the theme bg {BG}: {bad}'


def psram_free(k):
    return k.link_request(CONTROL, INFO, {})['psram_free']


# ------------------------------------------------------------------------------------------------- artwork
def test_artwork_shows_with_one_full_repaint_and_failures_show_bg(card):
    k = lit_machine(card, make_bg=False)
    p0 = psram_free(k)
    d = dbg(k)
    # Home (home-fw) asked for the wallpaper when the computer linked: none selected, nothing loaded, nothing drawn
    assert (d['mode'], d['status'], d['commits'], d['loads'], d['alloc_failed'], d['load_ms']) == \
        ('wallpaper', 'failed', 0, 0, False, None)
    request(k, 'none')
    d = settle(k, status='failed')
    assert (d['loads'], d['commits'], d['shown']) == (0, 0, None)
    assert psram_free(k) == p0                             # nothing to load: no buffers yet
    before = frame_words(k).copy()

    # nothing drawn: the failures cause no flush at all, and leave the frame as it was
    with Flushes(k) as fl:
        for bad in (MISSING, SHORT, FMT1):
            request(k, 'artwork', bad)
            d = settle(k, status='failed', sha=bad)
            assert (d['shown'], d['on_image']) == (None, False)
    assert fl.rects == [] and (frame_words(k) == before).all()
    d = dbg(k)
    assert (d['loads'], d['failures'], d['commits']) == (3, 3, 0)
    p1 = psram_free(k)                                    # the buffers: on the first load, both, once
    assert 2 * 460_812 <= p0 - p1 <= 2 * 460_812 + 1024, (p0, p1)

    # the artwork shows: the file's words, one full-frame flush, commits + 1
    with Flushes(k) as fl:
        request(k, 'artwork', A)
        d = settle(k, shown=A)
    assert (d['mode'], d['sha'], d['status'], d['on_image'], d['commits']) == ('artwork', A, 'ready', True, 1)
    assert isinstance(d['load_ms'], int)
    assert_one_full_repaint(fl.rects, 'artwork A')
    assert_shows(k, A)

    # the same request again: nothing
    with Flushes(k) as fl:
        request(k, 'artwork', A)
        k.run_ms(500)
    assert fl.rects == [] and dbg(k)['commits'] == 1 and dbg(k)['loads'] == 4

    # two requests back to back (one write): only the second is ever drawn
    with Flushes(k) as fl:
        requests_at_once(k, [{'mode': 'artwork', 'sha': s} for s in (B, C)])
        d = settle(k, shown=C)
    assert d['commits'] == 2 and d['sha'] == C
    assert_one_full_repaint(fl.rects, 'B replaced by C')
    assert_shows(k, C)

    # a failure over a drawn image: one full repaint, back to the theme's bg
    for bad in (MISSING, SHORT, FMT1):
        request(k, 'artwork', A)
        settle(k, shown=A)
        commits = dbg(k)['commits']
        with Flushes(k) as fl:
            request(k, 'artwork', bad)
            d = settle(k, status='failed', shown=None)
        assert (d['on_image'], d['commits']) == (False, commits + 1)
        assert_one_full_repaint(fl.rects, f'failed {bad[:8]}')
        assert_bg(k, BG_POINTS)

    # none: no image; ten and more requests later the buffers are still the first two
    request(k, 'artwork', B)
    settle(k, shown=B)
    request(k, 'none')
    d = settle(k, status='failed', shown=None, mode='none')
    assert (d['sha'], d['on_image']) == (None, False)
    assert_bg(k)
    assert psram_free(k) == p1 and not d['alloc_failed']
    assert_healthy(k)


def test_a_file_written_over_the_link_shows(card):
    """The way files reach the card (the files channel: media-host's artwork, the profile sync's wallpapers), named by
    the SHA-256 of their bytes: read back by the loader as soon as the upload has ended."""
    k = lit_machine(card)
    data = m80i(PIX[0] ^ 0x5A5A)
    name = hashlib.sha256(data).hexdigest()
    WORDS[name] = PIX[0] ^ 0x5A5A
    assert upload(k, f'/cache/media/{name}', data) == {}
    with Flushes(k) as fl:
        request(k, 'artwork', name)
        d = settle(k, shown=name)
    assert (d['status'], d['commits'], d['failures']) == ('ready', 1, 0)
    assert_one_full_repaint(fl.rects, 'uploaded artwork')
    assert_shows(k, name)
    assert_healthy(k)


# ------------------------------------------------------------------------------------------------- wallpaper
def test_wallpaper_from_theme_fw_and_its_rotation(card):
    k = lit_machine(card)
    t = act(k, 'sync', '/t/wp.cbor')                       # the imaging fixture: wp [W1, W2], 3600 s
    assert (t['source'], t['wp']) == ('section', 0)
    with Flushes(k) as fl:
        request(k, 'wallpaper')
        d = settle(k, shown=W1)
    assert (d['mode'], d['sha'], d['on_image'], d['commits']) == ('wallpaper', W1, True, 1)
    assert_one_full_repaint(fl.rects, 'wallpaper W1')
    assert_shows(k, W1)

    t = act(k, 'sync', '/t/wp60.cbor')                     # the same list rotating every 60 s: still W1
    assert t['wp'] == 0
    k.run_ms(500)
    assert dbg(k)['shown'] == W1
    commits = dbg(k)['commits']
    mark = k.ms
    with Flushes(k) as fl:
        while k.ms < mark + 58_000:
            k.run_ms(10_000 if k.ms + 10_000 < mark + 58_000 else mark + 58_000 - k.ms)
            k.link_request(CONTROL, 2, {})                 # PING: the host stays in contact
        assert dbg(k)['shown'] == W1 and fl.rects == []    # nothing before the step
        while dbg(k)['shown'] != W2:
            assert k.ms < mark + 63_000, f'no rotation step: {dbg(k)} {k.link_get("dbg.theme")}'
            k.run_ms(200)
        k.run_ms(300)
    assert k.link_get('dbg.theme')['wp'] == 1
    d = dbg(k)
    assert (d['sha'], d['status'], d['commits']) == (W2, 'ready', commits + 1)
    assert_one_full_repaint(fl.rects, 'rotation step to W2')
    assert_shows(k, W2)

    # a profile without wallpapers: the selection goes, the image goes (by itself, in wallpaper mode)
    t = act(k, 'cache', None)
    assert t['wp'] is None
    d = settle(k, shown=None)
    assert (d['mode'], d['status'], d['sha']) == ('wallpaper', 'failed', None)
    assert_bg(k)
    assert_healthy(k)


# ------------------------------------------------------------------------------------------------- display off
def test_paused_rendering_loads_and_commits_without_a_flush(card):
    k = lit_machine(card)
    assert k.link_request(POWER, OVERRIDE, {'mode': 'sleep'}) == {}
    k.run_ms(3000)
    p = k.link_get('dbg.power')
    assert p['state'] == 'off' and p['paused']
    with Flushes(k) as fl:
        request(k, 'artwork', A)
        d = settle(k, shown=A)
        k.run_ms(1000)
    assert (d['commits'], d['on_image']) == (1, True)
    assert fl.rects == []                                  # loaded and committed, nothing flushed
    with Flushes(k) as fl:
        assert k.link_request(POWER, OVERRIDE, {'mode': 'awake'}) == {}
        end = k.ms + 3000
        while not fl.rects:
            assert k.ms < end, 'no frame after the wake'
            k.run_ms(20)
        k.run_ms(500)
    assert k.link_get('dbg.power')['state'] == 'on'
    assert full_passes(fl.rects) >= 1
    first = fl.rects[0]
    assert (first[1], first[2], first[3]) == (0, 0, W)    # the first flush after the wake starts a full repaint
    assert_shows(k, A)
    assert_healthy(k)


# ------------------------------------------------------------------------------------------------- pixel shift
def test_pixel_shift_moves_the_image_and_reveals_bg(card):
    """The second step of the orbit, 120 s after boot, is (1, 1) (the contract names (3, 3), 30 steps later): the image
    moves with the page; the revealed column and row are the theme's bg."""
    policy = dict(STILL_POLICY, pixel_shift=True)
    k = lit_machine(card, policy)
    request(k, 'artwork', A)
    settle(k, shown=A)
    while (k.link_get('dbg.power')['offset_x'], k.link_get('dbg.power')['offset_y']) != (1, 1):
        assert k.ms < 140_000, f'no (1, 1) shift: {k.link_get("dbg.power")}'
        k.run_ms(5000)
        k.link_request(CONTROL, 2, {})
    k.run_ms(1000)
    assert_shows(k, A, dx=1, dy=1)
    img = k.image()
    edge = [(x, 0) for x in range(0, W, 7)] + [(0, y) for y in range(0, H, 7)]
    bad = [(xy, img.getpixel(xy)) for xy in edge if img.getpixel(xy) != BG]
    assert not bad, f'revealed edge not the theme bg {BG}: {bad[:8]}'
    assert_healthy(k)


# ------------------------------------------------------------------------------------------------- safe mode
def safe_mode_frame(sd, setup=None):
    k = Mass80(FW, sdcard=sd).boot()
    hello(k)
    if setup:
        setup(k)
    k.run_ms(300)
    assert k.link_request(CONTROL, REBOOT, {'mode': 'safe'}) == {}
    k.wait_reset(timeout_ms=2000)
    k.wait_log(r'safemode: safe mode screen up')
    k.run_ms(500)
    return k.image()


def test_safe_mode_shows_no_image(card):
    def wallpaper(k):
        assert act(k, 'sync', '/t/wp.cbor')['wp'] == 0
        request(k, 'wallpaper')
        assert settle(k, shown=W1)['on_image']

    assert safe_mode_frame(card, wallpaper).tobytes() == safe_mode_frame('').tobytes()
