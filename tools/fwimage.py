"""ESP app-image parsing helpers shared by the RE tools and the emulator."""
import struct
from dataclasses import dataclass

@dataclass
class Segment:
    index: int
    file_off: int
    vaddr: int
    data: bytes
    @property
    def end(self): return self.vaddr + len(self.data)

@dataclass
class Image:
    entry: int
    chip_id: int
    segments: list
    raw: bytes
    def read(self, addr, n):
        for s in self.segments:
            if s.vaddr <= addr < s.end:
                o = addr - s.vaddr
                return s.data[o:o + n]
        return None
    def u32(self, addr):
        b = self.read(addr, 4)
        return struct.unpack('<I', b)[0] if b and len(b) == 4 else None
    def cstr(self, addr, maxlen=512):
        b = self.read(addr, maxlen)
        if b is None: return None
        i = b.find(b'\0')
        return b[:i if i >= 0 else maxlen].decode('utf-8', 'replace')

def load(path):
    return loads(open(path, 'rb').read())

def loads(d):
    """Parse an app image from bytes (trailing data after the image -- e.g. the rest of a partition -- is ignored)."""
    d = bytes(d)
    magic, nseg, _, _, entry = struct.unpack_from('<BBBBI', d, 0)
    assert magic == 0xE9, 'not an ESP image'
    chip = struct.unpack_from('<H', d, 12)[0]
    off, segs = 24, []
    for i in range(nseg):
        addr, ln = struct.unpack_from('<II', d, off)
        segs.append(Segment(i, off + 8, addr, d[off + 8:off + 8 + ln]))
        off += 8 + ln
    return Image(entry, chip, segs, d[:image_size(d)])

def image_size(d):
    """Length of the app image at the start of d: header, segments, checksum padding, appended SHA-256 if flagged."""
    nseg = d[1]
    off = 24
    for _ in range(nseg):
        off += 8 + struct.unpack_from('<I', d, off + 4)[0]
    off = (off + 16) & ~15                       # checksum byte, padded so the image is a multiple of 16 bytes
    return off + (32 if d[23] == 1 else 0)
