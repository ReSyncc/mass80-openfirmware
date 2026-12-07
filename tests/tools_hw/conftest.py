import hashlib
import os
import random
import struct
import sys

import pytest

HW = os.path.join(os.path.dirname(__file__), "..", "..", "tools", "hw")
sys.path.insert(0, os.path.abspath(HW))

import hw_common as C  # noqa: E402
from hw_esptool_wrapper import EspToolBase, EspToolError, Identity, PortIdentity, Security  # noqa: E402

MB = 1 << 20
MAC = "a0:b1:c2:d4:e5:f6"


def build_image(chip=0x12, flash_nibble=3, nseg=2, seg_len=1000, hash_appended=1, desc=True, seed=1,
                min_rev=0, bad_checksum=False, bad_hash=False, trailing=b"", freq_nibble=0xF, mode=2,
                max_rev=0xFFFF, elf_sha256=None, project=b"m80fw", version=b"1.2.3", extra=b""):
    """A structurally valid ESP app image. freq_nibble 0xF = 80 MHz, 0x0 = 40 MHz (ESP32ROM table); elf_sha256
    (32 bytes) goes into the descriptor; `extra` is placed in the last segment (e.g. a log string)."""
    rnd = random.Random(seed)
    hdr = bytearray(24)
    struct.pack_into("<BBBBI", hdr, 0, 0xE9, nseg, mode, (flash_nibble << 4) | freq_nibble, 0x4FF00000)
    struct.pack_into("<HBHH", hdr, 12, chip, 0, min_rev, max_rev)
    hdr[23] = hash_appended
    body = bytearray()
    ck = 0xEF
    for i in range(nseg):
        seg = bytearray(rnd.randbytes(seg_len))
        if i == 0 and desc:
            d = bytearray(256)
            struct.pack_into("<II", d, 0, 0xABCD5432, 0)
            d[16:16 + len(version)] = version
            d[48:48 + len(project)] = project
            d[80:80 + 8] = b"12:00:00"
            d[96:96 + 11] = b"Nov 13 2026"
            d[112:112 + 7] = b"v5.5.3\0"[:7]
            if elf_sha256 is not None:
                d[144:176] = elf_sha256
            seg[:256] = d
        if i == nseg - 1 and extra:
            seg[-len(extra):] = extra
        for b in seg:
            ck ^= b
        body += struct.pack("<II", 0x40000000 + i * 0x10000, len(seg)) + seg
    img = bytes(hdr) + bytes(body)
    pad = (-(len(img) + 1)) % 16
    img += b"\0" * pad + bytes([ck ^ (1 if bad_checksum else 0)])
    if hash_appended:
        h = hashlib.sha256(img).digest()
        if bad_hash:
            h = bytes([h[0] ^ 1]) + h[1:]
        img += h
    return img + trailing


def build_flash(seed=7):
    rnd = random.Random(seed)
    f = bytearray(b"\xff" * (8 * MB))
    boot = bytearray(b"\xe9" + rnd.randbytes(20000))
    f[0x2000:0x2000 + len(boot)] = boot
    ents = [("nvs", 1, 2, 0x9000, 0x6000), ("phy_init", 1, 1, 0xF000, 0x1000),
            ("factory", 0, 0, 0x10000, 0x500000), ("storage", 1, 0x82, 0x510000, 0x2E0000),
            ("coredump", 1, 3, 0x7F0000, 0x10000)]
    for i, (n, t, s, o, z) in enumerate(ents):
        e = struct.pack("<HBBII16sI", 0x50AA, t, s, o, z, n.encode(), 0)
        f[0x8000 + 32 * i:0x8000 + 32 * i + 32] = e
    f[0x9000:0x9000 + 300] = rnd.randbytes(300)               # nvs content
    stock = build_image(seed=99, seg_len=5000)
    f[0x10000:0x10000 + len(stock)] = stock
    return bytes(f)


class FakeTool(EspToolBase):
    """In-memory 8 MB flash that records every command. Every device operation first goes through the shared port
    guard (EspToolBase.require_console), as the real EspTool._run does before each esptool process."""
    instances = []

    def __init__(self, port, allowed_writes=(), flash=None, mac=MAC, flash_size=8 * MB, secure_boot=False,
                 flash_encryption=False, chip="ESP32-P4", revision=103, flash_id="85-2017", chip_id=0x12,
                 port_ident="console"):
        super().__init__(port, allowed_writes)
        # what the USB enumeration says the port is: "console" (303a:1001), a PortIdentity, or None (not listed)
        self.port_ident = (PortIdentity(port, 0x303A, 0x1001, "USB JTAG/serial debug unit")
                           if port_ident == "console" else port_ident)
        self.flash = bytearray(flash if flash is not None else build_flash())
        self.ident = Identity(chip, revision, mac, flash_size, flash_id)
        self.sec = Security(chip_id, secure_boot, flash_encryption)
        self.commands = []
        self.fail_write_after = None     # raise after this many bytes of a write were applied
        self.corrupt_read_n = None       # corrupt the n-th full read (0-based)
        self.full_reads = 0
        self.log = lambda *a, **k: None
        FakeTool.instances.append(self)

    def version(self): return "fake-5.6.0"
    def port_identity(self): return self.port_ident

    def identify(self):
        self.require_console()
        self.commands.append(("flash-id",))
        return self.ident

    def security(self):
        self.require_console()
        self.commands.append(("get-security-info",))
        return self.sec

    def read_flash(self, addr, size):
        self.require_console()
        self.commands.append(("read", addr, size))
        data = bytes(self.flash[addr:addr + size])
        if addr == 0 and size == len(self.flash):
            n = self.full_reads
            self.full_reads += 1
            if self.corrupt_read_n == n:
                data = bytes([data[0] ^ 1]) + data[1:]
        return data

    def _write_flash(self, addr, data):
        self.require_console()
        self.commands.append(("write", addr, len(data)))
        if self.fail_write_after is not None:
            k = self.fail_write_after
            self.flash[addr:addr + k] = data[:k]
            raise EspToolError("fake: connection lost mid-write")
        self.flash[addr:addr + len(data)] = data

    def hard_reset(self):
        self.require_console()
        self.commands.append(("hard-reset",))
        self.reset_done = True

    @property
    def writes(self): return [c for c in self.commands if c[0] == "write"]


class Env:
    def __init__(self, tmp):
        self.tmp = tmp
        self.configured = {}

    def factory(self, **kw):
        kw = {**self.configured, **kw}
        def make(port, allowed_writes=()):
            self.tool = FakeTool(port, allowed_writes, **kw)
            return self.tool
        return make

    def path(self, name): return str(self.tmp / name)


@pytest.fixture
def env(tmp_path):
    return Env(tmp_path)


@pytest.fixture
def backup(env):
    """A valid backup made by backup.main from a fake device."""
    import hw_backup as B
    out = env.path("stock.bin")
    assert B.main(["fake", out], tool_factory=env.factory()) == 0
    del env.tool   # later assertions are about the command under test only
    return out
