"""Cross-stack, media (docs/contracts/media/README.md "Cross-stack scenario (integration)"): the real m80d reads now
playing from its fake source (`[media] source = "fake"`, a JSON file this module writes; never this Mac's media),
processes the artwork, puts both files on the emulated card through the files channel and sends channel 8 STATEs; the
real media-fw draws the widget on Home (home-fw) over the artwork (imaging-fw), and its buttons reach the fake.

* a playing track with a PNG artwork -> the card holds the cover (14,124 bytes) and the background (460,812 bytes),
  each named by its SHA-256, uploaded cover first, and no STATE names them before the background's WRITE_END was
  answered; `dbg.media` shows `full` with that track; Home's frame shows the widget at y 132-352 over the artwork
  (the picture's pixels outside the panel, the panel at 46 % of image.panel over it, the clock in image.text). The
  contract's "within 2 s": the texts reach the device (as `no_artwork`) within 2 s; `full` follows the background's
  upload, which needs >= 5 s of device time on the emulated 921,600-baud UART1 (measured ~8 s), so it is waited for;
* a tap on next in the emulator -> the fake's `.commands` gains `{"cmd": "next"}`;
* `"can": ["play_pause"]` -> `dbg.media` `can` ["play_pause"], previous and next in another look (the disabled one),
  play/pause unchanged, and a tap on next adds nothing to `.commands` and shows no toast; no `can` again -> all three
  enabled and drawn as before;
* paused -> the play glyph, the elapsed time stops;
* a second m80d (another `host_id`, nothing playing) linking -> the device discards the first one's state (no widget,
  the wallpaper behind Home); the first one again -> its state back, its files found on the card (no upload);
* `m80ctl home set --media off` -> `absent`, and Home back to the wallpaper in one full repaint.

Not covered here: "the fake power source reporting `locked`" -- m80d has no fake idle source (`[power] idle_source`
is "system" or "none", and "system" would read this Mac's own lock state), so the locked path is left to the service
tests; the media-off step checks the same device path (`absent` -> Home back to the wallpaper in one repaint).

Runs on a card stack of its own (`private_card_stack`); its WireTap also records channel 8. Order matters within this
file; nothing here restarts the session-wide stacks, so nothing is marked `disruptive`."""
import hashlib, json, os, shutil, sys, time

import numpy as np
import pytest

import harness
from harness import CH_FILES, WRITE_BEGIN, WRITE_END, m80link
sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
from test_m80fw_theme_seam import Flushes, full_passes  # noqa: E402  (the emulator's flush recorder)

CH_MEDIA, STATE = 8, 1
COVER_BYTES, BG_BYTES = 14_124, 460_812                 # 84 x 84 and 480 x 480, fmt 0 (imaging contract "Sizes")
PANEL = (16, 132, 464, 352)                             # the large panel on Home
BUTTONS = {'previous': (84, 280, 168, 336), 'play_pause': (180, 280, 300, 336), 'next': (312, 280, 396, 336)}
TRACK = {'app_id': 'com.apple.Music', 'title': 'Harbour Lights', 'artist': 'The Paper Lanterns',
         'album': 'Low Tide at Noon'}
DUR_MS, POS_MS = 238_000, 30_000
# outside the panel and Home's text in the widgets layout (clock y 16-94, date line y 100-120): the picture itself
OUTSIDE = [(x, y) for x in (4, 120, 240, 360, 475) for y in (365, 400, 440, 470)] + [(4, 200), (475, 200)]
# inside the panel, in its side margins (nothing of the widget's there): image.panel at 46 % over the picture
MARGIN = [(x, y) for x in (22, 457) for y in (180, 250, 320)]
# the idle layout's free areas (tests/crossstack/test_imaging.py SAMPLES)
IDLE = [(x, y) for x in (10, 130, 350, 470) for y in (60, 110, 320, 345)]
PANEL_RGB, PANEL_OPA = (8, 8, 8), 117                   # ui_tokens.h UI_IMAGE_PANEL, 46 %


def write_json(path, value):
    tmp = path + '.tmp'
    with open(tmp, 'w') as f:
        json.dump(value, f)
    os.replace(tmp, path)


def artwork_png(path):
    """A busy 600 x 600 PNG (as a player would give it)."""
    from PIL import Image
    y, x = np.mgrid[0:600, 0:600].astype(np.uint32)
    rgb = np.stack([(x * 3) ^ (y * 2), (x * y >> 5) + 60, (y * 5) ^ (x >> 1)], -1) & 0xFF
    Image.fromarray(rgb.astype(np.uint8), 'RGB').save(path, 'PNG')
    return path


def hold(cs, svc):
    """The session's lit, still panel (harness.SESSION_POLICY + awake), through `svc`."""
    svc.ipc.call('power.set_policy', {'policy': harness.SESSION_POLICY})
    svc.ipc.call('power.override', {'mode': 'awake'})
    cs.wait(lambda: harness.lit_and_still(svc), 'device lit and still', timeout=60)


class Fake:
    """The fake source's file (README "Fake source"): the session in it and the commands it received."""
    def __init__(self, path, art):
        self.path, self.art, self.t0 = path, art, harness.now_ms()
        self.now = None

    def play(self, **kw):
        """The track playing since t0 from POS_MS at rate 1 (the same timeline at every write: no seek)."""
        self.now = dict(TRACK, playing=True, artwork_path=self.art,
                        timeline={'duration_ms': DUR_MS, 'position_ms': POS_MS, 'at_unix_ms': self.t0, 'rate': 1.0},
                        **kw)
        write_json(self.path, {'now': self.now})

    def pause(self):
        at = harness.now_ms()
        self.now = dict(self.now, playing=False,
                        timeline={'duration_ms': DUR_MS, 'position_ms': POS_MS + at - self.t0, 'at_unix_ms': at,
                                  'rate': 0.0})
        write_json(self.path, {'now': self.now})

    def set_can(self, can):
        self.now = {k: v for k, v in self.now.items() if k != 'can'}
        if can is not None:
            self.now['can'] = can
        write_json(self.path, {'now': self.now})

    def commands(self):
        try:
            with open(self.path + '.commands') as f:
                return [json.loads(l)['cmd'] for l in f if l.strip()]
        except FileNotFoundError:
            return []


@pytest.fixture(scope='module')
def ms(private_card_stack):
    fakes = harness.short_tempdir('m80xmf-')
    try:
        fa, fb = os.path.join(fakes, 'media-a.json'), os.path.join(fakes, 'media-b.json')
        write_json(fa, {'now': None})
        write_json(fb, {'now': None})                                # B: nothing plays on that computer
        cfg = '[media]\nsource = "fake"\nfake_file = "{}"\n'
        with private_card_stack(prefix='m80xm-', a_config=cfg.format(fa), b_config=cfg.format(fb)) as cs:
            cs.tap.chans.add(CH_MEDIA)
            cs.states = []                       # (wall time, payload) of each STATE the service sent the device
            cs.tap.on_frame = lambda d, f: cs.states.append((time.monotonic(), f['payload'])) if (
                d == 'h2d' and f['chan'] == CH_MEDIA and f['kind'] == m80link.REQ and f['method'] == STATE) else None
            cs.fake = Fake(fa, artwork_png(os.path.join(fakes, 'cover.png')))
            cs.use(cs.a)
            hold(cs, cs.a)
            yield cs
    finally:
        shutil.rmtree(fakes, ignore_errors=True)


def dbg_media(svc):
    return svc.get('dbg.media')


def media_ui(svc):
    return svc.get('dbg.media_ui')


def toast(svc):
    return svc.get('dbg.settings').get('toast')


def media_is(cs, svc, what, **want):
    return cs.wait(lambda: (lambda d: d if all(d[k] == v for k, v in want.items()) else None)(dbg_media(svc)),
                   f'dbg.media {what}: {want}')


def home_is(cs, svc, widgets, **want):
    def ok():
        d = svc.get('dbg.home')
        got = [(w['kind'], w['y'], w['h']) for w in d['widgets']]
        return d if got == widgets and all(d[k] == v for k, v in want.items()) else None
    return cs.wait(ok, f'dbg.home widgets {widgets} {want}')


def artwork_shown(cs, svc, bg):
    """Home shows the media widget over the artwork `bg` (hex): imaging-fw has it drawn (not merely asked for), then
    400 ms of device time for the repaint; returns dbg.home. (A session's first STATE may be no_artwork until the
    service has STATed the files, and the full one follows: two repaints, by design.)"""
    cs.wait(lambda: (lambda i: i['shown'] == bg and i['status'] == 'ready')(svc.get('dbg.imaging')),
            f'imaging-fw shows the artwork {bg[:12]}')
    h = home_is(cs, svc, [('media', 132, 220)], state='widgets', bg='artwork', on_image=True)
    harness.run_for(cs.device, 400, 'the repaint')
    return h


def rgb(w):
    r5, g6, b5 = int(w) >> 11, (int(w) >> 5) & 63, int(w) & 31
    return (r5 << 3) | (r5 >> 2), (g6 << 2) | (g6 >> 4), (b5 << 3) | (b5 >> 2)


def crops(f):
    """The three buttons in a frame (RGB565 words)."""
    return {n: f[y0:y1, x0:x1].copy() for n, (x0, y0, x1, y1) in BUTTONS.items()}


def buttons_drawn(cs, what, same=(), changed=(), ref=None):
    """Wait until the frame's buttons `same` are drawn exactly as in `ref` (crops) and those in `changed` are not
    (harness.wait_frame: the frame trails dbg.* by a render); returns the frame's crops."""
    def check(f):
        c = crops(f)
        bad = [n for n in same if not np.array_equal(c[n], ref[n])] + [
            n for n in changed if np.array_equal(c[n], ref[n])]
        return None if not bad else f'not as expected: {bad}'
    return crops(harness.wait_frame(cs, check, what, words=True))


def frame_now(cs):
    with cs.device.locked() as kb:
        return harness.frame_words(kb)


def file_answered(tap, mark, path):
    """Index in the tap log of the device's answer to the WRITE_END that completed `path`'s upload, or None."""
    begin = next((e for e in tap.since(mark, 'h2d', CH_FILES, m80link.REQ, WRITE_BEGIN)
                  if isinstance(e[6], dict) and e[6].get('path') == path), None)
    if begin is None:
        return None
    end = next((e for e in tap.since(begin[0], 'h2d', CH_FILES, m80link.REQ, WRITE_END) if e[7] == begin[7]), None)
    if end is None:
        return None
    rsp = next((e for e in tap.since(end[0], 'd2h', CH_FILES, m80link.RSP, WRITE_END)
                if e[4] == end[4] and e[7] == end[7]), None)
    return rsp and rsp[0]


class State:
    cover = bg = None          # hex of the two files
    enabled = None             # the buttons' crops with all three enabled


# ------------------------------------------------------------------------------------------------ scenarios
def test_a_playing_track_with_artwork_shows_full_over_its_artwork(ms):
    cs, a = ms, ms.a
    g = a.ipc.call('media.get')
    assert (g['enabled'], g['capability']['source'], g['form'], g['why']) == (True, 'fake', 'absent',
                                                                             'nothing_playing'), g
    mark, n_states = cs.tap.mark(), len(cs.states)
    t_wall, t_dev = time.monotonic(), harness.device_ms(cs.device)
    cs.fake.play()
    # the texts go out on time, as no_artwork, while the files upload (README "Artwork": uploads never delay a STATE):
    # timed where the STATE enters the emulated device (wall clock: the fake's 200 ms poll and the 500 ms new-track
    # hold are the service's own timers)
    first = cs.wait(lambda: next((s for s in cs.states[n_states:] if s[1].get('title') == TRACK['title']), None),
                    'a STATE with the track')
    texts_wall = first[0] - t_wall
    assert first[1]['form'] == 'no_artwork' and texts_wall <= 2, (texts_wall, first)
    media_is(cs, a, 'the texts', title=TRACK['title'])
    # `full` once both files are on the card: the background's 460,812 bytes cross the emulated UART1 (921,600
    # baud, emu/periph/uart.py: >= 5 s of device time by the line rate alone), so the contract's "within 2 s" is
    # not checkable on this link (its open point 5: the upload time is to be measured on hardware)
    d = cs.wait(lambda: (lambda d: d if d['shown'] == 'full' else None)(dbg_media(a)), 'dbg.media full', timeout=120)
    took_wall, took_dev = time.monotonic() - t_wall, (harness.device_ms(cs.device) - t_dev) / 1000
    print(f'\nfake file written -> the no_artwork STATE with the texts reached the device: {texts_wall:.2f} s wall; '
          f'dbg.media full: {took_wall:.2f} s wall, {took_dev:.2f} s device time')
    # (`app` is the transport-only head's: channel.md, ignored in the other forms)
    assert (d['form'], d['playing'], d['artist'], d['source'], d['dur_ms'], d['cover_ok'], d['bg_ok']) == (
        'full', True, TRACK['artist'], 'MUSIC', DUR_MS, True, True), d
    art = a.ipc.call('media.get')['now']['artwork']
    assert (d['cover'], d['bg']) == (art['cover'], art['background']), (d, art)
    State.cover, State.bg = d['cover'], d['bg']

    card = cs.card()
    cover, bg = card[f'/cache/media/{d["cover"]}'], card[f'/cache/media/{d["bg"]}']
    assert (len(cover), len(bg)) == (COVER_BYTES, BG_BYTES)
    assert (hashlib.sha256(cover).hexdigest(), hashlib.sha256(bg).hexdigest()) == (d['cover'], d['bg'])
    cpath, bpath = f'/cache/media/{d["cover"]}', f'/cache/media/{d["bg"]}'
    assert cs.tap.uploads(mark) == [cpath, bpath], cs.tap.uploads(mark)          # the cover first
    done = file_answered(cs.tap, mark, bpath)
    fulls = [e for e in cs.tap.requests(mark, CH_MEDIA, STATE) if e[6].get('form') == 'full']
    assert done is not None and fulls and fulls[0][0] > done, (done, [e[0] for e in fulls])
    assert all(e[6].get('form') != 'full' for e in cs.tap.requests(mark, CH_MEDIA, STATE) if e[0] < done)

    h = artwork_shown(cs, a, d['bg'])
    pic = harness.m80i_words(bg)
    assert int((pic[16:94, 16:464] == 0xFFFF).sum()) == 0          # (no white in the darkened artwork's clock band)

    def over_the_artwork(f):
        bad = [(x, y, int(f[y, x]), int(pic[y, x])) for x, y in OUTSIDE if f[y, x] != pic[y, x]]
        if bad:
            return f'outside the panel: (x, y, shown, artwork) {bad}'
        off = []
        for x, y in MARGIN:
            want = tuple((p * PANEL_OPA + q * (255 - PANEL_OPA)) / 255 for p, q in zip(PANEL_RGB, rgb(pic[y, x])))
            got = rgb(f[y, x])
            if any(abs(g_ - w_) > 8 for g_, w_ in zip(got, want)):
                off.append((x, y, got, tuple(round(v) for v in want)))
        if off:
            return f'the panel over the artwork: (x, y, shown, image.panel 46 % over it) {off}'
        white = int((f[16:94, 16:464] == 0xFFFF).sum())
        return None if white > 200 else f'the clock not in image.text ({white} white pixels)'
    harness.wait_frame(cs, over_the_artwork, 'the widget over the artwork, the on-image set', words=True)
    print(f'Home: {h}')


def test_a_tap_on_next_reaches_the_fake(ms):
    cs, a = ms, ms.a
    State.enabled = crops(frame_now(cs))           # (the frame checked by the previous scenario)
    n, cmds = dbg_media(a)['commands'], cs.fake.commands()
    assert media_ui(a)['enabled'] == ['previous', 'play_pause', 'next']
    harness.tap(cs.device, *centre(BUTTONS['next']))
    cs.wait(lambda: cs.fake.commands()[len(cmds):] == ['next'], 'the fake received next')
    cs.wait(lambda: dbg_media(a)['commands'] == n + 1, 'dbg.media counts the command')
    harness.run_for(cs.device, 1000, 'the answer shown')
    assert toast(a) is None and media_ui(a)['inflight'] == 0


def centre(box):
    x0, y0, x1, y1 = box
    return (x0 + x1) // 2, (y0 + y1) // 2


def test_can_play_pause_only_disables_previous_and_next(ms):
    cs, a = ms, ms.a
    cs.fake.set_can(['play_pause'])
    media_is(cs, a, 'can', can=['play_pause'], shown='full')
    cs.wait(lambda: media_ui(a)['enabled'] == ['play_pause'], 'dbg.media_ui enabled play_pause only')
    buttons_drawn(cs, 'previous and next in another look, play/pause unchanged', same=['play_pause'],
                  changed=['previous', 'next'], ref=State.enabled)
    n, cmds = dbg_media(a)['commands'], cs.fake.commands()
    harness.press(cs.device, *centre(BUTTONS['next']))
    try:
        harness.run_for(cs.device, 300, 'a finger on next')
        assert media_ui(a)['pressed'] == -1                                       # no pressed look
    finally:
        harness.lift(cs.device)
    harness.run_for(cs.device, 1500, '1.5 s after the tap')
    assert cs.fake.commands() == cmds and dbg_media(a)['commands'] == n and toast(a) is None


def test_no_can_again_enables_all_three(ms):
    cs, a = ms, ms.a
    cs.fake.set_can(None)
    media_is(cs, a, 'no can', can=None, shown='full')
    cs.wait(lambda: media_ui(a)['enabled'] == ['previous', 'play_pause', 'next'], 'all three enabled')
    buttons_drawn(cs, 'all three drawn enabled again', same=list(BUTTONS), ref=State.enabled)


def test_paused_shows_the_play_glyph_and_the_elapsed_time_stops(ms):
    cs, a = ms, ms.a
    cs.fake.pause()
    d = media_is(cs, a, 'paused', playing=False, shown='full')
    cs.wait(lambda: media_ui(a)['pp'] == 'play', 'the play glyph')
    buttons_drawn(cs, 'play/pause redrawn (the play glyph)', same=['previous', 'next'], changed=['play_pause'],
                  ref=State.enabled)
    e1, u1 = dbg_media(a)['elapsed_ms'], media_ui(a)['elapsed']
    harness.run_for(cs.device, 2500, '2.5 s of device time')
    e2, u2 = dbg_media(a)['elapsed_ms'], media_ui(a)['elapsed']
    assert (e2, u2) == (e1, u1), ((e1, u1), (e2, u2))
    assert d['rate'] == 0 and abs(e1 - (a.ipc.call('media.get')['now']['position_ms'])) < 3000, (d, e1)


def test_another_computer_linking_discards_the_state(ms):
    """B (nothing plays there) links: no media state on the keyboard, Home over the wallpaper again. A again: its
    state back with the same files, found on the card (STAT) and not uploaded again."""
    cs, a, b = ms, ms.a, ms.b
    cs.use(b)
    hold(cs, b)
    d = media_is(cs, b, 'absent', form='absent', shown='absent', title=None)
    assert d['cover'] is None and d['bg'] is None, d
    home_is(cs, b, [], bg='wallpaper')
    assert b.ipc.call('media.get')['device']['form'] == 'absent'
    mark = cs.tap.mark()
    cs.use(a)
    hold(cs, a)
    d = media_is(cs, a, 'A again', shown='full', title=TRACK['title'], playing=False)
    assert (d['cover'], d['bg']) == (State.cover, State.bg), d
    artwork_shown(cs, a, State.bg)
    assert not [p for p in cs.tap.uploads(mark) if p.startswith('/cache/media/')], cs.tap.uploads(mark)


def test_media_off_brings_home_back_to_the_wallpaper_in_one_repaint(ms):
    cs, a = ms, ms.a
    r0 = a.get('dbg.home')['repaints']
    with cs.device.locked() as kb:
        fl = Flushes(kb).__enter__()
    try:
        assert a.ctl('home', 'set', '--media', 'off')['media'] is False
        cs.wait(lambda: (lambda g: g if (g['enabled'], g['form'], g['why']) == (False, 'absent', 'off') else None)(
            a.ipc.call('media.get')), 'media.get absent (off)')
        media_is(cs, a, 'absent', form='absent', shown='absent')
        d = home_is(cs, a, [], state='idle', bg='wallpaper', on_image=True)
        harness.run_for(cs.device, 1500, 'the repaint and the section activation')
    finally:
        with cs.device.locked():
            fl.__exit__(None, None, None)
    d = a.get('dbg.home')
    assert (d['repaints'], full_passes(fl.rects)) == (r0 + 1, 1), (r0, d, [r for r in fl.rects if r[1] == 0
                                                                           and r[3] == 480])
    shown = a.get('dbg.imaging')['shown']
    with open(os.path.join(harness.data_dir(a.home), 'wallpapers', 'starter-contour.m80i'), 'rb') as f:
        wp = f.read()
    assert shown == hashlib.sha256(wp).hexdigest()
    words = harness.m80i_words(wp)
    harness.wait_frame(cs, lambda f: (lambda bad: f'not the wallpaper at {bad}' if bad else None)(
        [(x, y) for x, y in IDLE if f[y, x] != words[y, x]]), 'Home over the wallpaper', words=True)
