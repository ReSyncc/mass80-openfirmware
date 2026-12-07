"""The media widget's compiled-in glyphs (firmware/components/media/media_icons.c) are what their committed generator
makes from the vendored Lucide icons (design/assets/icons): icons/gen_icons.py --check. No firmware needed."""
import json
import os
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..'))
GEN = os.path.join(ROOT, 'firmware', 'components', 'media', 'icons', 'gen_icons.py')


def test_glyphs_are_generated_from_the_design_icons():
    r = subprocess.run([sys.executable, '-I', GEN, '--check'], capture_output=True, text=True, timeout=300)
    assert r.returncode == 0, r.stderr + r.stdout


def test_the_widget_glyphs():
    """docs/contracts/media/README.md "Glyphs": prev, play, pause, next (filled) and note at 28 px."""
    sys.path.insert(0, os.path.dirname(GEN))
    sys.modules.pop('gen_icons', None)        # (another component's generator has the same module name)
    try:
        import gen_icons
    finally:
        sys.path.pop(0)
    with open(os.path.join(ROOT, 'design', 'assets', 'icons', 'map.json')) as f:
        names = json.load(f)
    assert gen_icons.GLYPHS == [('prev', 28, True), ('play', 28, True), ('pause', 28, True), ('next', 28, True),
                                ('note', 28, False)]
    assert all(n in names for n, _, _ in gen_icons.GLYPHS)
    # the filled variant: the play triangle's inside is ink; skip-forward's bar stays a 2 px stroke
    play = gen_icons.rasterize(os.path.join(gen_icons.SVG_DIR, 'play.svg'), 28, True)
    assert play[14, 12] == 255
    outline = gen_icons.rasterize(os.path.join(gen_icons.SVG_DIR, 'play.svg'), 28, False)
    assert outline[14, 12] == 0
    nxt = gen_icons.rasterize(os.path.join(gen_icons.SVG_DIR, 'skip-forward.svg'), 28, True)
    bar_cols = [x for x in range(20, 28) if nxt[14, x] > 128]
    assert 2 <= len(bar_cols) <= 4                    # (2 units at 28/24 px, anti-aliased)
