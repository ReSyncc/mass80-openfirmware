"""Hardware alignment before the first flash (docs/contracts/hw-align): m80fw on the emulator's stricter board models.

  B1  LCD reset GPIO27 pulsed on every boot before the init table (vendor timing), and on the wake from a DCS sleep
  B2  touch reset GPIO22 pulsed before the FT5x06 is first addressed -- by the safe-mode finger check and the driver
  B3  GPIO20 held low   B4  backlight PWM 5 kHz   B5  display off = backlight only, DCS sleep behind dbg.panel_sleep
  B6  the start-up M-Panel line uses the 0.13.4 rule (0xFF = no panel) and prints the raw value
  M-Panel trigger: self-arming (NVS safemode/panel_seen written at boot confirmation), control.INFO "panel",
  SET dbg.safemode_panel {"forget": true}

The models (emu/periph): the ST7701 shows nothing until it has seen a reset pulse since the last chip reset of any
kind; the FT5x06 NACKs until its reset pulse after power-on; the pogo contacts read their complement unless LDO 4 is
on and GPIO45's pull-down is enabled; the LEDC reports its PWM frequency. The model tests at the top need no
firmware. B7 and the resets that need the test build (panic, watchdog): tests/test_m80fw_hwalign_hw.py."""
import os, re, sys
import pytest

sys.path.insert(0, os.path.dirname(__file__))
from m80fw_util import FW, requires_fw, Mass80, LinkError, CONTROL, INFO, REBOOT, hello, assert_healthy  # noqa: E402
from emu import soc  # noqa: E402
from emu.periph.display import Panel  # noqa: E402
from emu.periph.gpio import Gpio  # noqa: E402
from emu.periph.i2c import Ft5x06, I2cMaster  # noqa: E402
from emu.periph.pogo import PogoMux, PMU_EXT_LDO4, LDO_XPD, IO_MUX_BASE, FUN_WPD  # noqa: E402

BOOT_LINE = r'safemode: boot: reset (\w+), record (\w+), failed starts (\d+)(.*) -> (\w+) \(M-Panel 0x(..), (\d+) ms; touch (\w+), (\d+) ms\)'
PANEL_LINE = r'safemode: M-Panel (at start-up|at confirmation): early (.+?), late (.+?), seen (\S+), armed (yes|no)'
SLPIN, SLPOUT, DISPOFF, DISPON = 0x10, 0x11, 0x28, 0x29
POWER, USER_STATE = 6, 1
DARK, SNOW, NONE = 0xDF, 0xEF, 0xFF


# ------------------------------------------------------------------------------------------------- helpers
def machine(**kw):
    return Mass80(FW, sdcard='', **kw)


def armed(kb, panel=DARK):
    """As if an earlier confirmed boot had stored this panel id (before the first boot / between boots)."""
    return kb.nvs_set_u8('safemode', 'panel_seen', panel)


def decision(kb, after=0):
    rx = re.compile(BOOT_LINE)
    found = lambda: next((m for m in (rx.search(l) for l in kb.lines[after:]) if m), None)
    kb.m.run(until=lambda: found() is not None or kb.m.time_ns > 120e9, wall=600)
    m = found()
    assert m, 'no safe-mode decision line:\n' + '\n'.join(kb.lines[-15:])
    g = m.groups()
    return {'reset': g[0], 'reason': g[4], 'pogo': int(g[5], 16), 'panel_ms': int(g[6]), 'touch': g[7],
            'touch_ms': int(g[8])}


def panel_lines(kb, after=0):
    return [m.groups() for m in (re.search(PANEL_LINE, l) for l in kb.lines[after:]) if m]


def info_panel(kb):
    return kb.link_request(CONTROL, INFO)['panel']


def confirm(kb):
    """Run to the boot confirmation (30 s healthy) and the M-Panel line that follows it."""
    kb.wait_log(r'safemode: boot confirmed', timeout_ms=45_000, wall=900)
    kb.wait_log(r'safemode: M-Panel at confirmation', timeout_ms=2000)


def dcs_since(kb, t_ms, cmds=(SLPIN, SLPOUT, DISPOFF, DISPON)):
    return [(ms, d[0]) for ms, dt, d in kb.m.panel.commands if ms >= t_ms and d and d[0] in cmds]


def duty(pct): return (8191 * pct + 50) // 100


def wait_power(kb, state, timeout_ms=3000):
    end = kb.ms + timeout_ms
    while kb.link_get('dbg.power')['state'] != state:
        assert kb.ms < end, f'display never {state}'
        kb.run_ms(50)


# ------------------------------------------------------------------------------------------------- models (no firmware)
class _M:
    """Just enough machine for a board model: virtual time, a shadow register file, a console sink."""
    def __init__(self):
        self.time_ns = 0
        self.board = type('B', (), {'uart_sink': None})()
        self.bus = type('Bus', (), {'shadow': {}})()


def test_model_st7701_blank_without_a_reset_pulse():
    m = _M(); g = Gpio(intc=type('I', (), {'set': lambda *a: None})())
    p = Panel(m, g)
    m.read = lambda a, n: b'\x00' * n
    p.dcs(0x05, b'\x11'); p.dcs(0x05, b'\x29'); p.present([(0, 16)])
    assert (p.ready, p.frames, p.display_on) == (False, 0, False) and 'no reset pulse' in p.blank_reason
    g.write(0x0C, 4, 1 << 27); g.write(0x24, 4, 1 << 27)          # output enabled with the latch low: driven low
    assert p.in_reset and p.blank_reason.startswith('held in reset')
    m.time_ns = 10_000_000
    g.write(0x08, 4, 1 << 27)                                      # released
    assert p.reset_pulses == [(0.0, 10.0)]
    p.present([(0, 16)]); assert p.frames == 0                     # reset, but no init sequence yet
    m.time_ns = 130_000_000
    p.dcs(0x05, b'\x11'); p.dcs(0x05, b'\x29'); p.present([(0, 16)])
    assert p.ready and p.display_on and p.frames == 1 and p.first_cmd_ms == 130.0
    g.write(0x0C, 4, 1 << 27)                                      # a later pulse starts it over
    assert not p.ready and not p.display_on


def test_model_ft5x06_nacks_until_its_reset_pulse():
    t = Ft5x06(); now = [0]
    t.clock = lambda: now[0]
    assert t.acks() and t.reset_pulses == []                       # the default board: started by itself at power-on
    t.starts_at_power_on = False; t.power_on()                     # the other board: held in reset until driven
    assert not t.acks()
    t.on_rst(1); assert t.acks() and t.reset_pulses == []          # driven high: released (no pulse recorded)
    t.starts_at_power_on = False; t.power_on()
    t.on_rst(0); assert not t.acks()                               # in reset
    now[0] = 2_400_000; t.on_rst(1)
    assert t.acks() and t.reset_pulses == [(0.0, 2.4)]
    t.on_rst(None); assert t.acks()                                # released by a chip reset: unchanged
    t.on_rst(0); assert not t.acks()
    t.power_on(); assert not t.acks() and t.reset_pulses == []     # a power cycle forgets it (held board)
    t.starts_at_power_on = True; t.power_on(); assert t.acks() and t.reset_pulses == []


def test_model_pogo_reads_complement_unless_ldo4_and_pull_down():
    m = _M(); g = Gpio(intc=type('I', (), {'set': lambda *a: None})())
    mux = PogoMux(g, bus=m.bus)
    def scan():
        v = 0
        for ch in range(8):
            g.out = (g.out & ~(7 << 46)) | (ch << 46)
            v |= g.level(45) << ch
        return v
    for panel in (DARK, SNOW, NONE, 0x00, 0x5A):
        mux.set_value(panel)
        m.bus.shadow.clear()
        assert scan() == ~panel & 0xFF                             # neither
        m.bus.shadow[PMU_EXT_LDO4] = LDO_XPD
        assert scan() == ~panel & 0xFF                             # LDO 4 only
        m.bus.shadow[IO_MUX_BASE + 4 + 4 * 45] = FUN_WPD
        assert scan() == panel                                     # both: the contacts
        del m.bus.shadow[PMU_EXT_LDO4]
        assert scan() == ~panel & 0xFF                             # pull-down only


# ------------------------------------------------------------------------------------------------- B1-B4, B6
@pytest.fixture(scope='module')
def kb():
    k = machine().boot()
    hello(k)
    return k


@requires_fw
def test_b1_lcd_reset_on_every_boot_before_the_init_table(kb):
    p = kb.m.panel
    assert len(p.reset_pulses) == 1
    low, high = p.reset_pulses[0]
    assert 10 <= high - low <= 11                                   # BOARD_LCD_RST_LOW_MS, a busy wait
    first = min(ms for ms, _, _ in p.commands)
    assert first >= high and 120 <= p.first_cmd_ms - high <= 135     # the vendor's ~110 ms, up to the ST7701S's 120
    assert p.ready and p.display_on and p.frames > 0 and p.blank_reason is None
    assert kb.m.gpio.driven(27) == 1                                 # released, held high
    assert not any('[emu] ST7701' in l for l in kb.lines)


@requires_fw
def test_b2_touch_reset_before_the_controller_is_first_addressed(kb):
    """hw-fix2: after a power-on nobody resets the controller (it has been starting since the plug went in; the
    finger check found it running, so the driver keeps it); every pulse that is made keeps the vendor's timing."""
    t = kb.m.touch
    tlog = [e for e in kb.m.i2c[0].tlog if e[1] == 0x38]
    assert t.reset_pulses == [] and tlog and all(a for *_, a in tlog)  # power-on: answered without a reset
    # the driver's pulse, when the check did not leave it running: one tick, like the vendor
    k = machine().set_touch_ready(None).boot()
    (l2, h2), = k.m.touch.reset_pulses
    tl = [e for e in k.m.i2c[0].tlog if e[1] == 0x38]
    assert 0 < h2 - l2 <= 10.5
    first_after = next(e for e in tl if e[0] >= h2)
    assert 0 < first_after[0] - h2 <= 10.5
    # the finger check's pulse after any other reset: 10 ms low, then read at once, until its first report
    hello(k)
    assert k.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    k.wait_reset(timeout_ms=3000)
    k.wait_log(r'safemode: boot: reset sw', timeout_ms=10_000)
    (l1, h1) = k.m.touch.reset_pulses[1]                             # [0]: the driver's, on the first boot
    tl = [e for e in k.m.i2c[0].tlog if e[1] == 0x38 and e[0] >= l1]
    assert 10 <= h1 - l1 <= 11
    assert 0 <= tl[0][0] - h1 <= 2
    assert any(e[0] - h1 >= 1500 for e in tl)                        # (the unit reports from ~1.6 s: polled then)
    assert all(acked for _, _, _, acked in tlog)                     # never addressed before (or during) a reset
    assert bytes(t.regs[0x80:0x8A]) == bytes([70, 60, 16, 60, 10, 20, 0, 2, 12, 40])   # the driver's init writes
    assert not any('touch init failed' in l for l in kb.lines)


@requires_fw
def test_b3_gpio20_held_low(kb):
    assert kb.m.gpio.driven(20) == 0
    assert (kb.m.bus.shadow.get(0x500E1000 + 4 + 4 * 20, 0) >> 12) & 7 == 1     # IO MUX: plain GPIO


@requires_fw
def test_b4_backlight_pwm_5khz(kb):
    assert kb.m.ledc.freq_hz(0) == 5000
    assert kb.m.ledc.resolution_bits(0) == 13 and kb.m.ledc.channel_timer(0) == 0
    assert kb.m.ledc.duty(0) == duty(80)                             # resolution / mapping unchanged


@requires_fw
def test_b6_startup_line_uses_the_0134_rule(kb):
    assert any('m80fw: pogo contacts: 0xDF (M-Panel present)' in l for l in kb.lines)
    assert kb.link_request(CONTROL, INFO)['pogo'] == DARK
    k = machine().set_panel('none').boot()                           # never armed: a normal start
    assert any('m80fw: pogo contacts: 0xFF (M-Panel not detected)' in l for l in k.lines)
    assert decision(k)['reason'] == 'none'


@requires_fw
def test_early_sample_powers_and_pulls_down_first(kb):
    """The early sample reads the board's real contacts (the model answers their complement otherwise), LDO 4 and
    GPIO45's pull-down are on, and the step stays short."""
    d = decision(kb)
    assert (d['reason'], d['pogo']) == ('none', DARK)
    assert 40 <= d['panel_ms'] <= 60                                  # 20 ms settle + 2 x 10 ms + tick rounding
    assert kb.m.bus.shadow.get(PMU_EXT_LDO4, 0) & LDO_XPD
    assert kb.m.bus.shadow.get(IO_MUX_BASE + 4 + 4 * 45, 0) & FUN_WPD
    assert kb.m.pogo.valid()
    (when, early, late, seen, arm), = panel_lines(kb)
    assert (when, early, late, seen, arm) == ('at start-up', '0xDF', '- (not sampled)', '-', 'no')
    assert info_panel(kb) == {'early': DARK, 'late': None, 'seen': None, 'armed': False}
    assert any('board.sd' in l for l in kb.lines)                     # the SD bring-up found LDO 4 already on
    assert not any('SD LDO' in l or 'ldo:' in l for l in kb.lines)


# ------------------------------------------------------------------------------------------------- the M-Panel trigger
@requires_fw
def test_first_boot_arms_then_a_removed_panel_means_safe_mode():
    k = machine()
    assert k.nvs_get_u8('safemode', 'panel_seen') is None
    k.boot()
    hello(k)
    assert info_panel(k) == {'early': DARK, 'late': None, 'seen': None, 'armed': False}
    confirm(k)
    assert any('M-Panel trigger armed: panel_seen 0xDF (was -)' in l for l in k.lines)
    assert panel_lines(k)[-1] == ('at confirmation', '0xDF', '0xDF', '0xDF', 'yes')
    assert info_panel(k) == {'early': DARK, 'late': DARK, 'seen': DARK, 'armed': True}   # early = late = seen
    assert k.nvs_get_u8('safemode', 'panel_seen') == DARK              # written by ESP-IDF's NVS
    assert_healthy(k)
    # next boot with the panel gone -- and the touch controller dead as well
    k.set_panel('none').set_touch_controller(False)
    k.power_cycle()
    n = len(k.lines)
    d = decision(k, after=n)
    assert (d['reset'], d['reason'], d['pogo'], d['touch']) == ('poweron', 'panel_removed', NONE, 'not_checked')
    assert panel_lines(k, after=n)[0] == ('at start-up', '0xFF', '- (not sampled)', '0xDF', 'yes')
    k.wait_log(re.escape('SAFE MODE (M-Panel removed)'))
    k.wait_log(r'safemode: safe mode screen up')
    assert k.m.panel.ready and k.m.gpio.driven(20) == 0                # B1 / B3 on the safe-mode display path too
    assert not any('Returned from app_main' in l for l in k.lines[n:])
    # it stays armed: the panel back -> normal; safe mode never wrote NVS
    assert k.nvs_get_u8('safemode', 'panel_seen') == DARK
    k.set_panel('dark').set_touch_controller(True).power_cycle()
    assert decision(k, after=len(k.lines))['reason'] == 'none'


@requires_fw
def test_a_unit_that_never_sees_a_panel_starts_normally_every_time():
    k = machine().set_panel('none').boot()
    hello(k)
    assert decision(k)['reason'] == 'none'
    assert info_panel(k) == {'early': NONE, 'late': None, 'seen': None, 'armed': False}
    confirm(k)
    assert not any('trigger armed' in l for l in k.lines)              # 0xFF never arms
    assert info_panel(k) == {'early': NONE, 'late': NONE, 'seen': None, 'armed': False}
    assert k.nvs_get_u8('safemode', 'panel_seen') is None
    for _ in range(2):
        n = len(k.lines)
        k.power_cycle()
        assert decision(k, after=n)['reason'] == 'none'
        k.wait_log(r'main_task: Returned from app_main')
    assert k.reset_count == 2


@requires_fw
def test_panel_swapped_starts_normally_and_updates_seen():
    k = armed(machine(), DARK).set_panel('snowMonster').boot()
    hello(k)
    assert decision(k)['reason'] == 'none'
    assert info_panel(k) == {'early': SNOW, 'late': None, 'seen': DARK, 'armed': True}
    confirm(k)
    assert any('M-Panel trigger armed: panel_seen 0xEF (was 0xDF)' in l for l in k.lines)
    assert info_panel(k) == {'early': SNOW, 'late': SNOW, 'seen': SNOW, 'armed': True}
    assert k.nvs_get_u8('safemode', 'panel_seen') == SNOW


@requires_fw
def test_unchanged_panel_is_not_written_again():
    k = armed(machine(), DARK).boot()
    hello(k)
    confirm(k)
    assert not any('trigger armed' in l for l in k.lines)
    assert info_panel(k) == {'early': DARK, 'late': DARK, 'seen': DARK, 'armed': True}
    assert k.nvs_get_u8('safemode', 'panel_seen') == DARK
    assert bytes(k.m.flash.data[0x9000:0xF000]).count(b'panel_seen\0') == 1   # still the one entry: never rewritten


@requires_fw
def test_forget_disarms():
    k = armed(machine(), DARK).boot()
    hello(k)
    assert info_panel(k)['armed'] is True
    with pytest.raises(LinkError) as e:
        k.link_set('dbg.safemode_panel', {'forget': 'yes'})
    assert e.value.code == 2
    with pytest.raises(LinkError) as e:
        k.link_get('dbg.safemode_panel')                             # SET only
    assert e.value.code == 4
    assert k.link_set('dbg.safemode_panel', {'forget': True}) == {}
    assert info_panel(k) == {'early': DARK, 'late': None, 'seen': None, 'armed': False}
    assert any('M-Panel trigger disarmed' in l for l in k.lines)
    k.run_ms(100)
    assert k.nvs_get_u8('safemode', 'panel_seen') is None
    assert k.link_set('dbg.safemode_panel', {'forget': True}) == {}   # again: nothing to erase, fine
    # disarmed: a removed panel no longer means safe mode
    k.set_panel('none')
    assert k.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    k.wait_reset(timeout_ms=3000)
    n = len(k.lines)
    d = decision(k, after=n)
    assert d['reason'] == 'none' and d['pogo'] == NONE
    assert panel_lines(k, after=n)[0][3:] == ('-', 'no')


@requires_fw
def test_finger_hold_still_works_with_the_touch_reset():
    """After a power-on (hw-fix2): no reset, the first read is valid, the 1.5 s hold -- inside the budget."""
    k = machine().touch_down(240, 240)
    d = decision(k)
    assert (d['reason'], d['touch']) == ('finger_held', 'held')
    assert 1500 <= d['touch_ms'] <= 1500 + 3 * 20 + 10
    assert k.m.touch.reset_pulses == []
    tlog = [e for e in k.m.i2c[0].tlog if e[1] == 0x38]
    assert all(a for *_, a in tlog)
    k.touch_up()
    k.wait_log(re.escape('SAFE MODE (finger held)'))


# ------------------------------------------------------------------------------------------------- B1 across resets
@requires_fw
def test_b1_draws_after_esp_restart_and_power_cycle():
    k = machine().boot()
    hello(k)
    assert k.m.panel.ready and k.m.panel.frames > 0
    assert k.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    r = k.wait_reset(timeout_ms=3000)
    assert r['kind'] == 'cpu'
    k.wait_log(r'main_task: Returned from app_main')
    k.run_ms(300)
    p = k.m.panel                                                   # rebuilt by the reset: no state carried over
    assert len(p.reset_pulses) == 1 and p.ready and p.frames > 0
    k.power_cycle().boot()
    k.run_ms(300)
    p = k.m.panel
    assert len(p.reset_pulses) == 1 and p.ready and p.frames > 0
    assert k.m.touch.reset_pulses == []                              # the FT5x06 lost power: started by itself again
    assert_healthy(k)


# ------------------------------------------------------------------------------------------------- B5
@requires_fw
def test_b5_display_off_is_backlight_only_by_default(kb):
    assert kb.link_get('dbg.panel_sleep') == {'on': False}
    pulses = len(kb.m.panel.reset_pulses)
    t0 = kb.ms
    kb.link_event(POWER, USER_STATE, {'state': 'display_off', 'idle_s': 0})
    wait_power(kb, 'off')
    kb.run_ms(2600)                                                  # refresh pass + the off path
    d = kb.link_get('dbg.power')
    assert kb.m.ledc.duty(0) == 0 and d['limit'] == 0 and d['paused'] and not d['panel_awake']
    assert dcs_since(kb, t0) == [] and kb.m.panel.display_on         # the panel was never told anything
    t1 = kb.ms
    kb.link_event(POWER, USER_STATE, {'state': 'active', 'idle_s': 0})
    wait_power(kb, 'on')
    kb.run_ms(800)
    assert kb.m.ledc.duty(0) == duty(80) and kb.link_get('dbg.power')['panel_awake']
    assert dcs_since(kb, t1) == [] and len(kb.m.panel.reset_pulses) == pulses
    assert_healthy(kb)


@requires_fw
def test_b5_dcs_sleep_switch_and_the_reinit_on_wake():
    k = machine().boot()
    hello(k)
    with pytest.raises(LinkError) as e:
        k.link_set('dbg.panel_sleep', {'on': 1})
    assert e.value.code == 2
    assert k.link_set('dbg.panel_sleep', {'on': True}) == {}
    assert k.link_get('dbg.panel_sleep') == {'on': True}
    t0 = k.ms
    k.link_event(POWER, USER_STATE, {'state': 'display_off', 'idle_s': 0})
    wait_power(k, 'off')
    k.run_ms(2600)
    assert [c for _, c in dcs_since(k, t0)] == [DISPOFF, SLPIN] and not k.m.panel.display_on
    assert k.m.ledc.duty(0) == 0
    # the wake path: reset pulse, then the whole init sequence (sleep-out ... display on), then the backlight
    frames = k.m.panel.frames
    t1 = k.ms
    k.link_event(POWER, USER_STATE, {'state': 'active', 'idle_s': 0})
    wait_power(k, 'on')
    k.run_ms(1000)
    p = k.m.panel
    assert len(p.reset_pulses) == 2 and p.reset_pulses[1][0] >= t1
    low, high = p.reset_pulses[1]
    assert 10 <= high - low <= 11 and p.first_cmd_ms - high >= 120
    after = [d for ms, dt, d in p.commands if ms >= high]
    assert len(after) == 3 + 40                                      # page 0, MADCTL, COLMOD + the vendor table
    assert [c for _, c in dcs_since(k, t1)] == [SLPOUT, DISPON]
    assert p.ready and p.display_on and p.frames > frames             # drawing again
    assert k.m.ledc.duty(0) == duty(80)
    # the switch only matters at the next OFF: a panel put to sleep with DCS wakes that way even if it was turned off
    t2 = k.ms
    k.link_event(POWER, USER_STATE, {'state': 'display_off', 'idle_s': 0})
    wait_power(k, 'off')
    k.run_ms(2600)
    assert k.link_set('dbg.panel_sleep', {'on': False}) == {}
    k.link_event(POWER, USER_STATE, {'state': 'active', 'idle_s': 0})
    wait_power(k, 'on')
    k.run_ms(1000)
    assert [c for _, c in dcs_since(k, t2)] == [DISPOFF, SLPIN, SLPOUT, DISPON]
    assert len(k.m.panel.reset_pulses) == 3 and k.m.panel.ready
    # not persisted: off again after a restart
    assert k.link_set('dbg.panel_sleep', {'on': True}) == {}
    assert k.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    k.wait_reset(timeout_ms=3000)
    k.wait_log(r'main_task: Returned from app_main')
    hello(k)
    assert k.link_get('dbg.panel_sleep') == {'on': False}
    assert_healthy(k)


@requires_fw
def test_deterministic_with_the_stricter_models():
    a = machine().boot(); b = machine().boot()
    assert a.m.insn_count == b.m.insn_count and a.lines == b.lines
    assert a.m.panel.reset_pulses == b.m.panel.reset_pulses and a.m.touch.reset_pulses == b.m.touch.reset_pulses
