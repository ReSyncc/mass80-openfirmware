"""Golden frames for channel 9, sound (docs/contracts/sound/channel.md) -> fixtures/vectors.json.

Discovered by tools/m80link.py; the C, Rust and Python conformance tests load the generated file. Append only:
an existing vector's bytes never change. Names are unique across all vector files (prefix sound_).
Each case: (name, chan, kind, seq, method, payload).

One story (fixtures/README.md): a Mac plays through its built-in speakers at 50 % with the microphone idle and the
level bar on; a call starts and the output is muted; the microphone is muted; headphones without a microphone are
plugged in; the output moves to an HDMI display with no volume or mute control; a Windows computer reports no "in use"
fact and has the level bar off; sound is turned off for this computer. The keyboard sets the volume (accepted, which
also unmutes; quantised by the computer; refused), mutes and unmutes the output and the microphone (accepted,
refused).
"""
from m80link import REQ, RSP, EVT, ERR  # noqa: F401

CHAN = 9
STATE, SET_VOLUME, SET_MUTE, SET_MIC_MUTE = 1, 2, 3, 4

FULL = {'on': True, 'hud': True, 'name': 'MacBook Pro Speakers', 'vol': 50, 'muted': False, 'mic': True,
        'mic_muted': False, 'mic_use': False}
MUTED_LIVE = dict(FULL, muted=True, mic_use=True)          # a call holds the microphone, the output is muted
MIC_MUTED = dict(FULL, mic_muted=True, mic_use=True)        # ... and now the microphone too
NO_MIC = {'on': True, 'hud': True, 'name': 'External Headphones', 'vol': 30, 'muted': False, 'mic': False}
NO_VOLUME = {'on': True, 'hud': True, 'name': 'LG HDR 4K', 'mic': True, 'mic_muted': False, 'mic_use': False}  # HDMI
USE_UNKNOWN = {'on': True, 'name': 'Speakers (Realtek(R) Audio)', 'vol': 64, 'muted': False, 'mic': True,
               'mic_muted': False}       # no in-use fact from this system; the level bar is off (hud absent)
OFF = {'on': False}
# every key, the name at its limit: 64 bytes of UTF-8 (32 x U+00E9)
LONGEST = {'on': True, 'hud': True, 'name': '\u00e9' * 32, 'vol': 100, 'muted': True, 'mic': True,
           'mic_muted': True, 'mic_use': True}

CASES = [
    ('sound_state_full_req', CHAN, REQ, 0x0901, STATE, FULL),
    ('sound_state_rsp', CHAN, RSP, 0x0901, STATE, {}),
    ('sound_state_muted_live_req', CHAN, REQ, 0x0902, STATE, MUTED_LIVE),
    ('sound_state_mic_muted_req', CHAN, REQ, 0x0903, STATE, MIC_MUTED),
    ('sound_state_no_mic_req', CHAN, REQ, 0x0904, STATE, NO_MIC),
    ('sound_state_no_volume_req', CHAN, REQ, 0x0905, STATE, NO_VOLUME),
    ('sound_state_use_unknown_req', CHAN, REQ, 0x0906, STATE, USE_UNKNOWN),
    ('sound_state_off_req', CHAN, REQ, 0x0907, STATE, OFF),
    ('sound_state_longest_req', CHAN, REQ, 0x0908, STATE, LONGEST),
    ('sound_state_err_on', CHAN, ERR, 0x0909, STATE, {'code': 2, 'msg': 'on'}),
    ('sound_set_volume_req', CHAN, REQ, 0x0041, SET_VOLUME, {'vol': 35}),
    ('sound_set_volume_rsp', CHAN, RSP, 0x0041, SET_VOLUME, {'ok': True, 'vol': 35, 'muted': False}),
    ('sound_set_volume_quantised_req', CHAN, REQ, 0x0043, SET_VOLUME, {'vol': 37}),
    ('sound_set_volume_quantised_rsp', CHAN, RSP, 0x0043, SET_VOLUME, {'ok': True, 'vol': 38, 'muted': False}),
    ('sound_set_volume_hdmi_req', CHAN, REQ, 0x0044, SET_VOLUME, {'vol': 60}),
    ('sound_set_volume_refused_rsp', CHAN, RSP, 0x0044, SET_VOLUME, {'ok': False, 'reason': 'no volume control'}),
    ('sound_set_volume_err_vol', CHAN, ERR, 0x0045, SET_VOLUME, {'code': 2, 'msg': 'vol'}),
    ('sound_set_mute_req', CHAN, REQ, 0x0046, SET_MUTE, {'muted': True}),
    ('sound_set_mute_rsp', CHAN, RSP, 0x0046, SET_MUTE, {'ok': True, 'muted': True}),
    ('sound_set_unmute_hdmi_req', CHAN, REQ, 0x0047, SET_MUTE, {'muted': False}),
    ('sound_set_mute_refused_rsp', CHAN, RSP, 0x0047, SET_MUTE, {'ok': False, 'reason': 'no mute control'}),
    ('sound_set_mute_err_muted', CHAN, ERR, 0x0048, SET_MUTE, {'code': 2, 'msg': 'muted'}),
    ('sound_set_mic_mute_req', CHAN, REQ, 0x0049, SET_MIC_MUTE, {'muted': True}),
    ('sound_set_mic_mute_rsp', CHAN, RSP, 0x0049, SET_MIC_MUTE, {'ok': True, 'mic_muted': True}),
    ('sound_set_mic_unmute_req', CHAN, REQ, 0x004A, SET_MIC_MUTE, {'muted': False}),
    ('sound_set_mic_mute_refused_rsp', CHAN, RSP, 0x004A, SET_MIC_MUTE, {'ok': False, 'reason': 'no microphone'}),
    ('sound_set_off_rsp', CHAN, RSP, 0x004B, SET_VOLUME, {'ok': False, 'reason': 'sound is off'}),
]
