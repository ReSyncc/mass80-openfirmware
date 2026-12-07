#!/usr/bin/env python3
"""restore_stock.py PORT BACKUP.bin --yes-flash : write a verified full backup back (bootloader, partition table,
every partition), verifying each region by read-back. Never writes outside those regions; never erases/eFuses.

Each region is read from the device and compared with the backup first; a region that already matches is not
rewritten ("already identical, not rewritten"). So after a failed app write only the app slot (and whatever else
really differs) is written: the bootloader and partition table, which flash-app.sh never touches and checks against
the backup, are rewritten only if they really differ."""
import argparse
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hw_common as C
from hw_esptool_wrapper import EspTool


def plan(parts):
    """Regions to write: [(offset, size, label)]."""
    regs = [(C.BOOT_OFFSET, C.PT_OFFSET - C.BOOT_OFFSET, "bootloader"),
            (C.PT_OFFSET, C.PT_END - C.PT_OFFSET, "partition-table")]
    regs += [(p.offset, p.size, p.label) for p in parts]
    return regs


def main(argv=None, tool_factory=None):
    ap = argparse.ArgumentParser(description="Restore a verified backup (bootloader, table, all partitions).")
    ap.add_argument("port")
    ap.add_argument("backup")
    ap.add_argument("--yes-flash", action="store_true")
    a = ap.parse_args(argv)
    if not a.yes_flash:
        raise C.Refused("--yes-flash not given")
    data, meta, parts = C.load_backup(a.backup)
    regions = plan(parts)
    tool = (tool_factory or EspTool)(a.port, allowed_writes=[(o, o + n) for o, n, _ in regions])
    C.check_device(tool, meta)
    print("Comparing each region with the backup (reads only)...")
    todo = []
    for off, n, label in regions:                 # a read failure here is FAILED: nothing has been written
        same = tool.read_flash(off, n) == data[off:off + n]
        print("-- %s: 0x%x + 0x%x: %s" % (label, off, n, "already identical, not rewritten" if same else "differs"))
        if not same:
            todo.append((off, n, label))
    if not todo:
        print("\nEvery region already matches the backup: nothing to write.")
        print("\nOK: all regions restored and verified by read-back (0 rewritten, %d already identical). Reset or "
              "replug the keyboard." % len(regions))
        return 0
    print("\nRESTORING %d of %d regions from %s (sha256 %s). Do not unplug the keyboard." % (
        len(todo), len(regions), a.backup, meta["sha256"]))
    done = []
    try:
        for off, n, label in todo:
            print("-- %s: 0x%x + 0x%x" % (label, off, n))
            tool.write_flash(off, data[off:off + n])
            done.append(label)
        for off, n, label in todo:
            if tool.read_flash(off, n) != data[off:off + n]:
                print("\nVERIFY FAILED in region %s (0x%x). Run this command again." % (label, off), file=sys.stderr)
                return C.EXIT_FAILED
    except C.GUARDS:
        raise
    except (Exception, KeyboardInterrupt) as e:  # noqa: BLE001
        print("\nRESTORE INTERRUPTED: %s\nRegions completed: %s\nThe flash is in a mixed state and the keyboard may "
              "not boot. Download mode through the USB-Serial-JTAG port still works if the bootloader region was "
              "not the one interrupted; re-run this same command until it succeeds." % (e, ", ".join(done) or "none"),
              file=sys.stderr)
        return C.EXIT_INTERRUPTED
    print("\nOK: all regions restored and verified by read-back (%d rewritten, %d already identical). Reset or replug "
          "the keyboard." % (len(todo), len(regions) - len(todo)))
    return 0


if __name__ == "__main__":
    sys.exit(C.run_cli(main, sys.argv[1:]))
