"""The JSON Schemas in design/tokens/schema describe exactly what the resolver accepts and emits."""
import json
import os

import pytest

from m80design.resolve import COLOR_KEYS, HUES, NEUTRAL_KEYS, SCHEMES, STATUS_KEYS, SWITCHES, resolve

from conftest import ROOT, SHIPPED

SCHEMA = os.path.join(ROOT, 'design', 'tokens', 'schema')


def _load(name):
    with open(os.path.join(SCHEMA, name)) as f:
        return json.load(f)


def _deref(schema, node):
    while '$ref' in node:
        assert node['$ref'].startswith('#/$defs/')
        node = schema['$defs'][node['$ref'][len('#/$defs/'):]]
    return node


def test_source_schema_matches_resolver():
    s = _load('theme-source.schema.json')
    assert s['additionalProperties'] is False
    assert list(s['properties'])[0] == 'format'
    assert set(s['properties']) == {'format', 'id', 'name', 'scheme', 'switches', 'neutrals', 'accent', 'on-accent',
                                    'status', 'hues', 'overrides', 'default-wallpaper'}
    assert set(s['required']) == set(s['properties']) - {'overrides', 'default-wallpaper'}
    assert s['required'][0] == 'format'
    p = s['properties']
    assert p['format'] == {'const': 1, 'description': p['format']['description']}
    # JSON Schema counts characters; the 48-byte UTF-8 cap itself is the resolver's (it is stricter)
    assert p['name']['minLength'] == 1 and p['name']['maxLength'] == 48 and p['name']['pattern'] == '\\S'
    assert '48 bytes' in p['name']['description']
    assert p['scheme']['enum'] == list(SCHEMES)
    assert list(p['neutrals']['properties']) == list(NEUTRAL_KEYS) == p['neutrals']['required']
    assert list(p['status']['properties']) == list(STATUS_KEYS) == p['status']['required']
    assert list(p['hues']['properties']) == list(HUES) == p['hues']['required']
    assert list(p['overrides']['propertyNames']['enum']) == list(COLOR_KEYS)
    switches = _deref(s, p['switches'])
    sw = switches['properties']
    assert list(sw) == list(SWITCHES) == switches['required']
    for k, values in SWITCHES.items():
        assert sw[k]['enum'] == list(values)
    for section in ('neutrals', 'status', 'hues', 'switches'):
        assert _deref(s, p[section])['additionalProperties'] is False
    for k in ('neutrals', 'status', 'hues'):
        for v in p[k]['properties'].values():
            assert _deref(s, v)['pattern'] == '^#[0-9a-f]{6}$'


def test_resolved_schema_matches_resolver():
    s = _load('resolved-theme.schema.json')
    assert list(s['properties']) == ['format', 'id', 'name', 'scheme', 'switches', 'colors', 'default-wallpaper']
    assert s['required'] == list(s['properties'])
    c = s['properties']['colors']
    assert list(c['properties']) == list(COLOR_KEYS) == c['required']
    assert s['properties']['format']['const'] == 1


@pytest.mark.parametrize('tid', SHIPPED)
def test_shipped_sources_use_only_schema_keys(sources, core, tid):
    s = _load('theme-source.schema.json')
    assert set(sources[tid]) <= set(s['properties'])
    r = resolve(sources[tid], core)
    assert set(r) == set(_load('resolved-theme.schema.json')['properties'])


def test_schemas_carry_ids_without_local_paths():
    for name in ('theme-source.schema.json', 'resolved-theme.schema.json'):
        text = open(os.path.join(SCHEMA, name)).read()
        assert '/Users/' not in text
        assert json.loads(text)['$schema'].startswith('https://json-schema.org/')
