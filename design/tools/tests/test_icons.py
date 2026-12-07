"""design/assets/icons: the vendored Lucide subset, map.json and the generated lucide-icons.js (build_icons.py)."""
import os
import shutil

import pytest

import build_icons as bi

from conftest import ROOT

LUCIDE = os.path.join(ROOT, bi.SVG_DIR)


def test_generated_file_is_up_to_date():
    with open(os.path.join(ROOT, bi.OUT), encoding='utf-8') as f:
        assert f.read() == bi.build(ROOT), 'run python -I design/tools/build_icons.py'


def test_every_mapped_icon_is_vendored_and_a_plain_stroke_icon():
    m = bi.load_map(ROOT)
    assert len(m) == 75
    assert len(set(m.values())) == 71
    assert {k: m[k] for k in ('awake', 'theme', 'about', 'deploy', 'restart', 'ghosting', 'timer', 'refused', 'sd')} == {
        'awake': 'coffee', 'theme': 'palette', 'about': 'info', 'deploy': 'rocket', 'restart': 'rotate-ccw',
        'ghosting': 'eraser', 'timer': 'timer', 'refused': 'ban', 'sd': 'hard-drive'}
    for name, lucide in m.items():
        path = os.path.join(LUCIDE, lucide + '.svg')
        assert os.path.isfile(path), (name, lucide)
        assert bi.shapes(path), lucide


def test_only_mapped_icons_are_vendored():
    assert bi.strays(ROOT) == []


def test_one_lucide_version_and_the_licence_with_the_feather_notice():
    assert bi.version(ROOT) == '1.72.0'
    with open(os.path.join(LUCIDE, 'LICENSE'), encoding='utf-8') as f:
        text = f.read()
    assert text.startswith('ISC License') and 'derived from the Feather project' in text and 'MIT' in text


def test_transport_glyphs_mark_their_closed_shapes_filled():
    js = bi.build(ROOT)
    lines = {ln.split(':', 1)[0].strip(): ln for ln in js.splitlines() if ln.startswith('  ') and "', // " in ln}
    for name in bi.FILLED:
        assert 'class="f"' in lines[name], name
    assert lines['next'].count('class="f"') == 1  # the triangle, not the bar
    assert lines['pause'].count('class="f"') == 2
    assert sum('class="f"' in ln for ln in lines.values()) == len(bi.FILLED)  # playo (desktop) stays outlined


def test_output_has_the_reference_icons_js_shape():
    js = bi.build(ROOT)
    assert '\nconst ICONS = {\n' in js and '\nfunction ic(name, size) {\n' in js
    assert 'viewBox="0 0 24 24" fill="none" stroke="currentColor" ' in js
    assert 'stroke-width="2" stroke-linecap="round" stroke-linejoin="round"' in js


SVG = ('<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" '
       'stroke="currentColor" stroke-width="{sw}" stroke-linecap="round" stroke-linejoin="round">{body}</svg>')


@pytest.mark.parametrize('sw, body, why', [
    ('2', '<script>alert(1)</script>', 'element <script>'),
    ('2', '<path d="M0 0h1" onclick="x()"/>', 'attribute onclick'),
    ('2', '<image href="http://example.invalid/x.png"/>', 'element <image>'),
    ('2', '<path d="url(#a)"/>', 'attribute d'),
    ('2', '<circle cx="1" cy="1" r="1" fill="red"/>', 'attribute fill'),
    ('2', '<circle cx="1" cy="1" r="1" fill="url(#g)"/>', 'attribute fill'),
    ('1.5', '<path d="M0 0h1"/>', 'stroke-width'),
    ('2', '', 'no shapes'),
])
def test_shapes_refuses_anything_but_plain_geometry(tmp_path, sw, body, why):
    p = tmp_path / 'bad.svg'
    p.write_text(SVG.format(sw=sw, body=body))
    with pytest.raises(bi.IconError, match=why):
        bi.shapes(str(p))


def test_shapes_allows_a_current_colour_fill(tmp_path):
    p = tmp_path / 'dot.svg'
    p.write_text(SVG.format(sw='2', body='<circle cx="12" cy="12" r=".5" fill="currentColor"/>'))
    assert bi.shapes(str(p)) == [('circle', [('cx', '12'), ('cy', '12'), ('r', '.5'), ('fill', 'currentColor')])]


def test_shapes_refuses_entities(tmp_path):
    p = tmp_path / 'bad.svg'
    p.write_text('<!DOCTYPE svg [<!ENTITY a "aaaa">]>' + SVG.format(sw='2', body='<path d="M0 0h1"/>'))
    with pytest.raises(bi.IconError, match='DOCTYPE'):
        bi.shapes(str(p))


def test_check_fails_when_stale_and_passes_after_a_build(tmp_path):
    shutil.copytree(os.path.join(ROOT, bi.ICONS_DIR), tmp_path / bi.ICONS_DIR)
    out = tmp_path / bi.OUT
    out.write_text(out.read_text().replace('// house', '// hut'))
    assert bi.main(['--check', '--root', str(tmp_path)]) == 1
    assert bi.main(['--root', str(tmp_path)]) == 0
    assert bi.main(['--check', '--root', str(tmp_path)]) == 0


def test_check_fails_for_a_mapped_icon_that_is_not_vendored(tmp_path):
    shutil.copytree(os.path.join(ROOT, bi.ICONS_DIR), tmp_path / bi.ICONS_DIR)
    m = tmp_path / bi.MAP
    m.write_text(m.read_text().replace('"book": "book"', '"book": "book-open"'))
    assert bi.main(['--check', '--root', str(tmp_path)]) == 1
