"""The Stats screen on the custom firmware in the emulator (design/screens/keyboard/stats.md; components stat.md,
chip.md, bar.md, hue-square.md, empty-state.md; docs/contracts/gaps1/README.md "Rows 10 and 11" and "Stat ids"),
with the real profile component on an SD image (test_m80fw_stats.py's computers) and the test acting as the service:

* the reference states as goldens, every one also held against design/reference/png/keyboard/<theme>/<state>.png in
  the parts that state shares with the reference: `stats` in all five themes (tinted cards, glyph rows, solid bars),
  `stats-more` (CPU TEMP, GPU MEMORY, GPU TEMP, MEMORY) in graphite and paper, `stats-absent` (the GPU not reported;
  network stale), the example section's order, fewer than four stats, no computer;
* the new cards' absent look ("—", no unit, track only, "NOT AVAILABLE"), parts of notes, stale after 3 x the
  layout's interval (at least 3 s) with the warn dot and "NO DATA <n> S", and back to live with the next sample;
* the no-computer state after 15 s of silence (chip "NO COMPUTER", the empty state replaces the positions);
* the repaint budget: a value change repaints its value line only, a bar step its segments only, a theme one full
  repaint; dbg.ui keeps the STATS texts it always published (the link and cross-stack suites read them).

M80_UPDATE_GOLDEN=1 retakes the goldens (tests/m80fw_util.py check_golden). Where a golden differs from its reference on
purpose, the comparison leaves that part out and says why (REF_NOTES)."""
import os
import numpy as np
import pytest
from PIL import Image
from m80fw_util import ROOT, FW, requires_fw, Mass80, hold_lit, assert_healthy, check_golden, image_diff, SYSTEM, STATS
from test_m80fw_files import make_sd, discard_sd
from test_m80fw_theme_seam import Flushes, full_passes, assert_one_full_repaint
from test_m80fw_stats import card_files, hello, subscribes, answer, screen, show, STUDIO, MORE, FEW

pytestmark = requires_fw

REF = os.path.join(ROOT, 'design', 'reference', 'png', 'keyboard')
DASH = '—'
# the reference's sample (design/reference/keyboard/screens.js STAT): CPU 12 % at 3.20 GHz and 45 °C, GPU 31 % without
# its temperature, memory 7.9 of 32 GB, network 1.0 KB/s up and 1.0 MB/s down
LIVE = {'cpu': 120, 'cpu_mhz': 3200, 'cpu_temp': 450, 'gpu': 310, 'mem_used': 8090, 'mem_total': 32768,
        'net_up': 1024, 'net_down': 1048576}
# stats-more: CPU TEMP 45 °C, GPU MEMORY 3.1 of 8 GB, GPU TEMP 52 °C, MEMORY 7.9 of 32 GB
MORE_SAMPLE = dict(LIVE, gpu_temp=520, gpu_mem_used=3174, gpu_mem_total=8192)
ABSENT = {k: v for k, v in LIVE.items() if k != 'gpu'}                 # stats-absent: the GPU not reported
# Rows of the reference frames (tinted cards 48 + 104 k, 96 high; glyph rows 48 + 102 k, 102 high) and the header.
HEADER = (0, 0, 480, 44)
# The network card's second block starts at screen x 240 in our frames (stat.md: "the second starts at screen x 240 in
# both forms, so a change in the first value never moves the second"); the reference renders it right after the first
# block (kb.css .stat-v .nv + .nv, 32 px after it: x 233 in graphite, 217 in paper). Compared up to x 230.
REF_NOTES = {'network': 'second network block at x 240 (stat.md), not after the first block (reference CSS)'}


def card_box(k, tinted=True):
    y = 48 + k * (104 if tinted else 102)
    return (16, y, 464, y + (96 if tinted else 102))


def ref_image(theme, state):
    return Image.open(os.path.join(REF, theme, state + '.png')).convert('RGB')


def crop_diff(a, b, box):
    return image_diff(a.crop(box), b.crop(box))


def check_reference(img, theme, state, boxes, max_mean, max_frac):
    """The frame matches the reference in each box (mean difference per channel, fraction of pixels off by more than
    24): the browser's fractional advances and anti-aliasing against LVGL's whole-pixel bitmap fonts leave a little."""
    ref = ref_image(theme, state)
    bad = []
    for box in boxes:
        mean, frac = crop_diff(img, ref, box)
        if mean > max_mean or frac > max_frac:
            bad.append((box, round(mean, 2), round(frac, 4)))
    assert not bad, f'{theme}/{state}: differs from the reference in (box, mean, frac) {bad}'


def wait_dock_hidden(kb, sample=None, timeout_ms=15_000):
    """The dock hides 10 s after the last touch (the reference frames show none); samples keep coming meanwhile."""
    end = kb.ms + timeout_ms
    while not kb.link_get('dbg.power')['chrome_hidden']:
        assert kb.ms < end, 'the dock did not hide'
        if sample is not None:
            kb.link_event(SYSTEM, STATS, sample)
        kb.run_ms(500)


def live_scene(kb, theme, host_id, sample):
    """A computer linked with this profile, its sample just arrived, theme applied, Stats shown without the dock."""
    hello(kb, host_id)
    for f in subscribes(kb, 400):
        answer(kb, f)
    assert kb.link_set('dbg.theme', {'id': theme}) == {}
    show(kb, 'stats')
    wait_dock_hidden(kb, sample)
    kb.link_event(SYSTEM, STATS, sample)
    kb.run_ms(600)
    s = screen(kb)
    assert s['state'] == 'rows' and all(c['look'] in ('live', 'absent') for c in s['cards']), s
    return kb.image()


@pytest.fixture(scope='module')
def kb(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('stats-screen-sd')), card_files())
    kb = None
    try:
        kb = Mass80(FW, sdcard=img).boot()
        hello(kb)
        hold_lit(kb)
        kb.run_ms(500)
        yield kb
    finally:
        discard_sd(kb, img)


# ------------------------------------------------------------------------------------------------ goldens: live
@pytest.mark.parametrize('theme', ['graphite', 'slate', 'midnight', 'ember', 'paper'])
def test_golden_live(kb, theme):
    """`stats`: CPU, GPU active, memory, network -- the neutral profile's (and the default) choice."""
    img = live_scene(kb, theme, None, LIVE)
    s = screen(kb)
    assert s['chip'] == 'STUDIO MAC' and s['tile'] == ('glyph' if theme in ('slate', 'paper') else 'tinted')
    c = {x['id']: x for x in s['cards']}
    assert (c['cpu']['value'], c['cpu']['unit'], c['cpu']['note'], c['cpu']['lit']) == ('12', '%', '3.20 GHZ · 45°C', 3)
    assert (c['gpu']['value'], c['gpu']['note'], c['gpu']['lit']) == ('31', 'TEMP ' + DASH, 7)
    assert (c['mem']['value'], c['mem']['unit'], c['mem']['note'], c['mem']['lit']) == ('7.9', 'GB', 'OF 32 GB', 6)
    assert (c['net']['up'], c['net']['down'], c['net']['note']) == (['1.0', 'KB/s'], ['1.0', 'MB/s'], '')
    check_golden(img, f'm80fw_stats_live_{theme}')
    tinted = s['tile'] == 'tinted'
    rows = [HEADER] + [card_box(k, tinted) for k in range(3)] + [(16, card_box(3, tinted)[1], 230, 456)]
    check_reference(img, theme, 'stats', rows, max_mean=5.0, max_frac=0.06)
    assert_healthy(kb)


def test_golden_more(kb):
    """`stats-more`: another choice of four, in the computer's order (graphite cards, paper rows)."""
    for theme in ('graphite', 'paper'):
        img = live_scene(kb, theme, MORE, MORE_SAMPLE)
        c = screen(kb)['cards']
        assert [x['label'] for x in c] == ['CPU TEMP', 'GPU MEMORY', 'GPU TEMP', 'MEMORY']
        assert [(x['value'], x['unit'], x['note'], x['lit']) for x in c] == [
            ('45', '°C', '', 11), ('3.1', 'GB', 'OF 8 GB', 9), ('52', '°C', '', 12), ('7.9', 'GB', 'OF 32 GB', 6)]
        check_golden(img, f'm80fw_stats_more_{theme}')
        tinted = theme == 'graphite'
        check_reference(img, theme, 'stats-more', [HEADER] + [card_box(k, tinted) for k in range(4)],
                        max_mean=5.0, max_frac=0.06)
    assert_healthy(kb)


def test_golden_absent(kb):
    """`stats-absent`, its GPU card: the GPU not reported -- "—" in muted, no unit, the track only, NOT AVAILABLE; the
    label, hue and position stay (graphite and slate)."""
    for theme in ('graphite', 'slate'):
        img = live_scene(kb, theme, None, ABSENT)
        gpu = screen(kb)['cards'][1]
        assert (gpu['look'], gpu['value'], gpu['unit'], gpu['note'], gpu['lit'], gpu['fill']) == \
            ('absent', DASH, '', 'NOT AVAILABLE', 0, 0)
        check_golden(img, f'm80fw_stats_absent_{theme}')
        tinted = theme == 'graphite'
        check_reference(img, theme, 'stats-absent', [HEADER] + [card_box(k, tinted) for k in range(3)],
                        max_mean=5.0, max_frac=0.06)
    assert_healthy(kb)


def test_golden_stale(kb):
    """`stats-absent`, its network card: 12 s without an update -- the last values and the arrows in muted, the warn dot
    and "NO DATA 12 S"; the bars keep their lit count in muted. (One sample stales them all: the reference's CPU and
    memory cards, live beside the stale network, are not compared.)"""
    live_scene(kb, 'graphite', None, ABSENT)
    kb.link_event(SYSTEM, STATS, ABSENT)
    kb.run_ms(12_700)                                       # (the screen notices a sample on its 250 ms refresh)
    img = kb.image()
    s = screen(kb)
    assert all(c['look'] in ('stale', 'absent') for c in s['cards'])
    net = s['cards'][3]
    assert (net['look'], net['note'], net['warn'], net['up']) == ('stale', 'NO DATA 12 S', True, ['1.0', 'KB/s'])
    cpu = s['cards'][0]
    assert (cpu['look'], cpu['value'], cpu['lit'], cpu['note']) == ('stale', '12', 3, 'NO DATA 12 S')
    assert kb.link_get('dbg.ui')['stats_status'] == 'No data for 12 s'
    check_golden(img, 'm80fw_stats_stale_graphite')
    check_reference(img, 'graphite', 'stats-absent', [HEADER, card_box(1), (16, 360, 230, 456)],
                    max_mean=5.0, max_frac=0.06)
    kb.link_event(SYSTEM, STATS, LIVE)                      # the next sample: live again
    kb.run_ms(600)
    assert all(c['look'] == 'live' for c in screen(kb)['cards'])
    assert kb.link_get('dbg.ui')['stats_status'] == 'Live from host'
    assert_healthy(kb)


def test_golden_example_and_fewer(kb):
    """The example section (memory, CPU, network, GPU temperature) and a choice of two (network, CPU): the positions
    after the chosen ones are empty -- no card, no hairline."""
    img = live_scene(kb, 'graphite', STUDIO, MORE_SAMPLE)
    assert [c['id'] for c in screen(kb)['cards']] == ['mem', 'cpu', 'net', 'gpu_temp']
    check_golden(img, 'm80fw_stats_example_graphite')
    for theme in ('graphite', 'paper'):
        img = live_scene(kb, theme, FEW, LIVE)
        assert [c['id'] for c in screen(kb)['cards']] == ['net', 'cpu']
        check_golden(img, f'm80fw_stats_few_{theme}')
        bg = img.getpixel((5, 5))
        a = np.asarray(img.convert('RGB'))
        assert (a[262:470, :] == bg).all(), 'positions 3 and 4 are empty'     # (the dock is hidden)
    assert_healthy(kb)


def test_golden_no_computer(kb):
    """15 s without a frame: the chip reads NO COMPUTER (off dot) and the empty state replaces the positions
    (empty-state.md, Stats: monitor, "No computer connected", "STATS COME FROM THE COMPUTER"); a frame brings the rows
    back. Graphite and paper."""
    for theme in ('graphite', 'paper'):
        live_scene(kb, theme, None, LIVE)
        kb.run_ms(16_000)                                   # silence
        img = kb.image()
        check_golden(img, f'm80fw_stats_none_{theme}')
        s = screen(kb)                                      # (a frame: the session is live again from here)
        assert (s['state'], s['linked'], s['chip']) == ('empty', False, 'NO COMPUTER')
        kb.run_ms(600)
        s = screen(kb)
        assert (s['state'], s['linked'], s['chip']) == ('rows', True, 'STUDIO MAC')
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ states
def test_new_cards_absent_and_partial_notes(kb):
    """CPU TEMP, GPU MEMORY and GPU TEMP on a computer without the sensors or the GPU: the absent look; CPU without its
    clock reads "— · 45°C"; memory without its total "OF — GB" and the track only; one network value missing."""
    live_scene(kb, 'graphite', MORE, {'mem_used': 8090, 'cpu': 50})
    c = screen(kb)['cards']
    for x in c[:3]:
        assert (x['look'], x['value'], x['unit'], x['note'], x['lit']) == ('absent', DASH, '', 'NOT AVAILABLE', 0), x
    assert (c[3]['look'], c[3]['value'], c[3]['note'], c[3]['lit']) == ('live', '7.9', f'OF {DASH} GB', 0)
    hello(kb, None)
    kb.link_event(SYSTEM, STATS, {'cpu': 50, 'cpu_temp': 450, 'net_down': 2048, 'mem_used': 1024, 'mem_total': 2048})
    kb.run_ms(600)
    c = screen(kb)['cards']
    assert (c[0]['value'], c[0]['note']) == ('5', f'{DASH} · 45°C')
    assert (c[3]['look'], c[3]['up'], c[3]['down'], c[3]['note']) == ('live', [DASH, ''], ['2.0', 'KB/s'], '')
    kb.link_event(SYSTEM, STATS, {'cpu': 50})
    kb.run_ms(600)
    assert (screen(kb)['cards'][3]['look'], screen(kb)['cards'][3]['note']) == ('absent', 'NOT AVAILABLE')
    assert_healthy(kb)


def test_stale_threshold_is_three_intervals(kb):
    """Stale after 3 x the layout's interval_ms, never less than 3 s: 3 s at 1 s (neutral), 6 s at 2 s (example)."""
    for host_id, threshold in ((None, 3000), (STUDIO, 6000)):
        hello(kb, host_id)
        kb.run_ms(600)
        kb.link_event(SYSTEM, STATS, MORE_SAMPLE)          # (every stat reported: none absent)
        kb.run_ms(threshold - 400)
        assert {c['look'] for c in screen(kb)['cards']} == {'live'}, threshold
        kb.run_ms(800)
        assert {c['look'] for c in screen(kb)['cards']} == {'stale'}, threshold
        assert screen(kb)['cards'][0]['note'] == f'NO DATA {threshold // 1000} S'
    assert_healthy(kb)


def test_repaint_budget(kb):
    """A value change repaints that value's label only -- its box and LVGL's extra draw area of a quarter line around a
    label (lv_label.c, LV_EVENT_REFR_EXT_DRAW_SIZE): 73 x 67 = 4,891 px, inside stats.md's budget of about 5,720 for
    one value; a bar step only its segments; a sample that changes nothing repaints nothing (graphite, neutral)."""
    live_scene(kb, 'graphite', None, LIVE)
    with Flushes(kb) as fl:
        kb.link_event(SYSTEM, STATS, LIVE)
        kb.run_ms(600)
    assert fl.rects == [], fl.rects
    with Flushes(kb) as fl:                                 # 12 % -> 13 %: the digits only (3 segments either way)
        kb.link_event(SYSTEM, STATS, dict(LIVE, cpu=130))
        kb.run_ms(600)
    ext = 44 // 4                                           # num-l: line 44
    assert fl.rects and all(32 - ext <= x and 80 - ext <= y and x + w <= 140 and y + h <= 125 + ext
                            for _, x, y, w, h in fl.rects), fl.rects
    assert sum(w * h for _, _, _, w, h in fl.rects) <= 5720, fl.rects
    with Flushes(kb) as fl:                                 # 13 % -> 50 %: digits and segments 3..11 of the CPU bar
        kb.link_event(SYSTEM, STATS, dict(LIVE, cpu=500))
        kb.run_ms(600)
    bar = [r for r in fl.rects if r[2] >= 124]
    assert bar and all(x >= 32 + 52 and x + w <= 32 + 210 and y >= 124 and y + h <= 133 for _, x, y, w, h in bar), bar
    assert sum(w * h for _, _, _, w, h in fl.rects) < 448 * 96 // 4
    assert screen(kb)['cards'][0]['lit'] == 12
    # the texts dbg.ui always published (tests/test_m80fw_link.py, tests/crossstack/test_stats.py)
    ui = kb.link_get('dbg.ui')
    assert (ui['cpu'], ui['mem'], ui['net_up'], ui['stats_status']) == ('50.0%', '7.9 / 32.0 GB', '1.0 KB/s',
                                                                         'Live from host')
    assert_healthy(kb)


def test_theme_change_on_stats_is_one_full_repaint(kb):
    """Graphite cards to slate rows (another tile-style, solid bars, round radius) while Stats is shown: one full
    repaint, nothing else; and back."""
    live_scene(kb, 'graphite', None, LIVE)
    for theme, tile in (('slate', 'glyph'), ('graphite', 'tinted')):
        kb.link_event(SYSTEM, STATS, LIVE)
        kb.run_ms(400)
        with Flushes(kb) as fl:
            assert kb.link_set('dbg.theme', {'id': theme}) == {}
            kb.run_ms(600)
        assert_one_full_repaint(fl.rects, f'apply {theme} on Stats')
        assert screen(kb)['tile'] == tile
    assert_healthy(kb)
