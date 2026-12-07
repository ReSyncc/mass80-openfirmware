"""Home on the custom firmware in the emulator (docs/contracts/home/README.md "On the device: Home", "Acceptance
tests" firmware; design/screens/keyboard/home.md, design/components/keyboard/{clock,chip,widget-panel,stats-strip}.md),
with the real profile component on an SD image and the test acting as the computer:

* dbg.home's shape and dbg.home SET (one widget alone on lv_layer_top(), close, ERR 4 for an unknown kind);
* the states: never linked (none, time unknown: "--:--", "TIME NOT SET", chip "NO COMPUTER"), linked with the default
  section (idle), home.cbor with a strip (widgets: one strip at 132-216, the compact clock, the date line with the
  chip), three strips at their y ranges, 15 s without a frame (none again), the time unknown in both layouts;
* the strip's values from STATS (dbg.ui "strip1".."strip3"), muted after the stale time -- 3 s with the neutral
  stats layout, 15 s with a profile's stats.cbor at 5000 ms (stats_layout_interval_ms, request G1) -- and live again;
* the keyboard's 12-hour setting (clock.h12) formats the time; a section's h12 changes nothing;
* every "Reading" row the device can be handed through dbg.home_act (home-fw's own activation, as the profile
  component calls it) and through real profile activations (present, absent, too large, neutral);
* repaint: idle <-> widgets and a widget set change are exactly one full repaint (dbg.home repaints + 1), the same
  section again none, a strip value change only its value box, the minute only the clock box;
* goldens of the states that need no media (no computer, time unknown, strips) in graphite and paper, held against
  design/reference/png/keyboard/ where a reference exists, and the theme seam's audit (every filled area a token).

The background (wallpaper, on-image set): test_m80fw_home_image.py. Media and the corner item (test build fakes):
test_m80fw_home_widgets.py. M80_UPDATE_GOLDEN=1 retakes the goldens (tests/m80fw_util.py check_golden)."""
import calendar
import json
import os
import cbor2
import numpy as np
import pytest
from PIL import Image
from m80fw_util import (ROOT, FW, requires_fw, Mass80, LinkError, hold_lit, assert_healthy, check_golden, image_diff,
                        theme_colors, CONTROL, SYSTEM, TIME_SET, STATS)
from test_m80fw_files import make_sd, discard_sd
from test_m80fw_theme_seam import Flushes, assert_one_full_repaint, check_all_filled_areas_are_tokens
from test_m80fw_stats import profile_files

pytestmark = requires_fw

FIX = os.path.join(ROOT, 'docs', 'contracts', 'home', 'fixtures')
REF = os.path.join(ROOT, 'design', 'reference', 'png', 'keyboard')
KEYS = {'state', 'section', 'media', 'h12', 'widgets', 'bg', 'on_image', 'repaints', 'corner'}
TZ = 60                                                    # T0: Thursday 12 November 2026, 10:41 at UTC+1
DASH, DEG = '—', '°'
# the reference's sample (design/reference/keyboard/screens.js): CPU 12 %, memory 25 %, 45 degrees; the GPU too
SAMPLE = {'cpu': 120, 'cpu_temp': 450, 'mem_used': 8100, 'mem_total': 32768, 'gpu': 310, 'gpu_temp': 520,
          'gpu_mem_used': 3174, 'gpu_mem_total': 8192}
COL_X = (16, 154, 293)                                     # stats-strip.md: column k at 16 + floor(k x 416 / 3)
STRIP_YS = (132, 228, 324)


def fixture(name):
    with open(os.path.join(FIX, name), encoding='utf-8') as f:
        return json.load(f)


def section_bytes(name):
    return bytes.fromhex(fixture(f'section_{name}.json')['cbor_hex'])


def sec(**d):
    return cbor2.dumps(d, canonical=True)


STRIP, THREE, DEFAULT, FUTURE = (section_bytes(n) for n in ('strip', 'three_strips', 'default', 'future'))
STRIP_ENTRY = cbor2.dumps(fixture('section_strip.json')['decoded']['widgets'][0], canonical=True)
H12 = sec(v=1, media=True, h12=True, widgets=fixture('section_strip.json')['decoded']['widgets'])
STATS_5000 = cbor2.dumps({'v': 1, 'shown': ['cpu', 'gpu', 'mem', 'net'], 'interval_ms': 5000}, canonical=True)
# computers with a cached profile on the card
STUDIO = bytes(range(0x60, 0x70))                          # one strip, and the stats layout at 5000 ms
TRIPLE = bytes(range(0x70, 0x80))                          # three strips, media off
PLAIN = bytes(range(0x80, 0x90))                           # no home.cbor
BIG = bytes(range(0x90, 0xA0))                             # a home.cbor of 1025 bytes
BIG_SECTION = sec(v=1, pad='x' * 1014)
assert len(BIG_SECTION) == 1025


def card_files():
    files = {}
    files.update(profile_files(STUDIO, bytes(8), 'Studio Mac', {'home.cbor': STRIP, 'stats.cbor': STATS_5000}))
    files.update(profile_files(TRIPLE, bytes([1] * 8), 'Triple Mac', {'home.cbor': THREE}))
    files.update(profile_files(PLAIN, bytes([2] * 8), 'Plain Mac', {'other.cbor': b'\xa0'}))
    files.update(profile_files(BIG, bytes([3] * 8), 'Big Mac', {'home.cbor': BIG_SECTION}))
    files.update({
        '/t/strip.cbor': STRIP, '/t/three.cbor': THREE, '/t/default.cbor': DEFAULT, '/t/future.cbor': FUTURE,
        '/t/h12.cbor': H12, '/t/big.cbor': BIG_SECTION, '/t/empty.cbor': b'', '/t/array.cbor': cbor2.dumps([1]),
        '/t/trunc.cbor': STRIP[:-3], '/t/v2.cbor': sec(v=2, widgets=[]), '/t/vtext.cbor': sec(v='1'),
        '/t/novv.cbor': sec(media=False), '/t/v0.cbor': sec(v=0),
        '/t/media1.cbor': sec(v=1, media=1, h12='yes', widgets={'kind': 'stats'}),
        '/t/nine.cbor': sec(v=1, widgets=[7, {'kind': 3}, {'kind': 'timer'}, {'kind': 'stats', 'keys': 'cpu'},
                                          {'kind': 'stats', 'keys': ['gpu', 'mem']},
                                          {'kind': 'stats', 'keys': [5, 'net_up', 'gpu_temp', 'cpu']},
                                          {'kind': 'stats'}, {'kind': 'stats', 'keys': ['net', 'gpu_mem', 'cpu_temp']},
                                          {'kind': 'stats', 'keys': ['cpu', 'cpu', 'cpu']}]),
        '/t/dir': None,
    })
    return files


# ------------------------------------------------------------------------------------------------- helpers
def hello(kb, host_id=None, host_name='Studio Mac'):
    """A HELLO with the computer's name, and its host_id when given (none: the neutral profile)."""
    p = {'proto': 1, 'host': 'pytest', 'host_ver': '0.0.1', 'max_frame': 4096, 'host_name': host_name}
    if host_id is not None:
        p['host_id'] = host_id
    r = kb.link_request(CONTROL, 1, p)
    kb.run_ms(400)                       # the profile component activates in the link task's first tick after it
    return r


def home(kb):
    return kb.link_get('dbg.home')


def ui(kb):
    return kb.link_get('dbg.ui')


def act(kb, path):
    """SET dbg.home_act: home-fw's own activation with that file as home.cbor; one refresh later Home follows."""
    assert kb.link_set('dbg.home_act', {'path': path}) == {}
    kb.run_ms(400)
    return home(kb)


def shown(d):
    return [(w['kind'], w['y'], w['h']) for w in d['widgets']]


def time_set(kb, h=9, m=41, s=5, day=12):
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': calendar.timegm((2026, 11, day, h, m, s)) * 1000, 'tz_min': TZ})


def wait_dock_hidden(kb, timeout_ms=15_000, sample=None):
    """The dock hides 10 s after the last touch (the reference frames show none)."""
    end = kb.ms + timeout_ms
    while not kb.link_get('dbg.power')['chrome_hidden']:
        assert kb.ms < end, 'the dock did not hide'
        if sample is not None:
            kb.link_event(SYSTEM, STATS, sample)
        kb.run_ms(500)


def label_font(kb, key):
    return kb.link_get('dbg.type')['labels'][key][0]


def value_box(panel_y, k):
    """A strip value's clipping box on screen (home_strip.c): column x + 1, panel y + 36, 65 x 36."""
    x = 16 + COL_X[k] + 1
    return (x, panel_y + 36, x + 65, panel_y + 72)


def colours_in(img, box):
    a = np.asarray(img.crop(box).convert('RGB'), dtype=np.int32)
    return {tuple(int(v) for v in c) for c in a.reshape(-1, 3)}


def value_look(img, panel_y, k, theme='graphite'):
    """'live' when the value's ink reaches the text token, 'muted' when it reaches muted and never text."""
    t = theme_colors(theme)
    c = colours_in(img, value_box(panel_y, k))
    if t['text'] in c:
        return 'live'
    return 'muted' if t['muted'] in c else None


def ink(img, region, bg):
    """Bounding box (x0, y0, x1, y1) of the pixels in region that are not bg."""
    x0, y0, x1, y1 = region
    a = np.asarray(img.convert('RGB'), dtype=np.int32)[y0:y1, x0:x1]
    m = (a != np.array(bg)).any(axis=2)
    ys, xs = np.nonzero(m)
    if not len(xs):
        return None
    return (x0 + int(xs.min()), y0 + int(ys.min()), x0 + int(xs.max()) + 1, y0 + int(ys.max()) + 1)


def ref_image(theme, state):
    return Image.open(os.path.join(REF, theme, state + '.png')).convert('RGB')


def check_reference(img, theme, state, boxes, max_mean, max_frac):
    """The frame matches the reference in each box (mean difference per channel, fraction of pixels off by more than
    24): the browser's fractional advances and anti-aliasing against LVGL's whole-pixel bitmap fonts leave a little
    (test_m80fw_stats_screen.py does the same)."""
    ref = ref_image(theme, state)
    bad = []
    for box in boxes:
        mean, frac = image_diff(img.crop(box), ref.crop(box))
        if mean > max_mean or frac > max_frac:
            bad.append((box, round(mean, 2), round(frac, 4)))
    assert not bad, f'{theme}/{state}: differs from the reference in (box, mean, frac) {bad}'


def check_ink_like_reference(img, theme, state, region, tol=6, bg=None):
    """Text in region sits where the reference has it: the ink boxes agree within tol px."""
    bg = bg or theme_colors(theme)['bg']
    got, want = ink(img, region, bg), ink(ref_image(theme, state), region, bg)
    assert got and want and all(abs(g - w) <= tol for g, w in zip(got, want)), (state, region, got, want)


# ------------------------------------------------------------------------------------------------- machines
@pytest.fixture(scope='module')
def card(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('home-sd')), card_files())
    yield img
    discard_sd(None, img)


def machine(card, link=True, time=True):
    kb = Mass80(FW, sdcard=card).boot()
    if link:
        hello(kb)
        hold_lit(kb)                                        # ON, no pixel shift, no static watchdog
    if time:
        time_set(kb)
    kb.run_ms(300)
    return kb


@pytest.fixture(scope='module')
def kb(card):
    kb = machine(card)
    yield kb
    if kb.m.sdcard is not None:
        kb.m.sdcard.f.close()


# ------------------------------------------------------------------------------------------------- dbg.home
def test_dbg_home_get_has_the_contract_shape(kb):
    d = home(kb)
    assert set(d) == KEYS
    assert d['state'] in ('none', 'idle', 'widgets')
    assert d['bg'] in ('none', 'wallpaper', 'artwork')
    assert isinstance(d['widgets'], list)
    for w in d['widgets']:
        assert set(w) == {'kind', 'y', 'h'}
    # sound-fw's corner item (the sound entry point): hidden and closed until the computer sends a sound state
    assert d['corner'] == {'id': 'sound_entry', 'visible': False, 'panel': False}


def test_dbg_home_set_unknown_widget_and_close(kb):
    with pytest.raises(LinkError) as e:
        kb.link_set('dbg.home', {'widget': 'no_such_kind'})
    assert e.value.code == 4
    for bad in ({'widget': 7}, {'widget': 'stats', 'on_image': 'yes'}, {'widget': 'stats', 'entry': 'xyz'}, 'x'):
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.home', bad)
        assert e.value.code == 2, bad
    assert kb.link_set('dbg.home', {'close': True}) == {}   # nothing open: still fine
    assert_healthy(kb)


def test_dbg_home_builds_a_strip_alone_on_the_top_layer(kb):
    """SET {"widget": "stats", "entry": <a stats entry>}: that strip in a panel at 16, 132 on a full-screen frame over
    everything (Home's own layout unchanged), its values from STATS; {"close"} removes it and Home is back."""
    act(kb, None)
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    wait_dock_hidden(kb, sample=SAMPLE)
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    before, state = kb.image(), home(kb)
    assert state['state'] == 'idle'
    assert kb.link_set('dbg.home', {'widget': 'stats', 'entry': STRIP_ENTRY.hex()}) == {}
    kb.run_ms(600)
    img, t = kb.image(), theme_colors('graphite')
    assert img.getpixel((24, 140)) == t['surface'] and img.getpixel((240, 132)) == t['line']   # fill, rim
    assert img.getpixel((240, 300)) == t['bg'] and img.getpixel((240, 60)) == t['bg']          # the frame covers Home
    assert img.getpixel((COL_X[0] + 16 + 4, 132 + 18 + 4)) == t['hue-blue']                   # CPU's square
    assert value_look(img, 132, 0) == 'live'
    assert home(kb) == state
    assert kb.link_set('dbg.home', {'close': True}) == {}
    kb.run_ms(600)
    assert image_diff(before, kb.image()) == (0.0, 0.0)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------- states
def test_never_linked_is_none_with_the_time_unknown(card):
    """No computer since power-on and no TIME_SET: state none, no background, no widget; "--:--" in the large time box
    in muted, "TIME NOT SET" in place of the date, chip "NO COMPUTER" (off dot, muted). The golden, against the
    design's home-time-unknown."""
    kb = machine(card, link=False, time=False)
    d = home(kb)
    assert (d['state'], d['bg'], d['on_image'], d['widgets'], d['section'], d['media']) == \
        ('none', 'none', False, [], 'none', True)
    u = ui(kb)
    assert (kb.link_get('dbg.clock'), u['date'], u['link']) == ('--:--', 'TIME NOT SET', 'NO COMPUTER')
    assert label_font(kb, 'clock') == 'geist clock-l' and label_font(kb, 'date') == 'geistmono mono-s'
    assert label_font(kb, 'link') == 'geistmono mono-s'
    wait_dock_hidden(kb)
    img, t = kb.image(), theme_colors('graphite')
    assert t['muted'] in colours_in(img, (16, 140, 464, 276)) and t['text'] not in colours_in(img, (16, 140, 464, 276))
    assert t['off'] in colours_in(img, (16, 16, 464, 40))
    check_golden(img, 'm80fw_home_time_unknown')
    # the reference: the chip row, the dashes, TIME NOT SET; the rest is bg (no page indicator here: navigation)
    check_reference(img, 'graphite', 'home-time-unknown', [(0, 0, 480, 120), (16, 140, 464, 276), (0, 280, 480, 450)],
                    max_mean=3.0, max_frac=0.03)
    for region in ((16, 16, 464, 40), (16, 140, 464, 276), (16, 288, 464, 308)):
        check_ink_like_reference(img, 'graphite', 'home-time-unknown', region)
    assert_healthy(kb)


@pytest.mark.parametrize('theme', ['graphite', 'paper'])
def test_link_lost_for_15s_is_none(card, theme):
    """Linked with a strip, then 15 s without a frame: state none, no widget, no background, chip "NO COMPUTER", the
    large time and date (the time is still known). The golden (home-none), against the design's reference."""
    kb = machine(card)
    assert kb.link_set('dbg.theme', {'id': theme}) == {}
    act(kb, '/t/strip.cbor')
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    assert home(kb)['state'] == 'widgets'
    kb.run_ms(14_000)
    assert home(kb)['state'] == 'widgets'                 # 14 s: still linked (and that GET is the last frame)
    kb.run_ms(15_400)                                      # silence (no touch either: the dock has hidden)
    img = kb.image()
    d = home(kb)                                           # (a frame: the session is live again from here on)
    assert (d['state'], d['bg'], d['widgets'], d['on_image']) == ('none', 'none', [], False), d
    t = theme_colors(theme)
    assert t['off'] in colours_in(img, (16, 16, 464, 40)) and t['ok'] not in colours_in(img, (16, 16, 464, 40))
    assert img.getpixel((240, 140 + 4)) == t['bg'] and img.getpixel((240, 410)) == t['bg']   # no panel, no dock
    assert t['text'] in colours_in(img, (16, 140, 464, 276))                                  # the large clock
    check_golden(img, 'm80fw_home_none' + ('' if theme == 'graphite' else '_paper'))
    if theme == 'graphite':                               # (the design draws home-none in graphite only)
        check_reference(img, theme, 'home-none', [(0, 0, 480, 120), (16, 140, 464, 276), (0, 280, 480, 450)],
                        max_mean=3.0, max_frac=0.03)
        for region in ((16, 16, 464, 40), (16, 140, 464, 276), (16, 288, 464, 308)):
            check_ink_like_reference(img, theme, 'home-none', region)
    assert_healthy(kb)


def test_linked_with_the_default_section_is_idle(kb):
    """The neutral profile (no home.cbor): the defaults -- media on, no strips: idle, over the wallpaper (none
    selected: no image), the chip with the HELLO's host_name upper-cased."""
    hello(kb)
    d = home(kb)
    assert (d['state'], d['section'], d['media'], d['widgets'], d['bg'], d['on_image']) == \
        ('idle', 'none', True, [], 'wallpaper', False)
    u = ui(kb)
    assert (u['link'], u['date']) == ('STUDIO MAC', 'THURSDAY 12 NOVEMBER')
    assert kb.link_get('dbg.clock') == '10:41'
    img, t = kb.image(), theme_colors('graphite')
    assert t['ok'] in colours_in(img, (16, 16, 464, 40))
    assert t['text'] in colours_in(img, (16, 140, 464, 276))


def test_one_strip_is_the_widgets_layout(kb):
    """section_strip.json: one strip at 132-216; the compact clock (type.clock-s in 16, 16, 448 x 78), the date line
    (THU 12 NOV, 16 px, the chip; the pair centred on 240) at y 100-120; the values from STATS."""
    d = act(kb, '/t/strip.cbor')
    assert (d['state'], d['section'], d['media'], shown(d)) == ('widgets', 'present', True, [('stats', 132, 84)])
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    u = ui(kb)
    assert (u['date'], u['link'], u['strip1']) == ('THU 12 NOV', 'STUDIO MAC', '12%|25%|45' + DEG)
    assert label_font(kb, 'clock') == 'geist clock-s' and label_font(kb, 'date') == 'geistmono mono-s'
    img, t = kb.image(), theme_colors('graphite')
    clock = ink(img, (16, 16, 464, 94), t['bg'])
    assert clock and abs((clock[0] + clock[2]) / 2 - 240) <= 3 and clock[1] >= 16 and clock[3] <= 94, clock
    line = ink(img, (16, 96, 464, 124), t['bg'])           # the date line: within y 100-120, centred on 240
    assert line and line[1] >= 100 and line[3] <= 120 and abs((line[0] + line[2]) / 2 - 240) <= 3, line
    assert t['ok'] in colours_in(img, (16, 100, 464, 120))
    assert img.getpixel((240, 140)) == t['surface'] and img.getpixel((240, 132)) == t['line']
    assert img.getpixel((240, 228)) == t['bg']             # nothing under the one strip
    for k, hue in enumerate(('hue-blue', 'hue-green', 'hue-red')):
        assert img.getpixel((COL_X[k] + 16 + 4, 132 + 18 + 4)) == t[hue], k
        assert value_look(img, 132, k) == 'live'
    assert_healthy(kb)


def test_values_mute_after_3s_without_stats_and_return(kb):
    """The neutral stats layout (1000 ms): the values turn muted 3 s after the last STATS, and the next one brings
    them back; a value the sample lacks is "—" in muted."""
    act(kb, '/t/strip.cbor')
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(2500)
    assert [value_look(kb.image(), 132, k) for k in range(3)] == ['live'] * 3
    kb.run_ms(1000)
    assert [value_look(kb.image(), 132, k) for k in range(3)] == ['muted'] * 3
    kb.link_event(SYSTEM, STATS, {'cpu': 50, 'mem_used': 1, 'mem_total': 3})
    kb.run_ms(600)
    assert ui(kb)['strip1'] == '5%|33%|' + DASH
    assert [value_look(kb.image(), 132, k) for k in range(3)] == ['live', 'live', 'muted']
    assert_healthy(kb)


def test_the_stale_time_follows_the_stats_layout(card):
    """A profile with stats.cbor at 5000 ms and a strip (through the real profile component): the values stay live for
    3 x 5000 ms and turn muted after; the chip shows the profile's name."""
    kb = machine(card, link=False)
    hello(kb, STUDIO, host_name='other name')
    hold_lit(kb)
    kb.run_ms(400)
    d = home(kb)
    assert (d['section'], shown(d)) == ('present', [('stats', 132, 84)])
    assert kb.link_get('dbg.stats_layout')['interval_ms'] == 5000
    assert ui(kb)['link'] == 'STUDIO MAC'                   # the profile's name, not the HELLO's host_name
    kb.link_event(SYSTEM, STATS, SAMPLE)
    t0 = kb.ms

    def until(ms):                                         # the link kept alive by PINGs: no STATS, but no silence
        while kb.ms < t0 + ms:
            kb.run_ms(min(4000, t0 + ms - kb.ms))
            kb.link_request(CONTROL, 2, {})

    until(14_500)
    assert [value_look(kb.image(), 132, k) for k in range(3)] == ['live'] * 3
    until(16_000)                                          # (Home notes the sample at its next 250 ms refresh)
    assert home(kb)['state'] == 'widgets'
    assert [value_look(kb.image(), 132, k) for k in range(3)] == ['muted'] * 3
    assert_healthy(kb)


def test_three_strips_and_the_keyboards_12_hour_setting(kb):
    """section_three_strips.json: three strips at 132-216, 228-312, 324-408, media off; the time in the keyboard's
    format (clock.h12): 24-hour "08:41", 12-hour "8:41"; a section's h12 changes nothing."""
    d = act(kb, '/t/three.cbor')
    assert (d['media'], shown(d)) == (False, [('stats', y, 84) for y in STRIP_YS])
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    u = ui(kb)
    assert [u['strip1'], u['strip2'], u['strip3']] == ['12%|25%|45' + DEG, '31%|39%|52' + DEG, '25%|12%|31%']
    img, t = kb.image(), theme_colors('graphite')
    for y in STRIP_YS:
        assert img.getpixel((240, y + 4)) == t['surface'] and img.getpixel((240, y + 84 + 4)) == t['bg']
    time_set(kb, h=7)
    kb.run_ms(400)
    assert kb.link_get('dbg.clock') == '08:41' and not home(kb)['h12']
    assert kb.link_set('clock.h12', True) == {}
    kb.run_ms(400)
    assert kb.link_get('dbg.clock') == '8:41' and home(kb)['h12']
    act(kb, '/t/h12.cbor')                                # (an older service's h12: ignored)
    assert kb.link_get('dbg.clock') == '8:41'
    assert kb.link_set('clock.h12', False) == {}
    kb.run_ms(400)
    assert kb.link_get('dbg.clock') == '08:41'
    time_set(kb)
    kb.run_ms(400)
    assert_healthy(kb)


def test_the_time_unknown_in_both_layouts(card):
    """No TIME_SET since power-on: "--:--" in the large time box and, with a strip, in the compact one (type.clock-s);
    the compact date line is the chip alone, centred; the strip as usual."""
    kb = machine(card, time=False)
    d = home(kb)
    assert d['state'] == 'idle'
    assert (kb.link_get('dbg.clock'), ui(kb)['date'], label_font(kb, 'clock')) == ('--:--', 'TIME NOT SET',
                                                                                  'geist clock-l')
    act(kb, '/t/strip.cbor')
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    assert home(kb)['state'] == 'widgets'
    assert (kb.link_get('dbg.clock'), ui(kb)['date'], label_font(kb, 'clock')) == ('--:--', '', 'geist clock-s')
    img, t = kb.image(), theme_colors('graphite')
    assert t['muted'] in colours_in(img, (16, 16, 464, 94)) and t['text'] not in colours_in(img, (16, 16, 464, 94))
    chip = ink(img, (16, 96, 464, 124), t['bg'])
    assert chip and abs((chip[0] + chip[2]) / 2 - 240) <= 2 and chip[1] >= 100 and chip[3] <= 120, chip
    assert value_look(img, 132, 0) == 'live'
    time_set(kb)                                           # the dashes give way to the time
    kb.run_ms(400)
    assert (kb.link_get('dbg.clock'), ui(kb)['date']) == ('10:41', 'THU 12 NOV')
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------- reading
READING = [                                     # (file, dbg.home section, media, strips shown)
    ('/t/default.cbor', 'present', True, 0),
    ('/t/strip.cbor', 'present', True, 1),
    ('/t/future.cbor', 'present', True, 2),     # a timer (unregistered: no room), [npu, cpu], four keys
    ('/t/empty.cbor', 'malformed', True, 0),
    ('/t/trunc.cbor', 'malformed', True, 0),
    ('/t/array.cbor', 'malformed', True, 0),
    ('/t/novv.cbor', 'malformed', True, 0),     # v absent (its media false is not read)
    ('/t/vtext.cbor', 'malformed', True, 0),
    ('/t/v0.cbor', 'version', True, 0),
    ('/t/v2.cbor', 'version', True, 0),
    ('/t/media1.cbor', 'present', True, 0),     # media 1 -> true, h12 "yes" ignored, widgets a map -> none
    ('/t/nine.cbor', 'present', True, 3),       # 9 entries: the first 8; 7, kind 3, timer, keys a text, no keys skipped
    ('/t/big.cbor', 'unreadable', True, 0),     # 1025 bytes: TOO_LARGE
    ('/t/dir', 'unreadable', True, 0),          # an I/O error (a directory)
    ('/t/missing.cbor', 'absent', True, 0),
    (None, 'absent', True, 0),
    ('/t/three.cbor', 'present', False, 3),
]


def test_every_reading_row_through_dbg_home_act(kb):
    for path, status, media, n in READING:
        d = act(kb, path)
        assert (d['section'], d['media'], len(d['widgets'])) == (status, media, n), (path, d)
        assert d['state'] == ('widgets' if n else 'idle'), (path, d)
    act(kb, '/t/future.cbor')
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    u = ui(kb)
    assert (u['strip1'], u['strip2']) == ('|12%|', '31%|52' + DEG + '|25%')   # fixtures/section_future.json "device"
    act(kb, '/t/nine.cbor')
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    u = ui(kb)
    assert [u['strip1'], u['strip2'], u['strip3']] == ['31%|25%|', '||52' + DEG, '|39%|45' + DEG]
    for bad in ({'path': 3}, {'path': 'no/leading/slash'}, {}, 'x', {'file': '/t/strip.cbor'}):
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.home_act', bad)
        assert e.value.code == 2, bad
    assert_healthy(kb)


def test_profile_activations(card):
    """The real profile component hands Home its section on every activation: present, absent, too large (1025 bytes:
    the defaults), and neutral again; the chip names the active profile, else the HELLO's host_name."""
    kb = machine(card, link=False)
    for host_id, status, n, media in ((TRIPLE, 'present', 3, False), (PLAIN, 'absent', 0, True),
                                      (BIG, 'unreadable', 0, True), (STUDIO, 'present', 1, True),
                                      (None, 'none', 0, True)):
        hello(kb, host_id, host_name='Hello Name')
        kb.run_ms(400)
        d = home(kb)
        assert (d['section'], len(d['widgets']), d['media']) == (status, n, media), (host_id, d)
    assert ui(kb)['link'] == 'HELLO NAME'                  # the neutral profile: the HELLO's host_name
    hello(kb, PLAIN, host_name='Hello Name')
    assert ui(kb)['link'] == 'PLAIN MAC'
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------- repaint
def test_layout_changes_are_one_full_repaint_and_nothing_else(kb):
    """idle -> widgets, one -> three strips, three -> idle: each exactly one full repaint and dbg.home repaints + 1;
    the same section again (and an absent one after the default: the same widgets) repaints nothing."""
    act(kb, '/t/default.cbor')
    kb.link_event(SYSTEM, STATS, SAMPLE)
    wait_dock_hidden(kb, sample=SAMPLE)
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    for path, what in (('/t/strip.cbor', 'idle -> one strip'), ('/t/three.cbor', 'one -> three strips'),
                       ('/t/default.cbor', 'three strips -> idle')):
        r0 = home(kb)['repaints']
        with Flushes(kb) as fl:
            assert kb.link_set('dbg.home_act', {'path': path}) == {}
            kb.run_ms(600)
        assert_one_full_repaint(fl.rects, what)
        assert home(kb)['repaints'] == r0 + 1, what
    r0 = home(kb)['repaints']
    with Flushes(kb) as fl:
        for path in ('/t/default.cbor', None):
            assert kb.link_set('dbg.home_act', {'path': path}) == {}
            kb.run_ms(600)
    assert fl.rects == [] and home(kb)['repaints'] == r0
    assert_healthy(kb)


def test_a_value_change_repaints_only_its_value_box(kb):
    """12 % -> 13 % repaints the CPU value's box only (65 x 36; LVGL adds a pixel right and bottom: 66 x 37 at most, the
    design's "about 64 x 36"); a sample that changes nothing repaints nothing; three values change: three boxes."""
    act(kb, '/t/strip.cbor')
    kb.link_event(SYSTEM, STATS, SAMPLE)
    wait_dock_hidden(kb, sample=SAMPLE)
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    with Flushes(kb) as fl:
        kb.link_event(SYSTEM, STATS, SAMPLE)
        kb.run_ms(600)
    assert fl.rects == []
    with Flushes(kb) as fl:
        kb.link_event(SYSTEM, STATS, dict(SAMPLE, cpu=130))
        kb.run_ms(600)
    x0, y0, x1, y1 = value_box(132, 0)
    assert fl.rects and all(x0 <= x and y0 <= y and x + w <= x1 + 1 and y + h <= y1 + 1 for _, x, y, w, h in fl.rects)
    assert sum(w * h for _, _, _, w, h in fl.rects) <= 66 * 37, fl.rects
    with Flushes(kb) as fl:
        kb.link_event(SYSTEM, STATS, dict(SAMPLE, cpu=990, mem_used=30000, cpu_temp=-50))
        kb.run_ms(600)
    boxes = [value_box(132, k) for k in range(3)]
    for _, x, y, w, h in fl.rects:
        assert any(b[0] <= x and b[1] <= y and x + w <= b[2] + 1 and y + h <= b[3] + 1 for b in boxes), fl.rects
    assert sum(w * h for _, _, _, w, h in fl.rects) <= 3 * 66 * 37, fl.rects
    assert ui(kb)['strip1'] == '99%|92%|-5' + DEG
    assert_healthy(kb)


def test_the_minute_repaints_only_the_compact_clock_box(kb):
    """With widgets, the minute repaints the whole 448 x 78 time box once (LVGL: 449 x 79) and nothing else."""
    act(kb, '/t/strip.cbor')
    wait_dock_hidden(kb)
    kb.run_ms(3500)                                        # (the values stale before: they change no more)
    time_set(kb, s=58)
    kb.run_ms(300)
    assert kb.link_get('dbg.clock') == '10:41'
    with Flushes(kb) as fl:
        kb.run_ms(2500)
    assert kb.link_get('dbg.clock') == '10:42'
    rects = [r[1:] for r in fl.rects]
    assert rects and all(16 <= x and 16 <= y and x + w <= 465 and y + h <= 95 for x, y, w, h in rects), rects
    assert sum(w * h for x, y, w, h in rects) == 449 * 79, rects
    time_set(kb)
    kb.run_ms(400)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------- goldens
@pytest.mark.parametrize('theme', ['graphite', 'paper'])
def test_golden_three_strips_and_the_token_audit(kb, theme):
    """Three strips (no reference draws them: the strip's anatomy is held against home-noart in
    test_m80fw_home_widgets.py), and the theme seam's audit: every filled area of Home is one of the theme's tokens."""
    assert kb.link_set('dbg.theme', {'id': theme}) == {}
    act(kb, '/t/three.cbor')
    wait_dock_hidden(kb, sample=SAMPLE)
    time_set(kb)                                           # 10:41, whatever ran before
    kb.link_event(SYSTEM, STATS, SAMPLE)
    kb.run_ms(600)
    img = kb.image()
    check_golden(img, 'm80fw_home_strips' + ('' if theme == 'graphite' else '_paper'))
    check_all_filled_areas_are_tokens(img, theme, 'home')
    for k in range(3):
        assert value_look(img, 132, k, theme) == 'live'
    assert kb.link_set('dbg.theme', {'id': 'graphite'}) == {}
    kb.run_ms(600)


def test_every_builtin_theme_passes_the_token_audit(kb):
    for theme in ('slate', 'midnight', 'ember'):
        assert kb.link_set('dbg.theme', {'id': theme}) == {}
        act(kb, '/t/strip.cbor')
        kb.link_event(SYSTEM, STATS, SAMPLE)
        kb.run_ms(600)
        check_all_filled_areas_are_tokens(kb.image(), theme, 'home')
    assert kb.link_set('dbg.theme', {'id': 'graphite'}) == {}
    kb.run_ms(600)
    assert_healthy(kb)
