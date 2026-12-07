"""Cross-stack, imaging (docs/contracts/imaging "Cross-stack scenario (integration)"): the real m80d processes a
picture into a wallpaper, puts its hash into the theme section's `wp` and uploads its file as the section's asset; the
emulated firmware's theme-fw selects and rotates it, and imaging-fw draws it full screen behind Home.

What the two halves can do together on this firmware, and what waits:
* Built on both sides and checked here: `m80ctl imaging add <JPEG> --crop`, `imaging set --ids`, `--rotate`, `--ids ''`
  and `--slot` through the profile sync to the card (`/cache/wallpapers/<sha256>`, 460,812 bytes, the service's own
  device file), `dbg.theme` `wp` (theme-fw's selection), the COMMIT's clean-up of files no profile names, a rotation
  step after 60 s of virtual time with exactly one full-frame pass, and the scope rule (an edit of the inactive slot
  changes nothing on the device).
* Home's background is drawn by imaging-fw when Home asks for it. The first scenarios were written before home-fw
  (docs/contracts/home/) and still ask through imaging-fw's test hook (SET `dbg.imaging {"mode": "wallpaper"}`); the
  last one is home-fw's own path: Home asking WALLPAPER by itself with its text in the on-image set, and decision I9
  -- no image once the link has been lost for 15 s (Home's "no computer" state), the image back after the next HELLO.

Runs on a card stack of its own (`private_card_stack`, conftest.py): a fresh m80d (A) with the real defaults, so the
first sync already carries graphite's starter (`contour`, checked in test_profile.py too). Order matters within this
file; nothing here restarts the session-wide stacks, so nothing is marked `disruptive`."""
import hashlib, os, re, sys
import numpy as np
import pytest

import harness
from harness import CH_FILES, CH_PROFILE, P_BEGIN, WRITE_BEGIN
sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
from test_m80fw_theme_seam import Flushes, full_passes  # noqa: E402  (the emulator's flush recorder)
from m80fw_util import theme_colors  # noqa: E402

# away from Home's labels (brand and link row y 20-40, clock y 140-260, date y 288-308, hint y 372-388) and the dock
# (hidden in the session's display state): tests/test_m80fw_imaging_bg.py's sample points
SAMPLES = [(x, y) for x in (10, 130, 350, 470) for y in (60, 110, 320, 345)]
BG_POINTS = [(5, 5), (474, 240), (5, 400), (240, 330), (474, 474), (130, 60)]


def sha(data):
    return hashlib.sha256(data).hexdigest()


@pytest.fixture(scope='module')
def ims(private_card_stack):
    with private_card_stack(prefix='m80xi-') as cs:
        cs.use(cs.a)
        cs.a.ipc.call('power.set_policy', {'policy': harness.SESSION_POLICY})
        cs.a.ipc.call('power.override', {'mode': 'awake'})
        yield cs


def picture(path, w=640, h=400, seed=1):
    """A busy JPEG (every sample point differs from its neighbours and from the theme's bg)."""
    from PIL import Image
    y, x = np.mgrid[0:h, 0:w].astype(np.uint32)
    rgb = np.stack([(x * (3 + seed)) ^ (y * 5), (x * y >> 4) + 40 * seed, (y * (7 + seed)) ^ (x >> 1)], -1) & 0xFF
    Image.fromarray(rgb.astype(np.uint8), 'RGB').save(path, 'JPEG', quality=92)
    return path


def section_synced(cs, svc, theme_bytes, timeout=120):
    """Wait until the profile whose theme section is exactly `theme_bytes` is on the device and active there."""
    want = sha(theme_bytes)
    def ok():
        p = svc.ipc.call('profile.get')
        th = next((s for s in p['sections'] if s['name'] == 'theme'), {})
        act = p.get('active_on_device') or {}
        return p if (th.get('sha256') == want and p['synced'] and not p['syncing']
                     and act.get('rev') == p['rev'] and act.get('host_id') == p['host_id']) else None
    return cs.wait(ok, f'theme section {want[:12]} synced and active', timeout=timeout)


def wallpaper_files(card):
    return sorted(p for p in card if p.startswith(harness.WALLPAPER_DIR + '/'))


def stored_file(svc, wid):
    """The service's device file of a wallpaper (`<data dir>/wallpapers/<id>.m80i`, starters `starter-<id>.m80i`)."""
    d = os.path.join(harness.data_dir(svc.home), 'wallpapers')
    name = f'{wid}.m80i' if len(wid) == 16 else f'starter-{wid}.m80i'
    with open(os.path.join(d, name), 'rb') as f:
        return f.read()


def dbg_imaging(svc):
    return svc.get('dbg.imaging')


def show_home_wallpaper(cs, svc):
    """Home on screen and imaging-fw asked for the wallpaper through its test hook (module docs: home-fw not built)."""
    svc.ipc.call('settings.set', {'key': 'dbg.screen', 'value': 'home'})
    cs.wait(lambda: svc.get('dbg.screen') == 'home', 'Home shows')
    svc.ipc.call('settings.set', {'key': 'dbg.imaging', 'value': {'mode': 'wallpaper'}})


def settled(cs, svc, **want):
    """dbg.imaging no longer pending and matching `want`, then 300 ms of device time for the repaint."""
    d = cs.wait(lambda: (lambda d: d if d['status'] != 'pending' and all(d[k] == v for k, v in want.items())
                         else None)(dbg_imaging(svc)), f'dbg.imaging {want}')
    t0 = cs.device.vclock
    cs.wait(lambda: cs.device.vclock - t0 >= 0.3, '300 ms for the repaint')
    return d


def assert_shows(cs, file_bytes, min_share=0.8):
    """The panel shows the file's pixels at the sample points away from Home's labels and on most of the frame."""
    words = harness.m80i_words(file_bytes)
    with cs.device.locked() as kb:
        f = harness.frame_words(kb)
    bad = [(x, y, int(f[y, x]), int(words[y, x])) for x, y in SAMPLES if f[y, x] != words[y, x]]
    assert not bad, f'(x, y, shown, file) {bad}'
    share = float((f == words).mean())
    assert share > min_share, f'only {share:.3f} of the frame is the wallpaper'
    return share


def assert_bg(cs):
    bg = theme_colors('graphite')['bg']
    img = cs.device.frame()
    bad = [(xy, img.getpixel(xy)) for xy in BG_POINTS if img.getpixel(xy) != bg]
    assert not bad, f'not the theme bg {bg}: {bad}'


class State:
    pic = None          # (id, sha256 hex) of the added picture


# ------------------------------------------------------------------------------------------------ scenarios
def test_added_picture_reaches_the_card_and_shows_behind_home(ims):
    """`m80ctl imaging add <JPEG> --crop`, then `imaging set --ids <id>`: after the profile sync the card holds
    `/cache/wallpapers/<hex>`, 460,812 bytes, the service's stored file byte for byte (its hash is the name, its id
    the first 16 hex digits), the theme section is graphite plus `wp` [that hash] (no `wp_rotate_s`), `dbg.theme`
    `wp` is 0, the COMMIT's clean-up removed the starter the section no longer names, and imaging-fw (asked through
    its hook) draws it full screen behind Home."""
    cs, a = ims, ims.a
    w = a.ipc.call('imaging.get')
    assert (w['default'], [x['id'] for x in w['wallpapers']]) == (True, ['contour'])     # a fresh install
    contour = w['wallpapers'][0]['sha256']
    section_synced(cs, a, harness.theme_section('graphite', [contour]))
    assert wallpaper_files(cs.card()) == [harness.wallpaper_path(contour)]

    jpeg = picture(os.path.join(cs.dir, 'Harbour at dusk.jpg'))
    mark = cs.tap.mark()
    r = a.ctl('imaging', 'add', jpeg, '--crop', '120,20,360')
    pid = r['id']
    pic = next(x for x in r['state']['wallpapers'] if x['id'] == pid)
    assert (pic['starter'], pic['name'], pic.get('missing', False)) == (False, 'Harbour at dusk', False), pic
    assert [x['id'] for x in r['state']['wallpapers']] == ['contour', pid]     # appended to the default's list
    state = a.ctl('imaging', 'set', '--ids', pid)
    assert ([x['id'] for x in state['wallpapers']], state['rotate_s'], state['default']) == ([pid], 0, False), state
    data = stored_file(a, pid)
    assert len(data) == harness.WALLPAPER_BYTES and sha(data) == pic['sha256'] and pid == pic['sha256'][:16]
    State.pic = (pid, pic['sha256'])

    want = harness.theme_section('graphite', [pic['sha256']])
    section_synced(cs, a, want)
    card = cs.card()
    host = a.ipc.call('profile.get')['host_id']
    assert card[f'/hosts/{host}/theme.cbor'] == want
    assert card[harness.wallpaper_path(pic['sha256'])] == data                # the service's file, byte for byte
    assert wallpaper_files(card) == [harness.wallpaper_path(pic['sha256'])]   # contour cleaned up at the COMMIT
    assert cs.tap.uploads(mark).count(harness.wallpaper_path(pic['sha256'])) == 1, cs.tap.uploads(mark)
    t = a.get('dbg.theme')
    assert (t['id'], t['source'], t['wp']) == ('graphite', 'section', 0), t

    show_home_wallpaper(cs, a)
    d = settled(cs, a, shown=pic['sha256'])
    assert (d['mode'], d['sha'], d['status'], d['on_image'], d['alloc_failed']) == (
        'wallpaper', pic['sha256'], 'ready', True, False), d
    share = assert_shows(cs, data)
    print(f'\nwallpaper on Home: {share:.3f} of the frame is the picture (load {d["load_ms"]} ms)')


def test_rotation_step_after_60_s_is_one_full_repaint(ims):
    """A second wallpaper (the starter `phase`) and `imaging set --rotate 60`: the section carries both hashes in list
    order and `wp_rotate_s` 60, the card both files; 60 s of virtual time after the activation theme-fw steps to the
    second (`dbg.theme` `wp` 1) and imaging-fw commits it with exactly one full-frame pass (the clock's own minute
    redraws are partial)."""
    cs, a = ims, ims.a
    pid, psha = State.pic
    r = a.ctl('imaging', 'add', '--starter', 'phase')
    phase = next(x for x in r['state']['wallpapers'] if x['id'] == 'phase')
    state = a.ctl('imaging', 'set', '--rotate', '60')
    assert ([x['id'] for x in state['wallpapers']], state['rotate_s']) == ([pid, 'phase'], 60), state
    want = harness.theme_section('graphite', [psha, phase['sha256']], 60)
    section_synced(cs, a, want)
    card = cs.card()
    assert wallpaper_files(card) == sorted(harness.wallpaper_path(h) for h in (psha, phase['sha256']))
    assert card[harness.wallpaper_path(phase['sha256'])] == stored_file(a, 'phase')
    # the activation (re)starts the rotation at the first entry
    cs.wait(lambda: a.get('dbg.theme')['wp'] == 0 and dbg_imaging(a)['shown'] == psha, 'the first wallpaper shown')
    commits = dbg_imaging(a)['commits']
    with cs.device.locked() as kb:
        fl = Flushes(kb).__enter__()
        t0 = cs.device.vclock
    try:
        d = cs.wait(lambda: (lambda d: d if d['shown'] == phase['sha256'] else None)(dbg_imaging(a)),
                    'the rotation step to phase', timeout=90)
        step = cs.device.vclock - t0
        t1 = cs.device.vclock
        cs.wait(lambda: cs.device.vclock - t1 >= 0.5, 'the step repainted')
    finally:
        with cs.device.locked():
            fl.__exit__(None, None, None)
    assert step <= 62, f'the step came {step:.1f} s after the first wallpaper was shown'
    assert (d['commits'], d['status'], a.get('dbg.theme')['wp']) == (commits + 1, 'ready', 1), d
    assert full_passes(fl.rects) == 1, [r for r in fl.rects if r[1] == 0 and r[3] == 480]
    assert_shows(cs, stored_file(a, 'phase'))


def unchanged_for(cs, svc, before, mark, seconds=3):
    """No new profile rev, no BEGIN and no upload for `seconds` of device time (the profile debounce is 200 ms)."""
    t0 = cs.device.vclock
    cs.wait(lambda: cs.device.vclock - t0 >= seconds, f'{seconds} s of device time')
    after = svc.ipc.call('profile.get')
    assert (after['rev'], after['synced']) == (before['rev'], True), (before['rev'], after)
    assert cs.tap.requests(mark, CH_PROFILE, P_BEGIN) == [] and cs.tap.requests(mark, CH_FILES, WRITE_BEGIN) == []


def test_editing_the_inactive_slot_leaves_the_device_unchanged(ims):
    """`m80ctl imaging set --scope this_computer --rotate 60` makes this computer's scope active (theme and
    wallpaper) and writes its slot, starting from the copy of the global one: the effective keys are the same, so
    nothing is sent. Then `imaging set --slot global --ids <picture>` edits the inactive slot: no profile change, no
    BEGIN, no upload; the device keeps its wallpapers. (The same with a never-written this-computer slot:
    test_inactive_global_edit_with_a_never_written_this_computer_slot.)"""
    cs, a = ims, ims.a
    pid, psha = State.pic
    before = a.ipc.call('profile.get')
    mark = cs.tap.mark()
    w = a.ctl('imaging', 'set', '--scope', 'this_computer', '--rotate', '60')
    assert (w['scope'], w['slot'], [x['id'] for x in w['wallpapers']], w['rotate_s']) == (
        'this_computer', 'this_computer', [pid, 'phase'], 60), w
    assert a.ipc.call('theme.get')['active']['scope'] == 'this_computer'          # one scope for theme and wallpaper
    unchanged_for(cs, a, before, mark)
    g = a.ctl('imaging', 'set', '--slot', 'global', '--ids', pid)
    assert (g['scope'], g['slot'], [x['id'] for x in g['wallpapers']]) == ('this_computer', 'global', [pid]), g
    unchanged_for(cs, a, before, mark)
    d = dbg_imaging(a)
    assert d['status'] == 'ready' and d['shown'] is not None and a.get('dbg.theme')['wp'] is not None, d
    w = a.ipc.call('imaging.get')
    assert (w['scope'], [x['id'] for x in w['wallpapers']]) == ('this_computer', [pid, 'phase'])


def test_no_wallpaper_drops_wp_and_the_files(ims):
    """`m80ctl imaging set --ids ''` on the active slot: the next sync sends the plain graphite section (no `wp`, no
    `wp_rotate_s`), the COMMIT's clean-up removes both files, `dbg.theme` `wp` is null and Home shows the theme's
    `bg` where the picture was (imaging-fw ends `failed`: nothing to draw)."""
    cs, a = ims, ims.a
    state = a.ctl('imaging', 'set', '--ids', '')
    assert (state['scope'], state['wallpapers'], state['default']) == ('this_computer', [], False), state
    section_synced(cs, a, harness.theme_section('graphite'))
    assert wallpaper_files(cs.card()) == []
    assert a.get('dbg.theme')['wp'] is None
    d = settled(cs, a, shown=None)
    assert (d['mode'], d['status'], d['on_image']) == ('wallpaper', 'failed', False), d
    assert_bg(cs)
    # the global slot still lists the picture, so it stays stored
    g = a.ipc.call('imaging.get', {'slot': 'global'})
    assert [x['id'] for x in g['wallpapers']] == [State.pic[0]]
    assert len(stored_file(a, State.pic[0])) == harness.WALLPAPER_BYTES


def test_inactive_global_edit_with_a_never_written_this_computer_slot(ims):
    """The contract's own sequence, on service B (a fresh install whose this-computer slot was never written):
    `m80ctl theme set --scope this_computer`, then `imaging set --slot global --ids contour` -> the device keeps B's
    wallpapers: profile.get rev unchanged, the active imaging.get list still [contour, phase], no BEGIN, no upload;
    the global slot reads [contour] (imaging README "Scope", `slot`: "editing the inactive one changes no section";
    "Cross-stack scenario"). The service stores this computer's copy at that first global edit (host-fixes-2)."""
    cs, b = ims, ims.b
    cs.use(b)
    b.ipc.call('power.override', {'mode': 'awake'})
    b.ctl('imaging', 'add', '--starter', 'phase')                    # B's global slot: [contour, phase]
    wp, _ = harness.effective_wallpapers(b)
    assert len(wp) == 2
    section_synced(cs, b, harness.theme_section('graphite', wp))
    before = b.ipc.call('profile.get')
    mark = cs.tap.mark()
    assert b.ctl('theme', 'set', '--scope', 'this_computer')['active']['scope'] == 'this_computer'
    w = b.ipc.call('imaging.get')
    assert (w['scope'], [x['id'] for x in w['wallpapers']]) == ('this_computer', ['contour', 'phase']), w
    unchanged_for(cs, b, before, mark)
    g = b.ctl('imaging', 'set', '--slot', 'global', '--ids', 'contour')
    assert (g['slot'], [x['id'] for x in g['wallpapers']]) == ('global', ['contour']), g
    unchanged_for(cs, b, before, mark)                                # nothing changes on the device
    w2 = b.ipc.call('imaging.get')
    assert (w2['scope'], [x['id'] for x in w2['wallpapers']]) == ('this_computer', ['contour', 'phase']), w2
    assert [x['sha256'] for x in w2['wallpapers']] == [x['sha256'] for x in w['wallpapers']]
    assert [x['id'] for x in b.ipc.call('imaging.get', {'slot': 'global'})['wallpapers']] == ['contour']
    assert b.get('dbg.theme')['wp'] is not None                      # the device still selects from both


def shows_picture(file_bytes):
    """A harness.wait_frame check: the panel shows the file's pixels at the sample points away from Home's idle labels,
    and Home's large clock is drawn in image.text (pure white) where the picture is not white."""
    pic = harness.m80i_words(file_bytes)
    def check(f):
        bad = [(x, y, int(f[y, x]), int(pic[y, x])) for x, y in SAMPLES if f[y, x] != pic[y, x]]
        if bad:
            return f'(x, y, shown, file) {bad}'
        box = (slice(140, 276), slice(16, 464))
        white = int(((f[box] == 0xFFFF) & (pic[box] != 0xFFFF)).sum())
        return None if white > 200 else f'the clock not in image.text ({white} white pixels)'
    return check


def test_link_lost_hides_the_image_and_hello_brings_it_back(ims):
    """Decision I9 with home-fw (B linked, its effective wallpapers [contour, phase]): Home asks for the wallpaper by
    itself (`dbg.home` bg wallpaper, on_image) and draws its clock in the on-image set over it; m80d stopped (the link
    silent): Home goes to its no-computer state 15 s after the last frame the device got (the device's own log time
    of the layout change, 15.0-16.0 s: its 250 ms refresh) and the frame shows the theme's `bg`, no image (nothing can
    be asked of the device meanwhile); m80d started again (HELLO) -> Home in its idle state over the same picture."""
    cs, b = ims, ims.b
    cs.use(b)                                                                 # (linked already, in file order)
    b.ipc.call('power.set_policy', {'policy': harness.SESSION_POLICY})       # a still panel: no pixel shift
    b.ipc.call('power.override', {'mode': 'awake'})
    cs.wait(lambda: harness.lit_and_still(b), 'device lit and still', timeout=60)
    b.ipc.call('settings.set', {'key': 'dbg.screen', 'value': 'home'})
    cs.wait(lambda: (lambda d: (d['state'], d['bg'], d['on_image']) == ('idle', 'wallpaper', True))(
        b.get('dbg.home')), 'Home idle over the wallpaper')
    d = cs.wait(lambda: (lambda d: d if d['status'] == 'ready' and d['shown'] else None)(dbg_imaging(b)),
                'imaging-fw shows a wallpaper')
    wid = next(x['id'] for x in b.ipc.call('imaging.get')['wallpapers'] if x['sha256'] == d['shown'])
    data = stored_file(b, wid)
    harness.wait_frame(cs, shows_picture(data), f'Home over {wid}', words=True)

    # the silence starts at the last frame the device got from the host (STATS come every second): timed by the tap
    last, chans, on_frame = {}, set(cs.tap.chans), cs.tap.on_frame
    with cs.device.locked():
        cs.tap.chans |= set(range(16))
        cs.tap.on_frame = lambda dr, fr: last.__setitem__('ms', cs.device.kb.ms) if dr == 'h2d' else None
    try:
        cs.wait(lambda: 'ms' in last, 'a frame from the host')
        b.stop()
        harness.run_for(cs.device, 200, 'the connection closed')
    finally:
        with cs.device.locked():
            cs.tap.chans, cs.tap.on_frame = chans, on_frame
    t_last = last['ms']
    bg = theme_colors('graphite')['bg']
    harness.wait_frame(cs, lambda img: (lambda bad: f'not the theme bg {bg}: {bad}' if bad else None)(
        [(xy, img.getpixel(xy)) for xy in BG_POINTS + [(10, 320), (470, 110)] if img.getpixel(xy) != bg]),
        'no image (the no-computer state)', timeout=30)
    # when: the device's own time of Home's layout change (its log), not when the test thread reads a frame (a
    # lagging emulator catches up faster than real time, so a read meant for "14 s" can land seconds later)
    nones = [int(m.group(1)) for l in cs.device.uart_lines()
             for m in [re.search(r'^I \((\d+)\) home: layout none', l)] if m and int(m.group(1)) > t_last]
    assert nones, cs.device.uart_lines()[-20:]
    lost = nones[0] - t_last
    assert 15_000 <= lost <= 16_000, f'Home went to its no-computer state {lost:.0f} ms after the last frame'

    cs.use(b)
    b.ipc.call('power.override', {'mode': 'awake'})
    cs.wait(lambda: (lambda d: (d['state'], d['bg'], d['on_image']) == ('idle', 'wallpaper', True))(
        b.get('dbg.home')), 'Home idle over the wallpaper again')
    cs.wait(lambda: dbg_imaging(b)['shown'] == d['shown'], 'imaging-fw shows the same wallpaper')
    harness.wait_frame(cs, shows_picture(data), f'Home over {wid} again', words=True)
    print(f'\nno image {lost / 1000:.2f} s (device time) after the last frame; back after the HELLO')
