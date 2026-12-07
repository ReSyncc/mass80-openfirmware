"""Cross-stack, home (docs/contracts/home/README.md "Cross-stack scenario (integration)"): the real m80d writes this
computer's Home layout into its profile section `home.cbor`, the profile sync puts it on the emulated card, and the
real home-fw lays Home out from it with the values of m80d's STATS.

* `m80ctl home set --strip cpu,mem,cpu_temp` -> after the sync the card holds exactly the contract's
  `section_strip.json` bytes, `dbg.home` reports one strip at y 132-216 and the strip shows the CPU and MEM values of
  the last STATS m80d sent (TEMP is the contract's "—": the harness runs m80d with `temperatures = false`, so its
  STATS carry no `cpu_temp`), in the on-image set over the starter wallpaper;
* `m80ctl set clock.h12 true` -> Home's clock in the 12-hour form (`dbg.clock`), `false` -> back;
* `m80ctl home set --media off` with a track playing (m80d's fake media source) -> `media.get` `enabled` false, the
  media widget leaves Home (the strip moves up to y 132) and the section's `media` is false;
* a second m80d (another `host_id`, no strips) linking to the same keyboard -> its own profile's Home, no strip; the
  first one again -> its strip (and media off) return.

Runs on a card stack of its own (`private_card_stack`): service A has the fake media source (a file under a temp dir
of this module, `[media] source = "fake"`), service B the harness's defaults (no media source). Order matters within
this file; nothing here restarts the session-wide stacks, so nothing is marked `disruptive`. (The CLI is `m80ctl set`;
host/docs/ipc/home.md says `m80ctl settings set clock.h12 true`, which this m80ctl does not have.)"""
import datetime, hashlib, json, os, shutil

import cbor2
import pytest

import harness

FIX = os.path.join(harness.ROOT, 'docs', 'contracts', 'home', 'fixtures')


def section(name):
    with open(os.path.join(FIX, f'section_{name}.json')) as f:
        return bytes.fromhex(json.load(f)['cbor_hex'])


DEFAULT, STRIP = section('default'), section('strip')
STRIP_KEYS = ['cpu', 'mem', 'cpu_temp']
STRIP_WIDGET = {'kind': 'stats', 'keys': STRIP_KEYS}
# the same strip with media off, encoded as the service must (canonical CBOR, every key written)
STRIP_MEDIA_OFF = cbor2.dumps({'v': 1, 'media': False, 'widgets': [{'keys': STRIP_KEYS, 'kind': 'stats'}]},
                              canonical=True)
TRACK = {'app_id': 'com.apple.Music', 'playing': True, 'title': 'Weightless', 'artist': 'Marconi Union',
         'album': 'Ambient Transmissions', 'artwork_path': None}

COLS = [32 + k * 416 // 3 for k in range(3)]          # the strip's columns on screen (panel x 16 + 16, 154, 293)
IMG_TEXT, IMG_MUTED = (255, 255, 255), (198, 199, 206)  # ui_tokens.h UI_IMAGE_TEXT / _MUTED, through RGB565


def write_json(path, value):
    tmp = path + '.tmp'
    with open(tmp, 'w') as f:
        json.dump(value, f)
    os.replace(tmp, path)


def hold(cs, svc):
    """The session's lit, still panel (harness.SESSION_POLICY + awake), through `svc`."""
    svc.ipc.call('power.set_policy', {'policy': harness.SESSION_POLICY})
    svc.ipc.call('power.override', {'mode': 'awake'})
    cs.wait(lambda: harness.lit_and_still(svc), 'device lit and still', timeout=60)


@pytest.fixture(scope='module')
def hs(private_card_stack):
    fakes = harness.short_tempdir('m80xhf-')
    try:
        fake = os.path.join(fakes, 'media-a.json')
        write_json(fake, {'now': None})
        with private_card_stack(prefix='m80xh-', a_config=f'[media]\nsource = "fake"\nfake_file = "{fake}"\n') as cs:
            cs.fake = fake
            cs.use(cs.a)
            hold(cs, cs.a)
            yield cs
    finally:
        shutil.rmtree(fakes, ignore_errors=True)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def home_synced(cs, svc, want):
    """Wait until the profile whose `home` section is exactly `want` is on the device and active there."""
    h = sha(want)
    def ok():
        p = svc.ipc.call('profile.get')
        sec = next((s for s in p['sections'] if s['name'] == 'home'), {})
        act = p.get('active_on_device') or {}
        return p if (sec.get('sha256') == h and p['synced'] and not p['syncing']
                     and act.get('rev') == p['rev'] and act.get('host_id') == p['host_id']) else None
    return cs.wait(ok, f'home section {h[:12]} synced and active', timeout=120)


def dbg_home(svc):
    return svc.get('dbg.home')


def home_shows(cs, svc, widgets, **want):
    """Wait until dbg.home shows exactly `widgets` ([(kind, y, h)]) and the other members `want`."""
    def ok():
        d = dbg_home(svc)
        got = [(w['kind'], w['y'], w['h']) for w in d['widgets']]
        return d if got == widgets and all(d[k] == v for k, v in want.items()) else None
    return cs.wait(ok, f'dbg.home widgets {widgets} {want}')


def strip_text(raw):
    """dbg.ui "strip1" for the strip cpu, mem, cpu_temp from one STATS sample (contract "Stats strip")."""
    def pct10(k):
        return f'{min(100, (raw[k] + 5) // 10)}%' if k in raw else '—'
    used, total = raw.get('mem_used'), raw.get('mem_total')
    mem = f'{min(100, (200 * used + total) // (2 * total))}%' if used is not None and total else '—'
    t = raw.get('cpu_temp')
    temp = f'{max(-99, min(999, (t + 5) // 10))}°' if t is not None else '—'
    return '|'.join((pct10('cpu'), mem, temp))


def strip_matches_stats(cs, svc):
    """The strip's values (dbg.ui strip1, its own labels' text) are the last STATS sample's (dbg.stats raw, what
    m80d sent), formatted as the contract says; STATS arrive every second, so both are read until they agree."""
    seen = []
    def ok():
        raw = svc.get('dbg.stats')['raw']
        shown = svc.get('dbg.ui').get('strip1')
        seen.append((shown, strip_text(raw)))
        return shown if shown == strip_text(raw) else None
    return harness.wait_until(ok, 30, 'the strip shows the last STATS', lambda: f'(shown, from STATS) {seen[-4:]}')


def ink(img, box, rgb, tol=8):
    import numpy as np
    a = np.asarray(img.crop(box).convert('RGB'), dtype=np.int16)
    return int((np.abs(a - np.array(rgb, dtype=np.int16)).max(axis=2) <= tol).sum())


def assert_strip_drawn(cs, y=132):
    """Over the wallpaper (the panel at 46 % of image.panel darkens it, so no picture pixel comes near these colours):
    each column's label in image.muted, CPU and MEM values in image.text, TEMP's "—" in image.muted (waited for: the
    frame trails dbg.* by a render)."""
    def check(img):
        labels = [ink(img, (x + 16, y + 10, x + 120, y + 30), IMG_MUTED) for x in COLS]
        values = [ink(img, (x + 1, y + 36, x + 67, y + 72), rgb)
                  for x, rgb in zip(COLS, (IMG_TEXT, IMG_TEXT, IMG_MUTED))]
        ok = all(n > 15 for n in labels) and values[0] > 30 and values[1] > 30 and values[2] > 10
        return None if ok else f'(label ink, value ink) {labels}, {values}'
    harness.wait_frame(cs, check, f'the strip at y {y}')


def clock_text(unix_ms, h12):
    from zoneinfo import ZoneInfo
    t = datetime.datetime.fromtimestamp(unix_ms / 1000, ZoneInfo(harness.HOST_TZ_IANA))
    return f'{(t.hour % 12) or 12}:{t.minute:02d}' if h12 else t.strftime('%H:%M')


def clock_shows(cs, svc, h12):
    """Home's clock text (dbg.clock) in the form `h12` asks for, at the device's time (a minute may roll over between
    the two reads: read until they agree)."""
    seen = []
    def ok():
        want = clock_text(svc.get('dbg.time')['unix_ms'], h12)
        shown = svc.get('dbg.clock')
        seen.append((shown, want))
        return shown == want
    harness.wait_until(ok, 30, f'Home clock in the {"12" if h12 else "24"}-hour form',
                       lambda: f'(shown, expected) {seen[-3:]}\n' + cs.diagnostics())


# ------------------------------------------------------------------------------------------------ scenarios
def test_a_strip_set_with_m80ctl_reaches_home_with_the_stats(hs):
    cs, a = hs, hs.a
    host = a.ipc.call('profile.get')['host_id']
    h = a.ipc.call('home.get')
    assert (h['media'], h['widgets'], h['sound'], h['sound_level']) == (True, [], True, True), h
    home_synced(cs, a, DEFAULT)                                     # the defaults are a section too (20 bytes)
    assert cs.card()[f'/hosts/{host}/home.cbor'] == DEFAULT
    d = home_shows(cs, a, [], state='idle', section='present')
    assert (d['media'], d['bg'], d['on_image']) == (True, 'wallpaper', True), d   # the starter wallpaper

    r = a.ctl('home', 'set', '--strip', ','.join(STRIP_KEYS))
    assert (r['media'], r['widgets']) == (True, [STRIP_WIDGET]), r
    home_synced(cs, a, STRIP)
    assert cs.card()[f'/hosts/{host}/home.cbor'] == STRIP           # the contract's fixture, byte for byte
    d = home_shows(cs, a, [('stats', 132, 84)], state='widgets', section='present')
    assert (d['media'], d['bg'], d['on_image']) == (True, 'wallpaper', True), d
    shown = strip_matches_stats(cs, a)
    assert shown.endswith('|—'), shown                         # no cpu_temp in this m80d's STATS
    assert_strip_drawn(cs)
    print(f'\nHome strip: {shown!r}')


def test_twelve_hour_time_on_home(hs):
    """`clock.h12` is the keyboard's own setting (clock contract N1): set from m80ctl, Home's clock follows it (the
    section's layout is not involved). Between 10:00 and 12:59 (Berlin) both forms read alike; dbg.home h12 is the
    setting Home formats with either way."""
    cs, a = hs, hs.a
    clock_shows(cs, a, h12=False)
    a.ctl('set', 'clock.h12', 'true')
    try:
        cs.wait(lambda: dbg_home(a)['h12'] is True, 'dbg.home h12 true')
        clock_shows(cs, a, h12=True)
    finally:
        a.ctl('set', 'clock.h12', 'false')
    cs.wait(lambda: dbg_home(a)['h12'] is False, 'dbg.home h12 false')
    clock_shows(cs, a, h12=False)


def test_media_off_takes_the_media_widget_off_home(hs):
    """A track plays (the fake source; no artwork: the no_artwork form, 220 high): Home stacks media and the strip
    (132-352, 364-448). `m80ctl home set --media off` -> media.get `enabled` false and `absent` (`why` off), the
    section's `media` false on the card, and Home shows the strip alone at 132."""
    cs, a = hs, hs.a
    host = a.ipc.call('profile.get')['host_id']
    write_json(cs.fake, {'now': TRACK})
    home_shows(cs, a, [('media', 132, 220), ('stats', 364, 84)], state='widgets', media=True)
    m = a.get('dbg.media')
    assert (m['form'], m['shown'], m['title']) == ('no_artwork', 'no_artwork', TRACK['title']), m
    g = a.ctl('media', 'get')
    assert (g['enabled'], g['form'], g['now']['title']) == (True, 'no_artwork', TRACK['title']), g

    r = a.ctl('home', 'set', '--media', 'off')
    assert (r['media'], r['widgets']) == (False, [STRIP_WIDGET]), r
    # (media-host follows home's layout watch, a moment after home.set answers)
    g = cs.wait(lambda: (lambda g: g if not g['enabled'] else None)(a.ipc.call('media.get')), 'media.get disabled')
    assert (g['enabled'], g['form'], g['why'], g['now']) == (False, 'absent', 'off', None), g
    home_synced(cs, a, STRIP_MEDIA_OFF)
    assert cs.card()[f'/hosts/{host}/home.cbor'] == STRIP_MEDIA_OFF
    home_shows(cs, a, [('stats', 132, 84)], media=False)
    assert a.get('dbg.media')['form'] == 'absent'
    strip_matches_stats(cs, a)
    assert_strip_drawn(cs)


def test_another_computer_has_its_own_home_and_the_first_gets_its_strip_back(hs):
    cs, a, b = hs, hs.a, hs.b
    ha = a.ipc.call('profile.get')['host_id']
    cs.use(b)
    hold(cs, b)
    hb = b.ipc.call('profile.get')['host_id']
    assert hb != ha
    assert b.ipc.call('home.get')['widgets'] == []
    home_synced(cs, b, DEFAULT)
    home_shows(cs, b, [], state='idle', section='present', media=True)
    assert b.get('dbg.ui').get('strip1', '') == ''                  # the strip that went empties its text
    card = cs.card()
    assert (card[f'/hosts/{hb}/home.cbor'], card[f'/hosts/{ha}/home.cbor']) == (DEFAULT, STRIP_MEDIA_OFF)

    cs.use(a)
    hold(cs, a)
    home_synced(cs, a, STRIP_MEDIA_OFF)
    home_shows(cs, a, [('stats', 132, 84)], state='widgets', media=False)
    strip_matches_stats(cs, a)
    assert_strip_drawn(cs)
