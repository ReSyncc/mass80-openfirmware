"""Generates the JSON files in docs/contracts/sound/fixtures/ other than vectors.json (fixtures/README.md).

vectors.json is written by tools/m80link.py from vectors.py; this script writes the readable payload examples of
the same frames (state_*.json, set_*.json), the service's level and STATE mapping (levels.json, states.json), the
keyboard's presentation (present.json), its level bar (level_bar.json) and its requests: rate limit, confirmation and
reconciliation (reconcile.json),
the fake source's file (fake_source.json) and the IPC examples (ipc_sound_*.json). The functions below are the
reference model of the rules in ../README.md and ../channel.md; the expectations in the files come from them.
Pure Python plus cbor2 (the repo's .venv). Deterministic.

    .venv/bin/python docs/contracts/sound/fixtures/gen_fixtures.py          # write
    .venv/bin/python docs/contracts/sound/fixtures/gen_fixtures.py --check  # compare, exit 1 on a difference
"""
import importlib.util
import json
import math
import os
import sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
TOOLS = os.path.join(HERE, '..', '..', '..', '..', 'tools')
sys.path.insert(0, os.path.abspath(TOOLS))

spec = importlib.util.spec_from_file_location('sound_vectors', os.path.join(HERE, 'vectors.py'))
V = importlib.util.module_from_spec(spec)
spec.loader.exec_module(V)

NAME_MAX = 64


def frame(name):
    for n, chan, kind, seq, method, payload in V.CASES:
        if n == name:
            return {'chan': chan, 'kind': kind, 'method': method, 'payload': payload}
    raise KeyError(name)


def cut_utf8(s, n):
    """At most n bytes of UTF-8, cut at a character boundary."""
    b = s.encode('utf-8')
    if len(b) <= n:
        return s
    b = b[:n]
    while b and (b[-1] & 0xC0) == 0x80:
        b = b[:-1]
    if b and b[-1] >= 0xC0:
        b = b[:-1]
    return b.decode('utf-8')


# ---- levels (README "Levels") ------------------------------------------------------------------------------------

def percent(scalar):
    """The system's 0.0-1.0 scalar (an f32, computed in f64) -> 0-100; None = not a number."""
    if scalar is None or math.isnan(scalar):
        return None
    return int(min(100, max(0, math.floor(scalar * 100.0 + 0.5))))


def levels():
    to_percent = [0.0, 0.004, 0.0625, 0.125, 0.3333, 0.4431, 0.875, 0.9375, 0.996, 1.0, 1.5, -0.2]
    return {'to_percent': [{'scalar': s, 'percent': percent(s)} for s in to_percent],
            'to_scalar': [{'percent': p, 'scalar': p / 100.0} for p in (0, 1, 35, 50, 99, 100)],
            'note': 'to_scalar is percent / 100 as an f32 (compare within 1e-6); percent(to_scalar(p)) == p for '
                    'every p in 0..=100'}


# ---- the service's STATE (README "From the snapshot to STATE") ---------------------------------------------------

def state_payload(ctx, snap):
    """ctx: {"enabled", "level_bar", "capability"}; snap: {"output", "input", "mic_in_use"} (fixtures/README.md)."""
    if not ctx['enabled'] or ctx['capability'] != 'full':
        return {'on': False}
    p = {'on': True}
    if ctx['level_bar']:
        p['hud'] = True
    out = snap.get('output')
    if out is not None:
        p['name'] = cut_utf8(out['name'], NAME_MAX)
        if out.get('volume') is not None and out.get('volume_settable'):
            v = percent(out['volume'])
            if v is not None:
                p['vol'] = v
        if out.get('muted') is not None and out.get('mute_settable'):
            p['muted'] = out['muted']
    inp = snap.get('input')
    p['mic'] = inp is not None
    if inp is not None:
        if inp.get('muted') is not None and inp.get('mute_settable'):
            p['mic_muted'] = inp['muted']
        if snap.get('mic_in_use') is not None:
            p['mic_use'] = snap['mic_in_use']
    return p


SPEAKERS = {'name': 'MacBook Pro Speakers', 'transport': 'built_in', 'volume': 0.5, 'volume_settable': True,
            'muted': False, 'mute_settable': True}
MIC = {'name': 'MacBook Pro Microphone', 'muted': False, 'mute_settable': True}
HDMI = {'name': 'LG HDR 4K', 'transport': 'hdmi', 'volume': None, 'volume_settable': False, 'muted': None,
        'mute_settable': False}


def states():
    on = {'enabled': True, 'level_bar': True, 'capability': 'full'}
    base = {'output': SPEAKERS, 'input': MIC, 'mic_in_use': False}
    cases = [
        ('built-in speakers, microphone idle', on, base),
        ('sound off for this computer', dict(on, enabled=False), base),
        ('capability unavailable', dict(on, capability='unavailable'), base),
        ('level bar off: no hud', dict(on, level_bar=False), base),
        ('microphone in use, output muted', on, dict(base, output=dict(SPEAKERS, muted=True), mic_in_use=True)),
        ('microphone muted', on, dict(base, input=dict(MIC, muted=True), mic_in_use=True)),
        ('volume 0.875 is 88', on, dict(base, output=dict(SPEAKERS, volume=0.875))),
        ('volume readable but not settable: no vol', on, dict(base, output=dict(SPEAKERS, volume_settable=False))),
        ('mute not settable: no muted', on, dict(base, output=dict(SPEAKERS, mute_settable=False))),
        ('HDMI: no volume, no mute', on, dict(base, output=HDMI)),
        ('no output device', on, dict(base, output=None)),
        ('no input device: mic false, no mic keys', on, dict(base, input=None, mic_in_use=True)),
        ('in use unknown: no mic_use', on, dict(base, mic_in_use=None)),
        ('microphone without a mute control', on, dict(base, input=dict(MIC, muted=None, mute_settable=False))),
        ('ASCII name of 70 bytes cut to 64', on, dict(base, output=dict(SPEAKERS, name='A' * 70))),
        ('name cut at a character boundary', on, dict(base, output=dict(SPEAKERS, name='x' + 'é' * 40))),
    ]
    return {'cases': [{'name': n, 'context': c, 'snapshot': s, 'state': state_payload(c, s)} for n, c, s in cases]}


# ---- the keyboard's presentation (README "On the keyboard", design sound-entry.md / sound-panel.md) -------------

def value_text(vol, muted):
    """The panel's output value: "—" without a volume control, "MUTED" while muted, else "<n>%"."""
    if vol is None:
        return '—'
    return 'MUTED' if muted is True else '%d%%' % vol


def present(p):
    """A STATE payload as applied (nothing pending) -> what the keyboard draws."""
    if not p.get('on'):
        return {'entry': 'hidden', 'panel': None}
    vol, muted = p.get('vol'), p.get('muted')
    mic = bool(p.get('mic'))
    mic_muted = p.get('mic_muted') if mic else None
    mic_use = p.get('mic_use') if mic else None
    entry = {'speaker': 'volx' if muted is True else 'volu',
             'mic': (None if mic_use is not True else ('micoff' if mic_muted is True else 'mic'))}
    if not mic:
        mic_row = {'glyph': 'micoff', 'title': 'No microphone', 'status': 'NOT FOUND', 'button': None}
    else:
        if mic_use is True:
            status = 'IN USE, MUTED' if mic_muted is True else 'IN USE'
        elif mic_use is False:
            status = 'MUTED' if mic_muted is True else 'NOT IN USE'
        else:
            status = 'MUTED' if mic_muted is True else None
        mic_row = {'glyph': 'micoff' if mic_muted is True else 'mic', 'title': 'Microphone', 'status': status,
                   'button': None if mic_muted is None else ('UNMUTE' if mic_muted else 'MUTE'),
                   'button_enabled': mic_muted is not None, 'in_use': mic_use is True}
    output = {'name': p.get('name'), 'value': value_text(vol, muted),
              'slider': None if vol is None else {'level': vol, 'lit': 'off' if muted is True else 'accent'},
              'no_volume_line': vol is None,
              'mute_button': {'enabled': muted is not None, 'glyph': 'volx' if muted is True else 'volu'}}
    return {'entry': entry, 'panel': {'output': output, 'mic': mic_row}}


def present_cases():
    names = ['sound_state_full_req', 'sound_state_muted_live_req', 'sound_state_mic_muted_req',
             'sound_state_no_mic_req', 'sound_state_no_volume_req', 'sound_state_use_unknown_req',
             'sound_state_off_req', 'sound_state_longest_req']
    out = [{'vector': n, 'state': frame(n)['payload'], 'shown': present(frame(n)['payload'])} for n in names]
    extra = [('volume 0', dict(V.FULL, vol=0)),
             ('muted without a volume control', {'on': True, 'name': 'LG HDR 4K', 'muted': True, 'mic': False}),
             ('microphone muted, not in use: no entry glyph', dict(V.FULL, mic_muted=True)),
             ('microphone without a mute control, in use', dict(V.FULL, mic_use=True, mic_muted=None)),
             ('mic_use without mic is ignored', {'on': True, 'vol': 20, 'mic': False, 'mic_use': True})]
    out += [{'vector': None, 'name': n, 'state': {k: v for k, v in p.items() if v is not None},
             'shown': present({k: v for k, v in p.items() if v is not None})} for n, p in extra]
    return {'cases': out}


# ---- the level bar (README "The level bar", design level-bar.md) -------------------------------------------------

def level_bar(prev, new, ctx):
    """Whether a STATE `new` after `prev` (same session) shows or updates the level bar, and what it shows."""
    if prev is None or not new.get('on') or not prev.get('on') or not new.get('hud'):
        return None
    if ctx['panel_open'] or ctx['display'] in ('off', 'ambient') or not ctx['pager_started']:
        return None
    def changed(k):              # present before and now, and different (a control appearing or going is not)
        return k in prev and k in new and prev[k] != new[k]
    if not (changed('vol') or changed('muted')):
        return None
    vol, muted = new.get('vol'), new.get('muted')
    return {'glyph': 'volx' if muted is True else 'volu',
            'bar': None if vol is None else {'level': vol, 'lit': 'off' if muted is True else 'accent'},
            'value': ('MUTED' if muted is True else '—') if vol is None else value_text(vol, muted),
            'hold_ms': 2000}


def level_bar_cases():
    ok = {'panel_open': False, 'display': 'on', 'pager_started': True}
    f = V.FULL
    cases = [
        ('the knob turns the volume up', f, dict(f, vol=56), ok),
        ('the computer mutes', f, dict(f, muted=True), ok),
        ('the panel is open: the panel shows it instead', f, dict(f, vol=56), dict(ok, panel_open=True)),
        ('display dimmed: shown, it does not wake anything', f, dict(f, vol=56), dict(ok, display='dim')),
        ('display off: not shown', f, dict(f, vol=56), dict(ok, display='off')),
        ('ambient clock: not shown', f, dict(f, vol=56), dict(ok, display='ambient')),
        ('start-up screen still up: not shown', f, dict(f, vol=56), dict(ok, pager_started=False)),
        ('level bar off for this computer', dict(f, hud=None), {k: v for k, v in dict(f, vol=56).items() if k != 'hud'}, ok),
        ('the first STATE of a session never shows it', None, f, ok),
        ('only the microphone changed', f, dict(f, mic_use=True), ok),
        ('only the name changed (another output at the same level)', f, dict(f, name='External Headphones'), ok),
        ('no volume control: a mute change shows "MUTED"', dict(V.NO_VOLUME, muted=False), dict(V.NO_VOLUME, muted=True),
         ok),
        ('another output with another level shows it', f, V.NO_MIC, ok),
        ('volume and mute controls gone (an HDMI output): no bar', f, V.NO_VOLUME, ok),
        ('sound turned off: no bar', f, V.OFF, ok),
    ]
    out = []
    for n, a, b, ctx in cases:
        a = None if a is None else {k: v for k, v in a.items() if v is not None}
        b = {k: v for k, v in b.items() if v is not None}
        out.append({'name': n, 'previous': a, 'state': b, 'context': ctx, 'level_bar': level_bar(a, b, ctx)})
    return {'cases': out}


# ---- confirmation, rate limit, reconciliation (README "Requests from the keyboard") -----------------------------

METHOD = {'vol': V.SET_VOLUME, 'muted': V.SET_MUTE, 'mic_muted': V.SET_MIC_MUTE}
ORDER = ('vol', 'muted', 'mic_muted')


class Ctl:
    def __init__(self):
        self.known = None      # the computer's last word: STATE, or an ok answer
        self.shown = None      # the volume only: what the slider shows (the toggles always show `known`)
        self.held = False      # the volume only: a finger is on the slider
        self.inflight = None   # the value of the request in flight
        self.waiting = None    # the value waiting to be sent

    def idle(self):
        return not self.held and self.inflight is None and self.waiting is None

    def queue(self, v):
        ref = self.inflight if self.inflight is not None else self.known
        self.waiting = None if v == ref else v


class Keyboard:
    def __init__(self, payload):
        self.c = {k: Ctl() for k in ORDER}
        self.mic = False
        self.state(payload)

    def state(self, p):
        self.mic = bool(p.get('mic'))
        vals = {'vol': p.get('vol'), 'muted': p.get('muted'), 'mic_muted': p.get('mic_muted') if self.mic else None}
        for k in ORDER:
            self.c[k].known = vals[k]
        self._sync()

    def down(self, v):
        vol = self.c['vol']
        if vol.known is None:
            return                   # no volume control: no target
        vol.held, vol.shown = True, v
        vol.queue(v)

    def move(self, v):
        vol = self.c['vol']
        if vol.held:
            vol.shown = v
            vol.queue(v)

    def up(self):
        vol = self.c['vol']
        if vol.held:
            vol.held = False
            self._sync()

    def tap(self, k):
        c = self.c[k]
        if c.known is None:
            return                   # no mute control, or no microphone: no target
        c.queue(not c.known)         # the opposite of what the computer reports; nothing changes on screen yet

    def tick(self):
        sent = []
        for k in ORDER:
            c = self.c[k]
            if c.inflight is None and c.waiting is not None:
                sent.append([METHOD[k], {'vol': c.waiting} if k == 'vol' else {'muted': c.waiting}])
                c.inflight, c.waiting = c.waiting, None
        return sent

    def answer(self, k, ans):
        c = self.c[k]
        if c.inflight is None:
            return None              # nobody waits for it (after a HELLO, or after its 1 s ran out): ignored
        asked = c.inflight
        c.inflight = None
        ok = ans.get('ok') is True
        if ok:
            if k == 'vol':
                self.c['vol'].known = ans.get('vol')
                self.c['muted'].known = ans.get('muted')
            elif k == 'muted':
                self.c['muted'].known = ans.get('muted')
            else:
                self.c['mic_muted'].known = ans.get('mic_muted')
        toast = None
        if not ok and c.idle():
            label = {'vol': 'Volume', 'muted': 'Mute' if asked else 'Unmute',
                     'mic_muted': 'Mic mute' if asked else 'Mic unmute'}[k]
            toast = '%s failed: %s' % (label, ans.get('reason', 'not accepted'))
        self._sync()
        return toast

    def hello(self):
        self.c = {k: Ctl() for k in ORDER}
        self.mic = False

    def _sync(self):
        vol = self.c['vol']
        if vol.idle():
            vol.shown = vol.known

    def step(self, op):
        kind, arg = op[0], op[1] if len(op) > 1 else None
        sent, toast = [], None
        if kind == 'state':
            self.state(arg)
        elif kind == 'down':
            self.down(arg)
        elif kind == 'move':
            self.move(arg)
        elif kind == 'up':
            self.up()
        elif kind == 'tap':
            self.tap(arg)
        elif kind == 'tick':
            sent = self.tick()
        elif kind == 'answer':
            toast = self.answer(arg, op[2])
        elif kind == 'err':
            toast = self.answer(arg, {'ok': False, 'reason': 'not accepted'})
        elif kind == 'timeout':
            toast = self.answer(arg, {'ok': False, 'reason': 'no reply'})
        elif kind == 'hello':
            self.hello()
        else:
            raise ValueError(kind)
        shown = {'vol': self.c['vol'].shown, 'muted': self.c['muted'].known, 'mic_muted': self.c['mic_muted'].known}
        return {'sent': sent, 'shown': shown, 'toast': toast}


def ok_vol(v, muted=False):
    return {'ok': True, 'vol': v, 'muted': muted}


def reconcile():
    full, muted = V.FULL, V.MUTED_LIVE
    cases = [
        ('drag: the thumb follows the finger; STATEs and answers never move it while the finger is down', full, [
            ['down', 60], ['tick'], ['move', 65], ['move', 70], ['state', dict(full, vol=60)], ['tick'],
            ['answer', 'vol', ok_vol(60)], ['tick'], ['up'], ['state', dict(full, vol=60)],
            ['answer', 'vol', ok_vol(70)], ['state', dict(full, vol=70)]]),
        ('the computer quantises the last value: its answer places the thumb', full, [
            ['down', 37], ['tick'], ['up'], ['answer', 'vol', ok_vol(38)]]),
        ('refused: back to the computer\'s level, with the toast', full, [
            ['down', 80], ['tick'], ['up'], ['answer', 'vol', {'ok': False, 'reason': 'refused'}]]),
        ('no answer within 1 s: back to the computer\'s level', full, [
            ['down', 20], ['tick'], ['up'], ['timeout', 'vol'], ['answer', 'vol', ok_vol(20)]]),
        ('an ERR answer reads "not accepted"', full, [
            ['down', 20], ['tick'], ['up'], ['err', 'vol']]),
        ('an intermediate refusal shows nothing; the last answer decides', full, [
            ['down', 60], ['tick'], ['move', 70], ['answer', 'vol', {'ok': False, 'reason': 'refused'}], ['up'],
            ['tick'], ['answer', 'vol', ok_vol(70)]]),
        ('a volume change while muted: the computer unmutes, its answer shows it', muted, [
            ['down', 40], ['tick'], ['answer', 'vol', ok_vol(40)], ['up']]),
        ('touch and release at the computer\'s level sends nothing', full, [
            ['down', 50], ['tick'], ['up'], ['tick']]),
        ('a change on the computer during the drag shows after the release', full, [
            ['down', 30], ['tick'], ['answer', 'vol', ok_vol(30)], ['state', dict(full, vol=90)], ['up']]),
        ('at most one request in flight; the newest value waits and replaces older ones', full, [
            ['down', 55], ['tick'], ['move', 60], ['move', 65], ['move', 70], ['tick'], ['tick'],
            ['answer', 'vol', ok_vol(55)], ['tick'], ['up'], ['answer', 'vol', ok_vol(70)]]),
        ('back to the value in flight: nothing more is sent', full, [
            ['down', 60], ['tick'], ['move', 70], ['move', 60], ['up'], ['tick'], ['answer', 'vol', ok_vol(60)],
            ['tick']]),
        ('no volume control: the band is no target', V.NO_VOLUME, [
            ['down', 40], ['tick']]),
        ('output mute: the glyph changes only with the answer', full, [
            ['tap', 'muted'], ['tick'], ['answer', 'muted', {'ok': True, 'muted': True}]]),
        ('output mute tapped twice before the answer: one request', full, [
            ['tap', 'muted'], ['tick'], ['tap', 'muted'], ['tick'], ['answer', 'muted', {'ok': True, 'muted': True}],
            ['tick']]),
        ('output mute refused by the computer', full, [
            ['tap', 'muted'], ['tick'], ['answer', 'muted', {'ok': False, 'reason': 'no mute control'}]]),
        ('output unmute without an answer', muted, [
            ['tap', 'muted'], ['tick'], ['timeout', 'muted']]),
        ('no mute control: the button is no target', V.NO_VOLUME, [
            ['tap', 'muted'], ['tick']]),
        ('microphone muted from the keyboard; its STATE follows', full, [
            ['tap', 'mic_muted'], ['tick'], ['state', dict(full, mic_use=True)],
            ['answer', 'mic_muted', {'ok': True, 'mic_muted': True}], ['state', dict(full, mic_muted=True)]]),
        ('microphone unmute not accepted', V.MIC_MUTED, [
            ['tap', 'mic_muted'], ['tick'], ['err', 'mic_muted']]),
        ('microphone mute refused', full, [
            ['tap', 'mic_muted'], ['tick'], ['answer', 'mic_muted', {'ok': False, 'reason': 'no microphone'}]]),
        ('no microphone: no button', V.NO_MIC, [
            ['tap', 'mic_muted'], ['tick']]),
        ('volume and mute in flight together', full, [
            ['down', 40], ['tap', 'muted'], ['tick'], ['up'], ['answer', 'muted', {'ok': True, 'muted': True}],
            ['answer', 'vol', ok_vol(40, True)]]),
        ('a HELLO drops what waits and the answers that follow', full, [
            ['down', 70], ['tick'], ['move', 80], ['hello'], ['answer', 'vol', ok_vol(70)], ['tick'],
            ['state', V.NO_MIC]]),
    ]
    out = []
    for name, start, ops in cases:
        kb = Keyboard(start)
        steps = [{'op': op, 'expect': kb.step(op)} for op in ops]
        out.append({'name': name, 'state': start, 'steps': steps})
    return {'cases': out}


# ---- the fake source (README "Fake source") ---------------------------------------------------------------------

def fake_source():
    return {'capability': {'level': 'full', 'reason': None},
            'output': dict(SPEAKERS),
            'input': dict(MIC),
            'mic_in_use': False,
            'refuse': None,
            'delay_ms': 0}


# ---- IPC ----------------------------------------------------------------------------------------------------------

def cap(level, reason, message, source, snap):
    out, inp = (snap or {}).get('output'), (snap or {}).get('input')
    flags = snap is not None
    return {'level': level, 'reason': reason, 'message': message, 'source': source,
            'volume': (out is not None and bool(out['volume_settable']) and out['volume'] is not None) if flags else None,
            'mute': (out is not None and bool(out['mute_settable']) and out['muted'] is not None) if flags else None,
            'microphone': (inp is not None) if flags else None}


def out_ipc(o, vol_override=None, **kw):
    vol = percent(o['volume']) if o.get('volume') is not None else None
    if vol_override is not None:
        vol = vol_override
    d = {'name': o['name'], 'transport': o['transport'], 'volume': vol, 'volume_settable': o['volume_settable'],
         'muted': o['muted'], 'mute_settable': o['mute_settable']}
    d.update(kw)
    return d


def in_ipc(i, in_use, **kw):
    d = {'name': i['name'], 'muted': i['muted'], 'mute_settable': i['mute_settable'], 'in_use': in_use}
    d.update(kw)
    return d


def sound(enabled, level_bar_on, capability, output, inp, device):
    return {'enabled': enabled, 'level_bar': level_bar_on, 'capability': capability, 'output': output,
            'input': inp, 'device': device}


def ipc_files():
    snap = {'output': SPEAKERS, 'input': MIC}
    cap_full = cap('full', None, None, 'macos', snap)
    dev = {'on': True, 'requests': 0}
    full = sound(True, True, cap_full, out_ipc(SPEAKERS), in_ipc(MIC, False), dev)
    return {
        'ipc_sound_get.json': {'params': None, 'result': full},
        'ipc_sound_get_off.json': {'params': None, 'result': sound(
            False, True, cap_full, None, None, {'on': False, 'requests': 0})},
        'ipc_sound_get_unavailable.json': {'params': None, 'result': sound(
            True, True, cap('unavailable', 'not_supported', 'Sound controls are not available on this system', 'none',
                            None), None, None, None)},
        'ipc_sound_get_hdmi.json': {'params': None, 'result': sound(
            True, False, cap('full', None, None, 'macos', {'output': HDMI, 'input': MIC}), out_ipc(HDMI),
            in_ipc(MIC, False), dev)},
        'ipc_sound_set_volume.json': {'params': {'volume': 35}, 'result': sound(
            True, True, cap_full, out_ipc(SPEAKERS, 35), in_ipc(MIC, False), dev)},
        'ipc_sound_set_volume_error.json': {
            'params': {'volume': 60},
            'error': {'code': -32602, 'message': 'the output has no volume control',
                      'data': {'key': 'volume', 'reason': 'no_volume_control'}}},
        'ipc_sound_set_mute.json': {'params': {'muted': True}, 'result': sound(
            True, True, cap_full, out_ipc(SPEAKERS, muted=True), in_ipc(MIC, False), dev)},
        'ipc_sound_set_mic_mute.json': {'params': {'muted': True}, 'result': sound(
            True, True, cap_full, out_ipc(SPEAKERS), in_ipc(MIC, False, muted=True), dev)},
        'ipc_sound_set_mic_mute_error.json': {
            'params': {'muted': True},
            'error': {'code': -32602, 'message': 'there is no microphone',
                      'data': {'key': 'muted', 'reason': 'no_microphone'}}},
        'ipc_sound_set_off_error.json': {
            'params': {'volume': 50},
            'error': {'code': -32602, 'message': 'sound controls are off for this computer',
                      'data': {'key': 'volume', 'reason': 'off'}}},
        'ipc_sound_set_unavailable_error.json': {
            'params': {'volume': 50},
            'error': {'code': -32003, 'message': 'sound controls are not available on this system',
                      'data': {'reason': 'not_supported'}}},
        'ipc_sound_notification.json': sound(True, True, cap_full, out_ipc(SPEAKERS, muted=True), in_ipc(MIC, True),
                                             {'on': True, 'requests': 3}),
    }


def outputs():
    out = {
        'state_full.json': frame('sound_state_full_req'),
        'state_muted_live.json': frame('sound_state_muted_live_req'),
        'state_mic_muted.json': frame('sound_state_mic_muted_req'),
        'state_no_mic.json': frame('sound_state_no_mic_req'),
        'state_no_volume.json': frame('sound_state_no_volume_req'),
        'state_use_unknown.json': frame('sound_state_use_unknown_req'),
        'state_off.json': frame('sound_state_off_req'),
        'state_longest.json': frame('sound_state_longest_req'),
        'set_volume.json': frame('sound_set_volume_req'),
        'set_volume_ok.json': frame('sound_set_volume_rsp'),
        'set_volume_refused.json': frame('sound_set_volume_refused_rsp'),
        'set_mute.json': frame('sound_set_mute_req'),
        'set_mute_ok.json': frame('sound_set_mute_rsp'),
        'set_mic_mute.json': frame('sound_set_mic_mute_req'),
        'set_mic_mute_ok.json': frame('sound_set_mic_mute_rsp'),
        'set_mic_mute_refused.json': frame('sound_set_mic_mute_refused_rsp'),
        'levels.json': levels(),
        'states.json': states(),
        'present.json': present_cases(),
        'reconcile.json': reconcile(),
        'level_bar.json': level_bar_cases(),
        'fake_source.json': fake_source(),
    }
    out.update(ipc_files())
    return {k: json.dumps(v, indent=2, ensure_ascii=False) + '\n' for k, v in out.items()}


def main():
    check = sys.argv[1:] == ['--check']
    bad = []
    for name, text in outputs().items():
        path = os.path.join(HERE, name)
        if check:
            try:
                with open(path, encoding='utf-8') as f:
                    if f.read() != text:
                        bad.append(name)
            except FileNotFoundError:
                bad.append(name)
        else:
            with open(path, 'w', encoding='utf-8') as f:
                f.write(text)
    if bad:
        sys.exit('stale: ' + ', '.join(bad))


if __name__ == '__main__':
    main()
