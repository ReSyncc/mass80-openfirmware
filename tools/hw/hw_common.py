"""Shared guards and helpers for the hardware scripts. Nothing here opens a port; devices are reached only
through an `EspToolBase` object handed in by the caller (a fake in tests)."""
import hashlib
import json
import os
import sys

import hw_espimage as espimage
from hw_esptool_wrapper import EspToolError, PortRefused, WriteRefused

APP_OFFSET = 0x10000
APP_MAX = 0x500000
BOOT_OFFSET = 0x2000
PT_OFFSET = 0x8000
PT_END = 0x9000                  # table is one 4 KiB sector
FLASH_SIZE = 8 << 20
CHIP = "ESP32-P4"
CHIP_ID = espimage.CHIP_ID_ESP32P4
EXIT_REFUSED, EXIT_FAILED, EXIT_INTERRUPTED = 2, 1, 3


class Refused(Exception):
    """A safety guard said no. Nothing was written."""


GUARDS = (Refused, WriteRefused, PortRefused)     # PortRefused: not the chip's console (303a:1001), esptool not started


def sha256(b):
    return hashlib.sha256(b).hexdigest()


def meta_path(bin_path):
    return bin_path + ".json"


def revision_str(r):
    return "v%d.%d" % (r // 100, r % 100)


def identity_meta(ident, sec):
    return {"chip": ident.chip, "revision": ident.revision, "revision_str": revision_str(ident.revision),
            "mac": ident.mac, "flash_id": ident.flash_id, "flash_size": ident.flash_size,
            "security": {"secure_boot": sec.secure_boot, "flash_encryption": sec.flash_encryption,
                         "chip_id": sec.chip_id}}


def load_backup(path):
    """Return (data, meta) for a backup, or raise Refused. Checks existence, JSON, size and sha256."""
    jp = meta_path(path)
    if not os.path.isfile(path):
        raise Refused("backup file %s does not exist" % path)
    if not os.path.isfile(jp):
        raise Refused("backup metadata %s does not exist" % jp)
    try:
        meta = json.load(open(jp))
        data = open(path, "rb").read()
    except (OSError, ValueError) as e:
        raise Refused("cannot read backup: %s" % e)
    for k in ("chip", "revision", "mac", "flash_id", "flash_size", "sha256", "security"):
        if k not in meta:
            raise Refused("backup metadata lacks %r" % k)
    if sha256(data) != meta["sha256"]:
        raise Refused("backup sha256 does not match its metadata (file corrupted or edited)")
    if len(data) != meta["flash_size"] or len(data) != FLASH_SIZE:
        raise Refused("backup is %d bytes; expected a full %d-byte 8 MB dump" % (len(data), FLASH_SIZE))
    if meta["chip"] != CHIP:
        raise Refused("backup is for chip %r, not %s" % (meta["chip"], CHIP))
    sec = meta["security"]
    if sec.get("secure_boot") is not False or sec.get("flash_encryption") is not False:
        raise Refused("backup metadata does not record secure boot and flash encryption as disabled")
    if data[BOOT_OFFSET] != 0xE9:
        raise Refused("backup has no bootloader image at 0x2000")
    try:
        parts = espimage.validate_partitions(
            espimage.parse_partition_table(data[PT_OFFSET:PT_END]), len(data))
    except espimage.ImageError as e:
        raise Refused("backup partition table invalid: %s" % e)
    return data, meta, parts


def check_device(tool, meta, say=print):
    """Identity + security guards against the backup metadata. Returns (ident, sec)."""
    ident = tool.identify()
    sec = tool.security()
    say("device: %s %s MAC %s flash %d MB id %s; secure boot %s, flash encryption %s" % (
        ident.chip, revision_str(ident.revision), ident.mac, ident.flash_size >> 20, ident.flash_id,
        "ENABLED" if sec.secure_boot else "disabled", "ENABLED" if sec.flash_encryption else "disabled"))
    if ident.chip != CHIP:
        raise Refused("device is %r, not %s" % (ident.chip, CHIP))
    if sec.chip_id is not None and sec.chip_id != CHIP_ID:
        raise Refused("security info reports chip id %s, expected %d" % (sec.chip_id, CHIP_ID))
    if sec.secure_boot or sec.flash_encryption:
        raise Refused("secure boot or flash encryption is enabled on the device; this tool does not support that")
    if ident.mac != meta["mac"].lower():
        raise Refused("device MAC %s differs from the backup's %s (is this the same keyboard?)" % (
            ident.mac, meta["mac"]))
    if ident.flash_size != meta["flash_size"] or ident.flash_size != FLASH_SIZE:
        raise Refused("device flash size %d differs from the backup's / expected 8 MB" % ident.flash_size)
    if ident.flash_id != meta["flash_id"]:
        raise Refused("device flash id %s differs from the backup's %s" % (ident.flash_id, meta["flash_id"]))
    if ident.revision != meta["revision"]:
        raise Refused("device chip revision differs from the backup's")
    return ident, sec


def check_boot_region_unchanged(tool, backup, say=print):
    """Bootloader (0x2000) and partition table (0x8000) on the device equal the backup's."""
    cur = tool.read_flash(BOOT_OFFSET, PT_END - BOOT_OFFSET)
    if cur != backup[BOOT_OFFSET:PT_END]:
        raise Refused("bootloader/partition table on the device differ from the backup; "
                      "something else has changed the flash, refusing to continue")
    say("bootloader (0x2000) and partition table (0x8000) match the backup")


def run_cli(fn, argv):
    """Run `fn(argv)` mapping outcomes to exit codes with clear messages."""
    try:
        return fn(argv) or 0
    except GUARDS as e:
        print("\nREFUSED: %s\nNothing was written." % e, file=sys.stderr)
        return EXIT_REFUSED
    except (EspToolError, OSError) as e:
        print("\nFAILED: %s" % e, file=sys.stderr)
        return EXIT_FAILED
