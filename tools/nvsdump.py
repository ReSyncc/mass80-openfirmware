#!/usr/bin/env python3
"""List the keys of an ESP-IDF NVS partition (v2 page format): nvsdump.py <nvs.bin | flash.bin> [--offset 0x9000 --size 0x6000]

Prints namespace, key, type and value (strings and blobs abbreviated). Analysis helper: it never writes a file.
patch_str() / patch_int() return a copy of a partition with one live string / integer value replaced in place (CRCs
fixed) -- for emulator runs only (real NVS never rewrites an entry in place).
Entry layout (nvs_flash/src/nvs_types.hpp): 32-byte entries -- ns u8, type u8, span u8, chunk u8, crc32, key[16], data[8];
pages: 32-byte header, 32-byte entry-state bitmap (2 bits per entry: 3 empty, 2 written, 0 erased), 126 entries.
"""
import argparse, struct, sys, zlib

TYPES = {0x01: 'u8', 0x11: 'i8', 0x02: 'u16', 0x12: 'i16', 0x04: 'u32', 0x14: 'i32', 0x08: 'u64', 0x18: 'i64',
         0x21: 'str', 0x41: 'blob(v1)', 0x42: 'blob_data', 0x48: 'blob_idx'}
FMT = {'u8': '<B', 'i8': '<b', 'u16': '<H', 'i16': '<h', 'u32': '<I', 'i32': '<i', 'u64': '<Q', 'i64': '<q'}
PAGE_STATES = {0xFFFFFFFF: 'empty', 0xFFFFFFFE: 'active', 0xFFFFFFFC: 'full', 0xFFFFFFF8: 'freeing', 0xFFFFFFF0: 'corrupt'}


def entries(part):
    """Yield (page_seq, ns_index, type_name, key, value) for every written entry, in page sequence order."""
    pages = []
    for p in range(0, len(part), 4096):
        pg = part[p:p + 4096]
        state, seq = struct.unpack_from('<II', pg, 0)
        if state == 0xFFFFFFFF: continue
        pages.append((seq, pg))
    for seq, pg in sorted(pages):
        bitmap = pg[32:64]
        i = 0
        while i < 126:
            st = (bitmap[i // 4] >> ((i % 4) * 2)) & 3
            if st != 2: i += 1; continue
            e = pg[64 + 32 * i:64 + 32 * (i + 1)]
            ns, typ, span, chunk = e[0], e[1], e[2], e[3]
            key = e[8:24].split(b'\0')[0].decode('ascii', 'replace')
            data = e[24:32]
            t = TYPES.get(typ, f'type{typ:#x}')
            if t in FMT: val = struct.unpack_from(FMT[t], data)[0]
            elif t in ('str', 'blob_data', 'blob(v1)'):
                size = struct.unpack_from('<H', data)[0]
                raw = b''.join(pg[64 + 32 * (i + 1 + k):64 + 32 * (i + 2 + k)] for k in range(span - 1))[:size]
                val = raw.rstrip(b'\0').decode('utf-8', 'replace') if t == 'str' else raw
            elif t == 'blob_idx':
                size, count, start = struct.unpack_from('<IBB', data)
                val = {'size': size, 'chunks': count, 'chunk_start': start}
            else: val = data.hex()
            yield seq, ns, t, key, val, chunk
            i += max(span, 1)


def _crc(b): return zlib.crc32(b, 0xFFFFFFFF)      # esp_rom_crc32_le(0xffffffff, ...)


def patch_str(part, ns_name, key, value):
    """Copy of `part` with the live string entry ns_name/key set to `value` (must fit the entry's existing span)."""
    part = bytearray(part)
    names = {k: v for _, ns, t, k, v, _ in entries(bytes(part)) if ns == 0 and t == 'u8'}
    nsi = names[ns_name]
    raw = value.encode() + b'\0'
    for p in range(0, len(part), 4096):
        pg = part[p:p + 4096]
        if struct.unpack_from('<I', pg, 0)[0] == 0xFFFFFFFF: continue
        for i in range(126):
            if (pg[32 + i // 4] >> ((i % 4) * 2)) & 3 != 2: continue
            o = p + 64 + 32 * i
            e = part[o:o + 32]
            if e[0] != nsi or e[1] != 0x21 or e[8:24].split(b'\0')[0] != key.encode(): continue
            if len(raw) > 32 * (e[2] - 1): raise ValueError('value does not fit the existing entry')
            data = raw + b'\xFF' * (32 * (e[2] - 1) - len(raw))
            part[o + 32:o + 32 * e[2]] = data
            struct.pack_into('<HHI', part, o + 24, len(raw), 0xFFFF, _crc(raw))
            struct.pack_into('<I', part, o + 4, _crc(bytes(part[o:o + 4]) + bytes(part[o + 8:o + 32])))
            return bytes(part)
    raise KeyError(f'{ns_name}/{key} not found')


def patch_int(part, ns_name, key, value):
    """Copy of `part` with the live integer entry ns_name/key (u8..i64) set to `value`."""
    part = bytearray(part)
    names = {k: v for _, ns, t, k, v, _ in entries(bytes(part)) if ns == 0 and t == 'u8'}
    nsi = names[ns_name]
    for p in range(0, len(part), 4096):
        pg = part[p:p + 4096]
        if struct.unpack_from('<I', pg, 0)[0] == 0xFFFFFFFF: continue
        for i in range(126):
            if (pg[32 + i // 4] >> ((i % 4) * 2)) & 3 != 2: continue
            o = p + 64 + 32 * i
            e = part[o:o + 32]
            t = TYPES.get(e[1])
            if e[0] != nsi or t not in FMT or e[8:24].split(b'\0')[0] != key.encode(): continue
            data = bytearray(b'\xFF' * 8); struct.pack_into(FMT[t], data, 0, value)
            part[o + 24:o + 32] = data
            struct.pack_into('<I', part, o + 4, _crc(bytes(part[o:o + 4]) + bytes(part[o + 8:o + 32])))
            return bytes(part)
    raise KeyError(f'{ns_name}/{key} not found')


def dump(part, show_values=True, out=sys.stdout):
    names = {}
    rows = list(entries(part))
    for _, ns, t, key, val, _ in rows:
        if ns == 0 and t == 'u8': names[val] = key
    for seq, ns, t, key, val, chunk in rows:
        if ns == 0: continue
        if not show_values: v = ''
        elif isinstance(val, bytes): v = f'{len(val)} bytes {val[:24].hex()}{"…" if len(val) > 24 else ""}'
        else: v = repr(val)
        print(f'page{seq:<3} {names.get(ns, ns)!s:<16} {key:<16} {t:<9} {v}', file=out)


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('path')
    ap.add_argument('--offset', type=lambda s: int(s, 0), default=None, help='partition offset (default: 0x9000 for an 8 MB flash image, 0 otherwise)')
    ap.add_argument('--size', type=lambda s: int(s, 0), default=0x6000)
    ap.add_argument('--keys-only', action='store_true', help='do not print values (device settings stay private)')
    a = ap.parse_args()
    d = open(a.path, 'rb').read()
    off = a.offset if a.offset is not None else (0x9000 if len(d) >= 0x800000 else 0)
    dump(d[off:off + a.size], show_values=not a.keys_only)
