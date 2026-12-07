"""Interrupt routing for ESP32-P4: peripheral sources -> interrupt matrix (per core) -> CLIC (per core) -> hart."""
import struct
from unicorn.riscv_const import *
from emu.machine import Device
from emu.p4_irq import IRQ, SOURCES

NLBITS = 3
MSTATUS_MIE, MSTATUS_MPIE, MSTATUS_MPP = 1 << 3, 1 << 7, 3 << 11

class IntMatrix(Device):
    """INTERRUPT_COREn: one map register per source (value = CPU interrupt line), status regs at 0x200."""
    def __init__(self, intc, core_idx):
        super().__init__(); self.intc = intc; self.core_idx = core_idx
    def read(self, off, size):
        if 0x200 <= off < 0x210:
            w = (off - 0x200) // 4; v = 0
            for s in self.intc.asserted:
                if s // 32 == w: v |= 1 << (s % 32)
            return v
        return super().read(off, size)
    def line_of(self, src): return self.reg.get(src * 4, 0) & 0x3F

class Clic(Device):
    """CLIC registers. 0x20800000 is banked per hart; 0x20810000 exposes the *other* core's control bank
    (DUALCORE_CLIC_CTRL_OFF)."""
    def __init__(self, intc):
        super().__init__(); self.intc = intc
        self.bank = [dict(), dict()]
    def _sel(self, off):
        c = self.m.cur.hartid
        if off >= 0x10000: return self.bank[1 - c] if False else self.bank[1], off - 0x10000
        return self.bank[c], off
    def read(self, off, size):
        b, o = self._sel(off)
        if o == 0x4: return (3 << 21) | 48
        return b.get(o & ~3, 0) >> (8 * (o & 3))
    def write(self, off, size, val):
        b, o = self._sel(off)
        a = o & ~3; sh = 8 * (o & 3); mask = ((1 << (8 * size)) - 1) << sh
        b[a] = (b.get(a, 0) & ~mask) | ((val << sh) & mask)
        if self.intc.asserted: self.intc.kick()

class Intc:
    def __init__(self, m):
        self.m = m
        self.asserted = set()                  # peripheral interrupt sources currently asserted
        self.matrix = [IntMatrix(self, 0), IntMatrix(self, 1)]
        self.clic = Clic(self)
        m.bus.add(0x500D6000, 0x800, self.matrix[0])
        m.bus.add(0x500D6800, 0x800, self.matrix[1])
        m.bus.add(0x20800000, 0x20000, self.clic)
        self.taken = {}
    def set(self, src, level):
        if isinstance(src, str): src = IRQ[src]
        if level:
            if src not in self.asserted:
                self.asserted.add(src); self.kick()
        else: self.asserted.discard(src)
    def kick(self):
        """Something may have become deliverable: end the running quantum so service() runs promptly."""
        for c in self.m.cores:
            if c.running and self.pending_for(c) is not None:
                c.irq_kick = True; c.wfi = False
                if c is self.m.cur: self.m.bus.request_stop()

    def pending_for(self, core):
        """Return (clic_id, level) of the highest-level deliverable interrupt for this hart, or None."""
        bank = self.clic.bank[core.hartid]; mat = self.matrix[core.hartid]
        thresh = (bank.get(0x8, 0) >> 24) >> (8 - NLBITS)
        mil = core.mintstatus >> 24
        best = None
        for src in self.asserted:
            cid = mat.line_of(src)                 # map value already includes CLIC_EXT_INTR_NUM_OFFSET (16)
            if cid < 16: continue
            ctrl = bank.get(0x1000 + 4 * cid, 0)
            if not (ctrl >> 8) & 1: continue
            lvl = (ctrl >> 24) >> (8 - NLBITS)
            if lvl > thresh and lvl > mil and (best is None or lvl > best[1]):
                best = (cid, lvl)
        return best

    def service(self, core):
        """Called between execution quanta: inject a pending interrupt if the hart can take it."""
        p = self.pending_for(core)
        if p is None: return False
        core.wfi = False
        uc = core.uc
        mstatus = uc.reg_read(UC_RISCV_REG_MSTATUS)
        if not mstatus & MSTATUS_MIE: return False
        cid, lvl = p
        self.trap(core, 0x80000000 | cid, core.pc, vectored=True, new_mil=lvl)
        self.taken[cid] = self.taken.get(cid, 0) + 1
        return True

    def trap(self, core, cause, epc, vectored=False, new_mil=None, tval=0):
        uc = core.uc
        if not cause & 0x80000000: uc.reg_write(UC_RISCV_REG_MTVAL, tval)
        mstatus = uc.reg_read(UC_RISCV_REG_MSTATUS)
        mie = (mstatus >> 3) & 1
        mil = core.mintstatus >> 24
        uc.reg_write(UC_RISCV_REG_MEPC, epc)
        uc.reg_write(UC_RISCV_REG_MCAUSE, (cause & 0x80000FFF) | (3 << 28) | (mie << 27) | (mil << 16))
        uc.reg_write(UC_RISCV_REG_MSTATUS, (mstatus & ~(MSTATUS_MIE | MSTATUS_MPIE)) | (mie << 7) | MSTATUS_MPP)
        if new_mil is not None: core.mintstatus = new_mil << 24
        if vectored:
            mtvt = core.csr.get(0x307, 0) & ~0x3F
            core.pc = self.m.r32(mtvt + 4 * (cause & 0xFFF)) & ~1
        else:
            core.pc = core.csr.get(0x305, 0) & ~0x3F

    # --- instruction hooks installed by the machine -------------------------------------------
    def on_mret(self, core):
        mcause = core.uc.reg_read(UC_RISCV_REG_MCAUSE)
        core.mintstatus = ((mcause >> 16) & 0xFF) << 24
    def on_ecall(self, core, addr):
        self.trap(core, 11, addr)
    def on_wfi(self, core, addr):
        core.pc = addr + 4
        if self.pending_for(core) is None:
            core.wfi = True
            core.uc.emu_stop()
