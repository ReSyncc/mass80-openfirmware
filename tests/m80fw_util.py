"""Shared helpers for the custom-firmware (firmware/) emulator tests."""
import os, sys
import pytest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..'))
sys.path.insert(0, ROOT)
from emu.harness import Mass80, LinkError  # noqa: E402,F401
import m80link  # noqa: E402  (tools/ is put on sys.path by emu.harness)

FW = os.path.join(ROOT, 'firmware', 'build', 'm80fw.bin')
GOLDEN_DIR = os.path.join(ROOT, 'tests', 'golden')
FAIL_DIR = os.path.join(ROOT, 'build', 'golden-failures')

requires_fw = pytest.mark.skipif(not os.path.exists(FW), reason='firmware/build/m80fw.bin not built (see README "Custom firmware")')

def _fw_version():
    """The firmware version from its single source, PROJECT_VER in firmware/CMakeLists.txt (docs/ARCHITECTURE.md
    "Firmware versions"): what the image reports as fw_ver and shows on its screens. Tests compare with this, so a
    version bump is one line there and no test edit."""
    import re
    with open(os.path.join(ROOT, 'firmware', 'CMakeLists.txt')) as f:
        m = re.search(r'^set\(PROJECT_VER "(\d+\.\d+\.\d+)"\)', f.read(), re.M)
    assert m, 'PROJECT_VER not found in firmware/CMakeLists.txt'
    return m.group(1)

FW_VERSION = _fw_version()

CONTROL, SYSTEM, FILES, PLUGINS = m80link.CH_CONTROL, m80link.CH_SYSTEM, m80link.CH_FILES, m80link.CH_PLUGINS
HELLO, PING, TIME_SET, INFO, REBOOT, SET, GET = 1, 2, 3, 4, 5, 6, 7
STATS = 1

def boot(**kw):
    return Mass80(FW, **kw).boot()

# Display power (docs/contracts/power): with no host USER_STATE the device dims after 120 s and turns off after 300 s
# of virtual time on its own timers, moves the whole UI by up to 3 px every 60 s of uptime and forces an ambient
# overlay after 10 min of static content. A test module that keeps one machine for longer than that, or that
# compares frames or the backlight duty, holds this state (the chrome -- the page indicator; the navigation strip closes
# with it -- still auto-hides 10 s after the last touch: no policy turns that off, so tests check `chrome_hidden`).
POWER, POLICY_SET, OVERRIDE = 6, 2, 5
STILL_POLICY = {'dim_after_s': 86400, 'off_after_s': 86400, 'pixel_shift': False, 'static_limit_s': 86400}

def hold_lit(kb):
    """Long timers, no pixel shift, no static watchdog, plus an `awake` override: ON and still until changed."""
    assert kb.link_request(POWER, POLICY_SET, STILL_POLICY) == {}
    assert kb.link_request(POWER, OVERRIDE, {'mode': 'awake'}) == {}

def display_layer(kb):
    """What the power/protect layers do to the frame now (dbg.power): state, offsets, chrome, overlays."""
    p = kb.link_get('dbg.power')
    return {k: p[k] for k in ('state', 'limit', 'offset_x', 'offset_y', 'chrome_hidden', 'ambient', 'refreshing',
                              'paused')}

LIT_WITH_DOCK = {'state': 'on', 'limit': 100, 'offset_x': 0, 'offset_y': 0, 'chrome_hidden': False,
                 'ambient': False, 'refreshing': False, 'paused': False}

# Themes (docs/contracts/theme): the five built-ins, compiled into the firmware (ui_tokens.h) from the same sources as
# the contract's resolved fixtures. The emulator's frame expands RGB565 the way resolution step 5 does, so a token
# drawn as a solid fill reads back as exactly its resolved #rrggbb.
THEMES = ('graphite', 'slate', 'midnight', 'ember', 'paper')

def theme_colors(theme_id):
    """{token key: (r, g, b)} of a built-in theme, from docs/contracts/theme/fixtures/resolved_<id>.json."""
    import json
    with open(os.path.join(ROOT, 'docs', 'contracts', 'theme', 'fixtures', f'resolved_{theme_id}.json')) as f:
        colors = json.load(f)['colors']
    return {k: tuple(int(v[i:i + 2], 16) for i in (1, 3, 5)) for k, v in colors.items()}

def hello(kb, max_frame=4096):
    return kb.link_request(CONTROL, HELLO, {'proto': 1, 'host': 'pytest', 'host_ver': '0.0.1', 'max_frame': max_frame})

def assert_healthy(kb):
    text = '\n'.join(kb.lines)
    for bad in ('Guru Meditation', 'abort()', 'assert failed', 'Backtrace:', 'stack overflow', 'CORRUPT HEAP'):
        assert bad not in text, f'firmware log contains {bad!r}:\n' + '\n'.join(kb.lines[-20:])
    assert kb.m.stop_reason is None

def image_diff(a, b):
    """(mean abs difference per channel, fraction of pixels differing by more than 24 in any channel)."""
    import numpy as np
    x = np.asarray(a.convert('RGB'), dtype=np.int16); y = np.asarray(b.convert('RGB'), dtype=np.int16)
    if x.shape != y.shape: return 255.0, 1.0
    d = np.abs(x - y)
    return float(d.mean()), float((d.max(axis=2) > 24).mean())

def check_golden(img, name, max_mean=1.5, max_frac=0.005):
    """Compare a frame with tests/golden/<name>.png, tolerantly.

    M80_UPDATE_GOLDEN=1 rewrites the reference; a missing reference is created and the test skipped.
    On mismatch the actual frame and a diff mask are written to build/golden-failures/."""
    from PIL import Image, ImageChops
    path = os.path.join(GOLDEN_DIR, name + '.png')
    if os.environ.get('M80_UPDATE_GOLDEN') or not os.path.exists(path):
        os.makedirs(GOLDEN_DIR, exist_ok=True)
        existed = os.path.exists(path)
        img.save(path)
        if not existed: pytest.skip(f'golden {name}.png created; re-run to compare')
        return
    ref = Image.open(path)
    mean, frac = image_diff(img, ref)
    if mean > max_mean or frac > max_frac:
        os.makedirs(FAIL_DIR, exist_ok=True)
        img.save(os.path.join(FAIL_DIR, name + '.actual.png'))
        ImageChops.difference(img.convert('RGB'), ref.convert('RGB')).save(os.path.join(FAIL_DIR, name + '.diff.png'))
        pytest.fail(f'{name}: frame differs from golden (mean {mean:.2f} > {max_mean} or {frac:.4f} > {max_frac} of pixels); '
                    f'see {FAIL_DIR}. Set M80_UPDATE_GOLDEN=1 to accept.')
