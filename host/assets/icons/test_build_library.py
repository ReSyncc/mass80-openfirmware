"""Tests for host/assets/icons/library.json and build_library.py. Offline.

    .venv/bin/python -I -m pytest host/assets/icons -q -p no:cacheprovider
"""
import json
import os
import subprocess
import sys

import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
sys.path.insert(0, HERE)
import build_library as bl  # noqa: E402

with open(os.path.join(HERE, 'library.json'), encoding='utf-8') as f:
    LIB = json.load(f)
with open(os.path.join(ROOT, 'docs/contracts/deck/fixtures/library_test.json'), encoding='utf-8') as f:
    FIXTURE = json.load(f)
BY_ID = {i['id']: i for i in LIB['icons']}


def test_check_passes():
    r = subprocess.run([sys.executable, '-I', os.path.join(HERE, 'build_library.py'), '--check'],
                       capture_output=True, text=True)
    assert r.returncode == 0, r.stderr


def test_format_of_the_contract():
    assert set(LIB) == {'format', 'packs', 'icons', 'suggested'}
    assert LIB['format'] == 1
    assert LIB['packs'] == [{'id': 'lucide', 'name': 'Lucide', 'version': '1.72.0', 'license': 'ISC',
                             'notice': 'lucide/LICENSE'}]
    ids = [i['id'] for i in LIB['icons']]
    assert ids == sorted(ids) and len(set(ids)) == len(ids)
    assert len(ids) > 1500


def test_fixture_icons_are_in_the_library_byte_for_byte():
    for fi in FIXTURE['icons']:
        li = BY_ID[fi['id']]
        assert li['svg'] == fi['svg'], fi['id']
        assert li['name'] == fi['name'] and li['pack'] == fi['pack']
        # the fixture's tags are hand-picked for tests; the library's come from the package's tags.json


def test_design_vendored_icons_match():
    d = os.path.join(ROOT, 'design/assets/icons/lucide')
    for fn in os.listdir(d):
        if fn.endswith('.svg'):
            with open(os.path.join(d, fn), encoding='utf-8', newline='') as f:
                assert BY_ID['lucide/' + fn[:-4]]['svg'] == f.read(), fn


def test_suggested_resolve_and_chrome_icons_present():
    assert LIB['suggested'] and all(s in BY_ID for s in LIB['suggested'])
    for n in ('house', 'play', 'volume-x', 'mic', 'mic-off', 'rocket', 'square-terminal'):
        assert 'lucide/' + n in BY_ID


GOOD = BY_ID['lucide/play']['svg']


@pytest.mark.parametrize('bad', [
    GOOD.replace('<path', '<script', 1),
    GOOD.replace('<path', '<image href="x" ', 1),
    GOOD.replace('stroke-width="2"', 'stroke-width="3"'),
    GOOD.replace('viewBox="0 0 24 24"', 'viewBox="0 0 32 32"'),
    GOOD.replace('<svg', '<!DOCTYPE svg [<!ENTITY a "b">]><svg', 1),
    GOOD.replace('d="', 'onload="x" d="', 1),
    GOOD.replace('d="', 'd="url(#a)&amp;', 1),
    GOOD.replace('@license lucide-static v1.72.0 - ISC', 'something else'),
])
def test_svg_check_refuses(bad):
    with pytest.raises(bl.LibraryError):
        bl.check_svg('play', bad)


def test_svg_check_accepts_every_library_icon():
    for i in LIB['icons']:
        bl.check_svg(i['id'][len('lucide/'):], i['svg'])
