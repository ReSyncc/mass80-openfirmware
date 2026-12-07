"""ESP32-P4 2D-DMA: memory-to-memory block copies (esp_lcd DPI draw_bitmap -> framebuffer) and the JPEG decoder path.

A transfer pairs an OUT (source) channel with an IN (destination) channel. dma2d_connect() programs, for every
transaction, the channel's PERI_SEL field (OUT +0x38, IN +0x3C, bits [2:0]; TX: 0 JPEG, 1 PPA-SRM, 2/3 PPA-blend,
4..7 M2M; RX: 0 JPEG, 1 PPA-SRM, 2 PPA-blend, 3..7 M2M -- TX and RX M2M ids need not match) and, on the IN side,
IN_CONF0.mem_trans_en (bit 0) for M2M. M2M halves are paired by channel index (ESP-IDF allocates TX n with RX n;
any pending M2M half otherwise), peripheral halves by PERI_SEL, so a JPEG decode and an LVGL flush running at the same
time on the two cores do not get crossed.

M2M: each side has one descriptor describing a picture (ha x va, pbyte bytes/pixel) and a block (hb x vb at x,y)
inside it. Colour-space conversion / scrambling are not modelled: bytes are copied row by row.

JPEG decoder (peri 0; e.g. the vendor 0.13.4 build's MJPEG wallpaper player): the OUT side is a 1-D descriptor over
the entropy-coded data that follows the header jpeg_decoder_process() parsed in software (the header tables go to the
codec's registers, which are not modelled). The model finds the JPEG's SOI marker just before that data, decodes the
whole image with PIL and writes it into the IN picture (ha x va) in the IN descriptor's pixel size (2 = RGB565,
3 = RGB888 as B,G,R, 4 = ARGB8888 as B,G,R,A -- the colour conversion the driver programs into the IN channel).
An image that cannot be found or decoded leaves the output untouched; the transfer completes either way.
"""
import struct
from emu.machine import Device

PBYTE = [0.5, 1, 1.5, 2, 3, 4]
N_OUT, N_IN = 3, 2
PERI_JPEG = 0
OUT_PERI_SEL, IN_PERI_SEL = 0x38, 0x3C

def parse_desc(m, addr):
    w0, w1, w2, buf, nxt = struct.unpack('<5I', m.read(addr, 20))
    return dict(vb=w0 & 0x3FFF, hb=(w0 >> 14) & 0x3FFF, en2d=(w0 >> 29) & 1, owner=w0 >> 31,
                va=w1 & 0x3FFF, ha=(w1 >> 14) & 0x3FFF, bpp=PBYTE[min((w1 >> 28) & 0xF, 5)],
                y=w2 & 0x3FFF, x=(w2 >> 14) & 0x3FFF, buf=buf, w0=w0, addr=addr)

class Dma2d(Device):
    def __init__(self, intc):
        super().__init__(); self.intc = intc
        self.raw = {}                 # channel base offset -> int_raw
        self.pending_out = {}; self.pending_in = {}     # pairing key (see _key) -> (channel base, descriptor address)
        self.copies = 0
        self.jpeg_frames = 0; self.jpeg_errors = 0
    def _base(self, off):
        if off < 0x100 * N_OUT: return off & ~0xFF, 'out'
        if 0x500 <= off < 0x500 + 0x100 * N_IN: return off & ~0xFF, 'in'
        return None, None
    def read(self, off, size):
        b, kind = self._base(off)
        if b is not None:
            r = off - b
            if r == 0x04: return self.raw.get(b, 0)
            if r == 0x0C: return self.raw.get(b, 0) & self.reg.get(b + 8, 0)
            if r == 0x1C: return (self.reg.get(off, 0) & ~(7 << 20)) | (3 << 23)      # link FSM parked
            if r == 0x24: return 1 << 24 if kind == 'out' else 1 << 23            # FSM idle, reset available
            if r == 0x00: return self.reg.get(off, 0) & ~(1 << 24)
        return super().read(off, size)
    def write(self, off, size, val):
        b, kind = self._base(off)
        if b is not None:
            r = off - b
            if r == 0x10: self.raw[b] = self.raw.get(b, 0) & ~val; self._update(); return
            super().write(off, size, val)
            if r == 0x08: self._update()
            if r == 0x1C:
                start = val & ((1 << 21) if kind == 'out' else (1 << 22))
                if start: self._start(kind, b)
            return
        super().write(off, size, val)
    def _key(self, kind, b):
        """('m2m', channel index) or ('peri', PERI_SEL) for a channel being started."""
        if kind == 'out':
            peri = self.reg.get(b + OUT_PERI_SEL, 0x3F) & 7
            return ('m2m', b >> 8) if peri >= 4 else ('peri', peri)
        peri = self.reg.get(b + IN_PERI_SEL, 0x3F) & 7
        return ('m2m', (b - 0x500) >> 8) if (self.reg.get(b, 0) & 1 or peri >= 3) else ('peri', peri)
    def _start(self, kind, b):
        key = self._key(kind, b)
        mine, other = (self.pending_out, self.pending_in) if kind == 'out' else (self.pending_in, self.pending_out)
        mine[key] = (b, self.reg.get(b + 0x20, 0))
        if key not in other and key[0] == 'm2m':
            alt = next((k for k in other if k[0] == 'm2m'), None)   # M2M halves on different channel numbers
            if alt is None: return
            other[key] = other.pop(alt)
        if key not in other: return
        out, inn = self.pending_out.pop(key), self.pending_in.pop(key)
        if key == ('peri', PERI_JPEG): self._jpeg(out, inn)
        else: self._copy(out, inn)
    def _copy(self, out, inn):
        (ob, ol), (ib, il) = out, inn
        m = self.m
        s, d = parse_desc(m, ol), parse_desc(m, il)
        bpp = int(s['bpp']); w = min(s['hb'], d['hb']) or s['hb']; h = min(s['vb'], d['vb']) or s['vb']
        for row in range(h):
            sa = s['buf'] + ((s['y'] + row) * s['ha'] + s['x']) * bpp
            da = d['buf'] + ((d['y'] + row) * d['ha'] + d['x']) * bpp
            m.write(da, m.read(sa, w * bpp))
        self._complete(ob, ol, s, ib, il, d)
        self.copies += 1
    def _jpeg(self, out, inn):
        (ob, ol), (ib, il) = out, inn
        m = self.m
        s, d = parse_desc(m, ol), parse_desc(m, il)
        try:
            img = self._decode_jpeg(s['buf'], s['hb'])         # 1-D descriptor: hb = length of the data
            self._write_picture(img, d)
            self.jpeg_frames += 1
        except Exception:
            self.jpeg_errors += 1
        self._complete(ob, ol, s, ib, il, d)
    def _decode_jpeg(self, data_addr, n):
        import io
        from PIL import Image
        back = self.m.read(max(data_addr - 0x10000, 0x48000000), min(0x10000, data_addr - 0x48000000)) \
            if data_addr >= 0x48000000 else self.m.read(data_addr - 0x2000, 0x2000)
        i = back.rfind(b'\xff\xd8\xff')
        if i < 0: raise ValueError('no SOI before the JPEG data')
        start = data_addr - len(back) + i
        img = Image.open(io.BytesIO(self.m.read(start, data_addr - start + n + 2)))
        img.load()
        return img.convert('RGB')
    def _write_picture(self, img, d):
        import numpy as np
        w, h = d['ha'], d['va']
        if img.size != (w, h): img = img.crop((0, 0, w, h))
        px = np.asarray(img, dtype=np.uint16)
        bpp = int(d['bpp'])
        if bpp == 2:
            v = ((px[..., 0] >> 3) << 11) | ((px[..., 1] >> 2) << 5) | (px[..., 2] >> 3)
            raw = v.astype('<u2').tobytes()
        elif bpp == 3: raw = px[..., ::-1].astype(np.uint8).tobytes()
        elif bpp == 4:
            a = np.full(px.shape[:2] + (1,), 255, dtype=np.uint16)
            raw = np.concatenate([px[..., ::-1], a], axis=2).astype(np.uint8).tobytes()
        else: raise ValueError(f'unsupported output pixel size {bpp}')
        self.m.write(d['buf'], raw)
    def _complete(self, ob, ol, s, ib, il, d):
        m = self.m
        m.w32(ol, s['w0'] & 0x7FFFFFFF); m.w32(il, (d['w0'] & 0x7FFFFFFF) | (1 << 30))
        self.reg[ob + 0x28] = ol; self.reg[ib + 0x28] = il
        self.raw[ob] = self.raw.get(ob, 0) | 0b1011          # DONE | EOF | TOTAL_EOF
        self.raw[ib] = self.raw.get(ib, 0) | 0b11            # DONE | SUC_EOF
        self._update()
    def _update(self):
        for i in range(N_OUT):
            b = i * 0x100; self.intc.set(f'DMA2D_OUT_CH{i}', bool(self.raw.get(b, 0) & self.reg.get(b + 8, 0)))
        for i in range(N_IN):
            b = 0x500 + i * 0x100; self.intc.set(f'DMA2D_IN_CH{i}', bool(self.raw.get(b, 0) & self.reg.get(b + 8, 0)))
