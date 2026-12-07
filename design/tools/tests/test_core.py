"""design/tokens/core.json: glyph sets, type metrics, the neutral hue mapping and the on-image hues."""
import copy
import json

import pytest

from m80design.resolve import COLOR_KEYS, HUES, load_core, parse_glyph_set

ASCII = set(range(0x20, 0x7F))
DIGITS = set(map(ord, '0123456789'))


def glyphs(core, name):
    return parse_glyph_set(core['glyph-sets'][name])


def test_parse_glyph_set():
    assert parse_glyph_set('U+0020-007E') == frozenset(ASCII)
    assert parse_glyph_set('U+0030-0039,U+00B0') == frozenset(DIGITS | {0xB0})
    assert parse_glyph_set('U+2014') == frozenset({0x2014})


@pytest.mark.parametrize('bad', ['', 'U+7E-0020', 'U+007E-0020', '0x20-0x7E', 'U+0020,', 'U+0020-', 'U+00GG',
                                 'U+0020 - 007E'])
def test_parse_glyph_set_rejects_malformed(bad):
    with pytest.raises(ValueError):
        parse_glyph_set(bad)


def test_ascii_is_unchanged_and_ascii_plus_adds_three(core):
    assert glyphs(core, 'ascii') == ASCII
    assert glyphs(core, 'ascii-plus') == ASCII | {0xB0, 0xB7, 0x2014}  # degree, middle dot, em dash ("no value")


def test_numeric_and_clock_sets(core):
    numeric = glyphs(core, 'numeric')
    assert ord('-') in numeric  # U+002D minus
    assert 0x2014 in numeric  # em dash, the "no value" mark
    assert numeric == DIGITS | set(map(ord, '.,:%/-+ ')) | {0xB0, 0x2014}
    assert glyphs(core, 'clock') == DIGITS | {ord(':'), ord('-')}  # the hyphen: the time-unknown "--:--"
    assert glyphs(core, 'latin1') == ASCII | set(range(0xA0, 0x100))


def test_type_scale_glyphs_and_metrics(core):
    want = {
        #          family        weight size line tracking glyphs
        'text-s': ('Geist', 500, 14, 20, 0, 'latin1'),
        'text-m': ('Geist', 500, 20, 24, 0, 'latin1'),
        'mono-s': ('Geist Mono', 500, 14, 20, 1, 'ascii-plus'),
        'mono-m': ('Geist Mono', 500, 20, 24, 0, 'ascii-plus'),
        'num-m': ('Geist Mono', 500, 28, 36, -1, 'numeric'),
        'num-l': ('Geist Mono', 500, 44, 44, -2, 'numeric'),
        'clock-l': ('Geist', 600, 136, 136, -6, 'clock'),
        'clock-s': ('Geist', 600, 78, 78, -3, 'clock'),
    }
    assert list(core['type']) == list(want)
    for name, (family, weight, size, line, tracking, gs) in want.items():
        t = core['type'][name]
        assert (t['family'], t['weight'], t['size'], t['line'], t['tracking'], t['glyphs']) == \
            (family, weight, size, line, tracking, gs), name


def test_hue_neutral_mapping(core):
    assert core['hue-neutral'] == {'base': 'text-2', 'fill': 'raise', 'edge': 'line', 'on': 'bg'}
    assert len(COLOR_KEYS) == 49  # aliases, not new colour tokens


def test_on_image_hues_are_graphite_source_hues(core, graphite):
    for h in HUES:
        assert core['image']['hue-' + h] == {'color': graphite['hues'][h], 'opacity': 100}, h


def _write_core(tmp_path, core):
    p = tmp_path / 'core.json'
    p.write_text(json.dumps(core))
    return str(p)


@pytest.mark.parametrize('mutate,needle', [
    (lambda c: c['hue-neutral'].update(base='text-3'), 'hue-neutral'),
    (lambda c: c['hue-neutral'].pop('edge'), 'hue-neutral'),
    (lambda c: c['hue-neutral'].update(glow='bg'), 'hue-neutral'),
    (lambda c: c['type']['num-m'].pop('line'), 'type.num-m'),
    (lambda c: c['type']['num-m'].update(line=20), 'type.num-m'),
    (lambda c: c['type']['mono-s'].update(tracking=0.5), 'type.mono-s'),
    (lambda c: c['type']['mono-s'].update(glyphs='ascii-extra'), 'type.mono-s'),
    (lambda c: c['glyph-sets'].update(clock='U+0039-0030'), 'glyph-sets.clock'),
    (lambda c: c.pop('hue-neutral'), 'hue-neutral'),
])
def test_load_core_rejects_bad_entries(tmp_path, core, mutate, needle):
    bad = copy.deepcopy(core)
    mutate(bad)
    with pytest.raises(ValueError) as ei:
        load_core(_write_core(tmp_path, bad))
    assert needle in str(ei.value)


# ---- desktop tokens and aliases --------------------------------------------------------------------------------

def test_desktop_type_scale(core):
    assert core['type-desktop'] == {
        'caption': {'size': 12, 'line': 16},
        'body': {'size': 13.5, 'line': 20},
        'emphasis': {'size': 16, 'line': 24},
        'title': {'size': 25, 'line': 32, 'tracking': -0.5},
    }


def test_weights(core):
    assert core['weight'] == {'regular': 400, 'medium': 500, 'semibold': 600, 'bold': 700}
    assert {t['weight'] for t in core['type'].values()} <= set(core['weight'].values())


def test_desktop_sizes(core):
    assert core['size-desktop'] == {'sidebar': 236, 'header': 56, 'control': 32, 'control-s': 28, 'row': 48,
                                    'segment-gap': 3, 'focus-ring': 2, 'focus-gap': 2}


def test_shadow_scrim_and_aliases(core):
    assert core['shadow'] == {'desktop-float': {'x': 0, 'y': 12, 'blur': 32, 'color': '#000000', 'opa': 34}}
    assert core['desktop'] == {'scrim': {'color': 'bg', 'opa': 72}}
    assert core['aliases'] == {'on-error': 'bg'}


def test_color_aliases(core):
    from m80design.resolve import color_aliases
    assert color_aliases(core) == {'hue-neutral': 'text-2', 'hue-neutral-fill': 'raise', 'hue-neutral-edge': 'line',
                                   'hue-neutral-on': 'bg', 'on-error': 'bg'}


def test_desktop_easings(core):
    md = core['motion-desktop']
    assert md['ease-enter'] == {'curve': 'cubic-bezier(0, 0, 0.2, 1)'}
    assert md['ease-leave'] == {'curve': 'cubic-bezier(0.4, 0, 1, 1)'}
    assert md['hover'] == {'ms': 120} and md['panel'] == {'ms': 200}


@pytest.mark.parametrize('mutate,needle', [
    (lambda c: c['type-desktop']['title'].update(tracking=-0.25), 'type-desktop.title'),
    (lambda c: c['type-desktop']['body'].update(line=12), 'type-desktop.body'),
    (lambda c: c['type-desktop']['body'].pop('line'), 'type-desktop.body'),
    (lambda c: c['type-desktop']['body'].update(size=13.25), 'type-desktop.body'),
    (lambda c: c['type']['text-s'].update(weight=450), 'type.text-s'),
    (lambda c: c['weight'].update(heavy='900'), 'weight.heavy'),
    (lambda c: c['size-desktop'].update(row=48.5), 'size-desktop.row'),
    (lambda c: c['shadow']['desktop-float'].pop('blur'), 'shadow.desktop-float'),
    (lambda c: c['shadow']['desktop-float'].update(opa=134), 'shadow.desktop-float'),
    (lambda c: c['shadow']['desktop-float'].update(color='black'), 'shadow.desktop-float'),
    (lambda c: c['desktop']['scrim'].update(color='backdrop'), 'desktop.scrim'),
    (lambda c: c['desktop']['scrim'].update(opa=-1), 'desktop.scrim'),
    (lambda c: c['aliases'].update({'on-warn': 'nope'}), 'aliases.on-warn'),
    (lambda c: c['aliases'].update({'bg': 'text'}), 'aliases.bg'),
    (lambda c: c['aliases'].update({'hue-neutral': 'bg'}), 'aliases.hue-neutral'),
    (lambda c: c['motion-desktop'].update(odd={'ms': 100, 'curve': 'linear'}), 'motion-desktop.odd'),
    (lambda c: c['motion-desktop'].update(odd={}), 'motion-desktop.odd'),
    (lambda c: c['motion'].update(odd={'curve': 'linear'}), 'motion.odd'),
    (lambda c: c.pop('shadow'), 'shadow'),
])
def test_load_core_rejects_bad_desktop_entries(tmp_path, core, mutate, needle):
    bad = copy.deepcopy(core)
    mutate(bad)
    with pytest.raises(ValueError) as ei:
        load_core(_write_core(tmp_path, bad))
    assert needle in str(ei.value)


def test_sound_timings(core):
    assert core['motion']['sound-close'] == {'ms': 6000}
    assert core['motion']['hud'] == {'ms': 2000}


def test_boot_screen_tokens(core):
    s, m = core['size'], core['motion']
    assert (s['boot-segment'], s['boot-gap'], s['boot-ring']) == (32, 8, 152)
    assert s['boot-ring'] == 4 * s['boot-segment'] + 3 * s['boot-gap']
    assert {k: v for k, v in m.items() if k.startswith('boot-')} == {
        'boot-min': {'ms': 500}, 'boot-hold': {'ms': 150}, 'boot-pulse': {'ms': 500},
        'boot-stage-hint': {'ms': 3000}, 'boot-long': {'ms': 20000}, 'boot-travel': {'ms': 1000}}
