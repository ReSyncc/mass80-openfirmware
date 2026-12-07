import json
import os
import re
import shutil
import subprocess
import sys

import cbor2
import pytest

from m80design import color, emit
from m80design.resolve import COLOR_KEYS, SWITCHES, resolve

from conftest import ROOT, SHIPPED

GEN = os.path.join(ROOT, 'tools', 'gen_tokens.py')
HEADER = 'firmware/components/ui/include/ui_tokens.h'
CSS = 'host/ui/src/styles/tokens.css'
FIX = 'docs/contracts/theme/fixtures'


@pytest.fixture
def resolved_all(sources, core):
    return [resolve(sources[t], core) for t in SHIPPED]


# ---- theme section CBOR -------------------------------------------------------------------------------------------

def test_section_cbor_layout(resolved_all):
    for r in resolved_all:
        raw = emit.section_cbor(r)
        assert len(raw) < 4096
        m = cbor2.loads(raw)
        assert set(m) == {'v', 'id', 'scheme', 'sw', 'c'}
        assert m['v'] == 1
        assert m['id'] == r['id']
        assert len(m['c']) == 98
        words = [m['c'][2 * i] | m['c'][2 * i + 1] << 8 for i in range(49)]  # little-endian RGB565
        assert words == [color.to565(r['colors'][k]) for k in COLOR_KEYS]
        # canonical encoding: re-encoding canonically gives the same bytes
        assert cbor2.dumps(m, canonical=True) == raw
        assert list(m) == ['c', 'v', 'id', 'sw', 'scheme']  # length first, then bytewise


def _by_id(resolved_all):
    return {r['id']: r for r in resolved_all}


def test_example_user_themes(resolved_all):
    t = _by_id(resolved_all)
    users = emit.example_user_themes(resolved_all)
    assert [(u['id'], u['name']) for u in users] == [('tide', 'Tide'), ('dawn', 'Dawn')]
    for u, base in zip(users, (t['slate'], t['paper'])):
        assert {k: v for k, v in u.items() if k not in ('id', 'name')} == \
            {k: v for k, v in base.items() if k not in ('id', 'name')}
        assert u['id'] not in t and u['name'] not in {r['name'] for r in resolved_all}
    assert t['slate']['id'] == 'slate'  # the built-ins themselves are not modified


def test_section_alt(resolved_all):
    t = _by_id(resolved_all)
    users = emit.example_user_themes(resolved_all)
    raw = emit.section_cbor(t['graphite'], alt=users)
    m = cbor2.loads(raw)
    assert cbor2.dumps(m, canonical=True) == raw
    assert list(m) == ['c', 'v', 'id', 'sw', 'alt', 'scheme']
    assert m['id'] == 'graphite' and [a['id'] for a in m['alt']] == ['tide', 'dawn']
    for a, r in zip(m['alt'], users):
        assert list(a) == ['c', 'id', 'sw', 'name', 'scheme']
        assert a['name'] == r['name'] and a['scheme'] == (1 if r['scheme'] == 'light' else 0)
        assert a['c'] == bytes(cbor2.loads(emit.section_cbor(r))['c'])
        assert a['sw'] == cbor2.loads(emit.section_cbor(r))['sw']
    # the active theme's own fields are unchanged by alt
    plain = cbor2.loads(emit.section_cbor(t['graphite']))
    assert {k: v for k, v in m.items() if k != 'alt'} == plain


def test_section_alt_absent_or_empty_is_not_emitted(resolved_all):
    g = resolved_all[0]
    assert emit.section_cbor(g, alt=None) == emit.section_cbor(g) == emit.section_cbor(g, alt=[])


def test_section_alt_limits(resolved_all):
    import copy
    g = resolved_all[0]
    alts = []
    for i in range(9):
        a = copy.deepcopy(resolved_all[1])
        a['id'] = 'user-%d' % i
        alts.append(a)
    assert 'alt' in cbor2.loads(emit.section_cbor(g, alt=alts[:8]))
    with pytest.raises(ValueError):
        emit.section_cbor(g, alt=alts)  # at most 8
    long = copy.deepcopy(resolved_all[1])
    long['name'] = 'e' * 46 + '\u00e9'  # 48 bytes of UTF-8: allowed
    assert cbor2.loads(emit.section_cbor(g, alt=[long]))['alt'][0]['name'] == long['name']
    long['name'] = 'e' * 47 + '\u00e9'  # 49 bytes
    with pytest.raises(ValueError):
        emit.section_cbor(g, alt=[long])
    with pytest.raises(ValueError):
        emit.section_cbor(g, alt=[alts[0], alts[0]])  # duplicate id


def test_section_cbor_enums(resolved_all):
    by_id = {r['id']: cbor2.loads(emit.section_cbor(r)) for r in resolved_all}
    assert by_id['graphite']['scheme'] == 0 and by_id['graphite']['sw'] == [1, 1, 0, 0]
    assert by_id['slate']['sw'] == [0, 2, 1, 1]
    assert by_id['paper']['scheme'] == 1 and by_id['paper']['sw'] == [0, 1, 0, 0]


# ---- CSS ----------------------------------------------------------------------------------------------------------

def _blocks(css):
    """{selector: {var: value}} for each top-level rule."""
    css = re.sub(r'/\*.*?\*/', '', css, flags=re.S)
    out = {}
    for sel, body in re.findall(r'^([^\s{][^{]*?)\s*\{([^}]*)\}', css, re.M):
        out[sel] = dict(re.findall(r'(--[a-z0-9-]+)\s*:\s*([^;]+);', body))
    return out


def test_css_theme_blocks(core, resolved_all):
    css = emit.css(core, resolved_all)
    blocks = _blocks(css)
    for r in resolved_all:
        b = blocks['[data-theme="%s"]' % r['id']]
        assert list(b) == ['--m80-' + k for k in COLOR_KEYS] + NEUTRAL_ALIASES
        assert {k: v for k, v in b.items() if k not in NEUTRAL_ALIASES} == \
            {'--m80-' + k: v for k, v in r['colors'].items()}
    assert '--m80-hue-red-fill' in blocks['[data-theme="slate"]']
    slate = next(r for r in resolved_all if r['id'] == 'slate')
    assert blocks['[data-theme="slate"]']['--m80-hue-red-fill'] == slate['colors']['hue-red-fill']


NEUTRAL_ALIASES = ['--m80-hue-neutral', '--m80-hue-neutral-fill', '--m80-hue-neutral-edge', '--m80-hue-neutral-on',
                   '--m80-on-error', '--m80-desktop-scrim']
NEUTRAL_VALUES = ['var(--m80-text-2)', 'var(--m80-raise)', 'var(--m80-line)', 'var(--m80-bg)', 'var(--m80-bg)',
                  'color-mix(in srgb, var(--m80-bg) 72%, transparent)']


def test_css_neutral_hue_aliases_in_root_and_every_theme_block(core, resolved_all):
    # A custom property holding var() is resolved where it is declared and inherited already resolved, so an alias
    # declared only on :root would keep graphite's colour inside [data-theme="paper"]. Every theme block redeclares it.
    blocks = _blocks(emit.css(core, resolved_all))
    for sel in [':root'] + ['[data-theme="%s"]' % r['id'] for r in resolved_all]:
        assert [blocks[sel][a] for a in NEUTRAL_ALIASES] == NEUTRAL_VALUES, sel


def test_css_desktop_tokens(core, resolved_all):
    root = _blocks(emit.css(core, resolved_all))[':root']
    want = {
        '--m80-type-desktop-caption-size': '12px', '--m80-type-desktop-caption-line': '16px',
        '--m80-type-desktop-caption-tracking': '0px',
        '--m80-type-desktop-body-size': '13.5px', '--m80-type-desktop-body-line': '20px',
        '--m80-type-desktop-body-tracking': '0px',
        '--m80-type-desktop-emphasis-size': '16px', '--m80-type-desktop-emphasis-line': '24px',
        '--m80-type-desktop-emphasis-tracking': '0px',
        '--m80-type-desktop-title-size': '25px', '--m80-type-desktop-title-line': '32px',
        '--m80-type-desktop-title-tracking': '-0.5px',
        '--m80-weight-regular': '400', '--m80-weight-medium': '500', '--m80-weight-semibold': '600',
        '--m80-weight-bold': '700',
        '--m80-size-desktop-sidebar': '236px', '--m80-size-desktop-header': '56px',
        '--m80-size-desktop-control': '32px', '--m80-size-desktop-control-s': '28px',
        '--m80-size-desktop-row': '48px', '--m80-size-desktop-segment-gap': '3px',
        '--m80-size-desktop-focus-ring': '2px', '--m80-size-desktop-focus-gap': '2px',
        '--m80-shadow-desktop-float': '0 12px 32px rgb(0 0 0 / 0.34)',
        '--m80-desktop-scrim': 'color-mix(in srgb, var(--m80-bg) 72%, transparent)',
        '--m80-on-error': 'var(--m80-bg)',
        '--m80-motion-desktop-hover': '120ms', '--m80-motion-desktop-panel': '200ms',
        '--m80-motion-desktop-ease-enter': 'cubic-bezier(0, 0, 0.2, 1)',
        '--m80-motion-desktop-ease-leave': 'cubic-bezier(0.4, 0, 1, 1)',
    }
    assert {k: root.get(k) for k in want} == want


def test_c_header_has_no_desktop_tokens(core, resolved_all):
    h = emit.c_header(core, resolved_all[0], resolved_all)
    macros = re.findall(r'^#define (\S+)', h, re.M)
    assert not [m for m in macros if re.search(r'DESKTOP|SHADOW|WEIGHT|SCRIM|EASE|SIDEBAR', m)]
    assert re.search(r'^#define UI_TK_ON_ERROR\s+UI_TK_BG\b', h, re.M)


def test_css_type_metrics_and_image_hues(core, resolved_all, sources):
    root = _blocks(emit.css(core, resolved_all))[':root']
    assert root['--m80-type-text-s-line'] == '20px'
    assert root['--m80-type-text-s-tracking'] == '0px'
    assert root['--m80-type-mono-s-tracking'] == '1px'
    assert root['--m80-type-num-m-line'] == '36px'
    assert root['--m80-type-num-m-tracking'] == '-1px'
    assert root['--m80-type-num-l-tracking'] == '-2px'
    assert root['--m80-type-clock-l-line'] == '136px'
    assert root['--m80-type-clock-l-tracking'] == '-6px'
    assert root['--m80-type-clock-s-tracking'] == '-3px'
    for h in ('red', 'orange', 'yellow', 'green', 'teal', 'blue', 'purple', 'pink'):
        assert root['--m80-image-hue-' + h] == color.fmt(color.snap565(sources['graphite']['hues'][h])), h


def test_css_root_carries_core_and_graphite(core, resolved_all):
    root = _blocks(emit.css(core, resolved_all))[':root']
    graphite = resolved_all[0]
    for k in COLOR_KEYS:
        assert root['--m80-' + k] == graphite['colors'][k]
    assert root['--m80-size-margin'] == '16px'
    assert root['--m80-space-4'] == '16px'  # space.<n> is n x 4 px
    assert root['--m80-space-8'] == '32px'
    assert root['--m80-radius-tile'] == '18px'  # graphite is soft
    assert root['--m80-radius-desktop-panel'] == '12px'
    assert root['--m80-type-num-m-size'] == '28px'
    assert root['--m80-type-clock-l-size'] == '136px'
    assert root['--m80-motion-toast'] == '200ms'
    boot = {'--m80-size-boot-segment': '32px', '--m80-size-boot-gap': '8px', '--m80-size-boot-ring': '152px',
            '--m80-motion-boot-min': '500ms', '--m80-motion-boot-hold': '150ms', '--m80-motion-boot-pulse': '500ms',
            '--m80-motion-boot-stage-hint': '3000ms', '--m80-motion-boot-long': '20000ms',
            '--m80-motion-boot-travel': '1000ms', '--m80-motion-sound-close': '6000ms',
            '--m80-motion-hud': '2000ms'}
    assert {k: root.get(k) for k in boot} == boot
    # keyboard-only colours are snapped like theme colours: #08090c -> #080808, #5b6270 -> #5a6173
    assert root['--m80-image-panel'] == 'rgb(8 8 8 / 0.46)'
    assert root['--m80-image-text-2'] == color.fmt(color.snap565(core['image']['text-2']['color']))
    assert root['--m80-fixed-ambient-clock'] == '#5a6173'


def test_css_radius_blocks(core, resolved_all):
    blocks = _blocks(emit.css(core, resolved_all))
    assert blocks['[data-radius="sharp"]']['--m80-radius-tile'] == '4px'
    assert blocks['[data-radius="soft"]']['--m80-radius-frame'] == '22px'
    assert blocks['[data-radius="round"]']['--m80-radius-badge'] == '8px'
    assert blocks['[data-radius="round"]']['--m80-radius-desktop-control'] == '12px'


def test_css_typeface_blocks(core, resolved_all):
    blocks = _blocks(emit.css(core, resolved_all))
    alex = blocks['[data-typeface="alexandria"]']
    assert alex['--m80-type-text-m-family'].startswith('"Alexandria"')
    assert alex['--m80-type-clock-l-family'].startswith('"Alexandria"')
    assert alex['--m80-type-num-l-family'].startswith('"Geist Mono"')
    assert blocks['[data-typeface="geist"]']['--m80-type-text-m-family'].startswith('"Geist"')


# ---- C header -----------------------------------------------------------------------------------------------------

def _builtin_entries(h):
    """[{id, name, scheme, switches, rgb565, rgb888}] parsed from the UI_BUILTIN_THEMES initializer."""
    body = re.search(r'UI_BUILTIN_THEMES\[UI_BUILTIN_THEME_COUNT\] = \{\n(.*?)\n\};', h, re.S).group(1)
    out = []
    for e in re.findall(r'^    \{\n(.*?)^    \},', body, re.S | re.M):
        out.append({
            'id': re.search(r'\.id = "([^"]+)"', e).group(1),
            'name': re.search(r'\.name = "([^"]+)"', e).group(1),
            'scheme': re.search(r'\.scheme = (\w+)', e).group(1),
            'switches': re.search(r'\.switches = \{([^}]*)\}', e).group(1).split(', '),
            'rgb565': [int(x, 16) for x in re.findall(r'0x([0-9a-f]{4})u',
                                                      re.search(r'\.rgb565 = \{(.*?)\}', e, re.S).group(1))],
            'rgb888': [int(x, 16) for x in re.findall(r'0x([0-9a-f]{6})u',
                                                      re.search(r'\.rgb888 = \{(.*?)\}', e, re.S).group(1))],
        })
    return out


def test_c_header_builtin_themes(core, resolved_all):
    h = emit.c_header(core, resolved_all[0], resolved_all)
    assert re.search(r'^#define UI_BUILTIN_THEME_COUNT\s+5\b', h, re.M)
    assert re.search(r'^#define UI_BUILTIN_THEME_DEFAULT\s+0\b', h, re.M)
    assert 'typedef struct {' in h and '} ui_builtin_theme_t;' in h
    entries = _builtin_entries(h)
    assert [e['id'] for e in entries] == list(SHIPPED)
    for e, r in zip(entries, resolved_all):
        assert e['name'] == r['name']
        assert e['scheme'] == 'UI_SCHEME_' + r['scheme'].upper()
        assert e['switches'] == ['UI_TILE_STYLE_' + r['switches']['tile-style'].upper(),
                                 'UI_RADIUS_SET_' + r['switches']['radius'].upper(),
                                 'UI_BAR_STYLE_' + r['switches']['bar-style'].upper(),
                                 'UI_TYPEFACE_' + r['switches']['typeface'].upper()]
        assert e['rgb565'] == [color.to565(r['colors'][k]) for k in COLOR_KEYS]
        assert e['rgb888'] == [int(r['colors'][k][1:], 16) for k in COLOR_KEYS]
    # the default-theme macros still name entry 0
    assert re.search(r'#define UI_THEME_DEFAULT_ID\s+"graphite"', h)
    with pytest.raises(ValueError):
        emit.c_header(core, resolved_all[1], resolved_all)  # builtins[0] must be the default


def test_c_header_builtin_tables_compile_and_hold_the_values(core, resolved_all, tmp_path):
    cc = shutil.which('cc') or shutil.which('gcc') or shutil.which('clang')
    if not cc:
        pytest.skip('no C compiler')
    (tmp_path / 'ui_tokens.h').write_text(emit.c_header(core, resolved_all[0], resolved_all))
    checks = []
    for i, r in enumerate(resolved_all):
        checks.append('if (strcmp(UI_BUILTIN_THEMES[%d].id, "%s") != 0) return 1;' % (i, r['id']))
        sw = [SWITCHES[k].index(r['switches'][k]) for k in SWITCHES]
        checks.append('if (UI_BUILTIN_THEMES[%d].scheme != %d) return 2;' % (i, 0 if r['scheme'] == 'dark' else 1))
        for j, v in enumerate(sw):
            checks.append('if (UI_BUILTIN_THEMES[%d].switches[%d] != %d) return 3;' % (i, j, v))
        for j, k in enumerate(COLOR_KEYS):
            want = color.to565(r['colors'][k])
            checks.append('if (UI_BUILTIN_THEMES[%d].rgb565[%d] != 0x%04x) return 4;' % (i, j, want))
            checks.append('if (UI_BUILTIN_THEMES[%d].rgb888[%d] != 0x%sU) return 5;' % (i, j, r['colors'][k][1:]))
    (tmp_path / 't.c').write_text(
        '#include <string.h>\n#include "ui_tokens.h"\n'
        '_Static_assert(UI_BUILTIN_THEME_COUNT == 5, "five built-in themes");\n'
        '_Static_assert(sizeof(UI_THEME_DEFAULT_RGB565) == 2 * UI_TK_COUNT, "default alias is the 565 table");\n'
        '_Static_assert(sizeof(UI_THEME_DEFAULT_RGB888) == 4 * UI_TK_COUNT, "default alias is the 888 table");\n'
        'int main(void) {\n'
        '    volatile int zero = 0;\n'
        '    if (UI_THEME_DEFAULT_RGB565 != UI_BUILTIN_THEMES[zero].rgb565) return 6;\n'
        '    if (UI_THEME_DEFAULT_RGB888 != UI_BUILTIN_THEMES[zero].rgb888) return 6;\n'
        '    if (strcmp(UI_THEME_DEFAULT_ID, UI_BUILTIN_THEMES[0].id) != 0) return 7;\n'
        '    if (strcmp(UI_THEME_DEFAULT_NAME, UI_BUILTIN_THEMES[0].name) != 0) return 7;\n'
        '    if (UI_THEME_DEFAULT_SCHEME != UI_BUILTIN_THEMES[0].scheme) return 8;\n'
        '    if (UI_THEME_DEFAULT_TILE_STYLE != UI_BUILTIN_THEMES[0].switches[UI_SWITCH_TILE_STYLE]) return 8;\n'
        '    if (UI_THEME_DEFAULT_RADIUS != UI_BUILTIN_THEMES[0].switches[UI_SWITCH_RADIUS]) return 8;\n'
        '    if (UI_THEME_DEFAULT_BAR_STYLE != UI_BUILTIN_THEMES[0].switches[UI_SWITCH_BAR_STYLE]) return 8;\n'
        '    if (UI_THEME_DEFAULT_TYPEFACE != UI_BUILTIN_THEMES[0].switches[UI_SWITCH_TYPEFACE]) return 8;\n'
        + ''.join('    %s\n' % c for c in checks) +
        '    return 0;\n}\n')
    exe = tmp_path / 't'
    p = subprocess.run([cc, '-std=c11', '-Wall', '-Wextra', '-Werror', '-o', str(exe), str(tmp_path / 't.c')],
                       capture_output=True, text=True)
    assert p.returncode == 0, p.stderr
    assert subprocess.run([str(exe)]).returncode == 0


def test_c_header(core, resolved_all):
    h = emit.c_header(core, resolved_all[0])
    assert 'tools/gen_tokens.py' in h.split('\n', 3)[1] or 'tools/gen_tokens.py' in h[:400]
    assert re.findall(r'^#include\s+(\S+)', h, re.M) == ['<stdint.h>']
    names = re.findall(r'^\s+(UI_TK_[A-Z0-9_]+)', h, re.M)
    want = ['UI_TK_' + k.upper().replace('-', '_') for k in COLOR_KEYS] + ['UI_TK_COUNT']
    assert names == want
    assert 'UI_TK_BG = 0,' in h
    entry = _builtin_entries(h)[0]
    graphite = resolved_all[0]['colors']
    assert entry['rgb888'] == [int(graphite[k][1:], 16) for k in COLOR_KEYS]
    assert entry['rgb565'] == [color.to565(graphite[k]) for k in COLOR_KEYS]
    assert re.search(r'^#define UI_THEME_DEFAULT_RGB888\s+\(UI_BUILTIN_THEMES\[UI_BUILTIN_THEME_DEFAULT\]\.rgb888\)',
                     h, re.M)
    assert re.search(r'^#define UI_THEME_DEFAULT_RGB565\s+\(UI_BUILTIN_THEMES\[UI_BUILTIN_THEME_DEFAULT\]\.rgb565\)',
                     h, re.M)
    assert re.search(r'#define UI_TYPE_SIZE_NUM_M\s+28\b', h)
    assert re.search(r'#define UI_TYPE_SIZE_CLOCK_L\s+136\b', h)
    assert re.search(r'#define UI_SIZE_MARGIN\s+16\b', h)
    for name, value in (('UI_SIZE_BOOT_SEGMENT', 32), ('UI_SIZE_BOOT_GAP', 8), ('UI_SIZE_BOOT_RING', 152),
                        ('UI_MOTION_BOOT_MIN_MS', 500), ('UI_MOTION_BOOT_HOLD_MS', 150),
                        ('UI_MOTION_BOOT_PULSE_MS', 500), ('UI_MOTION_BOOT_STAGE_HINT_MS', 3000),
                        ('UI_MOTION_BOOT_LONG_MS', 20000), ('UI_MOTION_BOOT_TRAVEL_MS', 1000),
                        ('UI_MOTION_SOUND_CLOSE_MS', 6000), ('UI_MOTION_HUD_MS', 2000)):
        assert re.search(r'^#define %s\s+%d$' % (name, value), h, re.M), name
    assert re.search(r'#define UI_SPACE_3\s+12\b', h)
    assert re.search(r'#define UI_RADIUS_SOFT_TILE\s+18\b', h)
    assert re.search(r'#define UI_THEME_DEFAULT_TILE_STYLE\s+UI_TILE_STYLE_TINTED\b', h)
    assert re.search(r'#define UI_FIXED_MUTED_RGB888\s+0x8c92a5u', h)  # #8b93a1 snapped
    assert re.search(r'#define UI_FIXED_MUTED_RGB565\s+0x%04xu' % color.to565('#8b93a1'), h)
    assert re.search(r'#define UI_IMAGE_PANEL_OPA\s+117\b', h)


def test_c_header_additions(core, resolved_all):
    h = emit.c_header(core, resolved_all[0])
    for name, line, tracking in (('TEXT_S', 20, '0'), ('TEXT_M', 24, '0'), ('MONO_S', 20, '1'), ('MONO_M', 24, '0'),
                                 ('NUM_M', 36, r'\(-1\)'), ('NUM_L', 44, r'\(-2\)'), ('CLOCK_L', 136, r'\(-6\)'),
                                 ('CLOCK_S', 78, r'\(-3\)')):
        assert re.search(r'^#define UI_TYPE_LINE_%s\s+%d\b' % (name, line), h, re.M), name
        assert re.search(r'^#define UI_TYPE_TRACKING_%s\s+%s(\s|$)' % (name, tracking), h, re.M), name
    for alias, target in (('', 'TEXT_2'), ('_FILL', 'RAISE'), ('_EDGE', 'LINE'), ('_ON', 'BG')):
        assert re.search(r'^#define UI_TK_HUE_NEUTRAL%s\s+UI_TK_%s\b' % (alias, target), h, re.M), alias
    assert len(re.findall(r'^\s+UI_TK_[A-Z0-9_]+', h, re.M)) == 50  # 49 tokens + UI_TK_COUNT: no new colour ids
    blue = color.snap565('#58a6ff')
    assert re.search(r'^#define UI_IMAGE_HUE_BLUE_RGB888\s+0x%su' % color.fmt(blue)[1:], h, re.M)
    assert re.search(r'^#define UI_IMAGE_HUE_BLUE_RGB565\s+0x%04xu' % color.to565(blue), h, re.M)
    assert re.search(r'^#define UI_IMAGE_HUE_PINK_OPA\s+255\b', h, re.M)


def test_c_header_compiles(core, resolved_all, tmp_path):
    cc = shutil.which('cc') or shutil.which('gcc') or shutil.which('clang')
    if not cc:
        pytest.skip('no C compiler')
    (tmp_path / 'ui_tokens.h').write_text(emit.c_header(core, resolved_all[0]))
    (tmp_path / 't.c').write_text(
        '#include "ui_tokens.h"\n'
        '_Static_assert(UI_TK_COUNT == 49, "49 colour tokens");\n'
        '_Static_assert(UI_TK_HUE_FIRST + 7 * UI_TK_HUE_STRIDE + 3 == UI_TK_HUE_PINK_ON, "hue layout");\n'
        '_Static_assert(UI_TK_HUE_NEUTRAL_FILL == UI_TK_RAISE, "neutral alias");\n'
        '_Static_assert(UI_TK_ON_ERROR == UI_TK_BG, "on-error alias");\n'
        '_Static_assert(UI_SIZE_BOOT_RING == 4 * UI_SIZE_BOOT_SEGMENT + 3 * UI_SIZE_BOOT_GAP, "boot ring");\n'
        '_Static_assert(UI_MOTION_BOOT_LONG_MS > UI_MOTION_BOOT_STAGE_HINT_MS, "boot timings");\n'
        '_Static_assert(UI_TYPE_TRACKING_CLOCK_L == -6 && -UI_TYPE_TRACKING_NUM_M == 1, "negative macros");\n'
        'int main(void) { return (int)UI_THEME_DEFAULT_RGB565[UI_TK_HUE_NEUTRAL] +\n'
        '    UI_RADIUS_TABLE[UI_THEME_DEFAULT_RADIUS][UI_RADIUS_TILE]; }\n')
    p = subprocess.run([cc, '-std=c11', '-Wall', '-Wextra', '-Werror', '-fsyntax-only', str(tmp_path / 't.c')],
                       capture_output=True, text=True)
    assert p.returncode == 0, p.stderr


# ---- fixtures and determinism -------------------------------------------------------------------------------------

INVALID_CASES = ('muted-contrast', 'hue-contrast', 'on-contrast', 'distinct-surfaces', 'text-after-snap', 'line-step',
                 'text-on-raise', 'missing-key', 'unknown-key', 'bad-format', 'bad-id', 'bad-colour', 'bad-name')
EXPECTED_RULES = {'muted-contrast': {'muted-contrast'}, 'hue-contrast': {'hue-contrast'},
                  'on-contrast': {'on-contrast'}, 'distinct-surfaces': {'distinct-surfaces', 'surface-step'},
                  'text-after-snap': {'text-contrast'}, 'line-step': {'line-step'}, 'text-on-raise': {'text-contrast'}}
STRUCTURAL = {'missing-key': 'neutrals.bg', 'unknown-key': 'colour', 'bad-format': 'format', 'bad-id': 'id',
              'bad-colour': 'neutrals.text', 'bad-name': 'name'}


def expected_fixture_names():
    names = set()
    for t in SHIPPED:
        names |= {'source_%s.json' % t, 'resolved_%s.json' % t, 'section_%s.json' % t}
    names.add('section_alt_example.json')
    names |= {'invalid_%s.json' % c for c in INVALID_CASES}
    names |= {'image_fmt%d.json' % n for n in (0, 1, 2)}
    return names


def test_generated_fixture_set(root):
    out = emit.generate(root)
    assert {p.rsplit('/', 1)[1] for p in out if p.startswith(FIX + '/')} == expected_fixture_names()
    assert len(out) == len(expected_fixture_names()) + 2


def test_builtin_sections_carry_no_alt(root):
    out = emit.generate(root)
    for t in SHIPPED:
        m = cbor2.loads(bytes.fromhex(json.loads(out['%s/section_%s.json' % (FIX, t)])['cbor_hex']))
        assert 'alt' not in m


def _hexed(obj):
    if isinstance(obj, dict):
        return {k: _hexed(v) for k, v in obj.items()}
    if isinstance(obj, list):
        return [_hexed(v) for v in obj]
    return obj.hex() if isinstance(obj, bytes) else obj


def test_section_alt_example_fixture(root, resolved_all):
    fx = json.loads(emit.generate(root)['%s/section_alt_example.json' % FIX])
    assert list(fx) == ['cbor_hex', 'decoded']
    raw = bytes.fromhex(fx['cbor_hex'])
    t = _by_id(resolved_all)
    assert raw == emit.section_cbor(t['graphite'], alt=emit.example_user_themes(resolved_all))
    assert fx['decoded'] == _hexed(cbor2.loads(raw))
    assert list(fx['decoded']) == ['c', 'v', 'id', 'sw', 'alt', 'scheme']  # the canonical order
    assert fx['decoded']['c'] == fx['decoded']['c'].lower() and len(fx['decoded']['c']) == 196
    assert [(a['id'], a['name']) for a in fx['decoded']['alt']] == [('tide', 'Tide'), ('dawn', 'Dawn')]
    # derived from the slate and paper sources: same colours, scheme and switches
    for a, base in zip(fx['decoded']['alt'], ('slate', 'paper')):
        b = _hexed(cbor2.loads(emit.section_cbor(t[base])))
        assert (a['c'], a['scheme'], a['sw']) == (b['c'], b['scheme'], b['sw'])


def test_section_alt_example_uses_no_builtin_id(root, core):
    # user themes never carry a built-in id
    fx = json.loads(emit.generate(root)['%s/section_alt_example.json' % FIX])
    builtin = set(core['themes']) | set(SHIPPED)
    assert fx['decoded']['id'] in builtin  # the active theme here is a built-in (graphite)
    assert fx['decoded']['alt'] and not {a['id'] for a in fx['decoded']['alt']} & builtin


def test_invalid_fixtures(root, core, sources):
    from m80design.resolve import ThemeError
    from m80design.validate import validate, validate_findings
    out = emit.generate(root)
    for case in INVALID_CASES:
        fx = json.loads(out['%s/invalid_%s.json' % (FIX, case)])
        src = fx['source']
        if case in STRUCTURAL:
            assert list(fx) == ['source', 'error']
            with pytest.raises(ThemeError) as ei:
                resolve(src, core)
            assert fx['error'] == {'key': ei.value.key, 'message': ei.value.message}
            assert fx['error']['key'] == STRUCTURAL[case]
        else:
            assert list(fx) == ['source', 'findings']
            r = resolve(src, core)
            assert fx['findings'] == validate_findings(r, core)
            assert [f['message'] for f in fx['findings']] == validate(r, core)  # exactly validate()'s output
            assert fx['findings'] and {f['rule'] for f in fx['findings']} == EXPECTED_RULES[case], fx['findings']
    # the snap case passes 7:1 against every surface before snapping
    src = json.loads(out['%s/invalid_text-after-snap.json' % FIX])['source']
    n = src['neutrals']
    assert min(color.contrast(n['text'], n[k]) for k in ('bg', 'surface', 'surface-2', 'raise')) >= 7.0
    assert json.loads(out['%s/invalid_bad-colour.json' % FIX])['source']['neutrals']['text'].endswith('\n')
    assert json.loads(out['%s/invalid_bad-format.json' % FIX])['source']['format'] == 2
    name = json.loads(out['%s/invalid_bad-name.json' % FIX])['source']['name']
    assert len(name) <= 48 < len(name.encode('utf-8'))  # within 48 characters, over 48 bytes
    # every case is a mutation of the default theme source
    for case in INVALID_CASES:
        src = json.loads(out['%s/invalid_%s.json' % (FIX, case)])['source']
        assert src.get('id') in ('graphite', 'Graphite')


def test_image_fixtures(root):
    from m80design import image
    out = emit.generate(root)
    for fmt in (0, 1, 2):
        fx = json.loads(out['%s/image_fmt%d.json' % (FIX, fmt)])
        assert list(fx) == ['hex', 'w', 'h', 'fmt', 'rgb888', 'alpha']
        data = bytes.fromhex(fx['hex'])
        assert (fx['w'], fx['h'], fx['fmt']) == (4, 4, fmt)
        assert image.decode(data) == {k: fx[k] for k in ('w', 'h', 'fmt', 'rgb888', 'alpha')}
        assert image.encode(4, 4, fmt, rgb=fx['rgb888'], alpha=fx['alpha']) == data
        if fmt != 2:
            px = [c for row in fx['rgb888'] for c in row]
            assert len(set(px)) == 16
            assert {'#ff0000', '#00ff00', '#0000ff', '#ffffff', '#000000', '#848284'} <= set(px)
        else:
            assert fx['rgb888'] is None
        if fmt != 0:
            a = [v for row in fx['alpha'] for v in row]
            assert len(set(a)) == 16 and {0, 128, 255} <= set(a)
        else:
            assert fx['alpha'] is None


def test_fixtures(resolved_all, sources):
    files = emit.fixtures(resolved_all, sources)
    want = set()
    for t in SHIPPED:
        want |= {'%s/source_%s.json' % (FIX, t), '%s/resolved_%s.json' % (FIX, t), '%s/section_%s.json' % (FIX, t)}
    want.add('%s/section_alt_example.json' % FIX)
    assert set(files) == want
    for r in resolved_all:
        t = r['id']
        assert json.loads(files['%s/resolved_%s.json' % (FIX, t)]) == r
        assert json.loads(files['%s/source_%s.json' % (FIX, t)]) == sources[t]
        assert json.loads(files['%s/section_%s.json' % (FIX, t)]) == {'cbor_hex': emit.section_cbor(r).hex()}
    for text in files.values():
        assert text.endswith('\n')


def test_generate_is_deterministic_and_portable(root):
    a = emit.generate(root)
    b = emit.generate(root)
    assert a == b
    assert set(a) >= {HEADER, CSS}
    for path, text in a.items():
        assert text.endswith('\n'), path
        assert root not in text, path
        assert '/Users/' not in text and not re.search(r'[A-Za-z]:\\\\', text), path
    assert 'do not edit' in a[HEADER][:300] and 'tools/gen_tokens.py' in a[HEADER][:300]
    assert 'do not edit' in a[CSS][:300] and 'tools/gen_tokens.py' in a[CSS][:300]


# ---- tools/gen_tokens.py ------------------------------------------------------------------------------------------

def _gen(tree, *args):
    return subprocess.run([sys.executable, GEN, '--root', str(tree), *args], capture_output=True, text=True)


@pytest.fixture
def tree(tmp_path):
    shutil.copytree(os.path.join(ROOT, 'design', 'tokens'), tmp_path / 'design' / 'tokens')
    shutil.copytree(os.path.join(ROOT, 'design', 'assets', 'wallpapers'), tmp_path / 'design' / 'assets' / 'wallpapers')
    return tmp_path


def test_check_passes_on_fresh_tree_and_fails_after_one_byte_changes(tree):
    p = _gen(tree, '--check')
    assert p.returncode == 1  # nothing generated yet: every output is missing
    assert HEADER in p.stdout
    p = _gen(tree)
    assert p.returncode == 0, p.stdout + p.stderr
    p = _gen(tree, '--check')
    assert p.returncode == 0, p.stdout + p.stderr
    for rel in (HEADER, CSS, FIX + '/section_paper.json'):
        path = tree / rel
        data = bytearray(path.read_bytes())
        orig = bytes(data)
        i = len(data) // 2
        data[i] = data[i] ^ 0x01
        path.write_bytes(bytes(data))
        p = _gen(tree, '--check')
        assert p.returncode == 1
        assert rel in p.stdout
        path.write_bytes(orig)
    assert _gen(tree, '--check').returncode == 0


def test_check_flags_a_stray_fixture(tree):
    assert _gen(tree).returncode == 0
    stray = tree / FIX / 'resolved_gone.json'
    stray.write_text('{}\n')
    p = _gen(tree, '--check')
    assert p.returncode == 1 and 'resolved_gone.json' in p.stdout
    # an unrelated file in the fixtures folder (e.g. the contract's README) is not the generator's business
    stray.unlink()
    (tree / FIX / 'README.md').write_text('notes\n')
    (tree / FIX / 'ipc_theme_get.json').write_text('{}\n')
    assert _gen(tree, '--check').returncode == 0


@pytest.mark.parametrize('name', ['invalid_gone.json', 'image_fmt9.json', 'section_old.json', 'source_old.json'])
def test_check_flags_strays_of_every_generated_family(tree, name):
    assert _gen(tree).returncode == 0
    (tree / FIX / name).write_text('{}\n')
    p = _gen(tree, '--check')
    assert p.returncode == 1 and name in p.stdout


@pytest.mark.parametrize('name', ['invalid_bad-id.json', 'image_fmt1.json', 'section_alt_example.json'])
def test_check_flags_stale_new_fixtures(tree, name):
    assert _gen(tree).returncode == 0
    path = tree / FIX / name
    path.write_text(path.read_text()[:-2] + ' }\n')  # same JSON, different bytes
    p = _gen(tree, '--check')
    assert p.returncode == 1 and name in p.stdout


def test_invalid_theme_writes_nothing(tree):
    path = tree / 'design' / 'tokens' / 'themes' / 'ember.json'
    src = json.loads(path.read_text())
    src['neutrals']['muted'] = src['neutrals']['surface']
    path.write_text(json.dumps(src, indent=2) + '\n')
    p = _gen(tree)
    assert p.returncode == 1
    assert 'ember' in p.stdout + p.stderr and 'muted' in p.stdout + p.stderr
    assert not (tree / HEADER).exists() and not (tree / CSS).exists()


def test_malformed_theme_names_the_key(tree):
    path = tree / 'design' / 'tokens' / 'themes' / 'midnight.json'
    src = json.loads(path.read_text())
    del src['hues']['pink']
    path.write_text(json.dumps(src, indent=2) + '\n')
    p = _gen(tree)
    assert p.returncode == 1
    assert 'hues.pink' in p.stdout + p.stderr
    assert not (tree / HEADER).exists()


def test_theme_file_id_must_match_name(tree):
    path = tree / 'design' / 'tokens' / 'themes' / 'paper.json'
    src = json.loads(path.read_text())
    src['id'] = 'papyrus'
    path.write_text(json.dumps(src, indent=2) + '\n')
    p = _gen(tree)
    assert p.returncode == 1 and 'papyrus' in p.stdout + p.stderr


def test_unlisted_theme_file_is_an_error(tree):
    shutil.copy(tree / 'design' / 'tokens' / 'themes' / 'paper.json', tree / 'design' / 'tokens' / 'themes' / 'x.json')
    p = _gen(tree)
    assert p.returncode == 1 and 'x.json' in p.stdout + p.stderr


def test_broken_core_is_a_clean_error(tree):
    core = tree / 'design' / 'tokens' / 'core.json'
    core.write_text(core.read_text().replace('"validate"', '"checks"'))
    p = _gen(tree)
    assert p.returncode == 1
    assert 'Traceback' not in p.stderr and 'core.json' in p.stderr and 'validate' in p.stderr
    core.write_text('{"format": 1, "format": 2}')
    p = _gen(tree, '--check')
    assert p.returncode == 1 and 'Traceback' not in p.stderr and 'duplicate' in p.stderr


# ---- default wallpaper of the shipped themes ----------------------------------------------------------------------

PAIRED = {'graphite': 'contour', 'slate': 'phase', 'midnight': 'orbit', 'ember': 'tide', 'paper': 'fold'}


def test_shipped_themes_name_their_paired_starter(root):
    out = emit.generate(root)
    for t, wp in PAIRED.items():
        assert json.loads(out['%s/source_%s.json' % (FIX, t)])['default-wallpaper'] == wp
        assert json.loads(out['%s/resolved_%s.json' % (FIX, t)])['default-wallpaper'] == wp


def test_section_cbor_does_not_carry_the_default_wallpaper(root):
    out = emit.generate(root)
    for t in SHIPPED:
        raw = bytes.fromhex(json.loads(out['%s/section_%s.json' % (FIX, t)])['cbor_hex'])
        m = cbor2.loads(raw)
        assert set(m) == {'v', 'id', 'scheme', 'sw', 'c'}
        assert PAIRED[t].encode() not in raw


def _set_wallpaper(tree, theme, value):
    path = tree / 'design' / 'tokens' / 'themes' / (theme + '.json')
    src = json.loads(path.read_text())
    src['default-wallpaper'] = value
    path.write_text(json.dumps(src, indent=2) + '\n')


def test_builtin_default_wallpaper_must_be_a_starter(tree):
    _set_wallpaper(tree, 'ember', 'nosuch')
    p = _gen(tree)
    assert p.returncode == 1
    assert 'ember' in p.stdout + p.stderr and 'default-wallpaper' in p.stdout + p.stderr
    assert not (tree / HEADER).exists()


def test_builtin_default_wallpaper_must_suit_the_theme(tree):
    _set_wallpaper(tree, 'paper', 'orbit')  # a real starter, but it suits midnight only
    p = _gen(tree)
    assert p.returncode == 1
    assert 'paper' in p.stdout + p.stderr and 'default-wallpaper' in p.stdout + p.stderr
    assert not (tree / HEADER).exists()


def test_builtin_default_wallpaper_may_be_absent_or_null(tree):
    _set_wallpaper(tree, 'paper', None)
    assert _gen(tree).returncode == 0
