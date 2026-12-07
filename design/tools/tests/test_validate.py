import pytest

from m80design import color
from m80design.resolve import HUES, resolve
from m80design.validate import validate

from conftest import SHIPPED


@pytest.mark.parametrize('tid', SHIPPED)
def test_shipped_themes_are_valid(sources, core, tid):
    assert validate(resolve(sources[tid], core), core) == []


def _findings(source, core):
    return validate(resolve(source, core), core)


def test_muted_equal_to_surface_fails_naming_muted(graphite, core):
    graphite['neutrals']['muted'] = graphite['neutrals']['surface']
    out = _findings(graphite, core)
    assert out
    assert any('muted' in f and 'surface' in f for f in out)
    assert all(f.split(':', 1)[0] for f in out)  # every finding starts with its rule name


def test_text_that_fails_only_after_snapping_is_rejected(graphite, core):
    # bg, surface and surface-2 are exact RGB565 values, so only the text colour moves when snapped.
    bg, surface, surface2, text = BG, SURFACE, SURFACE2, TEXT_PRE_SNAP
    for c in (bg, surface, surface2):
        assert color.fmt(color.snap565(c)) == c
    assert min(color.contrast(text, c) for c in (bg, surface, surface2)) >= 7.0  # passes before snapping
    snapped = color.snap565(text)
    assert min(color.contrast(snapped, c) for c in (bg, surface, surface2)) < 7.0  # fails after
    graphite['neutrals'].update({'bg': bg, 'surface': surface, 'surface-2': surface2, 'text': text})
    out = _findings(graphite, core)
    assert any(f.startswith('text-contrast:') for f in out), out


# Found by search over exact RGB565 greys: #b8b8b8 on #292c29 is 7.12:1, but #b8b8b8 snaps to #b5b6b5, which is 6.94:1.
BG = '#080808'
SURFACE = '#181818'
SURFACE2 = '#292c29'
TEXT_PRE_SNAP = '#b8b8b8'


def test_validation_snaps_its_input(graphite, core):
    """validate() checks snapped values even when handed a raw (unsnapped) colour table."""
    r = resolve(graphite, core)
    r['colors'].update({'bg': BG, 'surface': SURFACE, 'surface-2': SURFACE2, 'text': TEXT_PRE_SNAP})
    assert any(f.startswith('text-contrast:') for f in validate(r, core))


def test_text_contrast_rule(graphite, core):
    graphite['neutrals']['text'] = '#606060'
    out = _findings(graphite, core)
    assert any(f.startswith('text-contrast:') and 'text on bg' in f for f in out), out


def test_hue_on_surface_and_fill_rule(graphite, core):
    graphite['hues']['blue'] = '#202838'
    out = _findings(graphite, core)
    assert any(f.startswith('hue-contrast:') and 'hue-blue on surface' in f for f in out), out
    assert any(f.startswith('hue-contrast:') and 'hue-blue on hue-blue-fill' in f for f in out), out


def test_on_colour_rule(graphite, core):
    graphite['overrides'] = {'hue-green-on': graphite['hues']['green']}
    out = _findings(graphite, core)
    assert any(f.startswith('on-contrast:') and 'hue-green-on on hue-green' in f for f in out), out


def test_on_accent_rule(graphite, core):
    graphite['on-accent'] = '#ffffff'
    out = _findings(graphite, core)
    assert any(f.startswith('on-contrast:') and 'on-accent on accent' in f for f in out), out


def test_surfaces_must_be_distinct_after_snapping(graphite, core):
    # #2c3039 and #2b3139 are different sources but snap to the same panel colour
    graphite['neutrals']['raise'] = '#2b3139'
    graphite['neutrals']['surface-2'] = '#2c3039'
    assert color.snap565('#2b3139') == color.snap565('#2c3039')
    out = _findings(graphite, core)
    assert any(f.startswith('distinct-surfaces:') and 'surface-2' in f and 'raise' in f for f in out), out


def test_surface_step_rule(graphite, core):
    graphite['neutrals']['surface-2'] = '#101818'  # distinct from surface (#101418) but 1.38 L* away
    out = _findings(graphite, core)
    assert any(f.startswith('surface-step:') and 'surface' in f and 'surface-2' in f for f in out), out


def test_line_step_rule(graphite, core):
    graphite['neutrals']['line'] = graphite['neutrals']['surface']
    out = _findings(graphite, core)
    assert any(f.startswith('line-step:') and 'line' in f and 'surface' in f for f in out), out


def test_thresholds_come_from_core(graphite, core):
    import copy
    strict = copy.deepcopy(core)
    strict['validate']['text'] = 22.0
    out = validate(resolve(graphite, core), strict)
    assert any(f.startswith('text-contrast:') for f in out)


def test_incomplete_colour_table_is_reported(graphite, core):
    r = resolve(graphite, core)
    del r['colors']['hue-pink-on']
    out = validate(r, core)
    assert any('hue-pink-on' in f for f in out)


def test_every_hue_rule_covers_all_hues(graphite, core):
    # make every hue invisible: each must be reported on its own
    for h in HUES:
        graphite['hues'][h] = graphite['neutrals']['surface']
    out = _findings(graphite, core)
    for h in HUES:
        assert any('hue-%s on surface' % h in f for f in out), h


def test_text_on_raise_rule(graphite, core):
    # pressed and selected states put text on raise
    graphite['neutrals']['raise'] = '#8a8e98'
    out = _findings(graphite, core)
    assert any(f.startswith('text-contrast:') and 'text on raise' in f for f in out), out


def test_shipped_text_on_raise_passes(sources, core):
    for tid, src in sources.items():
        c = resolve(src, core)['colors']
        assert color.contrast(c['text'], c['raise']) >= core['validate']['text'], tid


def test_neutral_hue_is_validated_through_its_aliases(graphite, core):
    # hue 0 draws with text-2 on raise (fill), with bg as its on colour
    graphite['neutrals']['text-2'] = '#30343c'
    out = _findings(graphite, core)
    assert any(f.startswith('hue-contrast:') and 'hue-neutral (text-2) on surface' in f for f in out), out
    assert any(f.startswith('hue-contrast:') and 'hue-neutral (text-2) on hue-neutral-fill (raise)' in f
               for f in out), out
    assert any(f.startswith('on-contrast:') and 'hue-neutral-on (bg) on hue-neutral (text-2)' in f for f in out), out


def test_structured_findings_match_validate(sources, core):
    from m80design.validate import validate_findings
    cases = []
    g = sources['graphite']
    g['neutrals']['muted'] = g['neutrals']['surface']
    g['neutrals']['text-2'] = '#30343c'
    g['neutrals']['raise'] = g['neutrals']['surface-2']
    cases.append(g)
    cases.append(sources['paper'])
    for src in cases:
        r = resolve(src, core)
        detailed = validate_findings(r, core)
        assert [f['message'] for f in detailed] == validate(r, core)
        for f in detailed:
            assert list(f) == ['rule', 'keys', 'message']
            assert f['message'].startswith(f['rule'] + ': ')
            assert f['keys'] and all(k in r['colors'] for k in f['keys']), f
    detailed = validate_findings(resolve(cases[0], core), core)
    assert {'rule': 'muted-contrast', 'keys': ['muted', 'surface'],
            'message': 'muted-contrast: muted on surface is 1.00:1, needs 4.5:1'} in detailed
    # the neutral hue names the tokens it draws with
    assert any(f['rule'] == 'hue-contrast' and f['keys'] == ['text-2', 'raise'] for f in detailed), detailed
    assert any(f['rule'] == 'distinct-surfaces' and f['keys'] == ['surface-2', 'raise'] for f in detailed), detailed


def test_bg_on_error_rule(graphite, core):
    # content on a solid error block uses bg (the on-error alias)
    from m80design.validate import validate_findings
    graphite['status']['error'] = '#402020'
    out = validate_findings(resolve(graphite, core), core)
    hits = [f for f in out if f['message'].startswith('on-contrast: on-error (bg) on error is ')]
    assert len(hits) == 1 and hits[0]['keys'] == ['bg', 'error'], out


def test_shipped_bg_on_error_passes(sources, core):
    for tid, src in sources.items():
        c = resolve(src, core)['colors']
        assert color.contrast(c['bg'], c['error']) >= core['validate']['on'], tid
