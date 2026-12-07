"""Cross-stack, profile (docs/contracts/profiles): the real m80d syncs this computer's profile to the emulated firmware's
SD card over channel 7 and the files channel, and two m80d instances (their own config dirs, so their own host_id)
take turns on the same persistent card.

Runs on `card_stack` (conftest.py): a device WITH an SD card -- the session-wide `stack` has none -- and m80d A and
B. A WireTap between the TCP bridge and the firmware's UART1 records every channel 7 and channel 2 frame both ways,
so each scenario checks what went over the wire, not only the end state: the handshake's STATE and LIST, BEGIN, the
uploads into /hosts/<hex>/.incoming, COMMIT, the device's ACTIVE (after the COMMIT's reply), and what was NOT sent.
The only section in wave 2 is the theme's (theme.cbor); `m80ctl theme set` changes it.

Order matters within this file (each scenario starts from the card the previous one left) and the theme scenarios
(test_theme.py) run on the same card afterwards; every scenario leaves A linked with graphite in effect.

Wallpapers: A and B are fresh installs with the real defaults (docs/contracts/imaging "The theme's default wallpaper":
a never-written slot shows the theme's starter), so theme.cbor carries the imaging keys (`wp`, the theme section's
sixth key) and the section names its wallpaper as an asset, `/cache/wallpapers/<sha256>`, which the sync uploads
after the section when the card lacks it (profiles "Sync"). Expectations are computed from what the service reports
(`imaging.get`) and the theme fixtures (`harness.theme_section`). A fresh service processes its starters at start;
until then its section has no `wp` (imaging seam S2: empty keys while no source is set), so the first handshake can
sync the plain section and sync again with the wallpaper once they are processed ("once when its starters are
processed at start") -- `first_sync` accepts both, and checks each upload's hash."""
import hashlib
import pytest

import harness
from harness import CH_FILES, CH_PROFILE, P_STATE, P_BEGIN, P_COMMIT, P_LIST, WRITE_BEGIN, WRITE_CHUNK, m80link

NAMES = {P_STATE: 'STATE', P_BEGIN: 'BEGIN', P_COMMIT: 'COMMIT', 4: 'ACTIVE', 5: 'FORGET', P_LIST: 'LIST'}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def methods(cs, mark):
    """The service's channel 7 requests since mark, by name, in order."""
    return [NAMES[e[5]] for e in cs.tap.requests(mark, CH_PROFILE)]


def begins(cs, mark):
    """The files the service started uploading since mark: [(path, size, sha256 hex)] (WRITE_BEGIN requests)."""
    return [(e[6]['path'], e[6]['size'], bytes(e[6]['sha256']).hex())
            for e in cs.tap.requests(mark, CH_FILES, WRITE_BEGIN)]


def staged(p, section='theme'):
    return f'/hosts/{p["host_id"]}/.incoming/{section}.cbor'


def expected_theme(svc, theme_id):
    """theme.cbor as `svc` builds it now for `theme_id`, and its wallpapers' hashes (imaging.get waits for the
    service's starters)."""
    wp, rotate_s = harness.effective_wallpapers(svc)
    return harness.theme_section(theme_id, wp, rotate_s), wp


def synced_with(cs, svc, theme_bytes):
    """Wait until `svc`'s profile, with exactly this theme section, is on the device and active there."""
    want = sha(theme_bytes)
    def ok():
        p = svc.ipc.call('profile.get')
        th = next((s for s in p['sections'] if s['name'] == 'theme'), {})
        act = p.get('active_on_device') or {}
        return p if (th.get('sha256') == want and p['synced'] and not p['syncing']
                     and act.get('host_id') == p['host_id'] and act.get('rev') == p['rev']) else None
    return cs.wait(ok, f'profile with theme section {want[:12]} synced and active', timeout=90)


def missing_assets(card_before, wp):
    """The wallpaper files a sync of a section naming `wp` uploads: those the card lacked."""
    return [harness.wallpaper_path(h) for h in wp if harness.wallpaper_path(h) not in card_before]


def check_card(cs, p, theme_bytes, wp):
    """The card holds this section and every wallpaper it names (460,812 bytes, named by their own hash), nothing
    staged."""
    card = cs.card()
    assert card[f'/hosts/{p["host_id"]}/theme.cbor'] == theme_bytes
    for h in wp:
        f = card.get(harness.wallpaper_path(h))
        assert f is not None and len(f) == harness.WALLPAPER_BYTES and sha(f) == h, (h, f and len(f))
    assert not incoming(card, p['host_id'])
    return card


def first_sync(cs, svc, theme_id, mark, card_before):
    """A fresh service's first handshake sync of `theme_id` with its default wallpaper: one sync, or a sync of the
    plain section followed by one with the wallpaper when the starters were not processed yet (module docs). Each
    sync is BEGIN, theme.cbor into .incoming, COMMIT, LIST; the wallpaper the card lacks goes after the section that
    names it and before that sync's COMMIT. Returns (profile, theme.cbor, wp)."""
    want, wp = expected_theme(svc, theme_id)
    p = synced_with(cs, svc, want)
    ups = begins(cs, mark)
    sections = [u for u in ups if u[0] == staged(p)]
    assert 1 <= len(sections) <= 2 and sections[-1][1:] == (len(want), sha(want)), ups
    assert all(u[1:] == (len(harness.theme_section(theme_id)), sha(harness.theme_section(theme_id)))
               for u in sections[:-1]), ups                               # (the plain section, before the starters)
    # a fresh install's profile also has the Home section (home.cbor, the default layout): staged with a sync, the same
    # bytes each time
    home = [u for u in ups if u[0] == staged(p, 'home')]
    assert 1 <= len(home) <= len(sections) and len({u[1:] for u in home}) == 1, ups
    assert [u[0] for u in ups if u[0] not in (staged(p), staged(p, 'home'))] == missing_assets(card_before, wp), ups
    if missing_assets(card_before, wp):
        assert ups[-1][0] == harness.wallpaper_path(wp[0]), ups          # after the section that names it
    m = methods(cs, mark)
    assert m[:2] in (['STATE', 'LIST'], ['LIST', 'STATE']), m
    assert m[2:2 + 3 * len(sections)] == ['BEGIN', 'COMMIT', 'LIST'] * len(sections), m
    # the uploads of the last sync came after its BEGIN and before its COMMIT
    begin = [e for e in cs.tap.requests(mark, CH_PROFILE, P_BEGIN)][-1]
    commit = [e for e in cs.tap.requests(mark, CH_PROFILE, P_COMMIT)][-1]
    last = [e[0] for e in cs.tap.requests(mark, CH_FILES, WRITE_BEGIN) if e[0] > begin[0]]
    assert last and all(begin[0] < i < commit[0] for i in last), (begin, commit, last)
    return p, want, wp


def theme(svc):
    return svc.get('dbg.theme')


def set_theme(cs, svc, theme_id):
    """`m80ctl theme set <id>` and wait until the device has the new profile active; returns the profile."""
    rev0 = svc.ipc.call('profile.get')['rev']
    assert svc.ctl('theme', 'set', theme_id)['active']['id'] == theme_id
    if theme_id != svc.ipc.call('theme.get')['active']['id']:
        raise AssertionError('theme.set did not take')
    cs.wait(lambda: svc.ipc.call('profile.get')['rev'] != rev0, f'a new profile rev after theme set {theme_id}')
    p = cs.synced(svc)
    cs.wait(lambda: theme(svc)['id'] == theme_id, f'dbg.theme {theme_id}')
    return p


def incoming(card, hex_id):
    return [p for p in card if p.startswith(f'/hosts/{hex_id}/.incoming')]


# ------------------------------------------------------------------------------------------------ scenarios
def test_first_sync_installs_this_computers_profile(card_stack):
    """A's first handshake with a card that holds nothing: the device activates neutral (A not cached, ACTIVE
    neutral); m80d sends STATE and LIST, then BEGIN, uploads theme.cbor into .incoming and the wallpaper it names,
    COMMIT (the device answers, then sends ACTIVE sync), LIST. A fresh install's section is graphite with graphite's
    starter, `contour` (imaging "The theme's default wallpaper", decision I6): the card ends with that section and
    exactly the service's device file of the starter. Then one COMMIT reply is lost on the way back: m80d retries the
    same request (same seq) and the device answers from its link-layer duplicate cache, so that profile is installed
    once."""
    cs = card_stack
    a = cs.a
    w = a.ipc.call('imaging.get')
    assert (w['default'], [x['id'] for x in w['wallpapers']], w['rotate_s']) == (True, ['contour'], 0), w
    p, want, wp = first_sync(cs, a, 'graphite', 0, card_before={})
    log = cs.tap.log
    hid = bytes.fromhex(p['host_id'])
    acts = cs.tap.actives(0)
    assert acts[0] == ('neutral', None, None), acts                 # the handshake: A not cached yet
    assert acts[-1] == ('sync', hid, bytes.fromhex(p['rev'])), acts
    # the COMMIT's reply precedes the ACTIVE it causes (the last sync's)
    commit = [e for e in log if e[1] == 'h2d' and e[2] == CH_PROFILE and e[3] == m80link.REQ and e[5] == P_COMMIT][-1]
    rsp = [e for e in log if e[1] == 'd2h' and e[2] == CH_PROFILE and e[3] == m80link.RSP and e[4] == commit[4]
           and e[7] == commit[7]][0]
    active = [e for e in log if e[1] == 'd2h' and e[2] == CH_PROFILE and e[3] == m80link.EVT and e[0] > commit[0]][0]
    assert commit[0] < rsp[0] < active[0]
    # the card: the manifest, the section and the starter's device file (the one the service stored), nothing staged
    card = check_card(cs, p, want, wp)
    d = f'/hosts/{p["host_id"]}'
    assert f'{d}/manifest.cbor' in card
    with open(f'{harness.data_dir(a.home)}/wallpapers/starter-contour.m80i', 'rb') as f:
        assert card[harness.wallpaper_path(wp[0])] == f.read()
    assert [x for x in card if x.startswith(harness.WALLPAPER_DIR + '/')] == [harness.wallpaper_path(wp[0])]
    assert (p['error'], p['active_on_device']['source']) == (None, 'sync')
    # every section provider of the service: deck (no layout: no file), stats (the default layout: no file, gaps1
    # rows 10/11), home (the default layout, 20 bytes: every profile carries it) and theme
    secs = {s['name']: s['bytes'] for s in p['sections']}
    assert secs == {'deck': None, 'home': 20, 'stats': None, 'theme': len(want)}, p['sections']
    assert [x['host_id'] for x in p['device_profiles']] == [p['host_id']]
    assert p['last_sync_ms'] is not None
    t = theme(a)
    assert (t['id'], t['source'], t['wp']) == ('graphite', 'section', 0), t      # the one wallpaper selected
    dbg = a.get('dbg.profile')
    assert dbg['active']['source'] == 'sync' and dbg['cached'] == 1 and dbg['incoming'] is False
    print(f'\nlink task stack free after the first sync (theme consumer registered): {dbg["link_stack_free"]} bytes')

    # a lost COMMIT reply: m80d retries with the same seq, the device answers from its duplicate cache
    mark = cs.tap.mark()
    changes0 = dbg['store_changes']
    cs.tap.drop = lambda f: f['chan'] == CH_PROFILE and f['kind'] == m80link.RSP and f['method'] == P_COMMIT
    pe = set_theme(cs, a, 'ember')
    assert pe['error'] is None and pe['synced'], pe
    assert cs.tap.since(mark, 'd2h', CH_PROFILE, m80link.ERR) == []   # the retry was not refused (no ERR 2 rev)
    assert len(cs.tap.dropped) == 1, cs.tap.dropped
    seq = cs.tap.dropped[0][2]
    sent = cs.tap.requests(mark, CH_PROFILE, P_COMMIT, retries=True)
    assert [e[4] for e in sent][:2] == [seq, seq], sent             # the retry: the same request again
    assert len(cs.tap.requests(mark, CH_PROFILE, P_COMMIT)) == 1    # (one request, however often it was sent)
    rsps = cs.tap.since(mark, 'd2h', CH_PROFILE, m80link.RSP, P_COMMIT)
    assert rsps and {e[4] for e in rsps} == {seq}, rsps              # (the first reply was dropped by the tap)
    assert [x[0] for x in cs.tap.actives(mark)] == ['sync']          # installed and activated once
    dbg = a.get('dbg.profile')
    assert dbg['store_changes'] == changes0 + 1
    print(f'link task stack free after the second sync: {dbg["link_stack_free"]} bytes')
    set_theme(cs, a, 'graphite')


def test_unchanged_rev_transfers_nothing(card_stack):
    """A service restart with nothing changed: the handshake activates the cached profile (ACTIVE cache, the same
    rev) and m80d only asks STATE and LIST -- no BEGIN, no upload, no COMMIT."""
    cs = card_stack
    a = cs.a
    rev = cs.synced(a)['rev']
    mark = cs.tap.mark()
    p = cs.use(a, restart=True)
    assert p['rev'] == rev
    cs.wait(lambda: cs.tap.requests(mark, CH_PROFILE, P_LIST), 'LIST after the handshake')
    assert sorted(methods(cs, mark)) == ['LIST', 'STATE'], methods(cs, mark)
    assert cs.tap.requests(mark, CH_FILES) == []
    assert cs.tap.actives(mark) == [('cache', bytes.fromhex(p['host_id']), bytes.fromhex(rev))]
    assert p['active_on_device']['source'] == 'cache'


def test_one_changed_section_is_one_upload(card_stack):
    """`m80ctl theme set paper` changes the theme section: one BEGIN, exactly one section upload (theme.cbor), one
    COMMIT, and the device shows paper from the section. Paper's section names paper's starter (`fold`), which the
    card lacks: that file, and nothing else, is uploaded with it (the section's asset, after the section)."""
    cs = card_stack
    a = cs.a
    cs.synced(a)
    card0 = cs.card()
    mark = cs.tap.mark()
    p = set_theme(cs, a, 'paper')
    want, wp = expected_theme(a, 'paper')
    p = synced_with(cs, a, want)
    assert len(wp) == 1 and harness.wallpaper_path(wp[0]) not in card0
    assert methods(cs, mark) == ['BEGIN', 'COMMIT', 'LIST'], methods(cs, mark)
    assert begins(cs, mark) == [(staged(p), len(want), sha(want))] + [
        (path, harness.WALLPAPER_BYTES, path.rsplit('/', 1)[1]) for path in missing_assets(card0, wp)]
    assert cs.tap.actives(mark) == [('sync', bytes.fromhex(p['host_id']), bytes.fromhex(p['rev']))]
    check_card(cs, p, want, wp)
    t = theme(a)
    assert (t['id'], t['source'], t['why'], t['wp']) == ('paper', 'section', None, 0)
    set_theme(cs, a, 'graphite')


def test_link_drop_mid_sync(card_stack):
    """The link drops while theme.cbor is being uploaded: the device keeps the previous profile active, the next
    HELLO discards the staging (its handshake activates the cached, previous profile again: ACTIVE cache with the old
    rev) and m80d's next handshake syncs the new profile."""
    cs = card_stack
    a = cs.a
    old = cs.synced(a)
    gen = a.link()['generation']
    mark = cs.tap.mark()
    cut = []

    def on_frame(d, f):                                   # the first chunk of the upload: pull the cable
        if not cut and d == 'h2d' and f['chan'] == CH_FILES and f['method'] == WRITE_CHUNK:
            cut.append(f['seq'])
            cs.device.request_cut()                       # (we are inside the pump's bridge poll)
    cs.tap.on_frame = on_frame
    try:
        assert a.ctl('theme', 'set', 'slate')['active']['id'] == 'slate'
        cs.wait(lambda: cut, 'the upload started (and was cut)')
    finally:
        cs.tap.on_frame = None
    a.wait_linked(60, min_generation=gen + 1, diag=cs.diagnostics)
    want, wp = expected_theme(a, 'slate')                 # slate with slate's starter (`phase`)
    new = synced_with(cs, a, want)
    assert new['rev'] != old['rev']
    hid = bytes.fromhex(old['host_id'])
    acts = cs.tap.actives(mark)
    assert acts[0] == ('cache', hid, bytes.fromhex(old['rev'])), acts      # the previous profile, still complete
    assert acts[-1] == ('sync', hid, bytes.fromhex(new['rev'])), acts
    # the cut came before any COMMIT (in the section's upload, the first one); after the reconnect a fresh BEGIN,
    # the uploads and COMMIT
    i_cut = next(e[0] for e in cs.tap.log[mark:] if e[1] == 'h2d' and e[2] == CH_FILES and e[5] == WRITE_CHUNK)
    assert [e[6]['path'] for e in cs.tap.requests(mark, CH_FILES, WRITE_BEGIN) if e[0] < i_cut] == [staged(new)]
    assert not [e for e in cs.tap.requests(mark, CH_PROFILE, P_COMMIT) if e[0] < i_cut]
    after = [e[5] for e in cs.tap.requests(mark, CH_PROFILE) if e[0] > i_cut and e[5] in (P_BEGIN, P_COMMIT)]
    assert after == [P_BEGIN, P_COMMIT], after
    check_card(cs, new, want, wp)
    assert a.get('dbg.profile')['incoming'] is False
    assert theme(a)['id'] == 'slate'
    set_theme(cs, a, 'graphite')


def test_two_services_take_turns_on_one_card(card_stack):
    """A and B (other config dir, other host_id) take turns: B's first handshake activates neutral and syncs B's own
    profile; back to A, the handshake activates A's cached profile and nothing is transferred; after a device restart
    the same; B again: its own profile, nothing transferred. Each time the device shows that computer's theme."""
    cs = card_stack
    a, b = cs.a, cs.b
    pa = cs.synced(a)
    card0 = cs.card()
    mark = cs.tap.mark()
    cs.use(b)
    pb, want, wp = first_sync(cs, b, 'graphite', mark, card0)     # B: also a fresh install (graphite, `contour`)
    hb = bytes.fromhex(pb['host_id'])
    assert pb['host_id'] != pa['host_id']
    acts = cs.tap.actives(mark)
    assert acts[0] == ('neutral', None, None) and acts[-1] == ('sync', hb, bytes.fromhex(pb['rev'])), acts
    check_card(cs, pb, want, wp)
    pb = set_theme(cs, b, 'midnight')

    def turn(svc, prof, theme_id, restart_device=False):
        # LIST orders by last_used, Unix seconds of the last activation, stamped from the device's clock at the HELLO
        # (profiles channel.md); a tie keeps host-id order. The emulated clock only lags wall time between TIME_SETs,
        # so two turns 2 s of device time apart always stamp different seconds.
        t0 = cs.device.vclock
        cs.wait(lambda: cs.device.vclock - t0 >= 2, '2 s of device time since the previous turn')
        mark = cs.tap.mark()
        if restart_device:
            boot0 = svc.link()['device']['boot_id']
            svc.ipc.call('devices.reboot', {'mode': 'normal'})
            # m80d repeats the handshake 500 ms (wall) after the REBOOT ack and the firmware resets 200 ms (virtual)
            # after it: on a slow emulator that HELLO can still reach the old boot (test_safemode.py), so wait for the
            # session with the new boot
            cs.wait(lambda: (lambda l: l['state'] == 'linked' and l['device']['boot_id'] != boot0)(svc.link()),
                    'linked to the restarted device', timeout=60)
            p = cs.synced(svc)
        else:
            p = cs.use(svc)
        assert p['rev'] == prof['rev']
        h = bytes.fromhex(p['host_id'])
        cs.wait(lambda: cs.tap.actives(mark), 'ACTIVE after the handshake')
        assert set(cs.tap.actives(mark)) == {('cache', h, bytes.fromhex(p['rev']))}, cs.tap.actives(mark)
        cs.wait(lambda: cs.tap.requests(mark, CH_PROFILE, P_LIST), 'LIST after the handshake')
        m = methods(cs, mark)
        assert set(m) == {'LIST', 'STATE'} and (restart_device or len(m) == 2), m   # (a restart: maybe 2 handshakes)
        assert cs.tap.requests(mark, CH_FILES, WRITE_BEGIN) == []
        cs.wait(lambda: theme(svc)['id'] == theme_id, f'dbg.theme {theme_id}')
        assert svc.get('dbg.profile')['active']['host_id'] == {'$bytes': p['host_id']}   # (bytes via settings.get)
        return p

    turn(a, pa, 'graphite')
    pa = turn(a, pa, 'graphite', restart_device=True)
    turn(b, pb, 'midnight')
    pa = turn(a, pa, 'graphite')
    cs.wait(lambda: len(a.ipc.call('profile.get')['device_profiles']) == 2, 'both profiles listed')
    listed = a.ipc.call('profile.get')['device_profiles']
    assert [x['host_id'] for x in listed] == [pa['host_id'], pb['host_id']]       # most recently used first


def test_forget_another_computers_profile(card_stack):
    """From A: forget B's profile on the device (FORGET) -> the card no longer holds it and A's list is refreshed;
    forgetting A's own profile is refused by the service."""
    cs = card_stack
    a = cs.a
    pa = cs.use(a)
    others = [x['host_id'] for x in pa['device_profiles'] if x['host_id'] != pa['host_id']]
    assert len(others) == 1, pa['device_profiles']
    hb = others[0]
    mark = cs.tap.mark()
    assert a.ipc.call('profile.forget_on_device', {'host_id': hb}) == {}
    cs.wait(lambda: [x['host_id'] for x in a.ipc.call('profile.get')['device_profiles']] == [pa['host_id']],
            'device_profiles without B')
    assert 'FORGET' in methods(cs, mark)
    assert cs.tap.actives(mark) == []                     # not the active profile: no activation
    card = cs.card()
    assert not any(p.startswith(f'/hosts/{hb}') for p in card)
    assert f'/hosts/{pa["host_id"]}/manifest.cbor' in card
    with pytest.raises(RuntimeError) as e:
        a.ipc.call('profile.forget_on_device', {'host_id': pa['host_id']})
    assert 'own' in str(e.value), e.value
