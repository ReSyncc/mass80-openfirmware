"""Golden frames for channel 5, deck (docs/contracts/deck/channel.md) -> fixtures/vectors.json.

Discovered by tools/m80link.py; the C, Rust and Python conformance tests load the generated file. Append only:
an existing vector's bytes never change. Names are unique across all vector files (prefix deck_).
Each case: (name, chan, kind, seq, method, payload).

The story of fixtures/README.md: Studio Mac's layout (section_example.json) is active on the keyboard. Every
channel 5 message is an EVT; the seq of an EVT is the sender's free-running counter, so receivers' tests compare
EVTs with "seq aside". The one ERR answers a host REQ of the retired method 1 (LAYOUT_SET).
"""
from m80link import REQ, RSP, EVT, ERR  # noqa: F401

CHAN = 5
LAYOUT_SET_RETIRED, STATE_SET, INPUT, PAGE, ACK = 1, 2, 3, 4, 5

# SHA-256 of the play icon file of fixtures/icons.json (src "lib:lucide/play").
ICON_PLAY = bytes.fromhex('7a927512428dffa689789123a3e98c3c4ea02e18af8a3610b2e517a8607a5647')

CASES = [
    # host -> device: live button state
    ('deck_state_set_on', CHAN, EVT, 0x0101, STATE_SET, {'button': 'lights', 'on': True}),
    ('deck_state_set_off', CHAN, EVT, 0x0102, STATE_SET, {'button': 'lights', 'on': False}),
    ('deck_state_set_full', CHAN, EVT, 0x0103, STATE_SET,
     {'button': 'mute', 'label': 'Muted', 'icon': ICON_PLAY, 'hue': 1, 'badge': '3', 'progress': 40}),
    ('deck_state_set_reset', CHAN, EVT, 0x0104, STATE_SET,
     {'button': 'mute', 'label': None, 'icon': None, 'hue': None, 'badge': None, 'progress': None}),
    # device -> host: one press of "term" (press 12) with a long press, and a cancelled press (13)
    ('deck_input_down', CHAN, EVT, 0x0301, INPUT, {'page': 'main', 'button': 'term', 'ev': 'down', 't_ms': 1000,
                                                    'press': 12}),
    ('deck_input_long', CHAN, EVT, 0x0302, INPUT, {'page': 'main', 'button': 'term', 'ev': 'long', 't_ms': 1500,
                                                    'press': 12}),
    ('deck_input_up', CHAN, EVT, 0x0303, INPUT, {'page': 'main', 'button': 'term', 'ev': 'up', 't_ms': 1620,
                                                  'press': 12}),
    ('deck_input_cancel', CHAN, EVT, 0x0304, INPUT, {'page': 'main', 'button': 'term', 'ev': 'cancel',
                                                      't_ms': 1300, 'press': 13}),
    # the page shown: the device opened the folder "media"; the host asks for "main"
    ('deck_page_dev', CHAN, EVT, 0x0305, PAGE, {'page': 'media'}),
    ('deck_page_host', CHAN, EVT, 0x0105, PAGE, {'page': 'main'}),
    # host -> device: acknowledgements
    ('deck_ack_ok', CHAN, EVT, 0x0106, ACK, {'button': 'term', 'press': 12, 'ok': True}),
    ('deck_ack_running', CHAN, EVT, 0x0107, ACK, {'button': 'deploy', 'press': 14, 'ok': True, 'running': True}),
    ('deck_ack_failed', CHAN, EVT, 0x0108, ACK, {'button': 'deploy', 'press': 14, 'ok': False,
                                                 'reason': 'exit code 1'}),
    ('deck_ack_refused', CHAN, EVT, 0x0109, ACK, {'button': 'term', 'press': 15, 'ok': False,
                                                  'reason': 'computer locked'}),
    # a 60-byte failure detail ("é" x 30) cut by the service to 48 bytes at a character boundary ("é" x 24)
    ('deck_ack_reason_cut', CHAN, EVT, 0x010a, ACK, {'button': 'term', 'press': 16, 'ok': False,
                                                     'reason': 'é' * 24}),
    # the retired LAYOUT_SET: a host REQ of method 1 is answered ERR 1 by the device
    ('deck_layout_set_retired_err', CHAN, ERR, 0x0010, LAYOUT_SET_RETIRED, {'code': 1, 'msg': 'unknown method'}),
]
