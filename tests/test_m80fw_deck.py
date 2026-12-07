"""deck-fw (Quick Actions) on the custom firmware in the emulator: docs/contracts/deck/README.md "Acceptance tests",
firmware, emulator -- the test acts as the computer's service over the emulated link, on an SD image made for the module.

The HELLO capability "deck" and the retired LAYOUT_SET answered with exactly deck_layout_set_retired_err; touches giving
INPUT equal to the deck_input_* vectors (seq, t_ms and press aside), a drag off a tile cancel, a swipe starting on a
tile cancel and a page change, a swipe on a folder page nothing; STATE_SET vectors changing exactly one cell; ACK
vectors giving the 300 ms flash and the toasts; PAGE vectors both ways; dbg.deck_act swapping layouts with one full
repaint and an identical one repainting nothing; another theme recolouring every tile with no activation; a missing
icon file; the Unavailable tiles 15 s after the link went quiet; the icon clean-up after a profile is forgotten or
removed; the real activation of a cached profile at the handshake. The goldens of the reference states and the
filled-area audit: test_m80fw_deck_goldens.py.

Toast words are firmware/components/deck/deck_strings.h's (read here, so a wording change needs no test edit); reasons
are the fixtures'. Sections are the contract's fixtures or built here with cbor2 (canonical, as the service writes them).
"""
import hashlib, json, os, re
import cbor2
import numpy as np
import pytest
from m80fw_util import ROOT, FW, requires_fw, Mass80, hello, hold_lit, assert_healthy, theme_colors, LinkError, \
    m80link, CONTROL
from test_m80fw_files import make_sd, discard_sd, fat_tree
from test_m80fw_theme_seam import Flushes, assert_one_full_repaint

pytestmark = requires_fw

FIX = os.path.join(ROOT, 'docs', 'contracts', 'deck', 'fixtures')
CHAN, STATE_SET, INPUT, PAGE, ACK = 5, 2, 3, 4, 5
PROFILE, FORGET = 7, 5
FILES, STAT = 2, 1


def fixture(name):
    with open(os.path.join(FIX, name), encoding='utf-8') as f:
        return json.load(f)


def deck_strings():
    """The #define DECK_STR_* string literals of deck_strings.h: the one source of every word the Deck shows."""
    with open(os.path.join(ROOT, 'firmware', 'components', 'deck', 'deck_strings.h'), encoding='utf-8') as f:
        return dict(re.findall(r'#define DECK_STR_(\w+) "((?:[^"\\]|\\.)*)"', f.read()))


S = deck_strings()


def toast_text(kind, label, reason=None):
    """deck_toast_text(): "<Label> finished" / "<Label> failed[: <reason>]" / "<Label> needs the computer"."""
    label = label or S['NO_LABEL']
    if kind == 'finished':
        return label + S['FINISHED']
    if kind == 'info':
        return label + S['NEEDS_COMPUTER']
    return label + S['FAILED'] + (S['REASON_SEP'] + reason if reason is not None else '')


def snap(rgb):
    """An own colour as the panel shows it: RGB565 by the theme's snap formula (rounding), expanded by bit
    replication."""
    r, g, b = rgb >> 16, (rgb >> 8) & 0xFF, rgb & 0xFF
    r5, g6, b5 = (62 * r + 255) // 510, (126 * g + 255) // 510, (62 * b + 255) // 510
    return (r5 << 3 | r5 >> 2, g6 << 2 | g6 >> 4, b5 << 3 | b5 >> 2)


def vec(name): return m80link.vector(name)


def vpayload(name): return cbor2.loads(bytes.fromhex(vec(name)['payload_hex']))


EXAMPLE = bytes.fromhex(fixture('section_example.json')['cbor_hex'])
ICONS = {h: bytes.fromhex(r['hex']) for h, r in fixture('icons.json').items()}


def icon_path(h): return f'/cache/icons/{h[:2]}/{h}'


def section(pages):
    return cbor2.dumps({'v': 1, 'pages': pages}, canonical=True)


def btn(id_, x, y, kind='push', **kw):
    d = {'id': id_, 'x': x, 'y': y, 'kind': kind}
    d.update({k: v for k, v in kw.items() if v is not None})
    return d


# A second layout (another computer): 3 x 3, different buttons; and one naming an icon file that is not on the card.
SECOND = section([{'id': 'main', 'cols': 3, 'rows': 3, 'buttons': [
    btn('one', 0, 0, label='One', hue=4), btn('two', 1, 0, label='Two', hue=5), btn('three', 2, 2, label='Three')]}])
FILL = b'M80I' + bytes([218, 0, 103, 0, 0, 0, 0, 0]) + bytes([0x00, 0xF8]) * (218 * 103)  # fmt 0, pure red (0xF800)
WITH_FILL = section([{'id': 'main', 'cols': 4, 'rows': 4, 'buttons': [
    btn('pic', 0, 0, w=2, label='Picture', icon=hashlib.sha256(FILL).digest(), fill=True),
    btn('plain', 2, 0, label='Plain', hue=6)]}])
MISSING_ICON = bytes(range(100, 132))
WITH_MISSING = section([{'id': 'main', 'cols': 4, 'rows': 4, 'buttons': [
    btn('gone', 0, 0, label='Gone', hue=2, icon=MISSING_ICON),
    btn('there', 1, 0, label='There', hue=2, icon=bytes.fromhex(next(iter(sorted(ICONS)))))]}])


# ------------------------------------------------------------------------------------------------ geometry (grid.json)
def axis(n):
    gap = 12 if n <= 4 else 8
    cell = (448 - (n - 1) * gap) // n
    spare = 448 - (n * cell + (n - 1) * gap)
    return gap, cell, 16 + (spare + 1) // 2


def body(cols, rows, x, y, w=1, h=1):
    """(x0, y0, x1, y1) screen rectangle of a tile body, exclusive end."""
    gx, cx, ox = axis(cols)
    gy, cy, oy = axis(rows)
    x0, y0 = ox + x * (cx + gx), oy + y * (cy + gy)
    return x0, y0, x0 + w * cx + (w - 1) * gx, y0 + h * cy + (h - 1) * gy


def centre(cols, rows, x, y, w=1, h=1):
    x0, y0, x1, y1 = body(cols, rows, x, y, w, h)
    return (x0 + x1) // 2, (y0 + y1) // 2


def changed_box(a, b):
    """Bounding box (x0, y0, x1, y1), exclusive end, of the pixels that differ between two frames; None if none."""
    d = np.any(np.asarray(a.convert('RGB'), dtype=np.int16) != np.asarray(b.convert('RGB'), dtype=np.int16), axis=2)
    ys, xs = np.nonzero(d)
    if not len(xs):
        return None
    return int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1


def inside(box, rect):
    return box is not None and box[0] >= rect[0] and box[1] >= rect[1] and box[2] <= rect[2] and box[3] <= rect[3]


# ------------------------------------------------------------------------------------------------ the device
def deck(kb): return kb.link_get('dbg.deck')


def tile(d, id_): return next(t for t in d['tiles'] if t['id'] == id_)


def wait_gc(kb, runs, timeout_ms=30_000):
    """Until the icon clean-up has run to its end `runs` times since boot and is idle (it runs in the background:
    the reading on the deck worker task, the removals in steps on the link task; dbg.deck_io "gc")."""
    end = kb.ms + timeout_ms
    while True:
        g = kb.link_get('dbg.deck_io')['gc']
        if g['state'] == 'idle' and g['runs'] >= runs:
            return g
        assert g['aborted'] == 0, g
        assert kb.ms < end, f'the icon clean-up did not finish: {g}'
        kb.run_ms(100)


def act(kb, source, path=None, settle_ms=300):
    """SET dbg.deck_act: deck-fw's on_activate exactly as the profile component would call it."""
    assert kb.link_set('dbg.deck_act', {'source': source, 'path': path}) == {}
    kb.run_ms(settle_ms)
    return deck(kb)


def show_deck(kb):
    kb.link_set('dbg.screen', 'deck')
    kb.run_ms(700)
    assert kb.link_get('dbg.screen') == 'deck'


def evts(kb, method=None):
    """The channel 5 EVTs the device sent since the last call (consumed), [(method, payload dict)]."""
    kb.link_poll()
    mine = [f for f in kb.link_rx if f['chan'] == CHAN and f['kind'] == m80link.EVT]
    kb.link_rx = [f for f in kb.link_rx if f not in mine]
    return [(f['method'], f['payload']) for f in mine if method is None or f['method'] == method]


def send_vec(kb, name, **override):
    """Send vector `name` as an EVT (its payload, with keys overridden)."""
    v = vec(name)
    p = vpayload(name)
    p.update(override)
    kb.link_send(m80link.encode(v['chan'], v['kind'], kb.next_seq(), v['method'], p))


def toast(kb):
    return kb.link_get('dbg.settings')['toast']


def toast_drawn(kb):
    """The toast as drawn: dbg.settings "toast_drawn", the text after the room rule (design toast.md "Room",
    sd_fmt_toast_fit: a line wider than 384 px gives the label way to " failed: <reason>", or is cut at its end)."""
    return kb.link_get('dbg.settings')['toast_drawn']


def toast_lines(kb, since):
    return [l.split('): ', 1)[1] for l in kb.lines[since:] if 'toast (' in l]


def press_tile(kb, xy, hold_ms=80):
    kb.touch_down(*xy).run_ms(hold_ms)
    kb.touch_up().run_ms(80)


@pytest.fixture(scope='module')
def card(tmp_path_factory):
    files = {'/deck/example.cbor': EXAMPLE, '/deck/second.cbor': SECOND, '/deck/missing.cbor': WITH_MISSING,
             '/deck/big.cbor': b'\x00' * 262145, '/deck/bad.cbor': b'\xa1\x61v\x02', '/deck/fill.cbor': WITH_FILL,
             icon_path(hashlib.sha256(FILL).hexdigest()): FILL}
    files.update({icon_path(h): b for h, b in ICONS.items()})
    img = make_sd(str(tmp_path_factory.mktemp('deck-sd')), files)
    kb = None
    try:
        kb = Mass80(FW, sdcard=img).boot()
        kb.hello = hello(kb)
        hold_lit(kb)
        kb.run_ms(300)                                   # (the link tick notices the computer: attached)
        yield kb
    finally:
        discard_sd(kb, img)


# ------------------------------------------------------------------------------------------------ channel 5
def test_capability_and_channel(card):
    kb = card
    assert 'deck' in kb.hello['caps']
    line = next(l for l in kb.lines if 'channels registered:' in l)
    assert 'deck' in line and 'deck (stub)' not in line


def test_retired_layout_set_is_err_1(card):
    """A host REQ of method 1 gets exactly deck_layout_set_retired_err (sent with the vector's seq: byte for byte)."""
    kb = card
    v = vec('deck_layout_set_retired_err')
    kb.link_poll()
    kb.link_rx.clear()
    kb.link_send(m80link.encode(CHAN, m80link.REQ, v['seq'], 1, None))
    raw = b''
    for _ in range(100):
        kb.run_ms(5)
        raw += kb.link.host_read()
        if raw.endswith(b'\x00'):
            break
    assert raw.hex() == v['wire_hex']
    for method in (2, 3, 4, 5, 9):                       # channel 5 has no requests at all
        with pytest.raises(LinkError) as e:
            kb.link_request(CHAN, method, {'page': 'main'})
        assert (e.value.code, e.value.msg) == (1, 'unknown method')
    assert_healthy(kb)


def test_dbg_deck_act_errors(card):
    kb = card
    for value, key in (({'source': 'warm'}, 'source'), ({}, 'source'), ({'gc': False}, 'gc'),
                       ({'source': 'cache', 'path': 'deck.cbor'}, 'path'), ({'source': 'cache', 'path': 5}, 'path'),
                       (7, 'source')):
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.deck_act', value)
        assert (e.value.code, e.value.msg) == (2, key), value
    with pytest.raises(LinkError) as e:
        kb.link_set('dbg.deck', {})
    assert e.value.code == 4                            # read-only


def test_no_layout_reasons(card):
    """Every situation of "Device behaviour when reading the section" that gives no layout, through dbg.deck_act."""
    kb = card
    d = deck(kb)
    assert (d['why'], d['view'], d['attached'], d['page'], d['tiles']) == ('neutral', 'no_layout', True, None, [])
    assert act(kb, 'cache')['why'] == 'no_section'                      # ABSENT (no path)
    assert act(kb, 'cache', '/deck/nothing.cbor')['why'] == 'no_section'
    assert act(kb, 'sync', '/deck/big.cbor')['why'] == 'unreadable'     # above 262,144 bytes
    assert act(kb, 'cache', '/deck')['why'] == 'unreadable'             # a directory: an I/O error
    assert act(kb, 'cache', '/deck/bad.cbor')['why'] == 'version'
    assert act(kb, 'neutral', '/deck/example.cbor')['why'] == 'neutral'  # neutral: no file read
    assert evts(kb, PAGE) == []                                         # PAGE only with a layout


def test_example_layout_from_cache(card):
    kb = card
    show_deck(kb)
    evts(kb)
    d = act(kb, 'cache', '/deck/example.cbor', settle_ms=400)
    assert (d['why'], d['view'], d['pages'], d['page'], d['stack']) == (None, 'grid', 2, 'main', ['main'])
    assert [t['id'] for t in d['tiles']] == ['mute', 'term', 'lights', 'lock', 'deploy', 'cover', 'more']
    assert {t['id']: t['look'] for t in d['tiles']} == {'mute': 'idle', 'term': 'idle', 'lights': 'off',
                                                        'lock': 'custom', 'deploy': 'idle', 'cover': 'idle',
                                                        'more': 'idle'}
    assert {t['id']: t['icon'] for t in d['tiles']} == {'mute': 'glyph', 'term': 'glyph', 'lights': 'glyph',
                                                        'lock': 'glyph', 'deploy': 'glyph', 'cover': 'image',
                                                        'more': 'glyph'}
    assert tile(d, 'deploy')['w'] == 2 and tile(d, 'more')['kind'] == 'folder'
    assert evts(kb, PAGE) == [(PAGE, {'page': 'main'})]                 # once after the activation
    # the lock tile's own colours fill its body; the image is drawn untinted
    img = kb.image()
    x0, y0, x1, y1 = body(4, 4, 3, 0)
    assert img.getpixel((x0 + 6, y0 + 40)) == snap(0x1F2A37)            # bg 0x1F2A37, as RGB565 shows it
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ touch
def test_touches_give_input_vectors(card):
    kb = card
    show_deck(kb)
    evts(kb)
    term = centre(4, 4, 1, 0)
    press_tile(kb, term, 80)
    got = evts(kb, INPUT)
    assert [p['ev'] for _, p in got] == ['down', 'up']
    for (_, p), name in zip(got, ('deck_input_down', 'deck_input_up')):
        want = vpayload(name)
        assert {k: p[k] for k in ('page', 'button', 'ev')} == {k: want[k] for k in ('page', 'button', 'ev')}
        assert set(p) == set(want) and isinstance(p['t_ms'], int)
    first = got[0][1]['press']
    assert got[1][1]['press'] == first and got[1][1]['t_ms'] > got[0][1]['t_ms']  # (uptime ms; input is sampled)
    # held 500 ms: down, long (the run event), up; the long-press ring, 3 px wide, 3 px outside the body, in text
    kb.touch_down(*term).run_ms(700)
    x0, y0, x1, y1 = body(4, 4, 1, 0)
    img = kb.image()
    tk = theme_colors('graphite')
    assert img.getpixel((x0 - 5, (y0 + y1) // 2)) == tk['text'] and img.getpixel((x0 - 2, (y0 + y1) // 2)) == tk['bg']
    assert img.getpixel((x0 + 50, y0 + 6)) == tk['raise']                # the pressed body
    kb.touch_up().run_ms(80)
    assert kb.image().getpixel((x0 - 5, (y0 + y1) // 2)) == tk['bg']    # the ring's area repainted
    got = evts(kb, INPUT)
    assert [p['ev'] for _, p in got] == ['down', 'long', 'up']
    want = vpayload('deck_input_long')
    assert {k: got[1][1][k] for k in ('page', 'button', 'ev')} == {k: want[k] for k in ('page', 'button', 'ev')}
    assert {p['press'] for _, p in got} == {first + 1}                  # +1 per press, the same in every event
    assert 480 <= got[1][1]['t_ms'] - got[0][1]['t_ms'] <= 560          # long at 500 ms (LVGL's input period)
    # dragged off the tile before release (downwards: not a pager swipe): cancel
    kb.touch_down(*term).run_ms(60)
    for k in range(1, 8):
        kb.touch_down(term[0], term[1] + 12 * k).run_ms(20)
    kb.touch_up().run_ms(80)
    got = evts(kb, INPUT)
    assert [p['ev'] for _, p in got] == ['down', 'cancel']
    want = vpayload('deck_input_cancel')
    assert {k: got[1][1][k] for k in ('page', 'button', 'ev')} == {k: want[k] for k in ('page', 'button', 'ev')}
    assert tile(deck(kb), 'term')['look'] == 'idle'
    # the gaps are dead space
    kb.tap(125, 60)
    assert evts(kb, INPUT) == []
    # a swipe starting on a tile: cancel, and the pager changes page
    kb.swipe(term[0], 200, 30, 200, ms=300)
    kb.run_ms(800)
    got = evts(kb, INPUT)
    assert [p['ev'] for _, p in got][:1] == ['down'] and got[-1][1]['ev'] == 'cancel'
    assert kb.link_get('dbg.screen') == 'settings'                      # (the page after Quick Actions)
    show_deck(kb)
    assert_healthy(kb)


def test_folder_page_vectors_and_swipe(card):
    kb = card
    show_deck(kb)
    evts(kb)
    press_tile(kb, centre(4, 4, 3, 3))                                  # More: a folder
    got = evts(kb)
    assert got == [(PAGE, vpayload('deck_page_dev'))]                   # no INPUT, PAGE {"page": "media"}
    d = deck(kb)
    assert (d['page'], d['stack']) == ('media', ['main', 'media'])
    assert d['tiles'][0]['kind'] == 'back' and d['tiles'][0]['look'] == 'back' and d['tiles'][0]['label'] == S['BACK']
    # a swipe on a folder page changes nothing -- also one starting on a tile
    kb.swipe(400, 300, 60, 300, ms=300)
    kb.run_ms(800)
    kb.swipe(centre(4, 4, 1, 0)[0], 60, 420, 60, ms=300)
    kb.run_ms(800)
    assert kb.link_get('dbg.screen') == 'deck'
    assert deck(kb)['page'] == 'media'
    assert [p['ev'] for _, p in evts(kb, INPUT)] == ['down', 'cancel']  # (the second began on Play)
    # the host asks for the first page: every folder closes; told back
    send_vec(kb, 'deck_page_host')
    kb.run_ms(300)
    assert (deck(kb)['page'], deck(kb)['stack']) == ('main', ['main'])
    assert evts(kb) == [(PAGE, {'page': 'main'})]
    # a host PAGE never switches the pager to the Deck: shown later; a missing page changes nothing
    kb.link_set('dbg.screen', 'home')
    kb.run_ms(600)
    send_vec(kb, 'deck_page_host', page='media')
    send_vec(kb, 'deck_page_host', page='nowhere')
    kb.run_ms(300)
    assert kb.link_get('dbg.screen') == 'home'
    assert deck(kb)['page'] == 'media'
    show_deck(kb)
    press_tile(kb, centre(4, 4, 0, 0))                                   # Back
    assert deck(kb)['page'] == 'main'
    evts(kb)
    assert_healthy(kb)


def test_state_set_changes_exactly_one_cell(card):
    kb = card
    show_deck(kb)
    for name, cell in (('deck_state_set_on', (2, 0)), ('deck_state_set_off', (2, 0)), ('deck_state_set_full', (0, 0)),
                       ('deck_state_set_reset', (0, 0))):
        before = kb.image()
        send_vec(kb, name)
        kb.run_ms(250)
        box = changed_box(before, kb.image())
        assert inside(box, body(4, 4, *cell)), (name, box)
    send_vec(kb, 'deck_state_set_on')
    kb.run_ms(200)
    assert tile(deck(kb), 'lights')['look'] == 'on'
    send_vec(kb, 'deck_state_set_full')
    kb.run_ms(200)
    t = tile(deck(kb), 'mute')
    assert (t['label'], t['hue'], t['badge'], t['progress']) == ('Muted', 1, '3', 40)
    assert t['icon'] == 'glyph'                                          # the play icon of icons.json, on the card
    send_vec(kb, 'deck_state_set_full', button='ghost')                  # an id the layout lacks: ignored
    send_vec(kb, 'deck_state_set_reset')
    kb.run_ms(200)
    t = tile(deck(kb), 'mute')
    assert (t['label'], t['hue'], t['badge'], t['progress']) == ('Mute', 1, None, None)
    act(kb, 'cache', '/deck/example.cbor')                               # every activation clears live state
    assert tile(deck(kb), 'lights')['look'] == 'off'


def test_ack_flash_and_toasts(card):
    kb = card
    show_deck(kb)
    evts(kb)
    press_tile(kb, centre(4, 4, 1, 0))                                   # Terminal
    p = evts(kb, INPUT)[-1][1]['press']
    assert deck(kb)['waiting'] == [{'press': p, 'button': 'term', 'running': False}]
    send_vec(kb, 'deck_ack_ok', press=p)
    kb.run_ms(60)
    assert tile(deck(kb), 'term')['look'] == 'ack_ok'
    kb.run_ms(150)
    assert tile(deck(kb), 'term')['look'] == 'ack_ok'
    kb.run_ms(250)                                                       # 300 ms (motion.flash)
    assert tile(deck(kb), 'term')['look'] == 'idle'
    assert toast(kb) is None and deck(kb)['waiting'] == []               # a quick run flashes only
    # a long run: running after 2 s, then the final ACK -- failed with its reason
    deploy = centre(4, 4, 0, 1, 2, 1)
    press_tile(kb, deploy)
    p = evts(kb, INPUT)[-1][1]['press']
    send_vec(kb, 'deck_ack_running', press=p)
    kb.run_ms(100)
    assert tile(deck(kb), 'deploy')['look'] == 'ack_ok'
    kb.run_ms(7000)                                                      # no time limit once running
    assert deck(kb)['waiting'] == [{'press': p, 'button': 'deploy', 'running': True}] and toast(kb) is None
    send_vec(kb, 'deck_ack_failed', press=p)
    kb.run_ms(100)
    assert tile(deck(kb), 'deploy')['look'] == 'ack_failed'
    assert toast(kb) == toast_text('failed', 'Deploy', vpayload('deck_ack_failed')['reason']) == toast_drawn(kb)
    # running then ok: "Deploy finished"
    press_tile(kb, deploy)
    p = evts(kb, INPUT)[-1][1]['press']
    send_vec(kb, 'deck_ack_running', press=p)
    kb.run_ms(300)
    send_vec(kb, 'deck_ack_ok', button='deploy', press=p)
    kb.run_ms(100)
    assert toast(kb) == toast_text('finished', 'Deploy') == toast_drawn(kb)
    # refused, the reason cut to 48 bytes, no reason
    press_tile(kb, centre(4, 4, 1, 0))
    p = evts(kb, INPUT)[-1][1]['press']
    send_vec(kb, 'deck_ack_refused', press=p)
    kb.run_ms(100)
    assert toast(kb) == toast_text('failed', 'Terminal', vpayload('deck_ack_refused')['reason']) == toast_drawn(kb)
    press_tile(kb, centre(4, 4, 1, 0))
    p = evts(kb, INPUT)[-1][1]['press']
    send_vec(kb, 'deck_ack_reason_cut', press=p, reason='é' * 30)       # a 60-byte reason from a careless host
    kb.run_ms(100)
    assert toast(kb) == toast_text('failed', 'Terminal', vpayload('deck_ack_reason_cut')['reason'])
    # 48 bytes of reason pass 384 px: the label is under the rule's 126 px floor, so the line is cut at its end
    # (Geist text-m as LVGL measures it: 20 of the 24 characters, then "...")
    assert toast_drawn(kb) == toast_text('failed', 'Terminal', '\u00e9' * 20) + '...'
    press_tile(kb, centre(4, 4, 0, 0))
    p = evts(kb, INPUT)[-1][1]['press']
    kb.link_event(CHAN, ACK, {'button': 'mute', 'press': p, 'ok': False})
    kb.run_ms(100)
    assert toast(kb) == toast_text('failed', 'Mute') == toast_drawn(kb)
    # no ACK within 5 s: the failed flash, "no reply"; the late ACK is ignored
    press_tile(kb, centre(4, 4, 2, 0))
    p = evts(kb, INPUT)[-1][1]['press']
    kb.run_ms(4700)
    assert tile(deck(kb), 'lights')['look'] == 'off'
    kb.run_ms(500)
    assert toast(kb) == toast_text('failed', 'Lights', S['NO_REPLY']) == toast_drawn(kb)
    acks = deck(kb)['acks']
    send_vec(kb, 'deck_ack_ok', button='lights', press=p)
    kb.run_ms(100)
    d = deck(kb)
    assert tile(d, 'lights')['look'] in ('off', 'ack_failed') and d['acks'] == acks + 1 and d['waiting'] == []
    # an ACK of a press nobody waits for: ignored
    kb.run_ms(5100)
    send_vec(kb, 'deck_ack_failed', press=9999)
    kb.run_ms(100)
    assert toast(kb) is None and toast_drawn(kb) is None
    assert_healthy(kb)


def test_activation_repaints(card):
    """dbg.deck_act with cache and sync: a new layout is one full repaint; an identical one repaints nothing."""
    kb = card
    show_deck(kb)
    act(kb, 'cache', '/deck/example.cbor', settle_ms=600)
    with Flushes(kb) as f:
        act(kb, 'sync', '/deck/second.cbor', settle_ms=600)
    assert_one_full_repaint(f.rects, 'a new layout')
    d = deck(kb)
    assert [t['id'] for t in d['tiles']] == ['one', 'two', 'three'] and d['page'] == 'main'
    with Flushes(kb) as f:
        act(kb, 'cache', '/deck/second.cbor', settle_ms=600)
    assert f.rects == [], 'an identical layout repainted'
    with Flushes(kb) as f:
        act(kb, 'sync', '/deck/example.cbor', settle_ms=600)
    assert_one_full_repaint(f.rects, 'back to the example')
    evts(kb)


def test_theme_recolours_every_tile(card):
    kb = card
    show_deck(kb)
    act(kb, 'cache', '/deck/example.cbor', settle_ms=600)
    send_vec(kb, 'deck_state_set_on')
    kb.run_ms(300)
    x0, y0, _, _ = body(4, 4, 1, 0)
    lx0, ly0, _, _ = body(4, 4, 2, 0)
    for tid in ('paper', 'slate', 'graphite'):
        tk = theme_colors(tid)
        repaints = kb.link_get('dbg.theme')['repaints']
        kb.link_set('dbg.theme', {'id': tid})
        kb.run_ms(600)
        img = kb.image()
        style = 'tinted' if tid != 'paper' and tid != 'slate' else 'glyph'
        want = tk['hue-blue-fill'] if style == 'tinted' else tk['surface']
        assert img.getpixel((x0 + 50, y0 + 6)) == want, tid             # Terminal (hue 6, idle)
        assert img.getpixel((lx0 + 50, ly0 + 6)) == tk['hue-yellow'], tid  # Lights on: the solid hue block
        assert kb.link_get('dbg.theme')['repaints'] == repaints + 1
    assert deck(kb)['why'] is None
    evts(kb)


def test_missing_icon_draws_no_icon(card):
    kb = card
    show_deck(kb)
    d = act(kb, 'cache', '/deck/missing.cbor', settle_ms=500)
    assert tile(d, 'gone')['icon'] == 'missing' and tile(d, 'there')['icon'] == 'glyph'
    tk = theme_colors('graphite')
    img = kb.image()
    x0, y0, x1, y1 = body(4, 4, 0, 0)
    gx, gy = x0 + (103 - 36 + 1) // 2, y0 + (103 - (36 + 28) + 1) // 2  # the glyph box of a 4 x 4 cell
    glyph = {img.getpixel((gx + i, gy + j)) for i in range(36) for j in range(36)}
    assert glyph == {tk['hue-orange-fill']}                             # nothing drawn there: the body
    tx0, ty0, _, _ = body(4, 4, 1, 0)
    there = {img.getpixel((tx0 + (gx - x0) + i, ty0 + (gy - y0) + j)) for i in range(36) for j in range(36)}
    assert len(there) > 1                                               # the other tile's icon is
    act(kb, 'cache', '/deck/example.cbor', settle_ms=500)
    evts(kb)


def test_full_tile_image(card):
    """fill: the image at the body's top-left, clipped to its corners, never tinted, no label; pressed replaces it."""
    kb = card
    show_deck(kb)
    d = act(kb, 'cache', '/deck/fill.cbor', settle_ms=500)
    assert tile(d, 'pic')['icon'] == 'fill'
    x0, y0, x1, y1 = body(4, 4, 0, 0, 2, 1)
    img = kb.image()
    red = (0xFF, 0x00, 0x00)
    assert img.getpixel((x0 + 30, y0 + 30)) == red and img.getpixel(((x0 + x1) // 2, y0 + 82)) == red  # no label
    assert img.getpixel((x0, y0)) == theme_colors('graphite')['bg']    # the rounded corner
    kb.touch_down((x0 + x1) // 2, (y0 + y1) // 2).run_ms(150)
    assert kb.image().getpixel((x0 + 30, y0 + 30)) == theme_colors('graphite')['raise']
    kb.touch_up().run_ms(100)
    act(kb, 'cache', '/deck/example.cbor', settle_ms=500)
    evts(kb)


def test_unavailable_after_15s_without_the_link(card):
    """No frame for 15 s: push and toggle tiles Unavailable, folders unchanged; a tap says the computer is needed and
    sends nothing. Observed on the frame and the log only: any request would bring the link back."""
    kb = card
    show_deck(kb)
    act(kb, 'cache', '/deck/example.cbor', settle_ms=500)
    evts(kb)
    tk = theme_colors('graphite')
    tx0, ty0, _, _ = body(4, 4, 1, 0)
    mx0, my0, _, _ = body(4, 4, 3, 3)
    assert kb.image().getpixel((tx0 + 50, ty0 + 6)) == tk['hue-blue-fill']
    kb.run_ms(15500)
    img = kb.image()
    assert img.getpixel((tx0 + 50, ty0 + 6)) == tk['surface']           # Unavailable
    assert img.getpixel((mx0 + 50, my0 + 6)) == tk['raise']             # the folder keeps its look (neutral fill)
    n = len(kb.lines)
    press_tile(kb, centre(4, 4, 1, 0), 120)
    kb.run_ms(200)
    assert toast_lines(kb, n) == [toast_text('info', 'Terminal')]
    assert evts(kb, INPUT) == []
    press_tile(kb, (mx0 + 50, 380))                                      # folders still open (above the toast:
    kb.run_ms(300)                                                       # a tap on the toast only hides it)
    assert evts(kb) == []                                                # (no PAGE without a computer)
    kb.link_request(CONTROL, 2)                                          # the computer is back (a PING: no new session)
    kb.run_ms(400)
    d = deck(kb)
    assert d['attached'] and d['page'] == 'media' and tile(d, 'play')['look'] == 'idle'
    assert evts(kb, PAGE) == [(PAGE, {'page': 'media'})]                 # the page shown, told once attached
    send_vec(kb, 'deck_page_host')
    kb.run_ms(300)
    evts(kb)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ profiles and icons
def sha(b): return hashlib.sha256(b).digest()


def profile_files(host_id, rev, name, sections):
    d = f'/hosts/{host_id.hex()}'
    files = {f'{d}/{p}': b for p, b in sections.items()}
    files[f'{d}/manifest.cbor'] = cbor2.dumps({'v': 1, 'host_id': host_id, 'rev': rev, 'name': name,
                                               'files': {p: sha(b) for p, b in sections.items()}}, canonical=True)
    return files


def fmt2(seed, n=36):
    return b'M80I' + bytes([n, 0, n, 0, 2, 0, 0, 0]) + bytes((seed * 7 + i) & 0xFF for i in range(n * n))


STUDIO, WORK = bytes(range(0xA0, 0xB0)), bytes(range(16))
SHARED, STUDIO_ONLY, WORK_ONLY, STRAY = fmt2(1), fmt2(2), fmt2(3), fmt2(4)


def layout_naming(*icons):
    return section([{'id': 'main', 'cols': 4, 'rows': 4,
                     'buttons': [btn(f'b{i}', i, 0, label=f'B{i}', hue=i + 1, icon=sha(ic)) for i, ic in enumerate(icons)]}])


@pytest.fixture(scope='module')
def profiles(tmp_path_factory):
    files = {}
    files.update(profile_files(STUDIO, bytes(8), 'Studio Mac', {'deck.cbor': layout_naming(SHARED, STUDIO_ONLY)}))
    files.update(profile_files(WORK, bytes([1] * 8), 'Work Mac', {'deck.cbor': layout_naming(SHARED, WORK_ONLY)}))
    for ic in (SHARED, STUDIO_ONLY, WORK_ONLY, STRAY):
        files[icon_path(sha(ic).hex())] = ic
    img = make_sd(str(tmp_path_factory.mktemp('deck-profiles-sd')), files)
    kb = None
    try:
        kb = Mass80(FW, sdcard=img).boot()
        yield kb, img
    finally:
        discard_sd(kb, img)


def on_card(kb, path):
    try:
        kb.link_request(FILES, STAT, {'path': path}, timeout_ms=10_000)
        return True
    except LinkError as e:
        assert e.code == 4, e
        return False


def test_cached_profile_activates_at_the_handshake(profiles):
    """The real path: a HELLO with this computer's host_id activates its cached profile (channel 7 ACTIVE), the Deck
    shows its layout and tells its page after the ACTIVE."""
    kb, _ = profiles
    kb.link_request(CONTROL, 1, {'proto': 1, 'host': 'pytest', 'host_ver': '0.0.1', 'max_frame': 4096,
                                 'host_id': STUDIO, 'host_name': 'Studio Mac'})
    hold_lit(kb)
    kb.run_ms(600)
    kb.link_poll()
    order = [(f['chan'], f['method']) for f in kb.link_rx if f['kind'] == m80link.EVT and f['chan'] in (CHAN, PROFILE)]
    assert (PROFILE, 4) in order and (CHAN, PAGE) in order
    assert order.index((PROFILE, 4)) < order.index((CHAN, PAGE))         # ACTIVE first, then PAGE
    kb.link_rx.clear()
    d = deck(kb)
    assert d['why'] is None and [t['id'] for t in d['tiles']] == ['b0', 'b1']
    # icon files are loaded only while the page can be seen (Home is shown here): looked at, they are drawn
    assert kb.link_get('dbg.deck_io')['icons']['loading'] == 2
    show_deck(kb)
    assert {t['icon'] for t in deck(kb)['tiles']} == {'glyph'}
    assert kb.link_get('dbg.deck_io')['icons']['loading'] == 0


def test_icon_cleanup_after_forget_and_gc(profiles):
    kb, _ = profiles
    for ic in (SHARED, STUDIO_ONLY, WORK_ONLY, STRAY):
        assert on_card(kb, icon_path(sha(ic).hex()))
    # FORGET of the other computer's profile: on_store_changed runs the clean-up
    assert kb.link_request(PROFILE, FORGET, {'host_id': WORK}, timeout_ms=10_000) == {}
    wait_gc(kb, 1)                                       # (in the background since the FORGET: wait for its end)
    assert on_card(kb, icon_path(sha(SHARED).hex())) and on_card(kb, icon_path(sha(STUDIO_ONLY).hex()))
    assert not on_card(kb, icon_path(sha(WORK_ONLY).hex())) and not on_card(kb, icon_path(sha(STRAY).hex()))
    assert not on_card(kb, f'/cache/icons/{sha(WORK_ONLY).hex()[:2]}') or \
        sha(WORK_ONLY).hex()[:2] in (sha(SHARED).hex()[:2], sha(STUDIO_ONLY).hex()[:2])
    assert deck(kb)['icons_removed'] == 2
    # a profile removed behind the firmware's back (its files deleted), then {"gc": true}
    STUDIO_DIR = f'/hosts/{STUDIO.hex()}'
    for name in ('deck.cbor', 'manifest.cbor'):
        kb.link_request(FILES, 7, {'path': f'{STUDIO_DIR}/{name}'}, timeout_ms=10_000)    # files DELETE
    assert kb.link_set('dbg.deck_act', {'gc': True}) == {}
    wait_gc(kb, 2)
    assert not on_card(kb, icon_path(sha(SHARED).hex())) and not on_card(kb, icon_path(sha(STUDIO_ONLY).hex()))
    assert deck(kb)['icons_removed'] == 4
    assert_healthy(kb)
