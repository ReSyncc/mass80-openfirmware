"""m80emu core: dual-hart ESP32-P4 CPU model on top of Unicorn.

Design notes (learned the hard way):
  * Unicorn code hooks are avoided entirely.  They cost O(#hooks) per executed instruction in count mode and
    are silently skipped when an asynchronous stop is pending.  Instead, every place where the emulator has
    to intervene is turned into a *trap*: the first two bytes of the instruction are overwritten with
    c.unimp (0x0000), which raises an illegal-instruction exception that we service from UC_HOOK_INTR.
  * Unicorn's RISC-V core is QEMU 5: no CLIC, no Espressif CSRs.  Unknown CSR accesses trap naturally and are
    emulated in Python; mtvec/mret/wfi are trapped explicitly; interrupts are injected between quanta.
  * mhartid is hot (every FreeRTOS critical section), so `csrr rd, mhartid` is rewritten to
    `lw rd, -4(zero)` and each hart gets a private page at 0xFFFFF000 holding its id.
  * Both harts are separate Unicorn instances mapping the same host buffers; they run round-robin in
    fixed instruction quanta, which keeps runs fully deterministic.
  * Chip resets (esp_restart, watchdogs, power cycles) are modelled by rebuilding the machine *in place* between
    quanta: a device asks with request_reset() (from an MMIO write or a ticker, never from a read), run() finishes
    the current quantum and calls the reset hook emu/soc.py installed, which re-runs __init__ (fresh RAM, harts,
    peripherals) and re-assembles the SoC, carrying over what survives that kind of reset (flash, LP RAM, LP
    registers, board-level objects). The Machine object -- and with it every `kb.m` reference -- stays the same.
  * PMP (physical memory protection) is Unicorn's own: the firmware's pmpcfg/pmpaddr writes go straight to it and
    are enforced, but only when Unicorn refills a TLB page (4 KB), and for an instruction fetch it checks every byte
    from the fetch address to the end of the page (QEMU 5.0 passes size 0 for fetches). So a fetch from code in a
    page that also holds the start of a non-executable region (ESP-IDF's IRAM text end / DRAM start, aligned to the
    P4's 128-byte PMP grain, not to 4 KB) is refused whenever that page's TLB entry is cold, although the chip runs
    it. Such an instruction access fault is re-checked against the entries the firmware programmed (read back with
    csrr in a per-hart service stub, SERVICE_PAGE) for the instruction's own bytes, as the chip checks it; when the
    chip would allow it, the page's TLB entry is filled by a one-byte load from that page (also a service stub) and
    the fetch is retried (_fetch_fault). Real access faults (fetch, load, store) reach the firmware with their own
    cause and mtval when faults are forwarded, else they stop the run (_access_fault). What the emulated PMP does and
    does not model: re/FINDINGS.md section 5.1.
"""
import struct, sys, os, collections, ctypes, re, time as _time
from unicorn import *
from unicorn.riscv_const import *
from elftools.elf.elffile import ELFFile

sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..', 'tools'))
import fwimage

REGS = [UC_RISCV_REG_X0 + i for i in range(32)]
ABI = ['zero','ra','sp','gp','tp','t0','t1','t2','s0','s1','a0','a1','a2','a3','a4','a5','a6','a7',
       's2','s3','s4','s5','s6','s7','s8','s9','s10','s11','t3','t4','t5','t6']
REG_IDX = {n: i for i, n in enumerate(ABI)}

# (base, size, name)
RAM_REGIONS = [
    (0x30100000, 0x00002000, 'tcm'),
    (0x40000000, 0x04000000, 'flash_xip'),     # MMU-mapped external flash window
    (0x48000000, 0x04000000, 'psram_xip'),     # MMU-mapped PSRAM window
    (0x4FC00000, 0x00020000, 'hp_rom'),
    (0x4FF00000, 0x000C0000, 'hp_l2mem'),
    (0x50100000, 0x00010000, 'lp_rom_ram'),    # LP ROM @0x50100000, LP RAM @0x50108000
    (0x8FF00000, 0x000C0000, 'hp_l2mem_nc'),   # non-cached alias of hp_l2mem (same backing buffer)
]
MMIO_REGIONS = [
    (0x20000000, 0x00010000, 'clint'),
    (0x20800000, 0x00020000, 'clic'),
    (0x3FF00000, 0x00100000, 'cpu_periph'),    # cache, trace, bus monitor, TCM monitor...
    (0x50000000, 0x00100000, 'hp_periph'),
    (0x50110000, 0x00030000, 'lp_periph'),
]
HART_PAGE = 0xFFFFF000                         # per-hart private page; word at -4 holds mhartid
TRAP = b'\x00\x00'                             # c.unimp
MSTATUS_MIE, MSTATUS_MPIE = 1 << 3, 1 << 7

# --- PMP (see the header): Unicorn enforces the firmware's entries; these helpers judge a fault the way the chip would.
PMP_R, PMP_W, PMP_X, PMP_L = 0x01, 0x02, 0x04, 0x80
PRV_M = 3
PAGE = 0x1000                                  # Unicorn's TLB page
ACCESS_FAULTS = {1: 'instruction access fault', 5: 'load access fault', 7: 'store access fault'}   # intno = mcause
FETCH_FIX_LIMIT = 256                          # refused fetches at one address in a row, each resolved: an emulator bug
# Service stubs, in a private page per hart (outside every region ESP-IDF's PMP lists, so M-mode may run them):
# DUMP stores pmpcfg0-3 then pmpaddr0-15 at [t1]; WARM loads one byte from [t1] (which fills that page's TLB entry).
SERVICE_PAGE = 0xFFFFE000
_T0, _T1 = 5, 6
def _csrr(rd, csr): return csr << 20 | 2 << 12 | rd << 7 | 0x73
def _sw(rs2, off, rs1): return (off >> 5) << 25 | rs2 << 20 | rs1 << 15 | 2 << 12 | (off & 31) << 7 | 0x23
_DUMP = [w for k, csr in enumerate([0x3A0 + i for i in range(4)] + [0x3B0 + i for i in range(16)])
         for w in (_csrr(_T0, csr), _sw(_T0, 4 * k, _T1))]
_WARM = [_T1 << 15 | _T0 << 7 | 0x03]          # lb t0, 0(t1)
SVC_DUMP, SVC_WARM, SVC_DATA = SERVICE_PAGE, SERVICE_PAGE + 0x100, SERVICE_PAGE + 0x800


def pmp_regions(cfg, addr):
    """The active PMP entries in priority order as (index, lo, hi, cfg byte), [lo, hi) in bytes. cfg: 16 cfg bytes,
    addr: 16 pmpaddr values (address bits 33:2). Decoded as the RISC-V privileged spec says, at Unicorn's 4-byte
    granularity (the P4's is 128 bytes; ESP-IDF aligns its boundaries to it). OFF entries are left out."""
    out = []
    for i in range(16):
        c = cfg[i]; a = (c >> 3) & 3
        if a == 1:                             # TOR: [pmpaddr(i-1), pmpaddr(i))
            lo, hi = (addr[i - 1] << 2 if i else 0), addr[i] << 2
        elif a == 2:                           # NA4
            lo = addr[i] << 2; hi = lo + 4
        elif a == 3:                           # NAPOT: the trailing ones of pmpaddr give the size
            ones = ((addr[i] ^ (addr[i] + 1)) >> 1).bit_length()
            lo = (addr[i] & ~((1 << ones) - 1)) << 2; hi = lo + (8 << ones)
        else:
            continue
        out.append((i, lo, hi, c))
    return out


def pmp_check(regions, addr, size, priv, mode=PRV_M, unicorn=False):
    """Would an access of `size` bytes at addr needing `priv` (PMP_R / PMP_W / PMP_X) pass? The lowest-numbered entry
    that matches any byte decides: it must hold every byte, and a locked entry (or any entry outside M-mode) must
    grant priv; no entry matches: M-mode passes, other modes fail (unless there are no entries at all).
    unicorn=True reproduces Unicorn's test (QEMU 5.0 pmp_hart_has_privs) instead: only the first and the last byte are
    looked at, and size 0 -- what a TLB refill for an instruction fetch passes -- means "to the end of the page"."""
    if not regions: return True
    if size == 0: size = PAGE - (addr & (PAGE - 1))
    end = addr + size
    for _, lo, hi, c in regions:
        if unicorn:
            s, e = lo <= addr < hi, lo <= end - 1 < hi
            if s != e: return False
            if not s: continue
        else:
            if end <= lo or addr >= hi: continue
            if addr < lo or end > hi: return False
        if mode == PRV_M and not c & PMP_L: return True
        return c & priv == priv
    return mode == PRV_M


def insn_length(half):
    """Length in bytes of the RISC-V instruction whose first halfword is `half` (RV32 with C)."""
    return 4 if half & 3 == 3 else 2


def ends_block(half):
    """Whether Unicorn ends a translated block after the instruction whose first halfword is `half`: jumps,
    branches, SYSTEM (ecall, ebreak, mret, wfi, CSR access), FENCE.I, and c.unimp (the emulator's traps)."""
    if half & 3 == 3:
        op = half & 0x7F
        return op in (0x6F, 0x67, 0x63, 0x73) or (op == 0x0F and (half >> 12) & 7 == 1)
    q, f3 = half & 3, (half >> 13) & 7
    if half == 0: return True
    if q == 1: return f3 in (1, 5, 6, 7)      # C.JAL C.J C.BEQZ C.BNEZ
    return q == 2 and f3 == 4 and (half >> 2) & 31 == 0 and ((half >> 7) & 31 or (half >> 12) & 1)   # C.JR C.JALR C.EBREAK


def block_tail(code, start, base):
    """Address of the instruction at which a translated block starting at `start` crosses the end of `code` (the
    bytes from base to a page end), or None if the block ends first (QEMU 5 stops a block at a page end, at a
    control transfer, or after 512 instructions)."""
    a, end = start, base + len(code)
    for _ in range(512):
        if a >= end: return None
        half = code[a - base] | (code[a - base + 1] << 8 if a + 1 < end else 0)
        n = insn_length(half)
        if a + n > end: return a
        if ends_block(half): return None
        a += n
    return None


def mem_access_address(core, pc):
    """The data address of the load / store / AMO at pc (what mtval holds for its access fault), or 0 if it is none."""
    w = struct.unpack('<I', bytes(core.uc.mem_read(pc, 4)))[0]
    x = lambda r: core.uc.reg_read(REGS[r])
    sext = lambda v, bits: v - (1 << bits) if v >> (bits - 1) & 1 else v
    if w & 3 == 3:
        op, rs1 = w & 0x7F, (w >> 15) & 31
        if op in (0x03, 0x07): off = sext(w >> 20, 12)                              # LOAD, LOAD-FP
        elif op in (0x23, 0x27): off = sext((w >> 25) << 5 | (w >> 7) & 31, 12)    # STORE, STORE-FP
        elif op == 0x2F: off = 0                                                    # AMO, LR, SC
        else: return 0
        return (x(rs1) + off) & 0xFFFFFFFF
    w &= 0xFFFF
    q, f3 = w & 3, (w >> 13) & 7
    if q == 0 and f3 in (2, 3, 6, 7):          # C.LW C.FLW C.SW C.FSW: rs1', uimm[5:3|2|6]
        off = ((w >> 10) & 7) << 3 | ((w >> 6) & 1) << 2 | ((w >> 5) & 1) << 6
        return (x(8 + ((w >> 7) & 7)) + off) & 0xFFFFFFFF
    if q == 0 and f3 in (1, 5):                # C.FLD C.FSD: rs1', uimm[5:3|7:6]
        off = ((w >> 10) & 7) << 3 | ((w >> 5) & 3) << 6
        return (x(8 + ((w >> 7) & 7)) + off) & 0xFFFFFFFF
    if q == 2 and f3 in (2, 3):                # C.LWSP C.FLWSP: uimm[5|4:2|7:6]
        off = ((w >> 12) & 1) << 5 | ((w >> 4) & 7) << 2 | ((w >> 2) & 3) << 6
    elif q == 2 and f3 in (6, 7):              # C.SWSP C.FSWSP: uimm[5:2|7:6]
        off = ((w >> 9) & 0xF) << 2 | ((w >> 7) & 3) << 6
    elif q == 2 and f3 == 1:                   # C.FLDSP: uimm[5|4:3|8:6]
        off = ((w >> 12) & 1) << 5 | ((w >> 5) & 3) << 3 | ((w >> 2) & 7) << 6
    elif q == 2 and f3 == 5:                   # C.FSDSP: uimm[5:3|8:6]
        off = ((w >> 10) & 7) << 3 | ((w >> 7) & 7) << 6
    else:
        return 0
    return (x(2) + off) & 0xFFFFFFFF

class Bus:
    """MMIO dispatch. Devices register (base,size); everything else is RAM-backed and logged once."""
    def __init__(self, m):
        self.m = m
        self.devs = []            # (base, end, dev)
        self.shadow = {}          # addr -> value for unmodelled registers
        self.seen = collections.OrderedDict()
        self.read_or = {}         # addr -> bits forced to 1 on read (status/done flags)
        self.read_clr = {}        # addr -> bits forced to 0 on read (busy flags)
        self.write_hooks = {}     # addr -> fn(value) side effect for otherwise RAM-backed registers
        self.in_write = False
        self.read_hooks = {}      # addr -> fn() computed value for otherwise RAM-backed registers
    def add(self, base, size, dev):
        dev.base = base; dev.m = self.m
        self.devs.append((base, base + size, dev))
        return dev
    def find(self, addr):
        for b, e, d in self.devs:
            if b <= addr < e: return d
        return None
    def read(self, addr, size):
        self.m.mmio_recent.append((addr & ~3, self.m.cur.hartid))
        d = self.find(addr)
        if d: return d.read(addr - d.base, size) & ((1 << (8 * size)) - 1)
        a4 = addr & ~3
        h = self.read_hooks.get(a4)
        v = h() if h else (self.shadow.get(a4, 0) | self.read_or.get(a4, 0)) & ~self.read_clr.get(a4, 0)
        self._note('R', addr, v)
        return (v >> (8 * (addr & 3))) & ((1 << (8 * size)) - 1)
    def write(self, addr, size, val):
        self.in_write = True
        try: self._write(addr, size, val)
        finally: self.in_write = False
    def request_stop(self):
        """End the current quantum right after the store being serviced (only valid inside a write).
        Unicorn rewinds PC to the store instruction when stopped from an MMIO callback, so the run loop
        steps over it instead of letting it execute twice."""
        if self.in_write:
            c = self.m.cur; c.mmio_stop = True; c.uc.emu_stop()
    def _write(self, addr, size, val):
        d = self.find(addr)
        if d: return d.write(addr - d.base, size, val)
        a4 = addr & ~3
        if size == 4: self.shadow[a4] = val & 0xFFFFFFFF
        else:
            sh = 8 * (addr & 3); mask = ((1 << (8 * size)) - 1) << sh
            self.shadow[a4] = (self.shadow.get(a4, 0) & ~mask) | ((val << sh) & mask)
        self._note('W', addr, val)
        h = self.write_hooks.get(a4)
        if h: h(self.shadow[a4])
    def _note(self, kind, addr, val):
        key = (kind, addr & ~3)
        if key not in self.seen:
            self.seen[key] = val
            if self.m.trace_mmio:
                print(f"[mmio] {kind} {addr:#010x} val={val:#x}", file=sys.stderr)

class Device:
    name = 'dev'
    def __init__(self): self.reg = {}
    def read(self, off, size): return self.reg.get(off & ~3, 0) >> (8 * (off & 3))
    def write(self, off, size, val):
        if size == 4: self.reg[off] = val & 0xFFFFFFFF
        else:
            a = off & ~3; sh = 8 * (off & 3); mask = ((1 << (8 * size)) - 1) << sh
            self.reg[a] = (self.reg.get(a, 0) & ~mask) | ((val << sh) & mask)

class Core:
    """One RISC-V hart: a Unicorn instance mapping the machine's shared RAM buffers."""
    def __init__(self, m, hartid):
        self.m = m; self.hartid = hartid
        self.uc = Uc(UC_ARCH_RISCV, UC_MODE_RISCV32)
        self.csr = {}
        self.mintstatus = 0
        self.running = False
        self.stop_reason = None
        self.wfi = False
        self.yield_quantum = False
        self.trapped = False
        self.pc_count = collections.Counter()
        self.irq_kick = False
        self.mmio_stop = False
        self.stalled = False
        self.cyc_bump = 0
        self.pc_hist = collections.deque(maxlen=64)
        self.in_service = False   # a service stub is running (nested emu_start); its exceptions end it
        self.service_fault = None
        self.fetch_fix = None     # (pc, n): n refused fetches at pc resolved in a row (FETCH_FIX_LIMIT)
        for base, size, _ in RAM_REGIONS:
            self.uc.mem_map_ptr(base, size, UC_PROT_ALL, m.ram[base])
        for base, size, _ in MMIO_REGIONS:
            self.uc.mmio_map(base, size, self._mmio_r, base, self._mmio_w, base)
        self.uc.mem_map(HART_PAGE, 0x1000, UC_PROT_READ)
        self.uc.mem_write(HART_PAGE + 0xFFC, struct.pack('<I', hartid))
        self.uc.mem_map(SERVICE_PAGE, 0x1000, UC_PROT_ALL)
        self.uc.mem_write(SVC_DUMP, struct.pack(f'<{len(_DUMP)}I', *_DUMP))
        self.uc.mem_write(SVC_WARM, struct.pack(f'<{len(_WARM)}I', *_WARM))
        self.uc.hook_add(UC_HOOK_MEM_UNMAPPED, self._unmapped)
        self.uc.hook_add(UC_HOOK_INTR, self._intr)
    @property
    def pc(self): return self.uc.reg_read(UC_RISCV_REG_PC)
    @pc.setter
    def pc(self, v): self.uc.reg_write(UC_RISCV_REG_PC, v)
    def reg(self, name): return self.uc.reg_read(REGS[REG_IDX[name]])
    def set_reg(self, name, v): self.uc.reg_write(REGS[REG_IDX[name]], v & 0xFFFFFFFF)
    def dump(self):
        out = [f"hart{self.hartid} pc={self.pc:#010x} ({self.m.symname(self.pc)})"]
        for i in range(1, 32):
            out.append(f"{ABI[i]}={self.uc.reg_read(REGS[i]):08x}")
        return ' '.join(out)
    def _mmio_r(self, uc, off, size, base): return self.m.bus.read(base + off, size)
    def _mmio_w(self, uc, off, size, val, base): self.m.bus.write(base + off, size, val)
    def _unmapped(self, uc, access, addr, size, value, _):
        self.stop_reason = f"unmapped access type={access} addr={addr:#x} size={size} val={value:#x} | {self.dump()}"
        return False
    def _intr(self, uc, intno, _):
        self.m.on_exception(self, intno)

    def csr_read(self, num):
        if num == 0xF14: return self.hartid
        if num in (0x346, 0xFB1): return self.mintstatus
        if num in (0xB00, 0xB02, 0xC00, 0xC01, 0xC02, 0x7E2):          # 360 MHz cycle counter derived from virtual time
            self.cyc_bump += 64
            return (self.m.time_ns * 360 // 1000 + self.cyc_bump) & 0xFFFFFFFF
        return self.csr.get(num, 0)
    def csr_write(self, num, val):
        self.csr[num] = val & 0xFFFFFFFF
    def emulate_csr(self, addr, w):
        f3 = (w >> 12) & 7; rd = (w >> 7) & 31; rs1 = (w >> 15) & 31; num = w >> 20
        old = self.csr_read(num)
        src = rs1 if f3 & 4 else self.uc.reg_read(REGS[rs1])
        op = f3 & 3
        if op == 1: self.csr_write(num, src)
        elif rs1 != 0:
            self.csr_write(num, (old | src) if op == 2 else (old & ~src))
        if rd: self.uc.reg_write(REGS[rd], old)
        self.pc = addr + 4

    # ---- service stubs (SERVICE_PAGE): run inside this hart's Unicorn, e.g. from an exception callback
    def service(self, entry, n, t1):
        """Run the n-instruction service stub at `entry` with t1 = t1; t0, t1 and pc are restored afterwards.
        False if the stub raised an exception (e.g. a PMP entry that covers SERVICE_PAGE)."""
        uc = self.uc
        saved = [uc.reg_read(r) for r in (REGS[_T0], REGS[_T1], UC_RISCV_REG_PC)]
        uc.reg_write(REGS[_T1], t1)
        self.in_service, self.service_fault = True, None
        try:
            uc.emu_start(entry, entry + 4 * n, count=n)   # count > 0: count=0 would drop every translated block
        except UcError as e:
            self.service_fault = f'UcError {e}'
        finally:
            self.in_service = False
            for r, v in zip((REGS[_T0], REGS[_T1], UC_RISCV_REG_PC), saved): uc.reg_write(r, v)
        return self.service_fault is None
    def read_pmp(self):
        """(16 pmpcfg bytes, 16 pmpaddr values) as this hart's Unicorn holds them, or None if they cannot be read."""
        if not self.service(SVC_DUMP, len(_DUMP), SVC_DATA): return None
        raw = struct.unpack('<20I', bytes(self.uc.mem_read(SVC_DATA, 80)))
        return [(raw[i // 4] >> (8 * (i % 4))) & 0xFF for i in range(16)], list(raw[4:])
    def warm_page(self, addr):
        """Fill the TLB entry of addr's page with a one-byte load from addr (the PMP check is exact for loads)."""
        return self.service(SVC_WARM, len(_WARM), addr)

class Machine:
    def __init__(self, fw_path, rom_path, trace_mmio=False, ncores=2):
        """fw_path: an app image file, or an already parsed fwimage.Image (e.g. the app found in a flash dump)."""
        self.fw_path, self.rom_path, self.ncores = fw_path, rom_path, ncores
        self.trace_mmio = trace_mmio
        self.reset_request = None # (kind, reason code, why) set by request_reset(); served between quanta
        self.reset_hook = None    # fn(machine, kind, reason, why): installed by emu/soc.py
        self.halted = False       # no hart runs (ROM download mode); virtual time still advances
        self.forward_faults = getattr(self, 'forward_faults', False)
        self.img = fw_path if isinstance(fw_path, fwimage.Image) else fwimage.load(fw_path)
        self.bus = Bus(self)
        self.symbols = {}         # addr -> name (ROM + recovered)
        self.sym_by_name = {}
        self.sym_size = {}
        self.insn_count = 0
        self.traps = {}           # addr -> fn(core, addr): python emulation of the instruction/function there
        self.orig = {}            # addr -> original bytes replaced by a patch (trap or rewrite)
        self.patched = {}         # addr -> bytes currently patched in (re-applied when flash pages are remapped)
        self.intc = None
        self.time_ns = 0
        self.ns_per_insn = 10     # virtual clock rate: 100 MIPS (real chip: ~360 MHz); deterministic
        self.tickers = []
        self.trap_count = collections.Counter()
        self.mmio_recent = collections.deque(maxlen=32)
        self.ram = {base: (ctypes.c_ubyte * size)() for base, size, _ in RAM_REGIONS if base != 0x8FF00000}
        self.ram[0x8FF00000] = self.ram[0x4FF00000]
        self.cores = [Core(self, i) for i in range(ncores)]
        self.cur = self.cores[0]
        self.uc = self.cur.uc     # memory accessor (RAM is shared between harts)
        self._load_rom(rom_path)
        for s in self.img.segments:
            self.uc.mem_write(s.vaddr, s.data)
        c0 = self.cores[0]
        c0.pc = self.img.entry
        c0.set_reg('sp', 0x4FF3CFC0)   # ROM pro-cpu stack top, as left by the 2nd stage bootloader
        c0.running = True

    # ---- loading / patching
    def _load_rom(self, path):
        f = ELFFile(open(path, 'rb'))
        for sec in f.iter_sections():
            if sec['sh_type'] == 'SHT_PROGBITS' and sec['sh_size'] and 0x4FC00000 <= sec['sh_addr'] < 0x4FC20000:
                self.uc.mem_write(sec['sh_addr'], sec.data())
        for sym in f.get_section_by_name('.symtab').iter_symbols():
            if sym.name and sym['st_info']['type'] in ('STT_FUNC', 'STT_OBJECT', 'STT_NOTYPE') and sym['st_value']:
                self.symbols.setdefault(sym['st_value'], sym.name)
                self.sym_size[sym['st_value']] = max(self.sym_size.get(sym['st_value'], 0), sym['st_size'])
                self.sym_by_name[sym.name] = sym['st_value']

    def patch(self, addr, data):
        if addr not in self.orig: self.orig[addr] = bytes(self.uc.mem_read(addr, len(data)))
        self.patched[addr] = data
        self.uc.mem_write(addr, data)
    def trap(self, addr, fn):
        """Service the instruction at addr from python: fn(core, addr) must set the new PC."""
        self.traps[addr] = fn
        self.patch(addr, TRAP)
    def reapply_patches(self, lo, hi):
        """Called after [lo,hi) was overwritten wholesale (flash page remap)."""
        for a, d in self.patched.items():
            if lo <= a < hi: self.uc.mem_write(a, d)
        self.flush_code(lo, hi - lo)
    def flush_code(self, addr, size):
        for c in self.cores:
            try: c.uc.ctl_remove_cache(addr, addr + size)
            except UcError: pass

    def install_cpu_patches(self):
        """Scan executable regions once and patch privileged instructions Unicorn cannot run faithfully."""
        ranges = [(s.vaddr, s.data) for s in self.img.segments if s.vaddr == 0x40000020 or (s.vaddr >> 24) in (0x4F, 0x30)]
        ranges.append((0x4FC00000, bytes(self.uc.mem_read(0x4FC00000, 0x1CA80))))
        # Segments that follow each other in memory are scanned as one range: the image tool may split one section into
        # two segments, and a 4-byte instruction across that boundary (e.g. a csrr mhartid at the end of the first)
        # would otherwise be seen by neither scan.
        joined = []
        for va, d in sorted(ranges, key=lambda r: r[0]):
            if joined and joined[-1][0] + len(joined[-1][1]) == va:
                joined[-1] = (joined[-1][0], joined[-1][1] + d)
            else:
                joined.append((va, d))
        ranges = joined
        stats = collections.Counter()
        for va, d in ranges:
            for o in range(0, len(d) - 3, 2):
                w = struct.unpack_from('<I', d, o)[0]
                a = va + o
                if w & 0xFFFFF07F == 0xF1402073:              # csrr rd, mhartid -> lw rd, -4(zero)
                    self.patch(a, struct.pack('<I', 0xFFC02003 | (w & 0xF80))); stats['mhartid'] += 1
                elif w == 0x30200073:
                    self.trap(a, self._mret); stats['mret'] += 1
                elif w == 0x10500073:
                    self.trap(a, self._wfi); stats['wfi'] += 1
                elif w & 0x7F == 0x73 and (w >> 12) & 3 and (w >> 20) in (0xB00, 0xB02, 0xC00, 0xC01, 0xC02, 0x7E2):
                    # cycle/instret counters: Unicorn would return host ticks (non-deterministic)
                    self.trap(a, lambda core, addr, w=w: core.emulate_csr(addr, w)); stats['cycle'] += 1
                elif w & 0x7F == 0x73 and (w >> 12) & 3 and (w >> 20) == 0x305:
                    self.trap(a, lambda core, addr, w=w: core.emulate_csr(addr, w)); stats['mtvec'] += 1
        return stats

    def _mret(self, core, addr):
        uc = core.uc
        mstatus = uc.reg_read(UC_RISCV_REG_MSTATUS)
        mpie = (mstatus >> 7) & 1
        uc.reg_write(UC_RISCV_REG_MSTATUS, (mstatus & ~MSTATUS_MIE) | (mpie << 3) | MSTATUS_MPIE)
        core.mintstatus = ((uc.reg_read(UC_RISCV_REG_MCAUSE) >> 16) & 0xFF) << 24
        core.pc = uc.reg_read(UC_RISCV_REG_MEPC)
    def _wfi(self, core, addr):
        core.pc = addr + 4
        if self.intc is None or self.intc.pending_for(core) is None:
            core.wfi = True

    # ---- helpers (operate on the currently executing hart)
    @property
    def pc(self): return self.cur.pc
    def reg(self, name): return self.cur.reg(name)
    def set_reg(self, name, v): self.cur.set_reg(name, v)
    def r32(self, a): return struct.unpack('<I', self.uc.mem_read(a, 4))[0]
    def w32(self, a, v): self.uc.mem_write(a, struct.pack('<I', v & 0xFFFFFFFF))
    def read(self, a, n): return bytes(self.uc.mem_read(a, n))
    def write(self, a, b): self.uc.mem_write(a, bytes(b))
    def cstr(self, a, n=256):
        b = bytes(self.uc.mem_read(a, n)); i = b.find(b'\0')
        return b[:i if i >= 0 else n].decode('utf-8', 'replace')
    def add_symbols(self, mapping):
        for addr, name in mapping.items():
            self.symbols[addr] = name; self.sym_by_name.setdefault(name, addr)
        self._sym_sorted = None
    def symname(self, a):
        import bisect
        if getattr(self, '_sym_sorted', None) is None:
            self._sym_sorted = sorted(k for k in self.symbols if 0x30000000 <= k < 0x50200000)
        i = bisect.bisect_right(self._sym_sorted, a) - 1
        if i >= 0 and a - self._sym_sorted[i] < 0x4000:
            base = self._sym_sorted[i]
            return f"{self.symbols[base]}+{a - base:#x}"
        return f"{a:#x}"
    def dump(self): return self.cur.dump()
    @property
    def stop_reason(self):
        for c in self.cores:
            if c.stop_reason: return c.stop_reason
        return None

    def on_exception(self, core, intno):
        self.cur = core
        core.trapped = True
        fault = (core.pc - 4) & 0xFFFFFFFF        # Unicorn reports faulting pc + 4
        if core.in_service:                       # inside a service stub: it failed, service() reports it
            core.service_fault = f'exception {intno} at {fault:#x}'
            core.uc.emu_stop(); return
        if intno in ACCESS_FAULTS:                # PMP: before the traps (a refused fetch at a trap address is no trap)
            self._access_fault(core, intno, fault)
            core.uc.emu_stop(); return
        core.fetch_fix = None
        h = self.traps.get(fault)
        if h is not None:
            self.trap_count[fault] += 1
            h(core, fault)
        else:
            try: w = struct.unpack('<I', core.uc.mem_read(fault, 4))[0]
            except UcError: w = 0
            if w == 0x00000073 and self.intc:                              # ecall
                self.intc.trap(core, 11, fault)
            elif w & 0x7F == 0x73 and (w >> 12) & 3:                       # CSR Unicorn does not implement
                self.trap_count['csr'] += 1
                core.emulate_csr(fault, w)
            elif w & 0xFFFF == 0 and self.forward_faults and self.intc and core.csr.get(0x305):
                # c.unimp = ESP-IDF's panic_abort() (abort(), assert, ESP_ERROR_CHECK): with forward_faults the
                # firmware's own panic handler runs (prints, then esp_restart_noos() resets the chip)
                self.trap_count['abort->fw'] += 1
                self.intc.trap(core, 2, fault, tval=0)
            elif w & 0xFFFF == 0 or not self.intc or not core.csr.get(0x305):
                core.pc = fault                                            # c.unimp: abort()/panic marker
                core.stop_reason = f"exception {intno} insn={w:#010x} | {core.dump()}"
            else:                                                          # e.g. lazy FPU enable: let the firmware handle it
                self.trap_count['illegal->fw'] += 1
                if self.trace_mmio:
                    print(f"[emu] forwarding illegal-instruction exception to firmware: insn={w:#010x} at {self.symname(fault)} hart{core.hartid}", flush=True)
                # Espressif EXT_ILL CSR (0x7F0) tells the handler why: bit0 = FPU instruction while FPU is off
                if w & 0x7F in (0x53, 0x43, 0x47, 0x4B, 0x4F, 0x07, 0x27) or (w & 3 != 3 and (w & 0x6003) in (0x6000, 0x6002)):
                    core.csr[0x7F0] = core.csr.get(0x7F0, 0) | 1
                self.intc.trap(core, 2, fault, tval=w if w & 3 == 3 else w & 0xFFFF)
        core.uc.emu_stop()

    def _access_fault(self, core, cause, pc):
        """Unicorn raised an access fault (a PMP refusal; intno = mcause 1, 5 or 7) for the instruction at pc. A refused
        fetch the chip would allow is resolved (_fetch_fault); a real fault goes to the firmware's handler with its
        cause and mtval when faults are forwarded (faults='firmware'), else it stops the run, like abort()."""
        if cause == 1:
            tval = self._fetch_fault(core, pc)
            if tval is None or core.stop_reason: return
        else:
            tval = mem_access_address(core, pc)
        self.trap_count[ACCESS_FAULTS[cause]] += 1
        if self.forward_faults and self.intc and core.csr.get(0x305):
            self.intc.trap(core, cause, pc, tval=tval)
        else:
            core.pc = pc
            core.stop_reason = (f"{ACCESS_FAULTS[cause]} (PMP) at {self.symname(pc)}, address {tval:#010x} "
                                f"| {core.dump()}")

    def _fetch_fault(self, core, pc):
        """Unicorn refused the instruction fetch for the block starting at pc: a TLB refill whose PMP check covered a
        page from its fetch address to its end -- pc's page, or the next one when the block's last instruction
        straddles into it (a cached block's second page is checked from its start). Judged as the chip judges it --
        the instruction's own bytes against the entries the firmware programmed --; when the chip would run it, the
        refused page's TLB entry is filled and None is returned (the hart fetches pc again), else the faulting
        address (mtval)."""
        pmp = core.read_pmp()
        if pmp is None: return pc
        regions = pmp_regions(*pmp)
        mode = core.uc.reg_read(UC_RISCV_REG_PRIV)
        page = pc & ~(PAGE - 1); nxt = page + PAGE
        code = bytes(core.uc.mem_read(page, PAGE))
        cands = []                               # (page refused by Unicorn, instruction the chip checks, its size)
        if not pmp_check(regions, pc, 0, PMP_X, mode, unicorn=True):
            cands.append((page, pc, insn_length(code[pc - page])))
        tail = block_tail(code, pc, page)
        if tail is not None and not pmp_check(regions, nxt, 0, PMP_X, mode, unicorn=True):
            cands.append((nxt, tail, 4))
        ok = [c for c in cands if pmp_check(regions, c[1], c[2], PMP_X, mode)]
        bad = [c for c in cands if c not in ok]
        again = core.fetch_fix is not None and core.fetch_fix[0] == pc
        if not ok or (bad and again):            # the chip refuses it too (or nothing explains Unicorn's refusal)
            return max(bad[0][0], bad[0][1]) if bad else pc
        for target, insn, _ in ok:               # a byte of the refused page that a load may read
            for a in [max(insn, target), target] + [lo for _, lo, _, _ in regions if target <= lo < target + PAGE]:
                if target <= a < target + PAGE and pmp_check(regions, a, 1, PMP_R, mode): break
            else:
                return max(insn, target)
            if not core.warm_page(a): return max(insn, target)
        n = core.fetch_fix[1] + 1 if again else 1
        if n > FETCH_FIX_LIMIT:
            core.pc = pc
            core.stop_reason = (f"emulator: the fetch at {self.symname(pc)} is still refused by Unicorn's PMP check after "
                                f"{FETCH_FIX_LIMIT} TLB refills, although the firmware's PMP entries allow it | {core.dump()}")
            return pc
        core.fetch_fix = (pc, n)
        self.trap_count['pmp fetch fix'] += 1
        core.pc = pc
        return None

    def tracepoint(self, addr, fn):
        """Call fn(machine) whenever execution reaches addr, then run the original instruction."""
        orig = bytes(self.uc.mem_read(addr, 2)) if addr not in self.orig else self.orig[addr][:2]
        def h(core, a):
            fn(self)
            core.uc.mem_write(a, orig); core.uc.ctl_remove_cache(a, a + 2)
            try: core.uc.emu_start(a, 0xFFFFFFFF, count=1)
            finally:
                core.uc.mem_write(a, TRAP); core.uc.ctl_remove_cache(a, a + 2)
        self.trap(addr, h)

    def hle(self, addr, fn):
        """Replace the function at addr by python fn(machine); returns to ra afterwards."""
        def h(core, a):
            fn(self)
            core.pc = core.reg('ra') & ~1
        self.trap(addr, h)

    def stub_rom(self, pattern, retval=0):
        """Turn matching ROM functions into `li a0, retval; ret`. Functions too small to hold the stub
        are left alone (their real code is trivial anyway)."""
        n = 0
        if -32 <= retval < 32: code = struct.pack('<HH', 0x4501 | ((retval & 0x1F) << 2) | ((retval & 0x20) << 7), 0x8082)
        else: code = struct.pack('<IH', 0x00000513 | ((retval & 0xFFF) << 20), 0x8082)
        for name, addr in self.sym_by_name.items():
            if re.fullmatch(pattern, name) and 0x4FC00000 <= addr < 0x4FC1CA80 and addr not in self.traps \
                    and self.sym_size.get(addr, 0) >= len(code):
                self.patch(addr, code); n += 1
        return n

    def unpatch(self, addr):
        if addr in self.patched:
            del self.patched[addr]; self.traps.pop(addr, None)
            self.uc.mem_write(addr, self.orig.pop(addr))

    def start_core(self, idx, pc, sp):
        c = self.cores[idx]
        c.pc = pc; c.set_reg('sp', sp); c.running = True

    # ---- chip resets
    @property
    def reset_count(self): return len(getattr(self, 'resets', ()))

    def request_reset(self, kind, reason, why):
        """Ask for a chip reset: kind 'cpu' | 'system' | 'rtc' | 'power', reason = the ROM reset-cause code the
        next boot reads (soc/reset_reasons.h). Served by run() after the current quantum; the first request wins.
        Only from an MMIO *write* or a ticker (a read cannot stop a quantum safely)."""
        if self.reset_request is None:
            self.reset_request = (kind, reason, why)
        if self.bus.in_write: self.bus.request_stop()

    def apply_reset(self):
        """Serve a pending reset now (between quanta only). Returns True if one was applied."""
        if self.reset_request is None: return False
        kind, reason, why = self.reset_request
        self.reset_request = None
        if self.reset_hook is None: raise RuntimeError(f'chip reset requested ({why}) but no reset hook installed')
        self.reset_hook(self, kind, reason, why)
        return True

    def run(self, max_insn=None, chunk=20_000, wall=None, until=None):
        """Round-robin the harts in fixed instruction quanta (deterministic).
        Stops on: fault, max_insn executed, wall seconds elapsed, or until() returning True. Chip resets requested
        meanwhile are applied between quanta and the run goes on with the rebooted chip."""
        t_end = _time.time() + wall if wall else None
        start = self.insn_count
        while not self.stop_reason:
            if self.reset_request is not None: self.apply_reset()
            if max_insn is not None and self.insn_count - start >= max_insn: break
            if t_end and _time.time() > t_end: break
            if until and until(): break
            ran = False
            for c in self.cores:
                if self.reset_request is not None: break
                if not c.running or c.stalled or self.halted: continue
                self.cur = c
                if self.intc: self.intc.service(c)
                if c.wfi: continue
                ran = True
                c.yield_quantum = False
                # A trap ends emu_start early, so re-enter until one call runs its full count (or the hart
                # blocks/yields).  Bounded so a trap storm cannot starve the other hart.
                for _ in range(64):
                    c.trapped = False; c.irq_kick = False; c.mmio_stop = False
                    if self.intc: self.intc.service(c)
                    try:
                        c.uc.emu_start(c.pc, 0xFFFFFFFF, count=chunk)
                    except UcError as e:
                        if not c.stop_reason:
                            c.stop_reason = f"UcError {e} | {c.dump()}"
                    if c.mmio_stop:
                        c.mmio_stop = False
                        pc = c.pc; c.pc = pc + (4 if c.uc.mem_read(pc, 1)[0] & 3 == 3 else 2)
                    if not (c.trapped or c.irq_kick) or c.wfi or c.yield_quantum or c.stop_reason \
                            or self.reset_request is not None: break
                c.pc_hist.append(c.pc); c.pc_count[c.pc] += 1
                if c.stop_reason: break
            self.insn_count += chunk
            if ran:
                self.time_ns += chunk * self.ns_per_insn
            else:
                # every hart is idle in WFI: jump the virtual clock to the next timer event
                nxt = min((t for t in (tk.next_event_ns() for tk in self.tickers if hasattr(tk, 'next_event_ns')) if t is not None), default=None)
                self.time_ns = max(self.time_ns + 1000, nxt if nxt is not None else self.time_ns + 1_000_000)
            for tk in self.tickers: tk.tick()
        self.cur = next((c for c in self.cores if c.stop_reason), self.cores[0])
        return self.stop_reason
