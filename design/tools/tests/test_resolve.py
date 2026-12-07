import json

import pytest

from m80design import color
from m80design.resolve import COLOR_KEYS, HUES, ThemeError, load_source, resolve

FIRST_17 = ('bg', 'bg-app', 'bg-side', 'surface', 'surface-2', 'raise', 'line', 'track', 'text', 'text-2', 'muted',
            'off', 'accent', 'on-accent', 'ok', 'warn', 'error')


def test_color_keys_order():
    assert HUES == ('red', 'orange', 'yellow', 'green', 'teal', 'blue', 'purple', 'pink')
    assert len(COLOR_KEYS) == 49
    assert COLOR_KEYS[:17] == FIRST_17
    hue_keys = []
    for h in HUES:
        hue_keys += ['hue-' + h, 'hue-%s-fill' % h, 'hue-%s-edge' % h, 'hue-%s-on' % h]
    assert COLOR_KEYS[17:] == tuple(hue_keys)
    assert len(set(COLOR_KEYS)) == 49


def test_graphite_resolves_to_49_snapped_colours_in_order(graphite, core):
    r = resolve(graphite, core)
    assert list(r) == ['format', 'id', 'name', 'scheme', 'switches', 'colors', 'default-wallpaper']
    assert r['format'] == 1
    assert r['id'] == 'graphite'
    assert r['scheme'] == 'dark'
    assert r['switches'] == {'tile-style': 'tinted', 'radius': 'soft', 'bar-style': 'segmented', 'typeface': 'geist'}
    assert list(r['switches']) == ['tile-style', 'radius', 'bar-style', 'typeface']
    assert tuple(r['colors']) == COLOR_KEYS
    for k, v in r['colors'].items():
        assert color.fmt(color.parse(v)) == v, k
        assert color.fmt(color.snap565(v)) == v, k
    assert r['default-wallpaper'] == 'contour'  # the shipped source names its paired starter


def test_derivation_rules(graphite, core):
    r = resolve(graphite, core)['colors']
    surface = graphite['neutrals']['surface']
    for h in HUES:
        hue = graphite['hues'][h]
        assert r['hue-' + h] == color.fmt(color.snap565(hue))
        assert r['hue-%s-fill' % h] == color.fmt(color.snap565(color.mix(hue, surface, 19)))
        assert r['hue-%s-edge' % h] == color.fmt(color.snap565(color.mix(hue, surface, 36)))
        bg, text = graphite['neutrals']['bg'], graphite['neutrals']['text']
        want = text if color.contrast(text, hue) > color.contrast(bg, hue) else bg
        assert r['hue-%s-on' % h] == color.fmt(color.snap565(want))
    assert r['ok'] == color.fmt(color.snap565(graphite['status']['ok']))
    assert r['accent'] == color.fmt(color.snap565(graphite['accent']))


def test_overrides_apply_after_derivation_and_are_snapped(graphite, core):
    graphite['overrides'] = {'hue-red-on': '#123457', 'surface': '#202020'}
    r = resolve(graphite, core)['colors']
    assert r['hue-red-on'] == color.fmt(color.snap565('#123457'))
    assert r['surface'] == color.fmt(color.snap565('#202020'))
    # derived values use the source surface, not the override
    want = color.mix(graphite['hues']['red'], graphite['neutrals']['surface'], 19)
    assert r['hue-red-fill'] == color.fmt(color.snap565(want))


def test_default_wallpaper_passes_through(graphite, core):
    graphite['default-wallpaper'] = 'dusk'
    assert resolve(graphite, core)['default-wallpaper'] == 'dusk'


def test_resolve_does_not_mutate_source(graphite, core):
    before = json.dumps(graphite, sort_keys=True)
    resolve(graphite, core)
    assert json.dumps(graphite, sort_keys=True) == before


def _raises_key(source, core, key):
    with pytest.raises(ThemeError) as ei:
        resolve(source, core)
    assert ei.value.key == key
    assert key in str(ei.value)
    return ei.value


def test_missing_neutral_bg_names_it(graphite, core):
    del graphite['neutrals']['bg']
    e = _raises_key(graphite, core, 'neutrals.bg')
    assert 'missing' in e.message


@pytest.mark.parametrize('key', ['format', 'id', 'name', 'scheme', 'switches', 'neutrals', 'accent', 'on-accent',
                                 'status', 'hues'])
def test_missing_top_level_key(graphite, core, key):
    del graphite[key]
    _raises_key(graphite, core, key)


def test_missing_hue_and_status_and_switch(sources, core):
    s = sources['graphite']
    del s['hues']['teal']
    _raises_key(s, core, 'hues.teal')
    s = sources['slate']
    del s['status']['warn']
    _raises_key(s, core, 'status.warn')
    s = sources['paper']
    del s['switches']['bar-style']
    _raises_key(s, core, 'switches.bar-style')


def test_unknown_keys_rejected(sources, core):
    s = sources['graphite']
    s['colour'] = '#ffffff'
    e = _raises_key(s, core, 'colour')
    assert 'unknown' in e.message
    s = sources['midnight']
    s['neutrals']['bg-3'] = '#000000'
    _raises_key(s, core, 'neutrals.bg-3')
    s = sources['ember']
    s['hues']['cyan'] = '#00ffff'
    _raises_key(s, core, 'hues.cyan')
    s = sources['paper']
    s['overrides'] = {'hue-cyan-on': '#000000'}
    _raises_key(s, core, 'overrides.hue-cyan-on')
    s = sources['slate']
    s['switches']['dots'] = 'on'
    _raises_key(s, core, 'switches.dots')


@pytest.mark.parametrize('path,value', [
    ('hues.red', '#ff5f5'),
    ('hues.red', 'red'),
    ('neutrals.text', '#F1F2F4'),
    ('accent', 255),
    ('status.ok', None),
    ('overrides.bg', '#12'),
])
def test_malformed_colour_rejected(graphite, core, path, value):
    parts = path.split('.')
    if parts[0] == 'overrides':
        graphite['overrides'] = {}
    target = graphite
    for p in parts[:-1]:
        target = target[p]
    target[parts[-1]] = value
    _raises_key(graphite, core, path)


@pytest.mark.parametrize('path,value', [
    ('switches.radius', 'square'),
    ('switches.tile-style', 'outline'),
    ('switches.typeface', 'Geist'),
    ('scheme', 'dim'),
    ('id', 'Graphite'),
    ('id', ''),
    ('name', ''),
    ('name', 3),
    ('default-wallpaper', 5),
])
def test_bad_enum_or_identity_rejected(graphite, core, path, value):
    parts = path.split('.')
    target = graphite
    for p in parts[:-1]:
        target = target[p]
    target[parts[-1]] = value
    _raises_key(graphite, core, path)


def test_wrong_section_type_rejected(graphite, core):
    graphite['neutrals'] = ['#000000'] * 12
    _raises_key(graphite, core, 'neutrals')


def test_red_and_cream_hues_get_different_on_colours(graphite, core):
    # A two-colour theme in the style of the Asuka port: a deep red and a cream share one hue set.
    graphite['neutrals'].update({'bg': '#100506', 'surface': '#260b0d', 'text': '#ffffff'})
    red, cream = '#c8102e', '#f4eed9'
    graphite['hues'] = {h: (red if h in ('red', 'orange', 'pink') else cream) for h in HUES}
    r = resolve(graphite, core)['colors']
    assert r['hue-red-on'] != r['hue-yellow-on']
    assert r['hue-red-on'] == color.fmt(color.snap565('#ffffff'))
    assert r['hue-yellow-on'] == color.fmt(color.snap565('#100506'))
    for h in HUES:
        assert color.contrast(r['hue-%s-on' % h], r['hue-' + h]) >= 4.5, h


def test_load_source_rejects_duplicate_keys(tmp_path):
    p = tmp_path / 'dup.json'
    p.write_text('{"id": "a", "id": "b"}')
    with pytest.raises(ThemeError) as ei:
        load_source(str(p))
    assert ei.value.key == 'id'


def test_load_source_rejects_non_object(tmp_path):
    p = tmp_path / 'list.json'
    p.write_text('[1, 2]')
    with pytest.raises(ThemeError):
        load_source(str(p))
    p.write_text('{"id": ')
    with pytest.raises(ThemeError):
        load_source(str(p))


def test_shipped_sources_start_with_format_1(sources):
    for tid, src in sources.items():
        assert list(src)[0] == 'format' and src['format'] == 1, tid


@pytest.mark.parametrize('value', [2, 0, '1', 1.0, True, None])
def test_format_other_than_1_is_rejected(graphite, core, value):
    graphite['format'] = value
    e = _raises_key(graphite, core, 'format')
    assert 'format' in str(e)


def test_colour_with_trailing_newline_is_rejected(graphite, core):
    graphite['neutrals']['text'] = '#f1f2f4\n'
    _raises_key(graphite, core, 'neutrals.text')


@pytest.mark.parametrize('name', [
    'G' * 48,                    # 48 bytes
    '\u00e9' * 24,               # 24 characters, 48 bytes
    '\U0001f600' * 12,           # 12 characters, 48 bytes
    'Gr\u00e4phite ' * 4 + 'abcdefgh',  # mixed: 40 + 8 = 48 bytes
])
def test_name_up_to_48_bytes_of_utf8_passes(graphite, core, name):
    assert len(name.encode('utf-8')) == 48
    graphite['name'] = name
    assert resolve(graphite, core)['name'] == name


@pytest.mark.parametrize('name', [
    'G' * 49,                    # 49 bytes
    '\u00e9' * 24 + 'e',         # 25 characters but 49 bytes: measured in bytes, not characters
    'Gr\u00e4phite' * 6,         # 48 characters, 54 bytes
    '\U0001f600' * 13,           # 13 characters, 52 bytes
])
def test_name_over_48_bytes_of_utf8_fails(graphite, core, name):
    assert len(name) <= 48 < len(name.encode('utf-8')) or len(name) == 49
    graphite['name'] = name
    e = _raises_key(graphite, core, 'name')
    assert '48' in e.message


@pytest.mark.parametrize('name', ['', '   ', '\t'])
def test_empty_or_blank_name_fails(graphite, core, name):
    graphite['name'] = name
    _raises_key(graphite, core, 'name')


def test_alt_name_cap_is_the_source_name_cap():
    from m80design import emit
    from m80design.resolve import NAME_MAX_BYTES
    assert NAME_MAX_BYTES == emit.ALT_NAME_MAX == 48
