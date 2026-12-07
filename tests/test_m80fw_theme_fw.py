"""theme-fw on the custom firmware in the emulator (docs/contracts/theme/README.md "Acceptance tests", firmware): the
activation of a theme.cbor section on every profile activation, driven through theme-fw's own test hook
dbg.theme_act (the profile stub only delivers the boot activation), dbg.theme's provenance keys, and the
neutral-profile theme in NVS across restarts.

Sections are the contract's fixtures (docs/contracts/theme/fixtures/section_*.json) or built here with cbor2 (canonical,
as the service writes them), on an SD image made for the module (tools/mksdcard.py through test_m80fw_files.make_sd).
The helpers here are shared with test_m80fw_theme_fw_picker.py and test_m80fw_theme_fw_wallpaper.py.
The picker (Theme sub-page): test_m80fw_theme_fw_picker.py; wallpapers, fixed surfaces, pixel shift:
test_m80fw_theme_fw_wallpaper.py.
"""
import json, os, struct, zlib
import cbor2
import pytest
from m80fw_util import (ROOT, FW, requires_fw, Mass80, hello, hold_lit, assert_healthy, theme_colors, LinkError,
                        CONTROL, REBOOT, PING)
from test_m80fw_files import make_sd, discard_sd
from test_m80fw_theme_seam import Flushes, assert_one_full_repaint
from emu import harness as H  # noqa: E402  (NVS page format helpers)

pytestmark = requires_fw

FIX = os.path.join(ROOT, 'docs', 'contracts', 'theme', 'fixtures')
THEMES = ('graphite', 'slate', 'midnight', 'ember', 'paper')
NAMES = {'graphite': 'Graphite', 'slate': 'Slate', 'midnight': 'Midnight', 'ember': 'Ember', 'paper': 'Paper'}
NEUTRALS = ['bg', 'bg-app', 'bg-side', 'surface', 'surface-2', 'raise', 'line', 'track', 'text', 'text-2', 'muted',
            'off', 'accent', 'on-accent', 'ok', 'warn', 'error']
HUES = ['red', 'orange', 'yellow', 'green', 'teal', 'blue', 'purple', 'pink']
COLOR_KEYS = NEUTRALS + [f'hue-{h}{s}' for h in HUES for s in ('', '-fill', '-edge', '-on')]
SWITCHES = [('tile-style', ['glyph', 'tinted']), ('radius', ['sharp', 'soft', 'round']),
            ('bar-style', ['segmented', 'solid']), ('typeface', ['geist', 'alexandria'])]


# ------------------------------------------------------------------------------------------------- themes and sections
def fixture(name):
    with open(os.path.join(FIX, name)) as f:
        return json.load(f)


def section_bytes(name):
    """The cbor_hex of fixtures/section_<name>.json."""
    return bytes.fromhex(fixture(f'section_{name}.json')['cbor_hex'])


def word(hexcolour):
    r, g, b = (int(hexcolour[i:i + 2], 16) for i in (1, 3, 5))
    return ((62 * r + 255) // 510) << 11 | ((126 * g + 255) // 510) << 5 | ((62 * b + 255) // 510)


def rgb(w):
    """An RGB565 word as the panel shows it (bit replication, resolution step 5)."""
    r5, g6, b5 = w >> 11, (w >> 5) & 63, w & 31
    return ((r5 << 3) | (r5 >> 2), (g6 << 2) | (g6 >> 4), (b5 << 3) | (b5 >> 2))


def builtin(tid):
    """{'id', 'name', 'scheme', 'sw', 'words'} of a built-in, from resolved_<id>.json."""
    res = fixture(f'resolved_{tid}.json')
    return {'id': tid, 'name': NAMES[tid], 'scheme': ['dark', 'light'].index(res['scheme']),
            'sw': [vals.index(res['switches'][k]) for k, vals in SWITCHES],
            'words': [word(res['colors'][k]) for k in COLOR_KEYS]}


def user_theme(tid, name, base, hue, recolour=True, **sw):
    """A user theme as the design's reference draws them (design/reference/keyboard/screens.js USER_THEMES): a
    built-in's tokens with accent and on-accent (and, with recolour, bg and line) re-pointed at one hue's own colour /
    on (fill / edge), and some switches changed. Only the base's own colours: nothing a theme could not hold."""
    t = builtin(base)
    w = list(t['words'])
    k = COLOR_KEYS.index
    if recolour:
        w[k('bg')], w[k('line')] = w[k(f'hue-{hue}-fill')], w[k(f'hue-{hue}-edge')]
    w[k('accent')], w[k('on-accent')] = w[k(f'hue-{hue}')], w[k(f'hue-{hue}-on')]
    s = list(t['sw'])
    for key, val in sw.items():
        i = [n for n, _ in SWITCHES].index(key.replace('_', '-'))
        s[i] = SWITCHES[i][1].index(val)
    return {'id': tid, 'name': name, 'scheme': t['scheme'], 'sw': s, 'words': w}


def cbytes(words):
    return b''.join(struct.pack('<H', x) for x in words)


def section(top, alt=(), wp=None, wp_rotate_s=None, v=1, with_id=True):
    """A canonical theme.cbor: `top` as the active theme (without "id" unless with_id), `alt` user themes, optional
    wallpaper keys."""
    d = {'v': v, 'scheme': top['scheme'], 'sw': top['sw'], 'c': cbytes(top['words'])}
    if with_id:
        d['id'] = top['id']
    if alt:
        d['alt'] = [{'id': a['id'], 'name': a['name'], 'scheme': a['scheme'], 'sw': a['sw'], 'c': cbytes(a['words'])}
                    for a in alt]
    if wp is not None:
        d['wp'] = list(wp)
    if wp_rotate_s is not None:
        d['wp_rotate_s'] = wp_rotate_s
    return cbor2.dumps(d, canonical=True)


def colorset(words):
    """The colours a table draws with, as the panel shows them: {(r, g, b)}."""
    return {rgb(w) for w in words}


# ------------------------------------------------------------------------------------------------- the device
def act(kb, source, path=None):
    """SET dbg.theme_act: theme-fw's on_activate exactly as the profile component would call it. The real profile
    component (merged at integration) activates the session host's profile in the link task's first tick after a HELLO:
    let a pending one happen first, so that this activation is the last."""
    kb.run_ms(200)
    assert kb.link_set('dbg.theme_act', {'source': source, 'path': path}) == {}
    kb.run_ms(300)
    return kb.link_get('dbg.theme')


def theme_of(t):
    """The provenance-free part of dbg.theme for comparisons."""
    return {k: t[k] for k in ('id', 'scheme', 'sw', 'source', 'why', 'colors', 'alt', 'stored', 'wp')}


def restart(kb, computer=True):
    """REBOOT normal and wait for the new boot (flash, and so NVS, survives). computer=False: no HELLO afterwards, so
    no computer is attached (settings-device "Computer attached": a live link) and picks follow the no-computer
    rules."""
    n = kb.reset_count
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    kb.wait_reset(timeout_ms=3000, since=n)
    kb.boot()
    if computer: hello(kb)
    hold_lit(kb)


def nvs_set_str(kb, namespace, key, value):
    """Store a string in the board's NVS partition the way ESP-IDF's NVS would (a SZ item: header entry with the data
    size and CRC, then the data entries) -- as if an earlier boot had written it. Only before the first boot or with
    the chip in reset (emu/harness.py nvs_set_u8 does the same for u8 items)."""
    flash, base, size = kb.m.flash.data, H.NVS_OFFSET, H.NVS_SIZE
    H.nvs_set_u8(flash, base, size, namespace, '_init', 0)        # (makes the namespace and an active page)
    part = bytes(flash[base:base + size])
    ns = H._nvs_ns_index(part, namespace)
    pages = [(po,) + struct.unpack_from('<II', flash, base + po) for po in range(0, size, H.NVS_PAGE)]
    active = next(po for po, st, _ in pages if st == H.NVS_ACTIVE)
    page = flash[base + active:base + active + H.NVS_PAGE]
    used = [i for i in range(H.NVS_ENTRIES) if H._nvs_state(page, i) != 3]
    i = used[-1] + 1 if used else 0
    data = value.encode() + b'\0'
    span = 1 + (len(data) + 31) // 32
    assert i + span <= H.NVS_ENTRIES
    hdr = bytearray(bytes([ns, 0x21, span, 0xFF]) + b'\0' * 4 + key.encode().ljust(16, b'\0') +
                    struct.pack('<HHI', len(data), 0xFFFF, zlib.crc32(data, 0xFFFFFFFF)))
    struct.pack_into('<I', hdr, 4, zlib.crc32(bytes(hdr[0:4] + hdr[8:32]), 0xFFFFFFFF))
    body = data.ljust((span - 1) * 32, b'\xff')

    def program(off, b):
        for n, x in enumerate(b):
            flash[base + off + n] &= x
    program(active + 64 + 32 * i, hdr + body)
    for j in range(i, i + span):
        program(active + 32 + j // 4, bytes([0xFF & ~(1 << ((j % 4) * 2))]))   # state 2 (written)


def nvs_get_str(kb, namespace, key):
    """The live string namespace/key of the board's NVS (the newest SZ item), or None."""
    part = bytes(kb.m.flash.data[H.NVS_OFFSET:H.NVS_OFFSET + H.NVS_SIZE])
    ns = H._nvs_ns_index(part, namespace)
    if ns is None:
        return None
    hits = []
    for po, seq, i, e in H._nvs_live(part):
        if e[0] == ns and e[1] == 0x21 and H._nvs_key(e) == key:
            n = struct.unpack_from('<H', e, 24)[0]
            hits.append((seq, i, part[po + 64 + 32 * (i + 1):po + 64 + 32 * (i + 1) + n]))
    return max(hits)[2].rstrip(b'\0').decode() if hits else None


# ------------------------------------------------------------------------------------------------- the card
def big_section():
    """A valid section of 8193 bytes (paper, padded with an unknown key)."""
    p = builtin('paper')
    d = {'v': 1, 'id': 'paper', 'scheme': p['scheme'], 'sw': p['sw'], 'c': cbytes(p['words']), 'zz': b''}
    n = 8193 - len(cbor2.dumps(d, canonical=True)) - 2
    while True:
        d['zz'] = b'\x55' * n
        b = cbor2.dumps(d, canonical=True)
        if len(b) >= 8193:
            assert len(b) == 8193
            return b
        n += 1


CARD = {
    '/t/paper.cbor': section_bytes('paper'),
    '/t/midnight.cbor': section_bytes('midnight'),
    '/t/alt.cbor': section_bytes('alt_example'),
    '/t/bad.cbor': b'\xa1\x61',
    '/t/empty.cbor': b'',
    '/t/v2.cbor': section(builtin('paper'), v=2),
    '/t/big.cbor': big_section(),
    '/t/adir': None,
}


@pytest.fixture(scope='module')
def card(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('theme-fw-sd')), CARD)
    yield img
    discard_sd(None, img)


@pytest.fixture(scope='module')
def kb(card):
    k = Mass80(FW, sdcard=card).boot()
    hello(k)
    hold_lit(k)
    k.run_ms(500)
    yield k


# ------------------------------------------------------------------------------------------------- activation
DEFAULT = {'id': 'graphite', 'scheme': 'dark', 'sw': [1, 1, 0, 0], 'source': 'default', 'why': 'no_section',
           'colors': 0, 'alt': 0, 'stored': None, 'wp': None}


def test_boot_with_nothing_stored_is_the_default_theme(kb):
    t = kb.link_get('dbg.theme')
    assert theme_of(t) == DEFAULT
    assert t['repaints'] == 0
    assert_healthy(kb)


def test_no_sd_card_and_no_section_give_the_default_theme():
    k = Mass80(FW, sdcard='').boot()
    hello(k)
    assert theme_of(k.link_get('dbg.theme')) == DEFAULT
    assert theme_of(act(k, 'cache', '/t/paper.cbor')) == DEFAULT        # no card: the file is missing (ABSENT)
    assert theme_of(act(k, 'neutral')) == DEFAULT
    assert_healthy(k)


@pytest.mark.parametrize('source', ['cache', 'sync'])
def test_section_paper_gives_paper(kb, source):
    act(kb, 'neutral')
    with Flushes(kb) as f:
        t = act(kb, source, '/t/paper.cbor')
    assert theme_of(t) == {'id': 'paper', 'scheme': 'light', 'sw': [0, 1, 0, 0], 'source': 'section', 'why': None,
                           'colors': 49, 'alt': 0, 'stored': None, 'wp': None}
    assert_one_full_repaint(f.rects, f'{source} activation of paper')
    assert kb.image().getpixel((5, 5)) == theme_colors('paper')['bg']
    with Flushes(kb) as f:                                                 # the same again: nothing at all
        assert theme_of(act(kb, source, '/t/paper.cbor')) == theme_of(t)
    assert f.rects == []
    assert kb.link_get('dbg.theme')['repaints'] == t['repaints']


def test_profile_without_a_section_returns_to_the_default(kb):
    act(kb, 'sync', '/t/paper.cbor')
    t = act(kb, 'cache', '/t/none.cbor')                                   # no such file: ABSENT
    assert theme_of(t) == DEFAULT
    act(kb, 'sync', '/t/midnight.cbor')
    assert theme_of(act(kb, 'cache', None)) == DEFAULT                     # path null: ABSENT
    assert kb.image().getpixel((5, 5)) == theme_colors('graphite')['bg']


@pytest.mark.parametrize('path, why', [('/t/bad.cbor', 'malformed'), ('/t/empty.cbor', 'malformed'),
                                       ('/t/v2.cbor', 'version'), ('/t/big.cbor', 'unreadable'),
                                       ('/t/adir', 'unreadable')])
def test_unusable_sections_give_the_default_theme(kb, path, why):
    act(kb, 'sync', '/t/paper.cbor')
    t = act(kb, 'cache', path)
    assert theme_of(t) == dict(DEFAULT, why=why)
    assert kb.link_request(CONTROL, PING, {}) is not None                  # the device keeps running, link up
    assert_healthy(kb)


def test_alt_example_activates_with_its_user_themes(kb):
    t = act(kb, 'cache', '/t/alt.cbor')
    assert (t['id'], t['source'], t['colors'], t['alt']) == ('graphite', 'section', 49, 2)
    p = kb.link_get('dbg.theme_page')
    assert p['themes'] == list(THEMES) + ['tide', 'dawn']
    assert p['names'] == [NAMES[x] for x in THEMES] + ['Tide', 'Dawn']
    assert (p['ring'], p['row'], p['open']) == (0, 'Graphite', False)


def test_set_dbg_theme_reports_a_pick(kb):
    act(kb, 'neutral')
    assert kb.link_set('dbg.theme', {'id': 'slate'}) == {}
    kb.run_ms(300)
    t = kb.link_get('dbg.theme')
    assert (t['id'], t['source'], t['why'], t['colors']) == ('slate', 'pick', None, 0)
    assert theme_of(act(kb, 'neutral')) == DEFAULT                         # theme-fw's own again


def test_bad_theme_act_requests(kb):
    before = kb.link_get('dbg.theme')
    for bad, key in (({'source': 'Cache'}, 'source'), ({'path': '/t/paper.cbor'}, 'source'), ('cache', 'source'),
                     ({'source': 'cache', 'path': 7}, 'path'), ({'source': 'sync', 'path': 'paper.cbor'}, 'path')):
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.theme_act', bad)
        assert e.value.code == 2 and e.value.msg == key, (bad, e.value.msg)
    with pytest.raises(LinkError) as e:
        kb.link_get('dbg.theme_act')                                       # SET only
    assert e.value.code == 4
    assert kb.link_get('dbg.theme') == before


# ------------------------------------------------------------------------------------------------- neutral-profile theme
def test_stored_unknown_id_starts_in_graphite():
    k = Mass80(FW, sdcard='')
    nvs_set_str(k, 'theme', 'neutral', 'aurora')                           # as if an earlier boot had stored it
    k.boot()
    hello(k)
    t = k.link_get('dbg.theme')
    assert theme_of(t) == dict(DEFAULT, stored='aurora')
    assert_healthy(k)


def test_stored_builtin_id_starts_in_that_theme():
    k = Mass80(FW, sdcard='')
    nvs_set_str(k, 'theme', 'neutral', 'ember')
    k.boot()
    hello(k)
    hold_lit(k)
    t = k.link_get('dbg.theme')
    assert theme_of(t) == dict(DEFAULT, id='ember', stored='ember')
    assert t['repaints'] == 0                                              # applied before the UI was built
    assert k.image().getpixel((5, 5)) == theme_colors('ember')['bg']       # the first frame is already ember
    assert any('theme: neutral-profile theme: ember' in l for l in k.lines)
