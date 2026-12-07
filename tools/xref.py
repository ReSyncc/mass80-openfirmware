#!/usr/bin/env python3
"""Address cross-references in an ESP32-P4 app image (RV32IMAFC): who computes a given address.

    xref.py <image.bin> <addr|"string"> [...]     code locations that form the address with lui/auipc + addi/load/store
    xref.py <image.bin> --strings REGEX           strings matching REGEX (in the flash .rodata) and their xrefs

Linear sweep over the code segments (RISC-V GCC emits no literal pools, so this is reliable), tracking the last
lui/c.lui/auipc value per register for a few instructions. Read-only analysis helper.
"""
import argparse, os, re, struct, sys
sys.path.insert(0, os.path.dirname(__file__))
import fwimage


def sext(v, bits): return v - (1 << bits) if v & (1 << (bits - 1)) else v


def scan(img):
    """{target_address: [code_address, ...]} for every lui/auipc-based address formation."""
    out = {}
    text = [s for s in img.segments if s.vaddr in _text_vaddrs(img)]
    for s in text:
        d = s.data; base = s.vaddr
        hi = {}        # reg -> (value, age)
        o = 0
        while o + 2 <= len(d):
            h = struct.unpack_from('<H', d, o)[0]
            a = base + o
            for r in list(hi):
                v, age = hi[r]
                if age > 12: del hi[r]
                else: hi[r] = (v, age + 1)
            if h & 3 == 3:
                if o + 4 > len(d): break
                w = struct.unpack_from('<I', d, o)[0]; o += 4
                op = w & 0x7F; rd = (w >> 7) & 31; rs1 = (w >> 15) & 31; f3 = (w >> 12) & 7
                if op == 0x37:                                      # lui
                    hi[rd] = ((w & 0xFFFFF000), 0)
                elif op == 0x17:                                    # auipc
                    hi[rd] = ((a + (w & 0xFFFFF000)) & 0xFFFFFFFF, 0)
                elif op in (0x13, 0x03, 0x07, 0x67) and rs1 in hi and (op != 0x13 or f3 == 0):   # addi / loads / jalr
                    t = (hi[rs1][0] + sext(w >> 20, 12)) & 0xFFFFFFFF
                    out.setdefault(t, []).append(a)
                    if op == 0x13 and rd == rs1: hi[rd] = (t, hi[rd][1])
                    elif rd in hi and rd != rs1: del hi[rd]
                elif op in (0x23, 0x27) and rs1 in hi:              # stores
                    imm = ((w >> 25) << 5) | ((w >> 7) & 31)
                    t = (hi[rs1][0] + sext(imm, 12)) & 0xFFFFFFFF
                    out.setdefault(t, []).append(a)
                elif op in (0x33, 0x13) and rd in hi:
                    del hi[rd]
            else:
                o += 2
                q = h & 3; f3 = h >> 13
                if q == 1 and f3 == 3:                              # c.lui (rd != 0, 2)
                    rd = (h >> 7) & 31
                    if rd not in (0, 2):
                        imm = sext(((h >> 12) & 1) << 5 | ((h >> 2) & 31), 6) << 12
                        hi[rd] = (imm & 0xFFFFFFFF, 0)
                elif q == 1 and f3 == 0:                            # c.addi
                    rd = (h >> 7) & 31
                    if rd in hi:
                        imm = sext(((h >> 12) & 1) << 5 | ((h >> 2) & 31), 6)
                        t = (hi[rd][0] + imm) & 0xFFFFFFFF
                        out.setdefault(t, []).append(a); hi[rd] = (t, hi[rd][1])
                elif q == 0 and f3 in (2, 6):                       # c.lw / c.sw rs1'
                    rs1 = 8 + ((h >> 7) & 7)
                    if rs1 in hi:
                        imm = ((h >> 10) & 7) << 3 | ((h >> 6) & 1) << 2 | ((h >> 5) & 1) << 6
                        out.setdefault((hi[rs1][0] + imm) & 0xFFFFFFFF, []).append(a)
                elif q == 2 and f3 == 4:                            # c.mv / c.add
                    rd = (h >> 7) & 31; rs2 = (h >> 2) & 31
                    if rs2 and rd in hi and not (h >> 12) & 1: del hi[rd]
                    if rs2 and (h >> 12) & 1 == 0 and rs2 in hi: hi[rd] = hi[rs2]
    return out


def _text_vaddrs(img):
    # flash .text (0x4000xxxx), IRAM (0x4FF0xxxx, first two HP-RAM segments) and TCM
    v = []
    for s in img.segments:
        if s.vaddr >> 24 == 0x40 and s.vaddr < 0x40080000: v.append(s.vaddr)
        elif s.vaddr >> 24 == 0x4F and len(s.data) > 0x1000: v.append(s.vaddr)
    return v


def strings(img, rx):
    """[(addr, text)] for NUL-terminated strings in the flash rodata segment matching rx."""
    out = []
    for s in img.segments:
        if not (s.vaddr >> 24 == 0x40 and s.vaddr >= 0x40080000): continue
        for mt in re.finditer(rb'[\x09\x0a\x0d\x20-\x7e\x80-\xff]{3,}\x00', s.data):
            t = mt.group()[:-1].decode('utf-8', 'replace')
            if rx.search(t): out.append((s.vaddr + mt.start(), t))
    return out


def func_start(img, a):
    """Rough function start: walk back to the previous `addi sp, sp, -N` (c.addi16sp / c.addi sp / addi sp)."""
    for b in range(a, a - 0x4000, -2):
        d = img.read(b, 4)
        if not d: break
        h = struct.unpack_from('<H', d)[0]
        if h & 0xEF83 == 0x6101 and (h >> 12) & 1:                 # c.addi16sp negative
            return b
        if h & 0xEF83 == 0x1101 and (h >> 12) & 1 and ((h >> 7) & 31) == 2:   # c.addi sp, -imm
            return b
        if len(d) == 4:
            w = struct.unpack_from('<I', d)[0]
            if w & 0x000FFFFF == 0x00010113 and w >> 31:          # addi sp, sp, -imm
                return b
    return None


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('image')
    ap.add_argument('targets', nargs='*')
    ap.add_argument('--strings', default=None, help='regex over rodata strings')
    a = ap.parse_args()
    img = fwimage.load(a.image)
    xr = scan(img)
    tg = []
    if a.strings:
        for addr, t in strings(img, re.compile(a.strings)): tg.append((addr, t))
    for t in a.targets:
        if re.fullmatch(r'0x[0-9a-fA-F]+|\d+', t): tg.append((int(t, 0), ''))
        else:
            for addr, s in strings(img, re.compile(re.escape(t))): tg.append((addr, s))
    for addr, text in tg:
        refs = xr.get(addr, [])
        print(f'{addr:#010x} {text[:90]!r}: ' + ', '.join(f'{r:#x}(fn~{(func_start(img, r) or 0):#x})' for r in refs))
