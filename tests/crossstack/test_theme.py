"""Cross-stack, theme (docs/contracts/theme): the real m80d resolves themes and hands this computer's theme to the
profile feature as the section theme.cbor; the emulated firmware applies it after the profile sync, lists the user
themes in its picker, and reports a pick made on the keyboard (settings-device CHANGED, key "theme"), which m80d
applies to the active scope or refuses.

Runs on `card_stack` (conftest.py: a device WITH an SD card and m80d A) after test_profile.py; starts and ends with A
linked and graphite in effect. Taps go through the emulated touch controller (`with device.locked() as kb: kb.tap`),
card centres from design/screens/keyboard/settings.md (two columns of 218 x 124 cards from (16, 56), gap 12)."""
import json, os
import pytest

import harness
from harness import CH_FILES, WRITE_BEGIN, m80link

FIX = os.path.join(harness.ROOT, 'docs', 'contracts', 'theme', 'fixtures')
BUILTINS = ['graphite', 'slate', 'midnight', 'ember', 'paper']


def centre(i):
    """Middle of picker slot i (0-5)."""
    return 16 + (i % 2) * 230 + 109, 56 + (i // 2) * 136 + 62


@pytest.fixture
def a(card_stack):
    """A linked and synced, the panel lit and still (A's awake override; a new A process has no record of it)."""
    cs = card_stack
    cs.use(cs.a)
    cs.a.ipc.call('power.set_policy', {'policy': harness.SESSION_POLICY})
    cs.a.ipc.call('power.override', {'mode': 'awake'})
    cs.wait(lambda: cs.a.get('dbg.power')['state'] == 'on', 'display on')
    yield cs.a
    with harness.contextlib.suppress(Exception):
        cs.a.ipc.call('settings.set', {'key': 'dbg.settings', 'value': {'close': True}})


def dbg_theme(svc):
    return svc.get('dbg.theme')


def wait_theme(cs, svc, theme_id, source='section'):
    return cs.wait(lambda: (lambda t: t if (t['id'], t['source']) == (theme_id, source) else None)(dbg_theme(svc)),
                   f'dbg.theme {theme_id} from the {source}')


def set_theme(cs, svc, theme_id):
    rev0 = svc.ipc.call('profile.get')['rev']
    assert svc.ctl('theme', 'set', theme_id)['active']['id'] == theme_id
    cs.wait(lambda: svc.ipc.call('profile.get')['rev'] != rev0, f'new profile rev ({theme_id})')
    cs.synced(svc)
    return wait_theme(cs, svc, theme_id)


def open_picker(cs, svc):
    svc.ipc.call('settings.set', {'key': 'dbg.screen', 'value': 'settings'})
    svc.ipc.call('settings.set', {'key': 'dbg.settings', 'value': {'open': 'theme_row'}})
    return cs.wait(lambda: (lambda p: p if p['open'] else None)(svc.get('dbg.theme_page')), 'the Theme sub-page open')


def save_home(cs, svc, name):
    """Home as the panel shows it now (dock auto-hidden, panel lit and still) -> build/screens/<name>.png."""
    svc.ipc.call('settings.set', {'key': 'dbg.screen', 'value': 'home'})
    cs.wait(lambda: svc.get('dbg.screen') == 'home', 'Home shows')
    cs.wait(lambda: (lambda p: p['chrome_hidden'] and p['state'] == 'on' and not p['refreshing'])(
        svc.get('dbg.power')), 'Home settled (dock hidden, lit)')
    t0 = cs.device.vclock
    cs.wait(lambda: cs.device.vclock - t0 >= 1.0, 'one more second')
    out = os.path.join(harness.ROOT, 'build', 'screens')
    os.makedirs(out, exist_ok=True)
    cs.device.frame().save(os.path.join(out, name + '.png'))


def tap(cs, xy):
    with cs.device.locked() as kb:
        kb.tap(*xy)


def last_report(svc, key):
    r = svc.ipc.call('settings_device.get')['recent']
    return next((x for x in r if x['key'] == key), None)


def wait_report(cs, svc, key, n_before):
    """The newest answered report of `key` after `n_before` reports of any key had been answered."""
    def got():
        r = svc.ipc.call('settings_device.get')['recent']
        return r[0] if len(r) > n_before and r[0]['key'] == key else None
    return cs.wait(got, f'm80d answered a {key} report')


def n_reports(svc):
    return len(svc.ipc.call('settings_device.get')['recent'])


# ------------------------------------------------------------------------------------------------ scenarios
def test_theme_set_reaches_the_device_with_one_full_repaint(card_stack, a):
    """`m80ctl theme set paper`: after the sync the device shows paper from the section, with exactly one full
    repaint; a service restart keeps the choice (no transfer, no repaint); `theme set graphite` brings it back."""
    cs = card_stack
    t0 = set_theme(cs, a, 'graphite') if a.ipc.call('theme.get')['active']['id'] != 'graphite' else wait_theme(
        cs, a, 'graphite')
    r0 = t0['repaints']
    t = set_theme(cs, a, 'paper')
    assert (t['scheme'], t['colors'], t['why'], t['repaints']) == ('light', 49, None, r0 + 1), t
    save_home(cs, a, 'crossstack_home_paper_from_m80d')            # (a screen for the integration report)
    rev = a.ipc.call('profile.get')['rev']
    mark = cs.tap.mark()
    cs.use(a, restart=True)                                        # a new m80d process, same config
    assert a.ipc.call('theme.get')['active']['id'] == 'paper' and a.ipc.call('profile.get')['rev'] == rev
    assert cs.tap.uploads(mark) == []
    t = wait_theme(cs, a, 'paper')
    assert t['repaints'] == r0 + 1                                 # the cache activation re-applied it: no repaint
    a.ipc.call('power.override', {'mode': 'awake'})
    t = set_theme(cs, a, 'graphite')
    assert (t['scheme'], t['repaints']) == ('dark', r0 + 2), t


def test_user_theme_import_reaches_the_picker_as_an_alt_card(card_stack, a, tmp_path):
    """`m80ctl theme import` of a user theme (Tide: Midnight's colours under its own id): the section gains it in
    `alt`, the device lists it after the built-ins (six themes: the sixth card, no hint card)."""
    cs = card_stack
    src = json.load(open(os.path.join(FIX, 'source_midnight.json')))
    src.update(id='tide', name='Tide')
    path = tmp_path / 'tide.json'
    path.write_text(json.dumps(src))
    rev0 = a.ipc.call('profile.get')['rev']
    a.ctl('theme', 'import', str(path))
    info = next(x for x in a.ipc.call('theme.list')['themes'] if x['id'] == 'tide')
    assert (info['builtin'], info['on_keyboard']) == (False, True)
    cs.wait(lambda: a.ipc.call('profile.get')['rev'] != rev0, 'new profile rev (alt)')
    cs.synced(a)
    cs.wait(lambda: dbg_theme(a)['alt'] == 1, 'dbg.theme alt 1')
    assert dbg_theme(a)['id'] == 'graphite'                        # importing does not activate
    p = open_picker(cs, a)
    assert p['themes'] == BUILTINS + ['tide'] and p['names'][-1] == 'Tide', p
    assert p['slots'] == BUILTINS + ['tide'] and p['ring'] == 0, p


def test_keyboard_pick_is_reported_accepted_and_comes_back_as_the_section(card_stack, a):
    """A pick of Slate on the keyboard's Theme page with m80d attached: reported (CHANGED theme "slate"), applied by
    m80d to the active scope exactly as theme.set would (theme.get), answered ok; the section syncs back and the
    device ends on slate from the section, with nothing stored in its NVS."""
    cs = card_stack
    stored = dbg_theme(a)['stored']
    open_picker(cs, a)
    n = n_reports(a)
    rev0 = a.ipc.call('profile.get')['rev']
    tap(cs, centre(1))
    r = wait_report(cs, a, 'theme', n)
    assert (r['value'], r['outcome'], r['reason']) == ('slate', 'ok', None), r
    act = a.ipc.call('theme.get')['active']
    assert act['id'] == 'slate' and act['scope'] in ('global', 'this_computer')
    cs.wait(lambda: a.ipc.call('profile.get')['rev'] != rev0, 'new profile rev (the pick)')
    cs.synced(a)
    t = wait_theme(cs, a, 'slate')
    assert t['stored'] == stored, t                               # a pick with a computer attached is never stored
    s = a.get('dbg.settings')
    assert s['pending'] == [] and s['toast'] is None, s
    assert s['open'] == 'theme_row', s                             # the picker stays open after a pick (design)
    assert a.get('dbg.theme_page')['ring'] == 1


def test_refused_pick_reverts_with_the_toast(card_stack, a, tmp_path):
    """The keyboard holds a user theme the service no longer has (Tide, deleted on the desktop while the new section
    could not reach the device yet): a pick of it is refused by m80d ("unknown theme"), the keyboard shows the toast
    "Theme failed: unknown theme" and returns to its section's theme. Deterministic: a large `files.push` keeps the
    device's files channel busy, so the profile upload after theme.delete gets ERR 3 and waits (README "Sync" 5);
    once the push is cancelled the section without Tide arrives."""
    cs = card_stack
    assert dbg_theme(a)['alt'] == 1 and a.get('dbg.theme_page')['themes'][-1] == 'tide'
    active = a.ipc.call('theme.get')['active']['id']
    big = tmp_path / 'busy.bin'
    big.write_bytes(os.urandom(6 << 20))
    xfer = a.ipc.call('files.push', {'local': str(big), 'remote': '/crossstack/busy.bin'})['xfer_id']
    try:
        cs.wait(lambda: a.get('dbg.files')['xfer'] is not None, 'the push runs on the device')
        mark = cs.tap.mark()
        a.ipc.call('theme.delete', {'id': 'tide'})
        busy = lambda: [e for e in cs.tap.since(mark, 'd2h', CH_FILES, m80link.ERR, WRITE_BEGIN)]     # noqa: E731
        cs.wait(busy, 'the profile upload refused as busy (ERR 3)')
        assert busy()[0][6]['code'] == 3, busy()
        assert a.get('dbg.theme_page')['themes'][-1] == 'tide'    # the device still has the old section
        open_picker(cs, a)
        n = n_reports(a)
        tap(cs, centre(5))                                         # Tide
        r = wait_report(cs, a, 'theme', n)
        assert (r['value'], r['outcome'], r['reason']) == ('tide', 'rejected', 'unknown theme'), r
        cs.wait(lambda: a.get('dbg.settings')['toast'] == 'Theme failed: unknown theme', 'the toast')
        wait_theme(cs, a, active)                                  # back to the section's theme
        x = next(t for t in a.ipc.call('files.transfers')['transfers'] if t['xfer_id'] == xfer)
        print(f'\nrefused pick done with the push at {x["bytes"]} of {x["total"]} bytes ({x["state"]})')
        assert a.ipc.call('theme.get')['active']['id'] == active   # nothing changed on the service
        assert a.get('dbg.files')['xfer'] is not None, 'the push ended too early to prove the busy path'
    finally:
        a.ipc.call('files.cancel', {'xfer_id': xfer})
    cs.wait(lambda: a.get('dbg.files')['xfer'] is None, 'the cancelled push is gone from the device')
    cs.wait(lambda: dbg_theme(a)['alt'] == 0, 'the section without Tide arrived', timeout=180)
    cs.synced(a)
    assert a.get('dbg.theme_page')['themes'] == BUILTINS
    set_theme(cs, a, 'graphite')


def test_largest_section_and_the_link_task_stack(card_stack, a, tmp_path):
    """Eight user themes (the most `alt` carries, 48-byte names): the section grows to its largest wave-2 size, syncs
    in one profile COMMIT and activates on the link task with the theme consumer decoding every entry. The link task
    (6 KiB, the hw build's 5 s watchdog) keeps headroom: its high-water mark is reported (dbg.profile
    link_stack_free, printed) and must stay above 1 KiB. Afterwards the themes are deleted again."""
    cs = card_stack
    bases = ['graphite', 'slate', 'midnight', 'ember', 'paper', 'graphite', 'slate', 'midnight']
    ids = [f'u{i}' for i in range(8)]
    rev0 = a.ipc.call('profile.get')['rev']
    for i, (tid, base) in enumerate(zip(ids, bases)):
        src = json.load(open(os.path.join(FIX, f'source_{base}.json')))
        src.update(id=tid, name=(f'User theme {i} ' + 'x' * 48)[:48])
        path = tmp_path / f'{tid}.json'
        path.write_text(json.dumps(src))
        assert a.ipc.call('theme.import', {'path': str(path)}) == {'id': tid}
    cs.wait(lambda: a.ipc.call('profile.get')['rev'] != rev0, 'new profile rev (eight user themes)')
    p = cs.synced(a)
    size = next(s['bytes'] for s in p['sections'] if s['name'] == 'theme')
    cs.wait(lambda: dbg_theme(a)['alt'] == 8, 'dbg.theme alt 8')
    prof = a.get('dbg.profile')
    # every section the firmware registers, in their order: theme (100), then deck-fw's deck (200), absent: this
    # scenario's profile has no Quick Actions layout; then gaps1-stats-fw's stats, absent: the default layout has no
    # section; between them home-fw's home, present: every profile carries the Home layout (home contract)
    home = next(s['bytes'] for s in p['sections'] if s['name'] == 'home')
    assert [(s['name'], s['status'], s['bytes']) for s in prof['sections']] == \
        [('theme', 'present', size), ('deck', 'absent', 0), ('home', 'present', home), ('stats', 'absent', 0)], prof
    free = prof['link_stack_free']
    print(f'\ntheme section {size} bytes (8 alt entries); link task stack free: {free} bytes')
    assert free >= 1024, free
    t = open_picker(cs, a)
    assert t['themes'] == BUILTINS + ids and t['pages'] == 3, t
    rev1 = p['rev']
    for tid in ids:
        a.ipc.call('theme.delete', {'id': tid})
    cs.wait(lambda: a.ipc.call('profile.get')['rev'] != rev1, 'new profile rev (deleted)')
    cs.synced(a)
    cs.wait(lambda: dbg_theme(a)['alt'] == 0, 'dbg.theme alt 0')


def test_global_slot_edit_in_this_computers_scope_leaves_the_device_unchanged(card_stack, a):
    """gaps1 "Row 7" (cross-stack list, test_theme.py): with this computer's scope active, `theme.set {"id": "paper",
    "slot": "global"}` changes only the configuration: no new profile rev, no BEGIN, no upload, the device's theme
    stays; `theme.get {"slot": "global"}` is paper. The scope and the global slot are put back afterwards."""
    cs = card_stack
    if a.ipc.call('theme.get')['active']['id'] != 'graphite':
        set_theme(cs, a, 'graphite')
    try:
        act = a.ipc.call('theme.set', {'scope': 'this_computer'})['active']
        assert (act['id'], act['scope']) == ('graphite', 'this_computer'), act
        p0 = cs.synced(a)                                          # (the section is the same theme: nothing to send)
        mark = cs.tap.mark()
        r = a.ipc.call('theme.set', {'id': 'paper', 'slot': 'global'})
        assert (r['active']['id'], r['active']['scope']) == ('graphite', 'this_computer'), r
        t0 = cs.device.vclock
        cs.wait(lambda: cs.device.vclock - t0 >= 3, '3 s of device time (the profile debounce is 200 ms)')
        p = a.ipc.call('profile.get')
        assert (p['rev'], p['synced']) == (p0['rev'], True), (p0['rev'], p)
        assert cs.tap.requests(mark, harness.CH_PROFILE) == [] and cs.tap.requests(mark, CH_FILES) == []
        assert (dbg_theme(a)['id'], dbg_theme(a)['source']) == ('graphite', 'section')
        g = a.ipc.call('theme.get', {'slot': 'global'})
        assert g['id'] == 'paper' and a.ipc.call('theme.get')['slots'] == {'global': 'paper',
                                                                          'this_computer': 'graphite'}, g
    finally:
        a.ipc.call('theme.set', {'id': 'graphite', 'slot': 'global'})
        a.ipc.call('theme.set', {'scope': 'global'})
    cs.synced(a)
    assert a.ipc.call('theme.get')['active']['id'] == 'graphite' and dbg_theme(a)['id'] == 'graphite'
