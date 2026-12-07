"""The vendored fonts and the measured flash size of the keyboard bitmap fonts (m80design.fontsize)."""
import hashlib
import json
import os
import subprocess
import sys

import pytest

from m80design import fontsize, sfnt
from m80design.resolve import parse_glyph_set

from conftest import ROOT

GEN = os.path.join(ROOT, 'tools', 'gen_tokens.py')
FONTS = os.path.join(ROOT, 'design', 'assets', 'fonts')


@pytest.fixture(scope='session')
def rows(core):
    return fontsize.measure_all(core, ROOT)


@pytest.fixture(scope='session')
def measured():
    with open(os.path.join(ROOT, fontsize.MEASURED)) as f:
        return json.load(f)


def gen(*args):
    return subprocess.run([sys.executable, '-I', GEN, '--font-budget', *args], capture_output=True, text=True)


# ---- the vendored files --------------------------------------------------------------------------------------------

def test_vendored_files_match_sha256sums():
    with open(os.path.join(FONTS, 'SHA256SUMS')) as f:
        sums = [line.split() for line in f if line.strip()]
    assert {name for _, name in sums} >= {os.path.relpath(os.path.join(ROOT, p), FONTS)
                                          for p in fontsize.FONT_FILES.values()}
    for digest, name in sums:
        with open(os.path.join(FONTS, name), 'rb') as f:
            assert hashlib.sha256(f.read()).hexdigest() == digest, name
    for face, path in fontsize.FONT_FILES.items():
        assert os.path.isfile(os.path.join(os.path.dirname(os.path.join(ROOT, path)), 'OFL.txt')), face


@pytest.mark.parametrize('face', sorted(fontsize.FONT_FILES))
def test_variable_font_has_the_weights_the_design_uses(face, core):
    f = sfnt.Font(os.path.join(ROOT, fontsize.FONT_FILES[face]))
    assert f.name(1) == face
    (tag, lo, _, hi), = f.axes()
    assert tag == 'wght'
    used = {t['weight'] for t in core['type'].values() if t['family'] == face}
    used |= {t['weight'] for t in core['type'].values()
             for subs in core['typeface'].values() if subs.get(t['family']) == face}
    if face in ('Geist', 'Geist Mono'):  # the desktop app uses every weight token
        used |= set(core['weight'].values())
    assert used and all(lo <= w <= hi for w in used), (face, used, lo, hi)
    named = {v['wght'] for _, v in f.instances()}
    assert used <= named, 'weights %s are not named instances of %s' % (sorted(used - named), face)


@pytest.mark.parametrize('face', sorted(fontsize.FONT_FILES))
def test_font_covers_its_glyph_sets(face, core):
    cps = sfnt.Font(os.path.join(ROOT, fontsize.FONT_FILES[face])).codepoints()
    for a in fontsize.assets(core):
        if a['face'] == face:
            missing = parse_glyph_set(core['glyph-sets'][a['glyphs']]) - cps - set(fontsize.EMPTY_OK)
            assert not missing, (a['id'], sorted('U+%04X' % c for c in missing))


def test_sfnt_rejects_a_non_font(tmp_path):
    p = tmp_path / 'x.ttf'
    p.write_bytes(b'<html>not a font</html>')
    with pytest.raises(sfnt.FontError):
        sfnt.Font(str(p))


# ---- the measurement -----------------------------------------------------------------------------------------------

def test_assets_are_every_token_plus_the_typeface_substitutes(core):
    ids = [a['id'] for a in fontsize.assets(core)]
    assert ids[:8] == ['%s %s' % (k, t['family']) for k, t in core['type'].items()]
    assert ids[8:] == ['text-s Alexandria', 'text-m Alexandria', 'clock-l Alexandria', 'clock-s Alexandria']


def test_total_is_under_the_ceiling(rows, core):
    target, ceiling = fontsize.budget(core)
    assert (target, ceiling) == (400 * 1024, 600 * 1024)
    assert sum(r['bytes'] for r in rows) <= ceiling


def test_each_asset_matches_measured_json(rows, measured):
    assert measured['tolerance-pct'] == 2
    assert fontsize.compare(rows, measured) == []
    assert measured['total'] == sum(a['bytes'] for a in measured['assets'].values())


def test_compare_reports_a_size_change(rows, measured):
    doc = json.loads(json.dumps(measured))
    doc['assets']['num-l Geist Mono']['bytes'] = int(doc['assets']['num-l Geist Mono']['bytes'] * 1.05)
    del doc['assets']['clock-s Alexandria']
    problems = fontsize.compare(rows, doc)
    assert any(p.startswith('num-l Geist Mono:') for p in problems)
    assert any(p.startswith('clock-s Alexandria:') and 'missing' in p for p in problems)


def test_numeric_and_clock_digits_are_tabular(rows):
    tab = [r for r in rows if r['glyphs'] in fontsize.TABULAR_SETS]
    assert len(tab) == 6
    assert all(r['tabular'] for r in tab), [r['id'] for r in tab if not r['tabular']]
    # Geist and Alexandria digits are proportional by default: their clock glyphs are drawn with tnum
    assert {r['id'] for r in tab if r['tnum']} == {'clock-l Geist', 'clock-s Geist', 'clock-l Alexandria',
                                                   'clock-s Alexandria'}


def test_byte_formula(rows, core):
    assert fontsize.HEADER == 36 + 20 + 8  # lv_font_t + lv_font_fmt_txt_dsc_t + reserved glyph id 0
    for r in rows:
        cps = parse_glyph_set(core['glyph-sets'][r['glyphs']])
        assert r['count'] == len(cps)
        assert r['descriptors'] == 8 * r['count']
        assert r['overhead'] == fontsize.HEADER + fontsize.cmap_bytes(cps)
        assert r['bytes'] == r['bitmap'] + r['descriptors'] + r['overhead']
    # only Geist lacks a Latin-1 code point, the invisible soft hyphen, costed as an empty glyph
    assert {r['id']: r['empty'] for r in rows if r['empty']} == {'text-s Geist': ['U+00AD'],
                                                                 'text-m Geist': ['U+00AD']}


def test_cmap_bytes():
    assert fontsize.cmap_bytes(range(0x30, 0x3B)) == 24  # clock: one run
    assert fontsize.cmap_bytes(list(range(0x20, 0x7F)) + list(range(0xA0, 0x100))) == 48  # latin1: two runs
    # numeric: '+' to ':' is one run; space, %, degree and em dash share a sparse list
    assert fontsize.cmap_bytes([0x20, 0x25, *range(0x2B, 0x3B), 0xB0, 0x2014]) == 24 + 24 + 2 * 4


def test_a_code_point_the_face_lacks_is_an_error(core):
    a = dict(fontsize.assets(core)[0], glyphs_spec='U+0041,U+4E00')
    with pytest.raises(fontsize.FontSizeError, match='U\\+4E00'):
        fontsize.measure(a, fontsize._Faces(ROOT))


# ---- tools/gen_tokens.py --font-budget -----------------------------------------------------------------------------

def test_tool_passes_with_the_real_budget(measured):
    p = gen()
    assert p.returncode == 0, p.stdout + p.stderr
    assert 'clock-l' in p.stdout and '{:,}'.format(measured['total']) in p.stdout


def test_tool_fails_when_the_ceiling_is_below_the_total(measured):
    p = gen('--ceiling', str(measured['total'] - 1))
    assert p.returncode == 1
    assert 'over the ceiling' in p.stdout


def test_write_measured_needs_font_budget():
    p = subprocess.run([sys.executable, '-I', GEN, '--write-measured'], capture_output=True, text=True)
    assert p.returncode == 2
