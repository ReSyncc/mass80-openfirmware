#!/usr/bin/env python3
"""Convert an ESP32-P4 app .bin into a minimal RV32 ELF (one PT_LOAD + section per segment)
so Ghidra / objdump / gdb can open it.  usage: bin2elf.py in.bin out.elf"""
import struct, sys
from fwimage import load
img = load(sys.argv[1])
names = {0x40: '.flash', 0x30: '.tcm', 0x4f: '.hpram', 0x50: '.lpram'}
def nm(s):
    base = names.get(s.vaddr >> 24, '.seg')
    return f"{base}{s.index}"
shstr = b'\0' + b''.join(nm(s).encode() + b'\0' for s in img.segments) + b'.shstrtab\0'
def stroff(n): return shstr.index(b'\0' + n.encode() + b'\0') + 1
ehsz, phsz, shsz = 52, 32, 40
nph = len(img.segments)
off = ehsz + phsz * nph
ph, sh, blobs = b'', b'\0' * shsz, b''
for s in img.segments:
    pad = (-off) % 16; blobs += b'\0' * pad; off += pad
    execf = 1 if (s.vaddr >> 24) in (0x40, 0x4f, 0x30) else 0
    ph += struct.pack('<8I', 1, off, s.vaddr, s.vaddr, len(s.data), len(s.data), 4 | 2 | execf, 16)
    sh += struct.pack('<10I', stroff(nm(s)), 1, 2 | 1 | (4 if execf else 0), s.vaddr, off, len(s.data), 0, 0, 4, 0)
    blobs += s.data; off += len(s.data)
shstr_off = off
sh += struct.pack('<10I', stroff('.shstrtab'), 3, 0, 0, shstr_off, len(shstr), 0, 0, 1, 0)
shoff = shstr_off + len(shstr)
eh = b'\x7fELF' + bytes([1, 1, 1, 0]) + b'\0' * 8 + struct.pack('<HHIIIIIHHHHHH', 2, 243, 1, img.entry, ehsz, shoff, 0x5, ehsz, phsz, nph, shsz, nph + 2, nph + 1)
open(sys.argv[2], 'wb').write(eh + ph + blobs + shstr + sh)
print('wrote', sys.argv[2])
