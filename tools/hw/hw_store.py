"""The firmware release store (releases/firmware/<version>/m80fw.bin + m80fw.bin.json) and how an image from it is
accepted without its build directory: by its manifest (docs/contracts/fw-update/ipc.md section 4, written by
tools/hw/preflight.sh --manifest through scripts/release-firmware.sh), plus every check of preflight that needs only
the image's bytes (hw_preflight.image_verdicts, the same code).

Pure file reading: nothing here opens a port or starts a process. Used by scripts/update.sh (hw_store_update.py) and
scripts/release-firmware.sh (hw_release.py).
"""
import json
import os
import re
import stat

import hw_common as C
import hw_espimage as espimage
import hw_preflight as P
from hw_report import STOP, Verdict

STORE = os.path.join("releases", "firmware")
IMAGE = "m80fw.bin"
MANIFEST = IMAGE + ".json"
# three numbers in ASCII digits, no leading zeros (0.10.2, never 00.1.0, 0.1.01, " 0.1.0" or other scripts' digits)
VERSION_RE = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)", re.ASCII)
MANIFEST_MAX = 64 * 1024                 # a manifest is a few hundred bytes
# The protocol major the host speaks: m80d / m80ctl are built from this checkout, whose m80-proto says it.
HOST_PROTO_SOURCE = os.path.join("host", "crates", "m80-proto", "src", "lib.rs")
HOST_PROTO_RE = re.compile(r"pub const VERSION: u8 = (\d+);")
# ipc.md section 4 "Required", in its order (a manifest_mismatch names its keys in this order)
REQUIRED = ("v", "project", "version", "build", "sha256", "size", "chip_id", "rev_min", "rev_max", "flash", "proto")
FLASH_KEYS = ("size_mb", "mode", "freq_mhz")
BUILD_RE = re.compile(r"([0-9a-f]{16})-([a-z0-9]+)")
# preflight's image rows -> the contract's refusal kinds (I2-I5); "chip revision range" is the store's own (I9 against
# the unit's v1.3, as preflight checks it, since the store has no keyboard record)
ROW_KIND = {"image format": "image_invalid", "chip id": "image_chip", "fits the factory slot": "image_too_large",
            "header flash size": "image_flash_header", "header flash frequency": "image_flash_header",
            "header flash mode": "image_flash_header", "app descriptor": "image_invalid",
            "project / version": "image_project", "chip revision range": "image_revision"}
CONTRACT_KINDS = ("image_unreadable", "image_too_large", "image_invalid", "image_chip", "image_flash_header",
                  "image_project", "image_version", "image_test_build", "manifest_missing", "manifest_mismatch",
                  "image_profile", "image_proto")      # I1-I8's; the store adds image_revision, store_folder


class Refused(Exception):
    """The image may not be flashed. `kinds`: the refusals in the contract's words and order (fw-update README "Image
    acceptance rules", ipc.md "Reason kinds"), then the store's own; `fields`: the manifest keys a manifest_mismatch
    names; `what`: one plain sentence for the person; `verdicts` (hw_report.Verdict): the details, for the log."""

    def __init__(self, what, verdicts=(), kinds=(), fields=()):
        super().__init__(what)
        self.what, self.verdicts, self.kinds, self.fields = what, list(verdicts), list(kinds), list(fields)


def version_key(v):
    """'0.10.2' -> (0, 10, 2); None for anything that is not three dot-separated numbers."""
    m = VERSION_RE.fullmatch(v) if isinstance(v, str) else None
    return tuple(int(x) for x in m.groups()) if m else None


def _stat(path):
    """os.stat (a symlink resolved); a seam for the tests."""
    return os.stat(path)


def regular_file(path):
    """None if `path` (a symlink resolved) is a regular file; else why not. A FIFO or a device is never opened: opening
    a FIFO for reading would wait for a writer."""
    try:
        st = _stat(path)
    except OSError as e:
        return e.strerror or str(e)
    return None if stat.S_ISREG(st.st_mode) else "not a regular file"


def read_json(path):
    """A small regular JSON file; FileNotFoundError when it is not there, ValueError for anything else wrong."""
    why = regular_file(path)
    if why is not None:
        if not os.path.lexists(path):
            raise FileNotFoundError(path)
        raise ValueError(why)
    with open(path, encoding="utf-8") as f:
        text = f.read(MANIFEST_MAX + 1)
    if len(text) > MANIFEST_MAX:
        raise ValueError("larger than %d bytes" % MANIFEST_MAX)
    return json.loads(text)


def normalize(v):
    """What a person may type for a version: '0.2.0', 'v0.2.0', 'fw-0.2.0', 'm80fw 0.2.0'."""
    v = (v or "").strip()
    for p in ("m80fw ", "fw-", "v", "V"):
        if v.startswith(p):
            v = v[len(p):].strip()
    return v


def host_proto(repo):
    """The protocol major of the host source in `repo`, or None."""
    try:
        m = HOST_PROTO_RE.search(open(os.path.join(repo, HOST_PROTO_SOURCE), encoding="utf-8").read())
    except OSError:
        return None
    return int(m.group(1)) if m else None


class Release:
    """One version directory of the store, read but not yet accepted."""

    def __init__(self, store, name):
        self.version, self.key = name, version_key(name)
        self.dir = os.path.join(store, name)
        self.image, self.manifest_path = os.path.join(self.dir, IMAGE), os.path.join(self.dir, MANIFEST)
        self.manifest, self.problem = None, None
        try:
            self.manifest = read_json(self.manifest_path)
            if not isinstance(self.manifest, dict):
                self.manifest, self.problem = None, "its manifest is not a JSON object"
        except FileNotFoundError:
            self.problem = "no manifest"
        except (OSError, ValueError) as e:
            self.problem = "its manifest is unreadable (%s)" % e
        if self.problem is None and regular_file(self.image) is not None:
            self.problem = "no %s (%s)" % (IMAGE, regular_file(self.image))

    @property
    def build(self):
        return (self.manifest or {}).get("build")

    @property
    def sha256(self):
        return (self.manifest or {}).get("sha256")


def list_store(store):
    """The store's releases, newest first by semantic version (0.10.0 after 0.9.0). Directories whose name is not a
    version are left out. A missing store is an empty one."""
    try:
        names = os.listdir(store)
    except OSError:
        return []
    rels = [Release(store, n) for n in names if version_key(n) and os.path.isdir(os.path.join(store, n))]
    return sorted(rels, key=lambda r: r.key, reverse=True)


def find(rels, wanted):
    v = normalize(wanted)
    return next((r for r in rels if r.version == v), None)


def _int(x):
    return isinstance(x, int) and not isinstance(x, bool)


def accept(image_path, manifest_path, proto, store_version=None):
    """Accept an image by its manifest, or raise Refused. Reads the image once; returns update.sh's image record
    {"path", "sha", "short", "build", "version", "size", "manifest"}.

    The rules are the contract's I1-I8 (fw-update README "Image acceptance rules" and "How the rules are applied",
    checked against fixtures/image_cases.json), with preflight's own image checks (hw_preflight.image_verdicts, the
    same code) for I2-I5: I1 (readable, at most 0x500000 bytes) or I2 (a valid ESP app image) failing ends the check;
    otherwise each failing rule of I3 (chip id 0x12), I4 (header 8 MB / DIO / 40 MHz), I5 (descriptor of project
    m80fw, a version of three numbers, a build id), I6 (not the test build), I7 (the manifest: present, every required
    key, each equal to the image's -- one manifest_mismatch naming every key that differs --, then the hw profile) and
    I8 (its proto is the host's `proto`) adds one refusal, in that order. The store adds its own after them: the
    header's revision range includes the unit's v1.3 (preflight's check), and the folder's name is the version."""
    vs, kinds, fields, texts = [], [], [], []
    label = os.path.relpath(image_path) if not os.path.isabs(image_path) else image_path

    def add(kind, text, name, value="", meaning=""):
        if kind not in kinds:
            kinds.append(kind)
            texts.append(text)
        vs.append(Verdict(STOP, name, value, meaning))

    def done():
        raise Refused(texts[0] + ("" if len(texts) == 1 else " (and %d more problem%s: %s)" % (
            len(texts) - 1, "s" if len(texts) > 2 else "", ", ".join(kinds[1:]))), vs, kinds, fields)

    # -- I1: readable, not too large (before reading it all)
    try:
        why = regular_file(image_path)
        if why is not None:
            raise OSError(why)
        size = _stat(image_path).st_size
        if size > C.APP_MAX:
            add("image_too_large", "the image is %d bytes, more than the app slot's 0x%x" % (size, C.APP_MAX),
                "image size", str(size))
            done()
        with open(image_path, "rb") as f:
            data = f.read(C.APP_MAX + 1)        # never more, whatever the file has become since the stat
        if len(data) > C.APP_MAX:
            add("image_too_large", "the image is more than the app slot's 0x%x bytes" % C.APP_MAX, "image size",
                "> %d" % C.APP_MAX)
            done()
    except OSError as e:
        add("image_unreadable", "the image cannot be read (%s)" % (e.strerror or e), "image", label, str(e))
        done()
    sha = C.sha256(data)

    # -- I2-I5 through preflight's own image checks; I2 failing ends the check
    ivs, img = P.image_verdicts(data, label)
    vs.extend(ivs)
    if img is None:
        bad = next(v for v in ivs if v.level == STOP)
        kinds.append("image_invalid")
        texts.append("the file is not a valid firmware image (%s)" % bad.meaning.rstrip("."))
        done()
    d = img.desc
    for v in ivs:
        if v.level == STOP and v.name in ROW_KIND and ROW_KIND[v.name] != "image_revision":
            kind = ROW_KIND[v.name]
            if kind not in kinds:
                kinds.append(kind)
                texts.append({"image_chip": "the image is not for this keyboard's chip (chip id %s)" % v.value,
                              "image_flash_header": "the image's flash header is not 8 MB / DIO / 40 MHz",
                              "image_invalid": "the image has no app descriptor",
                              "image_project": "the image is not m80fw (%s)" % v.value,
                              "image_too_large": "the image is larger than the app slot"}[kind])
    bid = espimage.build_id(d)
    if d is not None and version_key(d.version) is None:
        add("image_version", "the image's version %r is not three numbers" % d.version, "version", d.version)
    if d is not None and bid is None:
        add("image_invalid", "the image carries no build id (its ELF SHA-256 is zeros)", "build id", "none")

    # -- I6
    if P.TEST_HOOK_MARK in data:
        add("image_test_build", "this is the crash-injection TEST build: never flash it",
            "!!! CRASH-INJECTION TEST BUILD !!!", "the image contains the hook's log text")

    # -- I7: the manifest
    m = None
    try:
        m = read_json(manifest_path)
        if not isinstance(m, dict):
            raise ValueError("not a JSON object")
    except FileNotFoundError:
        m = None
        add("manifest_missing", "it has no manifest (%s)" % os.path.basename(manifest_path), "manifest", "missing")
    except (OSError, ValueError) as e:
        m = None
        fields.append("json")
        add("manifest_mismatch", "its manifest is not readable JSON (%s)" % e, "manifest", "json", str(e))
    if m is not None:
        hdr = {"chip_id": img.chip_id, "rev_min": img.min_rev_full, "rev_max": img.max_rev_full,
               "flash": {"size_mb": img.flash_size >> 20, "mode": img.flash_mode, "freq_mhz": img.flash_freq_mhz}}
        bm = BUILD_RE.fullmatch(m["build"]) if isinstance(m.get("build"), str) else None
        ok = {
            "v": lambda x: _int(x) and x == P.MANIFEST_V,
            "project": lambda x: x == P.PROJECT,
            "version": lambda x: isinstance(x, str) and (d is None or x == d.version),
            "build": lambda x: bm is not None and (bid is None or bm.group(1) == bid),
            "sha256": lambda x: x == sha,
            "size": lambda x: _int(x) and x == len(data),
            "chip_id": lambda x: _int(x) and x == hdr["chip_id"],
            "rev_min": lambda x: _int(x) and x == hdr["rev_min"],
            "rev_max": lambda x: _int(x) and x == hdr["rev_max"],
            "flash": lambda x: isinstance(x, dict) and {k: x.get(k) for k in FLASH_KEYS} == hdr["flash"],
            "proto": lambda x: _int(x),
        }
        fields.extend(k for k in REQUIRED if k not in m or not ok[k](m[k]))
        if fields:
            changed = "sha256" in fields or "size" in fields
            add("manifest_mismatch", "its manifest does not belong to the image (%s)%s" % (
                ", ".join(fields), ": the file was changed or damaged" if changed else ""),
                "manifest", "differs: " + ", ".join(fields))
        if bm is not None and bm.group(2) != "hw":
            add("image_profile", "its manifest says the %r profile, not hw%s" % (
                bm.group(2), ": the crash-injection TEST build, never flash it" if bm.group(2) == "test" else ""),
                "manifest build profile", bm.group(2))
        # -- I8 (skipped without its proto)
        if _int(m.get("proto")):
            if proto is None:
                add("image_proto", "the service tools' protocol version is unknown (%s)" % HOST_PROTO_SOURCE,
                    "host protocol", "unknown")
            elif m["proto"] != proto:
                add("image_proto", "this firmware speaks protocol %s, the service tools speak %s" % (m["proto"], proto),
                    "manifest proto", "%s vs host %s" % (m["proto"], proto))

    # -- the store's own, after the contract's
    if not (img.min_rev_full <= P.UNIT_REV <= img.max_rev_full):
        add("image_revision", "the image does not allow the keyboard's chip revision v1.3", "chip revision range",
            "%s .. %s" % (C.revision_str(img.min_rev_full), C.revision_str(img.max_rev_full)))
    if store_version is not None and d is not None and store_version != d.version:
        add("store_folder", "the folder %s holds version %s" % (store_version, d.version), "store folder",
            "%s vs image %s" % (store_version, d.version))
    if kinds:                                # evaluated in the table's order, the store's own last
        done()
    return {"path": os.path.abspath(image_path), "sha": sha, "short": "%s...%s" % (sha[:8], sha[-8:]),
            "build": m["build"], "version": d.version, "size": len(data), "manifest": m}


def accept_release(rel, proto):
    """accept() for a store entry, its folder name included."""
    return accept(rel.image, rel.manifest_path, proto, store_version=rel.version)
