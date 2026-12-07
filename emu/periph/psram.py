"""AP-Memory HEX (x16) PSRAM as found in-package on ESP32-P4, driven through the ROM esp_rom_spi_* API.

The IDF driver (esp_psram_impl_ap_hex.c) only uses command-mode transactions for mode-register access and a
small reference-data write/read (timing tuning); bulk access goes through the cache/MMU window at 0x48000000,
which the emulator backs with plain RAM.
"""
import struct

REG_READ, REG_WRITE = 0x4040, 0xC0C0
SYNC_READ, SYNC_WRITE, BURST_READ, BURST_WRITE = 0x0000, 0x8080, 0x2020, 0xA0A0

class HexPsram:
    def __init__(self, size_mb=32):
        density = {4: 1, 8: 3, 16: 5, 32: 7, 64: 6}[size_mb]
        self.mr = {0: 0x13, 1: 0x0D, 2: density | (2 << 3), 3: 0x00, 4: 0x20, 8: 0x00}
        self.mem = {}          # byte store for command-mode data access
        self.cfg = None
    def install(self, m):
        m.hle(m.sym_by_name['esp_rom_spi_set_op_mode'], lambda m: None)
        m.hle(m.sym_by_name['esp_rom_spi_set_dtr_swap_mode'], lambda m: None)
        m.hle(m.sym_by_name['esp_rom_spi_cmd_config'], self._config)
        m.hle(m.sym_by_name['esp_rom_spi_cmd_start'], self._start)
    def _config(self, m):
        p = m.reg('a1')
        cmd, cmd_bits = struct.unpack('<HB', m.uc.mem_read(p, 3))
        addr_p, addr_bits, tx_p, tx_bits, rx_p, rx_bits, dummy = struct.unpack('<7I', m.uc.mem_read(p + 4, 28))
        addr = m.r32(addr_p) if addr_p and addr_bits else 0
        tx = bytes(m.uc.mem_read(tx_p, (tx_bits + 7) // 8)) if tx_p and tx_bits else b''
        self.cfg = (cmd, addr, tx, rx_bits)
    def _start(self, m):
        rx_buf, rx_len = m.reg('a1'), m.reg('a2')
        cmd, addr, tx, rx_bits = self.cfg
        out = b''
        if cmd == REG_READ:
            out = bytes([self.mr.get(addr, 0), self.mr.get(addr + 1, 0)])
        elif cmd == REG_WRITE and tx:
            self.mr[addr] = tx[0]
        elif cmd in (SYNC_WRITE, BURST_WRITE):
            for i, b in enumerate(tx): self.mem[addr + i] = b
        elif cmd in (SYNC_READ, BURST_READ):
            out = bytes(self.mem.get(addr + i, 0) for i in range(rx_len))
        if rx_buf and rx_len:
            m.uc.mem_write(rx_buf, (out + b'\0' * rx_len)[:rx_len])
