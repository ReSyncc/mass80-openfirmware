"""M-Panel pogo-pin sense: 8 contacts read through a 3-bit analog mux (select = s0..s2, data = mux pin).

The contact levels belong to the board (emu/soc.py Board.pogo_value), so a fitted or removed M-Panel stays that way
across chip resets. Values follow the vendor 0.13.4 rule (re/FINDINGS.md 10.2 (a)): the contact lines are pulled up
on the board and a fitted panel grounds some of them -- 0xFF = no panel, bit 5 low = "dark", bit 4 low = "snowMonster".

A read is only valid under the conditions the vendor firmware always reads in:
  * LDO channel 4 (VO4) is on -- PMU.ext_ldo[4].xpd (PMU_EXT_LDO_P1_0P2A_REG bit 8, 0x501151D8): on this board the
    pad supply of GPIO39-48 (VDDPST_5) is fed from VO4 [inferred, FINDINGS 10.2 (a)], so without it the pads are
    unpowered;
  * GPIO45 (the mux output) has its internal pull-down enabled -- IO_MUX GPIO45 FUN_WPD (0x500E10B8 bit 7).
Otherwise the model answers the COMPLEMENT of the contacts (bit n = NOT contact n): a value that is wrong for every
panel, including "none" (reads 0x00) and "dark" (reads 0x20), so firmware that samples in the wrong order can never
come up with the right answer and a test sees it. (What the real pads read in that state is unknown.)

The mux settles instantly: the data pin is computed when the firmware reads it."""

PMU_EXT_LDO4 = 0x501151D8          # PMU.ext_ldo[4].pmu_ext_ldo (LDO unit 3 = channel 4, IDF ldo_ll.h index map)
LDO_XPD = 1 << 8
IO_MUX_BASE = 0x500E1000           # IO_MUX.gpio[n] at +4 + 4 n
FUN_WPD = 1 << 7

PANELS = {'dark': 0xDF, 'snowMonster': 0xEF, 'none': 0xFF}


class PogoMux:
    def __init__(self, gpio, s0=46, s1=47, s2=48, mux=45, board=None, bus=None):
        self.gpio = gpio; self.sel = (s0, s1, s2); self.mux = mux
        self.board = board; self.bus = bus
        gpio.input_fns[mux] = self._level
    @property
    def value(self):
        """bit n = level of contact n (0xFF: no M-Panel)."""
        return self.board.pogo_value if self.board is not None else getattr(self, '_value', PANELS['dark'])
    def set_value(self, v):
        if self.board is not None: self.board.pogo_value = v & 0xFF
        else: self._value = v & 0xFF
    def powered(self):
        """LDO channel 4 on (the pads' supply)."""
        return self.bus is None or bool(self.bus.shadow.get(PMU_EXT_LDO4, 0) & LDO_XPD)
    def pulled_down(self):
        """GPIO45's internal pull-down enabled, as the vendor configures it."""
        return self.bus is None or bool(self.bus.shadow.get(IO_MUX_BASE + 4 + 4 * self.mux, 0) & FUN_WPD)
    def valid(self): return self.powered() and self.pulled_down()
    def reading(self):
        """What a full 8-channel scan returns right now."""
        return self.value if self.valid() else ~self.value & 0xFF
    def _level(self):
        ch = sum(((self.gpio.out >> p) & 1) << i for i, p in enumerate(self.sel))
        return (self.reading() >> ch) & 1
