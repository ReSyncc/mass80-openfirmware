#!/usr/bin/env python3
"""backup.py PORT OUT.bin : read-only full-flash backup, read twice and compared. Never writes to the device."""
import argparse
import datetime
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hw_common as C
from hw_esptool_wrapper import EspTool, EspToolError


def main(argv=None, tool_factory=None):
    ap = argparse.ArgumentParser(description="Read-only backup of the whole 8 MB flash.")
    ap.add_argument("port")
    ap.add_argument("out")
    a = ap.parse_args(argv)
    out, jp = a.out, C.meta_path(a.out)
    for p in (out, jp, out + ".partial"):
        if os.path.exists(p):
            raise C.Refused("%s already exists; will not overwrite (move it away first)" % p)
    tool = (tool_factory or EspTool)(a.port, allowed_writes=())    # no write region at all
    ident = tool.identify()
    sec = tool.security()
    print("device: %s %s MAC %s flash %d MB id %s; secure boot %s, flash encryption %s" % (
        ident.chip, C.revision_str(ident.revision), ident.mac, ident.flash_size >> 20, ident.flash_id,
        sec.secure_boot, sec.flash_encryption))
    if ident.chip != C.CHIP:
        raise C.Refused("device is %r, not %s" % (ident.chip, C.CHIP))
    if ident.flash_size != C.FLASH_SIZE:
        raise C.Refused("flash is %d bytes, expected 8 MB" % ident.flash_size)
    print("reading full flash, pass 1/2 ...")
    r1 = tool.read_flash(0, ident.flash_size)
    print("reading full flash, pass 2/2 ...")
    r2 = tool.read_flash(0, ident.flash_size)
    h1, h2 = C.sha256(r1), C.sha256(r2)
    print("sha256 pass 1: %s\nsha256 pass 2: %s" % (h1, h2))
    if len(r1) != ident.flash_size or r1 != r2:
        raise C.Refused("the two reads differ (or are short); the link is unreliable. No backup written.")
    meta = C.identity_meta(ident, sec)
    meta.update(sha256=h1, size=len(r1), date=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                esptool_version=tool.version(), schema=1)
    tmp = out + ".partial"
    with open(tmp, "xb") as f:
        f.write(r1)
    try:
        os.link(tmp, out)                       # fails if OUT appeared meanwhile: never overwrite
    finally:
        os.unlink(tmp)
    with open(jp, "x") as f:
        json.dump(meta, f, indent=2, sort_keys=True)
        f.write("\n")
    print("\nbackup written: %s\nmetadata:       %s\nKeep both files somewhere safe." % (out, jp))
    return 0


if __name__ == "__main__":
    sys.exit(C.run_cli(main, sys.argv[1:]))
