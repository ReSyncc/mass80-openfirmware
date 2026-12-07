"""Time base devices: SYSTIMER (FreeRTOS tick + esp_timer) and the TIMG RTC-calibration block."""
from emu.machine import Device

TICKS_PER_US = 16

class Systimer(Device):
    def __init__(self, intc):
        super().__init__(); self.intc = intc
        self.unit_off = [0, 0]            # counter = now_ticks + offset
        self.latched = [0, 0]
        self.target = [0, 0, 0]           # absolute compare value (ticks) currently armed
        self.period = [0, 0, 0]
        self.int_raw = 0
        self.next_periodic = [0, 0, 0]
        self.oneshot_armed = [False, False, False]
    def now(self, unit): return (self.m.time_ns * TICKS_PER_US // 1000 + self.unit_off[unit]) & ((1 << 52) - 1)
    def read(self, off, size):
        if off in (0x04, 0x08): return 1 << 29                       # value valid
        if off == 0x40: return self.latched[0] >> 32
        if off == 0x44: return self.latched[0] & 0xFFFFFFFF
        if off == 0x48: return self.latched[1] >> 32
        if off == 0x4C: return self.latched[1] & 0xFFFFFFFF
        if off == 0x68: return self.int_raw
        if off == 0x70: return self.int_raw & self.reg.get(0x64, 0)
        return super().read(off, size)
    def write(self, off, size, val):
        if off in (0x04, 0x08):
            if val & (1 << 30): u = (off - 4) // 4; self.latched[u] = self.now(u)
            return
        if off in (0x5C, 0x60):                                       # UNITx_LOAD
            u = (off - 0x5C) // 4
            v = ((self.reg.get(0x0C + 8 * u, 0) & 0xFFFFF) << 32) | self.reg.get(0x10 + 8 * u, 0)
            self.unit_off[u] = v - self.m.time_ns * TICKS_PER_US // 1000
            return
        if off in (0x50, 0x54, 0x58):                                 # COMPx_LOAD: latch period + target
            i = (off - 0x50) // 4
            conf = self.reg.get(0x34 + 4 * i, 0); unit = (conf >> 31) & 1
            self.period[i] = conf & 0x3FFFFFF
            self.next_periodic[i] = self.now(unit) + self.period[i]
            self.target[i] = ((self.reg.get(0x1C + 8 * i, 0) & 0xFFFFF) << 32) | self.reg.get(0x20 + 8 * i, 0)
            self.oneshot_armed[i] = True
            return
        if off == 0x6C:
            self.int_raw &= ~val; self._update(); return
        super().write(off, size, val)
        if off == 0x64: self._update()
    def _enabled(self, i): return bool(self.reg.get(0x00, 0) & (1 << (24 - i)))
    def _update(self):
        ena = self.reg.get(0x64, 0)
        for i in range(3):
            self.intc.set(f'SYSTIMER_TARGET{i}', bool(self.int_raw & ena & (1 << i)))
    def _periodic(self, i): return bool(self.reg.get(0x34 + 4 * i, 0) & (1 << 30))
    def tick(self):
        for i in range(3):
            if not self._enabled(i): continue
            unit = (self.reg.get(0x34 + 4 * i, 0) >> 31) & 1
            now = self.now(unit)
            if self._periodic(i):
                if self.period[i] and now >= self.next_periodic[i]:
                    self.int_raw |= 1 << i
                    self.next_periodic[i] += self.period[i]
                    if now - self.next_periodic[i] > 4 * self.period[i]:      # fell far behind: resync
                        self.next_periodic[i] = now + self.period[i]
            elif self.oneshot_armed[i] and now >= self.target[i]:
                self.int_raw |= 1 << i
                self.oneshot_armed[i] = False
        self._update()
    def next_event_ns(self):
        """Earliest virtual time (ns) at which an enabled alarm fires, for idle fast-forward."""
        best = None
        for i in range(3):
            if not self._enabled(i) or not (self.reg.get(0x64, 0) & (1 << i)): continue
            unit = (self.reg.get(0x34 + 4 * i, 0) >> 31) & 1
            if self._periodic(i):
                if not self.period[i]: continue
                tk = self.next_periodic[i]
            elif self.oneshot_armed[i]: tk = self.target[i]
            else: continue
            t = (tk - self.unit_off[unit]) * 1000 // TICKS_PER_US
            if best is None or t < best: best = t
        return best

XTAL_HZ = 40_000_000
SLOW_CLK_HZ = 136000             # RC_SLOW (soc/clk_tree_defs.h: ~136 kHz); also what rtc_clk_cal measures here
WDT_WKEY = 0x50D83AA1

# reset-cause codes the ROM reports for the next boot (soc/esp32p4/include/soc/reset_reasons.h)
RST_CPU_MWDT, RST_CORE_MWDT = 0x0B, 0x07
RST_CPU_RWDT, RST_CORE_RWDT, RST_SYS_RWDT = 0x0D, 0x09, 0x10


class _WdtStages:
    """The stage machine shared by the MWDT (TIMG) and the RWDT (LP_WDT): while enabled, stage s times out after
    hold(s) ticks, performs its action and hands over to stage s+1 (after stage 3: stage 0); a feed restarts at
    stage 0. Actions: 0 off, 1 interrupt, 2 CPU reset, 3 system reset, 4 RTC reset (RWDT only)."""
    def _wdt_init(self):
        self.stage = None            # running stage, None while disabled
        self.stage_t0 = 0            # virtual ns the running stage started
        self.timeouts = []           # (virtual ms, stage, action): what fired, for tests
    def _wdt_restart(self):
        self.stage = 0 if self.wdt_enabled() else None
        self.stage_t0 = self.m.time_ns
    def _wdt_deadline(self):
        return self.stage_t0 + self.ticks_ns(max(self.stage_ticks(self.stage), 1))
    def wdt_tick(self):
        for _ in range(8):           # several stages may expire within one quantum
            if self.stage is None or self.m.time_ns < self._wdt_deadline(): return
            t, s = self._wdt_deadline(), self.stage
            act = self.stage_action(s)
            if act: self.timeouts.append((t // 1_000_000, s, act))
            self.stage = (s + 1) & 3; self.stage_t0 = t
            if act == 1: self.wdt_interrupt()
            elif act >= 2:
                self.wdt_reset(act); return
    def wdt_next_event_ns(self):
        return self._wdt_deadline() if self.stage is not None else None


class Timg(Device, _WdtStages):
    """Timer group: RTC slow-clock calibration (rtc_clk_cal) and the main system watchdog (MWDT).

    MWDT (what ESP-IDF's task watchdog uses on TIMG0 and the interrupt watchdog on TIMG1): WDTCONFIG0 enable +
    four stage actions, WDTCONFIG1 prescaler (on the 40 MHz XTAL, the only MWDT clock on the P4), WDTCONFIG2..5 stage
    timeouts in prescaled ticks, WDTFEED, the WDT bit of INT_ENA/RAW/ST/CLR -> TGn_WDT_LEVEL, and the stage actions:
    interrupt, CPU reset (reset cause CPU_MWDT) or system reset (CORE_MWDT). Write protection is not enforced (ESP-IDF
    always unlocks first); configuration takes effect at once (WDT_CONF_UPDATE_EN reads back 0). The general-purpose
    timers T0/T1 are not modelled. Driven by virtual time (a ticker), so deterministic."""
    SLOW_CLK_HZ = SLOW_CLK_HZ
    CONFIG0, CONFIG1, FEED, WPROTECT = 0x48, 0x4C, 0x60, 0x64
    INT_ENA, INT_RAW, INT_ST, INT_CLR = 0x70, 0x74, 0x78, 0x7C
    WDT_INT = 1 << 2
    def __init__(self, intc=None, irq=None, name='TIMG'):
        super().__init__()
        self.intc, self.irq, self.name = intc, irq, name
        self.int_raw = 0
        self._wdt_init()
    # -- _WdtStages
    def wdt_enabled(self): return bool(self.reg.get(self.CONFIG0, 0) >> 31 & 1)
    def stage_action(self, s): return (self.reg.get(self.CONFIG0, 0) >> (29 - 2 * s)) & 3
    def stage_ticks(self, s): return self.reg.get(0x50 + 4 * s, 0)
    def ticks_ns(self, n):
        pre = (self.reg.get(self.CONFIG1, 0) >> 16) & 0xFFFF
        return n * (pre or 0x10000) * 1_000_000_000 // XTAL_HZ
    def wdt_interrupt(self):
        self.int_raw |= self.WDT_INT; self._update()
    def wdt_reset(self, act):
        kind, code = ('cpu', RST_CPU_MWDT) if act == 2 else ('system', RST_CORE_MWDT)
        self.m.request_reset(kind, code, f'{self.name} watchdog (MWDT) stage timeout')
    def tick(self): self.wdt_tick()
    def next_event_ns(self): return self.wdt_next_event_ns()
    def _update(self):
        if self.intc is not None and self.irq:
            self.intc.set(self.irq, bool(self.int_raw & self.reg.get(self.INT_ENA, 0) & self.WDT_INT))
    # -- bus
    def read(self, off, size):
        cfg = self.reg.get(0x68, 0)
        if off == 0x68: return cfg | (1 << 15)                        # RTC_CALI_RDY
        if off == 0x6C:
            cycles = (cfg >> 16) & 0x7FFF
            return (cycles * 40_000_000 // self.SLOW_CLK_HZ) << 7
        if off == 0x80: return self.reg.get(0x80, 0) & ~1             # no calibration timeout
        if off == self.CONFIG0: return self.reg.get(off, 0) & ~(1 << 22)
        if off == self.INT_RAW: return self.int_raw
        if off == self.INT_ST: return self.int_raw & self.reg.get(self.INT_ENA, 0)
        return super().read(off, size)
    def write(self, off, size, val):
        if off == self.INT_CLR:
            self.int_raw &= ~val; self._update(); return
        if off == self.FEED:
            if self.stage is not None: self._wdt_restart()
            return
        was = self.wdt_enabled()
        super().write(off, size, val)
        if off == self.CONFIG0 and was != self.wdt_enabled(): self._wdt_restart()
        elif off == self.INT_ENA: self._update()


class LpWdt(Device, _WdtStages):
    """LP_WDT (RTC watchdog, RWDT) on the RC_SLOW clock; the super watchdog registers are storage only.

    CONFIG0 enable + stage actions (3 bits each, stage 0 at [30:28]), CONFIG1..4 stage timeouts (stage 0's is stored
    >> (1 + EFUSE_WDT_DELAY_SEL), i.e. counted << 1 here: the eFuse field is 0 in the emulator), FEED bit 31, the
    LP_WDT interrupt bit (31) of INT_RAW/ST/ENA/CLR -> source LP_WDT. Reset actions: CPU (cause CPU_RWDT), system
    (CORE_RWDT), RTC (SYS_RWDT; also resets the LP registers). Flash-boot protection is not modelled: after every
    chip reset the RWDT starts disabled, as ESP-IDF's 2nd-stage bootloader leaves it with BOOTLOADER_WDT off."""
    CONFIG0, FEED, WPROTECT = 0x00, 0x14, 0x18
    INT_RAW, INT_ST, INT_ENA, INT_CLR = 0x24, 0x28, 0x2C, 0x30
    WDT_INT = 1 << 31
    def __init__(self, intc=None, irq='LP_WDT'):
        super().__init__()
        self.intc, self.irq, self.name = intc, irq, 'LP_WDT'
        self.int_raw = 0
        self.feeds = 0
        self._wdt_init()
    def wdt_enabled(self): return bool(self.reg.get(self.CONFIG0, 0) >> 31 & 1)
    def stage_action(self, s): return (self.reg.get(self.CONFIG0, 0) >> (28 - 3 * s)) & 7
    def stage_ticks(self, s):
        v = self.reg.get(0x04 + 4 * s, 0)
        return v << 1 if s == 0 else v
    def ticks_ns(self, n): return n * 1_000_000_000 // SLOW_CLK_HZ
    def timeout_ms(self, s=0):
        """Configured stage timeout in ms (tests)."""
        return self.ticks_ns(self.stage_ticks(s)) // 1_000_000
    def wdt_interrupt(self):
        self.int_raw |= self.WDT_INT; self._update()
    def wdt_reset(self, act):
        kind, code = {2: ('cpu', RST_CPU_RWDT), 3: ('system', RST_CORE_RWDT)}.get(act, ('rtc', RST_SYS_RWDT))
        self.m.request_reset(kind, code, 'RTC watchdog (RWDT) stage timeout')
    def tick(self): self.wdt_tick()
    def next_event_ns(self): return self.wdt_next_event_ns()
    def _update(self):
        if self.intc is not None and self.irq:
            self.intc.set(self.irq, bool(self.int_raw & self.reg.get(self.INT_ENA, 0) & self.WDT_INT))
    def read(self, off, size):
        if off == self.INT_RAW: return self.int_raw
        if off == self.INT_ST: return self.int_raw & self.reg.get(self.INT_ENA, 0)
        if off == self.FEED: return 0
        return super().read(off, size)
    def write(self, off, size, val):
        if off == self.INT_CLR:
            self.int_raw &= ~val; self._update(); return
        if off == self.FEED:
            if val >> 31 & 1:
                self.feeds += 1
                if self.stage is not None: self._wdt_restart()
            return
        was = self.wdt_enabled()
        super().write(off, size, val)
        if off == self.CONFIG0 and was != self.wdt_enabled(): self._wdt_restart()
        elif off == self.INT_ENA: self._update()
