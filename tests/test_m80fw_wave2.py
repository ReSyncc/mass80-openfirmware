"""The wave-2 firmware features together, on the custom firmware in the emulator: what the five lanes could only prove
against each other's stubs (docs/contracts/README.md "Seams between lanes"), with the test acting as the computer's service.

* profile -> theme: a sync (STATE, BEGIN, the section uploaded into .incoming, COMMIT) installs a theme section; the
  real profile component's `sync` activation applies it with one full repaint, the Settings page's Theme row and chip
  follow (profile_active_name), and the link task's stack headroom is measured after a full sync with the largest
  section the contract allows.
* on_store_changed + profile_each_section clean the wallpaper cache on a real card after a COMMIT and a FORGET.
* settings-device -> theme: a pick on the Theme sub-page inside the real Settings frame, with a computer attached, is
  reported (CHANGED from the LVGL task, with the LVGL lock held, while the link task answers and applies: no
  deadlock), refused ("Theme failed: unknown theme" through SD_KEY's label and the real sd_toast, back to the section's
  theme), then accepted and confirmed by the next sync; the sub-page stays open (the owner-approved design: ring and
  check move to the picked card).
* a no-computer pick of a built-in stores it in NVS from the LVGL task: the stall is measured.
* settings-device -> power: Keep awake refused ("Keep awake failed: refused", the override ends); a report left
  unanswered when the link drops is sent again in the first tick after a HELLO from the same computer and dropped for
  another; Keep awake turns itself off at the end of its override.
* the navigation leaves the Settings rows free: since the navigation strip replaced the dock, only the 4 px page
  indicator shows there after a touch (as on every page), under the last row; the strip opens on demand.

The start-up screen holding off the power timers needs the test build: test_m80fw_boot_stages.py.
"""
import os, re
import pytest
from m80fw_util import ROOT, FW, requires_fw, Mass80, assert_healthy, hold_lit, theme_colors, m80link, CONTROL
from test_m80fw_files import make_sd, discard_sd, fat_tree, upload
from test_m80fw_profile import (CHAN as PCHAN, STATE, BEGIN, COMMIT, FORGET, hello as phello, rq as prq, actives, sha,
                                hdir)
from test_m80fw_theme_fw import builtin, user_theme, section as theme_section
from test_m80fw_theme_seam import Flushes, full_passes, W, H

pytestmark = requires_fw

CHANGED = 8
HOST_A, HOST_B = bytes(range(16)), bytes(range(0x40, 0x50))
SCREENS = os.path.join(ROOT, 'build', 'screens')
PAPER, SLATE = builtin('paper'), builtin('slate')
USERS = [user_theme(f'user{i}', f'User theme {i}', base, hue)
         for i, (base, hue) in enumerate([('midnight', 'teal'), ('ember', 'pink'), ('graphite', 'green'),
                                          ('graphite', 'orange'), ('paper', 'blue'), ('slate', 'teal'),
                                          ('midnight', 'purple'), ('paper', 'yellow')])]


def wp_sha(i): return bytes([0xC0 + i]) * 32


def image(colour=0xF800):
    """A 480 x 480 fmt 0 image file (theme contract "Image files")."""
    return b'M80I' + (480).to_bytes(2, 'little') * 2 + bytes([0, 0, 0, 0]) + colour.to_bytes(2, 'little') * 480 * 480


def save(kb, name):
    os.makedirs(SCREENS, exist_ok=True)
    kb.image().save(os.path.join(SCREENS, name + '.png'))


# ------------------------------------------------------------------------------------------------ helpers
def sync(kb, host_id, rev, name, files):
    """A profile sync as m80d runs it (README "Sync"): STATE, BEGIN, each file whose hash differs uploaded into
    .incoming, COMMIT with the full manifest. Returns the number of files uploaded."""
    st = prq(kb, STATE)
    have = st.get('files') or {}
    assert prq(kb, BEGIN, {'rev': rev, 'name': name}) == {}
    n = 0
    for p, b in files.items():
        if have.get(p) != sha(b):
            assert upload(kb, hdir(host_id, '/.incoming/') + p, b) == {}
            n += 1
    assert prq(kb, COMMIT, {'rev': rev, 'manifest': {p: sha(b) for p, b in files.items()}}) == {}
    return n


def changed_reqs(kb):
    """CHANGED requests the device sent (chan 0, REQ, method 8), taken off the receive queue."""
    kb.link_poll()
    got = [f for f in kb.link_rx if f['chan'] == CONTROL and f['kind'] == m80link.REQ and f['method'] == CHANGED]
    kb.link_rx[:] = [f for f in kb.link_rx if f not in got]
    return got


def wait_changed(kb, key, timeout_ms=3000):
    t = kb.ms + timeout_ms
    while kb.ms < t:
        kb.run_ms(50)
        got = [f for f in changed_reqs(kb) if f['payload']['key'] == key]
        if got: return got
    raise AssertionError(f'no CHANGED {key} within {timeout_ms} ms')


def answer(kb, req, payload, kind=m80link.RSP):
    kb.link_send(m80link.encode(CONTROL, kind, req['seq'], CHANGED, payload))
    kb.run_ms(300)


def ui(kb): return kb.link_get('dbg.settings_ui')


def row_xy(kb, row):
    r = ui(kb)['rows'][row]
    return 240, r['y'] + r['h'] // 2


def card_xy(i):
    """The centre of picker slot i (design: two columns at x 16 / 246, rows at y 56 / 192 / 328, 218 x 124)."""
    return 16 + (i % 2) * 230 + 109, 56 + (i // 2) * 136 + 62


def show_settings(kb):
    kb.link_set('dbg.screen', 'settings')
    kb.run_ms(600)
    assert kb.link_get('dbg.screen') == 'settings'


def open_theme_page(kb):
    """Settings -> Theme by a real tap on the row: the picker inside the page's sub-page frame."""
    show_settings(kb)
    kb.tap(*row_xy(kb, 'theme_row'))
    kb.run_ms(600)
    assert kb.link_get('dbg.settings')['open'] == 'theme_row'
    assert kb.link_get('dbg.theme_page')['open']


def theme(kb):
    t = kb.link_get('dbg.theme')
    return t['id'], t['source'], t['stored']


@pytest.fixture
def card(tmp_path_factory):
    made = []

    def make(files=None, fw=FW):
        img = make_sd(str(tmp_path_factory.mktemp('wave2-sd')), files or {'/hosts': None})
        kb = Mass80(fw, sdcard=img).boot()
        made.append((kb, img))
        return kb, img
    yield make
    for kb, img in made:
        discard_sd(kb, img)


# ------------------------------------------------------------------------------------------------ profile -> theme
def test_sync_delivers_the_theme_section_and_the_page_follows(card):
    kb, img = card()
    hold_lit(kb)
    phello(kb, HOST_A)                       # host_name "pytest computer"; not cached: neutral
    [a] = actives(kb)
    assert a['payload']['source'] == 'neutral'
    show_settings(kb)
    assert ui(kb)['chip'].upper() == 'PYTEST COMPUTER'  # neutral: the HELLO host_name
    assert ui(kb)['rows']['theme_row']['value'] == 'Graphite'
    t0 = kb.link_get('dbg.theme')
    with Flushes(kb) as f:
        assert sync(kb, HOST_A, b'\x01' * 8, 'Work Mac', {'theme.cbor': theme_section(PAPER)}) == 1
        [a] = actives(kb, run_ms=600)
    assert a['payload']['source'] == 'sync' and a['payload']['host_id'] == HOST_A
    t = kb.link_get('dbg.theme')
    assert (t['id'], t['source'], t['why'], t['colors']) == ('paper', 'section', None, 49)
    assert t['repaints'] == t0['repaints'] + 1
    assert full_passes(f.rects) == 1, [r[1:] for r in f.rects]          # one full repaint for the new theme
    kb.run_ms(400)
    u = ui(kb)
    assert u['rows']['theme_row']['value'] == 'Paper'   # polled every UI_REFRESH_MS
    assert u['chip'].upper() == 'WORK MAC'              # profile_active_name
    assert kb.link_get('dbg.profile')['active']['name'] == 'Work Mac'
    save(kb, 'wave2_settings_after_sync_paper')
    kb.link_set('dbg.screen', 'home')
    kb.run_ms(800)
    save(kb, 'wave2_home_after_sync_paper')
    assert_healthy(kb)


TEST_FW = os.path.join(ROOT, 'firmware', 'build-test', 'm80fw.bin')   # the hw profile (USB CDC link) + test hooks


@pytest.mark.parametrize('fw', ['emulator', 'hw_profile'])
def test_link_task_stack_headroom_after_a_full_sync_with_the_largest_theme_section(card, fw):
    """COMMITs and section callbacks run on the 6 KiB link task (the hw build's task watchdog: 5 s). With the real theme
    consumer registered, a full sync of the largest section the contract allows (8 alt themes, 64 wallpaper entries)
    and a FORGET: the link task's least free stack (dbg.profile link_stack_free) keeps a margin. The number is
    printed for the integration report."""
    if fw == 'hw_profile' and not os.path.exists(TEST_FW):
        pytest.skip('firmware/build-test/m80fw.bin not built (firmware/build.sh test)')
    files = {f'/cache/wallpapers/{wp_sha(i).hex()}': image() for i in range(4)}
    kb, img = card(files, FW if fw == 'emulator' else TEST_FW)
    hold_lit(kb)
    phello(kb, HOST_A)
    actives(kb)
    big = theme_section(USERS[0], USERS, wp=[wp_sha(i % 8) for i in range(64)], wp_rotate_s=60)
    assert 3000 < len(big) <= 8192
    assert sync(kb, HOST_A, b'\x02' * 8, 'Work Mac', {'theme.cbor': big}) == 1
    [a] = actives(kb, run_ms=1000)
    t = kb.link_get('dbg.theme')
    assert (t['id'], t['source'], t['alt'], t['wp']) == ('user0', 'section', 8, 0)
    free = kb.link_get('dbg.profile')['link_stack_free']
    phello(kb, HOST_B)                                  # another computer: its profile is not cached -> neutral
    actives(kb)
    assert prq(kb, FORGET, {'host_id': HOST_A}) == {}   # on_store_changed after a FORGET walks every profile
    kb.run_ms(500)
    free_after = kb.link_get('dbg.profile')['link_stack_free']
    print(f'\n{fw}: link task stack: {free} bytes free after the full sync (COMMIT + theme activation + cache clean-up), '
          f'{free_after} after a FORGET too')
    assert free_after <= free and free_after >= 1024, (free, free_after)
    assert_healthy(kb)


def test_store_changed_cleans_the_wallpaper_cache_on_a_real_card(card):
    keep, gone = wp_sha(1), wp_sha(2)
    kb, img = card({f'/cache/wallpapers/{keep.hex()}': image(), f'/cache/wallpapers/{gone.hex()}': image(0x07E0)})
    hold_lit(kb)
    phello(kb, HOST_A)
    actives(kb)
    sync(kb, HOST_A, b'\x03' * 8, 'Work Mac', {'theme.cbor': theme_section(PAPER, wp=[keep])})
    actives(kb, run_ms=1000)
    assert kb.link_get('dbg.theme')['wp'] == 0
    tree = fat_tree(img, read=False)                    # (the emulated card writes every block through)
    assert f'/cache/wallpapers/{keep.hex()}' in tree and f'/cache/wallpapers/{gone.hex()}' not in tree
    phello(kb, HOST_B)
    actives(kb)
    assert prq(kb, FORGET, {'host_id': HOST_A}) == {}   # no profile refers to `keep` any more
    kb.run_ms(1000)
    tree = fat_tree(img, read=False)
    assert not any(p.startswith('/cache/wallpapers/') and len(p) > 20 for p in tree), tree.names
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ picks
def test_pick_with_a_computer_attached_refused_then_accepted(card):
    kb, img = card()
    hold_lit(kb)
    phello(kb, HOST_A)
    actives(kb)
    sync(kb, HOST_A, b'\x04' * 8, 'Work Mac', {'theme.cbor': theme_section(PAPER)})
    actives(kb, run_ms=600)
    assert theme(kb) == ('paper', 'section', None)
    open_theme_page(kb)
    assert kb.link_get('dbg.settings')['attached'] is True
    save(kb, 'wave2_theme_page_in_settings_paper')

    kb.tap(*card_xy(1))                                 # Slate: applied at once, reported from the LVGL task
    [req] = wait_changed(kb, 'theme')
    assert req['payload'] == {'key': 'theme', 'value': 'slate'}
    assert theme(kb) == ('slate', 'pick', None)         # nothing stored with a computer attached
    assert kb.link_get('dbg.settings')['pending'] == ['theme']
    answer(kb, req, {'ok': False, 'reason': 'unknown theme'})   # (as m80d refuses an id it lacks)
    kb.run_ms(300)                                      # the outcome is applied at the next link tick
    s = kb.link_get('dbg.settings')
    assert (s['toast'], s['pending'], s['open']) == ('Theme failed: unknown theme', [], 'theme_row')
    assert theme(kb) == ('paper', 'section', None)      # back to the section's theme
    assert kb.link_get('dbg.theme_page')['ring'] == 4   # the ring stays with the theme in effect (paper)
    save(kb, 'wave2_theme_refused_toast')

    kb.tap(*card_xy(1))
    [req] = wait_changed(kb, 'theme')
    answer(kb, req, {'ok': True})
    assert theme(kb) == ('slate', 'pick', None)         # ok: the pick stays until the section brings it
    p = kb.link_get('dbg.theme_page')
    assert (p['open'], p['ring']) == (True, 1)          # the sub-page stays open; ring and check on Slate (design)
    sync(kb, HOST_A, b'\x05' * 8, 'Work Mac', {'theme.cbor': theme_section(SLATE)})
    actives(kb, run_ms=600)
    assert theme(kb) == ('slate', 'section', None)
    assert kb.link_get('dbg.settings')['pending'] == []
    assert_healthy(kb)


def test_no_computer_pick_stores_the_neutral_theme_from_the_lvgl_task():
    """No computer (no HELLO): a built-in pick is stored in NVS as the neutral-profile theme, inside the pick, on the
    LVGL task with the LVGL lock held. The stall is the write's duration (logged by theme_esp.c); the emulator's flash
    completes erases and programs at once, so this is the NVS code path alone -- printed for the report."""
    kb = Mass80(FW, sdcard='').boot()
    hold_lit(kb)
    open_theme_page(kb)
    # the real page's body is 448 x 408 at (16, 56); the ring of the first card reaches 6 px outside it, up to (10, 50):
    # drawn there, not clipped (3 px of ring in the screen's text colour, 3 px gap)
    img, text = kb.image(), theme_colors('graphite')['text']
    assert [img.getpixel((x, 110)) for x in (10, 11, 12)] == [text] * 3
    assert [img.getpixel((120, y)) for y in (50, 51, 52)] == [text] * 3
    assert img.getpixel((13, 110)) != text and img.getpixel((9, 110)) == theme_colors('graphite')['bg']
    save(kb, 'wave2_theme_page_in_settings_graphite')
    n = len(kb.lines)
    kb.tap(*card_xy(3))                                 # Ember
    kb.run_ms(600)
    assert theme(kb) == ('ember', 'pick', 'ember')
    m = [re.search(r'neutral-profile theme stored: ember \((\d+) us on (\S+)\)', l) for l in kb.lines[n:]]
    m = [x for x in m if x]
    assert m, kb.lines[n:]
    us, task = int(m[0].group(1)), m[0].group(2)
    print(f'\nNVS store of the neutral-profile theme: {us} us on the {task} task (emulated flash: no erase or program '
          f'time)')
    assert task == 'taskLVGL' and us < 200_000, (us, task)               # esp_lvgl_port's task
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ power rows
def test_keep_awake_refused_ends_the_override_with_its_toast(card):
    kb, img = card()
    phello(kb, HOST_A)
    show_settings(kb)
    kb.tap(*row_xy(kb, 'keep_awake'))
    [req] = wait_changed(kb, 'power.override')
    assert req['payload']['value']['mode'] == 'awake' and req['payload']['value']['for_s'] <= 3600
    assert kb.link_get('dbg.power')['ovr_origin'] == 'keyboard'
    answer(kb, req, {'ok': False, 'reason': 'refused'})
    kb.run_ms(300)
    assert kb.link_get('dbg.settings')['toast'] == 'Keep awake failed: refused'    # power's own toast (.label NULL)
    p = kb.link_get('dbg.power')
    assert (p['override'], p['ovr_origin']) == ('none', None)
    kb.run_ms(400)
    assert ui(kb)['rows']['keep_awake']['level'] == 0
    assert_healthy(kb)


@pytest.mark.parametrize('second', [HOST_A, HOST_B], ids=['same_computer', 'another_computer'])
def test_an_unanswered_report_after_a_hello(card, second):
    """settings-device "Link lost" with power's key: a Keep awake report left unanswered when the link drops is sent
    again in the first tick after a HELLO of the same computer (power encodes a request a HELLO ended, D3) and is
    dropped for another computer (nothing sent)."""
    kb, img = card()
    phello(kb, HOST_A)
    show_settings(kb)
    kb.tap(*row_xy(kb, 'keep_awake'))
    [first] = wait_changed(kb, 'power.override')        # never answered: the link "drops"
    kb.run_ms(2000)
    phello(kb, second)
    kb.run_ms(300)
    got = [f for f in changed_reqs(kb) if f['payload']['key'] == 'power.override']
    if second == HOST_A:
        assert len(got) == 1 and got[0]['seq'] != first['seq'], got
        v = got[0]['payload']['value']
        assert v['mode'] == 'awake' and 3590 <= v['for_s'] <= 3600, v
        answer(kb, got[0], {'ok': True})
        assert kb.link_get('dbg.settings')['pending'] == []
    else:
        assert got == []
        assert kb.link_get('dbg.settings')['pending'] == []
    assert kb.link_get('dbg.power')['override'] == 'none'       # the HELLO ended the keyboard override (D3)
    assert_healthy(kb)


def test_keep_awake_turns_itself_off():
    """The switch reads an awake of either origin: when the keyboard override ends at its time the switch is off
    again (a 60 s override through dbg.power's keyboard hook, which calls what the row calls with 3600 s)."""
    kb = Mass80(FW, sdcard='').boot()
    show_settings(kb)
    assert kb.link_set('dbg.power', {'keyboard': {'mode': 'awake', 'for_s': 60}}) == {}
    t0 = kb.ms
    kb.run_ms(500)
    assert ui(kb)['rows']['keep_awake']['level'] == 1
    save(kb, 'wave2_settings_keep_awake_on')
    while kb.ms < t0 + 59000:
        kb.run_ms(min(5000, t0 + 59000 - kb.ms))
    assert ui(kb)['rows']['keep_awake']['level'] == 1
    kb.run_ms(1500)
    assert ui(kb)['rows']['keep_awake']['level'] == 0
    assert kb.link_get('dbg.power')['override'] == 'none'
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ the navigation
def test_the_navigation_leaves_the_settings_rows_free():
    """With every v1 row Keyboard (About's slot before 0.3.0) sits at y 368-440; the old dock (420-472) would have
    covered it. The navigation (components/ui/ui_nav.c) shows only the page indicator after a touch -- 4 px at y 460,
    under the last row, on Settings as on every page -- and the strip only on demand (a swipe up); the last row stays
    fully tappable, the swipe still moves between pages; the chrome's own auto-hide state is unchanged."""
    kb = Mass80(FW, sdcard='').boot()
    hold_lit(kb)
    graphite = theme_colors('graphite')
    kb.tap(240, 240)                                    # Home, a touch: the indicator shows
    kb.run_ms(400)
    assert kb.link_get('dbg.ui')['dock'] == 'shown' and kb.link_get('dbg.nav')['nav'] == 'indicator'
    kb.swipe(240, 470, 240, 400, ms=150, steps=6)       # the strip opens ...
    kb.run_ms(300)
    assert kb.link_get('dbg.nav')['nav'] == 'strip'
    assert kb.image().getpixel((130, 404)) == graphite['surface-2']           # the strip's fill
    kb.tap(408, 432)                                    # ... its Settings target
    kb.run_ms(1000)
    assert kb.link_get('dbg.screen') == 'settings'
    assert kb.link_get('dbg.nav')['nav'] == 'indicator' and kb.link_get('dbg.ui')['dock'] == 'shown'
    assert kb.link_get('dbg.power')['chrome_hidden'] is False                   # (a touch 1 s ago: chrome is "shown")
    last = ui(kb)['rows']['keyboard']
    assert (last['y'], last['h']) == (368, 72)
    img = kb.image()
    assert img.getpixel((52, 446)) == graphite['bg'] and img.getpixel((240, 452)) == graphite['bg']
    assert img.getpixel((264, 461)) == graphite['accent']                     # Settings' mark (252, 460, 24 x 4)
    save(kb, 'wave2_settings_all_rows_nav')
    kb.tap(240, 30)                                     # another touch on the page: still only the indicator
    kb.run_ms(600)
    assert kb.link_get('dbg.nav')['nav'] == 'indicator' and kb.image().getpixel((52, 446)) == graphite['bg']
    kb.tap(*row_xy(kb, 'keyboard'))                     # the last row is fully tappable
    kb.run_ms(600)
    assert kb.link_get('dbg.settings')['open'] == 'keyboard'
    kb.tap(30, 28)                                      # Back
    kb.run_ms(600)
    kb.swipe(100, 240, 420, 240)                        # to Quick Actions, then Stats: the indicator on each
    kb.run_ms(1200)
    assert kb.link_get('dbg.screen') == 'deck' and kb.link_get('dbg.ui')['dock'] == 'shown'
    kb.swipe(100, 240, 420, 240)
    kb.run_ms(1200)
    assert kb.link_get('dbg.screen') == 'stats'
    assert kb.link_get('dbg.ui')['dock'] == 'shown'
    assert kb.image().getpixel((232, 461)) == graphite['accent']              # Stats' mark (220, 460, 24 x 4)
    assert_healthy(kb)
