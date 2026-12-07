"""The Settings page's compiled-in glyphs (firmware/components/settings_device/sd_icons.c) are what their committed
generator makes from the vendored Lucide icons (design/assets/icons): icons/gen_icons.py --check. No firmware needed."""
import os
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..'))
GEN = os.path.join(ROOT, 'firmware', 'components', 'settings_device', 'icons', 'gen_icons.py')


def test_glyphs_are_generated_from_the_design_icons():
    r = subprocess.run([sys.executable, '-I', GEN, '--check'], capture_output=True, text=True, timeout=300)
    assert r.returncode == 0, r.stderr + r.stdout


def test_every_glyph_the_page_names_is_generated():
    sys.path.insert(0, os.path.dirname(GEN))
    sys.modules.pop('gen_icons', None)        # (another component's generator has the same module name)
    try:
        import gen_icons
    finally:
        sys.path.pop(0)
    import json
    with open(os.path.join(ROOT, 'design', 'assets', 'icons', 'map.json')) as f:
        names = json.load(f)
    want = {('sun', 20), ('moon', 20), ('awake', 20), ('theme', 20), ('about', 20), ('ghosting', 20), ('restart', 20),
            ('chevr', 20), ('back', 20), ('check', 20), ('x', 20), ('alert', 20), ('restart', 28),
            ('download', 20), ('download', 28),   # (Enter flash mode, design/foundations/icons.md)
            ('kbd', 20), ('clock', 20)}           # (Keyboard and 24-hour time, docs/contracts/clock/ C-D1)
    assert set(gen_icons.GLYPHS) == want          # design/screens/keyboard/settings.md, toast.md, confirmation-page.md
    assert all(n in names for n, _ in want)
