"""LP timer (LP_TIMER at 0x50112000, soc/esp32p4 lp_timer_reg.h): the RTC main timer, the 48-bit counter the clock
record anchors to (docs/contracts/clock/README.md "Seams" CK4; rtc_time_get() = lp_timer_hal_get_cycle_count()).

  UPDATE      0x10  bit 28 MAIN_TIMER_UPDATE (WT): latch the count into buffer 0 (buffer 0 moves to buffer 1);
                    bits 29-31 (MAIN_TIMER_XTAL_OFF, _SYS_STALL, _SYS_RST) are R/W and kept
  MAIN_BUF0   0x14 / 0x18  the latched count, low 32 / high 16 bits
  MAIN_BUF1   0x1C / 0x20  the one before
  other registers (targets, interrupts) are storage only: no alarm is modelled

The counter runs at the board's slow-clock rate (default 136000 Hz, the rate the emulated RC_SLOW calibration measures,
emu/periph/timers.py SLOW_CLK_HZ) from the last power cycle, in virtual time. emu/soc.py carries it through chip resets:
kept for the cpu and system kinds, for rtc per the board switch `lp_timer_on_rtc` ('keep', the default and the inferred
behaviour, or 'zero'), started again at 0 by a power cycle. Test hooks: `rate_hz` (a rate other than the calibration's
simulates the RC drifting after calibration) and `advance_s(s)` (the counter jumps as if s seconds had passed)."""
from emu.machine import Device
from emu.periph.timers import SLOW_CLK_HZ

BASE = 0x50112000
UPDATE, BUF0_LO, BUF0_HI, BUF1_LO, BUF1_HI = 0x10, 0x14, 0x18, 0x1C, 0x20
MAIN_TIMER_UPDATE = 1 << 28
KEPT_BITS = 0xE0000000                      # UPDATE bits 29..31 (R/W)
MASK48 = (1 << 48) - 1


class LpTimer(Device):
    name = 'lp_timer'

    def __init__(self, now_ns, count=0, rate_hz=SLOW_CLK_HZ, update_bits=0):
        super().__init__()
        self._rate = rate_hz
        self._base_ns = now_ns
        self._base_count = count
        self.reg[UPDATE] = update_bits & KEPT_BITS
        self.buf = [0, 0]                    # latched counts: buffer 0, buffer 1

    def _t(self):
        m = getattr(self, 'm', None)
        return m.time_ns if m is not None else self._base_ns

    # ---- the counter
    def count(self):
        """The counter now (48 bits)."""
        return (self._base_count + (self._t() - self._base_ns) * self._rate // 1_000_000_000) & MASK48

    @property
    def rate_hz(self):
        return self._rate

    @rate_hz.setter
    def rate_hz(self, hz):
        self._base_count, self._base_ns, self._rate = self.count(), self._t(), int(hz)

    def advance_s(self, s):
        """The counter jumps by s seconds' worth of ticks (no virtual time passes)."""
        self._base_count += round(s * self._rate)

    def carry(self):
        """What a chip reset that keeps the LP timer carries (emu/soc.py chip_reset)."""
        return {'count': self.count(), 'rate_hz': self._rate, 'update_bits': self.reg.get(UPDATE, 0) & KEPT_BITS}

    # ---- bus
    def read(self, off, size):
        a = off & ~3
        if a == UPDATE: v = self.reg.get(UPDATE, 0) & KEPT_BITS          # bit 28 reads 0 (WT)
        elif a == BUF0_LO: v = self.buf[0] & 0xFFFFFFFF
        elif a == BUF0_HI: v = (self.buf[0] >> 32) & 0xFFFF
        elif a == BUF1_LO: v = self.buf[1] & 0xFFFFFFFF
        elif a == BUF1_HI: v = (self.buf[1] >> 32) & 0xFFFF
        else: return super().read(off, size)
        return v >> (8 * (off & 3))

    def write(self, off, size, val):
        super().write(off, size, val)
        if off & ~3 != UPDATE: return
        v = self.reg.get(UPDATE, 0)
        self.reg[UPDATE] = v & KEPT_BITS
        if v & MAIN_TIMER_UPDATE:
            self.buf = [self.count(), self.buf[0]]
