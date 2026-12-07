#!/usr/bin/env python3
"""flash_app.py PORT APP.bin --backup OUT.bin --yes-flash : writes ONLY the app at 0x10000, after many checks."""
import argparse
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hw_common as C
import hw_espimage as espimage
from hw_esptool_wrapper import EspTool, EspToolError

RESTORE_HELP = """
HOW TO GET BACK
  * Enter safe mode (see tools/hw/README.md and docs/contracts/safemode/README.md) to recover from a bad app
    without reflashing, or
  * put the keyboard in download mode again and run:
        tools/hw/restore-stock.sh PORT %s --yes-flash
"""


def check_image(path):
    try:
        data = open(path, "rb").read()
    except OSError as e:
        raise C.Refused("cannot read image: %s" % e)
    try:
        img = espimage.parse_app_image(data)
    except espimage.ImageError as e:
        raise C.Refused("image invalid: %s" % e)
    if img.chip_id != C.CHIP_ID:
        raise C.Refused("image is for chip id 0x%x, not ESP32-P4 (0x12)" % img.chip_id)
    if len(data) > C.APP_MAX:
        raise C.Refused("image is %d bytes; the factory slot holds at most 0x%x" % (len(data), C.APP_MAX))
    if img.flash_size != C.FLASH_SIZE:
        raise C.Refused("image header says flash size %s, expected 8 MB (the real flash is 8 MB; a 16 MB header "
                        "would break the stock bootloader's checks)" % (
                            "%d MB" % (img.flash_size >> 20) if img.flash_size else "unknown"))
    return data, img


def main(argv=None, tool_factory=None):
    ap = argparse.ArgumentParser(description="Write the application image at 0x10000 and nothing else.")
    ap.add_argument("port")
    ap.add_argument("app")
    ap.add_argument("--backup", required=True, help="verified backup .bin from backup.sh (needs .bin.json too)")
    ap.add_argument("--yes-flash", action="store_true", help="required: confirms you want to write the device")
    ap.add_argument("--expect-sha256", metavar="PREFIX", help="refuse unless the image's SHA-256 starts with this "
                    "(at least 8 hex digits, as printed by preflight.sh)")
    a = ap.parse_args(argv)
    if not a.yes_flash:
        raise C.Refused("--yes-flash not given")
    data, img = check_image(a.app)
    if a.expect_sha256 is not None:
        want = a.expect_sha256.strip().lower()
        if len(want) < 8 or any(c not in "0123456789abcdef" for c in want):
            raise C.Refused("--expect-sha256 needs at least 8 hex digits")
        if not C.sha256(data).startswith(want):
            raise C.Refused("image SHA-256 %s does not start with %s: not the image preflight checked" % (
                C.sha256(data), want))
    backup, meta, parts = C.load_backup(a.backup)
    slot = [p for p in parts if p.offset == C.APP_OFFSET and p.ptype == 0]
    if not slot:
        raise C.Refused("backup's partition table has no app partition at 0x10000")
    if len(data) > slot[0].size:
        raise C.Refused("image (%d bytes) is larger than the partition %r (%d bytes)" % (
            len(data), slot[0].label, slot[0].size))
    d = img.desc
    bid = espimage.build_id(d)
    print("image: %s %s (IDF %s) %d bytes, sha256 %s%s" % (
        d.project_name if d else "?", d.version if d else "?", d.idf_ver if d else "?", len(data), C.sha256(data),
        ", build id %s" % bid if bid else ""))
    tool = (tool_factory or EspTool)(a.port, allowed_writes=[(C.APP_OFFSET, C.APP_OFFSET + C.APP_MAX)])
    ident, _sec = C.check_device(tool, meta)
    if img.min_rev_full > ident.revision:
        raise C.Refused("image requires chip revision >= %s but the device is %s" % (
            C.revision_str(img.min_rev_full), C.revision_str(ident.revision)))
    C.check_boot_region_unchanged(tool, backup)
    print("\nWRITING %d bytes at 0x%x (app only). Do not unplug the keyboard." % (len(data), C.APP_OFFSET))
    try:
        tool.write_flash(C.APP_OFFSET, data)
        back = tool.read_flash(C.APP_OFFSET, len(data))
    except C.GUARDS:
        raise
    except (Exception, KeyboardInterrupt) as e:  # noqa: BLE001 - any failure here may leave the app region half written
        print("\nWRITE INTERRUPTED: %s\nThe app region at 0x10000 may be partly written; the keyboard may not boot "
              "normally. The bootloader and partition table were not touched, so download mode still works.\n"
              "Re-run this command, or restore with restore-stock.sh." % e, file=sys.stderr)
        print(RESTORE_HELP % a.backup, file=sys.stderr)
        return C.EXIT_INTERRUPTED
    if back != data:
        print("\nVERIFY FAILED: read-back differs from the image written." + RESTORE_HELP % a.backup, file=sys.stderr)
        return C.EXIT_FAILED
    C.check_boot_region_unchanged(tool, backup)
    print("\nOK: app written and verified by read-back (sha256 %s)." % C.sha256(back))
    print("Now reset or replug the keyboard.")
    print(RESTORE_HELP % a.backup)
    return 0


if __name__ == "__main__":
    sys.exit(C.run_cli(main, sys.argv[1:]))
