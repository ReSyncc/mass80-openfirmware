"""SPI NOR flash of the MASS80 screen module: backing store for the MSPI + MMU models.

Geometry and identity are the real unit's (re/FINDINGS.md section 9): 8 MB, JEDEC manufacturer 0x85 device 0x2017,
and the vendor partition table (byte-identical to third_party/vendor_rom/partition-table.bin and to what m80fw's
partitions.csv generates; tests/test_flash_layout.py checks all three agree).
"""
import struct, hashlib

FLASH_SIZE = 8 * 1024 * 1024
PT_OFFSET = 0x8000
PT_SIZE = 0xC00                  # ESP-IDF partition table: 3 KB, entries + MD5 entry, 0xFF padded
APP_OFFSET = 0x10000

# (label, type, subtype, offset, size) -- the vendor table, as read from the real unit (FINDINGS 9)
PARTITIONS = [
    ('nvs',      1, 0x02, 0x9000,   0x6000),
    ('phy_init', 1, 0x01, 0xF000,   0x1000),
    ('factory',  0, 0x00, 0x10000,  0x500000),
    ('storage',  1, 0x82, 0x510000, 0x100000),
    ('coredump', 1, 0x03, 0x610000, 0x10000),
]
APP_SLOT_SIZE = 0x500000

def partition_table():
    """The table as ESP-IDF's gen_esp32part.py writes it: 32-byte entries, the MD5 entry, 0xFF up to 3 KB."""
    out = b''
    for label, typ, sub, off, size in PARTITIONS:
        out += struct.pack('<HBBII16sI', 0x50AA, typ, sub, off, size, label.encode(), 0)
    out += b'\xEB\xEB' + b'\xFF' * 14 + hashlib.md5(out).digest()
    return out + b'\xFF' * (PT_SIZE - len(out))

def parse_partition_table(data):
    """[(label, type, subtype, offset, size)] from the table at PT_OFFSET of a flash image (stops at the MD5 entry /
    erased flash). Raises ValueError if there is no table."""
    out = []
    for o in range(PT_OFFSET, PT_OFFSET + PT_SIZE, 32):
        magic, typ, sub, off, size, label, _ = struct.unpack_from('<HBBII16sI', data, o)
        if magic != 0x50AA: break
        out.append((label.split(b'\0')[0].decode('ascii', 'replace'), typ, sub, off, size))
    if not out: raise ValueError('no partition table at 0x8000')
    return out

def boot_app_offset(data):
    """Offset of the app the 2nd-stage bootloader would start: the factory partition (the vendor table has no OTA
    slots; with OTA slots and no factory partition we take ota_0 -- otadata selection is not modelled)."""
    parts = parse_partition_table(data)
    apps = {sub: off for _, typ, sub, off, _ in parts if typ == 0}
    for sub in (0x00, 0x10):
        if sub in apps: return apps[sub]
    raise ValueError('partition table has no factory or ota_0 app')

class Flash:
    JEDEC_ID = 0x852017          # manufacturer 0x85, memory type 0x20, capacity 0x17 (2^23 = 8 MB): the real chip
    SIZE = FLASH_SIZE
    def __init__(self, app_bytes, base=None):
        """app_bytes=None: `base` is a complete flash image (e.g. a dump of a real unit) used verbatim -- its own
        bootloader, partition table, NVS and app; otherwise the vendor table and app_bytes are written on top of
        `base` (default: erased flash)."""
        self.data = bytearray(base) if base is not None else bytearray(b'\xFF' * FLASH_SIZE)
        assert len(self.data) == FLASH_SIZE, f'flash image must be {FLASH_SIZE} bytes, got {len(self.data)}'
        if app_bytes is not None:
            assert len(app_bytes) <= APP_SLOT_SIZE, f'app ({len(app_bytes)} bytes) does not fit the factory slot'
            pt = partition_table()
            self.data[PT_OFFSET:PT_OFFSET + len(pt)] = pt
            self.data[APP_OFFSET:APP_OFFSET + len(app_bytes)] = app_bytes
        else:
            assert base is not None, 'a verbatim flash needs a base image'
        self.app_offset = boot_app_offset(self.data)
        self.status = 0x0200     # QE set
        self.wel = False
    def read(self, addr, n):
        return bytes(self.data[addr % FLASH_SIZE:(addr % FLASH_SIZE) + n])
    def program(self, addr, buf):
        for i, b in enumerate(buf):
            self.data[(addr + i) % FLASH_SIZE] &= b
    def erase(self, addr, size):
        addr &= ~(size - 1)
        self.data[addr:addr + size] = b'\xFF' * size
