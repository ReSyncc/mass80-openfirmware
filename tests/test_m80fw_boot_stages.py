"""The start-up screen with slow, stuck and crashing stages (design/screens/keyboard/boot.md "States", "Repaint budget"):
the test profile (firmware/build.sh test = the hw profile + CONFIG_M80_SAFEMODE_DEBUG, which brings
CONFIG_M80_BOOT_DEBUG) delays a chosen stage on request -- a record in RTC memory, written before the boot and taken
by it (components/boot/boot_esp.c boot_dbg) -- and the safe-mode hooks crash or hang one (Mass80.inject).

The ring follows the real stages while one is slow; the waiting segment pulses every motion.boot-pulse; a stage names
itself after motion.boot-stage-hint; past motion.boot-long the long-wait look, with no accent pixel anywhere and one
muted segment travelling clockwise every motion.boot-travel, ends when the stage completes after all; what is
repainted while waiting stays within the design's budget; a hung stage still ends in the task watchdog's counted
reset, and crashes in a stage still lead to safe mode -- which never shows the start-up screen.

Skipped when firmware/build-test/m80fw.bin is not built (this image must never be flashed).
"""
import os, re, struct, sys
import pytest

sys.path.insert(0, os.path.dirname(__file__))
from m80fw_util import ROOT, Mass80, hello, assert_healthy, check_golden  # noqa: E402
from test_m80fw_boot_screen import (Watch, STAGES, NAMES, FILL, PARTS, PULSE_MS, HINT_MS, LONG_MS, TRAVEL_MS,  # noqa
                                    SLACK_MS, BOOT_TAG, SEG_XY, ring, lit, ink, is_start_up_screen, check_look,
                                    no_accent, matches_reference, stage_times, log_ms, store_theme, cut_frame, is_rect,
                                    text_colour)

TEST_FW = os.path.join(ROOT, 'firmware', 'build-test', 'm80fw.bin')
pytestmark = pytest.mark.skipif(not os.path.exists(TEST_FW),
                                reason='firmware/build-test/m80fw.bin not built (firmware/build.sh test)')
BOOT_DBG_MAGIC = 0x47444254
# boot.md "Repaint budget", each area with LVGL's extra column and row (is_rect)
SEGMENT_PX, LINE_PX = 33 * 33, 449 * 21
LONG_SWITCH_PX = 23_104 + 2_640 + 25_088 + 4 * 480             # ring box + wordmark run + the lines y 404 to 460


def slow(kb, **delays_ms):
    """Make stages slow on the next boot: {stage id: extra ms} (components/boot/boot_esp.c, test builds)."""
    d = [0] * 8
    for k, v in delays_ms.items(): d[STAGES.index(k)] = v
    kb.m.write(kb.m.sym_by_name['boot_dbg'], struct.pack('<9I', BOOT_DBG_MAGIC, *d))
    return kb


def machine(theme=None, **delays_ms):
    kb = Mass80(TEST_FW, faults='firmware')
    if theme: store_theme(kb, theme)
    slow(kb, **delays_ms)
    return kb, Watch(kb)


def ui_free(st):
    """When the LVGL task can draw again after the stages: ui_init (the 'screens' stage) holds it, about 200 ms at
    0.3.0 and more with every screen added, so the tests take the moment from the log instead of a constant."""
    return st[('screens', 'done')] + 20


def segment_rect(i):
    x, y = SEG_XY[i]
    return (x, y, 32, 32)


def area(rects): return sum(w * h for _, _, _, w, h in rects)


def frames_between(w, t0, t1, boot=0):
    """The lit frames that appeared in [t0, t1) (a frame is recorded when it differs from the one before)."""
    return [(ms, img) for ms, d, img in w.frames_of(boot) if d and t0 <= ms < t1]


def samples(w, t0, t1, step=100, boot=0):
    """(t, frame on the panel at t) every `step` ms in [t0, t1)."""
    return [(t, w.visible(t, boot)) for t in range(int(t0), int(t1), step)]


# ------------------------------------------------------------------------------------------------ a slow stage
@pytest.fixture(scope='module')
def slow_storage():
    """Storage (the SD card) 4.5 s slower than it is: the screen while the card is being read."""
    kb, w = machine(storage=4500)
    kb.wait_log(r'boot: cut to Home at', timeout_ms=30_000)
    kb.run_ms(200)
    return kb, w


def test_ring_waits_on_the_slow_stage(slow_storage):
    """While storage runs: the display stage lit (2 of 12), segment 3 waiting; nothing ahead of the real stages; the
    ring moves on only when storage completes."""
    kb, w = slow_storage
    st = stage_times(kb)
    t0, t1 = st[('storage', 'started')], st[('storage', 'done')]
    assert 4500 <= t1 - t0 <= 4500 + 200
    for t, img in samples(w, t0 + SLACK_MS, t1):
        assert lit(img) == 2, t
        assert ring(img)[3:] == ['track'] * 9
    assert lit(w.visible(ui_free(st) + SLACK_MS)) >= 5


def test_waiting_segment_pulses_every_500_ms(slow_storage):
    """The waiting segment alternates off / unlit every motion.boot-pulse, a step change, starting in off when it
    became the waiting segment; it is the only thing that changes until the stage line."""
    kb, w = slow_storage
    st = stage_times(kb)
    t0 = st[('storage', 'started')]                              # = the display stage's end: segment 3 starts waiting
    seen = [(ms, ring(img)[2]) for ms, img in frames_between(w, t0, t0 + HINT_MS - 100) if lit(img) == 2]
    assert seen[0][1] == 'off' and seen[0][0] - t0 <= SLACK_MS     # waiting from the moment display completed
    changes = [seen[0]] + [(ms, c) for (ms, c), (_, p) in zip(seen[1:], seen) if c != p]
    assert len(changes) >= 5
    for (ms, c) in changes:
        n = round((ms - t0) / PULSE_MS)
        assert c == ('track' if n % 2 else 'off')
        assert 0 <= ms - (t0 + n * PULSE_MS) <= SLACK_MS, (ms, n)
    assert [round((ms - t0) / PULSE_MS) for ms, _ in changes] == list(range(len(changes)))   # every step, no more


def test_stage_names_itself_after_3_s(slow_storage):
    """"READING THE CARD" on the stage line from motion.boot-stage-hint into the stage, not before; it goes when the
    stage completes. The frame then is the design's boot-slow (two lit, segment 3 waiting in off)."""
    kb, w = slow_storage
    st = stage_times(kb)
    t0, t1 = st[('storage', 'started')], st[('storage', 'done')]
    for t, img in samples(w, t0 + SLACK_MS, t1, 50):
        has_line = ink(img, PARTS['line']) is not None
        if t < t0 + HINT_MS: assert not has_line, t
        if t >= t0 + HINT_MS + SLACK_MS: assert has_line, t
    first = next(img for ms, img in frames_between(w, t0, t1) if ink(img, PARTS['line']))
    check_look(first, 'graphite', {'lit': 2, 'waiting': 2, 'line': True})
    check_golden(first, 'boot_slow')
    matches_reference(first, 'boot-slow')
    assert ink(w.visible(ui_free(st) + SLACK_MS), PARTS['line']) is None   # gone with the stage (once ui_init lets
    # the LVGL task draw: 200 ms after the stage, give or take a FreeRTOS tick -- SLACK_MS)


def test_repaints_while_waiting_stay_within_the_budget(slow_storage):
    """From the first frame of the stage to its end only the waiting segment (1,024 px every 500 ms) and the stage line
    appearing (448 x 20 px, once) are flushed; the stage completing lights its segments (1,024 px each) and takes the
    line away again (448 x 20)."""
    kb, w = slow_storage
    st = stage_times(kb)
    t0, t1 = st[('storage', 'started')], st[('storage', 'done')]
    rects = w.flushes_of(0, t0 + SLACK_MS + 30, t1)
    seg3 = SEG_XY[2] + (32, 32)
    line = (16, 404, 448, 20)
    assert all(is_rect(r, *seg3) or is_rect(r, *line) for r in rects), sorted({r[1:] for r in rects})
    assert sum(1 for r in rects if is_rect(r, *line)) == 1
    pulses = sum(1 for r in rects if is_rect(r, *seg3))
    assert (t1 - t0 - SLACK_MS) // PULSE_MS - 1 <= pulses <= (t1 - t0) // PULSE_MS + 1
    # per 500 ms: never more than one segment, except the 500 ms in which the line appears
    for k in range(int((t1 - t0) // PULSE_MS)):
        a = area(w.flushes_of(0, t0 + SLACK_MS + 30 + k * PULSE_MS, t0 + SLACK_MS + 30 + (k + 1) * PULSE_MS))
        assert a <= SEGMENT_PX + LINE_PX
    # the stage completing (and the quick ones after it): segments and the line going, nothing else
    end = w.flushes_of(0, t1, ui_free(st) + SLACK_MS)
    assert end and all(any(is_rect(r, x, y, 32, 32) for x, y in SEG_XY) or is_rect(r, *line) for r in end), end
    assert area(end) <= 12 * SEGMENT_PX + LINE_PX


# ------------------------------------------------------------------------------------------------ the long wait
@pytest.fixture(scope='module')
def long_wait():
    """The profile stage 34 s slow: past motion.boot-long for some 14 s (the travelling segment all the way round),
    then completing after all."""
    kb, w = machine(profile=34_000)
    kb.wait_log(r'boot: cut to Home at', timeout_ms=60_000, wall=900)
    kb.run_ms(200)
    return kb, w


def test_long_wait_look(long_wait):
    """From motion.boot-long after the backlight: no accent pixel anywhere, the wordmark in off, one muted segment
    travelling clockwise one position every motion.boot-travel from where the waiting segment was, "STILL STARTING:
    LOADING PROFILE" and the safe-mode hint; no version."""
    kb, w = long_wait
    t_lit, _ = w.lit_at()
    st = stage_times(kb)
    t_done = st[('profile', 'done')]
    enter = t_lit + LONG_MS
    for t, img in samples(w, enter - 2900, enter):
        assert lit(img) == 7 and ink(img, PARTS['line']) is not None, t   # "LOADING PROFILE" by then
    # one second after another, once the step is drawn (SLACK_MS): the look, and where the travelling segment is
    during = [(k, w.visible(enter + k * TRAVEL_MS + SLACK_MS)) for k in range(int((t_done - enter) // TRAVEL_MS))]
    assert len(during) >= 12
    for k, img in during:
        r = ring(img)
        assert r.count('muted') == 1 and r.count('track') == 11, (k, r)
        assert r.index('muted') == (7 + k) % 12, (k, r)          # clockwise from where the waiting segment was
        assert no_accent(img), k
        check_look(img, 'graphite', {'lit': 0, 'travel': (7 + k) % 12, 'line': True, 'line2': True,
                                     'version': False, 'wordmark': 'off'})
    # each step is on the panel within SLACK_MS of its second, one position at a time
    changes = [(ms, ring(img).index('muted')) for ms, img in frames_between(w, enter, t_done)
               if ring(img).count('muted') == 1]
    for ms, pos in changes:
        k = int((ms - enter) // TRAVEL_MS)
        assert pos == (7 + k) % 12 and ms - (enter + k * TRAVEL_MS) <= SLACK_MS, (ms, pos)
    assert len({pos for _, pos in changes}) == 12                              # all the way round
    ref = next(img for _, img in during if ring(img).index('muted') == 8)
    check_golden(ref, 'boot_long')
    matches_reference(ref, 'boot-long')
    assert kb.reset_count == 0                                                 # slow is not hung: no watchdog


def test_long_wait_ends_when_the_stage_completes(long_wait):
    """The profile stage completes after all: the ring back to its progress look with the real lit count, the wordmark
    to text, the version back; start-up continues to Home."""
    kb, w = long_wait
    st = stage_times(kb)
    t_done = st[('profile', 'done')]
    img = w.visible(ui_free(st) + SLACK_MS)                                  # (after ui_init, which holds LVGL)
    assert lit(img) >= 10 and 'muted' not in ring(img)
    assert text_colour(img, PARTS['wordmark'], 'graphite') == 'text'
    assert ink(img, PARTS['version']) is not None and ink(img, PARTS['line2']) is None
    t_cut, _ = cut_frame(w)
    assert t_cut is not None
    hello(kb)
    assert kb.link_get('dbg.boot')['look'] == 'home'
    assert_healthy(kb)


def test_long_wait_repaint_budget(long_wait):
    """The switch into the long-wait look and back stays within the ring box, the wordmark run and the lines (about
    50,832 px), each travelling step is the old and the new segment (2,048 px), nothing else in between."""
    kb, w = long_wait
    t_lit, _ = w.lit_at()
    st = stage_times(kb)
    enter, t_done = t_lit + LONG_MS, st[('profile', 'done')]
    switch = w.flushes_of(0, enter - 5, enter + SLACK_MS)
    assert 0 < area(switch) <= LONG_SWITCH_PX, area(switch)
    steady = w.flushes_of(0, enter + SLACK_MS, t_done)
    for r in steady:
        assert any(is_rect(r, x, y, 32, 32) for x, y in SEG_XY), r
    for k in range(int((t_done - enter) // TRAVEL_MS) - 1):
        t = enter + SLACK_MS + k * TRAVEL_MS
        assert area(w.flushes_of(0, t, t + TRAVEL_MS)) <= 2 * SEGMENT_PX
    back = w.flushes_of(0, t_done, ui_free(st) + SLACK_MS)
    assert 0 < area(back) <= LONG_SWITCH_PX + 3 * SEGMENT_PX


# ------------------------------------------------------------------------------------------------ other stages
@pytest.mark.parametrize('stage', ['settings', 'profile', 'screens'])
def test_each_stage_names_itself(stage):
    """Every built-in stage, made slow, shows its own name with the segments of the stages before it lit."""
    kb, w = machine(**{stage: 3600})
    kb.wait_log(r'boot: cut to Home at', timeout_ms=30_000)
    st = stage_times(kb)
    t0, t1 = st[(stage, 'started')], st[(stage, 'done')]
    k = STAGES.index(stage)
    named = [img for t, img in samples(w, t0 + HINT_MS + SLACK_MS, t1)]
    assert len(named) >= 4
    for img in named:
        assert lit(img) == FILL[k]
        assert ink(img, PARTS['line']) is not None
    lines = {ink(img, PARTS['line'])[2] - ink(img, PARTS['line'])[0] for img in named}
    assert len(lines) == 1 and 8 * len(NAMES[stage]) <= lines.pop() <= 10 * len(NAMES[stage])
    check_golden(named[0], f'boot_slow_{stage}')


@pytest.mark.parametrize('theme_id', ['graphite', 'slate', 'paper'])
def test_progress_matches_the_design(theme_id):
    """The settings stage held up: five lit and segment 6 waiting -- the design's boot-progress, in each theme it was
    drawn in."""
    kb, w = machine(theme=theme_id, settings=1200)
    kb.wait_log(r'boot: cut to Home at', timeout_ms=30_000)
    st = stage_times(kb)
    t0 = st[('settings', 'started')]
    img = w.visible(t0 + 200)                                                 # (in the pulse's off half)
    check_look(img, theme_id, {'lit': 5, 'waiting': 5})
    check_golden(img, f'boot_progress_{theme_id}')
    matches_reference(img, 'boot-progress', theme_id)


# ------------------------------------------------------------------------------------------------ stuck, crashing
def test_a_hung_stage_still_ends_in_the_counted_watchdog_reset():
    """A stage that hangs (the SD mount spinning, test hook): the start-up screen keeps showing the stage and names it
    after 3 s, the task watchdog resets the chip about 5 s in, that reset counts as a failed start, and the next start
    shows the start-up screen again and reaches Home."""
    kb = Mass80(TEST_FW, faults='firmware').inject('sd_mount', 'hang', count=1)
    w = Watch(kb)
    kb.wait_log(r'debug hook: hang at stage 2', timeout_ms=30_000)
    t = kb.ms
    kb.wait_reset(timeout_ms=15_000)
    n = len(kb.lines)
    assert 4500 <= kb.ms - t <= 6500
    assert any('task_wdt: Task watchdog got triggered' in l for l in kb.lines)
    hung = samples(w, t + HINT_MS + SLACK_MS, t + 4500)
    assert hung and all(lit(img) == 2 and ink(img, PARTS['line']) is not None for _, img in hung)
    from test_m80fw_safemode import decision
    d = decision(kb, after=n)
    assert (d['reset'], d['failed'], d['reason']) == ('task_wdt', 1, 'none')   # seen, and counted
    kb.wait_log(r'boot: cut to Home at', timeout_ms=30_000)
    t1, fb = w.lit_at(1)
    check_look(fb, 'graphite', {'lit': 0, 'waiting': 0})


def test_crashes_in_a_stage_lead_to_safe_mode_which_never_shows_it():
    """Three crashes during the storage stage, each after the start-up screen was up: the fourth start is safe mode,
    decided before anything is drawn -- no start-up screen in it."""
    kb = Mass80(TEST_FW, faults='firmware').inject('sd_mount', 'abort', count=3)
    w = Watch(kb)
    kb.wait_log(r'safemode: safe mode screen up', timeout_ms=60_000)
    kb.run_ms(800)
    assert kb.reset_count == 3
    for b in range(3):
        t, fb = w.lit_at(b)
        assert fb is not None and is_start_up_screen(fb), b
    assert w.lit_at(3) == (None, None) or not is_start_up_screen(w.lit_at(3)[1])
    assert not any(is_start_up_screen(img) for _, _, img in w.frames_of(3))
    safe = max(i for i, l in enumerate(kb.lines) if 'safemode: boot:' in l)
    assert not any(BOOT_TAG.match(l) for l in kb.lines[safe:])


# ------------------------------------------------------------------------------------------------ the power timers
def test_the_start_up_screen_holds_off_the_power_timers():
    """A start-up longer than dim_after_s -- the screens stage 8 s slow, dim_after_s 5 from an earlier boot's policy
    (NVS) -- never dims: the start-up screen counts as activity, so the power timers run from the end of start-up
    (components/power/power.c, the last link hook before the cut) and not from power's boot hook in
    M80_PHASE_SETTINGS. Home comes up ON at the user's brightness; DIM follows dim_after_s after the cut. (A computer
    says HELLO right after the cut and the test's GETs keep its link: without one the timers would be
    power.unlinked_off_s's, docs/contracts/clock/ "Screen off without a computer".)"""
    kb0 = Mass80(TEST_FW, faults='firmware').boot()
    assert kb0.link_request(6, 2, {'dim_after_s': 5, 'off_after_s': 600}) == {}          # POLICY_SET: stored in NVS
    kb0.run_ms(300)
    kb = Mass80(TEST_FW, faults='firmware', flash_data=bytes(kb0.m.flash.data))
    slow(kb, screens=8000)
    kb.wait_log(r'boot: cut to Home at', timeout_ms=60_000)
    cut = log_ms(kb, r'boot: cut to Home at (\d+) ms')
    st = stage_times(kb)
    boot_hook = log_ms(kb, r'\((\d+)\) power: boot: display on, dim 5s')
    assert boot_hook is not None and cut - boot_hook >= 8000, (boot_hook, cut)           # longer than dim_after_s
    hello(kb)                                                                             # (its policy's timers)
    kb.run_ms(200)
    p = kb.link_get('dbg.power')
    assert (p['state'], p['limit']) == ('on', 100) and p['idle_ms'] < 1500, p             # ON at the cut, fresh timers
    hist = kb.link_request(6, 6)['events']
    assert [(e['state'], e['why']) for e in hist] == [('on', 'boot')], hist                # nothing dimmed yet
    while kb.link_get('dbg.power')['state'] == 'on':
        assert kb.ms < cut + 8000, 'no DIM 8 s after the cut'
        kb.run_ms(250)
    e = kb.link_request(6, 6)['events'][0]
    assert (e['state'], e['why']) == ('dim', 'timer') and 4500 <= e['t_ms'] - cut <= 5600, (e, cut, st)
    assert_healthy(kb)
