"""MSPI: SPI1 (flash command port) and SPI0 (flash cache/MMU) for ESP32-P4."""
import struct
from emu.machine import Device

PAGE = 0x10000
MMU_VALID = 1 << 12

class FlashSpi1(Device):
    """Executes SPI NOR commands issued through SPI_MEM_1 (USR transactions + legacy command bits)."""
    W0 = 0x58
    def __init__(self, flash):
        super().__init__(); self.flash = flash; self.log = []
    def _w(self, nbytes):
        return b''.join(struct.pack('<I', self.reg.get(self.W0 + 4 * i, 0)) for i in range(16))[:nbytes]
    def _set_w(self, data):
        data = data + b'\0' * ((-len(data)) % 4)
        for i in range(0, min(len(data), 64), 4):
            self.reg[self.W0 + i] = struct.unpack_from('<I', data, i)[0]
    def write(self, off, size, val):
        super().write(off, size, val)
        if off == 0x00 and size == 4 and val:
            self._exec(val)
            self.reg[0x00] = 0
    def _exec(self, cmdreg):
        f = self.flash
        if cmdreg & (1 << 18):   # USR
            user = self.reg.get(0x18, 0); user1 = self.reg.get(0x1C, 0); user2 = self.reg.get(0x20, 0)
            cmd = user2 & 0xFFFF if user & (1 << 31) else None
            abits = ((user1 >> 26) & 0x3F) + 1
            addr = (self.reg.get(0x04, 0) & ((1 << abits) - 1)) if user & (1 << 30) else 0
            mosi = self._w((self.reg.get(0x24, 0) & 0x3FF) // 8 + 1) if user & (1 << 27) else b''
            miso_n = ((self.reg.get(0x28, 0) & 0x3FF) + 1 + 7) // 8 if user & (1 << 28) else 0
            self.log.append((cmd, addr, len(mosi), miso_n))
            out = self._flash_cmd(cmd, addr, mosi, miso_n)
            if miso_n: self._set_w((out + b'\0' * miso_n)[:miso_n])
            return
        bit = lambda n: cmdreg & (1 << n)
        if bit(30): f.wel = True
        if bit(29): f.wel = False
        if bit(28): self._set_w(bytes([f.JEDEC_ID >> 16 & 0xFF, f.JEDEC_ID >> 8 & 0xFF, f.JEDEC_ID & 0xFF, 0]))
        if bit(27): self.reg[0x2C] = (self.reg.get(0x2C, 0) & ~0xFFFF) | (f.status & 0xFF)
        if bit(26): f.status = (f.status & 0xFF00) | (self.reg.get(0x2C, 0) & 0xFF)
        if bit(24): f.erase(self.reg.get(0x04, 0) & 0xFFFFFF, 0x1000)
        if bit(23): f.erase(self.reg.get(0x04, 0) & 0xFFFFFF, 0x10000)
        if bit(25):
            a = self.reg.get(0x04, 0); n = a >> 24; f.program(a & 0xFFFFFF, self._w(n))
        if bit(31):
            a = self.reg.get(0x04, 0); n = a >> 24; self._set_w(f.read(a & 0xFFFFFF, n))
    def _flash_cmd(self, cmd, addr, mosi, n):
        f = self.flash
        if cmd == 0x9F: return bytes([f.JEDEC_ID >> 16 & 0xFF, f.JEDEC_ID >> 8 & 0xFF, f.JEDEC_ID & 0xFF]) * 2
        if cmd == 0x05: return bytes([(f.status & 0xFC) | (2 if f.wel else 0)]) * max(n, 1)
        if cmd == 0x35: return bytes([f.status >> 8 & 0xFF]) * max(n, 1)
        if cmd == 0x15: return b'\0' * max(n, 1)
        if cmd == 0x06: f.wel = True
        elif cmd == 0x04: f.wel = False
        elif cmd == 0x01 and mosi:
            f.status = mosi[0] | ((mosi[1] << 8) if len(mosi) > 1 else (f.status & 0xFF00))
        elif cmd == 0x31 and mosi: f.status = (f.status & 0xFF) | (mosi[0] << 8)
        elif cmd in (0x03, 0x0B, 0x3B, 0x6B, 0xBB, 0xEB, 0x13, 0x0C, 0xEC, 0x6C): return f.read(addr, n)
        elif cmd in (0x02, 0x32, 0x12, 0x34): f.program(addr, mosi)
        elif cmd in (0x20, 0x21): f.erase(addr, 0x1000)
        elif cmd in (0x52,): f.erase(addr, 0x8000)
        elif cmd in (0xD8, 0xDC): f.erase(addr, 0x10000)
        elif cmd == 0x5A: return b'\xFF' * n          # no SFDP
        elif cmd == 0x4B: return bytes(range(0x10, 0x10 + n))
        elif cmd in (0xAB, 0x90): return bytes([0x17] * n)
        return b'\0' * n

class Mmu(Device):
    """SPI_MEM_0-style MMU table. Valid flash entries copy the flash page into the XIP window."""
    def __init__(self, flash, vbase, name):
        super().__init__(); self.flash = flash; self.vbase = vbase; self.name = name
        self.table = [0] * 1024; self.index = 0
    def read(self, off, size):
        if off == 0x37C: return self.table[self.index & 0x3FF]
        if off == 0x380: return self.index
        return super().read(off, size)
    def write(self, off, size, val):
        if off == 0x380: self.index = val; return
        if off == 0x37C:
            i = self.index & 0x3FF; old = self.table[i]; self.table[i] = val
            if self.flash is not None and (val & MMU_VALID) and val != old and not (val & (1 << 10)):
                self.m.uc.mem_write(self.vbase + i * PAGE, self.flash.read((val & 0x7FF) * PAGE, PAGE))
                self.m.reapply_patches(self.vbase + i * PAGE, self.vbase + (i + 1) * PAGE)
            return
        super().write(off, size, val)
