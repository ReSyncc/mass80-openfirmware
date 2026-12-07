"""The navigation strip's glyphs (firmware/components/ui/ui_nav_icons.c) are what their committed generator makes from
the vendored Lucide icons (design/assets/icons): icons/gen_icons.py --check (design/components/keyboard/
navigation-strip.md, design/foundations/icons.md "Chrome set"). No firmware needed."""
import json
import os
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..'))
GEN = os.path.join(ROOT, 'firmware', 'components', 'ui', 'icons', 'gen_icons.py')


def test_glyphs_are_generated_from_the_design_icons():
    r = subprocess.run([sys.executable, '-I', GEN, '--check'], capture_output=True, text=True, timeout=300)
    assert r.returncode == 0, r.stderr + r.stdout


def test_the_strip_glyphs():
    """home, chart, grid, plug, cog at 28 px (the strip's size, icons.md "Sizes on the keyboard"); names and Lucide icons
    as map.json and the chrome set give them: house, activity, layout-grid, plug, settings."""
    sys.path.insert(0, os.path.dirname(GEN))
    sys.modules.pop('gen_icons', None)        # (another component's generator has the same module name)
    try:
        import gen_icons
    finally:
        sys.path.pop(0)
    with open(os.path.join(ROOT, 'design', 'assets', 'icons', 'map.json')) as f:
        names = json.load(f)
    assert gen_icons.GLYPHS == [('home', 28), ('chart', 28), ('grid', 28), ('plug', 28), ('cog', 28)]
    assert [names[n] for n, _ in gen_icons.GLYPHS] == ['house', 'activity', 'layout-grid', 'plug', 'settings']
    for n, s in gen_icons.GLYPHS:
        a = gen_icons.rasterize(os.path.join(gen_icons.SVG_DIR, names[n] + '.svg'), s)
        assert a.shape == (28, 28) and (a > 128).sum() > 40, n
    # the grid's four outlined squares leave the cross between them and their own insides clear; the cog has a hole
    grid = gen_icons.rasterize(os.path.join(gen_icons.SVG_DIR, 'layout-grid.svg'), 28)
    assert grid[14, 14] < 64 and grid[7, 7] < 64 and grid[3, 7] > 128
    cog = gen_icons.rasterize(os.path.join(gen_icons.SVG_DIR, 'settings.svg'), 28)
    assert cog[14, 14] < 64
