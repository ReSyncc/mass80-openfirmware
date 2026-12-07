"""Theme source -> resolved theme.

A theme source (design/tokens/themes/<id>.json, schema design/tokens/schema/theme-source.schema.json) carries
"format": 1 and names 12 neutrals, the accent pair, three status colours, eight hues and four switches. Resolution:

1. derive, per hue: fill = mix(hue, surface, 19), edge = mix(hue, surface, 36), on = whichever of bg and text has the
   higher contrast against the hue (a tie picks bg);
2. apply the source's optional overrides (any COLOR_KEYS entry);
3. snap every colour to RGB565 and expand it back to 8 bits.

Derivation works on the source values as written (before overrides and snapping). A source with a missing, extra or
malformed entry raises ThemeError naming the entry; nothing partial is ever returned.
"""
import json
import re

from . import color

FORMAT = 1

HUES = ('red', 'orange', 'yellow', 'green', 'teal', 'blue', 'purple', 'pink')
NEUTRAL_KEYS = ('bg', 'bg-app', 'bg-side', 'surface', 'surface-2', 'raise', 'line', 'track', 'text', 'text-2', 'muted',
                'off')
STATUS_KEYS = ('ok', 'warn', 'error')
SCHEMES = ('dark', 'light')
# Switch name -> allowed values. A value's position is its enum index on the wire (theme section "sw").
SWITCHES = {
    'tile-style': ('glyph', 'tinted'),
    'radius': ('sharp', 'soft', 'round'),
    'bar-style': ('segmented', 'solid'),
    'typeface': ('geist', 'alexandria'),
}

# The token id order: append-only. Index i is UI_TK_* value i in firmware and byte offset 2*i in the theme section.
COLOR_KEYS = NEUTRAL_KEYS + ('accent', 'on-accent') + STATUS_KEYS + tuple(
    k for h in HUES for k in ('hue-' + h, 'hue-%s-fill' % h, 'hue-%s-edge' % h, 'hue-%s-on' % h))

FILL_PCT = 19
EDGE_PCT = 36

# Hue index 0 (neutral) has no colour tokens of its own: core.json "hue-neutral" maps each part to an existing token.
NEUTRAL_PARTS = ('base', 'fill', 'edge', 'on')
_NEUTRAL_ALIAS = {'base': 'hue-neutral', 'fill': 'hue-neutral-fill', 'edge': 'hue-neutral-edge',
                  'on': 'hue-neutral-on'}

SOURCE_FORMAT = 1  # the theme source "format" member; any other value is a structural error
NAME_MAX_BYTES = 48  # a theme name, as UTF-8 (the same cap as a theme section "alt" name)
REQUIRED = ('format', 'id', 'name', 'scheme', 'switches', 'neutrals', 'accent', 'on-accent', 'status', 'hues')
OPTIONAL = ('overrides', 'default-wallpaper')
_ID = re.compile(r'^[a-z][a-z0-9-]{0,31}$')


class ThemeError(ValueError):
    """A theme source is unusable. key is the dotted path of the offending entry (e.g. 'neutrals.bg')."""

    def __init__(self, key, message):
        super().__init__('%s: %s' % (key, message))
        self.key = key
        self.message = message


def _no_duplicates(pairs):
    out = {}
    for k, v in pairs:
        if k in out:
            raise ThemeError(k, 'duplicate key')
        out[k] = v
    return out


def load_source(path):
    """Read a theme source file. Raises ThemeError for unreadable JSON, a non-object or a duplicated key."""
    try:
        with open(path, encoding='utf-8') as f:
            data = json.load(f, object_pairs_hook=_no_duplicates)
    except json.JSONDecodeError as e:
        raise ThemeError('(file)', 'not valid JSON: %s' % e) from None
    if not isinstance(data, dict):
        raise ThemeError('(file)', 'a theme source is a JSON object')
    return data


def neutral_aliases(core):
    """{'hue-neutral': 'text-2', 'hue-neutral-fill': 'raise', ...}: alias name -> the COLOR_KEYS token it names."""
    return {_NEUTRAL_ALIAS[part]: core['hue-neutral'][part] for part in NEUTRAL_PARTS}


def color_aliases(core):
    """Every colour alias: the neutral hue's four, then core.json "aliases" (e.g. on-error -> bg). An alias names an
    existing token; it is never a colour token of its own (COLOR_KEYS does not grow)."""
    out = neutral_aliases(core)
    out.update(core['aliases'])
    return out


def _is_num(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool)


def _half_px(v):
    """A number in whole or half pixels."""
    return _is_num(v) and float(v * 2).is_integer()


def _is_hex(v):
    try:
        color.parse(v)
        return True
    except ValueError:
        return False


def _check_desktop(core):
    """core.json desktop-only groups: type-desktop, weight, size-desktop, shadow, desktop, aliases, motion."""
    for name, t in core['type-desktop'].items():
        if (not isinstance(t, dict) or set(t) - {'size', 'line', 'tracking'}
                or not all(_half_px(t.get(k)) for k in ('size', 'line')) or not _half_px(t.get('tracking', 0))):
            raise ValueError('type-desktop.%s: size and line (and an optional tracking) in whole or half px' % name)
        if t['line'] < t['size']:
            raise ValueError('type-desktop.%s: line is smaller than size' % name)
    for name, w in core['weight'].items():
        if type(w) is not int or not 100 <= w <= 900 or w % 100:
            raise ValueError('weight.%s: must be a font weight 100..900 in steps of 100' % name)
    for name, t in core['type'].items():
        if t['weight'] not in core['weight'].values():
            raise ValueError('type.%s: weight %d is not in "weight"' % (name, t['weight']))
    for name, px in core['size-desktop'].items():
        if type(px) is not int or px < 0:
            raise ValueError('size-desktop.%s: must be whole px' % name)
    for name, sh in core['shadow'].items():
        if (not isinstance(sh, dict) or set(sh) != {'x', 'y', 'blur', 'color', 'opa'}
                or not all(type(sh[k]) is int for k in ('x', 'y', 'blur', 'opa'))
                or not 0 <= sh['opa'] <= 100 or sh['blur'] < 0 or not _is_hex(sh['color'])):
            raise ValueError('shadow.%s: x, y, blur (px), color (#rrggbb) and opa (0..100 %%)' % name)
    for name, d in core['desktop'].items():
        if (not isinstance(d, dict) or set(d) != {'color', 'opa'} or d['color'] not in COLOR_KEYS
                or type(d['opa']) is not int or not 0 <= d['opa'] <= 100):
            raise ValueError('desktop.%s: color (a colour token) and opa (0..100 %%)' % name)
    taken = set(COLOR_KEYS) | set(neutral_aliases(core))
    for name, target in core['aliases'].items():
        if name in taken or target not in COLOR_KEYS:
            raise ValueError('aliases.%s: an alias needs a new name and must name a colour token' % name)
    for group in ('motion', 'motion-desktop'):
        for name, m in core[group].items():
            ok = isinstance(m, dict) and (
                (set(m) in ({'ms'}, {'ms', 'easing'}) and type(m['ms']) is int)
                or (group == 'motion-desktop' and set(m) == {'curve'} and isinstance(m['curve'], str)))
            if not ok:
                raise ValueError('%s.%s: a duration {"ms"[, "easing"]}%s' % (
                    group, name, ' or an easing {"curve"}' if group == 'motion-desktop' else ''))


_GLYPH_ITEM = re.compile(r'U\+([0-9A-F]{4,6})(?:-([0-9A-F]{4,6}))?')


def parse_glyph_set(spec):
    """'U+0020-007E,U+00B0' -> frozenset of code points. Ranges are inclusive; raises ValueError if malformed."""
    if not isinstance(spec, str) or not spec:
        raise ValueError('a glyph set is a non-empty string of U+XXXX items and U+XXXX-YYYY ranges')
    out = set()
    for item in spec.split(','):
        m = _GLYPH_ITEM.fullmatch(item)
        if not m:
            raise ValueError('bad glyph set item %r (use U+XXXX or U+XXXX-YYYY)' % item)
        lo = int(m.group(1), 16)
        hi = int(m.group(2), 16) if m.group(2) else lo
        if hi < lo:
            raise ValueError('glyph range %r runs backwards' % item)
        out.update(range(lo, hi + 1))
    return frozenset(out)


def load_core(path):
    """Read design/tokens/core.json and check the parts resolution and validation rely on."""
    with open(path, encoding='utf-8') as f:
        core = json.load(f, object_pairs_hook=_no_duplicates)
    for key in ('format', 'themes', 'size', 'space', 'radius', 'radius-desktop', 'families', 'typeface', 'glyph-sets',
                'type', 'type-desktop', 'weight', 'size-desktop', 'motion', 'motion-desktop', 'image', 'fixed',
                'hue-neutral', 'aliases', 'shadow', 'desktop', 'validate'):
        if key not in core:
            raise ValueError('missing %r' % key)
    if set(core['radius']) != set(SWITCHES['radius']) or set(core['radius-desktop']) != set(SWITCHES['radius']):
        raise ValueError('radius sets must be exactly %s' % ', '.join(SWITCHES['radius']))
    if set(core['typeface']) != set(SWITCHES['typeface']):
        raise ValueError('typeface entries must be exactly %s' % ', '.join(SWITCHES['typeface']))
    for name, px in core['space'].items():
        if not name.isdigit() or px != int(name) * 4:
            raise ValueError('space.%s must be %s x 4 px' % (name, name))
    for name, spec in core['glyph-sets'].items():
        try:
            parse_glyph_set(spec)
        except ValueError as e:
            raise ValueError('glyph-sets.%s: %s' % (name, e)) from None
    for name, t in core['type'].items():
        if t.get('family') not in core['families'] or t.get('glyphs') not in core['glyph-sets']:
            raise ValueError('type.%s: family must be one of "families" and glyphs one of "glyph-sets"' % name)
        for metric in ('weight', 'size', 'line', 'tracking'):
            if not isinstance(t.get(metric), int) or isinstance(t.get(metric), bool):
                raise ValueError('type.%s: %s must be an integer (px; tracking may be negative)' % (name, metric))
        if t['line'] < t['size']:
            raise ValueError('type.%s: line (%d px) is smaller than size (%d px)' % (name, t['line'], t['size']))
    hn = core['hue-neutral']
    if not isinstance(hn, dict) or set(hn) != set(NEUTRAL_PARTS) or any(v not in COLOR_KEYS for v in hn.values()):
        raise ValueError('hue-neutral: must map exactly %s to colour token names' % ', '.join(NEUTRAL_PARTS))
    for tf, subst in core['typeface'].items():
        if any(a not in core['families'] or b not in core['families'] for a, b in subst.items()):
            raise ValueError('typeface.%s: substitutes must name entries of "families"' % tf)
    _check_desktop(core)
    for key in ('text', 'muted', 'hue', 'on', 'surface-step', 'line-step'):
        if not isinstance(core['validate'].get(key), (int, float)):
            raise ValueError('validate.%s must be a number' % key)
    return core


def _section(source, key, names):
    """The dict at source[key], with exactly the given names, each a valid colour (parsed)."""
    sec = source[key]
    if not isinstance(sec, dict):
        raise ThemeError(key, 'must be an object')
    for name in sec:
        if name not in names:
            raise ThemeError('%s.%s' % (key, name), 'unknown key')
    for name in names:
        if name not in sec:
            raise ThemeError('%s.%s' % (key, name), 'missing')
    return {name: _colour('%s.%s' % (key, name), sec[name]) for name in names}


def _colour(key, value):
    try:
        return color.parse(value)
    except ValueError:
        raise ThemeError(key, 'not a lowercase #rrggbb colour: %r' % (value,)) from None


def check_source(source):
    """Structural check of a theme source; returns the parsed colours as {COLOR_KEY-ish name: rgb} sections."""
    if not isinstance(source, dict):
        raise ThemeError('(source)', 'a theme source is a JSON object')
    for key in source:
        if key not in REQUIRED and key not in OPTIONAL:
            raise ThemeError(key, 'unknown key')
    for key in REQUIRED:
        if key not in source:
            raise ThemeError(key, 'missing')
    if type(source['format']) is not int or source['format'] != SOURCE_FORMAT:
        raise ThemeError('format', 'must be %d: %r' % (SOURCE_FORMAT, source['format']))
    if not isinstance(source['id'], str) or not _ID.fullmatch(source['id']):
        raise ThemeError('id', 'must be 1-32 characters of a-z, 0-9 and -, starting with a letter: %r'
                         % (source['id'],))
    if not isinstance(source['name'], str) or not source['name'].strip():
        raise ThemeError('name', 'must be a non-empty string')
    name_bytes = len(source['name'].encode('utf-8'))
    if name_bytes > NAME_MAX_BYTES:
        raise ThemeError('name', 'is %d bytes of UTF-8; at most %d' % (name_bytes, NAME_MAX_BYTES))
    if source['scheme'] not in SCHEMES:
        raise ThemeError('scheme', 'must be one of %s: %r' % (', '.join(SCHEMES), source['scheme']))
    sw = source['switches']
    if not isinstance(sw, dict):
        raise ThemeError('switches', 'must be an object')
    for name in sw:
        if name not in SWITCHES:
            raise ThemeError('switches.' + name, 'unknown key')
    for name, values in SWITCHES.items():
        if name not in sw:
            raise ThemeError('switches.' + name, 'missing')
        if sw[name] not in values:
            raise ThemeError('switches.' + name, 'must be one of %s: %r' % (', '.join(values), sw[name]))
    wp = source.get('default-wallpaper')
    if wp is not None and (not isinstance(wp, str) or not wp):
        raise ThemeError('default-wallpaper', 'must be a non-empty string or null')
    parsed = {
        'neutrals': _section(source, 'neutrals', NEUTRAL_KEYS),
        'accent': _colour('accent', source['accent']),
        'on-accent': _colour('on-accent', source['on-accent']),
        'status': _section(source, 'status', STATUS_KEYS),
        'hues': _section(source, 'hues', HUES),
        'overrides': {},
    }
    ov = source.get('overrides', {})
    if not isinstance(ov, dict):
        raise ThemeError('overrides', 'must be an object')
    for name, value in ov.items():
        if name not in COLOR_KEYS:
            raise ThemeError('overrides.' + name, 'unknown key (overrides take colour token names)')
        parsed['overrides'][name] = _colour('overrides.' + name, value)
    return parsed


def resolve(source, core):
    """Theme source -> resolved theme dict (see module doc). core is accepted for symmetry with validate()."""
    p = check_source(source)
    n = p['neutrals']
    colors = dict(n)
    colors['accent'] = p['accent']
    colors['on-accent'] = p['on-accent']
    colors.update(p['status'])
    for h in HUES:
        hue = p['hues'][h]
        colors['hue-' + h] = hue
        colors['hue-%s-fill' % h] = color.mix(hue, n['surface'], FILL_PCT)
        colors['hue-%s-edge' % h] = color.mix(hue, n['surface'], EDGE_PCT)
        text_wins = color.contrast(n['text'], hue) > color.contrast(n['bg'], hue)
        colors['hue-%s-on' % h] = n['text'] if text_wins else n['bg']
    colors.update(p['overrides'])
    return {
        'format': FORMAT,
        'id': source['id'],
        'name': source['name'],
        'scheme': source['scheme'],
        'switches': {k: source['switches'][k] for k in SWITCHES},
        'colors': {k: color.fmt(color.snap565(colors[k])) for k in COLOR_KEYS},
        'default-wallpaper': source.get('default-wallpaper'),
    }
