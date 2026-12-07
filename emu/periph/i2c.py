"""ESP32-P4 I2C master controller (command-list engine) and an FT5x06 capacitive touch slave."""
from emu.machine import Device

INT_RXFIFO_WM, INT_TXFIFO_WM, INT_END_DETECT, INT_TRANS_COMPLETE, INT_NACK = 1 << 0, 1 << 1, 1 << 3, 1 << 7, 1 << 10
OP_WRITE, OP_STOP, OP_READ, OP_END, OP_RSTART = 1, 2, 3, 4, 6

class I2cMaster(Device):
    def __init__(self, intc, irq):
        super().__init__(); self.intc = intc; self.irq = irq
        self.slaves = {}             # 7-bit addr -> object with write(bytes) / read(n) / start()
        self.tx = bytearray(); self.rx = bytearray()
        self.raw = 0
        self.cur = None; self.rw = 0; self.expect_addr = False
        self.pc = 0                  # index of next command to run
        self.log = []
        self.tlog = []               # (virtual ms, addr, rw, acked) for every addressed transfer
    def attach(self, addr, dev): self.slaves[addr] = dev
    def _slave(self, addr):
        """The device that ACKs this address now, or None (absent, or present but not answering -- in reset)."""
        dev = self.slaves.get(addr)
        if dev is not None and not getattr(dev, 'acks', lambda: True)(): return None
        return dev
    def read(self, off, size):
        if off == 0x1C or 0x180 <= off < 0x200:
            return self.rx.pop(0) if self.rx else 0
        if off == 0x08: return (min(len(self.rx), 31) << 8) | (min(len(self.tx), 31) << 18)
        if off == 0x14: return 0
        if off == 0x20: return self.raw | INT_TXFIFO_WM
        if off == 0x2C: return (self.raw | INT_TXFIFO_WM) & self.reg.get(0x28, 0)
        if off == 0x04: return self.reg.get(0x04, 0) & ~((1 << 5) | (1 << 10) | (1 << 11))
        return super().read(off, size)
    def write(self, off, size, val):
        if off == 0x1C or 0x100 <= off < 0x180:
            self.tx.append(val & 0xFF); return
        if off == 0x24: self.raw &= ~val; self._update(); return
        if off == 0x18:
            if val & (1 << 12): self.rx.clear()
            if val & (1 << 13): self.tx.clear()
        super().write(off, size, val)
        if off == 0x04 and val & (1 << 5): self._run()
        elif off == 0x28: self._update()
    def _update(self):
        self.intc.set(self.irq, bool((self.raw | INT_TXFIFO_WM) & self.reg.get(0x28, 0)))
    def _run(self):
        for i in range(8):
            a = 0x58 + 4 * i
            cmd = self.reg.get(a, 0)
            if cmd & (1 << 31): continue                       # already executed
            op = (cmd >> 11) & 7; n = cmd & 0xFF; ack_check = (cmd >> 8) & 1
            self.reg[a] = cmd | (1 << 31)
            if op == OP_RSTART:
                self.expect_addr = True
            elif op == OP_WRITE:
                data = bytes(self.tx[:n]); del self.tx[:n]
                if self.expect_addr and data:
                    self.expect_addr = False
                    self.cur = self._slave(data[0] >> 1); self.rw = data[0] & 1
                    self.log.append((data[0] >> 1, self.rw))
                    self.tlog.append((self.m.time_ns / 1e6, data[0] >> 1, self.rw, self.cur is not None))
                    if self.cur is None:
                        if ack_check: self.raw |= INT_NACK | INT_TRANS_COMPLETE; break
                    else: self.cur.start(self.rw)
                    data = data[1:]
                if data:
                    if self.cur is not None: self.cur.write(data)
                    elif ack_check: self.raw |= INT_NACK | INT_TRANS_COMPLETE; break
            elif op == OP_READ:
                self.rx += self.cur.read(n) if self.cur is not None else b'\xFF' * n
            elif op == OP_STOP:
                self.raw |= INT_TRANS_COMPLETE; self.cur = None; break
            elif op == OP_END:
                self.raw |= INT_END_DETECT; break
        self._update()

# First valid report after the reset is released. The FocalTech FT5x06-family datasheets give ~200-300 ms from reset
# to the first reported point ("Tvdr"); Linux's edt-ft5x06 driver waits 300 ms after releasing the reset. On the unit
# (first flash) the controller answered 10 ms after its reset but reported no touch with a finger on the screen; with
# 0.1.1 (chip 0x64, firmware 0x31, vendor 0x11) its identification registers first read non-zero 1589-1609 ms after
# the reset, in all three boots logged (power-on and software resets alike): about 1.6 s.
READY_MS = 1600.0
# The board's controller is powered from the moment the plug goes in; the unit reaches app_main 1.59 s after power-on
# (ROM + 2nd-stage bootloader, not run by the emulator, which starts the app at once). [inferred] RSTN (GPIO22) is
# pulled up on the board, so the controller starts by itself at power-on -- the next hardware run's "touch trace"
# line settles it (Ft5x06.starts_at_power_on = False models the other case: held in reset until GPIO22 drives it).
POWERED_BEFORE_APP_MS = 1590.0


class Ft5x06:
    """FocalTech FT5x06 register model. Host side: press(x, y) / release().

    RSTN (GPIO22, active low -- re/FINDINGS.md 10.2 (b)): at power-on it starts by itself (`starts_at_power_on`,
    default: RSTN pulled up on the board), POWERED_BEFORE_APP_MS before the emulated clock's "now" (the unit's ROM and
    bootloader time). Without that pull (`starts_at_power_on = False`) it is held in reset from power-on until GPIO22
    first drives it high. It does not answer on I2C (NACK) while in reset (RSTN driven low). It is a board part: a
    chip reset does not reset it (power_on() does). `reset_pulses` lists (ms low, ms released) of every reset the
    firmware drove.

    Start-up after a reset (the unit, first flash: answered at once, no touch reported): it ACKs as soon as RSTN is
    released, but until `ready_ms` after the release (default READY_MS; None = never) it does not scan -- the report
    registers 0x00-0x1E (TD_STATUS and the points) and the identification registers 0xA0-0xAF (0xA3 chip id 0x55,
    0xA6 firmware 0x10, 0xA8 vendor 0x79) read 0x00, a finger on the screen is not reported. Registers the host
    writes (the threshold block 0x80-0x89) read back as written at any time. `id_blank`: its identification
    registers stay 0x00 even once it scans (a variant whose only sign of life is a touch report)."""
    def __init__(self):
        self.regs = bytearray(256)
        self.regs[0xA3] = 0x55; self.regs[0xA6] = 0x10; self.regs[0xA8] = 0x79
        self.ptr = 0
        self.touch = None; self.event = 1
        self.first = True
        self.clock = lambda: 0       # virtual ns (set by the SoC assembly)
        self.ready_ms = READY_MS
        self.id_blank = False
        self.starts_at_power_on = True
        self.power_on()
    def power_on(self):
        self.reset_pulses = []
        self._held = not self.starts_at_power_on      # held in reset by the board until GPIO22 drives it
        self.in_reset = self._held; self._low = None
        self.reset_seen = not self._held
        self.released_ns = None if self._held else self.clock() - POWERED_BEFORE_APP_MS * 1e6
    def on_rst(self, state):
        """What the chip drives on RSTN: 0 / 1, None = released (undriven; the line's pull is unknown: no change)."""
        if state == 0:
            self.in_reset = True; self._low = self.clock(); self._held = False
        elif state == 1 and self.in_reset:
            self.in_reset = False; self.reset_seen = True
            self.released_ns = self.clock()
            if not self._held: self.reset_pulses.append((self._low / 1e6, self.clock() / 1e6))
            self._held = False
    def acks(self): return self.reset_seen and not self.in_reset
    def scanning(self):
        """It has started after its last reset: reports and identification registers are valid."""
        if not self.acks() or self.ready_ms is None or self.released_ns is None: return False
        return self.clock() - self.released_ns >= self.ready_ms * 1e6
    def _reg(self, r, scanning):
        if 0xA0 <= r <= 0xAF and (not scanning or self.id_blank): return 0
        if r <= 0x1E and not scanning: return 0
        return self.regs[r]
    def press(self, x, y):
        self.event = 0 if self.touch is None else 2            # 0 = down, 2 = contact
        self.touch = (int(x), int(y)); self._sync()
    def release(self):
        self.touch = None; self.event = 1; self._sync()
    def _sync(self):
        r = self.regs
        if self.touch:
            x, y = self.touch
            r[0x02] = 1
            r[0x03] = (self.event << 6) | ((x >> 8) & 0xF); r[0x04] = x & 0xFF
            r[0x05] = ((y >> 8) & 0xF); r[0x06] = y & 0xFF
        else:
            r[0x02] = 0; r[0x03] = (1 << 6) | (r[0x03] & 0xF)
    def start(self, rw): self.first = not rw
    def write(self, data):
        if self.first: self.ptr = data[0]; data = data[1:]; self.first = False
        for b in data:
            self.regs[self.ptr] = b; self.ptr = (self.ptr + 1) & 0xFF
    def read(self, n):
        sc = self.scanning()
        out = bytes(self._reg((self.ptr + i) & 0xFF, sc) for i in range(n)); self.ptr = (self.ptr + n) & 0xFF
        if sc and self.touch and self.event == 0: self.event = 2; self._sync()
        return out
