"""Generated outputs: the firmware header, the CSS variables, the theme contract fixtures and theme section CBOR.

generate(root) loads design/tokens, resolves and validates every theme listed in core.json "themes" (the first is
the default compiled into the firmware) and returns {repo-relative path: file text}. Nothing is returned, and so
nothing is written, unless every theme resolves and validates.

Every colour the keyboard draws is emitted RGB565-snapped: theme colours by resolution, and the on-image and fixed
colours here. The C RGB888 values are the snapped values expanded, so lv_color_hex() on them and the RGB565 word give
the same panel colour.
"""
import copy
import json
import os
import re

import cbor2

from . import color, image
from .resolve import (COLOR_KEYS, HUES, NAME_MAX_BYTES, SCHEMES, SWITCHES, ThemeError, color_aliases, load_core,
                      load_source, resolve)
from .validate import validate, validate_findings

GENERATOR = 'tools/gen_tokens.py'
CORE_PATH = 'design/tokens/core.json'
THEMES_DIR = 'design/tokens/themes'
WALLPAPERS_PATH = 'design/assets/wallpapers/wallpapers.json'
HEADER_PATH = 'firmware/components/ui/include/ui_tokens.h'
CSS_PATH = 'host/ui/src/styles/tokens.css'
FIXTURES_DIR = 'docs/contracts/theme/fixtures'
# Every fixture file name the generator owns (README.md and the hand-made ipc_theme_*.json are not among them).
FIXTURE_NAME = re.compile(r'(?:(?:source|resolved|section)_[a-z][a-z0-9-]*|section_alt_example'
                          r'|invalid_[a-z][a-z0-9-]*|image_fmt[0-9]+)\.json')
SECTION_VERSION = 1
ALT_MAX = 8  # user themes in a section's "alt" list
ALT_NAME_MAX = NAME_MAX_BYTES  # bytes of UTF-8; resolve() already enforces it, section_cbor keeps it as a guard
# section_alt_example.json: the active built-in theme, and example user themes for its alt list, each derived from a
# built-in (same colours and switches) under its own id and name. User themes never carry a built-in id.
ALT_EXAMPLE_ACTIVE = 'graphite'
ALT_EXAMPLE_USERS = (('slate', 'tide', 'Tide'), ('paper', 'dawn', 'Dawn'))  # (derived from, id, name)

_REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', '..'))


class GenerateError(Exception):
    """The token sources cannot be turned into outputs; problems is a list of messages naming file and key."""

    def __init__(self, problems):
        super().__init__('\n'.join(problems))
        self.problems = problems


def _snap(hex_str):
    return color.fmt(color.snap565(hex_str))


def _opa(pct):
    """Percent -> LVGL opacity 0..255, rounded half up."""
    return (pct * 255 + 50) // 100


def _c_name(key):
    return key.upper().replace('-', '_')


def _json(obj):
    return json.dumps(obj, indent=2, ensure_ascii=False) + '\n'


# ---- loading ------------------------------------------------------------------------------------------------------

def load_all(root):
    """(core, {id: source}, [resolved...]) for the themes core.json lists, in that order; raises GenerateError."""
    try:
        core = load_core(os.path.join(root, CORE_PATH))
    except (OSError, ValueError) as e:
        raise GenerateError(['%s: %s' % (CORE_PATH, e)]) from None
    listed = list(core['themes'])
    problems = []
    themes_dir = os.path.join(root, THEMES_DIR)
    on_disk = sorted(f[:-5] for f in os.listdir(themes_dir) if f.endswith('.json')) if os.path.isdir(themes_dir) else []
    for tid in on_disk:
        if tid not in listed:
            problems.append('%s/%s.json: not listed in %s "themes"' % (THEMES_DIR, tid, CORE_PATH))
    sources, resolved = {}, []
    for tid in listed:
        rel = '%s/%s.json' % (THEMES_DIR, tid)
        if tid not in on_disk:
            problems.append('%s: listed in %s "themes" but missing' % (rel, CORE_PATH))
            continue
        try:
            src = load_source(os.path.join(root, *rel.split('/')))
            r = resolve(src, core)
        except ThemeError as e:
            problems.append('%s: %s' % (rel, e))
            continue
        if r['id'] != tid:
            problems.append('%s: id: %r does not match the file name' % (rel, r['id']))
            continue
        findings = validate(r, core)
        problems += ['%s: %s' % (rel, f) for f in findings]
        sources[tid] = src
        resolved.append(r)
    problems += _wallpaper_problems(root, sources)
    if problems:
        raise GenerateError(problems)
    return core, sources, resolved


def _wallpaper_problems(root, sources):
    """The shipped themes' default-wallpaper, when set, is a starter in wallpapers.json that suits the theme.
    Only the built-ins are held to this; the general resolver accepts any non-empty id (user themes)."""
    named = {tid: s['default-wallpaper'] for tid, s in sources.items() if s.get('default-wallpaper') is not None}
    if not named:
        return []
    try:
        with open(os.path.join(root, *WALLPAPERS_PATH.split('/')), encoding='utf-8') as f:
            starters = {w['id']: w for w in json.load(f)}
    except (OSError, ValueError, KeyError, TypeError) as e:
        return ['%s: %s' % (WALLPAPERS_PATH, e)]
    out = []
    for tid, wp in named.items():
        rel = '%s/%s.json' % (THEMES_DIR, tid)
        if wp not in starters:
            out.append('%s: default-wallpaper: %r is not a starter in %s' % (rel, wp, WALLPAPERS_PATH))
        elif tid not in starters[wp].get('suits', []):
            out.append('%s: default-wallpaper: starter %r does not suit theme %r (suits %s)'
                       % (rel, wp, tid, ', '.join(starters[wp].get('suits', [])) or 'none'))
    return out


def generate(root):
    """{repo-relative path: text} for every generated file. Raises GenerateError if any theme is unusable."""
    core, sources, resolved = load_all(root)
    out = {HEADER_PATH: c_header(core, resolved[0], resolved), CSS_PATH: css(core, resolved)}
    out.update(fixtures(resolved, sources))
    out.update(invalid_fixtures(core, sources[resolved[0]['id']]))
    out.update(image_fixtures())
    return out


def stale(root, outputs):
    """Repo-relative paths whose file is missing or differs from outputs, plus stray fixture files, sorted."""
    bad = []
    for rel, text in outputs.items():
        path = os.path.join(root, *rel.split('/'))
        try:
            with open(path, 'rb') as f:
                if f.read() != text.encode('utf-8'):
                    bad.append(rel)
        except FileNotFoundError:
            bad.append(rel)
    return sorted(bad) + strays(root, outputs)


def strays(root, outputs):
    """Fixture files that look generated (source_/resolved_/section_<id>.json) but this run did not produce."""
    d = os.path.join(root, *FIXTURES_DIR.split('/'))
    if not os.path.isdir(d):
        return []
    return ['%s/%s' % (FIXTURES_DIR, f) for f in sorted(os.listdir(d))
            if FIXTURE_NAME.fullmatch(f) and '%s/%s' % (FIXTURES_DIR, f) not in outputs]


def write(root, outputs):
    """Write every output whose content changed; returns the repo-relative paths written."""
    written = []
    for rel, text in sorted(outputs.items()):
        path = os.path.join(root, *rel.split('/'))
        data = text.encode('utf-8')
        try:
            with open(path, 'rb') as f:
                if f.read() == data:
                    continue
        except FileNotFoundError:
            pass
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, 'wb') as f:
            f.write(data)
        written.append(rel)
    return written


# ---- theme section ------------------------------------------------------------------------------------------------

def _theme_fields(resolved):
    """id, scheme, sw and c of a resolved theme: c is the 49 colours as little-endian RGB565 in COLOR_KEYS order."""
    return {'id': resolved['id'], 'scheme': SCHEMES.index(resolved['scheme']),
            'sw': [SWITCHES[k].index(resolved['switches'][k]) for k in SWITCHES],
            'c': b''.join(color.to565(resolved['colors'][k]).to_bytes(2, 'little') for k in COLOR_KEYS)}


def section_cbor(resolved, alt=None):
    """The theme.cbor profile section, canonical CBOR (keys length first, then bytewise):
    {"v": 1, "id", "scheme": 0 dark | 1 light, "sw": [tile-style, radius, bar-style, typeface], "c": 98 bytes}, plus
    "alt" when alt lists user themes (resolved, at most 8, distinct ids, names up to 48 bytes of UTF-8) for the
    keyboard's picker: each {"id", "name", "scheme", "sw", "c"}. An empty or absent alt list emits no "alt" key."""
    m = {'v': SECTION_VERSION, **_theme_fields(resolved)}
    if alt:
        if len(alt) > ALT_MAX:
            raise ValueError('alt holds at most %d themes, not %d' % (ALT_MAX, len(alt)))
        ids = [a['id'] for a in alt]
        if len(set(ids)) != len(ids):
            raise ValueError('alt theme ids must be distinct: %s' % ', '.join(ids))
        entries = []
        for a in alt:
            if len(a['name'].encode('utf-8')) > ALT_NAME_MAX:
                raise ValueError('alt theme %s: name is over %d bytes of UTF-8' % (a['id'], ALT_NAME_MAX))
            entries.append({'name': a['name'], **_theme_fields(a)})
        m['alt'] = entries
    return cbor2.dumps(m, canonical=True)


def _hexed(obj):
    """A decoded CBOR value with every byte string spelled as lowercase hex (for JSON fixtures)."""
    if isinstance(obj, dict):
        return {k: _hexed(v) for k, v in obj.items()}
    if isinstance(obj, list):
        return [_hexed(v) for v in obj]
    return obj.hex() if isinstance(obj, bytes) else obj


def fixtures(resolved_all, sources=None):
    """{repo-relative path: text}: source_<id>.json, resolved_<id>.json and section_<id>.json ({"cbor_hex"}) per
    theme, and section_alt_example.json ({"cbor_hex", "decoded"}: ALT_EXAMPLE_ACTIVE with the example user themes,
    example_user_themes(), as its alt list).

    sources maps id -> theme source; when omitted the sources are read from design/tokens/themes of this checkout.
    """
    out = {}
    for r in resolved_all:
        tid = r['id']
        src = sources[tid] if sources is not None else load_source(os.path.join(_REPO, THEMES_DIR, tid + '.json'))
        out['%s/source_%s.json' % (FIXTURES_DIR, tid)] = _json(src)
        out['%s/resolved_%s.json' % (FIXTURES_DIR, tid)] = _json(r)
        out['%s/section_%s.json' % (FIXTURES_DIR, tid)] = _json({'cbor_hex': section_cbor(r).hex()})
    by_id = {r['id']: r for r in resolved_all}
    if ALT_EXAMPLE_ACTIVE not in by_id:
        raise ValueError('section_alt_example needs the theme %s' % ALT_EXAMPLE_ACTIVE)
    raw = section_cbor(by_id[ALT_EXAMPLE_ACTIVE], alt=example_user_themes(resolved_all))
    out['%s/section_alt_example.json' % FIXTURES_DIR] = _json({'cbor_hex': raw.hex(),
                                                              'decoded': _hexed(cbor2.loads(raw))})
    return out


def example_user_themes(resolved_all):
    """The example user themes (ALT_EXAMPLE_USERS) as resolved themes: copies of built-ins with a new id and name.
    Raises ValueError if a base theme is missing or an example id or name is a built-in's."""
    by_id = {r['id']: r for r in resolved_all}
    names = {r['name'] for r in resolved_all}
    out = []
    for base, tid, name in ALT_EXAMPLE_USERS:
        if base not in by_id:
            raise ValueError('example user theme %s needs the theme %s' % (tid, base))
        if tid in by_id or name in names:
            raise ValueError('example user theme %s / %s reuses a built-in id or name' % (tid, name))
        u = copy.deepcopy(by_id[base])
        u['id'], u['name'] = tid, name
        out.append(u)
    return out


def _set(section, **values):
    """A mutation setting values in source[section] (or the top level); raise_ / on_accent name raise / on-accent."""
    def mutate(src):
        (src[section] if section else src).update({k.rstrip('_').replace('_', '-'): v for k, v in values.items()})
    return mutate


# Invalid sources: each a mutation of the default theme source. Validation cases record exactly what validate()
# reports; structural cases record the ThemeError. text-after-snap passes 7:1 against every surface before snapping.
INVALID_CASES = (
    ('muted-contrast', lambda s: s['neutrals'].update(muted=s['neutrals']['surface'])),
    ('hue-contrast', _set('hues', blue='#202838')),
    ('on-contrast', _set(None, on_accent='#ffffff')),
    ('distinct-surfaces', lambda s: s['neutrals'].update({'raise': s['neutrals']['surface-2']})),
    ('text-after-snap', _set('neutrals', raise_='#313039', text='#c0c0c0')),
    ('line-step', lambda s: s['neutrals'].update(line=s['neutrals']['surface'])),
    ('text-on-raise', _set('neutrals', raise_='#5a5e66')),
    ('missing-key', lambda s: s['neutrals'].pop('bg')),
    ('unknown-key', _set(None, colour='#ffffff')),
    ('bad-format', _set(None, format=2)),
    ('bad-id', _set(None, id='Graphite')),
    ('bad-colour', lambda s: s['neutrals'].update(text=s['neutrals']['text'] + '\n')),
    ('bad-name', _set(None, name='Gr\u00e4phite' * 6)),  # 48 characters but 54 bytes of UTF-8
)
STRUCTURAL_CASES = ('missing-key', 'unknown-key', 'bad-format', 'bad-id', 'bad-colour', 'bad-name')


def invalid_fixtures(core, source):
    """{repo-relative path: text}: invalid_<case>.json for INVALID_CASES applied to source (the default theme's).
    Raises GenerateError if a case stops showing what it is named for."""
    out, problems = {}, []
    for case, mutate in INVALID_CASES:
        src = copy.deepcopy(source)
        mutate(src)
        try:
            r = resolve(src, core)
        except ThemeError as e:
            fx = {'source': src, 'error': {'key': e.key, 'message': e.message}}
            if case not in STRUCTURAL_CASES:
                problems.append('invalid_%s: unexpected structural error %s' % (case, e))
        else:
            fx = {'source': src, 'findings': validate_findings(r, core)}
            if case in STRUCTURAL_CASES or not fx['findings']:
                problems.append('invalid_%s: the mutated source %s' % (
                    case, 'resolves' if case in STRUCTURAL_CASES else 'is valid'))
        if case == 'text-after-snap':
            n = src['neutrals']
            before = min(color.contrast(n['text'], n[k]) for k in ('bg', 'surface', 'surface-2', 'raise'))
            if before < core['validate']['text']:
                problems.append('invalid_text-after-snap: the text already fails before snapping')
        out['%s/invalid_%s.json' % (FIXTURES_DIR, case)] = _json(fx)
    if problems:
        raise GenerateError(problems)
    return out


# A 4 x 4 sample image: 16 distinct colours (RGB565 has no exact mid grey: #808080 is stored as #848284) and alphas.
IMAGE_SAMPLE_RGB = ('#ff0000', '#00ff00', '#0000ff', '#ffffff',
                    '#000000', '#848284', '#ffff00', '#00ffff',
                    '#ff00ff', '#ffae31', '#39db84', '#5aa6ff',
                    '#ad8eff', '#ff5d5a', '#101418', '#eff3f7')
IMAGE_SAMPLE_ALPHA = (0, 16, 32, 48, 64, 80, 96, 112, 128, 144, 160, 176, 192, 208, 224, 255)


def _rows4(flat):
    return [list(flat[i:i + 4]) for i in range(0, 16, 4)]


def image_fixtures():
    """{repo-relative path: text}: image_fmt<n>.json ({"hex", "w", "h", "fmt", "rgb888", "alpha"}) for fmt 0, 1, 2."""
    out = {}
    for fmt, (has_rgb, has_alpha) in sorted(image.FORMATS.items()):
        rgb = _rows4(IMAGE_SAMPLE_RGB) if has_rgb else None
        alpha = _rows4(IMAGE_SAMPLE_ALPHA) if has_alpha else None
        data = image.encode(4, 4, fmt, rgb=rgb, alpha=alpha)
        d = image.decode(data)
        out['%s/image_fmt%d.json' % (FIXTURES_DIR, fmt)] = _json(
            {'hex': data.hex(), 'w': d['w'], 'h': d['h'], 'fmt': d['fmt'], 'rgb888': d['rgb888'], 'alpha': d['alpha']})
    return out


# ---- CSS ----------------------------------------------------------------------------------------------------------

def _family(core, family, typeface):
    face = core['typeface'][typeface].get(family, family)
    return '"%s", %s' % (face, core['families'][face])


def _px(v):
    return '%gpx' % v


def _radius_vars(core, rset):
    v = {'--m80-radius-' + k: _px(n) for k, n in core['radius'][rset].items()}
    v.update({'--m80-radius-desktop-' + k: _px(n) for k, n in core['radius-desktop'][rset].items()})
    return v


def _typeface_vars(core, typeface):
    v = {'--m80-font-text': _family(core, 'Geist', typeface), '--m80-font-mono': _family(core, 'Geist Mono', typeface)}
    v.update({'--m80-type-%s-family' % k: _family(core, t['family'], typeface) for k, t in core['type'].items()})
    return v


def _image_value(entry):
    snapped = _snap(entry['color'])
    if entry['opacity'] >= 100:
        return snapped
    r, g, b = color.parse(snapped)
    return 'rgb(%d %d %d / %g)' % (r, g, b, entry['opacity'] / 100)


def css_variables(core, resolved_default):
    """The :root custom properties in order: {name: value}. Every --m80-* name the CSS defines is a key here."""
    v = {}
    v.update({'--m80-size-' + k: _px(n) for k, n in core['size'].items()})
    v.update({'--m80-size-desktop-' + k: _px(n) for k, n in core['size-desktop'].items()})
    v.update({'--m80-space-' + k: _px(n) for k, n in core['space'].items()})
    v.update(_radius_vars(core, resolved_default['switches']['radius']))
    typeface = resolved_default['switches']['typeface']
    fam = _typeface_vars(core, typeface)
    v['--m80-font-text'] = fam['--m80-font-text']
    v['--m80-font-mono'] = fam['--m80-font-mono']
    for k, t in core['type'].items():
        v['--m80-type-%s-family' % k] = fam['--m80-type-%s-family' % k]
        v['--m80-type-%s-weight' % k] = str(t['weight'])
        v['--m80-type-%s-size' % k] = _px(t['size'])
        v['--m80-type-%s-line' % k] = _px(t['line'])
        v['--m80-type-%s-tracking' % k] = _px(t['tracking'])
    for k, t in core['type-desktop'].items():
        v['--m80-type-desktop-%s-size' % k] = _px(t['size'])
        v['--m80-type-desktop-%s-line' % k] = _px(t['line'])
        v['--m80-type-desktop-%s-tracking' % k] = _px(t.get('tracking', 0))
    v.update({'--m80-weight-' + k: str(w) for k, w in core['weight'].items()})
    for prefix, section in (('--m80-motion-', 'motion'), ('--m80-motion-desktop-', 'motion-desktop')):
        for k, m in core[section].items():
            if 'curve' in m:
                v[prefix + k] = m['curve']
                continue
            v[prefix + k] = '%dms' % m['ms']
            if 'easing' in m:
                v[prefix + k + '-easing'] = m['easing']
    v.update({'--m80-shadow-' + k: _shadow(sh) for k, sh in core['shadow'].items()})
    v.update({'--m80-image-' + k: _image_value(e) for k, e in core['image'].items()})
    v.update({'--m80-fixed-' + k: _snap(c) for k, c in core['fixed'].items()})
    v.update(_theme_vars(core, resolved_default))
    return v


def _theme_vars(core, resolved):
    """A theme's colour variables, then the colour aliases and the desktop tokens made from theme colours. Those
    hold var(), and a custom property is resolved where it is declared (descendants inherit the result), so every
    theme block must redeclare them."""
    v = {'--m80-' + k: resolved['colors'][k] for k in COLOR_KEYS}
    v.update({'--m80-' + a: 'var(--m80-%s)' % k for a, k in color_aliases(core).items()})
    v.update({'--m80-desktop-' + k: 'color-mix(in srgb, var(--m80-%s) %d%%, transparent)' % (d['color'], d['opa'])
              for k, d in core['desktop'].items()})
    return v


def _len(n):
    return '0' if n == 0 else '%dpx' % n


def _shadow(sh):
    """A desktop shadow (never drawn on the keyboard, so its colour is not snapped)."""
    r, g, b = color.parse(sh['color'])
    return '%s %s %s rgb(%d %d %d / %g)' % (_len(sh['x']), _len(sh['y']), _len(sh['blur']), r, g, b, sh['opa'] / 100)


def _block(selector, decls, extra=()):
    lines = [selector + ' {']
    lines += ['  %s;' % e for e in extra]
    lines += ['  %s: %s;' % (k, val) for k, val in decls.items()]
    return '\n'.join(lines) + '\n}\n'


def css(core, resolved_all):
    """host/ui/src/styles/tokens.css: :root = core tokens + default theme; [data-theme|radius|typeface] blocks."""
    default = resolved_all[0]
    head = ('/*\n'
            ' * MASS80 design tokens as CSS custom properties.\n'
            ' * Generated by %s from design/tokens/; do not edit.\n'
            ' *\n'
            ' * :root carries the core tokens and the default theme (%s). On any element, data-theme="<id>",\n'
            ' * data-radius="sharp|soft|round" and data-typeface="geist|alexandria" switch its subtree. Colours are\n'
            ' * RGB565-snapped, so the desktop shows exactly what the keyboard panel shows.\n'
            ' */\n' % (GENERATOR, default['id']))
    parts = [head, _block(':root', css_variables(core, default), ['color-scheme: ' + default['scheme']])]
    for r in resolved_all:
        parts.append(_block('[data-theme="%s"]' % r['id'], _theme_vars(core, r), ['color-scheme: ' + r['scheme']]))
    for rset in SWITCHES['radius']:
        parts.append(_block('[data-radius="%s"]' % rset, _radius_vars(core, rset)))
    for tf in SWITCHES['typeface']:
        parts.append(_block('[data-typeface="%s"]' % tf, _typeface_vars(core, tf)))
    return '\n'.join(parts)


# ---- C header -----------------------------------------------------------------------------------------------------

def _define(name, value, comment=None, width=40):
    line = '#define %-*s %s' % (width, name, value)
    return line + ('  /* %s */' % comment if comment else '')


def _enum(type_name, prefix, names, count=True, comment=None):
    lines = ['/* %s */' % comment] if comment else []
    lines.append('typedef enum {')
    for i, n in enumerate(names):
        lines.append('    %s%s%s,' % (prefix, _c_name(n), ' = 0' if i == 0 else ''))
    if count:
        lines.append('    %sCOUNT' % prefix)
    lines.append('} %s;' % type_name)
    return lines


_SWITCH_C = {'tile-style': 'TILE_STYLE', 'radius': 'RADIUS_SET', 'bar-style': 'BAR_STYLE', 'typeface': 'TYPEFACE'}


def _builtin_entry(r):
    L = ['    {',
         '        .id = "%s",' % r['id'],
         '        .name = "%s",' % r['name'],
         '        .scheme = UI_SCHEME_%s,' % _c_name(r['scheme']),
         '        .switches = {%s},' % ', '.join('UI_%s_%s' % (_SWITCH_C[sw], _c_name(r['switches'][sw]))
                                               for sw in SWITCHES),
         '        .rgb565 = {']
    L += ['            0x%04xu, /* %s */' % (color.to565(r['colors'][k]), k) for k in COLOR_KEYS]
    L += ['        },', '        .rgb888 = {']
    L += ['            0x%su, /* %s */' % (r['colors'][k][1:], k) for k in COLOR_KEYS]
    L += ['        },', '    },']
    return L


def c_header(core, resolved_default, builtins=None):
    """firmware/components/ui/include/ui_tokens.h: the core keyboard tokens and the built-in themes (builtins, the
    resolved themes in picker order; the first must be resolved_default, and alone it is the default)."""
    d = resolved_default
    builtins = list(builtins) if builtins is not None else [d]
    if not builtins or builtins[0] != d:
        raise ValueError('the first built-in theme must be the default theme')
    for r in builtins:
        if any(c in r['name'] for c in '"\\') or not r['name'].isprintable():
            raise ValueError('theme %s: name cannot be written as a C string literal as is' % r['id'])
    L = ['/*',
         ' * MASS80 design tokens for the keyboard UI: colour token ids, the default theme (%s), switch enums,'
         % d['id'],
         ' * metrics, radius sets, type sizes, motion, the on-image set and the fixed (theme-independent) colours.',
         ' * Generated by %s from design/tokens/; do not edit.' % GENERATOR,
         ' * Colours are RGB565-snapped; each RGB888 value is its RGB565 value expanded back to 8 bits.',
         ' */',
         '#pragma once',
         '#include <stdint.h>',
         '',
         _define('UI_THEME_FORMAT', core['format']),
         _define('UI_THEME_SECTION_VERSION', SECTION_VERSION, 'theme.cbor "v"'),
         '']
    names = ['UI_TK_%s%s,' % (_c_name(k), ' = 0' if i == 0 else '') for i, k in enumerate(COLOR_KEYS)]
    L += ['/* Colour tokens, in theme order (append-only). Theme section "c" holds token i as little-endian RGB565:',
          ' * c[2*i] | c[2*i + 1] << 8. */',
          'typedef enum {']
    L += ['    %-26s /* %2d %s */' % (n, i, k) for i, (n, k) in enumerate(zip(names, COLOR_KEYS))]
    L += ['    UI_TK_COUNT', '} ui_token_t;', '']
    L += _enum('ui_hue_t', 'UI_HUE_', ['neutral'] + list(HUES),
               comment='Hue index stored by buttons and stat rows. 0 is neutral: draw it with UI_TK_HUE_NEUTRAL*.')
    L += [_define('UI_TK_HUE_FIRST', 'UI_TK_HUE_RED', 'hue h (1..8): base UI_TK_HUE_FIRST + (h - 1) * 4'),
          _define('UI_TK_HUE_STRIDE', 4, 'then +0 hue, +1 fill, +2 edge, +3 on'),
          '/* Colour aliases: hue 0 (neutral) and on-error have no colour tokens of their own; these name the tokens',
          ' * they draw with. */']
    L += [_define('UI_TK_' + _c_name(a), 'UI_TK_' + _c_name(k)) for a, k in color_aliases(core).items()]
    L += ['']
    L += _enum('ui_scheme_t', 'UI_SCHEME_', SCHEMES) + ['']
    for sw, values in SWITCHES.items():
        L += _enum('ui_%s_t' % _SWITCH_C[sw].lower(), 'UI_%s_' % _SWITCH_C[sw], values,
                   comment='Theme switch "%s"; the value is its index in the theme section "sw".' % sw) + ['']
    L += _enum('ui_switch_t', 'UI_SWITCH_', list(SWITCHES),
               comment='Index into ui_builtin_theme_t.switches and the theme section "sw" array.') + ['']
    L += ['/* A resolved theme compiled into the firmware. Colours are indexed by ui_token_t. */',
          'typedef struct {',
          '    const char *id;',
          '    const char *name;',
          '    uint8_t scheme;                    /* ui_scheme_t */',
          '    uint8_t switches[UI_SWITCH_COUNT]; /* indexed by ui_switch_t; values ui_tile_style_t, ui_radius_set_t,',
          '                                          ui_bar_style_t, ui_typeface_t */',
          '    uint16_t rgb565[UI_TK_COUNT];',
          '    uint32_t rgb888[UI_TK_COUNT];      /* rgb565 expanded back to 8 bits per channel */',
          '} ui_builtin_theme_t;',
          '',
          '/* The built-in themes, in picker order. Entry UI_BUILTIN_THEME_DEFAULT is the default and the fallback:',
          ' * a missing SD card, any theme load failure, and the neutral profile when no built-in pick is stored. */',
          _define('UI_BUILTIN_THEME_COUNT', len(builtins)),
          _define('UI_BUILTIN_THEME_DEFAULT', 0),
          'static const ui_builtin_theme_t UI_BUILTIN_THEMES[UI_BUILTIN_THEME_COUNT] = {']
    for r in builtins:
        L += _builtin_entry(r)
    L += ['};', '',
          '/* Default theme: aliases of UI_BUILTIN_THEMES[UI_BUILTIN_THEME_DEFAULT]. */',
          _define('UI_THEME_DEFAULT_ID', '"%s"' % d['id']),
          _define('UI_THEME_DEFAULT_NAME', '"%s"' % d['name']),
          _define('UI_THEME_DEFAULT_SCHEME', 'UI_SCHEME_' + _c_name(d['scheme']))]
    for sw in SWITCHES:
        L.append(_define('UI_THEME_DEFAULT_' + _c_name(sw), 'UI_%s_%s' % (_SWITCH_C[sw], _c_name(d['switches'][sw]))))
    L += [_define('UI_THEME_DEFAULT_RGB888', '(UI_BUILTIN_THEMES[UI_BUILTIN_THEME_DEFAULT].rgb888)'),
          _define('UI_THEME_DEFAULT_RGB565', '(UI_BUILTIN_THEMES[UI_BUILTIN_THEME_DEFAULT].rgb565)'),
          '', '/* Metrics, px. */']
    L += [_define('UI_SIZE_' + _c_name(k), n) for k, n in core['size'].items()]
    L += ['', '/* Spacing scale, px: UI_SPACE_n is n x 4 px. */']
    L += [_define('UI_SPACE_' + k, n) for k, n in core['space'].items()]
    elems = list(next(iter(core['radius'].values())))
    L += ['', '/* Radius sets, px. The theme switch "radius" picks the set. */']
    L += _enum('ui_radius_t', 'UI_RADIUS_', elems)
    for rset in SWITCHES['radius']:
        L += [_define('UI_RADIUS_%s_%s' % (_c_name(rset), _c_name(e)), core['radius'][rset][e]) for e in elems]
    L.append('static const uint8_t UI_RADIUS_TABLE[UI_RADIUS_SET_COUNT][UI_RADIUS_COUNT] = {')
    for rset in SWITCHES['radius']:
        row = ', '.join('UI_RADIUS_%s_%s' % (_c_name(rset), _c_name(e)) for e in elems)
        L.append('    {%s}, /* %s */' % (row, rset))
    L += ['};', '', '/* Keyboard type scale, px: size, line box and tracking (letter spacing, may be negative).',
          ' * No other text size is used on the keyboard. */']
    for k, t in core['type'].items():
        tracking = t['tracking'] if t['tracking'] >= 0 else '(%d)' % t['tracking']  # negative macros in parentheses
        L += [_define('UI_TYPE_SIZE_' + _c_name(k), t['size'], '%s %d, %s' % (t['family'], t['weight'], t['glyphs'])),
              _define('UI_TYPE_LINE_' + _c_name(k), t['line']),
              _define('UI_TYPE_TRACKING_' + _c_name(k), tracking)]
    L += ['', '/* Motion, ms. */']
    L += [_define('UI_MOTION_%s_MS' % _c_name(k), m['ms'], m.get('easing')) for k, m in core['motion'].items()]
    L += ['', '/* On-image set: text and controls over a wallpaper or artwork. OPA is 0..255 for LVGL. */']
    for k, e in core['image'].items():
        n = 'UI_IMAGE_' + _c_name(k)
        s = _snap(e['color'])
        L += [_define(n + '_RGB888', '0x%su' % s[1:]), _define(n + '_RGB565', '0x%04xu' % color.to565(s)),
              _define(n + '_OPA', _opa(e['opacity']), '%d %%' % e['opacity'])]
    L += ['', '/* Fixed colours: safe mode and the ambient clock never read a theme. */']
    for k, c in core['fixed'].items():
        n = 'UI_FIXED_' + _c_name(k)
        s = _snap(c)
        L += [_define(n + '_RGB888', '0x%su' % s[1:]), _define(n + '_RGB565', '0x%04xu' % color.to565(s))]
    return '\n'.join(L) + '\n'
