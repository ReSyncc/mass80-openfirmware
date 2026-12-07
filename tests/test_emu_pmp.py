"""Emulator: PMP (physical memory protection) faults, with a small synthetic program -- no firmware build needed.

Unicorn (QEMU 5.0) checks the PMP only when it refills a 4 KB TLB page, and for an instruction fetch it checks every
byte from the fetch address to the end of the page. ESP-IDF's PMP split puts the end of IRAM code and the start of
DRAM data in one page (aligned to the P4's 128-byte PMP grain only), so a fetch from the code just below that boundary
was refused whenever the page's TLB entry was cold -- an "Illegal instruction" panic in the emulator that the chip
never has (seen first on the imaging-fw test build, in esp_flash_write). emu/machine.py now judges a refused fetch by
the instruction's own bytes, as the chip does, and resolves it; real access faults keep their cause and mtval.

The program programs the PMP the way ESP-IDF's esp_cpu_configure_region_protection() does for IRAM/DRAM (entry 3 OFF
at the IRAM base, 4 TOR code end RX, 5 TOR DRAM end RW, all locked), with the code end inside a page:

    0x4ff00000  setup (PMP), store target           code
    0x4ff01000  launchers; a block that straddles   code
    0x4ff02000  F at 0x4ff024e0 | DATA at 0x4ff02500  code until BOUNDARY, then data   <- the shared page
    0x4ff03000  DATA_PAGE                            data only

Each scenario starts with a cold TLB (uc_ctl UC_CTL_TLB_FLUSH), as the firmware meets it after an eviction.
"""
import os, struct, sys
import pytest
from unicorn import UC_CTL_TLB_FLUSH, UC_CTL_IO_WRITE

sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
from emu.machine import Machine  # noqa: E402
from emu import soc  # noqa: E402
import fwimage  # noqa: E402  (tools/, put on sys.path by emu.machine)

BASE = 0x4FF00000
BOUNDARY = 0x4FF02500                     # _iram_text_end: 128-byte aligned, not 4 KB aligned
DRAM_HIGH = 0x4FFC0000
SETUP, HALT_SETUP = BASE, BASE + 0x200
STORE_TARGET = BASE + 0x800               # in a code page that the store's own page is not
L_CALL, L_CALL_HALT = BASE + 0x1000, BASE + 0x1004      # jalr ra, 0(a2); halt
L_STORE, L_STORE_HALT = BASE + 0x1100, BASE + 0x1104    # sw a0, 0(a1); halt
STRADDLE_BLOCK = BASE + 0x1FF0            # 7 x c.addi, then a 4-byte addi at 0x4ff01ffe running into the next page
F = BOUNDARY - 0x20                       # code in the shared page: c.addi a0, 1; c.jr ra
DATA_IN_SHARED = BOUNDARY + 0x10          # data in the shared page (holds c.jr ra: it would return if it ran)
DATA_PAGE = BASE + 0x3000                 # a page wholly in the data region (c.jr ra too)
MTVEC = BASE + 0x300
TOR, R, W, X, L = 0x08, 0x01, 0x02, 0x04, 0x80
A0, A1, A2, T0, T1, RA = 10, 11, 12, 5, 6, 1


# --- a few RV32 encodings ------------------------------------------------------------------------------------------
def i32(*ws): return b''.join(struct.pack('<I', w) for w in ws)
def i16(*hs): return b''.join(struct.pack('<H', h) for h in hs)
def lui(rd, imm20): return (imm20 & 0xFFFFF) << 12 | rd << 7 | 0x37
def addi(rd, rs1, imm): return (imm & 0xFFF) << 20 | rs1 << 15 | rd << 7 | 0x13
def li(rd, v): return [lui(rd, (v + 0x800) >> 12), addi(rd, rd, v - (((v + 0x800) >> 12) << 12))]
def csrrw(csr, rs1): return csr << 20 | rs1 << 15 | 1 << 12 | 0x73          # csrw csr, rs1
def csrrs(csr, rs1): return csr << 20 | rs1 << 15 | 2 << 12 | 0x73          # csrs csr, rs1
def pmp_entry(i, addr, cfg):
    """ESP-IDF's PMP_ENTRY_SET: csrw pmpaddr<i>, addr >> 2; csrs pmpcfg<i/4>, cfg << 8 * (i % 4)."""
    return li(T0, addr >> 2) + [csrrw(0x3B0 + i, T0)] + li(T0, cfg << (8 * (i % 4))) + [csrrs(0x3A0 + i // 4, T0)]
JALR_RA_A2 = 12 << 15 | RA << 7 | 0x67    # jalr ra, 0(a2)
SW_A0_A1 = A0 << 20 | A1 << 15 | 2 << 12 | 0x23   # sw a0, 0(a1)
ADDI_A0_1 = addi(A0, A0, 1)               # 4-byte addi a0, a0, 1
C_ADDI_A0_1, C_JR_RA, C_NOP = 0x0505, 0x8082, 0x0001

PMP_CFG = [(3, BASE, L), (4, BOUNDARY, TOR | R | X | L), (5, DRAM_HIGH, TOR | R | W | L)]


def image():
    mem = bytearray(0x4000)
    def put(addr, b): mem[addr - BASE:addr - BASE + len(b)] = b
    setup = [w for e in PMP_CFG for w in pmp_entry(*e)]
    assert SETUP + 4 * len(setup) <= HALT_SETUP
    put(SETUP, i32(*setup) + i32(*[addi(0, 0, 0)] * ((HALT_SETUP - SETUP) // 4 - len(setup))))
    put(HALT_SETUP, i16(C_NOP)); put(L_CALL, i32(JALR_RA_A2)); put(L_CALL_HALT, i16(C_NOP))
    put(L_STORE, i32(SW_A0_A1)); put(L_STORE_HALT, i16(C_NOP))
    put(STRADDLE_BLOCK, i16(*[C_ADDI_A0_1] * 7) + i32(ADDI_A0_1) + i16(C_JR_RA))
    put(F, i16(C_ADDI_A0_1, C_JR_RA))
    put(DATA_IN_SHARED, i16(C_JR_RA)); put(DATA_PAGE, i16(C_JR_RA))
    hdr = struct.pack('<BBBBI', 0xE9, 1, 0, 0, SETUP) + bytes(16)
    return fwimage.loads(hdr + struct.pack('<II', BASE, len(mem)) + bytes(mem))


class RecordingIntc:
    """Stands in for emu/periph/intc.py: records the exceptions delivered to the firmware's handler."""
    def __init__(self): self.traps = []
    def service(self, core): pass
    def pending_for(self, core): return None
    def trap(self, core, cause, epc, vectored=False, new_mil=None, tval=0):
        self.traps.append((cause, epc, tval)); core.pc = L_CALL_HALT


def machine():
    """The program after its PMP setup; hart 0 halted, hart 1 never started."""
    m = Machine(image(), soc.DEFAULT_ROM)
    def halt(core, a):
        core.pc = a; core.running = False; core.yield_quantum = True
    for a in (HALT_SETUP, L_CALL_HALT, L_STORE_HALT): m.trap(a, halt)
    c = m.cores[0]
    m.run(max_insn=200_000, until=lambda: not c.running)
    assert m.stop_reason is None and c.pc == HALT_SETUP
    return m


def launch(m, pc, **regs):
    """Run hart 0 from pc with a cold TLB until it halts (or faults); returns hart 0."""
    c = m.cores[0]
    c.uc.ctl(UC_CTL_TLB_FLUSH, UC_CTL_IO_WRITE)          # (this also empties QEMU's jump cache, not the blocks)
    for k, v in regs.items(): c.set_reg(k, v)
    c.pc = pc; c.running = True
    m.run(max_insn=200_000, until=lambda: not c.running)
    return c


def fixes(m): return m.trap_count.get('pmp fetch fix', 0)


# --- code in the page that also holds the start of data --------------------------------------------------------------
def test_code_below_the_boundary_runs_with_a_cold_tlb():
    """F is executable (entry 4) but [F, end of page) runs into the data entry: Unicorn refuses the refill, the chip
    runs F. Without the fix: 'exception 1' stops the run (or, with the firmware's handler, 'Illegal instruction')."""
    m = machine()
    c = launch(m, L_CALL, a0=41, a2=F, t0=0x1234, t1=0x5678)
    assert m.stop_reason is None
    assert c.pc == L_CALL_HALT and c.reg('a0') == 42
    assert fixes(m) == 1                                  # the false fault happened and was resolved
    assert (c.reg('t0'), c.reg('t1')) == (0x1234, 0x5678)  # the service stubs leave the hart's registers alone


def test_a_cached_block_running_into_the_shared_page():
    """A translated block in the page below whose last instruction straddles into the shared page: when it is found
    in the cache again, Unicorn checks its second page from that page's start to its end."""
    m = machine()
    c = launch(m, L_CALL, a0=0, a2=STRADDLE_BLOCK)        # translated with a warm TLB: no fault either way
    assert m.stop_reason is None and c.reg('a0') == 8
    c = launch(m, L_CALL, a0=0, a2=STRADDLE_BLOCK)        # the cached block, second page cold
    assert m.stop_reason is None
    assert c.pc == L_CALL_HALT and c.reg('a0') == 8
    assert fixes(m) >= 1


def test_every_resolved_fetch_is_counted_and_the_hart_goes_on():
    m = machine()
    for k in range(3):
        c = launch(m, L_CALL, a0=k, a2=F)
        assert m.stop_reason is None and c.reg('a0') == k + 1
    assert fixes(m) == 3


# --- what stays refused ---------------------------------------------------------------------------------------------
@pytest.mark.parametrize('target', [DATA_IN_SHARED, DATA_PAGE], ids=['data-in-shared-page', 'data-page'])
def test_executing_data_stops_the_run(target):
    m = machine()
    launch(m, L_CALL, a2=target)
    assert m.stop_reason and m.stop_reason.startswith('instruction access fault (PMP)'), m.stop_reason
    assert f'address {target:#010x}' in m.stop_reason
    assert m.cores[0].pc == target


@pytest.mark.parametrize('target', [DATA_IN_SHARED, DATA_PAGE], ids=['data-in-shared-page', 'data-page'])
def test_executing_data_reaches_the_firmware_as_an_instruction_access_fault(target):
    m = machine()
    m.intc, m.forward_faults = RecordingIntc(), True
    m.cores[0].csr[0x305] = MTVEC
    launch(m, L_CALL, a2=target)
    assert m.stop_reason is None
    assert m.intc.traps == [(1, target, target)]          # mcause 1, mepc, mtval = the fetch address


def test_a_store_to_code_is_a_store_access_fault():
    """Store to the code region (entry 4 is RX), cold TLB: mcause 7 with the store's address in mtval."""
    m = machine()
    launch(m, L_STORE, a0=0xDEADBEEF, a1=STORE_TARGET)
    assert m.stop_reason and m.stop_reason.startswith('store access fault (PMP)'), m.stop_reason
    assert f'address {STORE_TARGET:#010x}' in m.stop_reason
    m = machine()
    m.intc, m.forward_faults = RecordingIntc(), True
    m.cores[0].csr[0x305] = MTVEC
    launch(m, L_STORE, a0=0xDEADBEEF, a1=STORE_TARGET)
    assert m.intc.traps == [(7, L_STORE, STORE_TARGET)]
    assert m.r32(STORE_TARGET) != 0xDEADBEEF


# --- the pieces --------------------------------------------------------------------------------------------------------
def test_read_pmp_returns_what_the_firmware_programmed():
    from emu.machine import pmp_regions
    m = machine()
    cfg, addr = m.cores[0].read_pmp()
    for i, a, cf in PMP_CFG:
        assert (cfg[i], addr[i]) == (cf, a >> 2)
    assert pmp_regions(cfg, addr) == [(4, BASE, BOUNDARY, TOR | R | X | L), (5, BOUNDARY, DRAM_HIGH, TOR | R | W | L)]
    assert m.cores[1].read_pmp() == ([0] * 16, [0] * 16)  # per hart: hart 1 has none


def test_pmp_check_chip_and_unicorn():
    from emu.machine import pmp_regions, pmp_check, PMP_R, PMP_W, PMP_X
    cfg, addr = [0] * 16, [0] * 16
    for i, a, cf in PMP_CFG: cfg[i], addr[i] = cf, a >> 2
    cfg[0], addr[0] = 0x18 | L | R | W, (0x50000000 | 0x7FFFF) >> 2   # NAPOT 1 MB, RW
    rg = pmp_regions(cfg, addr)
    assert rg[0] == (0, 0x50000000, 0x50100000, 0x18 | L | R | W)
    assert pmp_check(rg, F, 2, PMP_X)                                    # the chip: the instruction's bytes
    assert not pmp_check(rg, F, 0, PMP_X, unicorn=True)                  # Unicorn's refill: to the end of the page
    assert pmp_check(rg, BOUNDARY - 0x1000, 0, PMP_X, unicorn=True)      # a page wholly in code
    assert not pmp_check(rg, BOUNDARY - 2, 4, PMP_X)                     # straddles code and data
    assert not pmp_check(rg, DATA_PAGE, 2, PMP_X) and pmp_check(rg, DATA_PAGE, 4, PMP_R | PMP_W)
    assert not pmp_check(rg, STORE_TARGET, 4, PMP_W) and pmp_check(rg, STORE_TARGET, 1, PMP_R)
    assert pmp_check(rg, 0x48000000, 4, PMP_X)                           # no entry: M-mode passes
    assert not pmp_check(rg, 0x48000000, 4, PMP_X, mode=0)               # ... U-mode does not
    assert pmp_check(rg, 0x500FFFFC, 4, PMP_W) and not pmp_check(rg, 0x500FFFFC, 8, PMP_W)
    cfg[4] &= ~L                                                         # unlocked: M-mode is not restricted
    assert pmp_check(pmp_regions(cfg, addr), STORE_TARGET, 4, PMP_W)


def test_block_tail():
    from emu.machine import block_tail
    page = 0x1000
    code = i16(*[C_ADDI_A0_1] * 2047) + i16(ADDI_A0_1 & 0xFFFF)          # a 4-byte instruction at the last halfword
    assert block_tail(code, page + 0xF00, page) == page + 0xFFE
    code = i16(*[C_ADDI_A0_1] * 2046) + i16(C_JR_RA, C_ADDI_A0_1)        # the block ends before the page does
    assert block_tail(code, page + 0xF00, page) is None
    code = i16(*[C_ADDI_A0_1] * 2048)                                    # ends exactly at the page end
    assert block_tail(code, page + 0xF00, page) is None
    assert block_tail(code, page, page) is None                          # more than 512 instructions: a new block


def test_mem_access_address():
    from emu.machine import mem_access_address
    m = Machine(image(), soc.DEFAULT_ROM)
    c = m.cores[0]
    scratch = BASE + 0x3800
    c.set_reg('a1', 0x4FF10000); c.set_reg('sp', 0x4FF20000); c.set_reg('s0', 0x4FF30000)
    cases = [
        (i32(SW_A0_A1), 0x4FF10000),                                     # sw a0, 0(a1)
        (i32((-8 & 0xFFF) << 20 | A1 << 15 | 2 << 12 | A0 << 7 | 0x03), 0x4FF0FFF8),   # lw a0, -8(a1)
        (i32((0x7E0 >> 5) << 25 | A0 << 20 | A1 << 15 | 2 << 12 | (0x7E0 & 31) << 7 | 0x23), 0x4FF107E0),  # sw a0, 2016(a1)
        (i32(1 << 27 | A0 << 20 | A1 << 15 | 2 << 12 | A0 << 7 | 0x2F), 0x4FF10000),   # amoswap.w a0, a0, (a1)
        (i16(0x4000 | 1 << 5 | (8 - 8) << 7 | (10 - 8) << 2), 0x4FF30040),  # c.lw a0, 64(s0)
        (i16(0xC000 | 1 << 10 | (8 - 8) << 7 | (10 - 8) << 2), 0x4FF30008),  # c.sw a0, 8(s0)
        (i16(0x4002 | A0 << 7 | 3 << 2 | 1 << 4), 0x4FF200C4),            # c.lwsp a0, 196(sp)
        (i16(0xC002 | 3 << 7 | 1 << 9 | A0 << 2), 0x4FF200C4),            # c.swsp a0, 196(sp)
        (i32(ADDI_A0_1), 0),                                             # no memory access
    ]
    for code, want in cases:
        m.write(scratch, code + b'\0\0')
        assert mem_access_address(c, scratch) == want, code.hex()
