#!/usr/bin/env python3
"""Disassemble firmware/ROM at an address: disasm.py [--fw image.bin] [--syms symbols.json] <addr> [count]

Default image: smartKeyboard_260302.bin with re/symbols.json. For another image pass --fw (and --syms if a recovered
symbol table exists, e.g. re/symbols-0.13.4.json for the 0.13.4 build)."""
import sys, os, argparse
sys.path.insert(0, os.path.dirname(__file__))
import fwimage
from capstone import *
from elftools.elf.elffile import ELFFile
ROOT = os.path.join(os.path.dirname(__file__), '..')
ap = argparse.ArgumentParser()
ap.add_argument('--fw', default=os.path.join(ROOT, 'smartKeyboard_260302.bin'))
ap.add_argument('--syms', default=None)
ap.add_argument('addr'); ap.add_argument('count', nargs='?', default='40')
args = ap.parse_args()
img = fwimage.load(args.fw)
rom = ELFFile(open(os.path.join(ROOT, 'third_party/esp-rom-elfs/esp32p4_rev0_rom.elf'), 'rb'))
syms = {s['st_value']: s.name for s in rom.get_section_by_name('.symtab').iter_symbols() if s.name and s['st_info']['type'] == 'STT_FUNC'}
try:
    import json
    sp = args.syms or (os.path.join(ROOT, 're/symbols.json') if os.path.basename(args.fw) == 'smartKeyboard_260302.bin' else None)
    if sp: syms.update({int(k, 16): v['name'] for k, v in json.load(open(sp)).items()})
except Exception: pass
def read(a, n):
    b = img.read(a, n)
    if b: return b
    for seg in rom.iter_segments():
        if seg['p_type'] == 'PT_LOAD' and seg['p_vaddr'] <= a < seg['p_vaddr'] + seg['p_filesz']:
            o = a - seg['p_vaddr']; return seg.data()[o:o + n]
md = Cs(CS_ARCH_RISCV, CS_MODE_RISCV32 | CS_MODE_RISCVC)
md.detail = False
a = int(args.addr, 0); n = int(args.count, 0)
code = read(a, n * 4 + 8)
def describe(t):
    """Annotation for an address formed by lui/auipc + addi/load/store: symbol or string."""
    if t in syms: return syms[t]
    b = img.read(t, 120)
    if b and t >> 24 == 0x40 and t >= 0x40080000:
        i = b.find(b'\0')
        if i >= 2 and all(c >= 0x20 or c in (9, 10, 13) for c in b[:i]):
            return repr(b[:i].decode('utf-8', 'replace'))
    return ''
cnt = 0
hi = {}                                    # register -> value formed by lui/auipc (or addi on top of it)
while cnt < n and code:
    ins = next(md.disasm(code, a, 1), None)
    if ins is None:
        print(f"{a:#010x}: .word {int.from_bytes(code[:4],'little'):#010x}  <undecoded>"); step = 2 if code[0] & 3 != 3 else 4
    else:
        extra = ''
        m = ins.mnemonic.replace('c.', '')
        toks = ins.op_str.replace(',', ' ').replace('(', ' ').replace(')', ' ').split()
        try:
            if m in ('jal', 'j', 'beq', 'bne', 'blt', 'bge', 'bltu', 'bgeu', 'beqz', 'bnez') and toks:
                t = (a + int(toks[-1], 0)) & 0xFFFFFFFF
                extra = f"  ; -> {t:#x} {syms.get(t, '')}"
                if m in ('jal',): hi.clear()
            elif m == 'auipc' and len(toks) == 2:
                hi[toks[0]] = (a + (int(toks[1], 0) << 12)) & 0xFFFFFFFF
            elif m == 'lui' and len(toks) == 2:
                hi[toks[0]] = (int(toks[1], 0) << 12) & 0xFFFFFFFF
            elif m in ('addi', 'jalr') and len(toks) == 3 and toks[1] in hi:
                t = (hi[toks[1]] + int(toks[2], 0)) & 0xFFFFFFFF
                extra = f"  ; => {t:#x} {describe(t)}"
                if m == 'addi': hi[toks[0]] = t
            elif m == 'mv' and len(toks) == 2 and toks[1] in hi:
                hi[toks[0]] = hi[toks[1]]
            elif m in ('lw', 'lh', 'lhu', 'lb', 'lbu', 'sw', 'sh', 'sb', 'flw', 'fsw', 'lwsp', 'swsp') and len(toks) == 3 and toks[2] in hi:
                t = (hi[toks[2]] + int(toks[1], 0)) & 0xFFFFFFFF
                extra = f"  ; [{t:#x}] {describe(t)}"
                if m[0] in 'lf' and m[0] != 's' and toks[0] in hi and toks[0] != toks[2]: del hi[toks[0]]
            elif toks and toks[0] in hi and m not in ('sw', 'sh', 'sb', 'swsp', 'beq', 'bne'):
                del hi[toks[0]]
        except ValueError: pass
        print(f"{a:#010x}: {ins.mnemonic} {ins.op_str}{extra}"); step = ins.size
    a += step; code = code[step:]; cnt += 1
