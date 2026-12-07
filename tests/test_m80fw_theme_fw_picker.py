"""The keyboard's Theme sub-page (docs/contracts/theme/README.md "Themes on the keyboard", "Open points" 2;
design/screens/keyboard/settings.md, design/components/keyboard/theme-card.md) in the emulator, opened with
SET dbg.settings {"open": "theme_row"}: the real Settings page's sub-page frame (header with Back and the chip) around
the grid; the goldens were retaken inside it at integration.

Checked on the presented frames (each card in its own theme's colours, the ring and the controls in the active
theme's), on every flush (a pick is one full repaint, a page change one pass over the grid box with its 6 px ring
margin, 460 x 408 at (10, 50), and nothing else), and through dbg.theme / dbg.theme_page. These machines never get a
HELLO, so no computer is attached: every pick follows the no-computer rules. Picks with a computer attached: host tests
(test_host/test_theme_core.c) and, on the real page with the test as the computer, test_m80fw_wave2.py.
"""
import calendar, os
import numpy as np
import pytest
from m80fw_util import (ROOT, FW, requires_fw, Mass80, hello, hold_lit, assert_healthy, theme_colors, image_diff,
                        check_golden, GOLDEN_DIR, CONTROL, SYSTEM, TIME_SET, STATS)
from test_m80fw_files import make_sd, discard_sd
from test_m80fw_theme_seam import (Flushes, assert_one_full_repaint, check_points, check_all_filled_areas_are_tokens,
                                   expected_points, show, dock_back, STATS_SAMPLE, W, H)
from test_m80fw_theme_fw import (THEMES, NAMES, builtin, user_theme, section, section_bytes, colorset, act, restart,
                                 theme_of, DEFAULT)

pytestmark = requires_fw

SCREENS = os.path.join(ROOT, 'build', 'screens')
ROW = 'theme_row'
BOX = (10, 50, 470, 458)                    # the grid box with its ring margin: x0, y0, x1, y1 (exclusive)
INERT = (240, 470)                          # below the grid: the page's plain body


def slot_xy(i):
    """Top-left of slot i (0-5) on the screen."""
    return 16 + (i % 2) * 230, 56 + (i // 2) * 136


def centre(i):
    x, y = slot_xy(i)
    return x + 109, y + 62


# ------------------------------------------------------------------------------------------------- the themes
USER = [user_theme('tide', 'Tide', 'midnight', 'teal', recolour=False, tile_style='glyph', radius='round'),
        user_theme('dawn', 'Dawn', 'ember', 'pink'),
        user_theme('moss', 'Moss', 'graphite', 'green', tile_style='glyph'),
        user_theme('clay', 'Clay', 'graphite', 'orange', radius='sharp'),
        user_theme('frost', 'Frost', 'paper', 'blue'),
        user_theme('reef', 'Reef', 'slate', 'teal'),
        user_theme('dusk', 'Dusk', 'midnight', 'purple', bar_style='solid'),
        user_theme('sand', 'Sand', 'paper', 'yellow', radius='round')]
NINTH = user_theme('ninth', 'ninth', 'ember', 'red', bar_style='solid')     # a ninth user theme: not in alt

LISTS = {   # name: (top, alt) -> the listed themes are the built-ins, alt, then top if its id is in neither
    'n6': (builtin('graphite'), USER[2:3]),
    'n7': (USER[1], USER[0:2]),
    'n10': (USER[4], USER[0:5]),
    'n13': (USER[0], USER[0:8]),
    'n14': (NINTH, USER[0:8]),
}


def listed(name):
    """The themes the picker lists for a LISTS section: [{'id', 'name', 'words', 'sw'}], and the ring index."""
    top, alt = LISTS[name]
    out = [builtin(t) for t in THEMES] + list(alt)
    if top['id'] not in [t['id'] for t in out]:
        out.append(top)
    ring = next(i for i, t in enumerate(out) if t['id'] == top['id'])          # by id first
    return out, ring


CARD = {f'/t/{n}.cbor': section(top, alt) for n, (top, alt) in LISTS.items()}
CARD.update({'/t/paper.cbor': section_bytes('paper'), '/t/alt.cbor': section_bytes('alt_example'),
             '/t/noid-paper.cbor': section(builtin('paper'), with_id=False),     # no "id": looks like paper
             '/t/noid-frost.cbor': section(USER[4], with_id=False)})              # no "id", like no card


def fixture_alt():
    """The alt entries of fixtures/section_alt_example.json "decoded"."""
    from test_m80fw_theme_fw import fixture
    return fixture('section_alt_example.json')['decoded']['alt']


def alt_words(e):
    b = bytes.fromhex(e['c'])
    return [b[2 * i] | b[2 * i + 1] << 8 for i in range(len(b) // 2)]


# ------------------------------------------------------------------------------------------------- helpers
def expected_slots(n, page):
    """design "Which slots show what": entry indexes, 'hint', 'more' or None per slot of `page` (0-based)."""
    if n <= 6:
        s = list(range(n)) + (['hint'] if n < 6 else [])
        return s + [None] * (6 - len(s))
    s = [page * 5 + k if page * 5 + k < n else None for k in range(5)]
    return s + ['more']


def open_picker(kb):
    assert kb.link_set('dbg.settings', {'open': ROW}) == {}
    kb.run_ms(600)
    p = kb.link_get('dbg.theme_page')
    assert p['open'] and kb.link_get('dbg.settings')['open'] == ROW
    return p


def close_picker(kb):
    assert kb.link_set('dbg.settings', {'close': True}) == {}
    kb.run_ms(400)


def chrome_shown(kb):
    """Bring the chrome back (a touch on the page's plain body) so that a recorded tap changes nothing under the page."""
    if kb.link_get('dbg.power')['chrome_hidden']:
        kb.tap(*INERT)
        kb.run_ms(600)
    assert not kb.link_get('dbg.power')['chrome_hidden']


def tap_recorded(kb, xy, settle_ms=600):
    """A tap on xy; returns the flushes from the release on (the press may draw its own feedback first)."""
    chrome_shown(kb)
    kb.touch_down(*xy)
    kb.run_ms(150)
    with Flushes(kb) as f:
        kb.touch_up()
        kb.run_ms(settle_ms)
    return f.rects


def assert_one_pass_in_box(rects, what):
    """One repaint of exactly the grid box with its ring margin, and nothing else. (LVGL 9.2 as configured here
    renders every partial area one pixel wider and taller than invalidated -- the press ring's parts show it too --
    so the pass is 461 x 409 from (10, 50); full repaints are clipped by the screen and do not show it.)"""
    cover = np.zeros((H, W), dtype=np.int32)
    for _, x, y, w, h in rects:
        cover[y:y + h, x:x + w] += 1
    box = np.zeros((H, W), dtype=np.int32)
    box[BOX[1]:BOX[3] + 1, BOX[0]:BOX[2] + 1] = 1
    assert rects and (cover == box).all(), \
        f'{what}: expected one pass over {BOX}, got flushes {[r[1:] for r in rects]}'


def page_state(kb):
    return kb.link_get('dbg.theme_page')


def check_slots_shown(kb, img, themes, ring, n, page, active_words):
    """The six slots of `page` in the frame: each card in its own colours (bg, ring or not), the hint card and the
    More tile in the active theme's, empty slots the page's bg; dbg.theme_page agrees."""
    p = page_state(kb)
    want = expected_slots(n, page)
    ids = [themes[s]['id'] if isinstance(s, int) else (s or '') for s in want]
    assert p['slots'] == ids, (p['slots'], ids)
    assert p['page'] == page + 1
    act_bg, act_text = rgb_of(active_words, 'bg'), rgb_of(active_words, 'text')
    for i, s in enumerate(want):
        x, y = slot_xy(i)
        inside = img.getpixel((x + 20, y + 100) if s == 'hint' else (x + 150, y + 66))   # clear of any text
        if isinstance(s, int):
            own = themes[s]['words']
            assert inside == rgb_of(own, 'bg'), (i, s, 'card bg')
            ring_px = img.getpixel((x - 5, y + 62))
            assert ring_px == (act_text if s == ring else act_bg), (i, s, 'ring')
            check_px = img.getpixel((x + 184, y + 113))
            assert check_px == rgb_of(own, 'accent' if s == ring else 'bg'), (i, s, 'check')
        elif s == 'hint':
            assert inside == act_bg and img.getpixel((x + 109, y)) == rgb_of(active_words, 'line')
        elif s == 'more':
            assert inside == rgb_of(active_words, 'surface') and img.getpixel((x + 109, y)) == rgb_of(active_words, 'line')
            assert p['position'] == f'{page + 1} OF {(n + 4) // 5}'
        else:
            assert inside == act_bg and img.getpixel((x + 109, y)) == act_bg


def rgb_of(words, key):
    from test_m80fw_theme_fw import COLOR_KEYS, rgb
    return rgb(words[COLOR_KEYS.index(key)])


def flat_mask(img, r=2):
    """(colour, mask) per pixel: mask True where the whole (2r+1)^2 neighbourhood has the pixel's colour."""
    a = np.asarray(img.convert('RGB'), dtype=np.int32)
    c = (a[..., 0] << 16) | (a[..., 1] << 8) | a[..., 2]
    flat = np.zeros((H, W), dtype=bool)
    core = np.ones((H - 2 * r, W - 2 * r), dtype=bool)
    for dy in range(-r, r + 1):
        for dx in range(-r, r + 1):
            core &= c[r + dy:H - r + dy, r + dx:W - r + dx] == c[r:H - r, r:W - r]
    flat[r:H - r, r:W - r] = core
    return c, flat


def audit_picker(img, cards, active_words, what):
    """Explicit styling on the Theme page: every filled area inside a card is one of that card's own theme's
    colours; every other filled area is the active theme's. cards: [(slot, words)]."""
    c, flat = flat_mask(img)
    pack = lambda s: {(r << 16) | (g << 8) | b for r, g, b in s}
    region = np.zeros((H, W), dtype=bool)
    for slot, words, radius in cards:
        x, y = slot_xy(slot)
        m = rounded(x, y, 218, 124, radius)                                # the card's own shape, not its box
        region |= m
        stray = set(np.unique(c[m & flat]).tolist()) - pack(colorset(words))
        assert not stray, f'{what}: slot {slot}: filled areas not in its own theme: {[f"#{v:06x}" for v in stray]}'
    stray = set(np.unique(c[~region & flat]).tolist()) - pack(colorset(active_words))
    assert not stray, f'{what}: filled areas outside the cards not in the active theme: {[f"#{v:06x}" for v in stray]}'
    assert flat.mean() > 0.7                                               # (the check saw most of the frame)


TILE_RADIUS = (4, 18, 28)                   # radius.tile of the sets sharp, soft, round (core tokens)


def rounded(x, y, w, h, r):
    """Mask of a w x h rectangle at (x, y) with corners of radius r."""
    yy, xx = np.mgrid[0:H, 0:W]
    m = (xx >= x) & (xx < x + w) & (yy >= y) & (yy < y + h)
    for cx, cy, sx, sy in ((x + r, y + r, -1, -1), (x + w - r, y + r, 1, -1), (x + r, y + h - r, -1, 1),
                           (x + w - r, y + h - r, 1, 1)):
        corner = ((xx - cx) * sx > 0) & ((yy - cy) * sy > 0)
        m &= ~(corner & ((xx - cx) ** 2 + (yy - cy) ** 2 > r * r))
    return m


def shown_cards(n, page, themes):
    return [(i, themes[s]['words'], TILE_RADIUS[themes[s]['sw'][1]])
            for i, s in enumerate(expected_slots(n, page)) if isinstance(s, int)]


def save(kb, name):
    os.makedirs(SCREENS, exist_ok=True)
    kb.image().save(os.path.join(SCREENS, name + '.png'))


def compare_existing_golden(img, name, max_mean=1.5, max_frac=0.005):
    """Compare with a golden another suite owns (never rewritten from here)."""
    from PIL import Image
    mean, frac = image_diff(img, Image.open(os.path.join(GOLDEN_DIR, name + '.png')))
    assert mean <= max_mean and frac <= max_frac, f'{name}: mean {mean:.2f}, {frac:.4f} of pixels differ'


# ------------------------------------------------------------------------------------------------- devices
@pytest.fixture(scope='module')
def card(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('theme-fw-picker-sd')), CARD)
    yield img
    discard_sd(None, img)


@pytest.fixture(scope='module')
def kb(card):
    k = Mass80(FW, sdcard=card).boot()                  # no HELLO: no computer attached, picks follow the no-computer
    hold_lit(k)                                         # rules (with one: test_m80fw_wave2.py)
    k.link_request(CONTROL, TIME_SET, {'unix_ms': calendar.timegm((2026, 11, 12, 9, 41, 5)) * 1000, 'tz_min': 60})
    k.link_event(SYSTEM, STATS, STATS_SAMPLE)
    k.run_ms(500)
    yield k


# ------------------------------------------------------------------------------------------------- five built-ins
def test_five_builtins_without_card_or_computer_and_a_pick_that_survives_a_restart():
    k = Mass80(FW, sdcard='').boot()                    # no HELLO: no computer attached (settings-device: a live link)
    hold_lit(k)
    p = open_picker(k)
    themes = [builtin(t) for t in THEMES]
    assert p['themes'] == list(THEMES) and p['names'] == [NAMES[t] for t in THEMES]
    assert (p['ring'], p['row'], p['pages'], p['position']) == (0, 'Graphite', 1, None)
    g = builtin('graphite')['words']
    img = k.image()
    check_slots_shown(k, img, themes, 0, 5, 0, g)
    audit_picker(img, shown_cards(5, 0, themes), g, 'five built-ins, graphite')
    save(k, 'theme-page-five-builtins')
    golden = img

    rects = tap_recorded(k, centre(1))                                     # slate: one full repaint
    assert_one_full_repaint(rects, 'pick slate')
    t = k.link_get('dbg.theme')
    assert (t['id'], t['source'], t['why'], t['stored']) == ('slate', 'pick', None, 'slate')
    assert t['repaints'] == 1
    p = page_state(k)
    assert (p['ring'], p['row']) == (1, 'Slate')
    img = k.image()
    check_slots_shown(k, img, themes, 1, 5, 0, builtin('slate')['words'])
    audit_picker(img, shown_cards(5, 0, themes), builtin('slate')['words'], 'five built-ins, slate')

    with Flushes(k) as f:                                                  # the same card again: nothing changes
        k.tap(*centre(1))
        k.run_ms(600)
    assert all(w * h <= 230 * 136 for _, _, _, w, h in f.rects)            # (only the press ring's band)
    assert k.link_get('dbg.theme')['repaints'] == 1

    restart(k, computer=False)                                             # no computer: slate is the neutral theme
    t = k.link_get('dbg.theme')
    assert theme_of(t) == dict(DEFAULT, id='slate', scheme='dark', sw=[0, 2, 1, 1], stored='slate')
    assert t['repaints'] == 0
    assert_healthy(k)
    check_golden(golden, 'm80fw_theme_fw_picker_graphite')                # (last: creating it skips the test)


def test_press_shows_a_muted_ring_on_the_band_only():
    k = Mass80(FW, sdcard='').boot()
    hello(k)
    hold_lit(k)
    open_picker(k)
    chrome_shown(k)
    g = builtin('graphite')['words']
    x, y = slot_xy(3)                                                      # ember (not the current theme)
    with Flushes(k) as f:
        k.touch_down(*centre(3))
        k.run_ms(300)
    assert k.image().getpixel((x - 5, y + 62)) == rgb_of(g, 'muted')       # a 3 px ring in muted while held
    area = sum(w * h for _, _, _, w, h in f.rects)
    assert 0 < area <= 8000, f'press ring repainted {area} px: {[r[1:] for r in f.rects]}'
    for _, fx, fy, w, h in f.rects:     # only the ring's band around ember's card (LVGL adds 1 px to an area)
        assert x - 6 <= fx and fx + w <= x + 225 and y - 6 <= fy and fy + h <= y + 131
        assert not (x + 8 <= fx and fx + w <= x + 210 and y + 8 <= fy and fy + h <= y + 116)   # never the card
    with Flushes(k) as f:
        k.touch_down(*INERT)                                               # slides off the card: not a pick
        k.run_ms(200)
        k.touch_up()
        k.run_ms(400)
    assert k.image().getpixel((x - 5, y + 62)) == rgb_of(g, 'bg')
    assert k.link_get('dbg.theme')['id'] == 'graphite'
    assert_healthy(k)


# ------------------------------------------------------------------------------------------------- alt themes
def test_alt_example_follows_the_builtins_and_an_alt_pick_is_not_stored(kb):
    t = act(kb, 'cache', '/t/alt.cbor')
    assert (t['id'], t['alt']) == ('graphite', 2)
    p = open_picker(kb)
    assert p['themes'] == list(THEMES) + ['tide', 'dawn']
    assert (p['page'], p['pages'], p['ring'], p['position']) == (1, 2, 0, '1 OF 2')
    assert p['slots'] == list(THEMES) + ['more']
    rects = tap_recorded(kb, centre(5))                                    # More: page 2
    assert_one_pass_in_box(rects, 'More 1 -> 2')
    p = page_state(kb)
    assert (p['page'], p['slots'], p['position']) == (2, ['tide', 'dawn', '', '', '', 'more'], '2 OF 2')
    stored = kb.link_get('dbg.theme')['stored']
    rects = tap_recorded(kb, centre(0))                                    # pick tide (no computer)
    assert_one_full_repaint(rects, 'pick tide')
    t = kb.link_get('dbg.theme')
    assert (t['id'], t['source'], t['stored'], t['colors']) == ('tide', 'pick', stored, 49)
    p = page_state(kb)
    # the fixture's tide has exactly slate's colours and switches: the ring goes by id, so Tide is ringed (not Slate)
    assert (p['ring'], p['row'], p['page']) == (5, 'Tide', 2)
    themes = [builtin(x) for x in THEMES] + [
        dict(id=e['id'], words=[w for w in alt_words(e)], sw=e['sw']) for e in fixture_alt()]
    check_slots_shown(kb, kb.image(), themes, 5, 7, 1, themes[5]['words'])
    save(kb, 'theme-page-alt-example-page-2-tide-ringed')
    rects = tap_recorded(kb, centre(5))                                    # More wraps to page 1
    assert_one_pass_in_box(rects, 'More 2 -> 1')
    assert page_state(kb)['page'] == 1
    close_picker(kb)
    restart(kb, computer=False)                                            # an alt pick does not survive a restart
    t = kb.link_get('dbg.theme')
    assert (t['id'], t['source'], t['stored']) == ('graphite', 'default', stored)


@pytest.mark.parametrize('name, n, first', [('n6', 6, 1), ('n7', 7, 2), ('n10', 10, 2), ('n14', 14, 3)])
def test_pages(kb, name, n, first):
    """Cards per page, the More tile's text, the first page shown and the wrap; a page change is one pass over the
    grid box and nothing else."""
    themes, ring = listed(name)
    assert len(themes) == n
    act(kb, 'cache', f'/t/{name}.cbor')
    top = LISTS[name][0]['words']
    p = open_picker(kb)
    pages = 1 if n <= 6 else (n + 4) // 5
    assert [t for t in p['themes']] == [t['id'] for t in themes] and p['ring'] == ring
    assert (p['page'], p['pages']) == (first, pages)
    page = first - 1
    for _ in range(pages):                                                 # every page once, then More wraps
        img = kb.image()
        check_slots_shown(kb, img, themes, ring, n, page, top)
        audit_picker(img, shown_cards(n, page, themes), top, f'{name} page {page + 1}')
        if pages == 1:
            assert p['position'] is None and 'more' not in page_state(kb)['slots']
            break
        rects = tap_recorded(kb, centre(5))
        assert_one_pass_in_box(rects, f'{name}: More on page {page + 1}')
        page = (page + 1) % pages
    assert page_state(kb)['page'] == first                                 # (wrapped from the last to the first)
    assert kb.link_get('dbg.theme')['id'] == LISTS[name][0]['id']        # paging picks nothing
    close_picker(kb)


def test_more_than_six_screens_for_the_owner(kb):
    """13 themes, the current one (Tide, round) on page 2 of 3, as the design's settings-theme-more."""
    themes, ring = listed('n13')
    act(kb, 'cache', '/t/n13.cbor')
    p = open_picker(kb)
    assert (p['page'], p['pages'], p['ring'], p['position']) == (2, 3, 5, '2 OF 3')
    save(kb, 'theme-page-13-themes-page-2')
    golden = kb.image()
    for pg in (3, 1):
        tap_recorded(kb, centre(5))
        assert page_state(kb)['page'] == pg
        save(kb, f'theme-page-13-themes-page-{pg}')
    close_picker(kb)
    check_golden(golden, 'm80fw_theme_fw_picker_more')


def test_list_change_while_open(kb):
    """An activation that changes the list redraws the grid; one that does not draws nothing."""
    act(kb, 'cache', '/t/n7.cbor')
    open_picker(kb)
    chrome_shown(kb)
    with Flushes(kb) as f:
        act(kb, 'cache', '/t/n7.cbor')
        kb.run_ms(500)
    assert f.rects == []
    with Flushes(kb) as f:
        act(kb, 'sync', '/t/n10.cbor')                                     # another theme too: one full repaint
        kb.run_ms(500)
    assert_one_full_repaint(f.rects, 'activation of n10 under the open picker')
    p = page_state(kb)
    assert p['themes'] == [t['id'] for t in listed('n10')[0]] and p['page'] == 2   # (the page is kept)
    close_picker(kb)


def test_ring_falls_back_to_an_equal_card_only_without_an_id(kb):
    """A section without "id" (applied, reported as ""): no card has its id, so the ring goes to the first card
    whose colours and switches equal the table in effect -- Paper here; one that looks like no card rings nothing.
    (A theme without an id gets no card of its own.)"""
    t = act(kb, 'cache', '/t/noid-paper.cbor')
    assert (t['id'], t['source'], t['colors']) == ('', 'section', 49)
    p = open_picker(kb)
    assert (p['themes'], p['ring'], p['row']) == (list(THEMES), 4, '')
    themes = [builtin(x) for x in THEMES]
    check_slots_shown(kb, kb.image(), themes, 4, 5, 0, builtin('paper')['words'])
    close_picker(kb)
    t = act(kb, 'cache', '/t/noid-frost.cbor')
    assert (t['id'], t['source']) == ('', 'section')
    p = open_picker(kb)
    assert (p['themes'], p['ring']) == (list(THEMES), None)
    img = kb.image()
    check_slots_shown(kb, img, themes, None, 5, 0, USER[4]['words'])       # no ring, no check anywhere
    audit_picker(img, shown_cards(5, 0, themes), USER[4]['words'], 'no id, like no card')
    close_picker(kb)


def check_points_without_link(img, theme_id, screen):
    """check_points with no computer: Home draws no link dot (the theme's bg there)."""
    tk = theme_colors(theme_id)
    pts = expected_points(screen)
    dot = pts.pop('ok', [])
    bad = [(key, xy, img.getpixel(xy), tk[key]) for key, xys in pts.items() for xy in xys if img.getpixel(xy) != tk[key]]
    bad += [('bg', xy, img.getpixel(xy), tk['bg']) for xy in dot if img.getpixel(xy) != tk['bg']]
    assert not bad, f'{theme_id}/{screen}: (token, point, shown, expected) {bad}'


# ------------------------------------------------------------------------------------------------- goldens, audits
@pytest.mark.parametrize('theme_id', ['paper', 'graphite'])
def test_home_stats_and_picker_by_section(kb, theme_id):
    """Graphite with no section, paper from the fixture's section: Home and Stats are the same frames as the theme
    seam's goldens (the same scene: a computer linked, so a HELLO first -- and its handshake activation, the real
    profile component's, before the test's own -- and a restart without one at the end, so the tests after this run
    with no computer again: any frame revives a link that had a HELLO), every filled area is a token; the Theme page's
    golden and audit."""
    hello(kb)
    kb.run_ms(300)                                                         # the handshake activation (neutral)
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': calendar.timegm((2026, 11, 12, 9, 41, 5)) * 1000, 'tz_min': 60})
    kb.link_event(SYSTEM, STATS, STATS_SAMPLE)                             # (the goldens' scene)
    if theme_id == 'paper':
        t = act(kb, 'cache', '/t/paper.cbor')
        assert (t['id'], t['source']) == ('paper', 'section')
    else:
        t = act(kb, 'cache', None)                                         # a host profile without a section
        assert (t['id'], t['source'], t['why']) == ('graphite', 'default', 'no_section')
    for screen, golden in (('home', 'm80fw_home'), ('stats', 'm80fw_stats')):
        show(kb, screen)
        dock_back(kb)
        kb.link_event(SYSTEM, STATS, STATS_SAMPLE)                         # fresh values: a sample goes stale after 3 s
        kb.run_ms(300)
        img = kb.image()
        check_points(img, theme_id, screen)
        check_all_filled_areas_are_tokens(img, theme_id, screen)
        assert kb.link_get('dbg.clock') == '10:41'
        compare_existing_golden(img, golden + ('_paper' if theme_id == 'paper' else ''))
    show(kb, 'home')
    open_picker(kb)
    themes = [builtin(x) for x in THEMES]
    words = builtin(theme_id)['words']
    img = kb.image()
    ring = THEMES.index(theme_id)
    check_slots_shown(kb, img, themes, ring, 5, 0, words)
    audit_picker(img, shown_cards(5, 0, themes), words, f'picker in {theme_id}')
    close_picker(kb)
    assert_healthy(kb)
    restart(kb, computer=False)
    if theme_id == 'paper':
        check_golden(img, 'm80fw_theme_fw_picker_paper')


def test_home_after_picking_paper_and_midnight(kb):
    """Screens for the owner: Home after a pick on the Theme page (no computer)."""
    act(kb, 'cache', None)
    for i, theme_id in ((4, 'paper'), (2, 'midnight')):
        open_picker(kb)
        rects = tap_recorded(kb, centre(i))
        assert_one_full_repaint(rects, f'pick {theme_id}')
        assert kb.link_get('dbg.theme')['id'] == theme_id
        close_picker(kb)
        show(kb, 'home')
        dock_back(kb)
        img = kb.image()
        check_points_without_link(img, theme_id, 'home')
        check_all_filled_areas_are_tokens(img, theme_id, 'home after the pick')
        save(kb, f'home-after-picking-{theme_id}')
    open_picker(kb)                                                        # back to graphite (stored) for what follows
    tap_recorded(kb, centre(0))
    close_picker(kb)
    assert kb.link_get('dbg.theme')['stored'] == 'graphite'


# ------------------------------------------------------------------------------------------------- determinism
def test_deterministic():
    """Two machines, the same inputs: the same frames, flushes and diagnostics through picks and page changes."""
    def run():
        k = Mass80(FW, sdcard='').boot()
        hello(k)
        hold_lit(k)
        out = []
        open_picker(k)
        for xy in (centre(3), centre(4), centre(0)):
            rects = tap_recorded(k, xy)
            out.append(([r[1:] for r in rects], k.image().tobytes(), k.link_get('dbg.theme'),
                        k.link_get('dbg.theme_page')))
        return out, k.m.dma2d.copies, k.m.panel.frames
    a, b = run(), run()
    assert a[1:] == b[1:]
    for x, y in zip(a[0], b[0]):
        assert x == y
