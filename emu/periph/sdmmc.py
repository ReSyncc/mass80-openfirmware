"""DesignWare SD/MMC host (ESP32-P4 SDMMC) with an SDHC card backed by a raw image file.

Only the internal-DMA (IDMAC) data path used by ESP-IDF's sdmmc_host driver is modelled.

Card latency (off by default: every command completes at once, as before): SdCard.latency(read_ms, write_ms, block_us)
makes a data command's data-transfer-over interrupt come read_ms (CMD17/18) or write_ms (CMD24/25) plus block_us per
512-byte block later in virtual time -- the time a real card takes before and while it moves the data. The data itself
is in place at once (the driver looks at it only after the interrupt), command responses stay immediate, and the
waiting task blocks on the driver's event queue as on hardware, so other tasks run meanwhile. Counters (data_reads,
blocks_read, data_writes, blocks_written) are kept whatever the latency.
"""
import struct, os
from emu.machine import Device

INT_CMD_DONE, INT_DTO, INT_RTO = 1 << 2, 1 << 3, 1 << 8
BLK = 512

class SdCard:
    """SDHC/SDXC card state machine (enough of the SD physical layer for ESP-IDF's sdmmc_card_init + block I/O)."""
    def __init__(self, path):
        self.path = path
        self.f = open(path, 'r+b')
        self.size = os.path.getsize(path)
        self.rca = 0x1234
        self.acmd = False
        self.state = 0                       # 0 idle 1 ready 2 ident 3 stby 4 tran
        self.log = []
        self.read_ns = self.write_ns = self.block_ns = 0   # latency model (board state: survives chip resets)
        self.data_reads = self.blocks_read = self.data_writes = self.blocks_written = 0
    def latency(self, read_ms=0.0, write_ms=0.0, block_us=0.0):
        """Data commands complete read_ms / write_ms + block_us per block later (virtual time); 0, 0, 0: at once."""
        self.read_ns, self.write_ns, self.block_ns = int(read_ms * 1e6), int(write_ms * 1e6), int(block_us * 1e3)
        return self
    def data_ns(self, is_write, nbytes):
        return (self.write_ns if is_write else self.read_ns) + self.block_ns * ((nbytes + BLK - 1) // BLK)
    def status(self): return (self.state << 9) | (1 << 8) | (0x20 if self.acmd else 0)
    def csd(self):
        c_size = self.size // (512 * 1024) - 1
        v = (1 << 126) | (0x0E << 112) | (0x32 << 96) | (0x5B5 << 84) | (9 << 80) | (c_size << 48) \
            | (1 << 46) | (0x7F << 39) | (2 << 26) | (9 << 22) | 1
        return v
    def cid(self):
        return (0x03 << 120) | (int.from_bytes(b'M8', 'big') << 104) | (int.from_bytes(b'EMUSD', 'big') << 64) \
            | (0x10 << 56) | (0xC0FFEE01 << 24) | (0x16A << 8) | 1
    def command(self, idx, arg, data_out=None, nbytes=0):
        """Returns (response or None for timeout, data_in bytes or None)."""
        acmd, self.acmd = self.acmd, False
        self.log.append((idx, arg, acmd))
        if idx == 0: self.state = 0; return 0, None
        if idx == 8: return arg & 0xFFF, None
        if idx == 55: self.acmd = True; return self.status() | 0x20, None
        if acmd:
            if idx == 41: self.state = 1; return 0xC0FF8000, None
            if idx == 6: return self.status(), None
            if idx == 51: return self.status(), bytes([0x02, 0x35, 0x80, 0x00, 0, 0, 0, 0])
            if idx == 13: return self.status(), bytes(64)
            if idx == 42: return self.status(), None
        if idx == 2: self.state = 2; return ('long', self.cid()), None
        if idx == 3: self.state = 3; return (self.rca << 16) | (self.status() & 0xFFFF), None
        if idx == 9: return ('long', self.csd()), None
        if idx == 10: return ('long', self.cid()), None
        if idx == 7: self.state = 4 if (arg >> 16) == self.rca else 3; return self.status(), None
        if idx == 13: return self.status(), None
        if idx == 16: return self.status(), None
        if idx == 12: self.state = 4; return self.status(), None
        if idx == 6:                                               # SWITCH_FUNC: report/select high speed
            st = bytearray(64); st[0:2] = b'\x00\xC8'
            for g in range(6): st[2 + 2 * g: 4 + 2 * g] = b'\x80\x01'
            st[12:14] = b'\x80\x03'; st[16] = arg & 0xF if (arg & 0xF) in (0, 1) else 0
            return self.status(), bytes(st)
        if idx in (17, 18):
            self.data_reads += 1; self.blocks_read += (nbytes + BLK - 1) // BLK
            self.f.seek(arg * BLK); d = self.f.read(nbytes)
            return self.status(), d.ljust(nbytes, b'\0')
        if idx in (24, 25):
            self.data_writes += 1; self.blocks_written += (len(data_out or b'') + BLK - 1) // BLK
            self.f.seek(arg * BLK); self.f.write(data_out); self.f.flush()
            return self.status(), None
        if idx in (5, 1, 52, 53): return None, None                # SDIO / MMC probes: no response
        if idx in (23, 32, 33, 38): return self.status(), None
        return None, None

class SdmmcHost(Device):
    def __init__(self, intc, card=None, clock=None):
        super().__init__(); self.intc = intc; self.card = card
        self.rintsts = 0; self.idsts = 0
        self.clock = clock                   # () -> virtual ns; the latency model needs it
        self.pending = None                  # (due ns, rintsts bits, idsts bits) of a data command still "on the card"
    def read(self, off, size):
        if off == 0x00: return self.reg.get(0, 0) & ~7              # reset bits self-clear
        if off == 0x2C: return self.reg.get(0x2C, 0) & 0x7FFFFFFF   # start_cmd self-clears
        if off == 0x40: return self.rintsts & self.reg.get(0x24, 0)
        if off == 0x44: return self.rintsts
        if off == 0x48: return 0x00000406 & ~(1 << 9)               # STATUS: fifo empty, data not busy
        if off == 0x50: return 0 if self.card else 3                # CDETECT (active low)
        if off == 0x8C: return self.idsts
        return super().read(off, size)
    def write(self, off, size, val):
        if off == 0x44: self.rintsts &= ~val; self._update(); return
        if off == 0x8C: self.idsts &= ~val; self._update(); return
        super().write(off, size, val)
        if (off == 0x2C and size == 4 and val & (1 << 31)) or (off == 0x2F and val & 0x80):   # CMD is written bytewise too
            self._command(self.reg.get(0x2C, 0))
        elif off in (0x24, 0x90, 0x00): self._update()
    def _update(self):
        ctrl_int_en = self.reg.get(0, 0) & (1 << 4)
        pend = (self.rintsts & self.reg.get(0x24, 0)) or (self.idsts & self.reg.get(0x90, 0))
        self.intc.set('SDIO_HOST', bool(pend and ctrl_int_en))
    def _dma_buffers(self):
        """Walk the IDMAC descriptor chain: [(desc_addr, buf, len)]."""
        out = []; d = self.reg.get(0x88, 0); seen = set()
        while d and d not in seen and len(out) < 4096:
            seen.add(d)
            des0, des1, buf, nxt = struct.unpack('<4I', self.m.read(d, 16))
            if not des0 & (1 << 31): break                          # not owned by DMA
            out.append((d, buf, des1 & 0x1FFF, des0))
            if des0 & (1 << 2): break                               # last descriptor
            d = nxt
        return out
    def _command(self, cmd):
        if cmd & (1 << 21): return                                   # clock update only
        idx = cmd & 0x3F; arg = self.reg.get(0x28, 0)
        has_data = bool(cmd & (1 << 9)); is_write = bool(cmd & (1 << 10))
        nbytes = self.reg.get(0x20, 0) if has_data else 0
        if self.card is None:
            self.rintsts |= INT_RTO | INT_CMD_DONE; self._update(); return
        bufs = self._dma_buffers() if has_data else []
        data_out = None
        if has_data and is_write:
            data_out = b''.join(self.m.read(b, n) for _, b, n, _ in bufs)[:nbytes]
        resp, data_in = self.card.command(idx, arg, data_out, nbytes)
        if resp is None:
            self.rintsts |= INT_RTO | INT_CMD_DONE; self._update(); return
        if isinstance(resp, tuple):
            v = resp[1]
            for i in range(4): self.reg[0x30 + 4 * i] = (v >> (32 * i)) & 0xFFFFFFFF
        else:
            self.reg[0x30] = resp & 0xFFFFFFFF
        self.rintsts |= INT_CMD_DONE
        if has_data:
            if not is_write and data_in is not None:
                pos = 0
                for _, b, n, _ in bufs:
                    chunk = data_in[pos:pos + n]
                    if chunk: self.m.write(b, chunk)
                    pos += n
            for d, _, _, des0 in bufs:
                self.m.w32(d, des0 & 0x7FFFFFFF)                    # hand descriptors back to the host
            delay = self.card.data_ns(is_write, nbytes) if self.clock else 0
            if delay > 0:                                            # the card is busy: the transfer ends later
                self._update()
                self.pending = (self.clock() + delay, INT_DTO, (1 << 8) | (1 if is_write else 2))
                return
            self.rintsts |= INT_DTO
            self.idsts |= (1 << 8) | (1 if is_write else 2)          # NIS + TI/RI
        self._update()
    # ---- time (the latency model) ------------------------------------------------------------
    def tick(self):
        if self.pending is not None and self.clock() >= self.pending[0]:
            _, rint, ids = self.pending
            self.pending = None
            self.rintsts |= rint; self.idsts |= ids
            self._update()
    def next_event_ns(self):
        return self.pending[0] if self.pending is not None else None
