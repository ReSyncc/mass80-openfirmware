"""Golden frames for channel 8, media (docs/contracts/media/channel.md) -> fixtures/vectors.json.

Discovered by tools/m80link.py; the C, Rust and Python conformance tests load the generated file. Append only:
an existing vector's bytes never change. Names are unique across all vector files (prefix media_).
Each case: (name, chan, kind, seq, method, payload).

One story (fixtures/README.md): Music plays "Weightless" with artwork (full form), is paused, a browser tab plays a
live stream without artwork or position (no-artwork form), the macOS reader is refused (transport-only form, then
without an app name), playback stops (absent). The keyboard presses next (accepted) and play/pause (refused).
Appended (decision M13, `can`): the live stream offers play/pause only, an app offers no button at all
(transport-only form, empty `can`), the largest STATE with all three commands named, and a press of previous that
crossed the STATE disabling it (answered not supported).
"""
import hashlib

from m80link import REQ, RSP, EVT, ERR  # noqa: F401

CHAN = 8
STATE, COMMAND = 1, 2

COVER = hashlib.sha256(b'm80 media example cover').digest()
BG = hashlib.sha256(b'm80 media example background').digest()
TS = 1794500000000  # host Unix ms at which pos_ms was true

FULL = {'form': 'full', 'track': 7, 'playing': True, 'title': 'Weightless', 'artist': 'Marconi Union',
        'source': 'MUSIC', 'app': 'Music', 'dur_ms': 480000, 'pos_ms': 61000, 'ts_ms': TS, 'rate': 1000,
        'cover': COVER, 'bg': BG}
PAUSED = dict(FULL, playing=False, pos_ms=95500, ts_ms=TS + 40000, rate=0)
NOART = {'form': 'no_artwork', 'track': 8, 'playing': True, 'title': 'Night radio – live',
         'artist': 'Radio Café', 'source': 'CHROME', 'app': 'Chrome'}
TRANSPORT = {'form': 'transport', 'track': 9, 'app': 'Spotify'}
TRANSPORT_BARE = {'form': 'transport', 'track': 10}
ABSENT = {'form': 'absent'}
# every key at its limit: title and artist 128 bytes, source 24, app 48 (README "Limits")
LONGEST = {'form': 'full', 'track': 4294967295, 'playing': True, 'title': 'T' * 128,
           'artist': 'é' * 64, 'source': 'S' * 24, 'app': 'A' * 48, 'dur_ms': 359999999,
           'pos_ms': 359999999, 'ts_ms': 4102444800000, 'rate': 8000, 'cover': COVER, 'bg': BG}


def with_can(state, can):
    """`state` with `can` after `playing` (after `track` when there is no `playing`), the order of channel.md's table.
    The wire order is canonical CBOR regardless (`can` between `app` and `form`)."""
    out = {}
    anchor = 'playing' if 'playing' in state else 'track'
    for k, v in state.items():
        out[k] = v
        if k == anchor:
            out['can'] = can
    return out


# `can` (channel.md "STATE", decision M13): the commands the player honours now, a subset of previous, play_pause,
# next in that order; absent = all three (the source cannot tell: macOS in v1)
NOART_CAN = with_can(NOART, ['play_pause'])                          # a live stream cannot skip
TRANSPORT_CAN_NONE = with_can(TRANSPORT, [])                         # no button offered now: all three disabled
LONGEST_CAN = with_can(LONGEST, ['previous', 'play_pause', 'next'])  # the largest STATE

CASES = [
    ('media_state_full_req', CHAN, REQ, 0x0301, STATE, FULL),
    ('media_state_rsp', CHAN, RSP, 0x0301, STATE, {}),
    ('media_state_paused_req', CHAN, REQ, 0x0302, STATE, PAUSED),
    ('media_state_no_artwork_req', CHAN, REQ, 0x0303, STATE, NOART),
    ('media_state_transport_req', CHAN, REQ, 0x0304, STATE, TRANSPORT),
    ('media_state_transport_bare_req', CHAN, REQ, 0x0305, STATE, TRANSPORT_BARE),
    ('media_state_absent_req', CHAN, REQ, 0x0306, STATE, ABSENT),
    ('media_state_longest_req', CHAN, REQ, 0x0307, STATE, LONGEST),
    ('media_state_err_form', CHAN, ERR, 0x0308, STATE, {'code': 2, 'msg': 'form'}),
    ('media_command_next_req', CHAN, REQ, 0x0021, COMMAND, {'cmd': 'next'}),
    ('media_command_ok_rsp', CHAN, RSP, 0x0021, COMMAND, {'ok': True}),
    ('media_command_play_pause_req', CHAN, REQ, 0x0022, COMMAND, {'cmd': 'play_pause'}),
    ('media_command_refused_rsp', CHAN, RSP, 0x0022, COMMAND, {'ok': False, 'reason': 'nothing playing'}),
    ('media_command_previous_req', CHAN, REQ, 0x0023, COMMAND, {'cmd': 'previous'}),
    ('media_command_err_cmd', CHAN, ERR, 0x0024, COMMAND, {'code': 2, 'msg': 'cmd'}),
    # appended: `can` (decision M13)
    ('media_state_can_req', CHAN, REQ, 0x0309, STATE, NOART_CAN),
    ('media_state_can_empty_req', CHAN, REQ, 0x030A, STATE, TRANSPORT_CAN_NONE),
    ('media_state_longest_can_req', CHAN, REQ, 0x030B, STATE, LONGEST_CAN),
    # the answer to media_command_previous_req when previous is not in `can` (a press that crossed the STATE)
    ('media_command_not_supported_rsp', CHAN, RSP, 0x0023, COMMAND, {'ok': False, 'reason': 'not supported'}),
]
