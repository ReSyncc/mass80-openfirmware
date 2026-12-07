"""ESP32-P4 LEDC (PWM) -- register storage plus the duty latch, so the programmed duty can be observed.

On the chip a new duty written to CHn_DUTY only takes effect once CHn_CONF0.para_up is set (with
CHn_CONF1.duty_start); it then shows up in CHn_DUTY_R. That latch is what this model adds.
Duty registers hold the duty with 4 fractional bits (value << 4).

PWM frequency (freq_hz): source clock / (TIMERn_CONF.clk_div / 256) / 2^duty_res, the source being the one selected
in HP_SYS_CLKRST.PERI_CLK_CTRL22.reg_ledc_clk_src_sel (0 XTAL 40 MHz, 1 RC_FAST 20 MHz, 2 PLL_F80M).
"""
from emu.machine import Device

N_CH = 8
CH_STRIDE = 0x14
R_CONF0, R_DUTY, R_CONF1, R_DUTY_R = 0x00, 0x08, 0x0C, 0x10
PARA_UP = 1 << 4
TIMER_CONF = 0xA0                       # LEDC_TIMERn_CONF at 0xA0 + 8 n: duty_res [4:0], clk_div [22:5] (8 fraction bits)
PERI_CLK_CTRL22 = 0x500E609C            # HP_SYS_CLKRST: reg_ledc_clk_src_sel [1:0]
CLK_SRC_HZ = {0: 40_000_000, 1: 20_000_000, 2: 80_000_000}

class Ledc(Device):
    def __init__(self):
        super().__init__()
        self.active = [0] * N_CH          # latched duty (raw register value, 4 fractional bits)
        self.updates = [0] * N_CH
    def read(self, off, size):
        if off < N_CH * CH_STRIDE:
            ch, r = divmod(off, CH_STRIDE)
            if r == R_DUTY_R: return self.active[ch]
            if r == R_CONF0: return self.reg.get(off, 0) & ~PARA_UP            # para_up self-clears
            if r == R_CONF1: return self.reg.get(off, 0) & ~(1 << 31)         # duty_start self-clears
        return super().read(off, size)
    def write(self, off, size, val):
        super().write(off, size, val)
        if off < N_CH * CH_STRIDE:
            ch, r = divmod(off, CH_STRIDE)
            if r == R_CONF0 and val & PARA_UP:
                self.active[ch] = self.reg.get(ch * CH_STRIDE + R_DUTY, 0) & 0x1FFFFFF
                self.updates[ch] += 1
    # ---- introspection -----------------------------------------------------------------------
    def duty(self, ch=0):
        """Integer duty currently in effect on channel ch."""
        return self.active[ch] >> 4
    def resolution_bits(self, timer=0):
        return self.reg.get(0xA0 + 8 * timer, 0) & 0x1F
    def channel_timer(self, ch=0):
        return self.reg.get(ch * CH_STRIDE + R_CONF0, 0) & 3
    def duty_fraction(self, ch=0):
        bits = self.resolution_bits(self.channel_timer(ch))
        return self.duty(ch) / ((1 << bits) - 1) if bits else 0.0
    def clock_source_hz(self):
        sel = self.m.bus.shadow.get(PERI_CLK_CTRL22, 0) & 3 if getattr(self, 'm', None) else 0
        return CLK_SRC_HZ.get(sel)
    def freq_hz(self, timer=0):
        """PWM frequency the timer is configured for (None if it is not configured)."""
        conf = self.reg.get(TIMER_CONF + 8 * timer, 0)
        res, div = conf & 0x1F, (conf >> 5) & 0x3FFFF
        src = self.clock_source_hz()
        if not div or src is None: return None
        return src * 256 / div / (1 << res)
