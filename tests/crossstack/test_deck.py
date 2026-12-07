"""Cross-stack, deck (docs/contracts/deck "Cross-stack scenario"): the real m80d with `[deck] executor = "record"` and
the emulated firmware. m80d validates and stores the layout, renders the icons and hands `deck.cbor` to the profile
sync; the keyboard draws the Quick Actions page from the card and sends presses on channel 5; m80d runs the button's
action through the recorder (one JSON line per call, nothing executed) and acknowledges it; the keyboard flashes the
tile and shows the toast.

Safety: every action goes through the RecordExecutor, never the system's (no program is started, no key event is
posted). The module checks that before the first tap: a `deck.test` of `/usr/bin/true` (harmless even if it ran) must
show up in the record file, else the module stops.

The keyboard's failure reasons are the 2026-11-15 amendment's ("The keyboard's reasons"): a failing command's toast
reads "Deploy failed: program error" while the service's log keeps "exit code 1" (the scenario text in the contract
still says the old words).

After a restart or a computer switch onto the cached profile (steps 5 and 6) the live state comes back and presses
run, also when the keyboard's handshake ACTIVE reaches m80d before the handshake's INFO is answered (the order in which
deck-host once dropped it; fixed in host-fixes-2, and each run prints which order it had).

Runs on a card stack of its own (`private_card_stack`): A and B, each with its own config dir and record file, take
turns on the device (step 6). The WireTap also records channels 5 and 0 here. Order matters within this file; nothing here
touches the session-wide stacks, so nothing is marked `disruptive`."""
import json, os, re
import pytest

import harness
from harness import CH_DECK, CH_PROFILE, m80link

FIX = os.path.join(harness.ROOT, 'docs', 'contracts', 'deck', 'fixtures')
PAGE = 4                                             # channel 5 method PAGE (docs/protocol/chan-5-deck.md), both ways
INFO = 4                                             # control (channel 0) method INFO (docs/protocol/chan-0-control.md)
OPEN = '/usr/bin/open'                               # term's program in the contract's fixture (macOS)


def config(record):
    return f'[deck]\nexecutor = "record"\nrecord_file = "{record}"\n'


@pytest.fixture(scope='module')
def ds(private_card_stack, tmp_path_factory):
    if not all(os.path.exists(p) for p in (OPEN, '/usr/bin/true', '/usr/bin/false')):
        pytest.skip(f'the contract\'s programs ({OPEN}, /usr/bin/true, /usr/bin/false) are not on this computer')
    rec = tmp_path_factory.mktemp('deck-record')
    files = {'a': str(rec / 'a.jsonl'), 'b': str(rec / 'b.jsonl')}
    with private_card_stack(prefix='m80xd-', a_config=config(files['a']), b_config=config(files['b'])) as cs:
        cs.tap.chans.update((CH_DECK, 0))  # channel 0 too: when the handshake's INFO was answered (live_state_back)
        cs.record = files
        cs.dir_rec = rec
        cs.use(cs.a)
        assert_recorder(cs, cs.a)          # before any scenario of this file runs (a failure here stops them all)
        session_display(cs, cs.a)
        yield cs


def assert_recorder(cs, svc):
    """The service runs actions through the RecordExecutor (module docs): a `deck.test` of /usr/bin/true -- harmless
    if it did run -- must appear in its record file, else stop before anything presses a button."""
    name = 'a' if svc is cs.a else 'b'
    probe = os.path.join(str(cs.dir_rec), f'probe-{name}.json')
    with open(probe, 'w') as f:
        json.dump({'type': 'command', 'params': {'program': '/usr/bin/true', 'args': ['recorder-probe']}}, f)
    r = svc.ctl('deck', 'test', probe)
    lines = recorded(cs.record[name])
    if not (lines and lines[-1]['op'] == 'command' and lines[-1]['argv'] == ['/usr/bin/true', 'recorder-probe']):
        pytest.exit(f'm80d {name.upper()} does not run actions through the RecordExecutor (record file {lines!r}, '
                    f'test {r!r}): stopping before any button is pressed', returncode=3)
    assert r['ok'] is True, r


def session_display(cs, svc):
    svc.ipc.call('power.set_policy', {'policy': harness.SESSION_POLICY})
    svc.ipc.call('power.override', {'mode': 'awake'})
    cs.wait(lambda: svc.get('dbg.power')['state'] == 'on', 'display on')


def recorded(path):
    """The record file's lines (RecordExecutor: {"t_ms", "op", ...the call's arguments})."""
    try:
        with open(path) as f:
            return [json.loads(l) for l in f if l.strip()]
    except FileNotFoundError:
        return []


# ------------------------------------------------------------------------------------------------ geometry
def axis(n):
    """grid.json's rule (deck README "Grid geometry"): gap, cell, start."""
    gap = 12 if n <= 4 else 8
    cell = (448 - (n - 1) * gap) // n
    spare = 448 - (n * cell + (n - 1) * gap)
    return gap, cell, 16 + (spare + 1) // 2


def centre(cols, rows, x, y, w=1, h=1):
    gx, cx, ox = axis(cols)
    gy, cy, oy = axis(rows)
    x0, y0 = ox + x * (cx + gx), oy + y * (cy + gy)
    return x0 + (w * cx + (w - 1) * gx) // 2, y0 + (h * cy + (h - 1) * gy) // 2


def tap(cs, xy, svc=None):
    """A tap on the panel; with `svc` (linked), first wait until no toast is up (a toast over the bottom row takes the
    touch, as it would a finger)."""
    if svc is not None:
        cs.wait(lambda: svc.get('dbg.settings')['toast'] is None, 'no toast on screen')
    with cs.device.locked() as kb:
        kb.tap(*xy)


def deck(svc):
    return svc.get('dbg.deck')


def tile(d, id_):
    return next(t for t in d['tiles'] if t['id'] == id_)


def show_deck(cs, svc):
    svc.ipc.call('settings.set', {'key': 'dbg.screen', 'value': 'deck'})
    cs.wait(lambda: svc.get('dbg.screen') == 'deck', 'the Quick Actions page shows')


def log_first(svc):
    e = svc.ipc.call('deck.log', {'limit': 1})['entries']
    return e[0] if e else None


def press(cs, svc, button, cells=(4, 4)):
    """Tap `button` (a tile of the page shown) and wait until the service has logged the run; returns (log entry,
    the new record lines, the toasts since the tap)."""
    t = tile(deck(svc), button)
    n_rec = len(recorded(cs.record['a' if svc is cs.a else 'b']))
    n_uart = len(cs.device.uart_lines())
    acks = deck(svc)['acks']
    before = log_first(svc)
    tap(cs, centre(*cells, t['x'], t['y'], t['w'], t['h']), svc)
    e = cs.wait(lambda: (lambda e: e if e and e != before and e['button'] == button else None)(log_first(svc)),
                f'deck.log lists the press of {button}')
    cs.wait(lambda: deck(svc)['acks'] > acks, f'the keyboard got the ACK of {button}')
    return e, recorded(cs.record['a' if svc is cs.a else 'b'])[n_rec:], n_uart


def toasts_after(cs, n_uart, text, timeout=10):
    """Wait for the toast `text` after UART line n_uart; returns every toast since."""
    cs.wait(lambda: any(t == text for _, t in harness.toasts(cs.device, n_uart)), f'the toast "{text}"',
            timeout=timeout)
    return harness.toasts(cs.device, n_uart)


def layout(png):
    """The pages of ipc_deck_get.json as deck.set params (the contract's step 1): the read-only members dropped, the
    `cover` image from a test PNG, `lights` and `deploy` running /usr/bin/true and /usr/bin/false (deploy's cwd
    dropped: deck.set checks that new programs exist)."""
    with open(os.path.join(FIX, 'ipc_deck_get.json')) as f:
        pages = json.load(f)['result']['pages']
    for p in pages:
        for b in p['buttons']:
            for k in ('icon', 'imported', 'state'):
                b.pop(k, None)
            if b['id'] == 'cover':
                b['icon_src'] = png
            elif b['id'] == 'lights':
                b['action']['params']['program'] = '/usr/bin/true'
            elif b['id'] == 'deploy':
                b['action']['params']['program'] = '/usr/bin/false'
                b['action']['params'].pop('cwd', None)
    return {'pages': pages}


def write_png(path):
    from PIL import Image
    img = Image.new('RGB', (200, 160))
    for y in range(160):
        for x in range(200):
            img.putpixel((x, y), ((x * 5) & 255, (y * 3) & 255, (x ^ y) & 255))
    img.save(path)
    return path


def active_before_linked(cs, mark):
    """The first ACTIVE since mark reached the service before the device answered that session's INFO (so before
    m80-link published Linked for it): the order in which deck-host once dropped the ACTIVE (fixed in host-fixes-2)."""
    acts = cs.tap.since(mark, 'd2h', CH_PROFILE, m80link.EVT, 4)
    if not acts:
        return False
    infos = [e for e in cs.tap.since(mark, 'd2h', 0, m80link.RSP, INFO) if e[7] == acts[0][7]]
    return bool(infos) and acts[0][0] < infos[0][0]


def live_state_back(cs, svc, mark, what):
    """After a handshake that activated the cached profile (a restart, a computer switch): the handshake's ACTIVE
    names this computer with source cache (profile.get active_on_device), the service sends STATE_SET {"button":
    "lights", "on": true} after that ACTIVE -- whichever comes first, the ACTIVE or INFO's answer (printed: which order
    this run had) -- and the tile shows on."""
    early = active_before_linked(cs, mark)
    cs.wait(lambda: tile(deck(svc), 'lights')['look'] == 'on', what)
    print(f'\n{what}: the handshake\'s ACTIVE came before INFO\'s answer: {early}')
    active_i = [e[0] for e in cs.tap.since(mark, 'd2h', CH_PROFILE, m80link.EVT, 4)]
    assert active_i, 'no ACTIVE after the handshake'
    sets = [e[6] for e in cs.tap.since(mark, 'h2d', CH_DECK, m80link.EVT, 2) if e[0] > active_i[-1]]
    assert {'button': 'lights', 'on': True} in sets, sets
    p = svc.ipc.call('profile.get')
    act = p['active_on_device'] or {}
    assert (act.get('host_id'), act.get('source')) == (p['host_id'], 'cache'), p['active_on_device']


def delivered(cs, svc, rev):
    return cs.wait(lambda: (lambda g: g if g['rev'] == rev and g['delivery']['state'] == 'delivered' else None)(
        svc.ipc.call('deck.get')), f'deck rev {rev} delivered', timeout=120)


# ------------------------------------------------------------------------------------------------ scenarios
def test_layout_reaches_the_keyboard_with_its_icons(ds):
    """Step 1: `m80ctl deck set` with the contract's pages -> after the profile sync `dbg.deck` shows page `main` with
    its 7 tiles, `delivery` is `delivered`, and every icon the layout names is on the card at
    `/cache/icons/<hh>/<hex>`. (The fixture has checked that the recorder is the executor.)"""
    cs, a = ds, ds.a
    spec = os.path.join(str(cs.dir_rec), 'layout.json')
    with open(spec, 'w') as f:
        json.dump(layout(write_png(os.path.join(str(cs.dir_rec), 'site.png'))), f)
    mark = cs.tap.mark()
    res = a.ctl('deck', 'set', spec)
    assert [p['id'] for p in res['pages']] == ['main', 'media']
    cover = next(b for b in res['pages'][0]['buttons'] if b['id'] == 'cover')
    assert re.fullmatch(r'img:[0-9a-f]{64}', cover['icon_src']), cover
    g = delivered(cs, a, res['rev'])
    icons = {b['icon'] for p in g['pages'] for b in p['buttons'] if b['icon']}
    card = cs.card()
    missing = sorted(h for h in icons if f'/cache/icons/{h[:2]}/{h}' not in card)
    assert icons and not missing, (missing, sorted(p for p in card if p.startswith('/cache')), cs.tap.uploads(mark))
    d = cs.wait(lambda: (lambda d: d if d['why'] is None and d['page'] == 'main' else None)(deck(a)),
                'the layout on the keyboard')
    assert (d['view'], d['attached'], d['pages'], d['stack']) == ('grid', True, 2, ['main']), d
    assert [t['id'] for t in d['tiles']] == ['mute', 'term', 'lights', 'lock', 'deploy', 'cover', 'more'], d
    # the page loads a tile's icon file when it draws the tile (until then dbg.deck reads it as "missing")
    show_deck(cs, a)
    want = {'mute': 'glyph', 'term': 'glyph', 'lights': 'glyph', 'lock': 'glyph', 'deploy': 'glyph', 'cover': 'image',
            'more': 'glyph'}
    d = cs.wait(lambda: (lambda d: d if {t['id']: t['icon'] for t in d['tiles']} == want else None)(deck(a)),
                'every tile draws its icon from the card')
    assert {t['id']: t['label'] for t in d['tiles']}['term'].upper() == 'TERMINAL'
    host = a.ipc.call('profile.get')['host_id']
    assert f'/hosts/{host}/deck.cbor' in card
    sec = a.get('dbg.profile')['sections']
    assert ('deck', 'present') in [(s['name'], s['status']) for s in sec], sec


def test_presses_run_through_the_recorder_and_are_acknowledged(ds):
    """Step 2: a tap on `term` -> one `command` line with argv ["/usr/bin/open", "-a", "Terminal"], the ACK flashes
    the tile (a quick run: no toast), `deck.log` lists it first; `lights` (a toggle) -> STATE_SET on, the tile shows
    on; `deploy` -> "Deploy failed: program error" on the keyboard, "exit code 1" in the service's log."""
    cs, a = ds, ds.a
    show_deck(cs, a)
    mark = cs.tap.mark()
    e, rec, n = press(cs, a, 'term')
    assert [(l['op'], l['argv']) for l in rec] == [('command', [OPEN, '-a', 'Terminal'])], rec
    assert (e['source'], e['ok'], e['result'], e['page'], e['label']) == ('press', True, 'ok', 'main', 'Terminal'), e
    assert not [t for t in harness.toasts(cs.device, n) if 'Terminal' in t[1]]           # a quick run flashes only
    inputs = [x[6] for x in cs.tap.since(mark, 'd2h', CH_DECK, m80link.EVT, 3)]          # INPUT on the wire
    assert [(x['page'], x['button'], x['ev']) for x in inputs] == [('main', 'term', 'down'), ('main', 'term', 'up')]
    assert len({x['press'] for x in inputs}) == 1, inputs

    mark = cs.tap.mark()
    e, rec, n = press(cs, a, 'lights')
    assert [(l['op'], l['argv']) for l in rec] == [('command', ['/usr/bin/true', 'toggle', 'desk'])], rec
    assert (e['ok'], e['result']) == (True, 'ok'), e
    cs.wait(lambda: tile(deck(a), 'lights')['look'] == 'on', 'the lights tile shows on')
    sets = [s[6] for s in cs.tap.since(mark, 'h2d', CH_DECK, m80link.EVT, 2)]
    assert sets == [{'button': 'lights', 'on': True}], sets                  # STATE_SET on, before the ACK
    ack = [s for s in cs.tap.since(mark, 'h2d', CH_DECK, m80link.EVT, 5)]
    assert ack and ack[0][0] > cs.tap.since(mark, 'h2d', CH_DECK, m80link.EVT, 2)[0][0], ack
    g = a.ipc.call('deck.get')
    assert next(b for b in g['pages'][0]['buttons'] if b['id'] == 'lights')['state'] == {'on': True}

    mark = cs.tap.mark()
    e, rec, n = press(cs, a, 'deploy')
    assert [(l['op'], l['argv']) for l in rec] == [('command', ['/usr/bin/false', '--prod'])], rec
    assert (e['ok'], e['result'], e['detail']) == (False, 'failed', 'exit code 1'), e       # the log: the full detail
    acks = [s[6] for s in cs.tap.since(mark, 'h2d', CH_DECK, m80link.EVT, 5)]
    assert [(x['button'], x['ok'], x.get('reason')) for x in acks] == [('deploy', False, 'program error')], acks
    shown = toasts_after(cs, n, 'Deploy failed: program error')                            # the keyboard's form
    assert ('failed', 'Deploy failed: program error') in shown, shown
    assert tile(deck(a), 'lights')['look'] == 'on'                     # a failed run elsewhere changes nothing


def test_a_locked_computer_refuses_presses(ds):
    """Step 3: with `<record_file>.locked` present a tap on `term` is refused: "Terminal failed: computer locked" on
    the keyboard, `refused` in the log, nothing recorded."""
    cs, a = ds, ds.a
    show_deck(cs, a)
    marker = cs.record['a'] + '.locked'
    open(marker, 'w').close()
    try:
        e, rec, n = press(cs, a, 'term')
        assert rec == [], rec
        assert (e['ok'], e['result'], e['detail'], e['ms']) == (False, 'refused', 'computer locked', None), e
        toasts_after(cs, n, 'Terminal failed: computer locked')
    finally:
        os.remove(marker)


def test_folder_and_page_action(ds):
    """Step 4: the `more` folder opens `media` (the keyboard sends PAGE "media"); the `main` button there, a `page`
    action, makes the service send PAGE "main" and the keyboard returns to `main` (no executor call)."""
    cs, a = ds, ds.a
    show_deck(cs, a)
    mark = cs.tap.mark()
    t = tile(deck(a), 'more')
    tap(cs, centre(4, 4, t['x'], t['y']), a)
    cs.wait(lambda: deck(a)['page'] == 'media', 'the media folder page open')
    d = deck(a)
    assert d['stack'] == ['main', 'media'] and d['tiles'][0]['kind'] == 'back', d
    cs.wait(lambda: [e[6] for e in cs.tap.since(mark, 'd2h', CH_DECK, m80link.EVT, PAGE)] == [{'page': 'media'}],
            'PAGE media to the host')
    mark = cs.tap.mark()
    e, rec, n = press(cs, a, 'main')
    assert rec == [] and (e['ok'], e['result'], e['page']) == (True, 'ok', 'media'), (e, rec)
    cs.wait(lambda: deck(a)['page'] == 'main', 'back on the main page')
    host_pages = [e[6] for e in cs.tap.since(mark, 'h2d', CH_DECK, m80link.EVT, PAGE)]
    assert host_pages == [{'page': 'main'}], host_pages
    assert deck(a)['stack'] == ['main']


def test_restart_resends_live_state_and_no_computer_makes_tiles_unavailable(ds):
    """Step 5: m80d restarted -> after the handshake `lights` is on again (the activation cleared it, the service sent
    it after ACTIVE, whichever came first, the ACTIVE or INFO's answer), and a press in that session runs and is
    acknowledged. m80d stopped -> 15 s later a tap on `term` is not a press (no INPUT) but the information toast
    "Terminal needs the computer"; the layout stays."""
    cs, a = ds, ds.a
    mark = cs.tap.mark()
    cs.use(a, restart=True)
    session_display(cs, a)
    acts = cs.tap.actives(mark)
    assert acts and acts[-1][0] == 'cache', acts
    live_state_back(cs, a, mark, 'lights on again after the handshake')
    show_deck(cs, a)
    e, rec, n = press(cs, a, 'term')                                    # presses of this session act
    assert [(l['op'], l['argv']) for l in rec] == [('command', [OPEN, '-a', 'Terminal'])], rec
    assert (e['ok'], e['result']) == (True, 'ok'), e
    d0 = deck(a)

    a.stop()
    t0 = cs.device.vclock
    cs.wait(lambda: cs.device.vclock - t0 >= 16, '16 s of device time without the computer', timeout=16)
    n = len(cs.device.uart_lines())
    t = tile(d0, 'term')
    tap(cs, centre(4, 4, t['x'], t['y']))
    toasts_after(cs, n, 'Terminal needs the computer')
    assert ('info', 'Terminal needs the computer') in harness.toasts(cs.device, n)
    cs.use(a)                                                            # the computer is back
    session_display(cs, a)
    cs.wait(lambda: deck(a)['attached'], 'the deck sees the computer again')   # (set at the next link tick)
    d = deck(a)
    assert ([x['id'] for x in d['tiles']], d['pages'], d['attached']) == ([x['id'] for x in d0['tiles']], 2, True), d
    assert d['inputs'] == d0['inputs'], (d0['inputs'], d['inputs'])     # Unavailable tiles take no press (no INPUT)


def test_two_computers_take_turns_with_their_own_layouts(ds):
    """Step 6: B (its own config dir and layout) linked instead of A: the keyboard shows B's layout; A again: A's."""
    cs, a, b = ds, ds.a, ds.b
    cs.use(b)
    assert_recorder(cs, b)
    session_display(cs, b)
    spec = os.path.join(str(cs.dir_rec), 'layout-b.json')
    with open(spec, 'w') as f:
        json.dump({'pages': [{'id': 'main', 'name': 'Main', 'cols': 3, 'rows': 3, 'buttons': [
            {'id': 'one', 'x': 0, 'y': 0, 'kind': 'push', 'label': 'One', 'hue': 4,
             'action': {'type': 'command', 'params': {'program': '/usr/bin/true'}}},
            {'id': 'two', 'x': 2, 'y': 2, 'kind': 'push', 'label': 'Two', 'hue': 5,
             'action': {'type': 'command', 'params': {'program': '/usr/bin/true'}}}]}]}, f)
    res = b.ctl('deck', 'set', spec)
    delivered(cs, b, res['rev'])
    cs.wait(lambda: [t['id'] for t in deck(b)['tiles']] == ['one', 'two'], "B's layout on the keyboard")
    assert deck(b)['pages'] == 1
    mark = cs.tap.mark()
    cs.use(a)
    session_display(cs, a)
    cs.wait(lambda: [t['id'] for t in deck(a)['tiles']] == ['mute', 'term', 'lights', 'lock', 'deploy', 'cover',
                                                             'more'], "A's layout on the keyboard again")
    live_state_back(cs, a, mark, "A's live state again")
    show_deck(cs, a)
    e, rec, n = press(cs, a, 'term')                                    # presses of this session act
    assert [(l['op'], l['argv']) for l in rec] == [('command', [OPEN, '-a', 'Terminal'])] and e['ok'], (e, rec)
    cs.use(b)
    cs.wait(lambda: [t['id'] for t in deck(b)['tiles']] == ['one', 'two'], "B's layout again")
    cs.use(a)
