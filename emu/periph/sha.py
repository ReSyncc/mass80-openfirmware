"""ESP32-P4 SHA accelerator (DR_REG_SHA_BASE = 0x50091000), typical (block) mode, SHA-224/SHA-256 only.

What ESP-IDF's mbedTLS port uses for inputs of at most 512 bytes per update (esp_sha_block via sha_hal): the
firmware writes the 64-byte block to M_MEM, then START (first block: the standard IV) or CONTINUE (chaining value
from H_MEM, which the driver restores before continuing a context), polls BUSY and reads the state from H_MEM.
Both memories hold the message / digest bytes in order, i.e. big-endian words as seen by the hash. The hash is
computed instantly, so BUSY always reads 0. DMA mode (inputs > 512 bytes) and the other algorithms are not modelled
and fail loudly rather than producing a wrong digest.
"""
import struct
from emu.machine import Device

MODE, START, CONTINUE, BUSY, DMA_START, DMA_CONTINUE, DATE = 0x00, 0x10, 0x14, 0x18, 0x1C, 0x20, 0x2C
H_MEM, M_MEM = 0x40, 0x80
SHA2_224, SHA2_256 = 1, 2
M32 = 0xFFFFFFFF

_K = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]
_IV = {
    SHA2_224: [0xc1059ed8, 0x367cd507, 0x3070dd17, 0xf70e5939, 0xffc00b31, 0x68581511, 0x64f98fa7, 0xbefa4fa4],
    SHA2_256: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19],
}


def _ror(x, n): return ((x >> n) | (x << (32 - n))) & M32


def sha256_compress(h, block):
    """One SHA-256 compression: chaining value h (8 ints) and a 64-byte block -> new chaining value."""
    w = list(struct.unpack('>16I', block))
    for i in range(16, 64):
        a, b = w[i - 15], w[i - 2]
        s0 = _ror(a, 7) ^ _ror(a, 18) ^ (a >> 3)
        s1 = _ror(b, 17) ^ _ror(b, 19) ^ (b >> 10)
        w.append((w[i - 16] + s0 + w[i - 7] + s1) & M32)
    a, b, c, d, e, f, g, hh = h
    for i in range(64):
        t1 = (hh + (_ror(e, 6) ^ _ror(e, 11) ^ _ror(e, 25)) + ((e & f) ^ ((e ^ M32) & g)) + _K[i] + w[i]) & M32
        t2 = ((_ror(a, 2) ^ _ror(a, 13) ^ _ror(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) & M32
        hh, g, f, e, d, c, b, a = g, f, e, (d + t1) & M32, c, b, a, (t1 + t2) & M32
    return [(x + y) & M32 for x, y in zip(h, (a, b, c, d, e, f, g, hh))]


class Sha(Device):
    name = 'sha'

    def __init__(self):
        super().__init__()
        self.blocks = 0                   # blocks hashed (tests / diagnostics)

    def read(self, off, size):
        if off == BUSY: return 0
        return super().read(off, size)

    def _mem(self, base, n):
        return b''.join(struct.pack('<I', self.reg.get(base + 4 * i, 0)) for i in range(n))

    def write(self, off, size, val):
        super().write(off, size, val)
        if off in (START, CONTINUE) and val & 1:
            mode = self.reg.get(MODE, 0)
            if mode not in _IV:
                raise RuntimeError(f'emu SHA: algorithm {mode} not modelled (SHA-224/256 only)')
            h = _IV[mode] if off == START else list(struct.unpack('>8I', self._mem(H_MEM, 8)))
            h = sha256_compress(h, self._mem(M_MEM, 16))
            for i, word in enumerate(struct.unpack('<8I', struct.pack('>8I', *h))):
                self.reg[H_MEM + 4 * i] = word
            self.blocks += 1
        elif off in (DMA_START, DMA_CONTINUE) and val & 1:
            raise RuntimeError('emu SHA: DMA mode is not modelled (hash at most 512 bytes per mbedTLS update)')
