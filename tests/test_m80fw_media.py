"""media (channel 8) on the custom firmware in the emulator (docs/contracts/media/README.md "Acceptance tests",
firmware): the real m80fw binary with an SD image made for the module, the test acting as the computer.

* channel 8 is attached with the HELLO capability "media"; every STATE fixture is answered {} and shows in dbg.media
  as received; an ill-typed key is ERR 2 naming it and the previous state stays; the device's own rules (unknown
  form, cut texts, dropped source characters, the rate cap, ignored keys, `can`);
* a HELLO and 15 s without a frame each discard the state (dbg.media form absent, the widget gone);
* commands: a tap on next sends media_command_next_req's payload (seq aside); answered with media_command_refused_rsp
  -> the toast "Next failed: nothing playing"; no answer -> "Next failed: no reply" after 5 s; the play/pause glyph does
  not change before the next STATE; a fifth tap with four in flight sends nothing; with state_can.json a tap on next
  or previous sends nothing, shows no pressed look and no toast while play/pause still sends; under state_full.json a
  tap on previous answered not supported -> no toast, answered refused -> the toast;
* the card: a restart empties /cache/media/; with 70 files there and a new track, 48 remain, the current state's two
  among them.

The widget's look, its forms against the design's reference renders and its repaint budget: test_m80fw_media_widget.py.
Until home-fw merges, the widget is built alone with the seam's test hook SET dbg.home {"widget": "media"} (home
contract H1 stub), as the media contract says.
"""
import hashlib
import json
import os

import cbor2
import numpy as np
import pytest

from m80fw_util import ROOT, FW, requires_fw, Mass80, LinkError, m80link, hello, hold_lit, assert_healthy, CONTROL
from test_m80fw_files import make_sd, discard_sd, upload, list_all

pytestmark = requires_fw

CHAN = 8
STATE, COMMAND = 1, 2
UNUSED_METHOD = 0x7FFF   # no contract defines it: stays "unknown method" whatever the channel implements
PING = 2
FIX = os.path.join(ROOT, 'docs', 'contracts', 'media', 'fixtures')
with open(os.path.join(FIX, 'vectors.json')) as _f:
    VECTORS = {v['name']: v for v in json.load(_f)}

# The widget alone at 16, 132 (the home seam's test hook): its buttons (media-widget.md, the reference's row).
PANEL_X, PANEL_Y = 16, 132
BTN = {'previous': (68, 84), 'play_pause': (164, 120), 'next': (296, 84)}   # panel x, width
ROW_Y = {'full': 148, 'transport': 116}


def fixture(name):
    """A fixture's STATE payload as the wire carries it (hashes as bytes)."""
    with open(os.path.join(FIX, name)) as f:
        p = json.load(f)['payload']
    for k in ('cover', 'bg'):
        if k in p:
            p[k] = bytes.fromhex(p[k])
    return p


def vector_payload(name):
    return cbor2.loads(bytes.fromhex(VECTORS[name]['payload_hex']))


def state(k, payload):
    return k.link_request(CHAN, STATE, payload)


def dbg(k):
    return k.link_get('dbg.media')


def ui(k):
    return k.link_get('dbg.media_ui')


def show_widget(k, on_image=False, settle_ms=600):
    assert k.link_set('dbg.home', {'widget': 'media', 'on_image': on_image}) == {}
    k.run_ms(settle_ms)


def button_rect(name, form='full'):
    """(x0, y0, x1, y1) on screen, x1 / y1 excluded."""
    x, w = BTN[name]
    y = PANEL_Y + ROW_Y['transport' if form == 'transport' else 'full']
    return PANEL_X + x, y, PANEL_X + x + w, y + 56


def button_center(name, form='full'):
    x0, y0, x1, y1 = button_rect(name, form)
    return (x0 + x1) // 2, (y0 + y1) // 2


def m80i(words, w, h):
    """An image file (theme contract "Image files"), fmt 0: the header and the RGB565 plane."""
    return b'M80I' + w.to_bytes(2, 'little') + h.to_bytes(2, 'little') + bytes([0, 0, 0, 0]) + \
        np.asarray(words, dtype='<u2').tobytes()


def rgb565(rgb):
    r, g, b = rgb
    return ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)


def solid(w, h, rgb):
    return m80i(np.full((h, w), rgb565(rgb), dtype=np.uint32), w, h)


def media_requests(k):
    """COMMAND REQs the device has sent since the last call (frames taken off the host side of the link)."""
    k.link_poll()
    out = [f for f in k.link_rx if f['chan'] == CHAN and f['kind'] == m80link.REQ]
    for f in out:
        k.link_rx.remove(f)
    return out


def answer(k, req, payload=None, err=None):
    """The computer's answer to a COMMAND: RSP payload, or ERR err = (code, msg)."""
    if err:
        k.link_send(m80link.encode(CHAN, m80link.ERR, req['seq'], COMMAND, {'code': err[0], 'msg': err[1]}))
    else:
        k.link_send(m80link.encode(CHAN, m80link.RSP, req['seq'], COMMAND, payload))
    k.run_ms(300)


def toast(k):
    return k.link_get('dbg.settings').get('toast')


def tap_and_take(k, name, form='full'):
    k.tap(*button_center(name, form))
    k.run_ms(300)                                          # the link tick sends it (at most every 100 ms)
    return media_requests(k)


@pytest.fixture(scope='module')
def card(tmp_path_factory):
    stale = {f'/cache/media/{hashlib.sha256(bytes([i])).hexdigest()}': bytes([i]) * 10 for i in range(5)}
    img = make_sd(str(tmp_path_factory.mktemp('media-sd')), dict(stale, **{'/cache/media/notes.txt': b'x'}))
    yield img
    discard_sd(None, img)


@pytest.fixture(scope='module')
def kb(card):
    k = Mass80(FW, sdcard=card).boot()
    hello(k)
    hold_lit(k)
    k.run_ms(11_000)                                       # the dock hides (nothing else moves on screen)
    yield k
    k.m.sdcard.f.close()


# ------------------------------------------------------------------------------------------------ the channel
def test_media_channel_attached(kb):
    line = next(l for l in kb.lines if 'channels registered:' in l)
    assert 'media' in line
    with pytest.raises(LinkError) as e:
        kb.link_request(CHAN, UNUSED_METHOD)
    assert (e.value.code, e.value.msg) == (1, 'unknown method')   # an unregistered channel says 'unknown channel'
    assert 'media' in hello(kb)['caps']                            # channel.md: HELLO capability "media"
    with pytest.raises(LinkError) as e:                            # COMMAND goes the other way
        kb.link_request(CHAN, COMMAND, {'cmd': 'next'})
    assert e.value.code == 1
    assert_healthy(kb)


def test_restart_emptied_the_cache(kb):
    """Five files and a text file were in the card's /cache/media/ before the start: all gone, the folder kept."""
    assert dbg(kb)['cache_files'] == 0
    entries, _ = list_all(kb, '/cache/media')
    assert entries == []
    assert any('/cache/media emptied at start: 6 files deleted' in l for l in kb.lines)


def test_every_fixture_state_is_applied(kb):
    hello(kb)
    expect = {
        'state_full.json': dict(form='full', shown='no_artwork', track=7, playing=True, can=None, title='Weightless',
                                artist='Marconi Union', source='MUSIC', app=None, dur_ms=480000, rate=1000),
        'state_paused.json': dict(form='full', shown='no_artwork', playing=False, rate=0, elapsed_ms=95500),
        'state_no_artwork.json': dict(form='no_artwork', shown='no_artwork', track=8, title='Night radio – live',
                                      artist='Radio Café', source='CHROME', app=None, dur_ms=None, elapsed_ms=None),
        'state_transport.json': dict(form='transport', shown='transport', track=9, app='Spotify', title=None,
                                     playing=None, can=None),
        'state_transport_bare.json': dict(form='transport', track=10, app=None),
        'state_absent.json': dict(form='absent', shown='absent', track=0, playing=None, can=None),
        'state_longest.json': dict(form='full', track=4294967295, rate=8000, title='T' * 128, artist='é' * 64,
                                   source='S' * 24, app=None),
        'state_can.json': dict(form='no_artwork', can=['play_pause']),
        'state_can_empty.json': dict(form='transport', can=[], app='Spotify'),
    }
    states = dbg(kb)['states']
    for name, want in expect.items():
        assert state(kb, fixture(name)) == {}, name
        d = dbg(kb)
        assert {key: d[key] for key in want} == want, name
        states += 1
        assert d['states'] == states
    assert_healthy(kb)


def test_device_rules_over_the_link(kb):
    hello(kb)
    assert state(kb, fixture('state_transport.json')) == {}
    before = dbg(kb)
    for key, bad in (('form', 1), ('track', 'x'), ('playing', 1), ('can', 7), ('can', ['next', 3]), ('title', 5),
                     ('source', b'AB'), ('dur_ms', -1), ('rate', 'fast'), ('cover', b'\x01' * 31)):
        p = dict(fixture('state_full.json'), **{key: bad})
        with pytest.raises(LinkError) as e:
            state(kb, p)
        assert (e.value.code, e.value.msg) == (2, key)
        assert dbg(kb) == before                           # the previous state stays
    # the device's own rules: an unknown form is absent; a 130-byte title is cut to 128 at a character boundary; a
    # source's other characters are dropped; rate 9000 is 8000; cover in no_artwork ignored
    assert state(kb, {'form': 'hologram', 'track': 3, 'title': 'x'}) == {}
    assert (dbg(kb)['form'], dbg(kb)['title']) == ('absent', None)
    assert state(kb, dict(fixture('state_no_artwork.json'), title='T' * 127 + 'éZ', source='CAFÉ fm 24/7',
                          dur_ms=1000, rate=9000, cover=b'\x05' * 32)) == {}
    d = dbg(kb)
    assert (d['title'], d['source'], d['rate'], d['cover'], d['cover_ok']) == ('T' * 127, 'CAF  247', 8000, None, False)
    # can absent -> null (all three); [] -> none; ["next", "rewind"] -> next; ["next", "previous", "next"] -> both
    for can, want in ((None, None), ([], []), (['next', 'rewind'], ['next']),
                      (['next', 'previous', 'next'], ['previous', 'next'])):
        p = fixture('state_transport.json')
        if can is not None:
            p['can'] = can
        assert state(kb, p) == {}
        assert dbg(kb)['can'] == want
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ discarding
def test_hello_discards_the_state(kb):
    hello(kb)
    assert state(kb, fixture('state_transport.json')) == {}
    show_widget(kb)
    assert ui(kb)['built'] and ui(kb)['shown'] == 'transport'
    hello(kb)                                              # a new session (or another computer)
    kb.run_ms(600)
    assert dbg(kb)['form'] == 'absent'
    assert not ui(kb)['built']                             # height 0: no panel
    assert state(kb, fixture('state_transport.json')) == {}
    kb.run_ms(600)
    assert ui(kb)['built']


def test_link_silence_discards_the_state(kb):
    hello(kb)
    assert state(kb, fixture('state_no_artwork.json')) == {}
    show_widget(kb)
    assert ui(kb)['built']
    kb.run_ms(14_000)                                      # 14 s without a frame: still there
    assert dbg(kb)['form'] == 'no_artwork'
    kb.run_ms(2_000)                                       # past 15 s (that GET was a frame: 2 s since)
    kb.run_ms(14_000)
    assert dbg(kb)['form'] == 'absent'
    assert not ui(kb)['built']
    hello(kb)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ commands
def test_tap_sends_the_command_and_answers_toast(kb):
    hello(kb)
    media_requests(kb)
    assert state(kb, fixture('state_full.json')) == {}     # (shown no_artwork here: the same buttons)
    show_widget(kb)
    commands = dbg(kb)['commands']
    # next: media_command_next_req's payload (seq aside), answered refused -> "Next failed: nothing playing"
    reqs = tap_and_take(kb, 'next')
    assert len(reqs) == 1 and reqs[0]['method'] == COMMAND
    want = VECTORS['media_command_next_req']
    assert reqs[0]['payload'] == vector_payload('media_command_next_req')
    assert m80link.encode(CHAN, m80link.REQ, want['seq'], COMMAND, reqs[0]['payload']).hex() == want['wire_hex']
    assert dbg(kb)['commands'] == commands + 1
    answer(kb, reqs[0], vector_payload('media_command_refused_rsp'))
    assert toast(kb) == 'Next failed: nothing playing'
    # play/pause: sent; the glyph does not change before the next STATE (answered ok: nothing)
    assert ui(kb)['pp'] == 'pause'
    reqs = tap_and_take(kb, 'play_pause')
    assert [r['payload'] for r in reqs] == [{'cmd': 'play_pause'}]
    answer(kb, reqs[0], vector_payload('media_command_ok_rsp'))
    kb.run_ms(1000)
    assert ui(kb)['pp'] == 'pause'
    assert state(kb, dict(fixture('state_full.json'), playing=False)) == {}
    kb.run_ms(400)
    assert ui(kb)['pp'] == 'play'
    # an ERR answer: "<Label> failed: not accepted" (the label by the glyph tapped: play)
    reqs = tap_and_take(kb, 'play_pause')
    answer(kb, reqs[0], err=(2, 'cmd'))
    assert toast(kb) == 'Play failed: not accepted'
    assert_healthy(kb)


def test_no_answer_is_no_reply_after_5_s(kb):
    hello(kb)
    media_requests(kb)
    assert state(kb, fixture('state_full.json')) == {}
    show_widget(kb)
    kb.run_ms(6000)                                        # the earlier toasts are gone
    kb.link_request(CONTROL, PING, {})
    reqs = tap_and_take(kb, 'next')
    assert len(reqs) == 1
    t0 = kb.ms
    kb.run_ms(4000)
    assert toast(kb) != 'Next failed: no reply'
    while toast(kb) != 'Next failed: no reply':
        assert kb.ms < t0 + 6000, 'no "no reply" toast'
        kb.run_ms(200)
    assert kb.ms - t0 >= 4600                              # (the tap was sent within 300 ms before t0)
    assert media_requests(kb) == []                        # never retried
    assert_healthy(kb)


def test_fifth_tap_with_four_in_flight_sends_nothing(kb):
    hello(kb)
    media_requests(kb)
    assert state(kb, fixture('state_full.json')) == {}
    show_widget(kb)
    sent = []
    for _ in range(5):
        sent += tap_and_take(kb, 'next')
    assert len(sent) == 4
    assert ui(kb)['inflight'] == 4
    for r in sent:
        answer(kb, r, {'ok': True})
    assert ui(kb)['inflight'] == 0
    again = tap_and_take(kb, 'next')                       # free again
    assert len(again) == 1
    answer(kb, again[0], {'ok': True})
    assert_healthy(kb)


def test_disabled_buttons_send_nothing(kb):
    from test_m80fw_theme_seam import Flushes
    hello(kb)
    kb.run_ms(5500)                                        # no toast up
    kb.link_request(CONTROL, PING, {})
    media_requests(kb)
    assert state(kb, fixture('state_can.json')) == {}      # play/pause only
    show_widget(kb)
    assert dbg(kb)['can'] == ['play_pause'] and ui(kb)['enabled'] == ['play_pause']
    commands = dbg(kb)['commands']
    for name in ('next', 'previous'):
        x0, y0, x1, y1 = button_rect(name)
        with Flushes(kb) as fl:
            kb.touch_down(*button_center(name)).run_ms(400)
            assert ui(kb)['pressed'] == -1                 # no pressed look ...
            kb.touch_up().run_ms(300)
        hit = [r for r in fl.rects if r[1] < x1 and r[1] + r[3] > x0 and r[2] < y1 and r[2] + r[4] > y0]
        assert hit == [], f'{name}: flushed while held: {hit}'   # ... nothing repainted there
        assert media_requests(kb) == []
        assert dbg(kb)['commands'] == commands
        assert toast(kb) is None
    reqs = tap_and_take(kb, 'play_pause')                  # play/pause still sends
    assert [r['payload'] for r in reqs] == [{'cmd': 'play_pause'}]
    answer(kb, reqs[0], {'ok': True})
    # the transport-only form with nothing offered: no button is a target
    assert state(kb, fixture('state_can_empty.json')) == {}
    kb.run_ms(600)
    assert ui(kb)['enabled'] == [] and ui(kb)['shown'] == 'transport'
    for name in BTN:
        assert tap_and_take(kb, name, 'transport') == []
    assert dbg(kb)['commands'] == commands + 1
    assert toast(kb) is None
    assert_healthy(kb)


def test_not_supported_answer_shows_no_toast(kb):
    hello(kb)
    kb.run_ms(5500)
    kb.link_request(CONTROL, PING, {})
    media_requests(kb)
    assert state(kb, fixture('state_full.json')) == {}
    show_widget(kb)
    reqs = tap_and_take(kb, 'previous')
    assert [r['payload'] for r in reqs] == [vector_payload('media_command_previous_req')]
    answer(kb, reqs[0], vector_payload('media_command_not_supported_rsp'))   # a press that crossed the STATE
    kb.run_ms(500)
    assert toast(kb) is None
    reqs = tap_and_take(kb, 'previous')
    answer(kb, reqs[0], vector_payload('media_command_refused_rsp'))
    assert toast(kb) == 'Previous failed: nothing playing'
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ the cache
def test_seventy_files_and_a_new_track_leave_48(kb):
    """70 files in /cache/media/ (the current state's two among them), a STATE with a new track: 48 remain."""
    hello(kb)
    full = fixture('state_full.json')
    cover, bg = full['cover'].hex(), full['bg'].hex()
    names = [hashlib.sha256(b'media trim %d' % i).hexdigest() for i in range(68)]
    for n in names[:30]:
        assert upload(kb, f'/cache/media/{n}', b'x' * 16) == {}
    assert upload(kb, f'/cache/media/{cover}', solid(84, 84, (200, 30, 30))) == {}
    assert upload(kb, f'/cache/media/{bg}', solid(480, 480, (20, 20, 60))) == {}
    for n in names[30:]:
        assert upload(kb, f'/cache/media/{n}', b'x' * 16) == {}
    assert dbg(kb)['cache_files'] == 70
    assert state(kb, dict(full, track=4242)) == {}
    kb.run_ms(500)                                         # the clean-up runs at the tick after the answer
    entries, _ = list_all(kb, '/cache/media')
    left = {e['name'] for e in entries}
    assert len(left) == 48 and dbg(kb)['cache_files'] == 48
    assert {cover, bg} <= left
    d = dbg(kb)
    assert (d['shown'], d['cover_ok'], d['bg_ok']) == ('full', True, True)
    # the same track again: nothing deleted, whatever the count
    for n in names[:20]:
        assert upload(kb, f'/cache/media/{n}', b'y' * 16) == {}
    assert state(kb, dict(full, track=4242)) == {}
    kb.run_ms(500)
    assert dbg(kb)['cache_files'] > 64
    assert_healthy(kb)
