"""Cross-stack, sound (docs/contracts/sound/README.md "Cross-stack scenario (integration)"): the real m80d reads the
computer's sound from its fake source (`[sound] source = "fake"`, a JSON file this module writes, seeded from
`fixtures/fake_source.json`; never this Mac's volume, mute or microphone), sends channel 9 STATEs and applies the
keyboard's requests to the fake; the real sound-fw draws the entry point and the panel on Home (home-fw's corner seam
H3) and the level bar.

* speakers at 50 %, the microphone idle -> the first STATE within 2 s of the handshake, `dbg.sound` `on`, `vol` 50,
  and Home's frame the speaker glyph at 428, 24 (no microphone glyph);
* a tap on the target opens the panel (`dbg.home` `corner.panel`, Home in its widgets layout, the panel body
  200 high in place of the strip);
* a drag on the band from 50 to 80 -> the fake's `.requests` gains volume lines, the last 80, one per SET_VOLUME the
  keyboard sent, those spaced >= 100 ms on the keyboard's clock (see test_a_drag_from_50_to_80), and `sound.get`
  `output.volume` 80;
* the fake changed to muted -> `volx` on the entry point within 1 s; `mic_in_use` true -> the microphone glyph;
* 6 s without a touch -> the panel closes and the strip returns;
* with the panel closed, the fake's level changed to 30 -> the level bar on the Stats page, gone after 2 s;
  `m80ctl home set --sound-level off` -> no level bar; `m80ctl sound volume 40` -> `dbg.sound` `vol` 40 (and the fake
  got the request); `m80ctl home set --sound off` -> no entry point (and back on);
* a second m80d (another `host_id`, a fake with no microphone) linking -> the first computer's state is gone (B's
  output, level and no microphone) and the panel's microphone row is the "No microphone" one (no pill).

Runs on a card stack of its own (`private_card_stack`): A and B each with a fake sound file; both computers' profiles
have no wallpaper (`imaging set --ids ''` in the fixture), so Home is drawn over the theme's `bg` and the frame checks
read graphite's tokens; A's Home has one strip, so the panel visibly replaces a widget. Its WireTap also records
channel 9. Order matters within this file; nothing here restarts the session-wide stacks, so nothing is marked
`disruptive`."""
import json, os, re, shutil, sys, time

import numpy as np
import pytest

import harness
from harness import m80link
sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
from m80fw_util import theme_colors  # noqa: E402

CH_SOUND, STATE, SET_VOLUME = 9, 1, 2
FIX = os.path.join(harness.ROOT, 'docs', 'contracts', 'sound', 'fixtures')
TARGET = (428, 38)                                       # the corner target's middle (home_corner.h)
BAND_X, BAND_W, BAND_Y = 100, 348, 216                   # the slider band (screen), its middle line
NEUTRAL = (240, 152)                                     # on the panel, on no control (the OUTPUT label's row)
PILL_BOX = (360, 268, 448, 324)                          # the microphone pill's place
CORNER = (384, 0, 480, 80)
G = theme_colors('graphite')
B_OUTPUT = {'name': 'Studio Display Speakers', 'transport': 'usb', 'volume': 0.65, 'volume_settable': True,
            'muted': False, 'mute_settable': True}


def write_json(path, value):
    tmp = path + '.tmp'
    with open(tmp, 'w') as f:
        json.dump(value, f)
    os.replace(tmp, path)


class Fake:
    """The fake source's file (README "Fake source"). The source never rewrites it and a change of it wins over the
    requests it applied, so every write states the whole snapshot."""
    def __init__(self, path, seed):
        self.path, self.v = path, seed
        write_json(path, seed)

    def set(self, volume=None, muted=None, mic_in_use=None):
        out = dict(self.v['output'])
        if volume is not None: out['volume'] = volume
        if muted is not None: out['muted'] = muted
        self.v = dict(self.v, output=out, **({} if mic_in_use is None else {'mic_in_use': mic_in_use}))
        write_json(self.path, self.v)

    def requests(self):
        try:
            with open(self.path + '.requests') as f:
                return [json.loads(l) for l in f if l.strip()]
        except FileNotFoundError:
            return []


def hold(cs, svc):
    """The session's lit, still panel (harness.SESSION_POLICY + awake), through `svc`."""
    svc.ipc.call('power.set_policy', {'policy': harness.SESSION_POLICY})
    svc.ipc.call('power.override', {'mode': 'awake'})
    cs.wait(lambda: harness.lit_and_still(svc), 'device lit and still', timeout=60)


def plain_home(cs, svc):
    """No wallpaper for this computer: its profile synced, and then the device settled on it -- theme-fw selects no
    wallpaper, imaging-fw has nothing to draw (`failed`) and Home is laid out with no image (these follow the sync's
    activation by a few hundred ms, and Home's state before it may already read "no image": the other computer's)."""
    svc.ctl('imaging', 'set', '--ids', '')
    cs.synced(svc)
    no_image(cs, svc)


def no_image(cs, svc, widgets=None):
    def ok():
        if svc.get('dbg.theme')['wp'] is not None:
            return None
        i = svc.get('dbg.imaging')
        if (i['status'], i['shown']) != ('failed', None):
            return None
        h = svc.get('dbg.home')
        return h if h['bg'] == 'wallpaper' and not h['on_image'] and (
            widgets is None or [(w['kind'], w['y']) for w in h['widgets']] == widgets) else None
    h = cs.wait(ok, f'Home with no image{"" if widgets is None else f", widgets {widgets}"}')
    harness.run_for(cs.device, 300, 'the repaint')
    return h


@pytest.fixture(scope='module')
def ss(private_card_stack):
    fakes = harness.short_tempdir('m80xnf-')
    try:
        with open(os.path.join(FIX, 'fake_source.json')) as f:
            seed = json.load(f)                                  # built-in speakers at 50 %, the microphone idle
        fa = Fake(os.path.join(fakes, 'sound-a.json'), seed)
        fb = Fake(os.path.join(fakes, 'sound-b.json'), dict(seed, output=B_OUTPUT, input=None, mic_in_use=None))
        cfg = '[sound]\nsource = "fake"\nfake_file = "{}"\n'
        with private_card_stack(prefix='m80xn-', a_config=cfg.format(fa.path), b_config=cfg.format(fb.path)) as cs:
            cs.fa, cs.fb = fa, fb
            cs.tap.chans.add(CH_SOUND)
            cs.frames = []                       # (wall time, device ms, dir, method, payload) on channel 9
            cs.tap.on_frame = lambda d, f: cs.frames.append(
                (time.time(), harness.device_ms(cs.device), d, f['method'], f['payload'])) if (
                f['chan'] == CH_SOUND and f['kind'] == m80link.REQ) else None
            cs.use(cs.b)
            hold(cs, cs.b)
            plain_home(cs, cs.b)
            cs.use(cs.a)
            hold(cs, cs.a)
            plain_home(cs, cs.a)
            cs.a.ctl('home', 'set', '--strip', 'cpu,mem,gpu')
            cs.synced(cs.a)
            no_image(cs, cs.a, [('stats', 132)])
            yield cs
    finally:
        shutil.rmtree(fakes, ignore_errors=True)


def dbg(svc):
    return svc.get('dbg.sound')


def home(svc):
    return svc.get('dbg.home')


def sound_is(cs, svc, what, timeout=30, **want):
    return cs.wait(lambda: (lambda d: d if all(d[k] == v for k, v in want.items()) else None)(dbg(svc)),
                   f'dbg.sound {what}: {want}', timeout=timeout)


def states_since(cs, t_wall):
    """The STATEs the service sent the keyboard since wall time t_wall: [(wall, device ms, payload)]."""
    return [(w, ms, p) for w, ms, d, m, p in list(cs.frames) if d == 'h2d' and m == STATE and w >= t_wall]


def ink_box(img, box, rgb, tol=10):
    """The bounding box (screen, inclusive) of the pixels of colour rgb inside box, or None."""
    a = np.asarray(img.crop(box).convert('RGB'), dtype=np.int16)
    ys, xs = np.nonzero(np.abs(a - np.array(rgb, dtype=np.int16)).max(axis=2) <= tol)
    return None if not len(xs) else (box[0] + xs.min(), box[1] + ys.min(), box[0] + xs.max(), box[1] + ys.max())


def count(img, box, rgb, tol=2):
    a = np.asarray(img.crop(box).convert('RGB'), dtype=np.int16)
    return int((np.abs(a - np.array(rgb, dtype=np.int16)).max(axis=2) <= tol).sum())


def band_x(v):
    """A screen x on the band where the finger chooses v."""
    return BAND_X + round(v * BAND_W / 100)


def show(cs, svc, screen):
    svc.ipc.call('settings.set', {'key': 'dbg.screen', 'value': screen})
    cs.wait(lambda: svc.get('dbg.screen') == screen, f'the {screen} page')
    harness.run_for(cs.device, 400, 'the page drawn')


def poll(cs, cond, what, timeout=10):
    """cond() every ~50 ms until true (`timeout` in device time): for the timed checks below."""
    return harness.wait_until(cond, timeout, what, cs.diagnostics, interval=0.05,
                              clock=lambda: harness.device_ms(cs.device) / 1000)


def frame_shows(cs, cond, what, timeout=5):
    """The panel's frame (PIL) once cond(img) holds (harness.wait_frame: it trails dbg.* by a render)."""
    return harness.wait_frame(cs, lambda img: None if cond(img) else 'not yet', what, timeout)


def speaker_at_428_24(img):
    spk = ink_box(img, CORNER, G['text-2'])                  # volu, 28 px at 428, 24
    return spk is not None and 428 <= spk[0] and spk[2] <= 455 and 24 <= spk[1] and spk[3] <= 51


def no_toast(cs, svc):
    cs.wait(lambda: svc.get('dbg.settings').get('toast') is None, 'no toast on screen')


class State:
    pill = None                # surface-2 pixels in the pill's place with A's microphone


# ------------------------------------------------------------------------------------------------ scenarios
def test_the_entry_point_shows_the_computers_sound(ss):
    cs, a = ss, ss.a
    linked_ms = a.link()['device']['linked_at_ms']
    first = cs.wait(lambda: next((s for s in states_since(cs, linked_ms / 1000 - 0.2) if s[2].get('on')), None),
                    "the session's first STATE")
    took = first[0] - linked_ms / 1000
    assert took <= 2, f'the first STATE {took:.2f} s after the handshake'
    d = sound_is(cs, a, 'A at 50 %', on=True, vol=50)
    assert (d['muted'], d['name'], d['mic'], d['mic_muted'], d['mic_use'], d['hud'], d['entry'], d['mic_glyph']) == (
        False, 'MacBook Pro Speakers', True, False, False, True, 'volu', None), d
    s = a.ipc.call('sound.get')
    assert (s['enabled'], s['capability']['source'], s['output']['volume'], s['device']['on']) == (True, 'fake', 50,
                                                                                                  True), s
    h = home(a)
    assert h['corner'] == {'id': 'sound_entry', 'visible': True, 'panel': False}, h
    assert [(w['kind'], w['y']) for w in h['widgets']] == [('stats', 132)] and h['on_image'] is False, h
    img = frame_shows(cs, speaker_at_428_24, 'the speaker at 428, 24')
    spk = ink_box(img, CORNER, G['text-2'])
    assert ink_box(img, CORNER, G['warn']) is None                                           # no microphone glyph
    print(f'\nfirst STATE {took:.2f} s after the handshake; speaker ink {spk}')


def test_a_tap_on_the_target_opens_the_panel(ss):
    cs, a = ss, ss.a
    r0 = home(a)['repaints']
    harness.tap(cs.device, *TARGET)
    h = cs.wait(lambda: (lambda h: h if h['corner']['panel'] else None)(home(a)), 'the panel open')
    assert h['state'] == 'widgets' and h['repaints'] == r0 + 1, h
    assert dbg(a)['panel'] is True
    # the body from y 132, 200 high (no further row), the hairline above the microphone row
    img = frame_shows(cs, lambda img: (img.getpixel((240, 140))[:3], img.getpixel((240, 329))[:3],
                                       img.getpixel((240, 336))[:3], img.getpixel((240, 260))[:3]) == (
        G['surface'], G['surface'], G['bg'], G['line']), 'the panel body 200 high')
    State.pill = count(img, PILL_BOX, G['surface-2'])
    assert State.pill > 500, State.pill                                # A has a microphone: the MUTE pill
    print(f'\npanel open: dbg.home {h}')


def test_a_drag_from_50_to_80(ss):
    """The finger goes down on 50 and moves to 80 in 20 steps over 1 s of device time, rests 100 ms and lifts (played
    by the pump on the device's clock, harness.glide). Spacing: the keyboard sends at most one SET_VOLUME per 100 ms
    tick of its own clock (and one in flight); they are timed where they leave the emulated device (the pump hands UART
    bytes to the bridge every 5 ms of device time, so two sends a tick apart are seen 95-105 ms apart), not by the
    fake's `t_ms` (host wall clock): the emulator runs faster than real time while it catches up on lag, so wall gaps
    say nothing about the keyboard's rate limit (seen: 59 ms between two lines whose sends were 110 ms apart)."""
    cs, a = ss, ss.a
    n_req, t_wall = len(cs.fa.requests()), time.time()
    x0, x1, steps = band_x(50), band_x(80), 20
    path = [(0, (x0, BAND_Y))] + [(40 + 50 * i, (x0 + (x1 - x0) * i // steps, BAND_Y)) for i in range(1, steps + 1)]
    t_down, t_up = harness.glide(cs.device, path + [(40 + 50 * steps + 100, None)])
    d = sound_is(cs, a, 'the drag answered', vol=80, thumb=80, pending=[])
    s = cs.wait(lambda: (lambda s: s if s['output']['volume'] == 80 else None)(a.ipc.call('sound.get')),
                'sound.get output.volume 80')
    reqs = cs.fa.requests()[n_req:]
    sent = [(ms, p['vol']) for w, ms, dr, m, p in list(cs.frames) if dr == 'd2h' and m == SET_VOLUME and w >= t_wall]
    assert reqs and all(r['req'] == 'volume' for r in reqs) and reqs[-1]['value'] == 80, reqs
    assert [r['value'] for r in reqs] == [v for _, v in sent], (reqs, sent)    # one line per request sent
    drag_ms = t_up - t_down
    assert 2 <= len(sent) <= 1 + drag_ms // 100 + 1, (len(sent), drag_ms)
    gaps = [b[0] - a_[0] for a_, b in zip(sent, sent[1:])]
    assert all(g >= 95 for g in gaps), gaps
    host_gaps = [b['t_ms'] - a_['t_ms'] for a_, b in zip(reqs, reqs[1:])]
    assert (d['muted'], s['output']['muted']) == (False, False)
    assert a.get('dbg.settings').get('toast') is None
    print(f'\ndrag {drag_ms:.0f} ms: {len(sent)} SET_VOLUME {[v for _, v in sent]}, keyboard gaps '
          f'{[round(g) for g in gaps]} ms, fake t_ms gaps {host_gaps} ms')


def test_the_computer_muted_shows_volx_within_1_s(ss):
    cs, a = ss, ss.a
    t_wall = time.time()
    cs.fa.set(volume=0.8, muted=True)
    st = cs.wait(lambda: next((s for s in states_since(cs, t_wall) if s[2].get('muted') is True), None),
                 'a STATE with muted')
    assert st[0] - t_wall <= 1, f'the STATE {st[0] - t_wall:.2f} s after the change'
    d = sound_is(cs, a, 'volx', entry='volx', muted=True, vol=80)
    frame_shows(cs, lambda img: ink_box(img, CORNER, G['text-2']) is None and ink_box(img, (420, 16, 464, 60),
                                                                                       G['muted']) is not None,
                'volx in muted, no volu')
    print(f'\nmuted: the STATE {st[0] - t_wall:.2f} s after the file changed')


def test_the_microphone_in_use_shows_its_glyph(ss):
    cs, a = ss, ss.a
    cs.fa.set(volume=0.8, muted=True, mic_in_use=True)
    d = sound_is(cs, a, 'mic in use', mic_use=True, mic_glyph='mic')
    def mic_at_392_28(img):                                                   # 20 px at 392, 28
        mic = ink_box(img, CORNER, G['warn'])
        return mic is not None and 392 <= mic[0] and mic[2] <= 411 and 28 <= mic[1] and mic[3] <= 47
    frame_shows(cs, mic_at_392_28, 'the microphone glyph at 392, 28')
    assert a.ipc.call('sound.get')['input']['in_use'] is True


def test_six_seconds_without_a_touch_close_the_panel(ss):
    """A touch on the panel restarts its 6 s; then nothing: the panel closes 6 s after that touch's release (timed by
    the device's own log of Home's layout change, 6.0-6.5 s: the release is read within 30 ms, the timer checked every
    250 ms) and the strip returns."""
    cs, a = ss, ss.a
    n = len(cs.device.uart_lines())
    if not home(a)['corner']['panel']:
        t_up = harness.tap(cs.device, *TARGET)
    else:
        t_up = harness.tap(cs.device, *NEUTRAL)
    cs.wait(lambda: not home(a)['corner']['panel'], 'the panel closed', timeout=15)
    h = cs.wait(lambda: (lambda h: h if [(w['kind'], w['y']) for w in h['widgets']] == [('stats', 132)] else None)(
        home(a)), 'the strip back')
    assert h['state'] == 'widgets' and dbg(a)['panel'] is False, h
    layouts = [(int(m.group(1)), m.group(2)) for l in cs.device.uart_lines()[n:]
               for m in [re.search(r'^I \((\d+)\) home: layout (.*)$', l)] if m]
    closed = [t for t, what in layouts if t > t_up and 'corner panel' not in what]
    assert closed, layouts
    assert 6000 <= closed[0] - t_up <= 6500, (t_up, layouts)


def test_the_level_bar_on_the_stats_page_for_2_s(ss):
    cs, a = ss, ss.a
    no_toast(cs, a)
    show(cs, a, 'stats')
    t_wall = time.time()
    cs.fa.set(volume=0.3, muted=False, mic_in_use=True)
    st = cs.wait(lambda: next((s for s in states_since(cs, t_wall) if s[2].get('vol') == 30), None), 'the STATE 30')
    seen = []                                  # (device ms since the STATE before / after the read, level_bar)
    def read():
        before = harness.device_ms(cs.device)
        lb = dbg(a)['level_bar']
        seen.append((before - st[1], harness.device_ms(cs.device) - st[1], lb))
        return lb
    bar = (64, 432, 372, 440)
    poll(cs, lambda: read() == '30%', 'the level bar shown')
    frame_shows(cs, lambda img: ink_box(img, bar, G['accent']) is not None, 'the level bar drawn', timeout=2)
    poll(cs, lambda: read() is None, 'the level bar gone')
    first = next(i for i, s in enumerate(seen) if s[2] == '30%')
    assert set(s[2] for s in seen) <= {None, '30%'}, seen
    # held 2 s after the change, and gone after them (bounds a late read cannot fake: a read of None proves "gone by
    # its end", a read of 30% "still there at its start")
    assert all(after >= 2000 for before, after, lb in seen[first:] if lb is None), seen
    assert all(before <= 2600 for before, after, lb in seen if lb == '30%'), seen
    frame_shows(cs, lambda img: ink_box(img, bar, G['accent']) is None, 'the level bar removed', timeout=2)


def test_sound_level_off_shows_no_level_bar(ss):
    cs, a = ss, ss.a
    assert a.ctl('home', 'set', '--sound-level', 'off')['sound_level'] is False
    try:
        sound_is(cs, a, 'hud off', hud=False)
        cs.fa.set(volume=0.35, muted=False, mic_in_use=True)
        sound_is(cs, a, 'vol 35', vol=35)
        t0, bars = harness.device_ms(cs.device), []
        poll(cs, lambda: bars.append(dbg(a)['level_bar']) or harness.device_ms(cs.device) - t0 >= 2500,
             '2.5 s of level-bar reads')
        assert set(bars) == {None}, bars
    finally:
        assert a.ctl('home', 'set', '--sound-level', 'on')['sound_level'] is True
    sound_is(cs, a, 'hud on', hud=True)


def test_m80ctl_sound_volume_sets_the_level(ss):
    cs, a = ss, ss.a
    n = len(cs.fa.requests())
    s = a.ctl('sound', 'volume', '40')
    assert (s['output']['volume'], s['output']['muted']) == (40, False), s
    assert [(r['req'], r['value']) for r in cs.fa.requests()[n:]] == [('volume', 40)]
    sound_is(cs, a, 'vol 40', vol=40)
    cs.wait(lambda: dbg(a)['level_bar'] == '40%', 'the level bar for a change made from m80ctl')


def test_sound_off_takes_the_entry_point_away(ss):
    cs, a = ss, ss.a
    show(cs, a, 'home')
    cs.wait(lambda: dbg(a)['level_bar'] is None, 'no level bar')
    assert home(a)['corner']['visible'] is True
    assert a.ctl('home', 'set', '--sound', 'off')['sound'] is False
    try:
        sound_is(cs, a, 'off', on=False, entry='hidden')
        cs.wait(lambda: home(a)['corner'] == {'id': 'sound_entry', 'visible': False, 'panel': False}, 'no target')
        frame_shows(cs, lambda img: count(img, (392, 10, 464, 66), G['bg'], tol=0) == 72 * 56, 'an empty corner')
        s = a.ipc.call('sound.get')
        assert (s['enabled'], s['output'], s['input'], s['device']['on']) == (False, None, None, False), s
    finally:
        assert a.ctl('home', 'set', '--sound', 'on')['sound'] is True
    sound_is(cs, a, 'on again', on=True, entry='volu', vol=40)
    cs.wait(lambda: home(a)['corner']['visible'] is True, 'the target back')


def test_another_computer_without_a_microphone(ss):
    cs, a, b = ss, ss.a, ss.b
    cs.use(b)
    hold(cs, b)
    d = sound_is(cs, b, "B's state", on=True, name=B_OUTPUT['name'])
    assert (d['vol'], d['muted'], d['mic'], d['mic_muted'], d['mic_use'], d['entry'], d['mic_glyph']) == (
        65, False, False, None, None, 'volu', None), d
    assert b.ipc.call('sound.get')['input'] is None
    show(cs, b, 'home')
    harness.tap(cs.device, *TARGET)
    cs.wait(lambda: home(b)['corner']['panel'], "B's panel open")
    # the panel with its microphone row (the hairline above it) but no pill there: "No microphone"
    frame_shows(cs, lambda img: img.getpixel((240, 260))[:3] == G['line'] and img.getpixel((240, 140))[:3] == G[
        'surface'] and count(img, PILL_BOX, G['surface-2']) < 10, "B's panel without a microphone pill")
    assert State.pill > 500, State.pill
    harness.tap(cs.device, *TARGET)
    cs.wait(lambda: not home(b)['corner']['panel'], "B's panel closed")
