"""ESP32-P4 GPIO block: output/enable latches, input levels, edge/level interrupts, and matrix bookkeeping.

Board parts see a pad two ways: out_listeners get every output-latch change (as before); drive_listeners get every
change of what the chip *drives* on a pad -- fn(pin, state) with state 0 / 1 (output enabled, latch low / high) or
None (output disabled: the chip lets go) -- so a reset line configured as an output with its latch still 0 counts as
pulled low at that moment, as on the chip. input_fns[pin] = fn() -> 0/1 computes an undriven pad's level when it is
read (a board part whose answer depends on state it looks up at read time, e.g. the M-Panel mux)."""
from emu.machine import Device

NPINS = 55

class Gpio(Device):
    def __init__(self, intc):
        super().__init__(); self.intc = intc
        self.out = 0; self.enable = 0
        self.inp = 0                      # externally driven levels
        self.status = 0
        self.out_listeners = []           # fn(pin, level)
        self.drive_listeners = []         # fn(pin, 0 | 1 | None)
        self.input_fns = {}               # pin -> fn() -> level, for undriven pads
    # --- board side -----------------------------------------------------------------------
    def set_input(self, pin, level):
        old = (self.inp >> pin) & 1
        level = 1 if level else 0
        if level: self.inp |= 1 << pin
        else: self.inp &= ~(1 << pin)
        t = (self.reg.get(0x74 + 4 * pin, 0) >> 7) & 7
        if (t == 1 and not old and level) or (t == 2 and old and not level) or (t == 3 and old != level) \
                or (t == 4 and not level) or (t == 5 and level):
            self.status |= 1 << pin
        self._update()
    def level(self, pin):
        """Electrical level of a pad: the output latch when driven, else the external level."""
        if (self.enable >> pin) & 1: return (self.out >> pin) & 1
        fn = self.input_fns.get(pin)
        if fn is not None: return 1 if fn() else 0
        return (self.inp >> pin) & 1
    def driven(self, pin):
        """What the chip drives on a pad: 0 / 1, or None when its output is disabled."""
        return (self.out >> pin) & 1 if (self.enable >> pin) & 1 else None
    def _update(self):
        pend = [0, 0, 0, 0]
        for pin in range(NPINS):
            if (self.status >> pin) & 1:
                ena = (self.reg.get(0x74 + 4 * pin, 0) >> 13) & 0x1F
                for k in range(4):
                    if ena & (1 << k): pend[k] |= 1 << pin
        self.pend = pend
        for k in range(4): self.intc.set(f'GPIO_INTR{k}', pend[k] != 0)
    # --- bus side -------------------------------------------------------------------------
    def read(self, off, size):
        v = None
        if off == 0x04: v = self.out & 0xFFFFFFFF
        elif off == 0x10: v = self.out >> 32
        elif off == 0x20: v = self.enable & 0xFFFFFFFF
        elif off == 0x2C: v = self.enable >> 32
        elif off in (0x3C, 0x40):
            lv = 0
            for p in range(NPINS): lv |= self.level(p) << p
            v = lv & 0xFFFFFFFF if off == 0x3C else lv >> 32
        elif off == 0x44: v = self.status & 0xFFFFFFFF
        elif off == 0x50: v = self.status >> 32
        elif off in (0x5C, 0x64, 0x63C, 0x644): v = getattr(self, 'pend', [0] * 4)[{0x5C: 0, 0x64: 1, 0x63C: 2, 0x644: 3}[off]] & 0xFFFFFFFF
        elif off in (0x60, 0x68, 0x640, 0x648): v = getattr(self, 'pend', [0] * 4)[{0x60: 0, 0x68: 1, 0x640: 2, 0x648: 3}[off]] >> 32
        if v is None: return super().read(off, size)
        return v >> (8 * (off & 3))
    def write(self, off, size, val):
        old_out = self.out; old_en = self.enable
        if   off == 0x04: self.out = (self.out & ~0xFFFFFFFF) | val
        elif off == 0x08: self.out |= val
        elif off == 0x0C: self.out &= ~val
        elif off == 0x10: self.out = (self.out & 0xFFFFFFFF) | (val << 32)
        elif off == 0x14: self.out |= val << 32
        elif off == 0x18: self.out &= ~(val << 32)
        elif off == 0x20: self.enable = (self.enable & ~0xFFFFFFFF) | val
        elif off == 0x24: self.enable |= val
        elif off == 0x28: self.enable &= ~val
        elif off == 0x2C: self.enable = (self.enable & 0xFFFFFFFF) | (val << 32)
        elif off == 0x30: self.enable |= val << 32
        elif off == 0x34: self.enable &= ~(val << 32)
        elif off == 0x48: self.status |= val; self._update()
        elif off == 0x4C: self.status &= ~val; self._update()
        elif off == 0x54: self.status |= val << 32; self._update()
        elif off == 0x58: self.status &= ~(val << 32); self._update()
        else:
            super().write(off, size, val)
            if 0x74 <= off < 0x74 + 4 * NPINS: self._update()
        if self.out != old_out:
            ch = self.out ^ old_out
            for p in range(NPINS):
                if (ch >> p) & 1:
                    for fn in self.out_listeners: fn(p, (self.out >> p) & 1)
        ch = (self.out ^ old_out) | (self.enable ^ old_en)
        if ch and self.drive_listeners:
            drv = lambda out, en, p: (out >> p) & 1 if (en >> p) & 1 else None
            while ch:
                p = (ch & -ch).bit_length() - 1
                ch &= ch - 1
                now = drv(self.out, self.enable, p)
                if now != drv(old_out, old_en, p):
                    for fn in self.drive_listeners: fn(p, now)
    # --- introspection: what the firmware routed where ---------------------------------
    def pin_report(self):
        rep = {}
        for p in range(NPINS):
            sig = self.reg.get(0x558 + 4 * p)
            if sig is not None and (sig & 0x1FF) != 0x100: rep.setdefault(p, {})['out_signal'] = sig & 0x1FF
            if (self.enable >> p) & 1: rep.setdefault(p, {})['output'] = (self.out >> p) & 1
            cfg = self.reg.get(0x74 + 4 * p, 0)
            if (cfg >> 7) & 7: rep.setdefault(p, {})['int_type'] = (cfg >> 7) & 7
        ins = {}
        for off, v in self.reg.items():
            if 0x158 <= off < 0x558 and (v >> 7) & 1:      # sig_in_sel: routed through the matrix
                ins[(off - 0x158) // 4] = v & 0x3F
        for sig, pin in ins.items(): rep.setdefault(pin, {}).setdefault('in_signals', []).append(sig)
        return rep
