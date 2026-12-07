"""sound (channel 9) on the custom firmware in the emulator (docs/contracts/sound/README.md "Acceptance tests",
firmware): the real m80fw binary, the test acting as the computer, with home-fw's corner seam (H3) in place, so the
entry point and the panel are tested on Home itself:

* channel 9 is attached with the HELLO capability "sound"; every STATE of present.json is answered {} and shows in
  dbg.sound as present.json says; each ill-typed key is ERR 2 naming it and the previous state stays
  (sound_state_err_on byte for byte); vol 150 -> 100, a 70-byte name cut to 64 at a character boundary, unknown keys
  ignored, `on` false hides everything; a SET_* sent to the device is ERR 1;
* a HELLO and 15 s without a frame each hide the entry point and close the panel; `on` false closes it;
* the entry point: the target at 392, 10 (72 x 56) in both layouts, volu / volx, the microphone glyph only while in
  use; a tap opens the panel (16, 132, 200 high, Home in its widgets layout, one full repaint) and a second tap closes
  it; a press outside closes it and the pager does not move; 6 s without a touch closes it;
* the requests: a drag from 50 to 80 sends SET_VOLUME at most every 100 ms, the last carrying 80, and the thumb never
  shows a value the finger did not choose while the finger is down (a STATE of 60 injected mid-drag); answered with
  sound_set_volume_quantised_rsp the thumb lands on 38; no answer -> after 1 s the thumb returns and the toast reads
  "Volume failed: no reply"; a mute tap changes nothing before the answer and volx after sound_set_mute_rsp;
  sound_set_mute_refused_rsp -> "Mute failed: no mute control"; the microphone's pill;
* the level bar: a STATE with another vol on the Stats page shows it with the new value for 2 s; with the panel open,
  `hud` absent, the first STATE of a session, on the ambient clock or with the display off none; dimmed it shows; a
  toast of sound's own replaces it; one box with the toast (settings-device's sd_toast_dismiss /
  sd_toast_set_show_hook): another component's toast (media's) replaces it in place and it does not come back, and a
  level bar replaces a shown toast, which does not come back either;
* safe mode: nothing of this component runs.

The looks against the design's references, the goldens, the token audit and the repaint budget:
test_m80fw_sound_look.py. The glyph generator: test_m80fw_sound_icons.py. M80_SOUND_SHOTS=<dir> also writes the box's
frames of the toast tests as 960 x 960 PNGs there.
"""
import json
import os

import cbor2
import numpy as np
import pytest

from m80fw_util import ROOT, FW, requires_fw, Mass80, boot, hello, hold_lit, assert_healthy, theme_colors, LinkError, \
    m80link

pytestmark = requires_fw

CHAN = 9
STATE, SET_VOLUME, SET_MUTE, SET_MIC_MUTE = 1, 2, 3, 4
UNUSED_METHOD = 0x7FFF   # no contract defines it: stays "unknown method" whatever the channel implements
POWER, POLICY_SET, OVERRIDE = 6, 2, 5
FIX = os.path.join(ROOT, 'docs', 'contracts', 'sound', 'fixtures')
with open(os.path.join(FIX, 'vectors.json')) as _f:
    VECTORS = {v['name']: v for v in json.load(_f)}
with open(os.path.join(FIX, 'present.json')) as _f:
    PRESENT = json.load(_f)['cases']

TARGET = (392 + 36, 10 + 28)                    # the corner target's middle (home_corner.h)
BAND_X, BAND_W, BAND_Y = 100, 348, 216           # the slider band (screen), its middle line
MUTE_BTN = (16 + 16 + 28, 132 + 56 + 28)         # the output's mute button's middle
PILL = (16 + 16 + 328 + 44, 132 + 128 + 36)      # the microphone pill's touch box middle
G = theme_colors('graphite')


def vec(name):
    return cbor2.loads(bytes.fromhex(VECTORS[name]['payload_hex']))


FULL = vec('sound_state_full_req')


def state(kb, payload, settle=300):
    r = kb.link_request(CHAN, STATE, payload)
    kb.run_ms(settle)
    return r


def dbg(kb):
    return kb.link_get('dbg.sound')


def home(kb):
    return kb.link_get('dbg.home')


def toast(kb):
    return kb.link_get('dbg.settings').get('toast')


def sound_requests(kb):
    """SET_* REQs the device has sent since the last call (frames taken off the host side of the link)."""
    kb.link_poll()
    out = [f for f in kb.link_rx if f['chan'] == CHAN and f['kind'] == m80link.REQ]
    for f in out:
        kb.link_rx.remove(f)
    return out


def answer(kb, req, payload=None, err=None, settle=300):
    """The computer's answer to a SET_*: RSP payload, or ERR err = (code, msg)."""
    if err:
        kb.link_send(m80link.encode(CHAN, m80link.ERR, req['seq'], req['method'], {'code': err[0], 'msg': err[1]}))
    else:
        kb.link_send(m80link.encode(CHAN, m80link.RSP, req['seq'], req['method'], payload))
    kb.run_ms(settle)


def band_x(v):
    """A screen x on the band where the finger chooses v."""
    return BAND_X + round(v * BAND_W / 100)


def finger_value(x):
    """round((x - 100) / 348 x 100), halves up, 0-100 (README "Requests from the keyboard")."""
    bx = x - BAND_X
    return 0 if bx <= 0 else 100 if bx >= BAND_W else (bx * 200 + BAND_W) // (2 * BAND_W)


def open_panel(kb):
    if not home(kb)['corner']['panel']:
        kb.tap(*TARGET)
        kb.run_ms(400)
    d = home(kb)
    assert d['corner']['panel'], (d, kb.link_get('dbg.screen'), kb.link_get('dbg.power'), dbg(kb))
    return d


def close_panel(kb):
    if home(kb)['corner']['panel']:
        kb.tap(*TARGET)
        kb.run_ms(400)
    assert not home(kb)['corner']['panel']


def fresh_session(kb, payload=FULL):
    """A new HELLO (the state discarded, the panel closed), Home up, then this STATE."""
    hello(kb)
    hold_lit(kb)
    kb.link_set('dbg.screen', 'home')
    kb.run_ms(400)
    sound_requests(kb)
    if payload is not None:
        assert state(kb, payload) == {}


def ink_box(img, box, rgb, tol=10):
    """The bounding box (screen, inclusive) of the pixels of colour rgb inside box, or None."""
    a = np.asarray(img.crop(box).convert('RGB'), dtype=np.int16)
    m = (np.abs(a - np.array(rgb, dtype=np.int16)).max(axis=2) <= tol)
    ys, xs = np.nonzero(m)
    if not len(xs):
        return None
    return box[0] + xs.min(), box[1] + ys.min(), box[0] + xs.max(), box[1] + ys.max()


def count(img, box, rgb, tol=2):
    """How many pixels inside box are of colour rgb."""
    a = np.asarray(img.crop(box).convert('RGB'), dtype=np.int16)
    return int((np.abs(a - np.array(rgb, dtype=np.int16)).max(axis=2) <= tol).sum())


@pytest.fixture(scope='module')
def kb():
    k = boot()
    hello(k)
    hold_lit(k)
    k.run_ms(500)
    yield k


# ------------------------------------------------------------------------------------------------ the channel
def test_channel_attached_with_the_capability(kb):
    line = next(l for l in kb.lines if 'channels registered:' in l)
    assert 'sound' in line
    assert 'sound' in hello(kb)['caps']                          # channel.md: HELLO capability "sound"
    assert any('sound: channel 9 ready' in l for l in kb.lines)
    with pytest.raises(LinkError) as e:
        kb.link_request(CHAN, UNUSED_METHOD)
    assert (e.value.code, e.value.msg) == (1, 'unknown method')
    for method, payload in ((SET_VOLUME, {'vol': 35}), (SET_MUTE, {'muted': True}), (SET_MIC_MUTE, {'muted': True})):
        with pytest.raises(LinkError) as e:                       # the device's own requests, sent to it: ERR 1
            kb.link_request(CHAN, method, payload)
        assert (e.value.code, e.value.msg) == (1, 'unknown method')
    assert_healthy(kb)


def test_dbg_sound_has_the_contract_shape(kb):
    fresh_session(kb, None)
    d = dbg(kb)
    assert set(d) == {'on', 'hud', 'name', 'vol', 'muted', 'mic', 'mic_muted', 'mic_use', 'thumb', 'pending', 'entry',
                      'mic_glyph', 'panel', 'row', 'level_bar', 'states', 'requests'}
    assert (d['on'], d['entry'], d['name'], d['vol']) == (False, 'hidden', None, None)
    assert (d['panel'], d['pending'], d['row'], d['level_bar']) == (False, [], None, None)
    assert home(kb)['corner'] == {'id': 'sound_entry', 'visible': False, 'panel': False}


def test_every_state_is_answered_and_shown(kb):
    """present.json: each STATE as drawn with nothing pending (the entry glyphs and the panel's values)."""
    fresh_session(kb, None)
    n0 = dbg(kb)['states']
    for i, c in enumerate(PRESENT):
        assert state(kb, c['state'], settle=150) == {}, c
        d = dbg(kb)
        s = c['shown']
        assert d['states'] == n0 + i + 1
        if s['entry'] == 'hidden':
            assert (d['on'], d['entry'], d['mic_glyph']) == (False, 'hidden', None), (c, d)
            continue
        p = c['state']
        assert (d['on'], d['entry'], d['mic_glyph']) == (True, s['entry']['speaker'], s['entry']['mic']), (c, d)
        assert d['name'] == p.get('name') and d['vol'] == p.get('vol') and d['muted'] == p.get('muted'), (c, d)
        assert d['mic'] == bool(p.get('mic')) and d['hud'] == bool(p.get('hud')), (c, d)
        if p.get('mic'):
            assert (d['mic_muted'], d['mic_use']) == (p.get('mic_muted'), p.get('mic_use')), (c, d)
        else:
            assert (d['mic_muted'], d['mic_use']) == (None, None), (c, d)
        assert d['thumb'] == p.get('vol')
    assert_healthy(kb)


def test_every_state_vector_gets_its_response_frame(kb):
    """Each STATE request vector, at its own seq, gets sound_state_rsp's payload at that seq, byte for byte."""
    fresh_session(kb, None)
    rsp = VECTORS['sound_state_rsp']
    for name, v in VECTORS.items():
        if not (name.startswith('sound_state_') and name.endswith('_req')):
            continue
        f = kb.link_call(CHAN, STATE, raw_payload=bytes.fromhex(v['payload_hex']), seq=v['seq'])
        got = m80link.encode(CHAN, f['kind'], f['seq'], STATE, f['payload'])
        want = m80link.encode(CHAN, m80link.RSP, v['seq'], STATE, cbor2.loads(bytes.fromhex(rsp['payload_hex'])))
        assert got == want, name
    assert bytes.fromhex(VECTORS['sound_state_rsp']['wire_hex']) == m80link.encode(
        CHAN, m80link.RSP, VECTORS['sound_state_full_req']['seq'], STATE, {})
    assert_healthy(kb)


BAD = [('on', {'on': 1}), ('on', {'vol': 3}), ('hud', {'on': True, 'hud': 'y'}), ('name', {'on': True, 'name': 3}),
       ('vol', {'on': True, 'vol': True}), ('vol', {'on': True, 'vol': -5}), ('vol', {'on': True, 'vol': 'x'}),
       ('muted', {'on': True, 'muted': 0}), ('mic', {'on': True, 'mic': 'no'}),
       ('mic_muted', {'on': True, 'mic': True, 'mic_muted': None}), ('mic_use', {'on': True, 'mic_use': 1})]


def test_ill_typed_keys_are_err_2_and_the_state_stays(kb):
    fresh_session(kb)
    before = dbg(kb)
    for key, p in BAD:
        with pytest.raises(LinkError) as e:
            kb.link_request(CHAN, STATE, p)
        assert (e.value.code, e.value.msg) == (2, key), p
    # a name that is not UTF-8 (raw CBOR: {"on": true, "name": <text c3 28>})
    raw = bytes([0xA2, 0x62]) + b'on' + bytes([0xF5, 0x64]) + b'name' + bytes([0x62, 0xC3, 0x28])
    with pytest.raises(LinkError) as e:
        kb.link_request(CHAN, STATE, raw_payload=raw)
    assert (e.value.code, e.value.msg) == (2, 'name')
    assert dbg(kb) == before                                     # the previous state stays (nothing counted either)
    # the contract's frame: sound_state_err_on, at its seq
    want = VECTORS['sound_state_err_on']
    f = kb.link_call(CHAN, STATE, {'on': 1}, seq=want['seq'])
    assert m80link.encode(CHAN, f['kind'], f['seq'], STATE, f['payload']).hex() == want['wire_hex']
    assert_healthy(kb)


def test_device_rules(kb):
    fresh_session(kb)
    assert state(kb, {'on': True, 'vol': 150, 'output_id': 'later', 'devices': [1, 2]}) == {}   # unknown keys ignored
    d = dbg(kb)
    assert (d['vol'], d['thumb'], d['name'], d['muted'], d['mic']) == (100, 100, None, None, False)
    assert state(kb, {'on': True, 'name': 'A' * 70}) == {}
    assert dbg(kb)['name'] == 'A' * 64
    assert state(kb, {'on': True, 'name': 'x' + 'é' * 40}) == {}       # 81 bytes: cut at a character boundary
    assert dbg(kb)['name'] == 'x' + 'é' * 31                          # 63 bytes
    assert state(kb, {'on': True, 'mic': False, 'mic_muted': True, 'mic_use': True}) == {}
    d = dbg(kb)
    assert (d['mic'], d['mic_muted'], d['mic_use'], d['mic_glyph']) == (False, None, None, None)
    assert state(kb, {'on': False, 'vol': 40, 'hud': 7}) == {}           # every other key ignored
    d = dbg(kb)
    assert (d['on'], d['entry'], d['vol'], d['hud']) == (False, 'hidden', None, False)
    assert not home(kb)['corner']['visible']
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ the session
def test_a_hello_hides_the_entry_point_and_closes_the_panel(kb):
    fresh_session(kb)
    assert home(kb)['corner']['visible']
    open_panel(kb)
    assert dbg(kb)['panel']
    hello(kb)
    hold_lit(kb)
    kb.run_ms(400)
    d, h = dbg(kb), home(kb)
    assert (d['on'], d['entry'], d['panel']) == (False, 'hidden', False)
    assert h['corner'] == {'id': 'sound_entry', 'visible': False, 'panel': False}
    # a HELLO and a STATE at once (within one refresh): the panel closes all the same
    assert state(kb, FULL) == {}
    open_panel(kb)
    hello(kb)
    kb.link_request(CHAN, STATE, FULL)
    kb.run_ms(600)
    h = home(kb)
    assert h['corner']['visible'] and not h['corner']['panel'], h
    assert_healthy(kb)


def test_15_s_without_a_frame_hides_the_entry_point(kb):
    fresh_session(kb)
    open_panel(kb)
    kb.run_ms(15_500)                                            # no frame: the link is lost
    d = dbg(kb)                                                  # (this GET links again)
    assert (d['on'], d['entry'], d['panel']) == (False, 'hidden', False), d
    assert not home(kb)['corner']['visible']
    fresh_session(kb)
    assert home(kb)['corner']['visible']
    assert_healthy(kb)


def test_on_false_closes_the_panel(kb):
    fresh_session(kb)
    open_panel(kb)
    assert state(kb, {'on': False}, settle=600) == {}
    assert home(kb)['corner'] == {'id': 'sound_entry', 'visible': False, 'panel': False}
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ the entry point
def test_the_entry_point_on_home(kb):
    fresh_session(kb, dict(FULL, mic_use=True))
    h = home(kb)
    assert h['corner'] == {'id': 'sound_entry', 'visible': True, 'panel': False} and h['state'] == 'idle'
    img = kb.image()
    spk = ink_box(img, (384, 0, 480, 80), G['text-2'])
    assert spk and 428 <= spk[0] and spk[2] <= 455 and 24 <= spk[1] and spk[3] <= 51, spk     # volu, 28 px at 428, 24
    mic = ink_box(img, (384, 0, 480, 80), G['warn'])
    assert mic and 392 <= mic[0] and mic[2] <= 411 and 28 <= mic[1] and mic[3] <= 47, mic     # mic, 20 px at 392, 28
    assert all(img.getpixel((x, y))[:3] == G['bg'] for x in range(384, 480, 3) for y in range(0, 16, 3))
    # muted: volx in muted; the microphone not in use: no microphone glyph
    assert state(kb, dict(FULL, muted=True)) == {}
    img = kb.image()
    assert ink_box(img, (384, 0, 480, 80), G['text-2']) is None
    assert ink_box(img, (420, 16, 464, 60), G['muted'])
    assert ink_box(img, (384, 16, 416, 60), G['warn']) is None and ink_box(img, (384, 16, 416, 60), G['muted']) is None
    assert dbg(kb)['entry'] == 'volx'
    # in use and muted: micoff in muted
    assert state(kb, dict(FULL, mic_use=True, mic_muted=True)) == {}
    assert ink_box(kb.image(), (388, 24, 416, 52), G['muted']) and dbg(kb)['mic_glyph'] == 'micoff'
    # in use unknown: no glyph
    assert state(kb, vec('sound_state_use_unknown_req')) == {}
    assert dbg(kb)['mic_glyph'] is None
    assert ink_box(kb.image(), (384, 16, 416, 60), G['warn']) is None
    # the same place in the widgets layout, on its filled open box while the panel is open
    fresh_session(kb, dict(FULL, mic_use=True))
    open_panel(kb)
    img = kb.image()
    assert home(kb)['state'] == 'widgets'
    box = ink_box(img, (418, 14, 466, 62), G['surface-2'])
    assert box and box[0] <= 421 and box[2] >= 462 and box[1] <= 17 and box[3] >= 58, box
    assert ink_box(img, (384, 0, 480, 80), G['warn'])
    assert count(img, (420, 16, 464, 60), G['surface-2']) > 1000            # (44 x 44 less the corners and the glyph)
    close_panel(kb)
    assert count(kb.image(), (420, 16, 464, 60), G['surface-2']) < 40        # (the glyph's edge only)
    assert_healthy(kb)


def test_the_pressed_entry_point(kb):
    """While a finger is on the target: the box in raise, the speaker in text; the microphone glyph unchanged."""
    fresh_session(kb, dict(FULL, mic_use=True))
    kb.touch_down(*TARGET)
    try:
        kb.run_ms(150)
        img = kb.image()
        box = ink_box(img, (418, 14, 466, 62), G['raise'], tol=2)
        assert box and box[0] <= 421 and box[2] >= 462, box
        assert count(img, (420, 16, 464, 60), G['raise']) > 1000
        assert count(img, (424, 20, 460, 56), G['text']) > 40 and count(img, (424, 20, 460, 56), G['text-2']) < 5
        assert ink_box(img, (388, 24, 416, 52), G['warn'])
    finally:
        kb.touch_up()
    kb.run_ms(400)
    assert home(kb)['corner']['panel']                           # (released inside: the tap opens the panel)
    close_panel(kb)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ the panel
def test_a_tap_opens_and_closes_the_panel(kb):
    fresh_session(kb)
    h0 = home(kb)
    kb.tap(*TARGET)
    kb.run_ms(400)
    h = home(kb)
    assert h['corner']['panel'] and h['state'] == 'widgets' and h['repaints'] == h0['repaints'] + 1
    d = dbg(kb)
    assert d['panel'] and d['row'] is None
    img = kb.image()
    assert img.getpixel((240, 140))[:3] == G['surface']           # the body from y 132 ...
    assert img.getpixel((240, 329))[:3] == G['surface']
    assert img.getpixel((240, 336))[:3] == G['bg']                 # ... 200 high
    assert img.getpixel((240, 260))[:3] == G['line']               # the hairline above the microphone row
    kb.tap(*TARGET)
    kb.run_ms(400)
    h = home(kb)
    assert not h['corner']['panel'] and h['state'] == 'idle' and h['repaints'] == h0['repaints'] + 2
    assert not dbg(kb)['panel']
    # a press outside closes it and is not delivered (the pager does not move)
    open_panel(kb)
    kb.swipe(400, 420, 80, 420, ms=300)
    kb.run_ms(400)
    assert not home(kb)['corner']['panel'] and kb.link_get('dbg.screen') == 'home'
    assert_healthy(kb)


def test_six_seconds_without_a_touch_close_the_panel(kb):
    fresh_session(kb)
    open_panel(kb)
    kb.run_ms(4000)
    kb.tap(*MUTE_BTN)                                            # a touch on the panel restarts the timer
    kb.run_ms(300)
    for r in sound_requests(kb):
        answer(kb, r, {'ok': True, 'muted': True}, settle=50)
    kb.run_ms(4000)
    assert home(kb)['corner']['panel']                           # 4.3 s after the touch
    kb.run_ms(2200)
    assert not home(kb)['corner']['panel']
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ the requests
def test_a_drag_from_50_to_80(kb):
    """At most one SET_VOLUME every 100 ms, the last carrying 80; the thumb shows only values the finger chose while
    it is down, also when a STATE of 60 arrives mid-drag; the answers do not move it either."""
    fresh_session(kb)
    open_panel(kb)
    chose, sent, thumbs = {50}, [], []
    kb.touch_down(band_x(50), BAND_Y)
    t0 = kb.ms
    kb.run_ms(20)
    steps = 40
    for i in range(1, steps + 1):
        x = band_x(50) + (band_x(80) - band_x(50)) * i // steps
        chose.add(finger_value(x))
        kb.touch_down(x, BAND_Y)
        kb.run_ms(25)
        for r in sound_requests(kb):
            assert r['method'] == SET_VOLUME
            sent.append((kb.ms, r['payload']['vol']))
            answer(kb, r, {'ok': True, 'vol': r['payload']['vol'], 'muted': False}, settle=0)
        if i == steps // 2:
            kb.link_request(CHAN, STATE, dict(FULL, vol=60))     # the computer reports 60 mid-drag
        if i % 4 == 0:
            thumbs.append(dbg(kb)['thumb'])
    kb.run_ms(100)                                               # the finger rests on 80 (the touch: every 30 ms)
    for r in sound_requests(kb):
        sent.append((kb.ms, r['payload']['vol']))
        answer(kb, r, {'ok': True, 'vol': r['payload']['vol'], 'muted': False}, settle=0)
    thumbs.append(dbg(kb)['thumb'])
    t_up = kb.ms
    kb.touch_up()
    kb.run_ms(30)
    for _ in range(10):
        kb.run_ms(100)
        for r in sound_requests(kb):
            sent.append((kb.ms, r['payload']['vol']))
            answer(kb, r, {'ok': True, 'vol': r['payload']['vol'], 'muted': False}, settle=0)
    drag_ms = t_up - t0
    assert all(t in chose for t in thumbs), (thumbs, sorted(chose))
    assert 2 <= len(sent) <= 1 + drag_ms // 100 + 1, (len(sent), drag_ms)
    gaps = [b[0] - a[0] for a, b in zip(sent, sent[1:])]
    assert all(g >= 75 for g in gaps), gaps                      # (seen when a poll finds them: at least a tick apart)
    assert sent[-1][1] == 80, sent
    d = dbg(kb)
    assert (d['thumb'], d['vol'], d['pending']) == (80, 80, [])
    assert toast(kb) is None
    assert_healthy(kb)


def test_the_quantised_answer_places_the_thumb(kb):
    fresh_session(kb)
    open_panel(kb)
    kb.tap(band_x(37), BAND_Y)
    kb.run_ms(200)
    reqs = sound_requests(kb)
    assert [r['payload'] for r in reqs] == [vec('sound_set_volume_quantised_req')]
    assert dbg(kb)['thumb'] == 37
    answer(kb, reqs[0], vec('sound_set_volume_quantised_rsp'))
    d = dbg(kb)
    assert (d['thumb'], d['vol'], d['muted']) == (38, 38, False)
    assert_healthy(kb)


def test_no_answer_returns_the_thumb_after_1_s_with_the_toast(kb):
    fresh_session(kb)
    open_panel(kb)
    kb.tap(band_x(20), BAND_Y)
    kb.run_ms(150)
    reqs = sound_requests(kb)
    assert [r['payload'] for r in reqs] == [{'vol': 20}]
    t_sent = kb.ms
    kb.run_ms(600)
    assert dbg(kb)['thumb'] == 20 and toast(kb) is None
    kb.run_ms(max(1, 1150 - (kb.ms - t_sent)))
    d = dbg(kb)
    assert (d['thumb'], d['pending']) == (50, []), d
    assert toast(kb) == 'Volume failed: no reply'
    answer(kb, reqs[0], {'ok': True, 'vol': 20, 'muted': False})  # after its 1 s: ignored
    assert dbg(kb)['thumb'] == 50
    assert not sound_requests(kb)                                # never retried
    assert_healthy(kb)


def test_the_mute_button(kb):
    fresh_session(kb)
    open_panel(kb)
    kb.tap(*MUTE_BTN)
    kb.run_ms(200)
    reqs = sound_requests(kb)
    assert [(r['method'], r['payload']) for r in reqs] == [(SET_MUTE, vec('sound_set_mute_req'))]
    d = dbg(kb)
    assert (d['muted'], d['entry'], d['pending']) == (False, 'volu', ['mute'])  # nothing changes before the answer
    kb.tap(*MUTE_BTN)                                            # a second tap asks the same: nothing is sent
    kb.run_ms(200)
    assert not sound_requests(kb)
    answer(kb, reqs[0], vec('sound_set_mute_rsp'))
    d = dbg(kb)
    assert (d['muted'], d['entry'], d['pending']) == (True, 'volx', [])
    # refused: "Unmute failed: no mute control" (it was muted: the tap asks for unmute)
    kb.tap(*MUTE_BTN)
    kb.run_ms(200)
    reqs = sound_requests(kb)
    assert [r['payload'] for r in reqs] == [vec('sound_set_unmute_hdmi_req')]
    answer(kb, reqs[0], vec('sound_set_mute_refused_rsp'))
    assert toast(kb) == 'Unmute failed: no mute control'
    assert dbg(kb)['muted'] is True
    # from unmuted, refused: "Mute failed: no mute control" (the contract's acceptance case)
    assert state(kb, FULL) == {}
    kb.tap(*MUTE_BTN)
    kb.run_ms(200)
    reqs = sound_requests(kb)
    answer(kb, reqs[0], vec('sound_set_mute_refused_rsp'))
    assert toast(kb) == 'Mute failed: no mute control'
    # no mute control: the button is no target
    assert state(kb, vec('sound_state_no_volume_req')) == {}
    kb.tap(*MUTE_BTN)
    kb.run_ms(250)
    assert not sound_requests(kb)
    assert_healthy(kb)


def test_the_microphone_pill(kb):
    fresh_session(kb, dict(FULL, mic_use=True))
    open_panel(kb)
    kb.tap(*PILL)
    kb.run_ms(200)
    reqs = sound_requests(kb)
    assert [(r['method'], r['payload']) for r in reqs] == [(SET_MIC_MUTE, vec('sound_set_mic_mute_req'))]
    assert dbg(kb)['mic_muted'] is False
    answer(kb, reqs[0], vec('sound_set_mic_mute_rsp'))
    d = dbg(kb)
    assert (d['mic_muted'], d['mic_glyph']) == (True, 'micoff')
    kb.tap(*PILL)
    kb.run_ms(200)
    reqs = sound_requests(kb)
    assert [r['payload'] for r in reqs] == [vec('sound_set_mic_unmute_req')]
    answer(kb, reqs[0], vec('sound_set_mic_mute_refused_rsp'))
    assert toast(kb) == 'Mic unmute failed: no microphone'
    kb.tap(*PILL)
    kb.run_ms(200)
    answer(kb, sound_requests(kb)[0], err=(2, 'muted'))
    assert toast(kb) == 'Mic unmute failed: not accepted'
    # no microphone: no pill, no target
    assert state(kb, vec('sound_state_no_mic_req')) == {}
    kb.tap(*PILL)
    kb.run_ms(250)
    assert not sound_requests(kb)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ the level bar
def lb_box_has_accent(img):
    return ink_box(img, (64, 432, 372, 440), G['accent']) is not None


def no_toast(kb, timeout_ms=6000):
    """Until the toast of an earlier test has gone, so a test starts with the box empty (a level bar would also
    dismiss it: test_a_level_bar_replaces_a_shown_toast)."""
    end = kb.ms + timeout_ms
    while toast(kb) is not None:
        assert kb.ms < end, 'the toast stays'
        kb.run_ms(250)


def test_the_level_bar_on_the_stats_page(kb):
    fresh_session(kb)
    no_toast(kb)
    assert kb.link_set('dbg.screen', 'stats') == {}
    kb.run_ms(600)
    assert state(kb, dict(FULL, vol=56), settle=200) == {}
    t0 = kb.ms
    assert dbg(kb)['level_bar'] == '56%'
    assert lb_box_has_accent(kb.image())
    kb.run_ms(800)
    assert state(kb, dict(FULL, vol=60), settle=100) == {}      # updated in place, the hold restarts
    t1 = kb.ms
    assert dbg(kb)['level_bar'] == '60%'
    kb.run_ms(max(1, 1700 - (kb.ms - t1)))
    assert dbg(kb)['level_bar'] == '60%'                         # 2.5 s after the first, 1.7 after the last
    kb.run_ms(max(1, 2150 - (kb.ms - t1)))
    assert dbg(kb)['level_bar'] is None
    assert not lb_box_has_accent(kb.image())
    assert kb.ms - t0 > 2000
    # a mute from elsewhere: "MUTED"
    assert state(kb, dict(FULL, vol=60, muted=True), settle=200) == {}
    assert dbg(kb)['level_bar'] == 'MUTED'
    kb.run_ms(2300)
    # only the microphone changed: none
    assert state(kb, dict(FULL, vol=60, muted=True, mic_use=True), settle=200) == {}
    assert dbg(kb)['level_bar'] is None
    # `hud` absent: none
    p = dict(FULL, vol=30)
    del p['hud']
    assert state(kb, p, settle=200) == {}
    assert dbg(kb)['level_bar'] is None
    assert_healthy(kb)


def test_the_level_bar_takes_no_touches(kb):
    """A swipe that starts on the shown level bar moves the pager under it (the bar is not clickable)."""
    fresh_session(kb)
    no_toast(kb)
    assert state(kb, dict(FULL, vol=58), settle=200) == {}
    assert dbg(kb)['level_bar'] == '58%' and kb.link_get('dbg.power')['chrome_hidden']   # (it closed the dock)
    kb.swipe(420, 436, 60, 436, ms=250)
    kb.run_ms(600)
    assert kb.link_get('dbg.screen') == 'stats'
    kb.link_set('dbg.screen', 'home')
    kb.run_ms(2000)
    assert_healthy(kb)


def test_no_level_bar_with_the_panel_open(kb):
    fresh_session(kb)
    open_panel(kb)
    assert state(kb, dict(FULL, vol=56), settle=200) == {}
    d = dbg(kb)
    assert d['level_bar'] is None and d['thumb'] == 56           # the panel shows it instead
    assert_healthy(kb)


def test_the_first_state_of_a_session_shows_no_level_bar(kb):
    fresh_session(kb, dict(FULL, vol=10))
    assert dbg(kb)['level_bar'] is None
    hello(kb)
    hold_lit(kb)
    assert state(kb, dict(FULL, vol=90), settle=200) == {}
    assert dbg(kb)['level_bar'] is None
    assert_healthy(kb)


def test_a_toast_of_sounds_own_replaces_the_level_bar(kb):
    fresh_session(kb)
    open_panel(kb)
    kb.tap(*MUTE_BTN)
    kb.run_ms(200)
    reqs = sound_requests(kb)
    assert len(reqs) == 1
    close_panel(kb)
    assert state(kb, dict(FULL, vol=57), settle=200) == {}
    assert dbg(kb)['level_bar'] == '57%'
    answer(kb, reqs[0], {'ok': False, 'reason': 'not accepted'}, settle=200)
    assert toast(kb) == 'Mute failed: not accepted'
    assert dbg(kb)['level_bar'] is None
    assert_healthy(kb)


# The toast's box shared with another component's toast (settings-device's sd_toast_dismiss / sd_toast_set_show_hook,
# request R4; toast.md and level-bar.md: "a toast replaces a shown level bar and a level bar replaces a shown toast, in
# place"). The other component: media-fw (channel 8), its widget on Home and the toast of a refused command.
MEDIA, MEDIA_STATE, MEDIA_COMMAND = 8, 1, 2
NEXT = (16 + 296 + 42, 132 + 148 + 28)           # the media widget's next button on Home (media_widget.c, at 16, 132)
BOX = (16, 408, 464, 464)                        # the toast's box, the level bar's too
GLYPH = (32, 426, 52, 446)                       # its glyph
NEXT_REFUSED = 'Next failed: nothing playing'
SHOTS = os.environ.get('M80_SOUND_SHOTS')


def shot(img, name):
    """M80_SOUND_SHOTS=<dir>: the frame as a 960 x 960 PNG there (for review on a phone)."""
    if SHOTS:
        os.makedirs(SHOTS, exist_ok=True)
        img.convert('RGB').resize((960, 960), 0).save(os.path.join(SHOTS, f'{name}.png'))   # (0: nearest)
    return img


def media_on_home(kb):
    """media's STATE (fixtures/state_full.json; no artwork on this card): its widget on Home, under the corner."""
    from test_m80fw_media import fixture as media_fixture
    assert kb.link_request(MEDIA, MEDIA_STATE, media_fixture('state_full.json')) == {}
    kb.run_ms(800)
    h = home(kb)
    assert [w['kind'] for w in h['widgets']] == ['media'] and h['corner']['visible'], h


def media_next_refused(kb, req):
    """The computer answers media's COMMAND with media_command_refused_rsp: media raises its toast (sd_toast)."""
    from test_m80fw_media import vector_payload
    rsp = vector_payload('media_command_refused_rsp')
    kb.link_send(m80link.encode(MEDIA, m80link.RSP, req['seq'], MEDIA_COMMAND, rsp))


def tap_next(kb):
    """A tap on the media widget's next button: its COMMAND, taken off the link (not answered yet)."""
    kb.tap(*NEXT)
    kb.run_ms(300)
    kb.link_poll()
    reqs = [f for f in kb.link_rx if f['chan'] == MEDIA and f['kind'] == m80link.REQ]
    for f in reqs:
        kb.link_rx.remove(f)
    assert [r['payload'] for r in reqs] == [{'cmd': 'next'}], reqs
    return reqs[0]


def until_toast_drawn(kb, timeout_ms=1000):
    """Steps of 10 ms until dbg.settings has the toast drawn (the toast's 50 ms timer drew it), then one refresh."""
    end = kb.ms + timeout_ms
    while kb.link_get('dbg.settings')['toast_drawn'] is None:
        assert kb.ms < end, 'no toast drawn'
        kb.run_ms(10)
    kb.run_ms(40)


def box_is_level_bar(img):
    """The box holds the level bar: the bar's accent, the volu glyph in text-2, no toast glyph (x in error)."""
    return lb_box_has_accent(img) and ink_box(img, GLYPH, G['text-2']) is not None and \
        ink_box(img, GLYPH, G['error']) is None


def box_is_failed_toast(img):
    """The box holds a failed toast, at its place (16, 408: the rim's top row in line, the body surface-2): its x glyph
    in error, nothing of the level bar's bar."""
    return img.getpixel((240, 408))[:3] == G['line'] and img.getpixel((40, 412))[:3] == G['surface-2'] and \
        ink_box(img, GLYPH, G['error']) is not None and not lb_box_has_accent(img)


def test_a_toast_of_another_component_replaces_the_level_bar(kb):
    """The contract's "a toast during it replaces it (with the settings-device calls in place)": while the level bar
    shows, media's toast (a refused next) takes the box -- the level bar leaves in the frame the toast is drawn, and the
    toast appears in place (at y 408 at once, no slide up from 424); the level bar does not come back when the toast
    leaves, and a volume change after that shows it again."""
    fresh_session(kb)
    media_on_home(kb)
    no_toast(kb)
    req = tap_next(kb)                                           # (the touch first: the level bar then hides the dock)
    assert state(kb, dict(FULL, vol=57), settle=200) == {}
    assert dbg(kb)['level_bar'] == '57%'
    img = shot(kb.image(), 'level-bar-before-the-toast')
    assert box_is_level_bar(img), 'the level bar is not in the box'
    media_next_refused(kb, req)
    until_toast_drawn(kb)
    t_toast = kb.ms
    img = shot(kb.image(), 'toast-replaces-the-level-bar')
    assert box_is_failed_toast(img), 'the toast is not in place in the box (or the level bar is still there)'
    s = kb.link_get('dbg.settings')
    assert (s['toast'], s['toast_drawn']) == (NEXT_REFUSED, NEXT_REFUSED)
    assert dbg(kb)['level_bar'] is None                          # the level bar left (settings-device's show hook)
    assert kb.link_get('dbg.power')['chrome_hidden']
    kb.run_ms(2500)                                              # past the level bar's 2 s: still the toast
    assert toast(kb) == NEXT_REFUSED and dbg(kb)['level_bar'] is None
    assert box_is_failed_toast(kb.image())
    kb.run_ms(max(1, 5300 - (kb.ms - t_toast)))                  # the toast's 5 s: it leaves, the box stays empty
    assert toast(kb) is None and dbg(kb)['level_bar'] is None
    img = kb.image()
    assert img.getpixel((40, 412))[:3] == G['bg'] and not lb_box_has_accent(img)
    assert state(kb, dict(FULL, vol=58), settle=200) == {}      # a further change: the level bar again
    assert dbg(kb)['level_bar'] == '58%' and box_is_level_bar(kb.image())
    assert_healthy(kb)


def test_a_level_bar_replaces_a_shown_toast(kb):
    """The reverse: while media's toast shows, a volume change from elsewhere shows the level bar in its place (the
    toast dismissed through sd_toast_dismiss in the frame the level bar appears: dbg.settings has no toast any more);
    the toast does not come back when the level bar leaves, though its own 5 s are not over; the next toast shows."""
    fresh_session(kb)
    media_on_home(kb)
    no_toast(kb)
    req = tap_next(kb)
    media_next_refused(kb, req)
    until_toast_drawn(kb)
    t_toast = kb.ms
    kb.run_ms(300)                                               # (its slide up has ended)
    img = shot(kb.image(), 'toast-before-the-level-bar')
    assert box_is_failed_toast(img)
    assert dbg(kb)['level_bar'] is None
    assert state(kb, dict(FULL, vol=61), settle=200) == {}
    s = kb.link_get('dbg.settings')
    assert (s['toast'], s['toast_drawn']) == (None, None)        # dismissed
    assert dbg(kb)['level_bar'] == '61%'
    img = shot(kb.image(), 'level-bar-replaces-the-toast')
    assert box_is_level_bar(img), 'the level bar is not in the box (or the toast is still there)'
    assert img.getpixel((240, 408))[:3] == G['line']             # the same box, at the same place
    kb.run_ms(2300)                                              # the level bar's 2 s: it leaves ...
    assert kb.ms - t_toast < 4500                                # (... before the toast's 5 s would have ended)
    assert dbg(kb)['level_bar'] is None and toast(kb) is None    # ... and the toast does not come back
    img = shot(kb.image(), 'box-empty-after-the-level-bar')
    assert img.getpixel((40, 412))[:3] == G['bg']
    assert ink_box(img, GLYPH, G['error']) is None and not lb_box_has_accent(img)
    req = tap_next(kb)                                           # the next toast shows as ever
    media_next_refused(kb, req)
    kb.run_ms(400)
    assert toast(kb) == NEXT_REFUSED and box_is_failed_toast(kb.image())
    assert_healthy(kb)


def test_the_level_bar_with_the_display_dim_off_and_ambient():
    k = boot()
    hello(k)
    assert k.link_request(POWER, POLICY_SET, {'dim_after_s': 5, 'off_after_s': 8, 'pixel_shift': False,
                                              'static_limit_s': 86400, 'always_on_clock': True}) == {}
    assert k.link_request(POWER, OVERRIDE, {'mode': 'none'}) == {}
    assert state(k, FULL) == {}
    k.run_ms(5600)
    assert k.link_get('dbg.power')['state'] == 'dim'
    assert state(k, dict(FULL, vol=55), settle=200) == {}
    assert dbg(k)['level_bar'] == '55%'                         # dimmed: shown, and it wakes nothing
    assert k.link_get('dbg.power')['state'] == 'dim'
    k.run_ms(3500)
    assert k.link_get('dbg.power')['state'] == 'ambient'
    assert state(k, dict(FULL, vol=45), settle=200) == {}
    assert dbg(k)['level_bar'] is None and k.link_get('dbg.power')['state'] == 'ambient'
    assert k.link_request(POWER, POLICY_SET, {'dim_after_s': 5, 'off_after_s': 8, 'pixel_shift': False,
                                              'static_limit_s': 86400, 'always_on_clock': False}) == {}
    assert k.link_request(POWER, OVERRIDE, {'mode': 'sleep'}) == {}
    k.run_ms(500)
    assert k.link_get('dbg.power')['state'] == 'off'
    assert state(k, dict(FULL, vol=35), settle=200) == {}
    assert dbg(k)['level_bar'] is None and k.link_get('dbg.power')['state'] == 'off'
    assert_healthy(k)


# ------------------------------------------------------------------------------------------------ safe mode
def test_nothing_of_sound_runs_in_safe_mode():
    k = Mass80(FW, sdcard='')
    k.nvs_set_u8('safemode', 'panel_seen', 0xDF)                 # an armed unit (test_m80fw_safemode.py) ...
    k.set_panel(False)                                           # ... with the M-Panel removed: safe mode
    k.wait_log(r'SAFE MODE \(M-Panel removed\)', timeout_ms=20_000)
    k.run_ms(3000)
    assert not any('sound:' in l for l in k.lines), [l for l in k.lines if 'sound' in l]
    assert not any('Returned from app_main' in l for l in k.lines)
