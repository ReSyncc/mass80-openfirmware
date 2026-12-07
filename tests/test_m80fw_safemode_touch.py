"""Safe mode's finger hold (docs/contracts/safemode trigger 4) against a touch controller that behaves like the unit's.

The first flash showed it: holding a finger on the screen while plugging in gave a normal start -- the FT5x06
answered on I2C 10 ms after its reset but reported no touch. 0.1.1 (reset, wait for the first valid report up to
600 ms, a 1 s window, a 1.5 s hold) then showed the unit's controller giving its first valid report ~1.6 s after the
reset, in every boot logged. The model (emu/periph/i2c.py): nothing valid (TD_STATUS, points, identification
registers all 0x00) until READY_MS (1600) after its reset is released; at power-on it starts by itself, the unit's
ROM + bootloader time (POWERED_BEFORE_APP_MS) before the emulated app starts.

0.1.2 (option A): after a power-on the controller is not reset -- it is normally ready at once, the window starts at
once; every other reset kind resets it first as before. Never longer than 0.1.1's bound. The boot line says
", not reset"; a "touch trace" line lists the raw reads.

M80_SAFEMODE_FW=<image> runs these against another build of the emulator profile."""
import os, re, sys
import pytest

sys.path.insert(0, os.path.dirname(__file__))
from m80fw_util import ROOT, Mass80, CONTROL, REBOOT, hello  # noqa: E402
from test_m80fw_safemode import decision, in_safe_mode, safe_mode_text  # noqa: E402
from emu.periph.i2c import Ft5x06, READY_MS, POWERED_BEFORE_APP_MS  # noqa: E402

FW = os.environ.get('M80_SAFEMODE_FW') or os.path.join(ROOT, 'firmware', 'build', 'm80fw.bin')
requires_fw = pytest.mark.skipif(not os.path.exists(FW), reason=f'{FW} not built (firmware/build.sh)')

RESET_MS, READY_MAX_MS, WINDOW_MS, HOLD_MS, POLL_MS = 10, 600, 1000, 1500, 20   # safemode_core.h
NO_FINGER_MAX_MS = RESET_MS + READY_MAX_MS + WINDOW_MS + 2 * POLL_MS             # 0.1.1's bound, unchanged
BUDGET_MS = RESET_MS + READY_MAX_MS + WINDOW_MS + HOLD_MS + 4 * POLL_MS
SLACK = 2 * POLL_MS + 10     # a 20 ms poll sleeps whole 10 ms FreeRTOS ticks: 20 to 30 ms between samples
SUFFIX = re.compile(r'\); touch first report (\d+ ms|none), finger (\d+ ms|-)(, id (..)/(..)/(..))?(, not reset)?$')
TRACE = re.compile(r'safemode: touch trace, (ms after reset|ms, not reset): (.*?)(; )?(\d+) reads, (\d+) no answer$')
TOUCH_ADDR = 0x38


def machine(**kw):
    return Mass80(FW, sdcard='', **kw)


def timing(kb, after=0):
    """The boot line's touch timing: (first report ms or None, finger ms or None, (chip, firmware, vendor) or None,
    reset). The whole line stays within the 180 bytes the link's log capture keeps."""
    line = next(l for l in kb.lines[after:] if 'safemode: boot:' in l)
    m = SUFFIX.search(line)
    assert m, line
    assert len(line.split('safemode: ', 1)[1]) <= 180, line
    ms = lambda g: None if g in ('none', '-') else int(g.split()[0])
    ids = (int(m.group(4), 16), int(m.group(5), 16), int(m.group(6), 16)) if m.group(3) else None
    return ms(m.group(1)), ms(m.group(2)), ids, m.group(7) is None


def trace(kb, after=0):
    """The first "touch trace" line: (reset, [(ms, td or None (no answer), ids)], reads, nacks)."""
    line = next(l for l in kb.lines[after:] if 'safemode: touch trace, ' in l and 'more:' not in l)
    m = TRACE.search(line)
    assert m, line
    assert len(line.split('safemode: ', 1)[1]) <= 180, line
    out = []
    for e in filter(None, m.group(2).split(', ')):
        p = e.split()
        out.append((int(p[0]), None, None) if p[1] == 'nack' else (int(p[0]), int(p[1], 16), p[2]))
    return m.group(1) == 'ms after reset', out, int(m.group(4)), int(m.group(5))


def check_start_ms(kb):
    """When the finger check first addressed the controller (the I2C model's log)."""
    def first():
        for bus in kb.m.i2c:
            for t in bus.tlog:
                if t[1] == TOUCH_ADDR: return t[0]
        return None
    kb.m.run(until=lambda: first() is not None, wall=300)
    return first()


# ------------------------------------------------------------------------------------------------ the model
class _Clock:
    t = 0


def regs(t, start, n):
    t.start(0); t.write(bytes([start])); t.start(1); return t.read(n)


def test_model_reports_nothing_until_it_has_started():
    c = _Clock()
    t = Ft5x06(); t.clock = lambda: c.t; t.power_on()
    t.press(100, 200)
    assert t.acks()                                              # started by itself at power-on (RSTN pulled up) ...
    assert t.scanning() == (POWERED_BEFORE_APP_MS >= READY_MS)   # ... POWERED_BEFORE_APP_MS before "now"
    c.t = int((READY_MS - POWERED_BEFORE_APP_MS + 1) * 1e6)
    assert t.scanning() and regs(t, 0x02, 1) == b'\x01'          # the finger (no calibration model)
    t.on_rst(0); c.t += 10_000_000; t.on_rst(1); rel = c.t        # a reset: 10 ms low
    assert t.acks() and not t.scanning() and t.reset_pulses == [((rel - 10_000_000) / 1e6, rel / 1e6)]
    assert regs(t, 0x00, 7) == bytes(7)                          # it answers: "no touch" (the unit, first flash)
    assert regs(t, 0xA3, 6) == bytes(6)                          # identification registers blank
    c.t = rel + int(READY_MS * 1e6) - 1
    assert regs(t, 0x02, 1) == b'\x00'
    c.t = rel + int(READY_MS * 1e6)                              # READY_MS after the release
    assert t.scanning() and regs(t, 0x02, 1) == b'\x01'
    assert regs(t, 0xA3, 6)[0] == 0x55 and regs(t, 0xA6, 1) == b'\x10' and regs(t, 0xA8, 1) == b'\x79'
    t.ready_ms = None; c.t += 10_000_000_000                     # one that never starts
    assert regs(t, 0x02, 1) == b'\x00' and regs(t, 0xA3, 1) == b'\x00'
    t.ready_ms = 0; t.id_blank = True                            # one whose id registers stay blank
    assert regs(t, 0x02, 1) == b'\x01' and regs(t, 0xA3, 1) == b'\x00'
    t.start(0); t.write(b'\x80\x46')                             # what the host writes reads back at any time
    t.ready_ms = None
    assert regs(t, 0x80, 1) == b'\x46'
    # the other board: held in reset from power-on until GPIO22 drives it high (no pulse recorded for that)
    t = Ft5x06(); t.clock = lambda: c.t; t.ready_ms = READY_MS; t.starts_at_power_on = False; t.power_on()
    assert not t.acks()
    t.on_rst(1)
    assert t.acks() and not t.scanning() and t.reset_pulses == []
    c.t += int(READY_MS * 1e6)
    assert t.scanning()


# ------------------------------------------------------------------------------------------------ power-on: no reset
@requires_fw
def test_finger_put_down_just_after_plug_in():
    """The finger on the screen when the check starts (put down just after plugging in): seen on the first read,
    held 1.5 s -- no reset of the controller at any point of this boot."""
    kb = machine().touch_down(240, 240)
    d = decision(kb)
    assert (d['reset'], d['reason'], d['touch']) == ('poweron', 'finger_held', 'held')
    ready, finger, ids, reset = timing(kb)
    assert (ready, finger, ids, reset) == (0, 0, (0x55, 0x10, 0x79), False)
    assert HOLD_MS <= d['touch_ms'] <= HOLD_MS + SLACK
    r, reads, n, nacks = trace(kb)
    assert not r and reads[0] == (0, 0x01, '551079') and nacks == 0 and n >= HOLD_MS // 30
    kb.touch_up()
    in_safe_mode(kb, 'finger held')
    kb.wait_log(r'safemode: safe mode screen up', timeout_ms=5000)
    assert kb.m.touch.reset_pulses == []                         # neither the check nor the safe-mode screen


@requires_fw
@pytest.mark.parametrize('offset', [100, 600, WINDOW_MS - 60])
def test_finger_arriving_in_the_window(offset):
    """Put down during the 1 s window, which starts with the check, and held: safe mode."""
    kb = machine()
    t0 = check_start_ms(kb)
    kb.run_ms(t0 + offset - kb.ms)
    kb.touch_down(240, 240)
    d = decision(kb)
    assert (d['reason'], d['touch']) == ('finger_held', 'held')
    ready, finger, _, reset = timing(kb)
    assert ready == 0 and not reset
    assert offset - 2 <= finger <= offset + SLACK
    assert d['touch_ms'] >= finger + HOLD_MS


@requires_fw
def test_finger_after_the_window_does_not_count():
    kb = machine()
    t0 = check_start_ms(kb)
    kb.run_ms(t0 + WINDOW_MS + SLACK + 50 - kb.ms)
    kb.touch_down(240, 240)
    d = decision(kb)
    assert (d['reason'], d['touch']) == ('none', 'no_finger')
    kb.touch_up()
    kb.wait_log(r'main_task: Returned from app_main')


@requires_fw
def test_finger_lifted_before_the_hold_ends():
    kb = machine().touch_down(240, 240)
    t0 = check_start_ms(kb)
    kb.run_ms(t0 + 900 - kb.ms)                                   # 900 ms: too short
    kb.touch_up()
    d = decision(kb)
    assert (d['reason'], d['touch']) == ('none', 'released')
    ready, finger, _, _ = timing(kb)
    assert finger == ready == 0 and 900 - SLACK <= d['touch_ms'] <= 900 + SLACK
    kb.wait_log(r'main_task: Returned from app_main')
    assert not safe_mode_text(kb)


@requires_fw
def test_no_finger_costs_one_window():
    """No finger after a power-on: the 1 s window from the first read, then the normal start -- ~0.6 s shorter than
    0.1.1 on the unit (which waited ~1.6 s for a controller it had just reset). The touch driver then does not
    reset the controller the check found running."""
    kb = machine().boot()
    d = decision(kb)
    assert (d['reason'], d['touch']) == ('none', 'no_finger')
    ready, finger, ids, reset = timing(kb)
    assert (ready, finger, ids, reset) == (0, None, (0x55, 0x10, 0x79), False)
    assert WINDOW_MS <= d['touch_ms'] <= WINDOW_MS + SLACK
    assert kb.m.touch.reset_pulses == []
    hello(kb)
    s = kb.link_get('dbg.safemode')
    assert (s['touch'], s['touch_ready_ms'], s['touch_finger_ms'], s['touch_window_ms'], s['touch_id'],
            s['touch_reset']) == ('no_finger', 0, None, WINDOW_MS, [0x55, 0x10, 0x79], False)
    assert s['touch_ms'] == d['touch_ms'] and s['touch_nacks'] == 0 and s['touch_reads'] >= WINDOW_MS // 30
    assert s['touch_trace'] == [[0, True, 0, 0x55, 0x10, 0x79]]
    kb.tap(240, 200)                                              # touch works on Home without its reset
    assert kb.m.touch.reset_pulses == []


@requires_fw
def test_no_controller_is_still_quick():
    kb = machine().set_touch_controller(False).boot()
    d = decision(kb)
    assert (d['reason'], d['touch']) == ('none', 'no_controller')
    assert d['touch_ms'] <= 100 + SLACK
    line = next(l for l in kb.lines if 'safemode: boot:' in l)
    assert 'touch first report' not in line and line.endswith('; touch not reset')
    r, reads, n, nacks = trace(kb)
    assert reads[0][1] is None and nacks == n >= 4
    assert any('touch init failed; continuing without touch' in l for l in kb.lines)
    assert len(kb.m.touch.reset_pulses) == 1                      # the driver tried with its reset, as before


@requires_fw
def test_controller_that_never_becomes_ready():
    """It answers but never starts: bounded (600 ms, then the window), a normal start, and the driver resets it."""
    kb = machine().set_touch_ready(None).touch_down(240, 240)
    d = decision(kb)
    assert (d['reason'], d['touch']) == ('none', 'not_ready')
    assert READY_MAX_MS + WINDOW_MS <= d['touch_ms'] <= NO_FINGER_MAX_MS + SLACK
    ready, finger, ids, reset = timing(kb)
    assert ready is None and finger is None and ids is None and not reset
    kb.touch_up()
    kb.wait_log(r'main_task: Returned from app_main')
    assert len(kb.m.touch.reset_pulses) == 1                      # not running: the driver resets it


@requires_fw
def test_not_ready_at_app_main_stays_within_the_old_bound():
    """Option A's hard bound: a controller that is not ready when app_main starts (later than the unit's ~1.6 s, or
    held in reset until GPIO22 drives it) never makes the start longer than 0.1.1's sequence; a held finger still
    counts once it is reported."""
    late = POWERED_BEFORE_APP_MS + 1200                           # ready 1.2 s after the emulated start
    kb = machine().set_touch_ready(late).touch_down(240, 240)
    t0 = check_start_ms(kb)
    d = decision(kb)
    assert (d['reason'], d['touch']) == ('finger_held', 'held')
    ready, finger, _, reset = timing(kb)
    assert 1200 - t0 - 2 <= ready <= 1200 - t0 + SLACK and finger == ready and not reset
    assert d['touch_ms'] <= BUDGET_MS
    kb = machine().set_touch_ready(late)
    d = decision(kb)
    assert (d['reason'], d['touch']) == ('none', 'no_finger') and d['touch_ms'] <= NO_FINGER_MAX_MS + SLACK
    # held in reset until driven: RSTN high starts it, ~1.6 s before it reports
    kb = machine().set_touch_power_on(False)
    kb.power_cycle()
    d = decision(kb)
    assert d['reason'] == 'none' and d['touch'] in ('no_finger', 'not_ready')
    assert d['touch_ms'] <= NO_FINGER_MAX_MS + SLACK
    r, reads, _, nacks = trace(kb)
    assert not r and nacks == 0 and reads[0] == (0, 0x00, '000000')
    kb = machine().set_touch_ready(READY_MS, id_blank=True).touch_down(240, 240)   # blank ids: its touch report counts
    d = decision(kb)
    assert (d['reason'], d['touch']) == ('finger_held', 'held')
    assert timing(kb)[2] is None


# ------------------------------------------------------------------------------------------------ other resets
@requires_fw
def test_reset_sequence_after_a_software_restart():
    """Every reset kind but power-on keeps 0.1.1's sequence: reset (10 ms), first report (the unit: ~1.6 s, past the
    600 ms bound), the window from the bound -- and a finger held through the restart still gives safe mode."""
    kb = machine().boot()
    hello(kb)
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    kb.wait_reset(timeout_ms=3000)
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert (d['reset'], d['reason'], d['touch']) == ('sw', 'none', 'no_finger')
    ready, finger, ids, reset = timing(kb, after=n)
    assert reset and finger is None
    assert ready is None or READY_MS <= ready <= READY_MAX_MS + WINDOW_MS + SLACK
    assert RESET_MS + READY_MAX_MS + WINDOW_MS <= d['touch_ms'] <= NO_FINGER_MAX_MS + SLACK
    r, reads, _, _ = trace(kb, after=n)
    assert r and reads[0] == (0, 0x00, '000000')
    kb.wait_log(r'main_task: Returned from app_main')
    hello(kb)
    kb.touch_down(240, 240)
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    kb.wait_reset(timeout_ms=3000, since=1)
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert (d['reset'], d['reason'], d['touch']) == ('sw', 'finger_held', 'held')
    assert d['touch_ms'] <= BUDGET_MS
    kb.touch_up()
