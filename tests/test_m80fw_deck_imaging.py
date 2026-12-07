"""Quick Actions (deck-fw), the Home background (imaging-fw) and the home hold's cue (polish-fw) on one machine: the
combinations the 0.3.0 integration brought together, which no lane's suite had. The card carries the Deck's example
layout with its icon files and an artwork image; the Deck is driven as in test_m80fw_deck.py (SET dbg.deck_act), the
background as in test_m80fw_imaging_bg.py (SET dbg.imaging), the hold as in test_m80fw_home_hold.py.

* Home with its background and the Deck's layout active: going to Quick Actions and back neither reloads nor loses the
  image, the Deck page shows its tiles on the theme's bg (no trace of the image), and a round trip leaves PSRAM as the
  one before it (the background's two buffers come once, on the first load; nothing grows per visit).
* The navigation drawn over the background (components/ui/ui_nav.c, design/components/keyboard/page-indicator.md and
  navigation-strip.md; it replaced the four-button dock): the page indicator's current mark in accent over the image,
  the open strip opaque in theme tokens (fill, rim, the current page's pill); its third target, Quick Actions, goes to
  the Deck (the indicator there, over the grid's bottom edge); a swipe back to Stats moves the current mark; the strip's
  first target returns to Home, where the image is still the one loaded, without a reload.
* The hold cue over the background (design hold-cue.md; safemode_cue.c): inside the home hold's window with the image
  shown, a finger held still on Home brings the cue at its time -- the box opaque over the image, every pixel outside it
  unchanged -- and at the lift it goes in one frame, leaving the image exactly as before, not reloaded.
* A tile held on Quick Actions inside the window is the Deck's long press (INPUT down, long, up), never the home hold:
  no cue, no restart, the hold still armed (the home hold counts on Home only).
"""
import pytest
from m80fw_util import FW, requires_fw, Mass80, hello, hold_lit, assert_healthy, theme_colors, image_diff
from test_m80fw_files import make_sd, discard_sd
import test_m80fw_deck as D
import test_m80fw_home_hold as H
import test_m80fw_imaging_bg as I

pytestmark = requires_fw

T = theme_colors('graphite')
A = I.A                                              # an artwork image on the card (its words: I.WORDS[A])
BUFFERS = 2 * len(I.CARD[f'/cache/media/{A}'])     # imaging_esp.c: 2 x IMAGING_BG_FILE (460,812, the whole file)
# the navigation (components/ui/ui_nav.c): the strip at 16, 400, 448 x 64, four 112 px targets (Home, Stats, Quick
# Actions, Settings), the current page's pill 72 x 48 centred in its target; the indicator's marks at y 460 from x 204
STRIP_HOME, STRIP_QUICK = (72, 432), (296, 432)
MARK = {'home': (216, 461), 'stats': (232, 461), 'deck': (248, 461)}       # the current page's 24 x 4 mark


@pytest.fixture(scope='module')
def card(tmp_path_factory):
    # (the artwork reaches the card over the link after the start: /cache/media/ is emptied at every start, media
    # contract M6; the wallpaper and its theme section are for the hold cue's test, whose window leaves no time for it)
    files = {'/deck/example.cbor': D.EXAMPLE, f'/cache/wallpapers/{I.W1}': I.CARD[f'/cache/wallpapers/{I.W1}'],
             '/t/wp.cbor': I.WP_SECTION,
             '/cache/media/keep': b'-'}          # so the folder exists (the file itself goes at the start)
    files.update({D.icon_path(h): b for h, b in D.ICONS.items()})
    img = make_sd(str(tmp_path_factory.mktemp('deck-imaging-sd')), files)
    yield img
    discard_sd(None, img)


def both(card):
    """Booted, linked, held lit and still, the chrome auto-hidden; the Deck's example layout active (its icons from the
    card) and the artwork shown on Home. Returns (machine, PSRAM free before the background's first load)."""
    kb = I.lit_machine(card, art=(A,))                  # (its first SET dbg.imaging creates the background object)
    d = D.act(kb, 'cache', '/deck/example.cbor', settle_ms=400)
    assert (d['why'], d['view'], d['page']) == (None, 'grid', 'main')
    assert kb.link_get('dbg.screen') == 'home'
    assert kb.link_get('dbg.deck_io')['icons']['loads'] == 0         # not seen yet: no icon file read (assert_deck_page
                                                                      # checks them drawn once the page is shown)
    p0 = I.psram_free(kb)
    I.request(kb, 'artwork', A)
    di = I.settle(kb, shown=A)
    assert (di['status'], di['commits'], di['loads'], di['alloc_failed']) == ('ready', 1, 1, False)
    I.assert_shows(kb, A)
    return kb, p0


def assert_samples(kb, sha_hex):
    """The image's words at the 16 sample points (clear of Home's labels and of the navigation)."""
    f, words = I.frame_words(kb), I.WORDS[sha_hex]
    bad = [(x, y) for x, y in I.SAMPLES if f[y, x] != words[y, x]]
    assert not bad, f'not the image at {bad}'


def assert_deck_page(kb):
    img = kb.image()
    assert kb.link_get('dbg.screen') == 'deck' and kb.link_get('dbg.nav')['nav'] in ('hidden', 'indicator')
    d = D.deck(kb)
    assert (d['view'], d['page'], len(d['tiles'])) == ('grid', 'main', 7)
    bad = [(xy, img.getpixel(xy)) for xy in ((5, 5), (474, 5), (5, 474), (474, 474), (240, 470)) if
           img.getpixel(xy) != T['bg']]
    assert not bad, f'the Deck page is not on the theme bg: {bad}'
    x0, y0, x1, y1 = D.body(4, 4, 3, 0)
    assert img.getpixel((x0 + 6, y0 + 40)) == D.snap(0x1F2A37)       # the lock tile's own bg, as in the Deck's suite
    assert {t['icon'] for t in d['tiles']} == {'glyph', 'image'}      # the cover tile's image file and the glyphs


def test_quick_actions_beside_the_home_background(card):
    kb, p0 = both(card)
    p1 = I.psram_free(kb)
    assert BUFFERS <= p0 - p1 <= BUFFERS + 1024, (p0, p1)            # the background's two buffers, once
    free = []
    for _ in range(2):
        D.show_deck(kb)
        assert_deck_page(kb)
        kb.link_set('dbg.screen', 'home')
        kb.run_ms(700)
        assert kb.link_get('dbg.screen') == 'home'
        I.assert_shows(kb, A)
        free.append(I.psram_free(kb))
    assert free[1] == free[0], free                                 # a visit to Quick Actions leaves nothing behind
    di = I.dbg(kb)
    assert (di['shown'], di['commits'], di['loads'], di['failures']) == (A, 1, 1, 0)   # never reloaded
    assert_healthy(kb)


def open_strip(kb):
    kb.swipe(240, 470, 240, 400, ms=150, steps=6)                   # a swipe up from the bottom edge
    kb.run_ms(300)
    assert kb.link_get('dbg.nav')['nav'] == 'strip'


def test_the_navigation_over_the_background(card):
    kb, _ = both(card)
    kb.tap(240, 240)                                                # a touch on Home: the indicator shows
    kb.run_ms(400)
    assert kb.link_get('dbg.ui')['dock'] == 'shown' and kb.link_get('dbg.nav')['on_image'] is True
    assert kb.image().getpixel(MARK['home']) == T['accent']         # Home's mark, accent over the image
    assert_samples(kb, A)                                           # the image elsewhere, as it was
    open_strip(kb)
    img = kb.image()
    assert img.getpixel((130, 404)) == T['surface-2']               # the strip's fill, opaque over the image
    assert img.getpixel((350, 404)) == T['surface-2']
    assert img.getpixel((240, 400)) == T['line']                    # the rim
    assert img.getpixel((42, 432)) == T['raise']                    # Home's pill (36, 408, 72 x 48), the current page
    assert img.getpixel((266, 432)) == T['surface-2']               # Quick Actions: no pill
    assert_samples(kb, A)
    kb.tap(*STRIP_QUICK)                                            # the third target: Quick Actions
    kb.run_ms(1000)
    assert_deck_page(kb)
    assert kb.image().getpixel(MARK['deck']) == T['accent']         # the indicator over the grid's bottom edge
    kb.swipe(100, 240, 420, 240)                                    # back to Stats: the current mark moves
    kb.run_ms(1200)
    assert kb.link_get('dbg.screen') == 'stats' and kb.link_get('dbg.ui')['dock'] == 'shown'
    assert kb.image().getpixel(MARK['stats']) == T['accent']
    open_strip(kb)
    kb.tap(*STRIP_HOME)
    kb.run_ms(1000)
    assert kb.link_get('dbg.screen') == 'home'
    assert_samples(kb, A)
    di = I.dbg(kb)
    assert (di['shown'], di['commits'], di['loads']) == (A, 1, 1)   # the same image, never reloaded
    assert_healthy(kb)


def in_the_window(card):
    """Linked during the start, then Home first shown (the home hold armed for 10 s), held lit: (machine, the ms Home
    appeared). As test_m80fw_home_hold.py's machines: HELLO first, so the wait for Home sees its "armed" line."""
    kb = Mass80(FW, sdcard=card)
    hello(kb)
    t_home = H.home_up(kb)
    hold_lit(kb)
    kb.run_ms(300)                                                  # (the link tick notices the computer: attached)
    return kb, t_home


def test_the_hold_cue_over_the_home_background(card):
    kb, t_home = in_the_window(card)
    # the wallpaper, not artwork: an artwork file would have to be uploaded first (M6), 6.7 s of the 10 s window
    assert I.act(kb, 'sync', '/t/wp.cbor')['source'] == 'section'
    I.request(kb, 'wallpaper')                                      # (the first SET creates the background object)
    I.settle(kb, shown=I.W1)
    assert_samples(kb, I.W1)
    assert kb.ms - t_home < 10_000 - H.HOLD_MS, kb.ms - t_home     # room for the whole hold inside the window
    before = kb.image()
    kb.touch_down(*H.MIDDLE)
    kb.run_ms(H.AT_4)
    img = kb.image()
    assert H.cue_lit(img) == 4                                      # its body opaque (surface-2) over the image
    assert H.outside_cue_equal(img, before)                         # the image, Home's labels and the dock untouched
    kb.touch_up()
    kb.run_ms(H.SLACK_MS)
    assert H.home_dbg(kb)['cue'] == 0
    assert image_diff(before, kb.image()) == (0.0, 0.0)             # the image back where the cue was
    assert kb.reset_count == 0
    di = I.dbg(kb)
    assert (di['shown'], di['commits'], di['loads']) == (I.W1, 1, 1)   # repainted from the buffer, not reloaded
    assert_healthy(kb)


def test_a_held_tile_on_quick_actions_is_not_the_home_hold(card):
    kb, t_home = in_the_window(card)
    d = D.act(kb, 'cache', '/deck/example.cbor', settle_ms=400)
    assert (d['why'], d['view']) == (None, 'grid')
    D.show_deck(kb)
    D.evts(kb)
    presses = H.home_dbg(kb)['presses']
    assert kb.ms - t_home < 10_000 - H.HOLD_MS - 500, kb.ms - t_home
    kb.touch_down(*D.centre(4, 4, 1, 0))                            # Terminal, held still past the hold's 3 s
    kb.run_ms(H.HOLD_MS + 500)
    assert H.cue_lit(kb.image()) is None and H.home_dbg(kb)['cue'] == 0
    assert kb.reset_count == 0
    kb.touch_up()
    kb.run_ms(200)
    assert [p['ev'] for _, p in D.evts(kb, D.INPUT)] == ['down', 'long', 'up']
    h = H.home_dbg(kb)
    assert h['state'] == 'armed' and h['presses'] == presses, h     # not a press on Home
    assert kb.link_get('dbg.screen') == 'deck' and kb.reset_count == 0
    assert_healthy(kb)
