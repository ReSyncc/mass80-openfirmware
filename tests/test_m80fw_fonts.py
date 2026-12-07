"""The keyboard's generated bitmap fonts (firmware/components/ui/fonts, gen_fonts.py) against the design:
design/tokens/core.json "type" (roles, sizes, weights, line boxes, glyph sets, the typeface substitution),
design/assets/fonts/README.md (weight axis, tnum in the text sets and not in the clock sets, the soft hyphen) and the
flash budget. Reads the generator's manifest (fonts.json) and the committed C files; no firmware needed. That the
firmware draws each role with these fonts is tests/test_m80fw_type.py.
"""
import hashlib
import json
import os
import re
import subprocess
import sys
import pytest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..'))
FONTS = os.path.join(ROOT, 'firmware', 'components', 'ui', 'fonts')
DIGITS = ['%04X' % c for c in range(0x30, 0x3A)]


def load(rel):
    with open(os.path.join(ROOT, rel), encoding='utf-8') as f:
        return json.load(f)


CORE = load('design/tokens/core.json')
MANIFEST = load('firmware/components/ui/fonts/fonts.json')
ASSETS = MANIFEST['assets']
FACE = {'Geist': 'geist', 'Geist Mono': 'geistmono', 'Alexandria': 'alexandria'}


def glyph_set(name):
    out = set()
    for item in CORE['glyph-sets'][name].split(','):
        lo, _, hi = item[2:].partition('-')
        out.update(range(int(lo, 16), int(hi or lo, 16) + 1))
    return out


def expected_assets():
    """(id, token, family) in the design's order (design/tools/m80design/fontsize.py assets())."""
    out = [('%s %s' % (FACE[t['family']], k), k, t['family']) for k, t in CORE['type'].items()]
    for subs in CORE['typeface'].values():
        out += [('%s %s' % (FACE[subs[t['family']]], k), k, subs[t['family']]) for k, t in CORE['type'].items()
                if t['family'] in subs]
    return out


def test_twelve_assets_one_per_role_and_face():
    want = expected_assets()
    assert len(want) == 12
    assert list(ASSETS) == [w[0] for w in want]
    for aid, token, family in want:
        a, t = ASSETS[aid], CORE['type'][token]
        assert (a['token'], a['family'], a['weight'], a['size'], a['line'], a['tracking'], a['glyphs']) == \
            (token, family, t['weight'], t['size'], t['line'], t['tracking'], t['glyphs']), aid
        assert a['symbol'] == 'm80_font_%s_%s' % (FACE[family], token.replace('-', '_'))
        assert os.path.isfile(os.path.join(FONTS, a['symbol'] + '.c'))
    # mono and numeral roles exist once (never substituted); word roles twice
    assert sorted(a['token'] for a in ASSETS.values() if a['family'] == 'Alexandria') == \
        ['clock-l', 'clock-s', 'text-m', 'text-s']


def test_glyph_sets_complete():
    for aid, a in ASSETS.items():
        cps = {int(k, 16) for k in a['metrics']}
        assert cps == glyph_set(a['glyphs']), aid
        assert a['count'] == len(cps) == {'latin1': 191, 'ascii-plus': 98, 'numeric': 20, 'clock': 12}[a['glyphs']]
        # every glyph draws ink, except the space-like ones and the soft hyphen
        blank = {k for k, m in a['metrics'].items() if m[1] * m[2] == 0}
        assert blank <= {'0020', '00A0', '00AD'}, (aid, blank)


def test_soft_hyphen_is_empty_with_zero_advance_in_geist():
    for aid in ('geist text-s', 'geist text-m'):
        assert ASSETS[aid]['metrics']['00AD'] == [0, 0, 0, 0, 0]
        assert ASSETS[aid]['empty'] == ['U+00AD']
    for aid, a in ASSETS.items():
        if aid not in ('geist text-s', 'geist text-m'):
            assert a['empty'] == [], aid               # Alexandria has its own soft hyphen; the rest lack nothing


def test_text_sets_have_tabular_digits_clock_sets_proportional():
    for aid, a in ASSETS.items():
        digits = [a['metrics'][d][0] for d in DIGITS]
        if a['glyphs'] == 'latin1':
            assert a['tnum'] is True, aid              # shaped with the OpenType tnum feature
            assert len(set(digits)) == 1, (aid, digits)
        elif a['family'] == 'Geist Mono':
            assert a['tnum'] is False and len(set(digits)) == 1, aid
        else:
            assert a['glyphs'] == 'clock' and a['tnum'] is False, aid
            assert len(set(digits)) >= 5, (aid, digits)   # proportional figures: 1 is much narrower than 0
            assert a['metrics']['0031'][0] < 0.75 * a['metrics']['0030'][0], aid


def test_tnum_advances_as_the_design_measured():
    # design/assets/fonts/README.md: with tnum every digit has one advance -- Geist SemiBold 136: 1358/16 px; and
    # the clock without tnum: Geist's 136 px digits run from 58 to 93 px
    clock = ASSETS['geist clock-l']['metrics']
    assert round(min(clock[d][0] for d in DIGITS) / 16) == 58
    assert round(max(clock[d][0] for d in DIGITS) / 16) == 93


def kern(a, left, right):
    k = a['kern']
    if not k:
        return 0
    lc, rc = k['classes'].get(left, [0, 0])[0], k['classes'].get(right, [0, 0])[1]
    if not lc or not rc:
        return 0
    return k['values'][(lc - 1) * k['right_cnt'] + (rc - 1)] * k['scale'] // 16


def run_width(a, text):
    """The run's width as LVGL lays it out: advances (+ kerning) rounded per glyph, tracking between glyphs."""
    w = 0
    for i, ch in enumerate(text):
        adv = a['metrics']['%04X' % ord(ch)][0]
        if i + 1 < len(text):
            adv += kern(a, '%04X' % ord(ch), '%04X' % ord(text[i + 1]))
        w += (adv + 8) >> 4
    return w + a['tracking'] * (len(text) - 1)


def test_digits_never_kern_in_tabular_sets():
    for aid, a in ASSETS.items():
        if a['glyphs'] == 'clock':
            continue
        for l in DIGITS:
            for r in DIGITS:
                assert kern(a, l, r) == 0, (aid, l, r)


def test_clock_widths_as_in_the_design():
    # design/foundations/type.md: "10:41" at type.clock-l is about 301 px in Geist and 287 px in Alexandria (the
    # design's figure counts the trailing tracking, which the firmware's centring does not: + 6 px)
    assert abs(run_width(ASSETS['geist clock-l'], '10:41') - (301 + 6)) <= 2
    assert abs(run_width(ASSETS['alexandria clock-l'], '10:41') - (287 + 6)) <= 2


def test_line_box_and_baseline():
    """line_height is the token's line; the baseline sits where a browser puts it in that box (hhea ascent and descent
    rounded, the half-leading floored on top) -- the vertical position of the design's reference renders."""
    for aid, a in ASSETS.items():
        base_from_top = (a['line'] + a['ascent'] - a['descent']) // 2
        assert a['base_line'] == a['line'] - base_from_top, aid
        assert 0 < base_from_top <= a['line'], aid
        # nothing in the set reaches more than a quarter line outside the box (LVGL draws that much outside a label)
        for k, (adv, w, h, ox, oy) in a['metrics'].items():
            if w * h:
                top = base_from_top - (oy + h)
                bottom = base_from_top - oy
                assert top >= -a['line'] // 4 and bottom <= a['line'] + a['line'] // 4, (aid, k)
    assert ASSETS['geist text-s']['base_line'] == 5 and ASSETS['geist clock-l']['base_line'] == 20


def test_c_files_match_the_manifest():
    for aid, a in ASSETS.items():
        with open(os.path.join(FONTS, a['symbol'] + '.c'), encoding='utf-8') as f:
            src = f.read()
        assert 'const lv_font_t %s = {' % a['symbol'] in src
        assert '.line_height = %d,' % a['line'] in src and '.base_line = %d,' % a['base_line'] in src
        assert '.bpp = 4,' in src and '.bitmap_format = 0,' in src
        dsc = re.findall(r'\.adv_w = (\d+), \.box_w = (\d+), \.box_h = (\d+), \.ofs_x = (-?\d+), \.ofs_y = (-?\d+)\}, '
                         r'/\* U\+([0-9A-F]{4})', src)
        assert len(dsc) == a['count'], aid
        for adv, w, h, ox, oy, cp in dsc:
            assert a['metrics'][cp] == [int(adv), int(w), int(h), int(ox), int(oy)], (aid, cp)
        nbytes = len(re.findall(r'0x[0-9a-f]{2}', src.split('glyph_bitmap[] = {')[1].split('};')[0]))
        assert nbytes == a['bitmap'], aid
        assert 'SIL Open Font License 1.1' in src


def test_sources_are_the_vendored_fonts():
    sums = {}
    with open(os.path.join(ROOT, 'design', 'assets', 'fonts', 'SHA256SUMS')) as f:
        for line in f:
            h, name = line.split()
            sums['design/assets/fonts/' + name] = h
    for family, src in MANIFEST['sources'].items():
        assert sums[src['file']] == src['sha256'], family
        with open(os.path.join(ROOT, src['file']), 'rb') as f:
            assert hashlib.sha256(f.read()).hexdigest() == src['sha256']


def test_bitmaps_close_to_the_design_estimate():
    """The design side's measurement (design/assets/fonts/measured.json) rasterises the same way; the bitmaps agree
    within 3 % (the design measured the clock sets with tnum digits, the firmware draws them proportional, as the
    design's own README asks: up to 2.1 % fewer bitmap bytes)."""
    measured = load('design/assets/fonts/measured.json')['assets']
    for aid, a in ASSETS.items():
        m = measured['%s %s' % (a['token'], a['family'])]
        assert abs(a['bitmap'] - m['bitmap']) <= 0.03 * m['bitmap'], (aid, a['bitmap'], m['bitmap'])
    budget = CORE['font-budget']
    assert sum(a['bitmap'] for a in ASSETS.values()) < budget['target']


def rasteriser():
    try:
        from PIL import __version__ as pil, features
    except ImportError:
        return None
    if not features.check('raqm'):
        return None
    return 'Pillow %s, FreeType %s, raqm %s, HarfBuzz %s' % (pil, features.version('freetype2'),
                                                             features.version('raqm'), features.version('harfbuzz'))


def test_generator_reproduces_the_committed_files():
    have = rasteriser()
    if have != MANIFEST['rasteriser']:
        pytest.skip('rasteriser %r, the fonts were made with %r' % (have, MANIFEST['rasteriser']))
    r = subprocess.run([sys.executable, os.path.join(FONTS, 'gen_fonts.py'), '--check'], capture_output=True,
                       text=True, timeout=600)
    assert r.returncode == 0, r.stdout + r.stderr


ELF = os.path.join(ROOT, 'firmware', 'build', 'm80fw.elf')


@pytest.mark.skipif(not os.path.exists(ELF), reason='firmware/build/m80fw.elf not built')
def test_linked_fonts_within_budget_and_no_builtin_face():
    """In the built image: all twelve assets, together under the design's 400 KB target (and so the 600 KB ceiling);
    no LVGL built-in face (Montserrat) left -- only UNSCII 8, LVGL's mandatory default font, which nothing draws."""
    sys.path.insert(0, FONTS)
    try:
        import measure_fonts
    finally:
        sys.path.remove(FONTS)
    sizes = measure_fonts.measure(ELF)
    total = 0
    for aid, a in ASSETS.items():
        linked = sizes.get(a['symbol'] + '.c', 0)
        assert linked >= a['bitmap'] + 8 * a['count'], (aid, linked)         # bitmap + descriptors at least
        total += linked
    assert total <= CORE['font-budget']['target'], total
    builtin = {k for k in sizes if k.startswith('lv_font_') and k != 'lv_font_fmt_txt.c'}
    assert builtin == {'lv_font_unscii_8.c'}, builtin
    assert sizes['lv_font_unscii_8.c'] < 2048
