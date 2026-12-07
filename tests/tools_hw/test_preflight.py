"""preflight: the read-only check of a built hw image and its build directory (tools/hw/hw_preflight.py)."""
import hashlib
import json
import os
import struct
import subprocess
import time

import pytest

import hw_common as C
import hw_espimage as espimage
import hw_preflight as P
from conftest import build_image

HW = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "tools", "hw"))

GOOD_SDKCONFIG = """\
CONFIG_IDF_TARGET="esp32p4"
CONFIG_ESPTOOLPY_FLASHMODE_DIO=y
CONFIG_ESPTOOLPY_FLASHMODE="dio"
CONFIG_ESPTOOLPY_FLASHFREQ_40M=y
CONFIG_ESPTOOLPY_FLASHFREQ="40m"
CONFIG_ESPTOOLPY_FLASHSIZE_8MB=y
CONFIG_ESPTOOLPY_FLASHSIZE="8MB"
CONFIG_BOOTLOADER_WDT_ENABLE=y
# CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE is not set
CONFIG_M80_LINK_TRANSPORT_USB_CDC=y
CONFIG_M80_BOARD_USB_PHY0=y
CONFIG_USJ_ENABLE_USB_SERIAL_JTAG=y
CONFIG_ESP_CONSOLE_SECONDARY_USB_SERIAL_JTAG=y
CONFIG_ESP_TASK_WDT_PANIC=y
CONFIG_ESP_INT_WDT=y
# CONFIG_M80_SAFEMODE_DEBUG is not set
# CONFIG_LV_FONT_MONTSERRAT_14 is not set
# CONFIG_LV_FONT_DEFAULT_MONTSERRAT_14 is not set
CONFIG_LV_FONT_DEFAULT_UNSCII_8=y
"""


def build_elf(defined=(), undefined=(), pad=b""):
    """A minimal 32-bit LE ELF with .symtab/.strtab/.shstrtab (enough for elf_defined_symbols)."""
    strtab = bytearray(b"\0")
    syms = bytearray(16)
    for names, shndx in ((defined, 1), (undefined, 0)):
        for n in names:
            off = len(strtab)
            strtab += n.encode() + b"\0"
            syms += struct.pack("<IIIBBH", off, 0x4FF00000, 4, 0x11, 0, shndx)
    shstr = b"\0.symtab\0.strtab\0.shstrtab\0"
    body = bytes(syms) + bytes(strtab) + shstr + pad
    sym_off = 52
    str_off = sym_off + len(syms)
    shs_off = str_off + len(strtab)
    shoff = (52 + len(body) + 3) & ~3
    hdr = bytearray(52)
    hdr[:7] = b"\x7fELF\x01\x01\x01"
    struct.pack_into("<HHI", hdr, 16, 2, 0xF3, 1)
    struct.pack_into("<I", hdr, 0x20, shoff)
    struct.pack_into("<HHHHHH", hdr, 0x28, 52, 0, 0, 40, 4, 3)
    sh = bytes(40)
    sh += struct.pack("<IIIIIIIIII", 1, 2, 0, 0, sym_off, len(syms), 2, 1, 4, 16)
    sh += struct.pack("<IIIIIIIIII", 9, 3, 0, 0, str_off, len(strtab), 0, 0, 1, 0)
    sh += struct.pack("<IIIIIIIIII", 17, 3, 0, 0, shs_off, len(shstr), 0, 0, 1, 0)
    out = bytes(hdr) + body
    return out + b"\0" * (shoff - len(out)) + sh


def partition_table(factory_size=0x500000):
    ents = [("nvs", 1, 2, 0x9000, 0x6000), ("phy_init", 1, 1, 0xF000, 0x1000),
            ("factory", 0, 0, 0x10000, factory_size)]
    t = b"".join(struct.pack("<HBBII16sI", 0x50AA, ty, st, o, z, n.encode(), 0) for n, ty, st, o, z in ents)
    return t + b"\xff" * (0xC00 - len(t))


class Build:
    """A fake repository with firmware sources and one build directory, all older than the image."""

    def __init__(self, tmp, name="build-hw", elf_defined=("app_main",), sdkconfig=GOOD_SDKCONFIG,
                 defaults="sdkconfig.defaults;sdkconfig.hw", image_kw=None, elf_match=True, factory_size=0x500000,
                 with_elf=True, with_sdkconfig=True, version="0.1.0"):
        self.repo = tmp / "repo"
        src = self.repo / "firmware" / "main"
        src.mkdir(parents=True)
        (src / "main.c").write_text("void app_main(void) {}\n")
        (self.repo / "ref" / "components").mkdir(parents=True)
        self.dir = self.repo / "firmware" / name
        (self.dir / "partition_table").mkdir(parents=True)
        elf = build_elf(elf_defined)
        self.elf_sha = hashlib.sha256(elf).digest() if elf_match else b"\x11" * 32
        if with_elf:
            (self.dir / "m80fw.elf").write_bytes(elf)
        kw = dict(freq_nibble=0x0, elf_sha256=self.elf_sha, version=version.encode(), max_rev=199, min_rev=1)
        kw.update(image_kw or {})
        self.image = build_image(**kw)
        if with_sdkconfig:
            (self.dir / "sdkconfig").write_text(sdkconfig)
        (self.dir / "project_description.json").write_text(json.dumps({
            "project_name": "m80fw", "project_version": version, "git_revision": "v5.5.1",
            "config_defaults": ";".join("/work/firmware/" + d for d in defaults.split(";")), "target": "esp32p4"}))
        (self.dir / "partition_table" / "partition-table.bin").write_bytes(partition_table(factory_size))
        old = time.time() - 3600
        for d, _dirs, files in os.walk(self.repo):
            for f in files:
                os.utime(os.path.join(d, f), (old, old))
        (self.dir / "m80fw.bin").write_bytes(self.image)   # newest file: the image

    def run(self, env=None, target=None):
        lines = []
        rc = P.main([str(target or self.dir), "--repo", str(self.repo)], out=lines.append,
                    env={"M80_GIT_HEAD": "a" * 40, "M80_GIT_DIRTY": "0"} if env is None else env)
        return rc, "\n".join(lines)


def stops(text):
    return [ln for ln in text.splitlines() if ln.startswith("STOP")]


# ---- happy path -------------------------------------------------------------------------------------------------

def test_happy_prints_sha_and_ok(tmp_path):
    b = Build(tmp_path)
    rc, out = b.run()
    assert rc == 0, out
    assert stops(out) == []
    sha = hashlib.sha256(b.image).hexdigest()
    assert "image SHA-256: %s" % sha in out
    assert "short form:    %s...%s" % (sha[:8], sha[-8:]) in out
    assert "PREFLIGHT: OK TO FLASH" in out
    assert "header flash frequency: 40 MHz" in out and "header flash size: 8 MB" in out
    assert "not recorded by the build" in out          # provenance is stated, not faked
    assert "aaaaaaaaaaaa" in out                         # the checkout's HEAD, labelled as "checkout now"


def test_image_path_instead_of_directory(tmp_path):
    b = Build(tmp_path)
    rc, out = b.run(target=b.dir / "m80fw.bin")
    assert rc == 0, out


def test_reads_only(tmp_path):
    b = Build(tmp_path)
    before = {p: (os.path.getmtime(p), os.path.getsize(p)) for p in map(str, b.repo.rglob("*")) if os.path.isfile(p)}
    b.run()
    after = {p: (os.path.getmtime(p), os.path.getsize(p)) for p in map(str, b.repo.rglob("*")) if os.path.isfile(p)}
    assert before == after


def test_no_git_is_unknown_not_fatal(tmp_path):
    rc, out = Build(tmp_path).run(env={})
    assert rc == 0 and "checkout now: git not available" in out


# ---- the crash-injection test build is refused loudly, from each sign on its own ------------------------------

BANNER = "!!! CRASH-INJECTION TEST BUILD !!!"


@pytest.mark.parametrize("kw", [
    dict(sdkconfig=GOOD_SDKCONFIG.replace("# CONFIG_M80_SAFEMODE_DEBUG is not set", "CONFIG_M80_SAFEMODE_DEBUG=y")),
    dict(image_kw=dict(extra=b"W (%lu) %s: debug hook: %s at stage %d\0")),
    dict(elf_defined=("app_main", "safemode_debug_point")),
    dict(name="build-test"),
    dict(defaults="sdkconfig.defaults;sdkconfig.hw;sdkconfig.test"),
])
def test_test_build_refused(tmp_path, kw):
    rc, out = Build(tmp_path, **kw).run()
    assert rc == C.EXIT_REFUSED
    assert out.splitlines()[2].startswith("STOP  " + BANNER)     # first line of the table
    assert "NEVER FLASH THIS IMAGE" in out and "DO NOT FLASH" in out


def test_real_hw_build_markers_absent_is_not_test(tmp_path):
    # "safemode_debug_point" as a string elsewhere in the ELF (debug info) is not a defined symbol
    b = Build(tmp_path, elf_defined=("app_main",))
    elf = build_elf(("app_main",), undefined=("safemode_debug_point",), pad=b"safemode_debug_point\0")
    (b.dir / "m80fw.elf").write_bytes(elf)
    img = build_image(freq_nibble=0, elf_sha256=hashlib.sha256(elf).digest(), version=b"0.1.0", max_rev=199)
    (b.dir / "m80fw.bin").write_bytes(img)
    rc, out = b.run()
    assert rc == 0, out


# ---- other refusals -------------------------------------------------------------------------------------------

@pytest.mark.parametrize("kw,needle", [
    (dict(image_kw=dict(freq_nibble=0xF)), "header flash frequency: 80 MHz"),
    (dict(image_kw=dict(flash_nibble=4)), "header flash size: 16 MB"),
    (dict(image_kw=dict(mode=0)), "header flash mode: qio"),
    (dict(image_kw=dict(chip=0x09)), "chip id: 0x09"),
    (dict(image_kw=dict(min_rev=200)), "chip revision range"),
    (dict(image_kw=dict(project=b"smartKeyboard")), "project / version: smartKeyboard"),
    (dict(sdkconfig=GOOD_SDKCONFIG.replace('FLASHFREQ="40m"', 'FLASHFREQ="80m"')), "CONFIG_ESPTOOLPY_FLASHFREQ"),
    (dict(sdkconfig=GOOD_SDKCONFIG.replace("# CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE is not set",
                                           "CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE=y")),
     "CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE: y"),
    (dict(sdkconfig=GOOD_SDKCONFIG.replace("# CONFIG_LV_FONT_MONTSERRAT_14 is not set",
                                           "CONFIG_LV_FONT_MONTSERRAT_14=y")), "CONFIG_LV_FONT_MONTSERRAT_14"),
    (dict(sdkconfig=GOOD_SDKCONFIG.replace("CONFIG_M80_LINK_TRANSPORT_USB_CDC=y",
                                           "CONFIG_M80_LINK_TRANSPORT_UART=y")), "CONFIG_M80_LINK_TRANSPORT_USB_CDC"),
    (dict(sdkconfig=GOOD_SDKCONFIG.replace("CONFIG_USJ_ENABLE_USB_SERIAL_JTAG=y\n", "")),
     "CONFIG_USJ_ENABLE_USB_SERIAL_JTAG: not set"),
    (dict(elf_defined=("app_main", "lv_font_montserrat_14")), "no Montserrat font in the binary: lv_font_montserrat_14"),
    (dict(elf_match=False), "image belongs to this build"),
    (dict(with_elf=False), "matching ELF"),
    (dict(with_sdkconfig=False, defaults="sdkconfig.defaults"), "sdkconfig: missing"),
    (dict(factory_size=0x1000, image_kw=dict(seg_len=5000)), "fits the factory slot"),
])
def test_refusals(tmp_path, kw, needle):
    rc, out = Build(tmp_path, **kw).run()
    assert rc == C.EXIT_REFUSED, out
    assert any(needle in ln for ln in stops(out)), out
    assert "DO NOT FLASH" in out and "OK TO FLASH" not in out


def test_dirty_checkout_refused(tmp_path):
    rc, out = Build(tmp_path).run(env={"M80_GIT_HEAD": "b" * 40, "M80_GIT_DIRTY": "3"})
    assert rc == C.EXIT_REFUSED and any("3 modified file(s)" in ln for ln in stops(out))


def test_source_newer_than_image_refused(tmp_path):
    b = Build(tmp_path)
    future = time.time() + 60
    os.utime(b.repo / "firmware" / "main" / "main.c", (future, future))
    rc, out = b.run()
    assert rc == C.EXIT_REFUSED and "firmware/main/main.c" in out


def test_sdkconfig_newer_than_image_refused(tmp_path):
    b = Build(tmp_path)
    future = time.time() + 60
    os.utime(b.dir / "sdkconfig", (future, future))
    rc, out = b.run()
    assert rc == C.EXIT_REFUSED and any("sdkconfig age" in ln for ln in stops(out))


def test_missing_and_invalid_image(tmp_path):
    b = Build(tmp_path)
    os.unlink(b.dir / "m80fw.bin")
    rc, out = b.run()
    assert rc == C.EXIT_REFUSED and "Build it first" in out
    (b.dir / "m80fw.bin").write_bytes(b"\xe9" + b"\0" * 100)
    rc, out = b.run()
    assert rc == C.EXIT_REFUSED and "Not a valid ESP app image" in out


# ---- pieces -----------------------------------------------------------------------------------------------------

def test_espimage_reports_freq_mode_and_elf_sha():
    img = espimage.parse_app_image(build_image(freq_nibble=0, elf_sha256=b"\xab" * 32, max_rev=199))
    assert img.flash_freq_mhz == 40 and img.flash_mode == "dio" and img.max_rev_full == 199
    assert img.desc.elf_sha256 == "ab" * 32
    assert espimage.parse_app_image(build_image()).flash_freq_mhz == 80   # the existing tests' default header


def test_elf_symbols_defined_only():
    elf = build_elf(("a_font", "lv_font_montserrat_8"), undefined=("lv_font_montserrat_14",))
    assert P.elf_defined_symbols(elf, ("lv_font_montserrat",)) == {"lv_font_montserrat_8"}
    with pytest.raises(ValueError):
        P.elf_defined_symbols(b"not an elf" * 10, ("x",))


def test_shell_wrapper_runs(tmp_path):
    b = Build(tmp_path)
    p = subprocess.run([os.path.join(HW, "preflight.sh"), "--repo", str(b.repo), str(b.dir)],
                       capture_output=True, text=True, timeout=120)
    assert "image SHA-256: %s" % hashlib.sha256(b.image).hexdigest() in p.stdout, p.stdout + p.stderr
    assert "checkout now:" in p.stdout


def test_the_version_is_per_release_not_fixed(tmp_path):
    rc, out = Build(tmp_path, version="0.1.1").run()
    assert rc == 0 and "project / version: m80fw 0.1.1" in out
    assert "PROJECT_VER is fixed" not in out and "set per release" in out and "differ only by their SHA-256" in out
