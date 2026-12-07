"""The keyboard's Settings page and the report of a change made on it (docs/contracts/settings-device/README.md,
"Acceptance tests", firmware) on the custom firmware in the emulator, the test acting as the computer and answering
CHANGED (control method 8) with the contract's golden vectors (fixtures/vectors.json).

Emulator build (firmware/build): the page's own rows -- Brightness, About (since 0.3.0 under the clock's Keyboard row:
Settings -> Keyboard -> About, docs/contracts/clock/ C-D1; the detail rows Firmware, Build, Built,
Keyboard, Storage, Computer; Restart; Enter flash mode) -- as design/screens/keyboard/settings.md lays them out, in
every built-in theme; Brightness live, stored and reported; About with the values the link reports; the restart
confirmation and its three buttons; Enter flash mode, its confirmation and flash mode (hw-fix1's: safe mode with the
flash-mode screen, from which the flashing tool's own reset reaches the ROM downloader) with and without a computer;
the toast. Contributed rows of every kind and the report keys' other paths need the test build:
test_m80fw_settings_device_rows.py.

Screens for review are written to build/screens/settings_*.png (and compared with tests/golden/m80fw_settings_*.png).
"""
import os
import re
import numpy as np
import pytest
from m80fw_util import (FW, ROOT, requires_fw, boot, hold_lit, assert_healthy, check_golden, theme_colors, LinkError,
                        CONTROL, HELLO, INFO, REBOOT, THEMES, FW_VERSION, m80link)
from emu.periph.dma2d import parse_desc  # noqa: E402

pytestmark = requires_fw

W = H = 480
HOST_ID = bytes(range(16))
NAME = 'Studio Mac'
CHANGED = 8
SCREENS = os.path.join(ROOT, 'build', 'screens')
ROWS = ['brightness', 'keyboard', 'about_firmware', 'about_build', 'about_built', 'about_keyboard', 'about_storage',
        'about_computer', 'restart', 'flash_mode', 'about']   # About is the Keyboard page's (page 2) last row
FACTS = ['about_firmware', 'about_build', 'about_built', 'about_keyboard', 'about_storage', 'about_computer']
# screen positions (design/screens/keyboard/settings.md "Layout"; list-row.md, slider.md, confirmation-page.md). Rows
# stack in (order, id) order from y 48, so where a row sits depends on which features contributed rows: the tests
# take each row's y from dbg.settings_ui (row_center) -- without power-fw2, About has no Clear ghosting row and
# Restart sits at 272, not at the reference's 344.
BACK = (30, 28)
RESTART_BTN, SAFE_BTN, CANCEL_BTN = (240, 296), (240, 368), (240, 436)
FLASH_BTN, FLASH_CANCEL = (240, 296), (240, 436)    # Enter flash mode 16, 264, 448 x 64; Cancel 16, 408, 448 x 56
BAND_Y = 124                  # Brightness touch band y 96..152 (row y 48 + 48..104)


# ------------------------------------------------------------------------------------------------ helpers
def hello_named(kb, host_id=HOST_ID, name=NAME):
    p = {'proto': 1, 'host': 'pytest', 'host_ver': '0.0.1', 'max_frame': 4096}
    if host_id is not None:
        p['host_id'] = host_id
    if name is not None:
        p['host_name'] = name
    return kb.link_request(CONTROL, HELLO, p)


def show_settings(kb):
    kb.link_set('dbg.screen', 'settings')
    kb.run_ms(600)
    assert kb.link_get('dbg.screen') == 'settings'


def ui(kb):
    return kb.link_get('dbg.settings_ui')


def row_center(kb, row_id, x=240):
    """A tap point in the middle of a built row (dbg.settings_ui y, h)."""
    r = ui(kb)['rows'][row_id]
    return (x, r['y'] + r['h'] // 2)


def page_rows(rows, depth):
    """The rows dbg.settings_ui reports built on the main page (0) or in the depth-th open frame."""
    return {k: v for k, v in rows.items() if v['depth'] == depth}


def in_order(rows, ours):
    """Our rows appear in `rows` in this order (other features' rows may sit between them)."""
    return [r for r in rows if r in ours] == list(ours)


def check_stacked(img, t, built):
    """The built rows of one page (dbg.settings_ui) stack from y 48 without gaps, each with its hairline at the top
    and none under the last (list-row.md)."""
    rows = sorted(built.values(), key=lambda r: r['y'])
    assert rows[0]['y'] == 48
    for a, b in zip(rows, rows[1:]):
        assert b['y'] == a['y'] + a['h'], rows
    for r in rows:
        assert all(px(img, x, r['y']) == t['line'] for x in (20, 240, 460)), r
    bottom = rows[-1]['y'] + rows[-1]['h']
    if bottom < 464:
        assert all(px(img, x, bottom) == t['bg'] for x in (20, 240, 460)), bottom


def settings(kb):
    return kb.link_get('dbg.settings')


def open_about_by_taps(kb):
    """Settings -> Keyboard -> About (docs/contracts/clock/ C-D1), from the main page."""
    kb.tap(*row_center(kb, 'keyboard'))
    kb.run_ms(400)
    kb.tap(*row_center(kb, 'about'))
    kb.run_ms(500)


def hide_dock(kb):
    """The dock (chrome) hides 10 s after the last touch: the design has no dock (the reference shows it hidden)."""
    for _ in range(30):
        if kb.link_get('dbg.power')['chrome_hidden']:
            kb.run_ms(300)
            return
        kb.run_ms(1000)
    raise AssertionError('the dock did not hide')


def save(img, name):
    os.makedirs(SCREENS, exist_ok=True)
    img.save(os.path.join(SCREENS, name + '.png'))


def changed_reqs(kb):
    """CHANGED requests the device sent since the last call (taken out of kb.link_rx)."""
    kb.link_poll()
    got = [f for f in kb.link_rx if f['chan'] == CONTROL and f['kind'] == m80link.REQ and f['method'] == CHANGED]
    for f in got:
        kb.link_rx.remove(f)
    return got


def wait_changed(kb, timeout_ms=3000):
    got = []
    t = kb.ms + timeout_ms
    while not got and kb.ms < t:
        kb.run_ms(50)
        got = changed_reqs(kb)
    assert got, 'no CHANGED within %d ms' % timeout_ms
    return got


def answer(kb, req, name):
    """Answer a CHANGED with the golden vector `name`, under the device's seq."""
    v = m80link.vector(name)
    kb.link_send(m80link.encode(CONTROL, v['kind'], req['seq'], CHANGED, raw_payload=bytes.fromhex(v['payload_hex'])))
    kb.run_ms(300)


def idle(kb, ms):
    """Let time pass as an attached computer would: a PING every 5 s keeps the link (15 s of silence loses it)."""
    end = kb.ms + ms
    while kb.ms < end:
        kb.run_ms(min(5000, end - kb.ms))
        kb.link_request(CONTROL, 2, 'ping')


def tok(theme_id='graphite'):
    return theme_colors(theme_id)


def px(img, x, y):
    return img.getpixel((x, y))[:3]


def has_color(img, box, color):
    a = np.asarray(img.convert('RGB').crop(box), dtype=np.int32)
    return bool(((a == np.array(color)).all(axis=2)).any())


def has_near(img, box, color, tol=48):
    """A pixel within tol of color in box: anti-aliased glyph strokes (1.7 px wide at 20 px) may never be solid."""
    a = np.asarray(img.convert('RGB').crop(box), dtype=np.int32)
    return bool((np.abs(a - np.array(color)).max(axis=2) <= tol).any())


def flat_colors(img, r=2):
    """{0xRRGGBB: n} of pixels whose whole (2r+1)^2 neighbourhood has their colour (the inside of filled areas)."""
    a = np.asarray(img.convert('RGB'), dtype=np.int32)
    c = (a[..., 0] << 16) | (a[..., 1] << 8) | a[..., 2]
    core = c[r:H - r, r:W - r]
    flat = np.ones(core.shape, dtype=bool)
    for dy in range(-r, r + 1):
        for dx in range(-r, r + 1):
            flat &= c[r + dy:H - r + dy, r + dx:W - r + dx] == core
    vals, counts = np.unique(core[flat], return_counts=True)
    return dict(zip(vals.tolist(), counts.tolist()))


def check_tokens_only(img, theme_id, what, covered=0.8):
    """The seam's audit: every filled area of the frame is one of the theme's token colours; `covered` is how much of
    the frame the filled areas must cover for the audit to mean something (About, whose six detail rows of text
    leave about 76 % of the frame filled: 0.75)."""
    tokens = {(r << 16) | (g << 8) | b for r, g, b in theme_colors(theme_id).values()}
    flats = flat_colors(img)
    stray = {f'#{v:06x}': n for v, n in flats.items() if v not in tokens}
    assert not stray, f'{theme_id}/{what}: filled areas in colours that are not {theme_id} tokens: {stray}'
    assert sum(flats.values()) > covered * W * H, f'{theme_id}/{what}: {sum(flats.values()) / (W * H):.3f} filled'


class Flushes:
    """Every flush into the frame buffer: (x, y, w, h) of each 2D-DMA copy's destination."""
    def __init__(self, kb):
        self.kb, self.rects, self.dma = kb, [], kb.m.dma2d
        self.orig = self.dma._copy

    def _copy(self, out, inn):
        d = parse_desc(self.kb.m, inn[1])
        self.rects.append((d['x'], d['y'], d['hb'], d['vb']))
        self.orig(out, inn)

    def __enter__(self):
        self.dma._copy = self._copy
        return self

    def __exit__(self, *exc):
        del self.dma._copy

    def area(self):
        return sum(w * h for _, _, w, h in self.rects)


def drag(kb, x0, x1, y=BAND_Y, steps=10, step_ms=40, release=True):
    kb.touch_down(x0, y).run_ms(step_ms)
    for i in range(1, steps + 1):
        kb.touch_down(x0 + (x1 - x0) * i / steps, y).run_ms(step_ms)
    if release:
        # the finger rests on the last position before it lifts: with every v1 row on the page the LVGL task can be
        # a read period behind a 40 ms step, and the level is the last position read before the release
        kb.run_ms(120)
        kb.touch_up().run_ms(200)


def level_x(level):
    """Screen x whose row-relative x gives `level` (round(x / 448 x 100))."""
    return 16 + round(level * 448 / 100)


def app_desc(path=FW):
    """The image's app descriptor (esp_app_desc_t, magic 0xABCD5432): version at 16, time at 80, date at 96."""
    import struct
    with open(path, 'rb') as f:
        data = f.read()
    i = data.find(struct.pack('<I', 0xABCD5432))
    assert i >= 0, 'no app descriptor'
    text = lambda o, n: data[i + o:i + o + n].split(b'\0')[0].decode()
    return {'version': text(16, 32), 'time': text(80, 16), 'date': text(96, 16)}


def built_text(desc):
    """About, Built: "DD MON YYYY HH:MM" of the descriptor's __DATE__ / __TIME__ (design: "14 NOV 2026 09:32")."""
    import datetime
    t = datetime.datetime.strptime(' '.join(desc['date'].split()) + ' ' + desc['time'], '%b %d %Y %H:%M:%S')
    return t.strftime('%d %b %Y %H:%M').upper()


def build_text(build):
    """About, Build: the first 8 characters of INFO "build" and its profile suffix ("e82efec3-emu")."""
    head, _, profile = build.partition('-')
    return head[:8] + ('-' + profile if profile else '')


def masked(img, rows, t):
    """A copy of the frame with the values of Build and Built painted over in bg: they change with every build, the
    goldens compare everything else (the values are checked against INFO and the image instead)."""
    from PIL import ImageDraw
    img = img.copy()
    d = ImageDraw.Draw(img)
    for k in ('about_build', 'about_built'):
        if k in rows and 48 <= rows[k]['y'] < 464:
            y = rows[k]['y']
            d.rectangle((464 - 320, y + 2, 463, y + rows[k]['h'] - 2), fill=tuple(t['bg']))
    return img


# ------------------------------------------------------------------------------------------------ one keyboard
@pytest.fixture(scope='module')
def kb():
    kb = boot(sdcard='')                  # no SD card: About, Storage reads NO CARD
    hello_named(kb)
    hold_lit(kb)                          # ON, no pixel shift (m80fw_util)
    show_settings(kb)
    return kb


def test_settings_is_the_last_pager_page(kb):
    kb.link_set('dbg.screen', 'deck')     # Quick Actions (firmware/components/deck), the page before it
    kb.run_ms(600)
    kb.swipe(420, 300, 60, 300, ms=300)
    kb.run_ms(800)
    assert kb.link_get('dbg.screen') == 'settings'
    kb.swipe(420, 300, 60, 300, ms=300)   # nothing after it
    kb.run_ms(800)
    assert kb.link_get('dbg.screen') == 'settings'
    kb.swipe(60, 300, 420, 300, ms=300)
    kb.run_ms(800)
    assert kb.link_get('dbg.screen') == 'deck'
    show_settings(kb)
    assert_healthy(kb)


def test_dbg_settings_shape_and_rows(kb):
    s = settings(kb)
    assert in_order(s['rows'], ROWS)      # page order: main, About, Keyboard (other features' rows between)
    assert len(set(s['rows'])) == len(s['rows'])
    assert (s['open'], s['attached'], s['pending'], s['sent'], s['toast']) == (None, True, [], 0, None)
    u = ui(kb)
    assert (u['chip'], u['linked'], u['depth'], u['frames']) == ('STUDIO MAC', True, 0, [])
    assert {'brightness', 'keyboard'} <= set(u['rows']) and not {'about', 'about_firmware', 'restart'} & set(u['rows'])
    assert u['rows']['keyboard']['value'] is None
    assert u['rows']['brightness']['level'] == kb.link_get('brightness')


def test_dbg_settings_open_close_errors(kb):
    for unknown in ('no_such_row', 'about_firmware', 'brightness', 'x' * 100):   # not a LINK row: ERR 4
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.settings', {'open': unknown})
        assert e.value.code == 4
    with pytest.raises(LinkError) as e:
        kb.link_set('dbg.settings', {'open': 7})
    assert e.value.code == 2
    assert kb.link_set('dbg.settings', {'open': 'about'}) == {}
    kb.run_ms(300)
    assert settings(kb)['open'] == 'about'
    assert kb.link_set('dbg.settings', {'open': 'restart'}) == {}
    kb.run_ms(300)
    assert settings(kb)['open'] == 'restart'
    assert kb.link_set('dbg.settings', {'close': True}) == {}
    kb.run_ms(300)
    assert settings(kb)['open'] is None and ui(kb)['depth'] == 0
    assert kb.link_set('dbg.settings', {'close': True}) == {}


def test_main_page_layout(kb):
    kb.link_set('brightness', 70)          # the reference's 70 %
    kb.run_ms(400)
    hide_dock(kb)
    img = kb.image()
    t = tok()
    save(img, 'settings_main')
    rows = ui(kb)['rows']
    check_stacked(img, t, page_rows(rows, 0))   # hairlines at the top of each row, none under the last
    assert (rows['brightness']['y'], rows['brightness']['h'], rows['keyboard']['h']) == (48, 104, 72)
    # Brightness: tinted icon tile (Graphite) at 16, 64, 40 x 40 in yellow
    assert px(img, 36, 67) == t['hue-yellow-fill'] and px(img, 16, 84) == t['hue-yellow-edge']
    # 24 segments at y 114..134: 70 % lights 17 (bar.md); the thumb spans x 312..324 of the row (slider.md)
    assert px(img, 16 + 2, 124) == t['hue-yellow']
    assert px(img, 16 + 308, 124) == t['hue-yellow']           # segment 16 (x 301..316)
    assert px(img, 16 + 330, 124) == t['track']                # segment 17
    assert px(img, 16 + 460 - 16, 124) == t['track']
    # thumb drawn 12 x 36 at row y 58 (screen 106..142): a 6 x 30 bar in text inside a 3 px ring in bg
    assert px(img, 16 + 318, 124) == t['text'] and px(img, 16 + 313, 124) == t['bg']
    assert px(img, 16 + 318, 107) == t['bg'] and px(img, 16 + 318, 140) == t['bg']
    # Keyboard (in About's old slot): green tile, chevron
    ay = rows['keyboard']['y']
    assert px(img, 36, ay + 19) == t['hue-green-fill']
    assert has_near(img, (444, ay + 26, 464, ay + 46), t['muted'])   # chevron
    # header: "SETTINGS" in muted at x 16, the chip's ok dot at its right
    assert has_color(img, (16, 18, 90, 38), t['muted'])
    assert has_color(img, (300, 24, 380, 32), t['ok'])
    assert has_color(img, (380, 18, 464, 38), t['muted'])


def test_golden_main(kb):
    check_golden(kb.image(), 'm80fw_settings')


def test_about_by_touch(kb):
    open_about_by_taps(kb)
    assert settings(kb)['open'] == 'about'
    u = ui(kb)
    assert u['frames'] == ['keyboard', 'about']
    r = u['rows']
    info = kb.link_request(CONTROL, INFO)
    assert r['about']['value'] == 'm80fw ' + info['fw_ver']             # the About row on the Keyboard page
    assert info['fw_ver'] == FW_VERSION == app_desc()['version']      # one version: PROJECT_VER
    assert r['about_firmware']['value'] == 'm80fw ' + info['fw_ver']
    assert r['about_build']['value'] == build_text(info['build'])        # as the link reports it
    assert re.fullmatch(r'[0-9a-f]{8}-emu', r['about_build']['value'])
    assert r['about_built']['value'] == built_text(app_desc())          # the image's own stamp
    assert re.fullmatch(r'\d\d [A-Z]{3} \d{4} \d\d:\d\d', r['about_built']['value'])
    assert re.fullmatch(r'MASS 80 · [0-9A-F]{4}', r['about_keyboard']['value'])
    assert r['about_storage']['value'] == 'NO CARD'
    assert (r['about_computer']['value'], r['about_computer']['dot']) == ('Studio Mac', True)
    assert all(r[k]['enabled'] for k in FACTS + ['restart', 'flash_mode'])
    img = kb.image()
    save(img, 'settings_about')
    t = tok()
    # the six facts are 32 px detail rows from y 48 (design: 48, 80, 112, 144, 176, 208), then the 72 px rows:
    # Clear ghosting (power-fw2) 240, Restart 312, Enter flash mode 384 -- the page ends at 456
    assert [(r[k]['y'], r[k]['h']) for k in FACTS] == [(48 + 32 * i, 32) for i in range(6)]
    about = page_rows(r, 2)
    assert in_order(sorted(about, key=lambda k: about[k]['y']), FACTS + ['restart', 'flash_mode'])
    assert r['restart']['h'] == r['flash_mode']['h'] == 72
    assert r['flash_mode']['y'] == r['restart']['y'] + 72
    if 'clear_ghosting' in r:
        assert (r['clear_ghosting']['y'], r['restart']['y'], r['flash_mode']['y']) == (240, 312, 384)
    check_stacked(img, t, page_rows(r, 2))
    for k in FACTS:                                           # the key in mono caps, muted, at y + 6
        y = r[k]['y']
        assert has_color(img, (16, y + 6, 100, y + 26), t['muted']), k
        assert not has_color(img, (16, y + 6, 100, y + 26), t['text']), k
    assert has_color(img, (380, 54, 464, 74), t['text'])      # Firmware's value, right-aligned at 464
    assert px(img, 36, r['restart']['y'] + 19) == t['hue-red-fill']   # Restart's tile at 16, y + 16
    fy = r['flash_mode']['y']
    assert px(img, 36, fy + 19) == t['hue-orange-fill'] and px(img, 16, fy + 36) == t['hue-orange-edge']
    assert has_near(img, (26, fy + 26, 46, fy + 46), t['hue-orange'])   # its glyph
    assert has_color(img, (72, fy + 10, 280, fy + 34), t['text'])       # "Enter flash mode" at y + 14
    assert has_color(img, (72, fy + 38, 280, fy + 58), t['muted'])      # "TO INSTALL FIRMWARE" at y + 38
    assert has_near(img, (444, fy + 26, 464, fy + 46), t['muted'])      # chevron
    assert has_near(img, (16, 18, 36, 38), t['text-2'])       # the back arrow
    assert has_color(img, (44, 18, 100, 38), t['text-2'])     # "ABOUT"
    assert has_color(img, (300, 24, 380, 32), t['ok'])        # the chip
    cy = r['about_computer']['y'] + 16
    assert has_color(img, (300, cy - 4, 464, cy + 4), t['ok'])   # Computer's dot
    check_golden(masked(img, r, t), 'm80fw_settings_about')


def test_swipe_on_a_sub_page_does_nothing(kb):
    """A swipe changes no page and presses nothing -- also when it starts on a row (Restart, y 272..344)."""
    assert settings(kb)['open'] == 'about'
    kb.swipe(420, 300, 60, 300, ms=300)
    kb.run_ms(600)
    kb.swipe(60, 300, 420, 300, ms=300)
    kb.run_ms(600)
    assert kb.link_get('dbg.screen') == 'settings' and settings(kb)['open'] == 'about'
    assert ui(kb)['frames'] == ['keyboard', 'about']
    kb.link_set('dbg.settings', {'open': 'restart'})            # the confirmation: a swipe over "Restart" is no tap
    kb.run_ms(400)
    kb.swipe(60, 296, 420, 296, ms=300)
    kb.run_ms(600)
    assert settings(kb)['open'] == 'restart' and kb.reset_count == 0
    kb.link_set('dbg.settings', {'open': 'keyboard'})
    kb.run_ms(400)
    kb.tap(*row_center(kb, 'about'))
    kb.run_ms(400)


def test_restart_confirmation(kb):
    kb.tap(*row_center(kb, 'restart'))
    kb.run_ms(500)
    assert settings(kb)['open'] == 'restart' and ui(kb)['frames'] == ['keyboard', 'about', 'restart']
    img = kb.image()
    save(img, 'settings_restart')
    t = tok()
    assert px(img, 240, 67) == t['surface'] and px(img, 204, 100) == t['line']   # hero 204, 64, 72 x 72
    assert has_near(img, (226, 86, 254, 114), t['text'])                         # its 28 px glyph
    assert px(img, 40, 296) == t['accent']                                       # Restart 16, 264, 448 x 64
    assert px(img, 40, 368) == t['surface-2'] and px(img, 16, 368) == t['line']  # Restart in safe mode
    assert px(img, 40, 436) == t['bg']                                           # Cancel: no fill
    assert has_color(img, (200, 426, 280, 446), t['text-2'])
    assert not has_color(img, (0, 0, 480, 60), t['ok'])                          # no header, no chip
    check_golden(img, 'm80fw_settings_restart')


def test_cancel_returns_and_back_closes(kb):
    kb.tap(*CANCEL_BTN)
    kb.run_ms(500)
    assert settings(kb)['open'] == 'about' and ui(kb)['frames'] == ['keyboard', 'about']
    assert kb.reset_count == 0
    kb.tap(*BACK)                                               # About's back: the Keyboard page
    kb.run_ms(500)
    assert settings(kb)['open'] == 'keyboard' and ui(kb)['frames'] == ['keyboard']
    kb.tap(*BACK)
    kb.run_ms(500)
    assert settings(kb)['open'] is None and ui(kb)['depth'] == 0
    assert kb.link_get('dbg.screen') == 'settings'


# ------------------------------------------------------------------------------------------------ enter flash mode
def check_flash_confirmation(img, t):
    """The flash-mode confirmation (confirmation-page.md with one action, settings.md): `download` hero,
    question, two consequence lines, "Enter flash mode" (primary), nothing from y 328 to 408, Cancel at 408."""
    assert px(img, 240, 67) == t['surface'] and px(img, 204, 100) == t['line']   # hero 204, 64, 72 x 72
    assert has_near(img, (226, 86, 254, 114), t['text'])                         # its 28 px glyph
    assert has_color(img, (100, 152, 380, 176), t['text'])                       # "Enter flash mode?" at y 152
    for y0 in (184, 204):                                                        # two lines of 20 at y 184
        assert has_color(img, (16, y0, 464, y0 + 20), t['muted']), y0
    assert not has_color(img, (0, 224, 480, 264), t['muted'])                    # no third line
    assert not has_color(img, (0, 176, 24, 224), t['muted']) and not has_color(img, (456, 176, 480, 224), t['muted'])
    assert px(img, 40, 296) == t['accent'] and px(img, 440, 296) == t['accent']  # primary 16, 264, 448 x 64
    assert has_color(img, (140, 280, 340, 312), t['on-accent'])                  # its label
    assert all(px(img, x, y) == t['bg'] for x in (20, 240, 460) for y in (332, 368, 404))   # no secondary
    assert px(img, 40, 436) == t['bg'] and has_color(img, (200, 426, 280, 446), t['text-2'])   # Cancel, plain
    assert not has_color(img, (0, 0, 480, 60), t['ok'])                          # no header, no chip


def test_flash_mode_confirmation(kb):
    open_about_by_taps(kb)
    kb.tap(*row_center(kb, 'flash_mode'))
    kb.run_ms(500)
    assert settings(kb)['open'] == 'flash_mode' and ui(kb)['frames'] == ['keyboard', 'about', 'flash_mode']
    img = kb.image()
    save(img, 'settings_flash')
    check_flash_confirmation(img, tok())
    check_golden(img, 'm80fw_settings_flash')
    assert kb.reset_count == 0


def test_flash_mode_swipe_and_cancel_change_nothing(kb):
    """A swipe over "Enter flash mode" is no tap; Cancel goes back to About as it was; nothing restarts, nothing is
    reported."""
    before = {k: v for k, v in ui(kb)['rows'].items() if v['depth'] == 2}
    sent = settings(kb)['sent']
    kb.swipe(60, 296, 420, 296, ms=300)
    kb.run_ms(600)
    assert settings(kb)['open'] == 'flash_mode' and kb.reset_count == 0
    kb.tap(*FLASH_CANCEL)
    kb.run_ms(500)
    s = settings(kb)
    assert s['open'] == 'about' and ui(kb)['frames'] == ['keyboard', 'about']
    after = {k: v for k, v in ui(kb)['rows'].items() if v['depth'] == 2}
    assert after == before                                     # About unchanged
    assert kb.reset_count == 0 and s['sent'] == sent and s['pending'] == []
    assert not any('flash mode chosen' in l or 'restart (' in l for l in kb.lines)
    kb.tap(*BACK)
    kb.run_ms(500)
    assert settings(kb)['open'] == 'keyboard'
    kb.tap(*BACK)
    kb.run_ms(500)
    assert settings(kb)['open'] is None


@pytest.mark.parametrize('theme_id', THEMES)
def test_every_filled_area_is_a_theme_token(kb, theme_id):
    """Main, About and both confirmations in each built-in theme: only that theme's tokens (the seam's audit); About
    has its Build, Built and Enter flash mode rows, the flash-mode confirmation its two lines and two buttons."""
    assert kb.link_set('dbg.theme', {'id': theme_id}) == {}
    kb.run_ms(600)
    hide_dock(kb)
    check_tokens_only(kb.image(), theme_id, 'main', covered=0.78)   # (Keyboard's caption: a little more text)
    t = tok(theme_id)
    for row in ('about', 'restart', 'flash_mode'):
        kb.link_set('dbg.settings', {'open': row})
        kb.run_ms(500)
        img = kb.image()
        check_tokens_only(img, theme_id, row, covered=0.75 if row == 'about' else 0.8)
        if row == 'about':
            r = ui(kb)['rows']
            assert {'about_build', 'about_built', 'flash_mode'} <= set(r) and r['flash_mode']['enabled']
            assert r['flash_mode']['y'] + 72 <= 464                            # on the page, no scrolling
            fy = r['flash_mode']['y']                                         # its tile (tinted or glyph style)
            assert has_color(img, (20, fy + 20, 52, fy + 52), t['hue-orange-fill']) or \
                has_color(img, (20, fy + 20, 52, fy + 52), t['surface'])
            assert has_near(img, (26, fy + 26, 46, fy + 46), t['hue-orange'])   # and its glyph
        if row == 'flash_mode':
            check_flash_confirmation(img, t)
    kb.link_set('dbg.settings', {'close': True})
    kb.run_ms(500)


def test_goldens_paper(kb):
    kb.link_set('dbg.theme', {'id': 'paper'})
    kb.run_ms(600)
    hide_dock(kb)
    img = kb.image()
    t = tok('paper')
    assert px(img, 36, 67) == t['surface'] and px(img, 16, 84) == t['line']   # tile-style glyph: surface, line
    check_golden(img, 'm80fw_settings_paper')
    kb.link_set('dbg.settings', {'open': 'about'})
    kb.run_ms(500)
    check_golden(masked(kb.image(), ui(kb)['rows'], t), 'm80fw_settings_about_paper')
    kb.link_set('dbg.settings', {'open': 'restart'})
    kb.run_ms(500)
    check_golden(kb.image(), 'm80fw_settings_restart_paper')
    kb.link_set('dbg.settings', {'open': 'flash_mode'})
    kb.run_ms(500)
    img = kb.image()
    check_flash_confirmation(img, t)
    check_golden(img, 'm80fw_settings_flash_paper')
    kb.link_set('dbg.settings', {'close': True})
    kb.link_set('dbg.theme', {'id': 'graphite'})
    kb.run_ms(600)


def test_drag_step_repaints_little(kb):
    """slider.md: one drag step repaints the changed segments, the old and new thumb and the readout (~2,000 px)."""
    kb.link_set('dbg.settings', {'close': True})            # (the main page, whatever an earlier test left open)
    kb.link_set('dbg.theme', {'id': 'graphite'})
    kb.link_set('brightness', 50)
    kb.run_ms(400)
    kb.touch_down(level_x(50), BAND_Y).run_ms(300)
    with Flushes(kb) as f:
        kb.touch_down(level_x(54), BAND_Y).run_ms(300)       # one segment more, thumb moves, readout changes
    kb.touch_up().run_ms(300)
    assert 0 < f.area() <= 2600, f'one drag step flushed {f.area()} px: {f.rects}'
    answer(kb, wait_changed(kb)[0], 'settings_device_changed_unknown_key_err')   # (the release reported 54)


def test_brightness_drag_live_and_one_changed_on_release(kb):
    changed_reqs(kb)
    kb.link_set('brightness', 80)
    kb.run_ms(300)
    sent0 = settings(kb)['sent']
    kb.touch_down(level_x(30), BAND_Y).run_ms(200)
    d30 = kb.link_get('dbg.backlight')
    drag(kb, level_x(30), level_x(55), release=False)
    kb.run_ms(120)              # the finger rests (as drag() does before a release): a read period may be pending
    d55 = kb.link_get('dbg.backlight')
    assert d55 > d30 > 0                                       # the backlight follows the finger
    assert ui(kb)['rows']['brightness']['level'] == 55
    save(kb.image(), 'settings_brightness_drag')
    assert changed_reqs(kb) == []                              # nothing while dragging
    assert kb.link_get('brightness') == 80                     # stored on release only
    kb.touch_up().run_ms(200)
    reqs = wait_changed(kb)
    assert len(reqs) == 1
    assert reqs[0]['raw'].hex() == m80link.vector('settings_device_changed_brightness_req')['payload_hex']
    assert settings(kb)['pending'] == ['brightness'] and settings(kb)['sent'] == sent0 + 1
    answer(kb, reqs[0], 'settings_device_changed_unknown_key_err')   # nobody owns brightness in v1
    s = settings(kb)
    assert (s['pending'], s['toast']) == ([], None)            # no toast
    assert kb.link_get('brightness') == 55                     # the value stays
    assert kb.link_get('dbg.screen') == 'settings'             # the drag was not a page swipe
    idle(kb, 20000)
    assert changed_reqs(kb) == []                              # dropped, not retried


def test_brightness_refused_reverts_with_toast(kb):
    """A refusal (not answered by v1 services, but the contract's path): back to the delivered value, toast 5 s."""
    drag(kb, level_x(55), level_x(40))
    reqs = wait_changed(kb)
    assert reqs[0]['payload'] == {'key': 'brightness', 'value': 40}
    answer(kb, reqs[0], 'settings_device_changed_rejected_rsp')
    t0 = kb.ms
    s = settings(kb)
    assert s['toast'] == 'Brightness failed: unknown theme' and s['pending'] == []
    assert kb.link_get('brightness') == 55                     # reverted
    kb.run_ms(400)
    img = kb.image()
    save(img, 'settings_toast')
    t = tok()
    assert px(img, 40, 412) == t['surface-2'] and px(img, 240, 408) == t['line']   # 16, 408, 448 x 56
    assert has_near(img, (32, 426, 52, 446), t['error'])      # the x glyph
    check_golden(img, 'm80fw_settings_toast')
    kb.run_ms(4300 - (kb.ms - t0))
    assert settings(kb)['toast'] is not None
    kb.run_ms(1000)
    assert settings(kb)['toast'] is None                       # Failed: 5 s
    assert ui(kb)['rows']['brightness']['level'] == 55


def test_brightness_survives_a_restart(kb):
    assert kb.link_get('brightness') == 55
    n = kb.reset_count
    kb.link_request(CONTROL, REBOOT, {'mode': 'normal'})
    kb.wait_reset(since=n)
    kb.boot()
    hello_named(kb)
    assert kb.link_get('brightness') == 55                     # NVS
    hold_lit(kb)
    show_settings(kb)
    assert ui(kb)['rows']['brightness']['level'] == 55
    assert settings(kb)['sent'] == 0
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ no computer
def test_no_computer():
    kb = boot(sdcard='')                  # never linked: no HELLO
    kb.link_request(6, 2, {'dim_after_s': 86400, 'off_after_s': 86400, 'pixel_shift': False,
                           'static_limit_s': 86400})
    kb.link_set('dbg.screen', 'settings')
    kb.run_ms(600)
    u = ui(kb)
    assert (u['chip'], u['linked']) == ('NO COMPUTER', False)
    assert settings(kb)['attached'] is False
    hide_dock(kb)
    img = kb.image()
    save(img, 'settings_no_computer')
    t = tok()
    assert not has_color(img, (300, 24, 380, 32), t['ok']) and has_color(img, (300, 24, 380, 32), t['off'])
    # brightness still works locally, and nothing is reported
    drag(kb, level_x(80), level_x(45))
    kb.run_ms(2000)
    assert changed_reqs(kb) == []
    assert kb.link_get('brightness') == 45 and settings(kb)['sent'] == 0
    kb.link_set('dbg.settings', {'open': 'about'})
    kb.run_ms(500)
    r = ui(kb)['rows']['about_computer']
    assert (r['value'], r['dot']) == ('NO COMPUTER', False)
    rows = ui(kb)['rows']
    assert rows['flash_mode']['enabled'] and rows['flash_mode']['y'] == rows['restart']['y'] + 72   # works locally
    assert rows['about_build']['value'] and rows['about_built']['value']       # the facts need no computer
    save(kb.image(), 'settings_about_no_computer')
    # a computer links: the chip and About follow; the earlier change is never reported
    hello_named(kb)
    kb.run_ms(600)
    r = ui(kb)['rows']['about_computer']
    assert (r['value'], r['dot'], r['level'], r['enabled'], r['depth']) == ('Studio Mac', True, None, True, 1)
    assert ui(kb)['chip'] == 'STUDIO MAC'
    kb.run_ms(2000)
    assert changed_reqs(kb) == []
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ restart
def open_restart(kb):
    kb.link_set('dbg.screen', 'settings')
    kb.run_ms(600)
    open_about_by_taps(kb)
    kb.tap(*row_center(kb, 'restart'))
    kb.run_ms(400)
    assert settings(kb)['open'] == 'restart'


def test_restart_restarts_normally():
    kb = boot(sdcard='')
    hello_named(kb)
    open_restart(kb)
    n = kb.reset_count
    kb.tap(*RESTART_BTN)
    r = kb.wait_reset(since=n)
    assert r['kind'] != 'power'
    assert any('restart chosen on the keyboard (normal)' in l for l in kb.lines)
    kb.boot()                              # a normal start-up
    hello_named(kb)
    assert kb.link_request(CONTROL, INFO)['reset_reason'] == 'sw'
    assert not any('SAFE MODE (' in l for l in kb.lines)
    assert kb.link_get('dbg.safemode')['reason'] == 'none'


def test_restart_in_safe_mode():
    kb = boot(sdcard='')
    hello_named(kb)
    open_restart(kb)
    n = kb.reset_count
    kb.tap(*SAFE_BTN)
    kb.wait_reset(since=n)
    assert any('restart chosen on the keyboard (safe mode)' in l for l in kb.lines)
    kb.wait_log(re.escape('SAFE MODE ('), timeout_ms=20000)


# ------------------------------------------------------------------------------------------------ flash mode chosen
def open_flash_mode(kb):
    kb.link_set('dbg.screen', 'settings')
    kb.run_ms(600)
    open_about_by_taps(kb)
    kb.tap(*row_center(kb, 'flash_mode'))
    kb.run_ms(400)
    assert settings(kb)['open'] == 'flash_mode'


def check_flash_mode(kb, n):
    """"Enter flash mode" called the one entry point control REBOOT {"mode": "bootloader"} calls --
    safemode_restart(SAFEMODE_RESTART_BOOTLOADER) -- once. Since hw-fix1 (m80fw 0.1.1) that is flash mode: a restart
    into safe mode ("requested, flash mode") with the flash-mode screen and the USB-Serial-JTAG on the connector, and
    the flashing tool's own reset reaches the ROM downloader (the same reset records and lines as
    test_m80fw_safemode.py's REBOOT bootloader; the force-download restart does nothing on the chip)."""
    r = kb.wait_reset(timeout_ms=2000, since=n)
    assert (r['kind'], r['reason'], r['download']) == ('cpu', 0x0C, False)
    assert sum('flash mode chosen on the keyboard' in l for l in kb.lines) == 1
    assert sum('restart (into flash mode: safe mode, USB console for the flashing tool)' in l for l in kb.lines) == 1
    # the start-up screen's restart look before it (boot.md "Flash mode requested"; the look itself:
    # test_m80fw_boot_screen.py test_restart_look_before_the_reset[bootloader])
    assert [l.split('boot: restart look: ', 1)[1].strip() for l in kb.lines if 'boot: restart look: ' in l] == [
        'RESTARTING IN FLASH MODE']
    kb.wait_log(re.escape('SAFE MODE (requested, flash mode)'), timeout_ms=10_000)
    kb.wait_log(r'safemode: flash mode screen up', timeout_ms=10_000)
    kb.run_ms(500)
    assert kb.reset_count == n + 1 and kb.usb.usj_present      # flash mode stays, reachable over USB
    assert not kb.m.download_mode
    assert kb.esptool_reset()                                  # the flashing tool's reset
    r = kb.wait_reset(timeout_ms=1000, since=n + 1)
    assert (r['kind'], r['download']) == ('system', True) and kb.m.download_mode
    lines = len(kb.lines)
    kb.run_ms(1000)
    assert len(kb.lines) == lines                              # the ROM downloader, not the app


def test_flash_mode_with_a_computer():
    """With a computer attached the link simply drops: nothing is reported first (no report key exists for it)."""
    kb = boot(sdcard='')
    hello_named(kb)
    open_flash_mode(kb)
    changed_reqs(kb)
    assert settings(kb)['attached'] is True and settings(kb)['sent'] == 0
    n = kb.reset_count
    kb.tap(*FLASH_BTN)
    check_flash_mode(kb, n)
    assert changed_reqs(kb) == []


def test_flash_mode_without_a_computer():
    """A local action: it works with no computer ever attached."""
    kb = boot(sdcard='')                  # never linked: no HELLO
    kb.link_request(6, 2, {'dim_after_s': 86400, 'off_after_s': 86400, 'pixel_shift': False,
                           'static_limit_s': 86400})
    open_flash_mode(kb)
    assert ui(kb)['chip'] == 'NO COMPUTER' and settings(kb)['attached'] is False
    n = kb.reset_count
    kb.tap(*FLASH_BTN)
    check_flash_mode(kb, n)


# ------------------------------------------------------------------------------------------------ the toast's room
TEST_FW = os.path.join(ROOT, 'firmware', 'build-test', 'm80fw.bin')
EXAMPLE = 'Open the project folder in the editor failed: computer locked'     # toast.md "Room"'s example


def raise_toast(kb, kind, text):
    """SET dbg.settings {"toast": ...} (test builds): the toast as sd_toast(kind, text) raises it; dbg.settings after
    its slide-in."""
    assert kb.link_set('dbg.settings', {'toast': {'kind': kind, 'text': text}}) == {}
    kb.run_ms(400)
    return settings(kb)


def toast_ink(img, theme_id):
    """The ink box of the toast's text (x 60..470 of the body's row y 420..452, the glyph apart)."""
    a = np.asarray(img.convert('RGB'), dtype=np.int32)[420:452, 60:470]
    ys, xs = np.nonzero(np.abs(a - np.array(tok(theme_id)['surface-2'])).max(axis=2) > 40)
    return (60 + int(xs.min()), 420 + int(ys.min()), 60 + int(xs.max()) + 1, 420 + int(ys.max()) + 1)


@pytest.mark.skipif(not os.path.exists(TEST_FW), reason='firmware/build-test/m80fw.bin not built (firmware/build.sh test)')
def test_toast_room_rule():
    """design/components/keyboard/toast.md "Room" as LVGL measures the line (Geist's own advances and kerning): a text
    that fits is drawn as it is; in "<Label> failed: <reason>" the label is cut with "..." and the reason stays whole
    (the design's example; its cut point by the measured widths), never under 126 px, and an OS message too long for
    that cuts the line at its end; "finished" and "needs the computer" keep their words; no line ever passes 384 px
    (x 448). dbg.settings "toast" stays the text asked for, "toast_drawn" is what the rule drew. In Alexandria (slate)
    as well. Golden m80fw_settings_toast_cut (graphite). (A test build: only it raises a toast of any text.)"""
    from m80fw_util import Mass80
    kb = Mass80(TEST_FW, sdcard='').boot()
    hello_named(kb)
    hold_lit(kb)
    show_settings(kb)
    t = tok()
    cases = [
        ('failed', 'Theme failed: unknown theme', 'Theme failed: unknown theme'),
        ('failed', EXAMPLE, 'Open the proje... failed: computer locked'),
        ('failed', 'Open the project folder in the editor failed: theme needs fixing',
         'Open the pro... failed: theme needs fixing'),
        ('finished', 'Open the project folder in the editor finished', 'Open the project folder in the... finished'),
        ('info', 'Open the project folder in the editor needs the computer', 'Open the project f... needs the computer'),
        ('failed', 'Open the project folder in the editor failed: the system said that the file could not be opened',
         'Open the pr... failed: the system said th...'),
    ]
    for kind, text, want in cases:
        s = raise_toast(kb, kind, text)
        assert (s['toast'], s['toast_drawn']) == (text, want), (text, s['toast_drawn'])
        img = kb.image()
        assert px(img, 40, 412) == t['surface-2']
        assert toast_ink(img, 'graphite')[2] <= 64 + 384 + 1, (text, toast_ink(img, 'graphite'))
        if text == EXAMPLE:
            save(img, 'settings_toast_cut')
            assert has_near(img, (32, 426, 52, 446), t['error'])          # the x glyph: failed
            check_golden(img, 'm80fw_settings_toast_cut')
    # the theme's typeface: Alexandria is wider, the rule measures it
    assert kb.link_set('dbg.theme', {'id': 'slate'}) == {}
    kb.run_ms(400)
    for text in (EXAMPLE, 'Open the project folder in the editor failed: the system said that the file could not be opened'):
        s = raise_toast(kb, 'failed', text)
        assert s['toast'] == text and s['toast_drawn'] != text
        assert ' failed: ' in s['toast_drawn'] and s['toast_drawn'].split(' failed: ')[0].endswith('...')
        assert toast_ink(kb.image(), 'slate')[2] <= 64 + 384 + 1
    assert raise_toast(kb, 'failed', EXAMPLE)['toast_drawn'].endswith('... failed: computer locked')
    assert raise_toast(kb, 'failed', 'Theme failed: unknown theme')['toast_drawn'] == 'Theme failed: unknown theme'
    assert_healthy(kb)
