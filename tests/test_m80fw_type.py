"""Type roles on the custom firmware in the emulator (firmware/components/ui/include/ui_type.h, ui_fonts.h;
design/foundations/type.md): every role renders with its own face, size, line box and tracking; the theme switch
`typeface` swaps the word roles (text-s, text-m, clock-l, clock-s) between Geist and Alexandria inside the theme seam's
one full repaint and leaves the mono and numeral roles alone; digits in the text roles keep one advance; the Home clock
box and the ambient clock block repaint as the design says (clock.md, ambient-clock.md).

A font is identified two independent ways, each of which fails if a role silently falls back to another font: what
the device reports for the role fonts and for the labels on screen (GET dbg.type, read from the LVGL objects), and the
ink of known text in the frame against the box that text has in the expected font -- computed from the generator's
manifest (firmware/components/ui/fonts/fonts.json: every glyph's advance, box and offsets, the kerning) the way LVGL
lays a line out.
"""
import calendar
import json
import os
import numpy as np
import pytest
from m80fw_util import (ROOT, requires_fw, boot, hello, hold_lit, assert_healthy, theme_colors, CONTROL, SYSTEM,
                        TIME_SET, STATS)
from test_m80fw_theme_seam import Flushes, apply, assert_one_full_repaint, show, STATS_SAMPLE
from test_m80fw_power import fresh, dbg, wait_display

pytestmark = requires_fw

with open(os.path.join(ROOT, 'firmware', 'components', 'ui', 'fonts', 'fonts.json'), encoding='utf-8') as _f:
    MANIFEST = json.load(_f)['assets']
with open(os.path.join(ROOT, 'design', 'tokens', 'core.json'), encoding='utf-8') as _f:
    CORE = json.load(_f)
FACE = {'Geist': 'geist', 'Geist Mono': 'geistmono', 'Alexandria': 'alexandria'}
ROLES = list(CORE['type'])
WORDS = [r for r in ROLES if CORE['type'][r]['family'] == 'Geist']           # follow the typeface
T0 = calendar.timegm((2026, 11, 12, 9, 41, 5)) * 1000                        # Thursday 12 November 2026, 10:41 UTC+1
TZ = 60

# label key (ui_label_update, ui_label_key) -> role (components/home/screen_home.c: the clock, the date, the chip's
# name; screen_stats.c: the Stats screen's header, chip,
# the values and notes of its four positions and its no-computer title, design/screens/keyboard/stats.md)
LABEL_ROLES = {'clock': 'clock-l', 'date': 'mono-s', 'link': 'mono-s', 'stats_title': 'mono-s', 'stats_chip': 'mono-s',
               'stat1_value': 'num-l', 'stat2_value': 'num-l', 'stat3_value': 'num-l', 'stat4_value': 'num-l',
               'stat1_note': 'mono-s', 'stat2_note': 'mono-s', 'stat3_note': 'mono-s', 'stat4_note': 'mono-s',
               'stats_empty': 'text-m'}


def asset_id(role, typeface):
    family = CORE['type'][role]['family']
    family = CORE['typeface'][typeface].get(family, family)
    return '%s %s' % (FACE[family], role)


def kern(a, left, right):
    k = a['kern']
    if not k:
        return 0
    lc = k['classes'].get('%04X' % left, [0, 0])[0]
    rc = k['classes'].get('%04X' % right, [0, 0])[1]
    return k['values'][(lc - 1) * k['right_cnt'] + (rc - 1)] * k['scale'] // 16 if lc and rc else 0


def layout(aid, text):
    """(run width, ink box (x0, y0, x1, y1) relative to the line's top left) of one line, as LVGL draws it."""
    a = MANIFEST[aid]
    base = a['line'] - a['base_line']                                        # baseline from the top of the line
    pen, box = 0, [1 << 30, 1 << 30, -(1 << 30), -(1 << 30)]
    for i, ch in enumerate(text):
        adv, w, h, ox, oy = a['metrics']['%04X' % ord(ch)]
        if i + 1 < len(text):
            adv += kern(a, ord(ch), ord(text[i + 1]))
        if w * h:
            box = [min(box[0], pen + ox), min(box[1], base - oy - h), max(box[2], pen + ox + w),
                   max(box[3], base - oy)]
        pen += (adv + 8) >> 4
        if i + 1 < len(text):
            pen += a['tracking']
    return pen, tuple(box)


def ink(img, region):
    """Bounding box of every pixel in region (x0, y0, x1, y1) that differs from the region's top-left pixel."""
    x0, y0, x1, y1 = region
    a = np.asarray(img.convert('RGB'), dtype=np.int32)[y0:y1, x0:x1]
    m = (a != a[0, 0]).any(axis=2)
    ys, xs = np.nonzero(m)
    assert len(xs), f'nothing drawn in {region}'
    return (x0 + int(xs.min()), y0 + int(ys.min()), x0 + int(xs.max()) + 1, y0 + int(ys.max()) + 1), m


# LVGL 9.2 invalidates one pixel more than an object's area on the right and at the bottom (lv_obj_get_transformed_area
# turns the inclusive x2 / y2 into exclusive ones and keeps them), so a repainted box is (w + 1) x (h + 1).
LVGL_INV = 1


def repaint_box(x0, y0, x1, y1):
    """What LVGL repaints for an object occupying [x0, x1) x [y0, y1)."""
    return (x0, y0, x1 + LVGL_INV, y1 + LVGL_INV)


def check_repaint(rects, box, what):
    """The flushes tile exactly `box` (x0, y0, x1, y1), once."""
    assert rects, f'{what}: nothing repainted'
    assert all(box[0] <= x and box[1] <= y and x + w <= box[2] and y + h <= box[3] for x, y, w, h in rects), \
        f'{what}: {rects} outside {box}'
    assert sum(w * h for x, y, w, h in rects) == (box[2] - box[0]) * (box[3] - box[1]), f'{what}: {rects}'
    assert (min(x for x, _, _, _ in rects), min(y for _, y, _, _ in rects), max(x + w for x, _, w, _ in rects),
            max(y + h for _, y, _, h in rects)) == box, f'{what}: {rects} do not cover {box}'


def check_box(got, want, what, tol=1):
    assert all(abs(g - w) <= tol for g, w in zip(got, want)), f'{what}: ink {got}, expected {want} (+-{tol})'


# Known text on screen: (screen, name, region around it, role, text, placement). Placement: ('centre', x, y, w) for a
# label centred in a box of width w at (x, y); ('at', x, y) for a label at a known position; None: only the ink's
# size is checked (position depends on the card layout). Region and placement may depend on the theme's tile-style
# ({'tinted': ..., 'glyph': ...}: the Stats value line is at (32, 80) in a card, (16, 84) in a row).
ELEMENTS = [
    ('home', 'clock', (16, 140, 464, 276), 'clock-l', '10:41', ('centre', 16, 140, 448)),
    ('home', 'date', (16, 286, 464, 310), 'mono-s', 'THURSDAY 12 NOVEMBER', ('centre', 16, 288, 448)),
    # the chip's name (HELLO without a host_name: "COMPUTER"), centred with its dot: 8 + 8 + 71 px from x 196, y 16
    ('home', 'chip', (208, 14, 464, 42), 'mono-s', 'COMPUTER', ('at', 212, 18)),
    ('stats', 'title', (12, 16, 200, 44), 'mono-s', 'SYSTEM', ('at', 16, 18)),
    ('stats', 'cpu label', (24, 56, 200, 82), 'mono-s', 'CPU', ('at', 32, 60)),
    ('stats', 'cpu value', {'tinted': (24, 82, 84, 124), 'glyph': (8, 86, 68, 128)}, 'num-l', '12',
     {'tinted': ('at', 32, 80), 'glyph': ('at', 16, 84)}),
]


def expected_box(aid, text, placement):
    width, (x0, y0, x1, y1) = layout(aid, text)
    if placement is None:
        return None, (x1 - x0, y1 - y0)
    if placement[0] == 'centre':
        _, bx, by, bw = placement
        left = bx + (bw - width) // 2
        return (left + x0, by + y0, left + x1, by + y1), (x1 - x0, y1 - y0)
    _, lx, ly = placement
    return (lx + x0, ly + y0, lx + x1, ly + y1), (x1 - x0, y1 - y0)


def check_elements(kb, typeface, what):
    """Every known text draws with its role's font in this typeface: position and size of its ink."""
    masks = {}
    style = 'tinted' if kb.link_get('dbg.theme')['sw'][0] == 1 else 'glyph'
    for screen in ('home', 'stats'):
        show(kb, screen)
        img = kb.image()
        for scr, name, region, role, text, placement in ELEMENTS:
            if scr != screen:
                continue
            region = region[style] if isinstance(region, dict) else region
            placement = placement[style] if isinstance(placement, dict) else placement
            aid = asset_id(role, typeface)
            got, mask = ink(img, region)
            want, size = expected_box(aid, text, placement)
            if want:
                check_box(got, want, f'{what}: {name} ({aid})')
            gsize = (got[2] - got[0], got[3] - got[1])
            assert all(abs(g - w) <= 1 for g, w in zip(gsize, size)), f'{what}: {name} ({aid}) ink {gsize}, ' \
                                                                       f'expected {size}'
            masks[name] = mask
    show(kb, 'home')
    return masks


def check_dbg_type(kb, typeface):
    t = kb.link_get('dbg.type')
    assert t['typeface'] == {'geist': 0, 'alexandria': 1}[typeface]
    for role in ROLES:
        aid = asset_id(role, typeface)
        a, r = MANIFEST[aid], t['roles'][role]
        assert r['font'] == aid, (role, r)
        assert (r['line'], r['base'], r['ls']) == (a['line'], a['base_line'], a['tracking']), (role, r)
        assert r['digits'] == [(a['metrics']['%04X' % c][0] + 8) >> 4 for c in range(0x30, 0x3A)], (role, r)
        assert r['colon'] == (a['metrics']['003A'][0] + 8) >> 4
        assert r['shy'] == ((a['metrics']['00AD'][0] + 8) >> 4 if '00AD' in a['metrics'] else -1), (role, r)
    labels = t['labels']
    for key, role in LABEL_ROLES.items():
        assert labels[key] == [asset_id(role, typeface), CORE['type'][role]['tracking']], (key, labels.get(key))
    return t


# ------------------------------------------------------------------------------------------------- one device
@pytest.fixture(scope='module')
def kb():
    kb = boot()
    hello(kb)
    hold_lit(kb)                                        # ON, no pixel shift, no static watchdog (m80fw_util)
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0, 'tz_min': TZ})
    kb.link_event(SYSTEM, STATS, STATS_SAMPLE)
    kb.run_ms(1000)
    for screen in ('stats', 'home'):                    # (every keyed label refreshed once)
        show(kb, screen)
    return kb


def test_every_role_renders_with_its_face(kb):
    """Graphite (typeface geist): the role fonts and every published label are the expected assets with the role's
    line box, baseline and tracking, and known text in the frame has exactly that font's ink."""
    assert_healthy(kb)
    check_dbg_type(kb, 'geist')
    check_elements(kb, 'geist', 'graphite')


def test_typeface_switch_repaints_once_and_changes_words_only(kb):
    """Slate (typeface alexandria): one full repaint; the word roles -- and every word label -- draw Alexandria, the
    mono and numeral roles keep Geist Mono, pixel for pixel; back to graphite: one repaint, Geist again."""
    show(kb, 'home')
    geist_masks = check_elements(kb, 'geist', 'graphite')
    repaints = kb.link_get('dbg.theme')['repaints']
    assert_one_full_repaint(apply(kb, 'slate'), 'apply slate (typeface alexandria)')
    assert kb.link_get('dbg.theme')['repaints'] == repaints + 1
    t = check_dbg_type(kb, 'alexandria')
    assert {r for r in ROLES if t['roles'][r]['font'].startswith('alexandria ')} == set(WORDS)
    alex_masks = check_elements(kb, 'alexandria', 'slate')
    for name in ('clock',):                                 # words: another face
        assert geist_masks[name].shape != alex_masks[name].shape or (geist_masks[name] != alex_masks[name]).any()
    for name in ('date', 'chip', 'title', 'cpu label', 'cpu value'):   # mono and numerals (Home's date and chip are
        assert np.array_equal(geist_masks[name], alex_masks[name]), name   # type.mono-s): the same glyphs and pixels
    assert_one_full_repaint(apply(kb, 'graphite'), 'apply graphite (typeface geist)')
    check_dbg_type(kb, 'geist')
    check_elements(kb, 'geist', 'graphite again')
    assert_healthy(kb)


def test_typeface_alone_is_a_change_and_reapplying_is_not(kb):
    """Paper keeps geist: from slate the words switch back in the one repaint; paper again draws nothing."""
    apply(kb, 'slate')
    assert kb.link_get('dbg.type')['typeface'] == 1
    assert_one_full_repaint(apply(kb, 'paper'), 'apply paper from slate')
    check_dbg_type(kb, 'geist')
    assert apply(kb, 'paper', settle_ms=400) == []
    apply(kb, 'graphite')


def test_text_roles_keep_one_digit_advance(kb):
    """Digits in type.text-s and type.text-m are tabular in both typefaces (the clock's are not); in the frame, the
    date with "12" and with "19" takes exactly the same room."""
    t = kb.link_get('dbg.type')
    for role in ('text-s', 'text-m', 'mono-s', 'mono-m', 'num-m', 'num-l'):
        assert len(set(t['roles'][role]['digits'])) == 1, (role, t['roles'][role])
    assert len(set(t['roles']['clock-l']['digits'])) > 4               # proportional figures
    apply(kb, 'slate')
    t = kb.link_get('dbg.type')
    for role in ('text-s', 'text-m'):
        assert t['roles'][role]['font'].startswith('alexandria') and len(set(t['roles'][role]['digits'])) == 1
    apply(kb, 'graphite')
    show(kb, 'home')
    before, _ = ink(kb.image(), (16, 286, 464, 310))
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0 + 7 * 86400 * 1000, 'tz_min': TZ})   # Thursday 19 November
    kb.run_ms(600)
    assert kb.link_get('dbg.ui')['date'] == 'THURSDAY 19 NOVEMBER'
    after, _ = ink(kb.image(), (16, 286, 464, 310))
    assert before == after, (before, after)
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0, 'tz_min': TZ})
    kb.run_ms(600)


def test_clock_box_repaints_whole_box_once_a_minute(kb):
    """The minute changes on the minute and the whole 448 x 136 time box repaints once -- nothing else, nothing
    more (clock.md "Repaint cost": 60,928 px; LVGL adds its one pixel right and bottom: 449 x 137)."""
    show(kb, 'home')
    t_end = kb.ms + 12000
    while not kb.link_get('dbg.power')['chrome_hidden']:   # (the dock hides 10 s after the last touch: not now)
        assert kb.ms < t_end
        kb.run_ms(250)
    kb.run_ms(500)
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': calendar.timegm((2026, 11, 12, 9, 41, 58)) * 1000, 'tz_min': TZ})
    kb.run_ms(300)
    assert kb.link_get('dbg.clock') == '10:41'
    with Flushes(kb) as f:
        kb.run_ms(3000)
    assert kb.link_get('dbg.clock') == '10:42'
    check_repaint([r[1:] for r in f.rects], repaint_box(16, 140, 16 + 448, 140 + 136), 'minute change')
    img = kb.image()
    want, _ = expected_box(asset_id('clock-l', 'geist'), '10:42', ('centre', 16, 140, 448))
    check_box(ink(img, (16, 140, 464, 276))[0], want, 'clock 10:42')
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------- ambient clock
def test_ambient_block_geist_and_its_repaints():
    """The ambient clock under slate (typeface alexandria): Geist clock-s all the same, centred in its 208 x 78
    block inside the 16 px margins; a minute repaints exactly the block, a move only the old and the new block."""
    kb = fresh(dim_after_s=5, off_after_s=10, always_on_clock=True)
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0, 'tz_min': TZ})
    assert kb.link_set('dbg.theme', {'id': 'slate'}) == {}
    wait_display(kb, 'dim', 'timer', timeout_ms=6000)
    wait_display(kb, 'ambient', 'timer', timeout_ms=6000)
    kb.run_ms(3000)                                     # (the refresh pass runs first: 1.5 s)
    d = dbg(kb)
    assert d['ambient'] and d['ambient_text'] == '10:41'

    def block_ok(d):
        x, y = d['ambient_x'], d['ambient_y']
        assert 16 <= x <= 256 and 16 <= y <= 386, (x, y)
        want, _ = expected_box(asset_id('clock-s', 'geist'), d['ambient_text'], ('centre', x, y, 208))
        check_box(ink(kb.image(), (0, 0, 480, 480))[0], want, 'ambient ' + d['ambient_text'])
        return (x, y, x + 208, y + 78)

    block = block_ok(d)
    # a minute, half-way between two moves (moves every 30 s of uptime)
    if 30000 - kb.ms % 30000 < 9000:
        kb.run_ms(30000 - kb.ms % 30000 + 1500)
        block = block_ok(dbg(kb))
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': calendar.timegm((2026, 11, 12, 9, 41, 57)) * 1000, 'tz_min': TZ})
    kb.run_ms(300)
    with Flushes(kb) as f:
        kb.run_ms(4000)
    d = dbg(kb)
    assert d['ambient_text'] == '10:42' and block_ok(d) == block, (d, block)
    check_repaint([r[1:] for r in f.rects], repaint_box(*block), 'ambient minute change')
    # a move: the old and the new block, nothing else (they overlap: LVGL joins them into one area)
    with Flushes(kb) as f:
        kb.run_ms(30000 - kb.ms % 30000 + 1500)
    new = block_ok(dbg(kb))
    assert new != block
    union = repaint_box(min(block[0], new[0]), min(block[1], new[1]), max(block[2], new[2]), max(block[3], new[3]))
    rects = [r[1:] for r in f.rects]
    assert rects and all(union[0] <= x and union[1] <= y and x + w <= union[2] and y + h <= union[3]
                         for x, y, w, h in rects), (union, rects)
    covered = sum(w * h for x, y, w, h in rects)
    assert 209 * 79 < covered <= min(2 * 209 * 79, (union[2] - union[0]) * (union[3] - union[1])), (covered, rects)
    assert_healthy(kb)
