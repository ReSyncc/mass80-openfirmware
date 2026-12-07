#!/usr/bin/env python3
"""info.py PORT : read-only summary of the connected board."""
import argparse
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hw_common as C
import hw_espimage as espimage
from hw_esptool_wrapper import EspTool


def main(argv=None, tool_factory=None):
    ap = argparse.ArgumentParser(description="Read-only device summary.")
    ap.add_argument("port")
    a = ap.parse_args(argv)
    tool = (tool_factory or EspTool)(a.port, allowed_writes=())
    print("USB port:        %s" % tool.describe_port())
    ident, sec = tool.identify(), tool.security()
    print("chip:            %s %s (MAC %s)" % (ident.chip, C.revision_str(ident.revision), ident.mac))
    print("flash:           %d MB, id %s" % (ident.flash_size >> 20, ident.flash_id))
    print("secure boot:     %s" % ("ENABLED" if sec.secure_boot else "disabled"))
    print("flash encryption:%s" % (" ENABLED" if sec.flash_encryption else " disabled"))
    try:
        parts = espimage.parse_partition_table(tool.read_flash(C.PT_OFFSET, 0xC00))
        for p in parts:
            print("  partition %-10s type %d/%d  0x%06x + 0x%06x" % (p.label, p.ptype, p.subtype, p.offset, p.size))
    except espimage.ImageError as e:
        print("partition table: unreadable (%s)" % e)
    hdr = tool.read_flash(C.APP_OFFSET, 24 + 8 + 256)
    try:
        d = espimage.parse_app_desc(hdr[32:])
        bid = espimage.build_id(d)
        print("installed app:   %s" % (
            "%s %s, IDF %s, built %s %s%s" % (d.project_name, d.version, d.idf_ver, d.date, d.time,
                                              ", build id %s" % bid if bid else "") if d
            else "no app descriptor at 0x10000 (blank or not an ESP app)"))
    except Exception as e:  # noqa: BLE001
        print("installed app:   unreadable (%s)" % e)
    return 0


if __name__ == "__main__":
    sys.exit(C.run_cli(main, sys.argv[1:]))
