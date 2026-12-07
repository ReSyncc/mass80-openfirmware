"""The sound glyphs (firmware/components/sound/sound_icons.c) are what their committed generator makes from the vendored
Lucide icons (design/assets/icons): icons/gen_icons.py --check (docs/contracts/sound/README.md "Glyphs"). No firmware
needed."""
import json
import os
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..'))
GEN = os.path.join(ROOT, 'firmware', 'components', 'sound', 'icons', 'gen_icons.py')


def test_glyphs_are_generated_from_the_design_icons():
    r = subprocess.run([sys.executable, '-I', GEN, '--check'], capture_output=True, text=True, timeout=300)
    assert r.returncode == 0, r.stderr + r.stdout


def test_the_sound_glyphs():
    """volu, volx, mic, micoff at 28 and 20 px, stroke icons (design/foundations/icons.md: only the media transport is
    filled); sun at 20 for the test build's further row. Names are map.json's."""
    sys.path.insert(0, os.path.dirname(GEN))
    sys.modules.pop('gen_icons', None)        # (another component's generator has the same module name)
    try:
        import gen_icons
    finally:
        sys.path.pop(0)
    with open(os.path.join(ROOT, 'design', 'assets', 'icons', 'map.json')) as f:
        names = json.load(f)
    want = {(n, s) for n in ('volu', 'volx', 'mic', 'micoff') for s in (28, 20)} | {('sun', 20)}
    assert {(n, s) for n, s, _ in gen_icons.GLYPHS} == want
    assert not any(filled for _, _, filled in gen_icons.GLYPHS)
    assert all(n in names for n, _, _ in gen_icons.GLYPHS)
    assert (names['volu'], names['volx'], names['mic'], names['micoff']) == ('volume-2', 'volume-x', 'mic', 'mic-off')
    # the muted speaker carries its cross right of the cone; the unmuted one its waves
    volx = gen_icons.rasterize(os.path.join(gen_icons.SVG_DIR, 'volume-x.svg'), 28, False)
    volu = gen_icons.rasterize(os.path.join(gen_icons.SVG_DIR, 'volume-2.svg'), 28, False)
    assert volx[14, 22] > 128 and volu[14, 22] < 128                 # the cross's centre (22, 14 of 28)
    assert volu[:, 15:].sum() > 0 and volx[:, :12].sum() > 0
