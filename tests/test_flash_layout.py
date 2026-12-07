"""Flash geometry (docs/contracts/safemode "Flash geometry"): 8 MB, the vendor partition table byte for byte, and an
app that fits the `factory` slot -- in every firmware profile that is built, and in the emulator's flash model.

The vendor table (third_party/vendor_rom/partition-table.bin, untracked vendor material) is what the real unit holds
at 0x8000 (re/FINDINGS.md section 9); comparisons against it are skipped when it is not present."""
import os, re, struct, sys
import pytest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..'))
sys.path.insert(0, ROOT)
from emu import flash  # noqa: E402

VENDOR_PT = os.path.join(ROOT, 'third_party', 'vendor_rom', 'partition-table.bin')
PROFILES = [d for d in ('build', 'build-hw', 'build-test') if os.path.exists(os.path.join(ROOT, 'firmware', d, 'm80fw.bin'))]
need_build = pytest.mark.skipif(not PROFILES, reason='no firmware profile built (firmware/build.sh)')
need_vendor = pytest.mark.skipif(not os.path.exists(VENDOR_PT), reason='vendor partition table not present')

# what the real unit has (FINDINGS 9 / 7): (label, type, subtype, offset, size)
EXPECTED = [('nvs', 1, 0x02, 0x9000, 0x6000), ('phy_init', 1, 0x01, 0xF000, 0x1000),
            ('factory', 0, 0x00, 0x10000, 0x500000), ('storage', 1, 0x82, 0x510000, 0x100000),
            ('coredump', 1, 0x03, 0x610000, 0x10000)]


def parse_table(blob):
    """ESP-IDF partition table -> [(label, type, subtype, offset, size)]; checks the MD5 entry and the padding."""
    import hashlib
    out, i = [], 0
    while i + 32 <= len(blob):
        e = blob[i:i + 32]
        if e[:2] == b'\xEB\xEB':
            assert e[16:32] == hashlib.md5(blob[:i]).digest(), 'MD5 entry does not match'
            assert set(blob[i + 32:]) <= {0xFF}, 'not 0xFF padded after the MD5 entry'
            return out
        magic, typ, sub, off, size, label, flags = struct.unpack('<HBBII16sI', e)
        assert magic == 0x50AA and flags == 0
        out.append((label.rstrip(b'\0').decode(), typ, sub, off, size))
        i += 32
    raise AssertionError('no MD5 entry')


def test_emulator_flash_model_is_the_real_unit():
    assert flash.FLASH_SIZE == 8 << 20 and flash.Flash.SIZE == 8 << 20
    jedec = flash.Flash.JEDEC_ID
    assert (jedec >> 16, jedec & 0xFFFF) == (0x85, 0x2017)           # esptool: manufacturer 85, device 2017
    assert 1 << (jedec & 0xFF) == flash.FLASH_SIZE                    # capacity byte 0x17 = 2^23
    pt = flash.partition_table()
    assert len(pt) == flash.PT_SIZE == 0xC00
    assert parse_table(pt) == EXPECTED
    assert flash.APP_OFFSET == 0x10000 and flash.APP_SLOT_SIZE == 0x500000
    f = flash.Flash(b'\xE9' + bytes(15))
    assert f.read(flash.PT_OFFSET, flash.PT_SIZE) == pt and f.read(0x10000, 1) == b'\xE9'
    with pytest.raises(AssertionError):
        flash.Flash(bytes(flash.APP_SLOT_SIZE + 1))                    # an app larger than factory never loads


@need_vendor
def test_emulator_table_is_byte_identical_to_the_vendor_table():
    assert flash.partition_table() == open(VENDOR_PT, 'rb').read()


@need_build
@pytest.mark.parametrize('profile', PROFILES)
def test_generated_partition_table(profile):
    blob = open(os.path.join(ROOT, 'firmware', profile, 'partition_table', 'partition-table.bin'), 'rb').read()
    assert parse_table(blob) == EXPECTED
    assert blob == flash.partition_table()
    if os.path.exists(VENDOR_PT):
        assert blob == open(VENDOR_PT, 'rb').read(), 'partitions.csv no longer generates the vendor table'


@need_build
@pytest.mark.parametrize('profile', PROFILES)
def test_image_header_and_slot(profile):
    """The image says 8 MB in its header, fits the factory slot, and the build checks that fit itself."""
    d = os.path.join(ROOT, 'firmware', profile)
    img = open(os.path.join(d, 'm80fw.bin'), 'rb').read()
    assert img[0] == 0xE9
    assert img[3] >> 4 == 3, f'flash size code {img[3] >> 4} in the image header, 3 = 8 MB'
    assert len(img) <= 0x500000
    sdk = open(os.path.join(d, 'config', 'sdkconfig.h')).read()
    assert re.search(r'#define CONFIG_ESPTOOLPY_FLASHSIZE "8MB"', sdk)
    # ESP-IDF's app_check_size step (components/partition_table/check_sizes.py) runs on every build and fails it if
    # the binary outgrows the smallest app partition
    ninja = open(os.path.join(d, 'build.ninja')).read()
    assert re.search(r'check_sizes\.py --offset 0x8000 partition --type app \S*partition-table\.bin \S*m80fw\.bin', ninja)
