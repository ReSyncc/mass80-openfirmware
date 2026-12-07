#!/usr/bin/env python3
"""preflight.py [BUILD_DIR | IMAGE] : read-only check of a built m80fw `hw` image and its build directory before
flashing (docs/FIRST-FLASH.md section 1). Never touches a device; reads files only.

Checks: a valid ESP app image for chip id 0x12 that fits the factory slot, header 8 MB / 40 MHz / DIO, chip
revision v1.3 allowed, project m80fw; the image belongs to this build directory (the ELF SHA-256 embedded in the
image equals the build's m80fw.elf); built from the `hw` profile and NOT the crash-injection `test` profile; the
sdkconfig facts from docs/contracts/hw-align (40 MHz, no Montserrat font, CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE
off) and the safe-mode watchdog/console obligations; no source file newer than the image. Prints the image SHA-256 and
the build id the firmware will report when it runs (control HELLO / INFO "build", its first start-up line): the first
16 hex digits of the ELF SHA-256 in the image's app descriptor, then the profile.

The build records neither the git commit nor whether the tree was dirty (the app descriptor holds the fixed
PROJECT_VER and project_description.json's "git_revision" is the ESP-IDF version). preflight.sh passes the
checkout's current HEAD / dirty state in M80_GIT_HEAD / M80_GIT_DIRTY; they describe the checkout now, not the build.

--manifest (docs/contracts/fw-update/ipc.md section 4): on PREFLIGHT: OK TO FLASH only, write the image's manifest
`<image>.json` beside the image (or to --manifest-out PATH), atomically. It carries what preflight established from
the build directory (the hw profile, the build id) so the image can be accepted later without it: by the desktop
app's service (fw-update) and by scripts/update.sh from the release store (releases/firmware/<version>/).
"""
import argparse
import datetime
import hashlib
import json
import os
import re
import struct
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hw_common as C
import hw_espimage as espimage
from hw_report import NOTE, OK, STOP, UNKNOWN, WARN, Verdict, render

IMAGE_NAME = "m80fw.bin"
ELF_NAME = "m80fw.elf"
PROJECT = "m80fw"
TEST_HOOK_MARK = b"debug hook: "            # safemode_esp.c, compiled only with CONFIG_M80_SAFEMODE_DEBUG
TEST_HOOK_SYMBOLS = ("safemode_debug_point", "safemode_dbg")
UNIT_REV = 103                              # ESP32-P4 v1.3 (re/FINDINGS.md section 9)

# (key, wanted value, why) -- wanted None = must be absent / "is not set"
SDKCONFIG_FACTS = [
    ("CONFIG_IDF_TARGET", '"esp32p4"', "chip"),
    ("CONFIG_ESPTOOLPY_FLASHSIZE", '"8MB"', "the unit's flash is 8 MB"),
    ("CONFIG_ESPTOOLPY_FLASHFREQ", '"40m"', "hw profile flash frequency (hw-align B7)"),
    ("CONFIG_ESPTOOLPY_FLASHMODE", '"dio"', "the vendor images and bootloader are DIO"),
    ("CONFIG_M80_LINK_TRANSPORT_USB_CDC", "y", "hw profile: host link on USB CDC"),
    ("CONFIG_M80_BOARD_USB_PHY0", "y", "hw profile: connector on FSLS PHY 0"),
    ("CONFIG_USJ_ENABLE_USB_SERIAL_JTAG", "y", "keeps the USB-Serial-JTAG (way back to download mode)"),
    ("CONFIG_ESP_CONSOLE_SECONDARY_USB_SERIAL_JTAG", "y", "start-up log on the USB console (bootlog)"),
    ("CONFIG_ESP_TASK_WDT_PANIC", "y", "safe mode: a hang becomes a counted reset"),
    ("CONFIG_ESP_INT_WDT", "y", "safe mode: interrupt watchdog"),
    ("CONFIG_M80_SAFEMODE_DEBUG", None, "crash-injection hooks (test profile) must be off"),
    ("CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE", None, "the unit's bootloader arms a 9 s RTC watchdog (row 15)"),
]
MONTSERRAT_RE = re.compile(r"^(CONFIG_LV_FONT_(?:DEFAULT_)?MONTSERRAT_\w+)=y$", re.M)
SOURCE_DIRS = ("firmware", os.path.join("ref", "components"))
# The protocol major m80fw's HELLO answers with (ipc.md section 4 "proto"): the literal in the HELLO writer.
HELLO_SOURCE = os.path.join("firmware", "components", "services", "hello_codec.c")
HELLO_PROTO_RE = re.compile(r'm80_cbor_kv_uint\(\s*w\s*,\s*"proto"\s*,\s*(\d+)\s*\)')
MANIFEST_V = 1
MADE_BY = "tools/hw/preflight.sh"


# ---- inputs -----------------------------------------------------------------------------------------------------

def read_sdkconfig(path):
    """{KEY: value} for set options; options written '# KEY is not set' are absent."""
    vals = {}
    for line in open(path, encoding="utf-8", errors="replace"):
        line = line.strip()
        if line.startswith("CONFIG_") and "=" in line:
            k, v = line.split("=", 1)
            vals[k] = v
    return vals


def elf_defined_symbols(data, prefixes):
    """Names of defined symbols (st_shndx != SHN_UNDEF) in a 32-bit little-endian ELF that start with one of
    `prefixes`. Raises ValueError if the file is not such an ELF or has no symbol table."""
    if data[:4] != b"\x7fELF" or data[4] != 1 or data[5] != 1:
        raise ValueError("not a 32-bit little-endian ELF")
    shoff, = struct.unpack_from("<I", data, 0x20)
    shentsize, shnum, _shstrndx = struct.unpack_from("<HHH", data, 0x2E)
    if shentsize < 40 or shoff + shnum * shentsize > len(data):
        raise ValueError("ELF section table out of range")
    secs = [struct.unpack_from("<IIIIIIIIII", data, shoff + i * shentsize) for i in range(shnum)]
    found = set()
    have_symtab = False
    for s in secs:
        if s[1] != 2:                        # SHT_SYMTAB
            continue
        have_symtab = True
        off, size, link, entsize = s[4], s[5], s[6], s[9] or 16
        if link >= len(secs):
            raise ValueError("ELF symbol table links to a missing string table")
        stroff, strsize = secs[link][4], secs[link][5]
        strtab = data[stroff:stroff + strsize]
        for e in range(off, off + size - entsize + 1, entsize):
            st_name, _val, _sz, _info, _other, shndx = struct.unpack_from("<IIIBBH", data, e)
            if shndx == 0:
                continue
            end = strtab.find(b"\0", st_name)
            name = strtab[st_name:end if end >= 0 else None].decode("utf-8", "replace")
            if name.startswith(prefixes):
                found.add(name)
    if not have_symtab:
        raise ValueError("ELF has no symbol table")
    return found


def newest_sources(repo, newer_than, limit=3):
    """Source files under firmware/ and ref/components (build directories and generated sdkconfigs skipped) whose
    mtime is later than `newer_than`. Returns (count, [paths])."""
    hits = []
    for top in SOURCE_DIRS:
        root = os.path.join(repo, top)
        for d, dirs, files in os.walk(root):
            dirs[:] = [x for x in dirs if not x.startswith(("build", ".", "managed_components", "__pycache__"))]
            for f in files:
                if f in ("sdkconfig", "sdkconfig.old") or f.endswith(".pyc"):
                    continue
                p = os.path.join(d, f)
                try:
                    if os.path.getmtime(p) > newer_than + 1:
                        hits.append(p)
                except OSError:
                    pass
    hits.sort()
    return len(hits), [os.path.relpath(p, repo) for p in hits[:limit]]


# ---- checks -----------------------------------------------------------------------------------------------------

def prof_ok_seen(vs):
    """The "build profile" verdict said hw."""
    return any(v.name == "build profile" and v.level == OK for v in vs)


def image_verdicts(data, label, slot=C.APP_MAX, slot_src="default 0x%x" % C.APP_MAX, slot_verdicts=()):
    """The checks that need only the image's bytes: a valid ESP app image for chip id 0x12 that fits `slot`, header
    8 MB / 40 MHz / DIO, chip revision range including the unit's v1.3, an app descriptor of project m80fw. Returns
    (verdicts, AppImage or None when the bytes do not parse). `slot_verdicts` (a build's partition-table findings)
    go between "chip id" and "fits the factory slot". Used by check() and by the release store (hw_store.accept)."""
    vs = []
    add = vs.append
    try:
        img = espimage.parse_app_image(data)
    except espimage.ImageError as e:
        add(Verdict(STOP, "image format", label, "Not a valid ESP app image: %s." % e,
                    "Rebuild with firmware/build.sh hw."))
        return vs, None
    add(Verdict(OK, "image format", "%s, %d bytes, %d segments" % (label, len(data), img.segments),
                "Valid ESP app image (magic, checksum, appended SHA-256, no trailing bytes)."))
    add(Verdict(OK if img.chip_id == C.CHIP_ID else STOP, "chip id", "0x%02x" % img.chip_id,
                "ESP32-P4." if img.chip_id == C.CHIP_ID else "Not an ESP32-P4 image."))
    vs.extend(slot_verdicts)
    slot = min(slot, C.APP_MAX)
    fits = len(data) <= slot
    add(Verdict(OK if fits else STOP, "fits the factory slot", "%d of %d bytes (%d %%; %s)" % (
        len(data), slot, len(data) * 100 // slot, slot_src),
        "" if fits else "Too large for the app slot at 0x10000."))
    add(Verdict(OK if img.flash_size == C.FLASH_SIZE else STOP, "header flash size",
                "%d MB" % (img.flash_size >> 20) if img.flash_size else "unknown",
                "" if img.flash_size == C.FLASH_SIZE else "Must be 8 MB, the unit's flash."))
    add(Verdict(OK if img.flash_freq_mhz == 40 else STOP, "header flash frequency",
                "%s MHz" % (img.flash_freq_mhz or "unknown"),
                "40 MHz, as the unit's running firmware uses." if img.flash_freq_mhz == 40 else
                "Must be 40 MHz for the hw profile (hw-align B7)."))
    add(Verdict(OK if img.flash_mode == "dio" else STOP, "header flash mode", img.flash_mode or "unknown",
                "" if img.flash_mode == "dio" else "Must be DIO like the vendor images and bootloader."))
    rev_ok = img.min_rev_full <= UNIT_REV <= img.max_rev_full
    add(Verdict(OK if rev_ok else STOP, "chip revision range", "%s .. %s" % (
        C.revision_str(img.min_rev_full), C.revision_str(img.max_rev_full)),
        "Includes the unit's v1.3." if rev_ok else "Does not include the unit's v1.3."))
    d = img.desc
    if d is None:
        add(Verdict(STOP, "app descriptor", "missing", "Not an ESP-IDF application."))
    else:
        add(Verdict(OK if d.project_name == PROJECT else STOP, "project / version", "%s %s" % (
            d.project_name, d.version), "" if d.project_name == PROJECT else "Not m80fw."))
        add(Verdict(NOTE, "built", "%s %s UTC, ESP-IDF %s" % (d.date, d.time, d.idf_ver),
                    "The version is set per release (PROJECT_VER in firmware/CMakeLists.txt, tagged fw-<version>); "
                    "two builds of version %s differ only by their SHA-256 and build id, below." % d.version))
    return vs, img


def check(target, repo, env=os.environ, info=None, checkout=True):
    """Returns (verdicts, image_sha256 or None, test_build_detected). info (a dict), if given, receives "build": the
    build string the image will report ("<16 hex>-<profile>"), when known, and "image" (the parsed AppImage) and
    "size". checkout=False leaves out the two checks that tie the build to the checkout it is in ("checkout now",
    "sources newer than the image"): for importing a build directory whose checkout has moved on (hw_release
    --import-build-dir), which states the build's source another way."""
    vs = []
    add = vs.append
    target = os.path.abspath(target)
    if os.path.isdir(target):
        bdir, img_path = target, os.path.join(target, IMAGE_NAME)
    else:
        bdir, img_path = os.path.dirname(target), target
    name = os.path.basename(os.path.normpath(bdir))

    # -- the image itself
    try:
        data = open(img_path, "rb").read()
    except OSError as e:
        add(Verdict(STOP, "image", img_path, "Cannot read it (%s)." % e.strerror,
                    "Build it first: firmware/build.sh hw"))
        return vs, None, False
    sha = C.sha256(data)
    slot, slot_src, slot_vs = C.APP_MAX, "default 0x%x" % C.APP_MAX, []
    pt = os.path.join(bdir, "partition_table", "partition-table.bin")
    if os.path.isfile(pt):
        try:
            parts = espimage.parse_partition_table(open(pt, "rb").read())
            fac = [p for p in parts if p.offset == C.APP_OFFSET and p.ptype == 0]
            if fac:
                slot, slot_src = fac[0].size, "the build's partition table, %r" % fac[0].label
            else:
                slot_vs.append(Verdict(STOP, "factory slot", "-", "The build's partition table has no app at 0x10000."))
        except espimage.ImageError as e:
            slot_vs.append(Verdict(STOP, "factory slot", "-", "The build's partition table is unreadable (%s)." % e))
    ivs, img = image_verdicts(data, os.path.relpath(img_path, repo), slot, slot_src, slot_vs)
    vs.extend(ivs)
    if img is None:
        return vs, sha, False
    if info is not None:
        info["image"], info["size"] = img, len(data)
    d = img.desc

    # -- test (crash-injection) build: refuse loudly, from every independent sign
    test_signs = []
    if TEST_HOOK_MARK in data:
        test_signs.append("the image contains the crash-injection hook's log text")
    if name == "build-test":
        test_signs.append("the build directory is build-test")

    # -- the build directory
    elf_path = os.path.join(bdir, ELF_NAME)
    elf = None
    try:
        elf = open(elf_path, "rb").read()
    except OSError:
        add(Verdict(STOP, "matching ELF", "missing %s" % os.path.relpath(elf_path, repo),
                    "Cannot tie this image to a build configuration.", "Point preflight at the build directory "
                    "that made the image (firmware/build-hw)."))
    if elf is not None and d is not None:
        same = hashlib.sha256(elf).hexdigest() == d.elf_sha256
        add(Verdict(OK if same else STOP, "image belongs to this build", "ELF SHA-256 %s..." % d.elf_sha256[:16],
                    "The image was made from this directory's m80fw.elf." if same else
                    "The image was NOT made from this directory's m80fw.elf.",
                    "" if same else "Rebuild (firmware/build.sh hw) and run preflight again."))
    if elf is not None:
        try:
            syms = elf_defined_symbols(elf, ("lv_font_montserrat",) + TEST_HOOK_SYMBOLS)
            mont = sorted(s for s in syms if s.startswith("lv_font_montserrat"))
            hooks = sorted(s for s in syms if s in TEST_HOOK_SYMBOLS)
            add(Verdict(OK if not mont else STOP, "no Montserrat font in the binary",
                        "none" if not mont else ", ".join(mont)))
            if hooks:
                test_signs.append("the ELF defines %s" % ", ".join(hooks))
        except ValueError as e:
            add(Verdict(STOP, "ELF symbols", str(e), "Cannot check the font / test hooks."))

    cfg_path = os.path.join(bdir, "sdkconfig")
    cfg = None
    if not os.path.isfile(cfg_path):
        add(Verdict(STOP, "sdkconfig", "missing in %s" % os.path.relpath(bdir, repo),
                    "Not the hw build directory (the emulator build keeps its sdkconfig in firmware/).",
                    "Use firmware/build-hw (firmware/build.sh hw)."))
    else:
        cfg = read_sdkconfig(cfg_path)
        if os.path.getmtime(cfg_path) > os.path.getmtime(img_path) + 1:
            add(Verdict(STOP, "sdkconfig age", "newer than the image",
                        "The configuration changed after the image was built.", "Rebuild: firmware/build.sh hw"))
        for key, want, why in SDKCONFIG_FACTS:
            have = cfg.get(key)
            good = have is None if want is None else have == want
            if key == "CONFIG_M80_SAFEMODE_DEBUG" and have == "y":
                test_signs.append("sdkconfig sets CONFIG_M80_SAFEMODE_DEBUG")
            add(Verdict(OK if good else STOP, key, have if have is not None else "not set",
                        "" if good else "Expected %s: %s." % ("not set" if want is None else want, why)))
        mont = MONTSERRAT_RE.findall(open(cfg_path, encoding="utf-8", errors="replace").read())
        add(Verdict(OK if not mont else STOP, "sdkconfig Montserrat fonts", "none" if not mont else ", ".join(mont)))

    desc_path = os.path.join(bdir, "project_description.json")
    try:
        pd = json.load(open(desc_path))
        defaults = [os.path.basename(x) for x in str(pd.get("config_defaults", "")).split(";") if x]
        if "sdkconfig.test" in defaults:
            test_signs.append("project_description.json lists sdkconfig.test")
        prof_ok = "sdkconfig.hw" in defaults and "sdkconfig.test" not in defaults
        add(Verdict(OK if prof_ok else STOP, "build profile", " + ".join(defaults) or "-",
                    "The hw profile." if prof_ok else "Not the hw profile (firmware/build.sh hw)."))
        if d is not None and pd.get("project_version") not in (None, d.version):
            add(Verdict(STOP, "project version", "%s vs image %s" % (pd.get("project_version"), d.version),
                        "project_description.json does not match the image."))
    except (OSError, ValueError) as e:
        add(Verdict(STOP, "build profile", "project_description.json unreadable (%s)" % e,
                    "Cannot confirm the hw profile."))

    if d is not None:
        bid = espimage.build_id(d)
        profile = "test" if test_signs else "hw" if prof_ok_seen(vs) else "?"
        if bid is None:
            add(Verdict(UNKNOWN, "build id", "none", "The image's app descriptor carries no ELF SHA-256."))
        else:
            build = "%s-%s" % (bid, profile)
            if info is not None:
                info["build"] = build
            add(Verdict(OK if profile == "hw" else STOP, "build id", build,
                        "What this image reports when it runs: its first start-up line and the link's HELLO / INFO "
                        "'build'. firstboot-check compares the keyboard's with it." if profile == "hw" else
                        "Not the hw profile."))

    if test_signs:
        vs.insert(0, Verdict(STOP, "!!! CRASH-INJECTION TEST BUILD !!!", "firmware/build.sh test",
                             "NEVER FLASH THIS IMAGE: its hooks crash or hang the keyboard on request.",
                             "Build the hardware image: firmware/build.sh hw, then check firmware/build-hw.",
                             lines=test_signs))

    # -- provenance: what the build does not record, and what the checkout looks like now
    add(Verdict(NOTE, "git commit of the build", "not recorded by the build",
                "Neither the image nor the build directory records the commit or a dirty tree."))
    if not checkout:
        return vs, sha, bool(test_signs)
    head, dirty = env.get("M80_GIT_HEAD", ""), env.get("M80_GIT_DIRTY", "")
    if head:
        nd = int(dirty) if dirty.isdigit() else -1
        add(Verdict(OK if nd == 0 else STOP if nd > 0 else UNKNOWN, "checkout now", "%s, %s" % (
            head[:12], "clean under firmware/ and ref/components" if nd == 0 else
            "%d modified file(s) under firmware/ or ref/components" % nd if nd > 0 else "dirty state unknown"),
            "Describes the checkout now, not the build.",
            "" if nd == 0 else "Commit or discard the changes, rebuild, and run preflight again."))
    else:
        add(Verdict(UNKNOWN, "checkout now", "git not available", "Cannot describe the checkout."))
    n, paths = newest_sources(repo, os.path.getmtime(img_path))
    add(Verdict(OK if n == 0 else STOP, "sources newer than the image", str(n),
                "Nothing under firmware/ or ref/components changed after the build." if n == 0 else
                "Files changed after the image was built.", "" if n == 0 else "Rebuild: firmware/build.sh hw",
                lines=paths))
    return vs, sha, bool(test_signs)


# ---- the image manifest (docs/contracts/fw-update/ipc.md section 4) ----------------------------------------------

def hello_proto(text):
    """The protocol major in m80fw's HELLO writer source (hello_codec.c), or None if it is not found exactly once."""
    found = set(HELLO_PROTO_RE.findall(text or ""))
    return int(found.pop()) if len(found) == 1 else None


def repo_proto(repo):
    """hello_proto() of the checkout's firmware source, or None when the file is missing or the literal not found."""
    try:
        return hello_proto(open(os.path.join(repo, HELLO_SOURCE), encoding="utf-8", errors="replace").read())
    except OSError:
        return None


def manifest_for(info, sha, proto, made_by=MADE_BY, extra=None):
    """The manifest of an image that passed check() (info filled by it), as ipc.md section 4 orders its keys. Callers
    write none when `proto` is None (ipc.md section 4: "when preflight cannot find it, it writes no manifest"); the
    key is then left out here, which a reader refuses (manifest_mismatch naming proto). `extra` keys (e.g. the release
    store's "source") are appended; readers ignore keys they do not know."""
    img, d = info["image"], info["image"].desc
    m = {"v": MANIFEST_V, "project": d.project_name, "version": d.version, "build": info["build"], "sha256": sha,
         "size": info["size"], "chip_id": img.chip_id, "rev_min": img.min_rev_full, "rev_max": img.max_rev_full,
         "flash": {"size_mb": img.flash_size >> 20, "mode": img.flash_mode, "freq_mhz": img.flash_freq_mhz}}
    if proto is not None:
        m["proto"] = proto
    m.update({"idf": d.idf_ver, "built": "%s %s" % (d.date, d.time), "made_by": made_by})
    m.update(extra or {})
    return m


def write_json_atomic(path, obj):
    """Temporary file in the same directory, fsync, rename over `path`, fsync of the directory (ipc.md section 4)."""
    path = os.path.abspath(path)
    d = os.path.dirname(path)
    fd, tmp = tempfile.mkstemp(prefix="." + os.path.basename(path) + ".", suffix=".tmp", dir=d)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            f.write(json.dumps(obj, indent=1) + "\n")
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, path)
    except BaseException:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise
    try:
        dfd = os.open(d, os.O_RDONLY)
        try:
            os.fsync(dfd)
        finally:
            os.close(dfd)
    except OSError:
        pass
    return path


def main(argv=None, out=print, env=None):
    here = os.path.dirname(os.path.abspath(__file__))
    ap = argparse.ArgumentParser(description="Read-only check of a built hw image before flashing.")
    ap.add_argument("target", nargs="?", default=None, help="build directory (default firmware/build-hw) or image")
    ap.add_argument("--repo", default=os.path.normpath(os.path.join(here, "..", "..")))
    ap.add_argument("--manifest", action="store_true", help="on OK TO FLASH, write the image's manifest <image>.json "
                    "beside the image (docs/contracts/fw-update/ipc.md section 4)")
    ap.add_argument("--manifest-out", metavar="PATH", help="write the manifest to PATH instead (implies --manifest)")
    a = ap.parse_args(argv)
    repo = os.path.abspath(a.repo)
    target = a.target or os.path.join(repo, "firmware", "build-hw")
    info = {}
    vs, sha, _test = check(target, repo, os.environ if env is None else env, info)
    lv = render("preflight: %s" % target, vs, out)
    if sha:
        out("")
        out("image SHA-256: %s" % sha)
        out("short form:    %s...%s" % (sha[:8], sha[-8:]))
    if info.get("build"):
        out("build id:      %s" % info["build"])
    out("")
    want_manifest = a.manifest or a.manifest_out is not None
    if lv == STOP:
        out("PREFLIGHT: DO NOT FLASH THIS IMAGE.")
        if want_manifest:
            out("No manifest written.")
        return C.EXIT_REFUSED
    out("PREFLIGHT: OK TO FLASH (checked %s)." % datetime.datetime.now().strftime("%Y-%m-%d %H:%M"))
    out("flash-app.sh must print the same SHA-256 for the image.")
    if want_manifest:
        t = os.path.abspath(target)
        img_path = os.path.join(t, IMAGE_NAME) if os.path.isdir(t) else t
        proto = repo_proto(repo)
        if not info.get("build"):
            out("MANIFEST NOT WRITTEN: the image reports no build id.")
            return C.EXIT_FAILED
        if proto is None:                    # ipc.md section 4: without the protocol, no manifest
            out("MANIFEST NOT WRITTEN: the HELLO protocol version was not found in %s (exactly one "
                "m80_cbor_kv_uint(w, \"proto\", N) is expected)." % HELLO_SOURCE)
            return C.EXIT_FAILED
        try:
            path = write_json_atomic(a.manifest_out or img_path + ".json", manifest_for(info, sha, proto))
        except OSError as e:
            out("MANIFEST NOT WRITTEN: %s" % e)
            return C.EXIT_FAILED
        out("manifest:      %s" % path)
    return 0


if __name__ == "__main__":
    sys.exit(main())
