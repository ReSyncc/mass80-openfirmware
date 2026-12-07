#!/usr/bin/env python3
"""Recover function symbols for the stripped smartKeyboard firmware.

Method (see README-style notes at the bottom of --help):
  1. bytes     - every function of each reference ELF (built with -Wl,--emit-relocs so
                 that every address-dependent field is known exactly) is turned into a
                 masked byte signature and searched in the firmware code regions.
                 Only signatures that are unique on BOTH sides are accepted.
  2. callgraph - for every accepted pair the relocated fields (calls, tail calls,
                 lui/addi and auipc/addi address pairs) are decoded on both sides, which
                 yields ref-address -> firmware-address votes.  Consistent votes name
                 callees / function pointers (and data objects), iterated to a fixpoint.
                 Functions that are not byte-identical are aligned instruction-wise.
  3. string    - functions referencing the same unique string literal (log format,
                 assert expression, __func__ ...) are paired and verified by an
                 instruction-level similarity score.

usage: symmatch.py [--fw smartKeyboard_260302.bin] [--ref a.elf --ref b.elf ...] [--out re]
"""
import sys, os, struct, json, argparse, bisect, collections, difflib, glob

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fwimage

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
M32 = 0xffffffff


def sx(v, bits):
    return v - (1 << bits) if v & (1 << (bits - 1)) else v


# ----------------------------------------------------------------------------- memory
class Mem:
    """Sparse little-endian memory made of (base, bytes) chunks."""

    def __init__(self, chunks):
        self.chunks = sorted(chunks, key=lambda c: c[0])
        self.bases = [c[0] for c in self.chunks]

    def find(self, a):
        i = bisect.bisect_right(self.bases, a) - 1
        if i >= 0:
            b, d = self.chunks[i]
            if a < b + len(d):
                return b, d
        return None

    def read(self, a, n):
        c = self.find(a)
        if not c:
            return None
        o = a - c[0]
        r = c[1][o:o + n]
        return r if len(r) == n else None

    def u16(self, a):
        r = self.read(a, 2)
        return r[0] | r[1] << 8 if r else None

    def u32(self, a):
        r = self.read(a, 4)
        return struct.unpack('<I', r)[0] if r else None

    def cstr(self, a, maxlen=400):
        c = self.find(a)
        if not c:
            return None
        o = a - c[0]
        e = c[1].find(b'\0', o, o + maxlen)
        if e < 0:
            return None
        return c[1][o:e]


def is_text(b, minlen=5):
    if b is None or len(b) < minlen:
        return False
    for ch in b:
        if ch < 0x20 and ch not in (9, 10, 13, 27):
            return False
    return True


# ----------------------------------------------------------------------------- decoders
def cj_imm(w):
    v = ((w >> 12) & 1) << 11 | ((w >> 11) & 1) << 4 | ((w >> 9) & 3) << 8 | ((w >> 8) & 1) << 10 | \
        ((w >> 7) & 1) << 6 | ((w >> 6) & 1) << 7 | ((w >> 3) & 7) << 1 | ((w >> 2) & 1) << 5
    return sx(v, 12)


def j_imm(w):
    v = ((w >> 31) & 1) << 20 | ((w >> 21) & 0x3ff) << 1 | ((w >> 20) & 1) << 11 | ((w >> 12) & 0xff) << 12
    return sx(v, 21)


def dec_xfer(m, pc):
    """Decode a direct call / jump at pc -> (target, links, length) or None."""
    lo = m.u16(pc)
    if lo is None:
        return None
    if lo & 3 != 3:
        if lo & 3 == 1 and (lo >> 13) in (1, 5):
            return (pc + cj_imm(lo)) & M32, (lo >> 13) == 1, 2
        return None
    w = m.u32(pc)
    if w is None:
        return None
    op = w & 0x7f
    if op == 0x6f:
        return (pc + j_imm(w)) & M32, ((w >> 7) & 31) == 1, 4
    if op == 0x17:
        w2 = m.u32(pc + 4)
        rd = (w >> 7) & 31
        if w2 is not None and (w2 & 0x7f) == 0x67 and ((w2 >> 15) & 31) == rd:
            return (pc + sx(w & 0xfffff000, 32) + sx(w2 >> 20, 12)) & M32, ((w2 >> 7) & 31) == 1, 8
    return None


def dec_pair(m, pc_hi, pc_lo):
    """Decode lui/auipc/c.lui at pc_hi combined with the I/S-type at pc_lo -> address."""
    lo = m.u16(pc_hi)
    if lo is None:
        return None
    if lo & 3 != 3:
        if lo & 3 == 1 and (lo >> 13) == 3 and ((lo >> 7) & 31) not in (0, 2):
            hi = sx(((lo >> 12) & 1) << 5 | ((lo >> 2) & 31), 6) << 12
        else:
            return None
    else:
        w = m.u32(pc_hi)
        if w is None:
            return None
        if w & 0x7f == 0x37:
            hi = sx(w & 0xfffff000, 32)
        elif w & 0x7f == 0x17:
            hi = pc_hi + sx(w & 0xfffff000, 32)
        else:
            return None
    w = m.u32(pc_lo)
    if w is None or w & 3 != 3:
        return None
    op = w & 0x7f
    if op in (0x13, 0x03, 0x07, 0x67):
        l = sx(w >> 20, 12)
    elif op in (0x23, 0x27):
        l = sx((w >> 25) << 5 | ((w >> 7) & 31), 12)
    else:
        return None
    return (hi + l) & M32


def tokenize(m, start, end):
    """Position independent instruction tokens for [start, end) -> (tokens, offsets)."""
    c = m.find(start)
    if not c:
        return [], []
    base, d = c
    end = min(end, base + len(d))
    toks, offs = [], []
    taint = set()
    pc = start
    while pc + 2 <= end:
        o = pc - base
        lo = d[o] | d[o + 1] << 8
        n = 2
        if lo & 3 == 3:
            if pc + 4 > end:
                break
            w = lo | d[o + 2] << 16 | d[o + 3] << 24
            n = 4
            op = w & 0x7f
            rd = (w >> 7) & 31
            rs1 = (w >> 15) & 31
            if op == 0x37:
                tok = w & 0xfff
                taint.add(rd)
            elif op == 0x17:
                tok = w & 0xfff
                taint.add(rd)
                if pc + 8 <= end:
                    w2 = d[o + 4] | d[o + 5] << 8 | d[o + 6] << 16 | d[o + 7] << 24
                    if w2 & 0x7f == 0x67 and ((w2 >> 15) & 31) == rd:
                        tok = 'CALL' if ((w2 >> 7) & 31) == 1 else 'J'
                        n = 8
                        taint.clear()
            elif op == 0x6f:
                tok = 'CALL' if rd == 1 else ('J' if rd == 0 else w & 0xfff)
                if rd == 1:
                    taint.clear()
            elif op == 0x63:
                tok = w & 0x01fff07f
            elif op == 0x67:
                tok = w & 0x000fffff
            elif op in (0x13, 0x03, 0x07):
                tok = w & 0x000fffff if (rs1 in taint or rs1 == 3) else w
                if op != 0x07:
                    taint.discard(rd)
            elif op in (0x23, 0x27):
                tok = w & 0x01fff07f if (rs1 in taint or rs1 == 3) else w
            else:
                tok = w
                if op in (0x33, 0x73, 0x3b):
                    taint.discard(rd)
        else:
            if lo == 0:
                break
            op = lo & 3
            f3 = lo >> 13
            rd = (lo >> 7) & 31
            tok = lo
            if op == 1:
                if f3 == 5:
                    tok = 'J'
                elif f3 == 1:
                    tok = 'CALL'
                    taint.clear()
                elif f3 in (6, 7):
                    tok = lo & 0xe383
                elif f3 == 3:
                    if rd not in (0, 2):
                        tok = lo & 0xef83
                        taint.add(rd)
                elif f3 == 0:
                    if rd in taint:
                        tok = lo & 0xef83
                        taint.discard(rd)
                elif f3 == 2:
                    taint.discard(rd)
            elif op == 0:
                if f3 in (2, 3, 6, 7):
                    r1 = 8 + ((lo >> 7) & 7)
                    if r1 in taint:
                        tok = lo & 0xe39f
                    if f3 == 2:
                        taint.discard(8 + ((lo >> 2) & 7))
            elif op == 2:
                if f3 == 4:
                    rs2 = (lo >> 2) & 31
                    if rs2 and not (lo >> 12) & 1:
                        if rs2 in taint:
                            taint.add(rd)
                        else:
                            taint.discard(rd)
                    elif rs2 == 0 and (lo >> 12) & 1:
                        taint.clear()
                elif f3 in (2, 3):
                    taint.discard(rd)
        toks.append(tok)
        offs.append(pc - start)
        pc += n
    return toks, offs


# ----------------------------------------------------------------------------- reference ELF
R_32, R_BRANCH, R_JAL, R_CALL, R_CALL_PLT = 1, 16, 17, 18, 19
R_PCREL_HI20, R_PCREL_LO12_I, R_PCREL_LO12_S, R_HI20, R_LO12_I, R_LO12_S = 23, 24, 25, 26, 27, 28
R_RVC_BRANCH, R_RVC_JUMP, R_RVC_LUI, R_GPREL_I, R_GPREL_S = 44, 45, 46, 47, 48
MASKS = {  # reloc type -> list of (delta, nbytes, mask-of-relocated-bits)
    R_32: [(0, 4, 0xffffffff)],
    R_BRANCH: [(0, 4, 0xfe000f80)], R_JAL: [(0, 4, 0xfffff000)],
    R_CALL: [(0, 4, 0xfffff000), (4, 4, 0xfff00000)], R_CALL_PLT: [(0, 4, 0xfffff000), (4, 4, 0xfff00000)],
    R_PCREL_HI20: [(0, 4, 0xfffff000)], R_HI20: [(0, 4, 0xfffff000)],
    R_PCREL_LO12_I: [(0, 4, 0xfff00000)], R_LO12_I: [(0, 4, 0xfff00000)], R_GPREL_I: [(0, 4, 0xfff00000)],
    R_PCREL_LO12_S: [(0, 4, 0xfe000f80)], R_LO12_S: [(0, 4, 0xfe000f80)], R_GPREL_S: [(0, 4, 0xfe000f80)],
    R_RVC_BRANCH: [(0, 2, 0x1c7c)], R_RVC_JUMP: [(0, 2, 0x1ffc)], R_RVC_LUI: [(0, 2, 0x107c)],
}


class Func:
    __slots__ = ('addr', 'size', 'names', 'name', 'code', 'mask', 'xfers', 'pairs', 'unmasked', 'ref', 'file')

    def __repr__(self):
        return f'<{self.name}@{self.addr:#x}+{self.size}>'


class RefElf:
    def __init__(self, path):
        self.path = path
        d = open(path, 'rb').read()
        assert d[:4] == b'\x7fELF' and d[4] == 1, 'need ELF32'
        self.entry, = struct.unpack_from('<I', d, 0x18)
        shoff, = struct.unpack_from('<I', d, 0x20)
        shentsize, shnum, shstrndx = struct.unpack_from('<HHH', d, 0x2e)
        secs = [struct.unpack_from('<10I', d, shoff + i * shentsize) for i in range(shnum)]
        strtab = lambda idx, off: d[secs[idx][4] + off:d.index(b'\0', secs[idx][4] + off)].decode('latin1')
        self.secnames = [strtab(shstrndx, s[0]) for s in secs]
        chunks, self.exec_ranges, exec_idx = [], [], set()
        for i, s in enumerate(secs):
            name, typ, flags, addr, off, size = s[:6]
            if typ == 1 and flags & 2 and size:
                chunks.append((addr, d[off:off + size]))
                if flags & 4:
                    self.exec_ranges.append((addr, addr + size))
                    exec_idx.add(i)
        self.mem = Mem(chunks)
        # symbols
        symsec = next(s for s in secs if s[1] == 2)
        nsym = symsec[5] // 16
        raw = list(struct.iter_unpack('<IIIBBH', d[symsec[4]:symsec[4] + nsym * 16]))
        stroff = secs[symsec[6]][4]
        strend = stroff + secs[symsec[6]][5]
        strs = d[stroff:strend]

        def sname(o):
            return strs[o:strs.index(b'\0', o)].decode('latin1')
        self.symval = [r[1] for r in raw]
        byaddr = collections.defaultdict(list)
        self.objs = []  # (addr, size, name) of data symbols
        curfile = None
        for nm, val, size, info, other, shndx in raw:
            typ, bind = info & 15, info >> 4
            if typ == 4:
                curfile = sname(nm) if nm else None  # STT_FILE precedes its local symbols
                continue
            if not nm or shndx == 0 or shndx >= 0xff00 or typ == 3:
                continue
            name = sname(nm)
            if name.startswith(('$', '.L', 'L0\x01')) or name == '':
                continue
            if shndx in exec_idx:
                if typ == 2 or (typ == 0 and (bind == 1 or not name.startswith('.'))):
                    byaddr[val].append((name, bind, typ, size, curfile if bind == 0 else None))
            elif secs[shndx][2] & 2 and typ in (0, 1):
                self.objs.append((val, size, name))
        self.objs.sort()
        self.obj_addrs = [o[0] for o in self.objs]
        addrs = sorted(byaddr)
        self.funcs = {}
        for i, a in enumerate(addrs):
            ents = byaddr[a]
            size = max(e[3] for e in ents)
            sec_end = next((e for s, e in self.exec_ranges if s <= a < e), None)
            if sec_end is None:
                continue
            if size == 0:  # assembly label: extend to the next symbol
                if not any(e[2] == 0 for e in ents):
                    continue
                nxt = addrs[i + 1] if i + 1 < len(addrs) else sec_end
                size = min(nxt, sec_end) - a
                if size <= 0 or size > 0x2000:
                    continue
            size = min(size, sec_end - a)
            f = Func()
            f.addr, f.size, f.ref = a, size, self
            ents.sort(key=lambda e: (e[2] != 2, e[1] != 1, len(e[0]), e[0]))
            f.names = [e[0] for e in ents]
            f.name = f.names[0]
            f.file = ents[0][4]
            f.code = self.mem.read(a, size)
            f.xfers, f.pairs = [], []
            self.funcs[a] = f
        self.faddrs = sorted(self.funcs)
        # relocations (kept by --emit-relocs)
        per_func = collections.defaultdict(list)
        nrel = 0
        for i, s in enumerate(secs):
            if s[1] != 4 or s[7] not in exec_idx:
                continue
            for off, info, addend in struct.iter_unpack('<IIi', d[s[4]:s[4] + s[5] - s[5] % 12]):
                typ = info & 0xff
                if typ not in MASKS:
                    continue
                f = self.func_at(off)
                if f is None:
                    continue
                nrel += 1
                per_func[f.addr].append((off, typ, info >> 8, addend))
        self.nrel = nrel
        for a, f in self.funcs.items():
            mask = bytearray(b'\xff' * f.size)
            rels = sorted(per_func.get(a, ()))
            hi_by_sym, hi_by_off = {}, {}
            for off, typ, sym, addend in rels:
                o = off - a
                if typ in (R_BRANCH, R_JAL, R_RVC_BRANCH, R_RVC_JUMP):
                    t = self._branch_target(off, typ)
                    if t is not None and a <= t < a + f.size:
                        continue  # intra-function: offset is position independent
                for dl, n, mk in MASKS[typ]:
                    if o + dl + n > f.size:
                        continue
                    for k in range(n):
                        mask[o + dl + k] &= ~(mk >> (8 * k)) & 0xff
                if typ in (R_CALL, R_CALL_PLT, R_JAL, R_RVC_JUMP):
                    f.xfers.append(o)
                elif typ in (R_HI20, R_RVC_LUI):
                    hi_by_sym[(sym, addend)] = o
                elif typ == R_PCREL_HI20:
                    hi_by_off[off] = o
                elif typ in (R_LO12_I, R_LO12_S):
                    h = hi_by_sym.get((sym, addend))
                    if h is not None:
                        f.pairs.append((h, o))
                elif typ in (R_PCREL_LO12_I, R_PCREL_LO12_S):
                    h = hi_by_off.get(self.symval[sym] + addend)
                    if h is not None:
                        f.pairs.append((h, o))
            f.mask = bytes(mask)
            f.unmasked = sum(1 for b in mask if b == 0xff)

    def pointer_objects(self):
        """Data objects that contain pointers to functions -> [(obj addr, size, name, [(off, func addr)])]."""
        out = []
        for a, size, name in self.objs:
            if size < 4 or size > 8192 or a & 3:
                continue
            d = self.mem.read(a, size - size % 4)
            if not d:
                continue
            ptrs = [(i * 4, w) for i, (w,) in enumerate(struct.iter_unpack('<I', d)) if w in self.funcs]
            if ptrs:
                out.append((a, size, name, ptrs))
        return out

    def _branch_target(self, off, typ):
        if typ == R_BRANCH:
            w = self.mem.u32(off)
            if w is None:
                return None
            v = ((w >> 31) & 1) << 12 | ((w >> 25) & 0x3f) << 5 | ((w >> 8) & 15) << 1 | ((w >> 7) & 1) << 11
            return off + sx(v, 13)
        if typ == R_RVC_BRANCH:
            w = self.mem.u16(off)
            if w is None:
                return None
            v = ((w >> 12) & 1) << 8 | ((w >> 10) & 3) << 3 | ((w >> 5) & 3) << 6 | ((w >> 3) & 3) << 1 | ((w >> 2) & 1) << 5
            return off + sx(v, 9)
        r = dec_xfer(self.mem, off)
        return r[0] if r else None

    def func_at(self, addr):
        i = bisect.bisect_right(self.faddrs, addr) - 1 if hasattr(self, 'faddrs') else -1
        if i >= 0:
            f = self.funcs[self.faddrs[i]]
            if addr < f.addr + f.size:
                return f
        return None

    def obj_at(self, addr):
        i = bisect.bisect_right(self.obj_addrs, addr) - 1
        if i >= 0:
            a, size, name = self.objs[i]
            if addr == a or addr < a + size:
                return name, addr - a
        return None

    def is_exec(self, a):
        return any(s <= a < e for s, e in self.exec_ranges)


# ----------------------------------------------------------------------------- target firmware
class Target:
    def __init__(self, path):
        self.img = fwimage.load(path)
        self.code, self.data = [], []
        iram_end = 0x4ff00000
        for s in sorted(self.img.segments, key=lambda s: s.vaddr):
            # flash .text (IROM, the segment the entry/startup code calls into) and the
            # IRAM text, i.e. the segments contiguous from 0x4ff00000 (.dram0.data follows
            # after an alignment gap and is not code)
            if s.vaddr == iram_end and 0x4ff00000 <= s.vaddr < 0x4ffc0000:
                self.code.append((s.vaddr, bytes(s.data)))
                iram_end = s.end
            elif 0x40000000 <= s.vaddr < 0x44000000 and s.index != 0:
                self.code.append((s.vaddr, bytes(s.data)))
            else:
                self.data.append((s.vaddr, bytes(s.data)))
        # the first segment in file order is DROM (.flash.appdesc/.rodata)
        self.mem = Mem([(s.vaddr, bytes(s.data)) for s in self.img.segments])
        self.code_ranges = [(b, b + len(d)) for b, d in self.code]
        self.sweep()

    def in_code(self, a):
        return any(s <= a < e for s, e in self.code_ranges)

    def sweep(self):
        """Linear sweep: collect call targets (function starts) and string references."""
        m = self.mem
        self.call_targets = collections.Counter()
        self.callsites = []  # (pc, target, links, (a2, a3, a5) known address arguments)
        self.strrefs = []  # (pc, addr)
        self.heur_starts = set()
        for base, d in self.code:
            pc, end = base, base + len(d)
            pend = {}
            ra = {}  # register -> materialised address (for argument tracking)
            args = lambda: (ra.get(12), ra.get(13), ra.get(15))
            term = True
            while pc + 2 <= end:
                o = pc - base
                lo = d[o] | d[o + 1] << 8
                if term and lo not in (0, 1):
                    # first instruction after ret / unconditional jump that opens a stack frame
                    if ((lo & 0xef83) == 0x6101 and lo & 0x1000) or (lo & 0xff83) == 0x1101 or \
                            ((lo & 3) == 3 and pc + 4 <= end and
                             ((lo | d[o + 2] << 16 | d[o + 3] << 24) & 0x800fffff) == 0x80010113):
                        self.heur_starts.add(pc)
                    term = False
                if lo & 3 != 3:
                    op, f3, rd = lo & 3, lo >> 13, (lo >> 7) & 31
                    if lo == 0x8082 or (op == 1 and f3 == 5) or (lo & 0xf07f) == 0x8002 or lo in (0, 1):
                        term = True
                    if op == 1 and f3 in (1, 5):
                        t = (pc + cj_imm(lo)) & M32
                        if f3 == 1 and self.in_code(t):
                            self.call_targets[t] += 1
                            self.callsites.append((pc, t, True, args()))
                        if f3 == 1:
                            ra.clear()
                    elif op == 1 and f3 == 3 and rd not in (0, 2):
                        pend[rd] = sx(((lo >> 12) & 1) << 5 | ((lo >> 2) & 31), 6) << 12
                        ra.pop(rd, None)
                    elif op == 1 and f3 in (0, 2):
                        pend.pop(rd, None)
                        ra.pop(rd, None)
                    elif op == 2 and f3 == 4:
                        rs2 = (lo >> 2) & 31
                        if rs2 and not (lo >> 12) & 1 and rs2 in ra:
                            ra[rd] = ra[rs2]  # c.mv
                        elif rs2:
                            ra.pop(rd, None)
                        elif (lo >> 12) & 1:
                            ra.clear()  # c.jalr
                        pend.pop(rd, None)
                    elif op == 2 and f3 == 2:
                        pend.pop(rd, None)
                        ra.pop(rd, None)
                    elif op == 0 and f3 == 2:
                        pend.pop(8 + ((lo >> 2) & 7), None)
                        ra.pop(8 + ((lo >> 2) & 7), None)
                    pc += 2
                    continue
                if pc + 4 > end:
                    break
                w = lo | d[o + 2] << 16 | d[o + 3] << 24
                op, rd, rs1 = w & 0x7f, (w >> 7) & 31, (w >> 15) & 31
                if op == 0x37:
                    pend[rd] = sx(w & 0xfffff000, 32)
                elif op == 0x17:
                    r = dec_xfer(m, pc)
                    if r:
                        if self.in_code(r[0]):
                            self.call_targets[r[0]] += 1
                            self.callsites.append((pc, r[0], r[1], args()))
                        ra.clear()
                        term = not r[1]
                        pc += 8
                        continue
                    pend[rd] = pc + sx(w & 0xfffff000, 32)
                elif op == 0x6f:
                    t = (pc + j_imm(w)) & M32
                    if rd == 1 and self.in_code(t):
                        self.call_targets[t] += 1
                        self.callsites.append((pc, t, True, args()))
                    if rd == 1:
                        ra.clear()
                    term = rd == 0
                elif op == 0x67:
                    term = rd == 0
                    pend.pop(rd, None)
                    ra.clear()
                elif op == 0x13 and (w >> 12) & 7 == 0 and rs1 in pend:
                    a = (pend[rs1] + sx(w >> 20, 12)) & M32
                    if not self.in_code(a) and m.find(a):
                        self.strrefs.append((pc, a))
                    pend.pop(rd, None)
                    ra[rd] = a
                elif op in (0x13, 0x03, 0x33, 0x3b):
                    pend.pop(rd, None)
                    ra.pop(rd, None)
                pc += 4
        self.starts = sorted(self.call_targets)
        # code pointers stored in data (vtables, class descriptors, callbacks ...)
        self.ptr_index = collections.defaultdict(list)
        for base, d in self.data:
            o = (-base) & 3
            n = (len(d) - o) // 4
            for i, (w,) in enumerate(struct.iter_unpack('<I', d[o:o + n * 4])):
                if 0x40000000 <= w < 0x50000000 and not w & 1 and self.in_code(w):
                    self.ptr_index[w].append(base + o + i * 4)
        self.all_starts = sorted(set(self.starts) | self.heur_starts)

    def container(self, pc, starts):
        i = bisect.bisect_right(starts, pc) - 1
        return starts[i] if i >= 0 else None


# ----------------------------------------------------------------------------- matcher
USER_ENTRY = {'app_main'}


class Matcher:
    def __init__(self, tgt, verbose=True):
        self.tgt = tgt
        self.sym = {}  # tgt addr -> dict(name,size,method,...)
        self.data = {}  # tgt addr -> name
        self.conflicts = []
        self.placed = {}  # (name, file) -> firmware address
        self.verbose = verbose

    def log(self, *a):
        if self.verbose:
            print(*a, file=sys.stderr)

    # -- stage 1 ---------------------------------------------------------
    def exact_hits(self, f):
        """All firmware addresses where f's masked signature matches."""
        mask, code = f.mask, f.code
        # longest fully unmasked run is used as the search anchor
        best, bl, i, n = 0, 0, 0, len(mask)
        while i < n:
            if mask[i] == 0xff:
                j = i
                while j < n and mask[j] == 0xff:
                    j += 1
                if j - i > bl:
                    best, bl = i, j - i
                i = j
            else:
                i += 1
        if bl < 4:
            return None
        anchor = code[best:best + bl]
        mi = int.from_bytes(mask, 'little')
        ci = int.from_bytes(code, 'little') & mi
        hits = []
        for base, d in self.tgt.code:
            p = d.find(anchor)
            cnt = 0
            while p >= 0:
                s = p - best
                if s >= 0 and s + n <= len(d) and not (s & 1):
                    if int.from_bytes(d[s:s + n], 'little') & mi == ci:
                        hits.append(base + s)
                cnt += 1
                if cnt > 20000:
                    return None
                p = d.find(anchor, p + 1)
        return hits

    # -- names from __func__ strings ----------------------------------------
    def funcstr(self):
        """Name still-anonymous firmware functions from the __func__ string they pass to
        __assert_func / _esp_error_check_failed / the "%s(%d): ..." ESP_RETURN_ON_* logs."""
        import re
        tgt = self.tgt
        byname = {}
        for t, v in self.sym.items():
            for n in [v['name']] + v.get('aliases', []):
                byname[n] = t
        sinks = {}
        for n, reg, fmt in (('__assert_func', 12, False), ('_esp_error_check_failed', 13, False),
                            ('_esp_error_check_failed_without_abort', 13, False),
                            ('esp_log', 15, True), ('esp_log_write', 15, True)):
            if n in byname:
                sinks[byname[n]] = (reg, fmt)
        named = sorted(self.sym)
        starts = sorted(set(tgt.all_starts) | set(named))
        ident = re.compile(rb'^[A-Za-z_][A-Za-z0-9_]{2,63}$')
        claims = collections.defaultdict(set)
        for pc, t, links, (a2, a3, a5) in tgt.callsites:
            if t not in sinks:
                continue
            reg, fmt = sinks[t]
            a = {12: a2, 13: a3, 15: a5}[reg]
            if a is None:
                continue
            if fmt:
                f = tgt.mem.cstr(a2) if a2 else None
                if not f or b'%s(%d)' not in f:
                    continue
            s = tgt.mem.cstr(a, 80)
            if not s or not ident.match(s):
                continue
            c = tgt.container(pc, starts)
            if c is None:
                continue
            claims[c].add(s.decode())
        owners = collections.Counter(n for ns in claims.values() for n in ns)
        new = 0
        for c, ns in claims.items():
            if c in self.sym or len(ns) != 1:
                continue
            n = next(iter(ns))
            if owners[n] != 1 or n in byname:
                continue
            i = bisect.bisect_right(named, c) - 1
            if i >= 0 and c < named[i] + self.sym[named[i]]['size']:
                continue
            j = bisect.bisect_right(starts, c)
            end = starts[j] if j < len(starts) else c
            self.sym[c] = {'name': n, 'size': max(end - c, 0), 'method': 'funcstr', 'conf': 'medium'}
            new += 1
        self.log(f'  __func__ string names: +{new}')
        return new

    def finalize(self):
        """Fix up sizes: non byte-exact functions end at the next known function start,
        and no symbol may run into the next named one."""
        named = sorted(self.sym)
        bounds = sorted(set(self.tgt.all_starts) | set(named))
        # drop names that start strictly inside a byte-exact function
        prev = None
        for t in named:
            v = self.sym[t]
            if prev is not None and t < prev[0] + prev[1] and v.get('exact') is False:
                self.conflicts.append((t, f'inside {self.sym[prev[0]]["name"]}', v['name']))
                del self.sym[t]
                continue
            if v.get('exact') is not False and v['method'] != 'funcstr':
                prev = (t, v['size'])
        named = sorted(self.sym)
        for i, t in enumerate(named):
            v = self.sym[t]
            if v.get('exact') is False:
                j = bisect.bisect_right(bounds, t)
                if j < len(bounds) and bounds[j] - t <= v['size'] * 1.5 + 32:
                    v['size'] = bounds[j] - t
            if i + 1 < len(named) and t + v['size'] > named[i + 1]:
                v['size'] = named[i + 1] - t

    def is_exact(self, f, t):
        d = self.tgt.mem.read(t, f.size)
        if d is None:
            return False
        mi = int.from_bytes(f.mask, 'little')
        return int.from_bytes(d, 'little') & mi == int.from_bytes(f.code, 'little') & mi

    def similarity(self, f, t, limit=None):
        ft, fo = self._ftok(f)
        end = t + int(f.size * 1.3) + 16
        if limit:
            end = min(end, limit)
        tt, to = tokenize(self.tgt.mem, t, end)
        if not ft or not tt:
            return 0.0, None
        sm = difflib.SequenceMatcher(None, ft, tt, autojunk=False)
        blocks = sm.get_matching_blocks()
        matched = sum(b.size for b in blocks)
        # score relative to the reference function; the target window may run past the end
        return matched / len(ft), (blocks, fo, to)

    def _ftok(self, f):
        c = self._tokcache.get(f.addr)
        if c is None:
            c = self._tokcache[f.addr] = tokenize(f.ref.mem, f.addr, f.addr + f.size)
        return c

    def next_start(self, t):
        i = bisect.bisect_right(self.tgt.starts, t)
        return self.tgt.starts[i] if i < len(self.tgt.starts) else None

    # -- per reference ELF ------------------------------------------------
    def run(self, ref):
        tgt = self.tgt
        self._tokcache = {}
        funcs = ref.funcs
        self.log(f'[{os.path.basename(ref.path)}] {len(funcs)} functions, {ref.nrel} relocs')
        groups = collections.defaultdict(list)
        for f in funcs.values():
            if f.size >= 4:
                mi = int.from_bytes(f.mask, 'little')
                groups[(f.size, int.from_bytes(f.code, 'little') & mi, mi)].append(f)
        hits = {}
        for key, fl in groups.items():
            h = self.exact_hits(fl[0])
            for f in fl:
                hits[f.addr] = h or []
        startset = set(tgt.starts)
        allstarts = set(tgt.all_starts)
        pair = {}  # ref addr -> (tgt addr, method, exact)
        rev = {}

        def accept(f, t, method, exact, extra=None):
            if f.addr in pair or t in rev:
                return False
            pair[f.addr] = (t, method, exact, extra or {})
            rev[t] = f.addr
            return True

        work = collections.deque()
        small = []  # short unique signatures: only trusted once their callees agree
        for key, fl in groups.items():
            if len(fl) != 1:
                continue
            f = fl[0]
            h = hits[f.addr]
            if len(h) != 1:
                continue
            if f.unmasked >= 24:
                if accept(f, h[0], 'bytes', True):
                    work.append(f)
            elif h[0] in startset and f.unmasked >= 10:
                small.append((f, h[0]))
        self.log(f'  stage1 unique byte matches: {len(pair)} (+{len(small)} short candidates)')

        def edge_state(f, t):
            """-1 contradiction, 0 unverified callees left, 1 all callees agree."""
            st = 1
            for o in f.xfers:
                r = dec_xfer(ref.mem, f.addr + o)
                x = dec_xfer(tgt.mem, t + o)
                if not r and not x:
                    continue  # e.g. call to an undefined weak symbol (auipc ra,0; jalr ra,0(zero))
                if not r or not x:
                    return -1
                r, x = r[0], x[0]
                if r not in funcs:
                    continue  # ROM / mid-function target
                if (r in pair and pair[r][0] != x) or (x in rev and rev[x] != r):
                    return -1
                if r not in pair:
                    st = 0
            return st

        def promote_small():
            """Short unique signatures (thin wrappers etc.) are normally named by the call
            graph.  Leftovers that nothing references in matched code are kept with reduced
            confidence, provided no vote points elsewhere; they are never propagated."""
            n = 0
            voted_t = {ta for c in votes.values() for ta in c}
            for f, t in small:
                if f.addr in pair or t in rev or votes.get(f.addr) or t in voted_t:
                    continue
                if edge_state(f, t) >= 0:
                    if accept(f, t, 'bytes', True, {'sim': 0.79, 'unreferenced': True}):
                        done.add(f.addr)
                        n += 1
            return n

        # the image entry point corresponds to the ELF entry symbol (call_start_cpu0)
        fe = funcs.get(ref.entry)
        if fe is not None and fe.addr not in pair and tgt.in_code(tgt.img.entry):
            ex = self.is_exact(fe, tgt.img.entry)
            sim = 1.0 if ex else self.similarity(fe, tgt.img.entry, self.next_start(tgt.img.entry))[0]
            if accept(fe, tgt.img.entry, 'entry', ex, {'sim': round(sim, 3)}):
                work.append(fe)

        votes = collections.defaultdict(collections.Counter)  # ref addr -> tgt addr votes
        strong = collections.Counter()  # (ref, tgt) votes that come from byte-exact callers
        done = set()

        def harvest(f):
            t, method, exact, _ = pair[f.addr]
            if exact:
                for o in f.xfers:
                    r = dec_xfer(ref.mem, f.addr + o)
                    x = dec_xfer(tgt.mem, t + o)
                    if r and x:
                        votes[r[0]][x[0]] += 1
                        strong[(r[0], x[0])] += 1
                for h, l in f.pairs:
                    r = dec_pair(ref.mem, f.addr + h, f.addr + l)
                    x = dec_pair(tgt.mem, t + h, t + l)
                    if r is not None and x is not None:
                        votes[r][x] += 1
                        strong[(r, x)] += 1
            else:
                sim, al = self.similarity(f, t, self.next_start(t))
                if al is None or sim < 0.8:
                    return
                blocks, fo, to = al
                omap = {}
                for b in blocks:
                    if b.size < 4:
                        continue  # short runs (e.g. CALL CALL) can be mis-aligned
                    for k in range(b.size):
                        omap[fo[b.a + k]] = to[b.b + k]
                for o in f.xfers:
                    if o in omap:
                        r = dec_xfer(ref.mem, f.addr + o)
                        x = dec_xfer(tgt.mem, t + omap[o])
                        if r and x:
                            votes[r[0]][x[0]] += 1
                for h, l in f.pairs:
                    if h in omap and l in omap:
                        r = dec_pair(ref.mem, f.addr + h, f.addr + l)
                        x = dec_pair(tgt.mem, t + omap[h], t + omap[l])
                        if r is not None and x is not None:
                            votes[r][x] += 1

        def resolve():
            """Turn consistent votes into new function pairs."""
            new = 0
            tv = collections.defaultdict(set)
            for ra, c in votes.items():
                for ta in c:
                    tv[ta].add(ra)
            for ra, c in votes.items():
                if ra in pair or ra not in funcs or len(c) != 1:
                    continue
                (ta, n), = c.items()
                if ta in rev or len(tv[ta]) != 1 or not tgt.in_code(ta):
                    continue
                f = funcs[ra]
                ns = strong[(ra, ta)]
                if self.is_exact(f, ta):
                    if not ns and f.unmasked < 16 and f.name not in USER_ENTRY:
                        continue  # tiny function known only through a fuzzy-aligned caller
                    ok = accept(f, ta, 'callgraph', True, {'votes': n, 'sim': 1.0})
                else:
                    sim, _ = self.similarity(f, ta, self.next_start(ta))
                    if not ns and (sim < 0.85 or f.unmasked < 16) and f.name not in USER_ENTRY:
                        continue
                    # a single vote for dissimilar code is not enough (user entry points
                    # such as app_main necessarily differ from the reference stub)
                    if f.name not in USER_ENTRY and (sim < 0.3 or (sim < 0.5 and n < 2)):
                        continue
                    ok = accept(f, ta, 'callgraph', False, {'votes': n, 'sim': round(sim, 3)})
                if ok:
                    work.append(f)
                    new += 1
            return new

        def strings():
            """Pair functions through unique string literals."""
            rstr = collections.defaultdict(set)  # content -> {(ref func addr, lo offset)}
            for f in funcs.values():
                for h, l in f.pairs:
                    a = dec_pair(ref.mem, f.addr + h, f.addr + l)
                    if a is None or ref.is_exec(a):
                        continue
                    s = ref.mem.cstr(a)
                    if is_text(s, 6):
                        rstr[s].add((f.addr, l))
            tstr = collections.defaultdict(list)
            for pc, a in tgt.strrefs:
                s = tgt.mem.cstr(a)
                if is_text(s, 6):
                    tstr[s].append(pc)
            cand = collections.defaultdict(collections.Counter)
            for s, rs in rstr.items():
                fa = {x[0] for x in rs}
                if len(fa) != 1 or s not in tstr:
                    continue
                fa = next(iter(fa))
                if fa in pair:
                    continue
                pcs = tstr[s]
                if len(pcs) > 4:
                    continue
                for pc in pcs:
                    for _, l in rs:
                        cand[fa][pc - l] += 1
                    c = tgt.container(pc, tgt.all_starts)
                    if c is not None and pc - c < funcs[fa].size * 2 + 64:
                        cand[fa][c] += 1
            new = 0
            for fa, cs in cand.items():
                f = funcs[fa]
                best = None
                for t, n in cs.most_common(6):
                    if t in rev or t & 1 or not tgt.in_code(t):
                        continue
                    if self.is_exact(f, t):
                        best = (1.0, t, True)
                        break
                    if t not in allstarts:
                        continue  # "xref - offset" guesses must land on a known function start
                    sim, _ = self.similarity(f, t, self.next_start(t))
                    if best is None or sim > best[0]:
                        best = (sim, t, False)
                if best and best[0] >= 0.7:
                    if accept(f, best[1], 'string', best[2], {'sim': round(best[0], 3)}):
                        work.append(f)
                        new += 1
            return new

        ptr_objs = ref.pointer_objects()
        obj_done = set()

        def datagraph():
            """Match data objects through the function pointers they hold, then name the
            other functions they point to (constructors, event callbacks, vfs ops ...)."""
            new = 0
            for a, size, name, ptrs in ptr_objs:
                if a in obj_done:
                    continue
                bases = set()
                c = votes.get(a)
                if c and len(c) == 1:
                    bases.add(next(iter(c)))
                for o, fa in ptrs:
                    if fa in pair:
                        for loc in tgt.ptr_index.get(pair[fa][0], ()):
                            bases.add(loc - o)
                        if len(bases) > 16:
                            break
                good = []
                for b in bases:
                    ok, ver = True, 0
                    for o, fa in ptrs:
                        w = tgt.mem.u32(b + o)
                        if w is None or not tgt.in_code(w):
                            ok = False
                            break
                        if fa in pair:
                            if pair[fa][0] != w:
                                ok = False
                                break
                            ver += 1
                        elif w in rev:
                            ok = False
                            break
                    if ok and ver:
                        good.append(b)
                if len(good) != 1:
                    continue
                b = good[0]
                obj_done.add(a)
                votes[a][b] += 1
                strong[(a, b)] += 1
                for o, fa in ptrs:
                    if fa not in pair:
                        w = tgt.mem.u32(b + o)
                        votes[fa][w] += 1
                        strong[(fa, w)] += 1
                        new += 1
            return new

        def resolve_ambiguous():
            """Byte-identical candidates (several ref functions and/or several firmware hits):
            pick the pairing whose callees / referenced objects are already known to agree."""
            new = 0
            for key, fl in groups.items():
                h = hits[fl[0].addr]
                if not h or (len(fl) == 1 and len(h) == 1) or len(h) > 400 or len(fl) > 400:
                    continue
                cands = {}
                for f in fl:
                    if f.addr in pair or not (f.pairs or f.xfers):
                        continue
                    for t in h:
                        if t in rev:
                            continue
                        ok, ver, dver = True, 0, 0
                        for o in f.xfers:
                            r = dec_xfer(ref.mem, f.addr + o)
                            x = dec_xfer(tgt.mem, t + o)
                            if not r and not x:
                                continue
                            if not r or not x:
                                ok = False
                                break
                            r, x = r[0], x[0]
                            if r not in funcs:
                                if r != x:
                                    ok = False  # ROM / absolute target must be identical
                                    break
                                continue
                            # every distinguishing reference has to be known and agree
                            if r not in pair or pair[r][0] != x:
                                ok = False
                                break
                            ver += 1
                        if not ok:
                            continue
                        for hh, l in f.pairs:
                            r = dec_pair(ref.mem, f.addr + hh, f.addr + l)
                            x = dec_pair(tgt.mem, t + hh, t + l)
                            if r is None or x is None:
                                continue
                            c = votes.get(r)
                            if not c or len(c) != 1 or x not in c:
                                ok = False
                                break
                            dver += 1
                        # callees alone do not tell thin wrappers apart: demand a matching
                        # data reference (class descriptor, string, table ...)
                        if ok and dver:
                            cands.setdefault(f.addr, []).append(t)
                tc = collections.Counter(t for ts in cands.values() for t in ts)
                for fa, ts in cands.items():
                    if len(ts) == 1 and tc[ts[0]] == 1:
                        if accept(funcs[fa], ts[0], 'callgraph', True, {'sim': 1.0, 'disambiguated': True}):
                            work.append(funcs[fa])
                            new += 1
            return new

        bounds = tgt.all_starts

        def sigkey(g):
            mi = int.from_bytes(g.mask, 'little')
            return (g.size, int.from_bytes(g.code, 'little') & mi, mi)

        def order_fill():
            """Link order is preserved inside an object file: walk the reference functions
            lying between two already-matched neighbours and place the byte-exact ones
            back to back in the corresponding firmware gap."""
            new = 0
            items = sorted((v[0], ra) for ra, v in pair.items())
            faddrs = ref.faddrs
            for (ta, ra), (tb, rb) in zip(items, items[1:]):
                if ra >= rb:
                    continue
                i = bisect.bisect_right(faddrs, ra)
                j = bisect.bisect_left(faddrs, rb)
                if j == i or j - i > 400:
                    continue
                gap = [funcs[x] for x in faddrs[i:j] if x not in pair]
                if not gap or len(gap) != j - i:
                    continue  # (matched functions in between would mean reordering)
                if pair[ra][2]:
                    pos = ta + funcs[ra].size
                else:
                    k = bisect.bisect_right(bounds, ta)
                    pos = bounds[k] if k < len(bounds) else tb
                if pos >= tb:
                    continue
                dup = collections.Counter(sigkey(g) for g in gap)
                placed = []
                for g in gap:
                    if pos >= tb:
                        break
                    if dup[sigkey(g)] > 1 or pos in rev:
                        continue
                    if pos + g.size <= tb and self.is_exact(g, pos) and edge_state(g, pos) >= 0:
                        placed.append((g, pos))
                        pos += g.size
                full = pos == tb
                for g, t in placed:
                    if not full and g.unmasked < 8:
                        continue
                    extra = {'sim': 1.0} if full else {'sim': 0.79, 'partial_gap': True}
                    if accept(g, t, 'order', True, extra):
                        work.append(g)
                        new += 1
            return new

        def fixpoint():
            rounds = 0
            while True:
                while work:
                    f = work.popleft()
                    if f.addr not in done:
                        done.add(f.addr)
                        harvest(f)
                n = resolve()
                if not n:
                    n = datagraph() + resolve_ambiguous()
                    n += resolve()
                if not n:
                    n = strings()
                    if n:
                        self.log(f'  string anchors: +{n}')
                if not n:
                    n = order_fill()
                    if n:
                        self.log(f'  link-order fill: +{n}')
                rounds += 1
                if not n or rounds > 200:
                    break

        fixpoint()
        if promote_small():
            fixpoint()  # the new anchors may enable more link-order fills
        bad = [funcs[ra] for ra, v in pair.items() if v[2] and edge_state(funcs[ra], v[0]) < 0]
        if bad:
            self.log(f'  WARNING: {len(bad)} exact pairs have a contradicting callee: '
                     + ', '.join(f'{f.name}@{pair[f.addr][0]:#x}({pair[f.addr][1]})' for f in bad))
            for f in bad:  # weakest evidence classes are dropped rather than published
                if pair[f.addr][1] in ('order', 'string'):
                    del rev[pair[f.addr][0]]
                    del pair[f.addr]
        by_method = collections.Counter(v[1] for v in pair.values())
        self.log(f'  pairs: {dict(by_method)}')
        # publish
        for ra, (t, method, exact, extra) in pair.items():
            f = funcs[ra]
            ent = {'name': f.name, 'size': f.size, 'method': method}
            if len(f.names) > 1:
                ent['aliases'] = f.names[1:]
            if f.file:
                ent['file'] = f.file  # static function: defining translation unit
            if not exact:
                ent['exact'] = False
            ent.update(extra)
            sim = extra.get('sim', 1.0)
            ent['conf'] = 'high' if exact and sim >= 0.8 else ('medium' if sim >= 0.79 else 'low')
            old = self.sym.get(t)
            key = (f.name, f.file)
            if old is None:
                # a later reference ELF must not re-home a function that is already placed
                if key in self.placed and self.placed[key] != t:
                    self.conflicts.append((t, f'{f.name}@{self.placed[key]:#x}', f.name))
                    continue
                self.sym[t] = ent
                self.placed[key] = t
            elif old['name'] != ent['name'] and ent['name'] not in old.get('aliases', ()):
                self.conflicts.append((t, old['name'], ent['name']))
        # data objects
        dv = collections.defaultdict(set)
        for ra, c in votes.items():
            if ra in funcs or ref.is_exec(ra) or len(c) != 1:
                continue
            o = ref.obj_at(ra)
            if o:
                dv[next(iter(c))].add(o[0] + (f'+{o[1]:#x}' if o[1] else ''))
        for ta, names in dv.items():
            if len(names) == 1 and ta not in self.data and not self.tgt.in_code(ta):
                self.data[ta] = next(iter(names))
        return pair


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--fw', default=os.path.join(ROOT, 'smartKeyboard_260302.bin'))
    ap.add_argument('--ref', action='append', help='reference ELF(s) linked with --emit-relocs, best first')
    ap.add_argument('--out', default=os.path.join(ROOT, 're'))
    ap.add_argument('--no-write', action='store_true', help='only print statistics')
    ap.add_argument('-q', '--quiet', action='store_true')
    a = ap.parse_args()
    refs = a.ref or sorted(glob.glob(os.path.join(ROOT, 'build', 'ref', '*.elf')))
    if not refs:
        sys.exit('no reference ELF given (--ref) and none in build/ref/')
    tgt = Target(a.fw)
    m = Matcher(tgt, not a.quiet)
    for r in refs:
        m.run(RefElf(r))
    m.funcstr()
    m.finalize()
    sym = m.sym
    by = collections.Counter(v['method'] for v in sym.values())
    code_bytes = sum(e - s for s, e in tgt.code_ranges)
    flash = [(s, e) for s, e in tgt.code_ranges if s < 0x4ff00000]
    named_bytes = sum(v['size'] for v in sym.values())
    named_flash = sum(v['size'] for t, v in sym.items() if t < 0x4ff00000)
    starts = set(tgt.starts)
    allst = set(tgt.all_starts) | set(sym)
    stats = {
        'named_functions': len(sym), 'by_method': dict(by),
        'function_starts_in_firmware_estimate': len(allst),
        'call_target_starts_in_firmware': len(starts),
        'call_target_starts_named': len(starts & set(sym)),
        'flash_text_bytes': sum(e - s for s, e in flash), 'flash_text_bytes_named': named_flash,
        'all_code_region_bytes': code_bytes, 'named_bytes': named_bytes,
        'data_symbols': len(m.data), 'conflicts': len(m.conflicts),
    }
    print(json.dumps(stats, indent=1))
    if a.no_write:
        return
    os.makedirs(a.out, exist_ok=True)
    with open(os.path.join(a.out, 'symbols.json'), 'w') as fh:
        json.dump({f'{t:#010x}': sym[t] for t in sorted(sym)}, fh, indent=0)
    with open(os.path.join(a.out, 'symbols.txt'), 'w') as fh:
        for t in sorted(sym):
            fh.write(f'{t:#010x} {sym[t]["name"]}\n')
    with open(os.path.join(a.out, 'symbols.data.json'), 'w') as fh:
        json.dump({f'{t:#010x}': m.data[t] for t in sorted(m.data)}, fh, indent=0)
    with open(os.path.join(a.out, 'symbols.stats.json'), 'w') as fh:
        stats['conflict_list'] = [(f'{t:#x}', x, y) for t, x, y in m.conflicts]
        stats['refs'] = [os.path.relpath(r, ROOT) for r in refs]
        json.dump(stats, fh, indent=1)


if __name__ == '__main__':
    main()
