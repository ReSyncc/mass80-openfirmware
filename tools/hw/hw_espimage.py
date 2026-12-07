"""ESP application image and partition-table parsing/validation (pure functions, no device access).

Written against the documented ESP image format. `tools/fwimage.py` (RE helper) only loads segments and does not
verify checksums, so validation lives here.
"""
import hashlib
import struct
from dataclasses import dataclass, field

CHIP_ID_ESP32P4 = 0x12
FLASH_SIZE_NIBBLE = {0: 1 << 20, 1: 2 << 20, 2: 4 << 20, 3: 8 << 20, 4: 16 << 20, 5: 32 << 20,
                     6: 64 << 20, 7: 128 << 20}
# header byte 3, low nibble -> MHz. esptool 5.x: ESP32P4ROM inherits ESP32ROM.FLASH_FREQUENCY (80m 0xF, 40m 0x0,
# 26m 0x1, 20m 0x2); checked against a real build-hw image (40m -> 0x30 with the 8 MB size nibble) and the vendor
# March image (80 MHz -> 0x3F).
FLASH_FREQ_NIBBLE = {0x0: 40, 0x1: 26, 0x2: 20, 0xF: 80}
FLASH_MODE_BYTE = {0: "qio", 1: "qout", 2: "dio", 3: "dout"}
APP_DESC_MAGIC = 0xABCD5432
APP_DESC_ELF_SHA256 = 144     # offset of esp_app_desc_t.app_elf_sha256 (32 bytes) inside the descriptor
BUILD_ID_HEX = 16             # m80fw's build id: this many leading hex digits of that SHA-256


class ImageError(Exception):
    pass


@dataclass
class AppDesc:
    project_name: str
    version: str
    idf_ver: str
    date: str
    time: str
    secure_version: int
    elf_sha256: str = ""     # hex; esptool elf2image patches in the SHA-256 of the .elf the image was made from


@dataclass
class AppImage:
    size: int
    chip_id: int
    flash_size: int          # decoded from the header nibble (bytes), 0 if unknown
    min_rev_full: int        # e.g. 103 for v1.3
    segments: int
    entry: int
    desc: AppDesc | None = None
    flash_mode: str = ""     # "dio", ... (header byte 2), "" if unknown
    flash_freq_mhz: int = 0  # header byte 3 low nibble, 0 if unknown
    max_rev_full: int = 0xFFFF


def _cstr(b):
    i = b.find(b"\0")
    return (b if i < 0 else b[:i]).decode("utf-8", "replace")


def parse_app_desc(seg0):
    """seg0 = data of the first segment; esp_app_desc_t sits at its start."""
    if len(seg0) < 256:
        return None
    magic, secure_version = struct.unpack_from("<II", seg0, 0)
    if magic != APP_DESC_MAGIC:
        return None
    return AppDesc(version=_cstr(seg0[16:48]), project_name=_cstr(seg0[48:80]), time=_cstr(seg0[80:96]),
                   date=_cstr(seg0[96:112]), idf_ver=_cstr(seg0[112:144]), secure_version=secure_version,
                   elf_sha256=seg0[APP_DESC_ELF_SHA256:APP_DESC_ELF_SHA256 + 32].hex())


def build_id(desc):
    """m80fw's build id of an image: the first 16 hex digits of the ELF SHA-256 in its app descriptor -- what the
    running firmware reports as control HELLO / INFO "build" (before "-<profile>") and in its first start-up line
    ("m80fw: version 0.1.0, build <id>-hw"). None without a descriptor or with the hash never filled in (zeros)."""
    sha = desc.elf_sha256 if desc is not None else ""
    if len(sha) < BUILD_ID_HEX or not sha.strip("0"):
        return None
    return sha[:BUILD_ID_HEX].lower()


def split_build(text):
    """A firmware "build" string -> (id, profile): '5e2ef88e1234abcd-hw' -> ('5e2ef88e1234abcd', 'hw'); None if
    it is not one."""
    if not isinstance(text, str):
        return None
    bid, _, profile = text.strip().partition("-")
    if len(bid) != BUILD_ID_HEX or any(c not in "0123456789abcdef" for c in bid) or not profile:
        return None
    return bid, profile


def parse_app_image(data, require_hash=True):
    """Parse and verify an app image. Raises ImageError for any structural/checksum/hash problem."""
    if len(data) < 24 + 8:
        raise ImageError("file too short to be an ESP image")
    magic, nseg, mode, szfreq, entry = struct.unpack_from("<BBBBI", data, 0)
    if magic != 0xE9:
        raise ImageError("bad image magic 0x%02x (expected 0xe9)" % magic)
    if not 1 <= nseg <= 16:
        raise ImageError("implausible segment count %d" % nseg)
    chip_id, _min_rev = struct.unpack_from("<HB", data, 12)
    min_rev_full, max_rev_full = struct.unpack_from("<HH", data, 15)
    hash_appended = data[23]
    off = 24
    cksum = 0xEF
    first = None
    for i in range(nseg):
        if off + 8 > len(data):
            raise ImageError("segment %d header runs past end of file" % i)
        _addr, ln = struct.unpack_from("<II", data, off)
        off += 8
        if ln > len(data) or off + ln > len(data):
            raise ImageError("segment %d (len %d) runs past end of file" % (i, ln))
        seg = data[off:off + ln]
        if first is None:
            first = seg
        for b in seg:
            cksum ^= b
        off += ln
    # checksum byte is the last byte of the 16-byte-aligned block that follows the segments
    ck_off = (off + 16) & ~0xF
    ck_off -= 1
    if ck_off >= len(data):
        raise ImageError("file truncated before the checksum byte")
    if data[ck_off] != cksum:
        raise ImageError("segment checksum mismatch (file 0x%02x, computed 0x%02x)" % (data[ck_off], cksum))
    end = ck_off + 1
    if hash_appended == 1:
        if end + 32 > len(data):
            raise ImageError("file truncated before the appended SHA-256")
        want = data[end:end + 32]
        got = hashlib.sha256(data[:end]).digest()
        if want != got:
            raise ImageError("appended SHA-256 does not match the image contents")
        end += 32
    elif hash_appended == 0:
        if require_hash:
            raise ImageError("image has no appended SHA-256 (hash_appended=0)")
    else:
        raise ImageError("bad hash_appended field %d" % hash_appended)
    if end != len(data):
        raise ImageError("%d unexpected trailing bytes after the image" % (len(data) - end))
    return AppImage(size=len(data), chip_id=chip_id, flash_size=FLASH_SIZE_NIBBLE.get(szfreq >> 4, 0),
                    min_rev_full=min_rev_full, segments=nseg, entry=entry, desc=parse_app_desc(first),
                    flash_mode=FLASH_MODE_BYTE.get(mode, ""), flash_freq_mhz=FLASH_FREQ_NIBBLE.get(szfreq & 0xF, 0),
                    max_rev_full=max_rev_full)


# ---- partition table -------------------------------------------------------------------------------------------

@dataclass
class Partition:
    label: str
    ptype: int
    subtype: int
    offset: int
    size: int


def parse_partition_table(blob):
    """Parse a 0xC00-byte partition table (entries 32 bytes, 0xEBEB MD5 entry, 0xFF end). Raises ImageError."""
    parts = []
    for off in range(0, min(len(blob), 0xC00), 32):
        e = blob[off:off + 32]
        if len(e) < 32:
            break
        magic = struct.unpack_from("<H", e, 0)[0]
        if e == b"\xff" * 32:
            break
        if magic == 0xEBEB:
            continue
        if magic != 0x50AA:
            raise ImageError("bad partition entry magic 0x%04x at +0x%x" % (magic, off))
        ptype, sub, poff, psize = struct.unpack_from("<BBII", e, 2)
        parts.append(Partition(_cstr(e[12:28]), ptype, sub, poff, psize))
    if not parts:
        raise ImageError("partition table is empty")
    return parts


def validate_partitions(parts, flash_size):
    """Sanity: inside flash, above the table, non-overlapping, 4 KiB aligned."""
    last = 0x9000
    for p in sorted(parts, key=lambda p: p.offset):
        if p.offset < last:
            raise ImageError("partition %r overlaps the previous region or the table" % p.label)
        if p.offset % 0x1000 or p.size % 0x1000 or p.size == 0:
            raise ImageError("partition %r is not 4 KiB aligned/non-empty" % p.label)
        if p.offset + p.size > flash_size:
            raise ImageError("partition %r extends past the end of flash" % p.label)
        last = p.offset + p.size
    return sorted(parts, key=lambda p: p.offset)
