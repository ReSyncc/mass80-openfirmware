"""Goldens of the Quick Actions reference states (docs/contracts/deck/README.md "Acceptance tests", firmware, emulator;
reviewed against design/reference/png/keyboard/<theme>/<state>.png): `deck` (4 x 4: idle, on, off, badge, progress
and folder tiles), `deck-3x3`, `deck-6x6`, `deck-folder`, `deck-none`, `deck-away` (no computer, with this computer's
layout) and `deck-empty` (No Quick Actions yet), in graphite and paper, and `deck` and `deck-folder` in slate (the glyph
tile style). The layouts are the reference's sample buttons (design/reference/keyboard/screens.js DECK) with their
Lucide icons rendered here at the glyph size by the settings-device rasteriser into the theme contract's fmt 2 files.

Every frame is also audited (the theme seam's check): each filled area is a token of the theme in effect -- these
layouts carry no own colours and no full-colour images; the example layout's lock tile (own colours) and its user
image (fmt 1) are audited with those as the only exceptions.

M80_UPDATE_GOLDEN=1 retakes them (tests/m80fw_util.py check_golden).
"""
import hashlib, importlib.util, json, os, sys
import cbor2
import pytest
from m80fw_util import ROOT, FW, requires_fw, Mass80, hello, hold_lit, assert_healthy, check_golden, theme_colors, \
    m80link
from test_m80fw_files import make_sd, discard_sd
from test_m80fw_theme_seam import flat_colors

pytestmark = requires_fw

CHAN, STATE_SET, PAGE = 5, 2, 4
HUE = {'neutral': 0, 'red': 1, 'orange': 2, 'yellow': 3, 'green': 4, 'teal': 5, 'blue': 6, 'purple': 7, 'pink': 8}
# design/reference/keyboard/screens.js DECK (icon by reference name, label, hue; st: on / off; badge; progress)
DECK = [
    ('mute', 'micoff', 'Mute', 'red', {}), ('camera', 'video', 'Camera', 'green', {}),
    ('capture', 'shot', 'Capture', 'teal', {}), ('lock', 'lock', 'Lock', 'blue', {}),
    ('play', 'play', 'Play', 'pink', {}), ('next', 'next', 'Next', 'pink', {}),
    ('vold', 'vold', 'Vol -', 'purple', {}), ('volu', 'volu', 'Vol +', 'purple', {}),
    ('term', 'term', 'Terminal', 'neutral', {}), ('browser', 'globe', 'Browser', 'blue', {}),
    ('editor', 'code', 'Editor', 'teal', {}), ('mail', 'mail', 'Mail', 'orange', {'badge': '3'}),
    ('lights', 'bulb', 'Lights', 'yellow', {'st': 'on'}), ('focus', 'moon', 'Focus', 'purple', {'st': 'off'}),
    ('deploy', 'deploy', 'Deploy', 'orange', {'progress': 60}), ('more', 'folder', 'More', 'neutral', {'folder': True}),
]
GLYPH = {3: 48, 4: 36, 6: 24}

with open(os.path.join(ROOT, 'design', 'assets', 'icons', 'map.json'), encoding='utf-8') as _f:
    ICON_MAP = json.load(_f)


def _rasterize():
    path = os.path.join(ROOT, 'firmware', 'components', 'settings_device', 'icons', 'gen_icons.py')
    spec = importlib.util.spec_from_file_location('sd_gen_icons_for_deck', path)
    mod = importlib.util.module_from_spec(spec)
    sys.dont_write_bytecode = True
    spec.loader.exec_module(mod)
    return mod.rasterize


RASTERIZE = _rasterize()
ICON_FILES = {}  # card path -> bytes


def icon(ref, size):
    """The fmt 2 file of reference icon `ref` at size x size; its SHA-256 (the name on the card)."""
    a = RASTERIZE(os.path.join(ROOT, 'design', 'assets', 'icons', 'lucide', ICON_MAP[ref] + '.svg'), size)
    data = b'M80I' + bytes([size, 0, size, 0, 2, 0, 0, 0]) + a.tobytes()
    h = hashlib.sha256(data).hexdigest()
    ICON_FILES[f'/cache/icons/{h[:2]}/{h}'] = data
    return bytes.fromhex(h)


def button(entry, n, k, suffix='', target=None):
    bid, ref, label, hue, extra = entry
    b = {'id': bid + suffix, 'x': k % n, 'y': k // n, 'label': label, 'icon': icon(ref, GLYPH[n]),
         'kind': 'folder' if extra.get('folder') else 'toggle' if 'st' in extra else 'push'}
    if HUE[hue]:
        b['hue'] = HUE[hue]
    if extra.get('folder'):
        b['target'] = target
    return b


def live(entry, suffix=''):
    """The STATE_SETs that give the reference's live state."""
    bid, _, _, _, extra = entry
    out = []
    if extra.get('st') == 'on':
        out.append({'button': bid + suffix, 'on': True})
    if 'badge' in extra:
        out.append({'button': bid + suffix, 'badge': extra['badge']})
    if 'progress' in extra:
        out.append({'button': bid + suffix, 'progress': extra['progress']})
    return out


def section(pages):
    return cbor2.dumps({'v': 1, 'pages': pages}, canonical=True)


# deck + deck-folder: main 4 x 4 with the 16 samples; "More" opens "media": Back, then Play, Next, Vol -, Vol +, Mute,
# Camera, Capture (screens.js 'deck-folder')
FOLDER_CELLS = [1, 2, 3, 4, 5, 6, 7]
L4 = section([
    {'id': 'main', 'cols': 4, 'rows': 4, 'buttons': [button(e, 4, k, target='media') for k, e in enumerate(DECK)]},
    {'id': 'media', 'cols': 4, 'rows': 4,
     'buttons': [button(DECK[i], 4, c, suffix='f') for c, i in zip(FOLDER_CELLS, [4, 5, 6, 7, 0, 1, 2])]}])
LIVE4 = [s for e in DECK for s in live(e)]
L3_PICK = [0, 1, 3, 4, 11, 12, 13, 14, 15]
L3 = section([
    {'id': 'main', 'cols': 3, 'rows': 3,
     'buttons': [button(DECK[i], 3, k, target='sub') for k, i in enumerate(L3_PICK)]},
    {'id': 'sub', 'cols': 3, 'rows': 3, 'buttons': []}])
LIVE3 = [s for i in L3_PICK for s in live(DECK[i])]
L6 = section([
    {'id': 'main', 'cols': 6, 'rows': 6,
     'buttons': [button(DECK[k % 16], 6, k, suffix=str(k), target='sub') for k in range(36)]},
    {'id': 'sub', 'cols': 6, 'rows': 6, 'buttons': []}])
LIVE6 = [s for k in range(36) for s in live(DECK[k % 16], str(k))]
EXAMPLE = bytes.fromhex(json.load(open(os.path.join(ROOT, 'docs', 'contracts', 'deck', 'fixtures',
                                                    'section_example.json')))['cbor_hex'])
EXAMPLE_ICONS = {f'/cache/icons/{h[:2]}/{h}': bytes.fromhex(r['hex']) for h, r in
                 json.load(open(os.path.join(ROOT, 'docs', 'contracts', 'deck', 'fixtures', 'icons.json'))).items()}


# ------------------------------------------------------------------------------------------------ helpers
def audit(img, theme_id, what, extra=()):
    """Every filled area of the frame is a token of theme_id (or one of the extra 0xRRGGBB colours)."""
    tokens = {(r << 16) | (g << 8) | b for r, g, b in theme_colors(theme_id).values()} | set(extra)
    stray = {f'#{v:06x}': n for v, n in flat_colors(img).items() if v not in tokens}
    assert not stray, f'{theme_id}/{what}: filled areas in colours that are not {theme_id} tokens: {stray}'


def act(kb, path):
    assert kb.link_set('dbg.deck_act', {'source': 'cache' if path else 'neutral', 'path': path}) == {}
    kb.run_ms(300)


def states(kb, sets):
    for p in sets:
        kb.link_event(CHAN, STATE_SET, p)
    kb.run_ms(300)


def page(kb, page_id):
    kb.link_event(CHAN, PAGE, {'page': page_id})
    kb.run_ms(400)
    assert kb.link_get('dbg.deck')['page'] == page_id


def theme(kb, tid):
    kb.link_set('dbg.theme', {'id': tid})
    kb.run_ms(700)


def shoot(kb, name, tid):
    img = kb.image()
    audit(img, tid, name)
    check_golden(img, f'm80fw_{name}_{tid}')


@pytest.fixture(scope='module')
def card_files():
    files = {'/deck/l4.cbor': L4, '/deck/l3.cbor': L3, '/deck/l6.cbor': L6, '/deck/example.cbor': EXAMPLE}
    files.update(ICON_FILES)
    files.update(EXAMPLE_ICONS)
    return files


@pytest.fixture(scope='module')
def attached(tmp_path_factory, card_files):
    """A computer attached (HELLO): deck, deck-3x3, deck-6x6, deck-folder, deck-empty."""
    img = make_sd(str(tmp_path_factory.mktemp('deck-goldens-sd')), card_files)
    kb = None
    try:
        kb = Mass80(FW, sdcard=img).boot()
        hello(kb)
        hold_lit(kb)
        kb.link_set('dbg.screen', 'deck')
        kb.run_ms(700)
        yield kb
    finally:
        discard_sd(kb, img)


@pytest.fixture(scope='module')
def alone(tmp_path_factory, card_files):
    """No computer ever attached (no HELLO in this boot): deck-away, deck-none."""
    img = make_sd(str(tmp_path_factory.mktemp('deck-goldens-alone-sd')), card_files)
    kb = None
    try:
        kb = Mass80(FW, sdcard=img).boot()
        hold_lit(kb)
        kb.link_set('dbg.screen', 'deck')
        kb.run_ms(700)
        yield kb
    finally:
        discard_sd(kb, img)


# ------------------------------------------------------------------------------------------------ the goldens
@pytest.mark.parametrize('tid', ['graphite', 'paper', 'slate'])
def test_deck_4x4_and_folder(attached, tid):
    kb = attached
    act(kb, None)                                                   # (a new layout: its first page, whatever came before)
    act(kb, '/deck/l4.cbor')
    states(kb, LIVE4)
    theme(kb, tid)
    d = kb.link_get('dbg.deck')
    assert d['view'] == 'grid' and len(d['tiles']) == 16 and {t['icon'] for t in d['tiles']} == {'glyph'}
    looks = {t['id']: t['look'] for t in d['tiles']}
    assert (looks['lights'], looks['focus'], looks['more'], looks['mail']) == ('on', 'off', 'idle', 'idle')
    assert next(t for t in d['tiles'] if t['id'] == 'mail')['badge'] == '3'
    assert next(t for t in d['tiles'] if t['id'] == 'deploy')['progress'] == 60
    shoot(kb, 'deck', tid)
    page(kb, 'media')
    shoot(kb, 'deck_folder', tid)
    page(kb, 'main')
    assert_healthy(kb)


@pytest.mark.parametrize('tid', ['graphite', 'paper'])
def test_deck_3x3_6x6_empty(attached, tid):
    kb = attached
    theme(kb, tid)
    act(kb, '/deck/l3.cbor')
    states(kb, LIVE3)
    d = kb.link_get('dbg.deck')
    assert len(d['tiles']) == 9 and {t['icon'] for t in d['tiles']} == {'glyph'}
    shoot(kb, 'deck_3x3', tid)
    act(kb, '/deck/l6.cbor')
    states(kb, LIVE6)
    d = kb.link_get('dbg.deck')
    assert len(d['tiles']) == 36 and {t['icon'] for t in d['tiles']} == {'glyph'}
    shoot(kb, 'deck_6x6', tid)
    act(kb, None)                                                   # neutral: no layout, a computer attached
    assert kb.link_get('dbg.deck')['view'] == 'no_layout'
    shoot(kb, 'deck_empty', tid)
    assert_healthy(kb)


@pytest.mark.parametrize('tid', ['graphite', 'paper'])
def test_deck_away_and_none(alone, tid):
    kb = alone
    theme(kb, tid)
    act(kb, '/deck/l4.cbor')
    states(kb, LIVE4)                                               # (applied, but not shown while Unavailable)
    d = kb.link_get('dbg.deck')
    assert not d['attached'] and d['view'] == 'grid'
    assert {t['look'] for t in d['tiles'] if t['id'] != 'more'} == {'unavailable'}
    assert next(t for t in d['tiles'] if t['id'] == 'more')['look'] == 'idle'
    shoot(kb, 'deck_away', tid)
    act(kb, None)
    assert kb.link_get('dbg.deck')['view'] == 'no_computer'
    shoot(kb, 'deck_none', tid)
    assert_healthy(kb)


def test_audit_example_with_own_colours_and_image(attached):
    """The example layout: every filled area is a graphite token, the lock tile's own colours, or a pixel of the user
    image (fmt 1)."""
    kb = attached
    theme(kb, 'graphite')
    act(kb, '/deck/example.cbor')
    img = kb.image()

    def snap(rgb):
        r, g, b = rgb >> 16, (rgb >> 8) & 0xFF, rgb & 0xFF
        r5, g6, b5 = (62 * r + 255) // 510, (126 * g + 255) // 510, (62 * b + 255) // 510
        return (r5 << 3 | r5 >> 2) << 16 | (g6 << 2 | g6 >> 4) << 8 | (b5 << 3 | b5 >> 2)
    cover = next(v for k, v in EXAMPLE_ICONS.items() if v[8] == 1)   # the fmt 1 user image
    w = cover[4]
    pixels = set()
    for i in range(w * w):
        c = cover[12 + 2 * i] | cover[13 + 2 * i] << 8
        r5, g6, b5 = c >> 11, (c >> 5) & 63, c & 31
        pixels.add((r5 << 3 | r5 >> 2) << 16 | (g6 << 2 | g6 >> 4) << 8 | (b5 << 3 | b5 >> 2))
    audit(img, 'graphite', 'example', extra={snap(0x1F2A37), snap(0xF5D76E)} | pixels)
    assert_healthy(kb)
