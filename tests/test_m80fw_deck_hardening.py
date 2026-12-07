"""Quick Actions (deck-fw) on a slow card and with a computer that stops reading: the three hardware-readiness fixes of
firmware/components/deck (deck_gc.c, deck_icons.c, deck_esp.c, deck_screen.c) proven in the emulator.

* The icon clean-up after a FORGET, with 16 cached profiles whose sections are near the contract's worst case and a
  full /cache/icons/ (256 subdirectories): it runs in the background, the link answers every PING within
  LINK_BOUND_MS all the while, no task watchdog fires, and it removes exactly what the contract says (read back from
  the card). Also on the test build (hardware profile: USB link, a task watchdog that panics after 5 s): no reset.
* A 6 x 6 page of 36 icon files, each in its own /cache/icons/<hh>/ among 256 others, activated while the page is
  shown: a touch made while its files load is read at once (the pressed look in the frame and INPUT down within
  TOUCH_BOUND_MS) and, held, is a long press 500 ms after the touch; the tiles are drawn without their icons first
  and every icon is drawn once its file is in.
* Nothing is read for the page while it cannot be seen (Home shown); it is read once the page is shown.
* The computer keeps the port open and stops reading (hardware build, USB): the LVGL task keeps drawing (a press
  shows its pressed look, then its long-press ring, while the link task waits for room in the full TX FIFO); the
  press reaches the computer once it reads again (the sender task waited instead of the LVGL task); unacknowledged, it
  never looks acknowledged: 5 s after its run event the failed flash and "<Label> failed: no reply".

The card's latency (emu/periph/sdmmc.py SdCard.latency) is SLOW: every data read command takes 0.5 ms plus 50 us per
512-byte block, every write 2 ms plus 50 us per block -- a modest real card, on which the command latency dominates
the single-sector reads FatFs makes for directory walks, FAT lookups and small files. Times are virtual (the
emulator's clock).
"""
import hashlib, os
import cbor2
import pytest
from m80fw_util import ROOT, FW, requires_fw, Mass80, hello, hold_lit, assert_healthy, theme_colors, CONTROL, PING, \
    m80link
from test_m80fw_files import make_sd, discard_sd, fat_tree
import test_m80fw_deck as D

pytestmark = requires_fw

SLOW = dict(read_ms=0.5, write_ms=2.0, block_us=50)
LINK_BOUND_MS = 250          # a PING's round trip while the clean-up runs (the old one held the link for seconds)
TOUCH_BOUND_MS = 100         # touch to pressed look and INPUT down while 36 icon files load (old: the whole load)
TEST_FW = os.path.join(ROOT, 'firmware', 'build-test', 'm80fw.bin')
PROFILE, FORGET = 7, 5
T = theme_colors('graphite')


def sha(b): return hashlib.sha256(b).digest()


def deck_io(kb): return kb.link_get('dbg.deck_io')


def watchdog_lines(kb): return [l for l in kb.lines if 'task_wdt' in l or 'Task watchdog' in l]


def stacks_ok(kb, need=1024):
    """The deck's two tasks (and the ones it runs on) kept at least `need` bytes of stack."""
    s = deck_io(kb)['stack_free']
    assert s['deck_io'] >= need and s['deck_tx'] >= need, s
    assert s['link'] >= 512 and s['lvgl'] >= 512, s
    return s


# ------------------------------------------------------------------------------------------------ the clean-up
N_PROFILES = 16


def host_id(p): return bytes([0xC0 + p]) + bytes(15)


def icon_hash(p, page, n): return sha(f'icon {p} {page} {n}'.encode())


def big_section(p):
    """README "Size"'s worst case with this profile's own ids and icons: 16 pages of 6 x 6, 561 buttons, every key at
    its maximum (about 124 KB)."""
    def pid(i): return (f'page{i:02d}' + 'x' * 32)[:32]
    pages = []
    for i in range(16):
        bs = []
        for y in range(6):
            for x in range(6):
                if i > 0 and (x, y) == (0, 0):
                    continue
                n = len(bs)
                bs.append({'id': (f'p{i:02d}b{n:02d}' + 'y' * 32)[:32], 'x': x, 'y': y, 'kind': 'folder',
                           'label': 'L' * 48, 'icon': icon_hash(p, i, n), 'fill': True, 'hue': 8, 'bg': 0xFFFFFF,
                           'fg': 0xFFFFFF, 'target': pid((i + 1) % 16 or 1)})
        pages.append({'id': pid(i), 'cols': 6, 'rows': 6, 'buttons': bs})
    return cbor2.dumps({'v': 1, 'pages': pages}, canonical=True)


def tiny_icon(seed):
    return b'M80I' + bytes([4, 0, 4, 0, 2, 0, 0, 0]) + bytes((seed + i) & 0xFF for i in range(16))


def gc_card():
    """16 cached profiles, and in every /cache/icons/<hh>/ one file a profile names and one stray. Returns (files,
    {path: owner profile or None for a stray})."""
    files, owner = {}, {}
    named = {}
    for p in range(N_PROFILES):
        s = big_section(p)
        d = f'/hosts/{host_id(p).hex()}'
        files[f'{d}/deck.cbor'] = s
        files[f'{d}/manifest.cbor'] = cbor2.dumps({'v': 1, 'host_id': host_id(p), 'rev': bytes(8), 'name': f'C{p}',
                                                   'files': {'deck.cbor': sha(s)}}, canonical=True)
        for i in range(16):
            for n in range(36 if i == 0 else 35):
                named.setdefault(icon_hash(p, i, n)[0], (icon_hash(p, i, n), p))
    for hh in range(256):
        h, p = named[hh]                                    # (every prefix is named by some profile)
        files[D.icon_path(h.hex())] = tiny_icon(hh)
        owner[D.icon_path(h.hex())] = p
        stray = bytes([hh]) + sha(b'stray %d' % hh)[1:]
        files[D.icon_path(stray.hex())] = tiny_icon(hh + 1)
        owner[D.icon_path(stray.hex())] = None
    return files, owner


@pytest.fixture(scope='module')
def gc_image(tmp_path_factory):
    files, owner = gc_card()
    assert len(files[f'/hosts/{host_id(0).hex()}/deck.cbor']) > 120_000
    img = make_sd(str(tmp_path_factory.mktemp('deck-gc-sd')), files, size_mb=64)
    yield img, owner
    discard_sd(None, img)


def pings_through_cleanup(kb, forget):
    """FORGET `forget`, then PING every 200 ms until the clean-up it started is over; returns (round trips in ms, gc
    states seen while pinging, the last dbg.deck_io gc)."""
    assert kb.link_request(PROFILE, FORGET, {'host_id': host_id(forget)}, timeout_ms=20_000) == {}
    rtts, states, gc = [], set(), None
    end = kb.ms + 120_000
    while True:
        t0 = kb.ms
        kb.link_request(CONTROL, PING, {'n': len(rtts)}, timeout_ms=20_000)
        rtts.append(kb.ms - t0)
        if len(rtts) % 5 == 0:
            gc = deck_io(kb)['gc']
            states.add(gc['state'])
            if gc['state'] == 'idle' and gc['runs'] >= 1:
                break
        assert kb.ms < end, f'the clean-up did not finish: {gc}'
        kb.run_ms(200)
    return rtts, states, gc


def check_card_after(img, owner, forget):
    tree = fat_tree(img, read=False)
    for path, p in owner.items():
        if p is None or p == forget:
            assert path not in tree, path
        else:
            assert path in tree, path
    for p in range(N_PROFILES):                             # the profiles themselves are untouched (but the forgotten)
        assert (f'/hosts/{host_id(p).hex()}/deck.cbor' in tree) == (p != forget)


def test_link_answers_while_a_cleanup_of_16_profiles_runs(gc_image):
    img, owner = gc_image
    kb = Mass80(FW, sdcard=img).boot()
    try:
        kb.link_request(CONTROL, 1, {'proto': 1, 'host': 'pytest', 'host_ver': '0.0.1', 'max_frame': 4096,
                                     'host_id': host_id(1), 'host_name': 'C1'})   # (the session's computer)
        hold_lit(kb)
        kb.run_ms(500)
        kb.m.sdcard.latency(**SLOW)
        rtts, states, gc = pings_through_cleanup(kb, forget=0)
        assert states & {'reading', 'removing'}, states                 # the pings ran during the clean-up
        assert max(rtts) <= LINK_BOUND_MS, (max(rtts), sorted(rtts)[-5:])
        gone = sum(1 for p in owner.values() if p is None or p == 0)
        assert gc['removed'] == gone and gc['aborted'] == 0 and gc['restarts'] == 0, gc
        assert gc['max_step_ms'] <= 100, gc                              # (a removal step on the link task)
        assert gc['rescans'] == 0 and gc['checks'] >= 1, gc              # frames came, nothing was staged
        # (dbg.deck itself cannot answer here: this root page's 36 tiles with 32-byte ids and 48-byte labels exceed one
        # 4 KB frame -- the counts above are dbg.deck_io's)
        assert not watchdog_lines(kb), watchdog_lines(kb)
        print(f'\nclean-up: {gc["last_ms"]} ms, {gone} files removed, {len(rtts)} pings, round trip max '
              f'{max(rtts):.1f} ms, median {sorted(rtts)[len(rtts) // 2]:.1f} ms; gc {gc}; stacks {stacks_ok(kb)}')
        assert_healthy(kb)
    finally:
        if kb.m.sdcard: kb.m.sdcard.f.close()
    check_card_after(img, owner, 0)


@pytest.mark.skipif(not os.path.exists(TEST_FW), reason='firmware/build-test/m80fw.bin not built (firmware/build.sh test)')
def test_no_watchdog_reset_during_the_cleanup_on_the_test_build(tmp_path):
    """The hardware profile (USB link, task watchdog panicking after 5 s) with the same card: the old clean-up held the
    link task for longer than that and the unit restarted."""
    files, owner = gc_card()
    img = make_sd(str(tmp_path), files, size_mb=64)
    kb = None
    try:
        kb = Mass80(TEST_FW, sdcard=img, faults='firmware').boot()
        from usb_util import wait_configured
        wait_configured(kb)
        hello(kb)
        hold_lit(kb)
        kb.run_ms(500)
        kb.m.sdcard.latency(**SLOW)
        rtts, _, gc = pings_through_cleanup(kb, forget=3)
        assert kb.reset_count == 0, kb.resets
        assert not watchdog_lines(kb), watchdog_lines(kb)
        assert max(rtts) <= LINK_BOUND_MS, (max(rtts), sorted(rtts)[-5:])
        assert gc['removed'] == sum(1 for p in owner.values() if p is None or p == 3), gc
        assert_healthy(kb)
    finally:
        discard_sd(kb, img)


# ------------------------------------------------------------------------------------------------ icons
def glyph_file(seed, g=24):
    """An fmt 2 icon of g x g (a filled square with a hole, so it shows)."""
    px = bytes(0 if (g // 4 <= x < 3 * g // 4 and g // 4 <= y < 3 * g // 4) else 255 for y in range(g) for x in range(g))
    return b'M80I' + bytes([g, 0, g, 0, 2, 0, 0, 0]) + px[:-1] + bytes([seed & 0xFF])


def icons_card():
    """A 6 x 6 page whose 36 buttons name 36 icon files in 36 different /cache/icons/<hh>/, beside 220 more
    subdirectories with a file each (a full cache: every <hh> walk scans a long directory)."""
    icons, seen = [], set()
    seed = 0
    while len(icons) < 36:
        f = glyph_file(seed)
        seed += 1
        if sha(f)[0] not in seen:
            seen.add(sha(f)[0])
            icons.append(f)
    files = {D.icon_path(sha(f).hex()): f for f in icons}
    for hh in range(256):
        if hh not in seen:
            files[D.icon_path((bytes([hh]) + sha(b'other %d' % hh)[1:]).hex())] = tiny_icon(hh)
    l6 = D.section([{'id': 'main', 'cols': 6, 'rows': 6,
                     'buttons': [D.btn(f'b{k}', k % 6, k // 6, hue=k % 8 + 1, icon=sha(icons[k])) for k in range(36)]}])
    files['/deck/l6.cbor'] = l6
    files['/deck/example.cbor'] = D.EXAMPLE
    files.update({D.icon_path(h): b for h, b in D.ICONS.items()})
    return files


@pytest.fixture(scope='module')
def icons_image(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('deck-icons-sd')), icons_card())
    yield img
    discard_sd(None, img)


def inputs(kb):
    return [(p['ev'], kb.ms) for _, p in D.evts(kb, D.INPUT)]


def test_a_touch_is_read_while_36_icon_files_load(icons_image):
    kb = Mass80(FW, sdcard=icons_image).boot()
    try:
        hello(kb)
        hold_lit(kb)
        kb.run_ms(300)
        D.show_deck(kb)
        kb.m.sdcard.latency(**SLOW)
        D.evts(kb)
        t_act = kb.ms
        assert kb.link_set('dbg.deck_act', {'source': 'sync', 'path': '/deck/l6.cbor'}) == {}
        end = kb.ms + 300
        while not deck_io(kb)['icons']['loading']:              # the page rebuilt: its 36 files are being loaded,
            assert kb.ms < end, deck_io(kb)                     # the tiles drawn without them meanwhile
            kb.run_ms(5)
        assert deck_io(kb)['icons']['loading'] >= 30            # (the touch comes while most are still to come)
        xy = D.centre(6, 6, 2, 2)
        x0, y0, _, _ = D.body(6, 6, 2, 2)
        kb.touch_down(*xy)
        t_down = kb.ms
        got, seen_pressed = [], None
        while kb.ms - t_down < 700:
            kb.run_ms(10)
            got += [(ev, t) for ev, t in inputs(kb)]
            if seen_pressed is None and kb.image().getpixel((x0 + 34, y0 + 5)) == T['raise']:
                seen_pressed = kb.ms - t_down
        kb.touch_up().run_ms(100)
        got += inputs(kb)
        evs = [ev for ev, _ in got]
        assert evs == ['down', 'long', 'up'], got
        down_ms, long_ms = got[0][1] - t_down, got[1][1] - t_down
        assert seen_pressed is not None and seen_pressed <= TOUCH_BOUND_MS, seen_pressed
        assert down_ms <= TOUCH_BOUND_MS, down_ms
        assert 480 <= long_ms <= 500 + TOUCH_BOUND_MS, long_ms
        # every file in, every icon drawn
        end = kb.ms + 10_000
        while deck_io(kb)['icons']['loading'] and kb.ms < end:
            kb.run_ms(50)
        t_all = kb.ms - t_act
        d = D.deck(kb)
        assert len(d['tiles']) == 36 and {t['icon'] for t in d['tiles']} == {'glyph'}, d['tiles']
        img = kb.image()
        for cx, cy in ((0, 0), (5, 5), (2, 3)):                 # the glyph's hole and its filled ring, tinted by hue
            bx, by, bx1, by1 = D.body(6, 6, cx, cy)
            gx, gy = bx + (bx1 - bx - 24 + 1) // 2, by + (by1 - by - 24 + 1) // 2
            assert img.getpixel((gx + 12, gy + 12)) != img.getpixel((gx + 2, gy + 2)), (cx, cy)
        print(f'\n36 icon files: touch to pressed look {seen_pressed:.0f} ms, to INPUT down {down_ms:.0f} ms, long at '
              f'{long_ms:.0f} ms; every icon drawn {t_all:.0f} ms after the activation; stacks {stacks_ok(kb)}')
        assert_healthy(kb)
    finally:
        if kb.m.sdcard: kb.m.sdcard.f.close()


def test_nothing_is_read_while_the_page_cannot_be_seen(icons_image):
    kb = Mass80(FW, sdcard=icons_image).boot()
    try:
        hello(kb)
        hold_lit(kb)
        kb.run_ms(300)
        assert kb.link_get('dbg.screen') == 'home'
        assert kb.link_set('dbg.deck_act', {'source': 'cache', 'path': '/deck/l6.cbor'}) == {}
        reads = kb.m.sdcard.data_reads                          # (the section itself was read, on the link task)
        kb.run_ms(2000)                                         # Home stays: the page syncs, nothing is loaded
        io = deck_io(kb)['icons']
        assert io['loads'] == 0 and io['loading'] == 36 and not io['pending'], io
        assert kb.m.sdcard.data_reads == reads
        D.show_deck(kb)
        end = kb.ms + 10_000
        while deck_io(kb)['icons']['loading'] and kb.ms < end:
            kb.run_ms(50)
        io = deck_io(kb)['icons']
        assert io['loads'] == 36 and io['loading'] == 0, io
        assert {t['icon'] for t in D.deck(kb)['tiles']} == {'glyph'}
        assert_healthy(kb)
    finally:
        if kb.m.sdcard: kb.m.sdcard.f.close()


# ------------------------------------------------------------------------------------------------ INPUT
@pytest.fixture(scope='module')
def example_image(tmp_path_factory):
    files = {'/deck/example.cbor': D.EXAMPLE}
    files.update({D.icon_path(h): b for h, b in D.ICONS.items()})
    img = make_sd(str(tmp_path_factory.mktemp('deck-usb-sd')), files)
    yield img
    discard_sd(None, img)


def test_the_lvgl_task_keeps_running_while_the_host_does_not_read(example_image):
    from usb_util import requires_hw_fw, HW_FW, wait_configured, usb_stats  # noqa: F401
    if not os.path.exists(HW_FW):
        pytest.skip('firmware/build-hw/m80fw.bin not built (firmware/build.sh hw)')
    kb = wait_configured(Mass80(HW_FW, sdcard=example_image).boot())
    try:
        hello(kb)
        hold_lit(kb)
        kb.run_ms(300)
        D.show_deck(kb)
        D.act(kb, 'cache', '/deck/example.cbor', settle_ms=600)
        D.evts(kb)
        term = D.centre(4, 4, 1, 0)
        x0, y0, x1, y1 = D.body(4, 4, 1, 0)
        c = kb.usb.cdc
        s0 = usb_stats(kb)
        kb.link_poll()
        kb.link_rx.clear()
        c.pause()                                               # the port stays open; nobody reads it
        try:
            for i in range(6):                                  # 5 replies of ~1.5 KB fill the 8 KB FIFO; the 6th
                kb.link_send(m80link.encode(CONTROL, m80link.REQ, 0x7100 + i, PING, b'\xcc' * 1500))   # waits 500 ms
            end = kb.ms + 400
            while usb_stats(kb)['tx_waits'] == s0['tx_waits']:  # until the link task waits for room (holding the
                assert kb.ms < end, usb_stats(kb)                # port), then touch
                kb.run_ms(2)
            kb.run_ms(20)
            kb.touch_down(*term)
            kb.run_ms(60)
            assert kb.image().getpixel((x0 + 50, y0 + 6)) == T['raise']           # pressed look, drawn at once
            kb.run_ms(600)                                      # held: the long-press ring
            img = kb.image()
            assert img.getpixel((x0 - 5, (y0 + y1) // 2)) == T['text'], img.getpixel((x0 - 5, (y0 + y1) // 2))
            kb.touch_up()
            kb.run_ms(100)
            assert kb.image().getpixel((x0 + 50, y0 + 6)) == T['hue-blue-fill']   # back to idle, not acknowledged
        finally:
            c.resume()
        t_long = kb.ms - 760 + 500                              # the run event: the long press, 500 ms after the touch
        kb.run_ms(500)
        s1 = usb_stats(kb)
        assert s1['tx_drop_full'] > s0['tx_drop_full'], (s0, s1)   # the link task's 6th reply waited and was dropped
        # the press went out once the host read again, whole and in order: the sender waited for the link (on its own
        # task, up to the link's 500 ms) where the LVGL task used to
        assert [p['ev'] for _, p in D.evts(kb, D.INPUT)] == ['down', 'long', 'up']
        io = deck_io(kb)['tx']
        assert io['sent'] >= 3 and io['full'] == 0 and 300 <= io['max_ms'] <= 600, io
        kb.link_rx.clear()
        # this computer never acknowledges it: no acknowledged look, and 5 s after its run event the failed flash and
        # "Terminal failed: no reply" (the same for a press whose INPUT the transport dropped)
        while kb.ms < t_long + 5000 + 300:
            kb.run_ms(100)
        assert D.toast(kb) == D.toast_text('failed', 'Terminal', D.S['NO_REPLY'])
        print(f'\nhost not reading: the sender waited {io["max_ms"]} ms for the link; stacks {stacks_ok(kb)}')
        assert_healthy(kb)
    finally:
        if kb.m.sdcard: kb.m.sdcard.f.close()
