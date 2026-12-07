"""Emulator: chip resets, watchdogs and the USB-Serial-JTAG presence model (emu/soc.py chip_reset, emu/periph/timers.py,
emu/periph/usj.py) -- the register models driven directly, and whole-machine resets of m80fw (emulator profile).

What a reset keeps (docs/contracts/safemode "emulator" lane): software / panic / watchdog resets re-enter the image with
RTC (LP) memory, the LP registers that carry the reset-reason hint, the PHY mux and the force-download flag, and the
flash; a power cycle keeps only the board (flash, SD card, M-Panel, touch). The firmware reads the reset cause the ROM
reports (LP_CLKRST.RESET_CAUSE, read by rtc_get_reset_reason) -- checked here through esp_reset_reason()'s text in INFO."""
import os, struct, sys
import pytest

sys.path.insert(0, os.path.dirname(__file__))
from m80fw_util import FW, requires_fw, boot, Mass80, CONTROL, INFO, REBOOT, hello  # noqa: E402
from emu.periph.timers import Timg, LpWdt  # noqa: E402
from emu.periph.usj import UsbSerialJtag, LP_SYS_USB_CTRL  # noqa: E402
from emu import soc  # noqa: E402


class FakeMachine:
    """Just enough of emu.machine.Machine for one register model."""
    def __init__(self):
        self.time_ns = 0
        self.resets = []
        self.bus = type('Bus', (), {})(); self.bus.shadow = {}; self.bus.in_write = False
    def request_reset(self, kind, reason, why): self.resets.append((kind, reason))


class FakeIntc:
    def __init__(self): self.lines = {}
    def set(self, src, level): self.lines[src] = level


def attach(dev):
    m = FakeMachine(); dev.m = m; dev.base = 0
    return m


# ------------------------------------------------------------------------------------------------ MWDT (TIMG)
def mwdt_setup(stg0=1, stg1=3, hold0=10, hold1=20, prescale=20000):
    intc = FakeIntc(); t = Timg(intc, 'TG0_WDT_LEVEL', 'TIMG0'); m = attach(t)
    t.write(0x64, 4, 0x50D83AA1)                                  # unlock (not enforced)
    t.write(0x4C, 4, prescale << 16)                              # 20000 / 40 MHz = 0.5 ms per tick
    t.write(0x50, 4, hold0); t.write(0x54, 4, hold1)
    t.write(0x70, 4, 1 << 2)                                      # WDT interrupt enabled
    t.write(0x48, 4, (1 << 31) | (stg0 << 29) | (stg1 << 27) | (1 << 22))
    return t, m, intc


def test_mwdt_stages_interrupt_then_system_reset():
    t, m, intc = mwdt_setup()
    assert t.read(0x48, 4) & (1 << 22) == 0                       # CONF_UPDATE_EN reads back 0
    assert t.next_event_ns() == 10 * 500_000
    m.time_ns = 4_999_999; t.tick()
    assert not intc.lines.get('TG0_WDT_LEVEL')
    m.time_ns = 5_000_000; t.tick()                               # stage 0: interrupt
    assert intc.lines['TG0_WDT_LEVEL'] and t.read(0x74, 4) == 1 << 2 and t.read(0x78, 4) == 1 << 2
    t.write(0x7C, 4, 1 << 2)                                      # ISR clears it
    assert not intc.lines['TG0_WDT_LEVEL']
    assert t.next_event_ns() == 5_000_000 + 20 * 500_000
    m.time_ns = 15_000_000; t.tick()                              # stage 1: system reset (cause CORE_MWDT)
    assert m.resets == [('system', 0x07)]
    assert [s for _, s, _ in t.timeouts] == [0, 1]


def test_mwdt_feed_restarts_and_disable_stops():
    t, m, intc = mwdt_setup()
    for k in range(1, 20):                                        # fed every 4 ms: never fires
        m.time_ns = k * 4_000_000; t.tick(); t.write(0x60, 4, 1)
    assert not intc.lines.get('TG0_WDT_LEVEL') and not m.resets
    t.write(0x48, 4, 0)                                           # disabled
    assert t.next_event_ns() is None
    m.time_ns += 10**9; t.tick()
    assert not m.resets


def test_mwdt_cpu_reset_action():
    t, m, _ = mwdt_setup(stg0=2, hold0=4)
    m.time_ns = 2_000_000; t.tick()
    assert m.resets == [('cpu', 0x0B)]                            # RESET_REASON_CPU_MWDT


# ------------------------------------------------------------------------------------------------ RWDT (LP_WDT)
def test_rwdt_stage0_is_counted_twice_the_stored_hold():
    """lpwdt_ll stores stage 0 >> (1 + EFUSE_WDT_DELAY_SEL); the counter counts it back up (eFuse field 0 here)."""
    w = LpWdt(FakeIntc()); m = attach(w)
    ticks = 20 * 136000                                           # what ESP-IDF computes for 20 s on RC_SLOW
    w.write(0x04, 4, ticks >> 1)
    w.write(0x00, 4, (1 << 31) | (3 << 28))                       # enabled, stage 0 = reset system
    assert w.timeout_ms() == 20000
    m.time_ns = 19_900_000_000; w.tick(); assert not m.resets
    w.write(0x14, 4, 1 << 31); assert w.feeds == 1                # fed: starts over
    m.time_ns = 39_800_000_000; w.tick(); assert not m.resets
    m.time_ns = 39_901_000_000; w.tick()
    assert m.resets == [('system', 0x09)]                         # RESET_REASON_CORE_RWDT


def test_rwdt_rtc_reset_action():
    w = LpWdt(FakeIntc()); m = attach(w)
    w.write(0x04, 4, 50)
    w.write(0x00, 4, (1 << 31) | (4 << 28))
    m.time_ns = 10**9; w.tick()
    assert m.resets == [('rtc', 0x10)]                            # RESET_REASON_SYS_RWDT


# ------------------------------------------------------------------------------------------------ USB-Serial-JTAG
class FakeHost:
    def __init__(self, dev): self.dev, self.rx = dev, bytearray(); self.pokes = 0
    @property
    def usj_present(self): return self.dev.on_bus(0)
    def usj_receive(self, d): self.rx += d
    def poke(self): self.pokes += 1


def test_usj_presence_follows_the_phy_mux_and_pad():
    u = UsbSerialJtag(); m = attach(u)
    assert u.reg[0x18] == 0x4200 and u.on_bus(0)                  # power-on: on PHY 0 (the connector)
    m.bus.shadow[LP_SYS_USB_CTRL] = 3                             # stock / hw profile: USJ -> PHY 1
    assert not u.on_bus(0) and u.on_bus(1)                        # its pad is still on: it is on PHY 1 now
    m.bus.shadow[LP_SYS_USB_CTRL] = 1                             # software control, sw_usb_phy_sel = 0: PHY 0
    assert u.on_bus(0)
    u.write(0x18, 4, 0x4200 & ~(1 << 14))                         # usb_serial_jtag_ll_phy_enable_pad(false):
    assert u.on_bus(0) and not u.answers()                        # still pulled up, but silent (the unit, 0.1.1)
    u.write(0x18, 4, 0x4200)
    assert u.answers()
    u.write(0x18, 4, 0x4200 | (1 << 8))                           # pull override with DP pull-up: still there
    assert u.on_bus(0)
    u.write(0x18, 4, (1 << 14) | (1 << 8))                        # pull override, no DP pull-up: gone
    assert not u.on_bus(0)


def test_usj_console_fifo():
    u = UsbSerialJtag(); m = attach(u); h = FakeHost(u); u.host = h
    for c in b'hello\n': u.write(0x00, 4, c)
    u.write(0x04, 4, 1)                                           # WR_DONE: the host collects it
    assert bytes(h.rx) == b'hello\n' and u.read(0x04, 4) & 2
    m.bus.shadow[LP_SYS_USB_CTRL] = 3                             # off the connector: nobody reads
    for c in range(100): u.write(0x00, 4, 0x41)
    assert len(u.fifo) == 64 and u.read(0x04, 4) & 2 == 0         # full: SERIAL_IN_EP_DATA_FREE drops
    m.bus.shadow[LP_SYS_USB_CTRL] = 0
    assert u.read(0x04, 4) & 2 and len(h.rx) == 6 + 64            # back on the bus: drained


# ------------------------------------------------------------------------------------------------ whole machine
@requires_fw
def test_reset_kinds_keep_what_they_should():
    kb = boot(sdcard='')
    m = kb.m
    lp = soc.LP_RAM + 0x7F00                                      # top of LP RAM: unused by the firmware's heap here
    m.write(lp, b'RTCMEM42')
    m.bus.shadow[soc.LP_SYS + 0x50] = 0x1234ABCD                  # LP_STORE9
    m.bus.shadow[LP_SYS_USB_CTRL] = 3
    flash_before = bytes(m.flash.data)
    assert m.bus.shadow[soc.LP_CLKRST_RESET_CAUSE] >> 7 & 0x3F == 0x01  # this boot: power-on

    m.request_reset('cpu', 0x0C, 'test: CPU reset'); m.apply_reset()
    assert kb.reset_count == 1 and kb.resets[-1]['kind'] == 'cpu'
    assert m.read(lp, 8) == b'RTCMEM42'                           # LP RAM kept
    assert m.bus.shadow[soc.LP_SYS + 0x50] == 0x1234ABCD and m.bus.shadow[LP_SYS_USB_CTRL] == 3   # LP registers kept
    assert m.bus.shadow[soc.LP_CLKRST_RESET_CAUSE] == (0x0C << 7) | (0x0C << 14)
    assert bytes(m.flash.data) == flash_before and m.time_ns > 0

    m.request_reset('rtc', 0x10, 'test: RTC reset'); m.apply_reset()
    assert m.read(lp, 8) == b'RTCMEM42'                           # RTC memory is not cleared by a reset ...
    assert soc.LP_SYS + 0x50 not in m.bus.shadow and LP_SYS_USB_CTRL not in m.bus.shadow   # ... LP registers are

    kb.power_cycle()
    assert m.read(lp, 8) == bytes(8)                              # power off: RTC memory gone
    assert m.bus.shadow[soc.LP_CLKRST_RESET_CAUSE] >> 7 & 0x3F == 0x01
    assert kb.reset_count == 3 and [r['kind'] for r in kb.resets] == ['cpu', 'rtc', 'power']
    kb.boot()                                                     # and it boots again
    hello(kb)
    assert kb.link_request(CONTROL, INFO)['reset_reason'] == 'poweron'


@requires_fw
def test_software_restart_reports_sw_and_keeps_nvs():
    kb = boot(sdcard='')
    hello(kb)
    i0 = kb.link_request(CONTROL, INFO)
    assert i0['reset_reason'] == 'poweron' and i0['boot_id'] & 0xFFFF == 1
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    r = kb.wait_reset(timeout_ms=2000)
    assert (r['kind'], r['reason'], r['download']) == ('cpu', 0x0C, False)
    kb.boot()
    hello(kb)
    i1 = kb.link_request(CONTROL, INFO)
    assert i1['reset_reason'] == 'sw'
    assert i1['boot_id'] & 0xFFFF == 2                            # NVS (flash) kept: the boot counter went on
    assert i1['uptime_ms'] < i0['uptime_ms'] + 2000 and i1['uptime_ms'] < 5000   # the timer restarted with the chip


@requires_fw
def test_force_download_boot_needs_a_core_reset():
    """The P4 ROM takes the boot mode from the latched straps only (GPIO_STRAP_REG, its main()); a CPU reset does not
    latch them again. So FORCE_DOWNLOAD_BOOT + esp_restart() boots the app -- what flash-1's REBOOT "bootloader" did on
    the unit -- while a core reset with the flag set, or the flashing tool's USB-Serial-JTAG reset, enters the ROM
    downloader. The flag is not consumed; the USB-Serial-JTAG survives the core reset and stays enumerated."""
    kb = boot(sdcard='')
    m = kb.m
    assert kb.usb.usj_present                                     # emulator profile: the USJ is never moved
    m.bus.shadow[soc.LP_SYS_CTRL] = m.bus.shadow.get(soc.LP_SYS_CTRL, 0) | (1 << 2)   # FORCE_DOWNLOAD_BOOT
    m.request_reset('cpu', 0x0C, 'test: esp_restart'); m.apply_reset()
    assert not m.download_mode and not m.halted and not kb.resets[-1]['download']   # the app boots
    assert m.bus.shadow.get(soc.LP_SYS_CTRL, 0) >> 2 & 1          # the flag is still there ...
    m.request_reset('system', 0x03, 'test: core reset'); m.apply_reset()
    assert m.download_mode and m.download_mode_requested and m.halted and kb.resets[-1]['download']   # ... a core
    assert m.bus.shadow.get(soc.LP_SYS_CTRL, 0) >> 2 & 1          # reset honours it, and it stays set
    n = len(kb.lines)
    kb.run_ms(500)
    assert len(kb.lines) == n and not any(c.running for c in m.cores)   # no app runs in the ROM downloader
    assert kb.usb.usj_present and kb.usb.devices()[0]['pid'] == 0x1001
    kb.power_cycle()
    assert not m.download_mode and not m.download_mode_requested and not m.halted
    assert m.bus.shadow.get(soc.LP_SYS_CTRL, 0) >> 2 & 1 == 0     # power-on clears the LP registers
    kb.boot()
    assert kb.esptool_reset()                                     # the flashing tool's own reset
    kb.run_ms(1)
    assert m.download_mode and kb.resets[-1]['kind'] == 'system' and kb.resets[-1]['reason'] == 0x17
    assert kb.usb.usj_present


@requires_fw
def test_chip_resets_are_deterministic():
    """Two identical runs through a software restart: the same log, instruction for instruction."""
    def run():
        kb = boot(sdcard='')
        hello(kb)
        kb.link_request(CONTROL, REBOOT, {'mode': 'normal'})
        kb.wait_reset(timeout_ms=2000)
        kb.boot()
        return kb.lines, kb.m.insn_count, kb.m.time_ns, kb.resets
    a, b = run(), run()
    assert a[1:] == b[1:] and a[0] == b[0]
