import json
import os
import random

import pytest

import hw_backup as B
import hw_common as C
import hw_espimage as espimage
import hw_flash_app as F
import hw_info as I
import hw_restore_stock as R
from conftest import FakeTool, MB, build_flash, build_image
from hw_esptool_wrapper import WriteRefused


def run(mod, argv, env, **kw):
    return C.run_cli(lambda a: mod.main(a, tool_factory=env.factory(**kw)), argv)


def app(env, name="app.bin", **kw):
    p = env.path(name)
    open(p, "wb").write(build_image(**kw))
    return p


def flash_args(env, backup, image=None, yes=True):
    return ["fake", image or app(env), "--backup", backup] + (["--yes-flash"] if yes else [])


def no_device_touched(env):
    return not hasattr(env, "tool")


# ---- image parsing ----------------------------------------------------------------------------------------------

def test_image_ok_and_descriptor():
    img = espimage.parse_app_image(build_image())
    assert img.chip_id == 0x12 and img.flash_size == 8 * MB
    assert img.desc.version == "1.2.3" and img.desc.project_name == "m80fw"


@pytest.mark.parametrize("kw", [dict(bad_checksum=True), dict(bad_hash=True), dict(hash_appended=0),
                                dict(trailing=b"x")])
def test_image_rejects(kw):
    with pytest.raises(espimage.ImageError):
        espimage.parse_app_image(build_image(**kw))


def test_image_rejects_truncated_and_magic():
    d = build_image()
    for bad in (d[:-1], d[:100], b"\x00" + d[1:], b""):
        with pytest.raises(espimage.ImageError):
            espimage.parse_app_image(bad)


# ---- backup -----------------------------------------------------------------------------------------------------

def test_backup_happy(env):
    out = env.path("b.bin")
    assert run(B, ["fake", out], env) == 0
    meta = json.load(open(out + ".json"))
    data = open(out, "rb").read()
    assert meta["sha256"] == C.sha256(data) and len(data) == 8 * MB
    assert meta["mac"] == "a0:b1:c2:d4:e5:f6" and meta["revision"] == 103 and meta["flash_size"] == 8 * MB
    assert meta["security"] == {"secure_boot": False, "flash_encryption": False, "chip_id": 18}
    assert meta["esptool_version"] and meta["date"] and meta["flash_id"] == "85-2017" and meta["chip"] == "ESP32-P4"
    t = env.tool
    assert t.writes == [] and [c[0] for c in t.commands].count("read") == 2
    assert not os.path.exists(out + ".partial")


def test_backup_refuses_overwrite(env):
    out = env.path("b.bin")
    open(out, "wb").write(b"precious")
    assert run(B, ["fake", out], env) == C.EXIT_REFUSED
    assert open(out, "rb").read() == b"precious" and no_device_touched(env)
    os.unlink(out)
    open(out + ".json", "w").write("{}")
    assert run(B, ["fake", out], env) == C.EXIT_REFUSED and not os.path.exists(out)


def test_backup_read_mismatch_fails(env, capsys):
    out = env.path("b.bin")
    out2 = env.path("c.bin")

    def fac(port, allowed_writes=()):
        t = FakeTool(port, allowed_writes)
        t.corrupt_read_n = 1
        return t
    assert C.run_cli(lambda a: B.main(a, tool_factory=fac), ["fake", out2]) == C.EXIT_REFUSED
    assert not os.path.exists(out2) and not os.path.exists(out2 + ".json")
    assert "differ" in capsys.readouterr().err


def test_backup_wrong_flash_size(env):
    assert run(B, ["fake", env.path("b.bin")], env, flash_size=16 * MB, flash=b"\xff" * 16 * MB) == C.EXIT_REFUSED


def test_backup_cannot_write_at_all(env):
    t = FakeTool("fake", ())
    with pytest.raises(WriteRefused):
        t.write_flash(0x10000, b"x")


# ---- flash-app: refusals ----------------------------------------------------------------------------------------

def refused(env, backup, rc_expected=C.EXIT_REFUSED, image=None, yes=True, **dev):
    rc = run(F, flash_args(env, backup, image, yes), env, **dev)
    assert rc == rc_expected
    t = getattr(env, "tool", None)
    assert t is None or t.writes == []
    return t


def test_flash_requires_yes(env, backup):
    refused(env, backup, yes=False)
    assert no_device_touched(env)


def test_flash_requires_backup_files(env, backup):
    os.unlink(backup + ".json")
    refused(env, backup)
    assert no_device_touched(env)


def test_flash_missing_backup_bin(env, backup):
    os.unlink(backup)
    refused(env, backup)


def test_flash_backup_sha_mismatch(env, backup):
    d = bytearray(open(backup, "rb").read())
    d[0x20000] ^= 1
    open(backup, "wb").write(d)
    refused(env, backup)
    assert no_device_touched(env)


def test_flash_backup_meta_tampered(env, backup):
    m = json.load(open(backup + ".json"))
    m["sha256"] = "0" * 64
    json.dump(m, open(backup + ".json", "w"))
    refused(env, backup)


def test_flash_mac_mismatch(env, backup):
    refused(env, backup, mac="a0:b1:c2:d4:e5:f7")


def test_flash_flash_size_mismatch(env, backup):
    refused(env, backup, flash_size=16 * MB)


def test_flash_flash_id_mismatch(env, backup):
    refused(env, backup, flash_id="c8-4018")


def test_flash_secure_boot(env, backup):
    refused(env, backup, secure_boot=True)


def test_flash_flash_encryption(env, backup):
    refused(env, backup, flash_encryption=True)


def test_flash_wrong_chip(env, backup):
    refused(env, backup, chip="ESP32-S3")


@pytest.mark.parametrize("kw", [dict(chip=0x09), dict(flash_nibble=4), dict(flash_nibble=2),
                                dict(bad_checksum=True), dict(bad_hash=True), dict(hash_appended=0),
                                dict(min_rev=999)])
def test_flash_bad_image(env, backup, kw):
    refused(env, backup, image=app(env, "bad.bin", **kw))


def test_flash_image_too_big(env, backup):
    refused(env, backup, image=app(env, "big.bin", nseg=1, seg_len=0x500000 + 1000))
    assert no_device_touched(env)


def test_flash_exact_max_size_allowed(env, backup):
    # total size exactly 0x500000 passes the size guard (header 24 + seg hdr 8 + data + pad + cksum + 32 hash)
    img = build_image(nseg=1, seg_len=0x500000 - 24 - 8 - 1 - 32 - 15)
    assert len(img) <= 0x500000
    open(env.path("m.bin"), "wb").write(img)
    assert run(F, flash_args(env, backup, env.path("m.bin")), env) == 0


def test_flash_not_an_image(env, backup):
    p = env.path("junk.bin")
    open(p, "wb").write(b"hello")
    refused(env, backup, image=p)


def test_flash_bootloader_differs(env, backup):
    f = bytearray(build_flash())
    f[0x2100] ^= 0xFF
    refused(env, backup, flash=bytes(f))


def test_flash_partition_table_differs(env, backup):
    f = bytearray(build_flash())
    f[0x8000 + 8] ^= 0x10
    refused(env, backup, flash=bytes(f))


def test_flash_backup_without_app_slot(env, backup, tmp_path):
    # a backup whose table lacks factory@0x10000 must be refused even if internally consistent
    import hashlib
    d = bytearray(open(backup, "rb").read())
    d[0x8000 + 64 + 4:0x8000 + 64 + 8] = (0x20000).to_bytes(4, "little")   # move 'factory'
    open(backup, "wb").write(d)
    m = json.load(open(backup + ".json"))
    m["sha256"] = hashlib.sha256(d).hexdigest()
    json.dump(m, open(backup + ".json", "w"))
    refused(env, backup)


# ---- flash-app: happy / write set -------------------------------------------------------------------------------

def test_flash_happy_only_write_is_app(env, backup, capsys):
    img = build_image(seed=5)
    p = env.path("new.bin")
    open(p, "wb").write(img)
    before = bytes(build_flash())
    assert run(F, flash_args(env, backup, p), env) == 0
    t = env.tool
    assert t.writes == [("write", 0x10000, len(img))]
    assert bytes(t.flash[0x10000:0x10000 + len(img)]) == img
    # everything outside the written range is untouched
    assert bytes(t.flash[:0x10000]) == before[:0x10000]
    assert bytes(t.flash[0x10000 + len(img):]) == before[0x10000 + len(img):]
    assert t.allowed_writes == ((0x10000, 0x10000 + 0x500000),)
    out = capsys.readouterr().out
    assert "restore-stock.sh" in out and "WRITING" in out


def test_flash_expect_sha256(env, backup):
    img = build_image(seed=5)
    p = env.path("new.bin")
    open(p, "wb").write(img)
    sha = C.sha256(img)
    for bad in ("0" * 8 if not sha.startswith("0" * 8) else "f" * 8, sha[:7], "xyz12345"):
        env.__dict__.pop("tool", None)
        assert run(F, flash_args(env, backup, p) + ["--expect-sha256", bad], env) == C.EXIT_REFUSED
        assert no_device_touched(env)
    assert run(F, flash_args(env, backup, p) + ["--expect-sha256", sha[:8].upper()], env) == 0
    assert env.tool.writes == [("write", 0x10000, len(img))]


def test_flash_interrupted(env, backup, capsys):
    img = build_image(seed=5)
    p = env.path("new.bin")
    open(p, "wb").write(img)

    def fac(port, allowed_writes=()):
        t = FakeTool(port, allowed_writes)
        t.fail_write_after = 500
        env.tool = t
        return t
    rc = C.run_cli(lambda a: F.main(a, tool_factory=fac), flash_args(env, backup, p))
    assert rc == C.EXIT_INTERRUPTED
    err = capsys.readouterr().err
    assert "INTERRUPTED" in err and "restore-stock.sh" in err
    assert env.tool.writes == [("write", 0x10000, len(img))]
    assert bytes(env.tool.flash[0x2000:0x9000]) == build_flash()[0x2000:0x9000]


def test_flash_readback_mismatch(env, backup):
    class Bad(FakeTool):
        def _write_flash(self, addr, data):
            super()._write_flash(addr, data)
            self.flash[addr + 3] ^= 1
    rc = C.run_cli(lambda a: F.main(a, tool_factory=lambda p, allowed_writes=(): Bad(p, allowed_writes)),
                   flash_args(env, backup))
    assert rc == C.EXIT_FAILED


# ---- restore ----------------------------------------------------------------------------------------------------

def test_restore_requires_yes(env, backup):
    assert run(R, ["fake", backup], env) == C.EXIT_REFUSED


def test_restore_happy(env, backup):
    data = open(backup, "rb").read()
    mangled = bytearray(data)
    mangled[0x10000:0x10000 + 4096] = b"\x00" * 4096
    mangled[0x9100] ^= 0xFF
    mangled[0x2100] ^= 0xFF
    assert run(R, ["fake", backup, "--yes-flash"], env, flash=bytes(mangled)) == 0
    t = env.tool
    # only the regions that differ from the backup are written: bootloader (0x2100), nvs (0x9100), the app
    assert [(w[1], w[2]) for w in t.writes] == [(0x2000, 0x6000), (0x9000, 0x6000), (0x10000, 0x500000)]
    assert bytes(t.flash[0x2000:]) == data[0x2000:]


def test_restore_after_an_app_write_leaves_the_boot_region_alone(env, backup, capsys):
    """After a failed app write only the app slot differs: the bootloader and partition table, which flash-app.sh
    never writes, are compared and not rewritten."""
    data = bytearray(open(backup, "rb").read())
    data[0x10000:0x10000 + 300] = b"\x5a" * 300                    # a half-written app
    assert run(R, ["fake", backup, "--yes-flash"], env, flash=bytes(data)) == 0
    assert [(w[1], w[2]) for w in env.tool.writes] == [(0x10000, 0x500000)]
    out = capsys.readouterr().out
    assert "-- bootloader: 0x2000 + 0x6000: already identical, not rewritten" in out
    assert "-- partition-table: 0x8000 + 0x1000: already identical, not rewritten" in out
    assert "RESTORING 1 of 7 regions" in out and "(1 rewritten, 6 already identical)" in out
    assert run(R, ["fake", backup, "--yes-flash"], env) == 0          # nothing differs: nothing written
    assert env.tool.writes == [] and "nothing to write" in capsys.readouterr().out


@pytest.mark.parametrize("dev", [dict(mac="00:00:00:00:00:01"), dict(secure_boot=True), dict(flash_encryption=True),
                                 dict(flash_size=16 * MB), dict(chip="ESP32-C3")])
def test_restore_refusals(env, backup, dev):
    assert run(R, ["fake", backup, "--yes-flash"], env, **dev) == C.EXIT_REFUSED
    assert env.tool.writes == []


def test_restore_no_yes_flag_writes_nothing(env, backup):
    rc = run(R, ["fake", backup], env)
    assert rc == C.EXIT_REFUSED and no_device_touched(env)


def test_restore_bad_sha(env, backup):
    d = bytearray(open(backup, "rb").read())
    d[0x600000] ^= 1
    open(backup, "wb").write(d)
    assert run(R, ["fake", backup, "--yes-flash"], env) == C.EXIT_REFUSED
    assert no_device_touched(env)


def test_restore_interrupted(env, backup, capsys):
    flash = bytearray(open(backup, "rb").read())
    flash[0x10000] ^= 0xFF                                            # the app differs: it gets written

    def fac(port, allowed_writes=()):
        t = FakeTool(port, allowed_writes, flash=bytes(flash))
        t.fail_write_after = 10
        env.tool = t
        return t
    rc = C.run_cli(lambda a: R.main(a, tool_factory=fac), ["fake", backup, "--yes-flash"])
    assert rc == C.EXIT_INTERRUPTED and "INTERRUPTED" in capsys.readouterr().err


def test_restore_verify_failure(env, backup):
    class Bad(FakeTool):
        def _write_flash(self, addr, data):
            super()._write_flash(addr, data)
            if addr == 0x10000:
                self.flash[addr + 3] ^= 1
    flash = bytearray(open(backup, "rb").read())
    flash[0x10000] ^= 0xFF
    rc = C.run_cli(lambda a: R.main(a, tool_factory=lambda p, allowed_writes=(): Bad(p, allowed_writes,
                                                                                     flash=bytes(flash))),
                   ["fake", backup, "--yes-flash"])
    assert rc == C.EXIT_FAILED


# ---- info -------------------------------------------------------------------------------------------------------

def test_info_readonly(env, capsys):
    assert run(I, ["fake"], env) == 0
    out = capsys.readouterr().out
    assert "ESP32-P4 v1.3" in out
    assert "factory" in out and "installed app" in out
    assert env.tool.writes == []


# ---- port guard: esptool runs only on the chip's USB console (303a:1001) ----------------------------------------

from hw_esptool_wrapper import PortIdentity as _PI, PortRefused  # noqa: E402

LINK_PORT = _PI("fake", 0x303A, 0x4001, "MASS80 Screen (m80fw)")   # m80fw's link port, not the console


@pytest.mark.parametrize("mod,args", [
    (I, ["fake"]),
    (B, ["fake", "OUT.bin"]),
    ("flash", None),
    ("restore", None),
])
def test_tool_refuses_the_link_port_before_touching_esptool(env, backup, mod, args, capsys):
    """Every tool that runs esptool refuses a port that is the keyboard's link port (303a:4001), before any esptool
    process starts, and points at catch.sh. Guards the defect where info.sh ran esptool on 303a:4001 anyway."""
    if mod == "flash":
        mod, args = F, flash_args(env, backup)
    elif mod == "restore":
        mod, args = R, ["fake", backup, "--yes-flash"]
    elif mod is B:
        args = ["fake", env.path("OUT.bin")]
    rc = run(mod, args, env, port_ident=LINK_PORT)
    assert rc == C.EXIT_REFUSED
    err = capsys.readouterr().err
    assert "REFUSED" in err and "link port" in err and "tools/hw/catch.sh" in err
    t = getattr(env, "tool", None)
    assert t is None or (t.writes == [] and t.commands == [])      # not even an identify ran


def test_tool_refuses_a_port_not_listed_by_enumeration(env, backup):
    rc = run(I, ["fake"], env, port_ident=None)
    assert rc == C.EXIT_REFUSED


def test_require_console_is_a_guard_and_blocks_reads_and_writes():
    t = FakeTool("fake", [(0x10000, 0x10000 + 0x500000)], port_ident=LINK_PORT)
    for call in (t.identify, t.security, lambda: t.read_flash(0, 16), lambda: t.write_flash(0x10000, b"abc")):
        with pytest.raises(PortRefused):
            call()
    assert t.commands == [] and t.writes == []


# ---- guard properties -------------------------------------------------------------------------------------------

def test_wrapper_guard_unit():
    t = FakeTool("p", [(0x10000, 0x10000 + 0x500000)])
    for addr, n in [(0, 4), (0x2000, 16), (0x8000, 16), (0xFFFF, 2), (0x10000 + 0x500000 - 1, 2), (0x600000, 1)]:
        with pytest.raises(WriteRefused):
            t.write_flash(addr, b"x" * n)
    with pytest.raises(WriteRefused):
        t.write_flash(0x10000, b"")
    t.write_flash(0x10000, b"abc")
    assert t.writes == [("write", 0x10000, 3)]


def test_property_no_cli_args_write_outside_allowed(env, backup):
    rnd = random.Random(1234)
    imgs = [app(env, "i%d.bin" % i, seed=i, nseg=rnd.choice([1, 2, 3]), seg_len=rnd.choice([16, 1000, 70000]),
                chip=rnd.choice([0x12, 0x12, 0x09]), flash_nibble=rnd.choice([3, 3, 4, 2]),
                hash_appended=rnd.choice([1, 1, 0])) for i in range(12)]
    junk = ["--flash-size", "16MB", "--address", "0x0", "0x0", "--erase-all", "--yes-flash", "--backup", backup,
            "-x", "0x2000", "--no-verify", backup, "fake"]
    for n in range(300):
        argv = ["fake", rnd.choice(imgs)]
        if rnd.random() < 0.9:
            argv += ["--backup", backup]
        if rnd.random() < 0.9:
            argv += ["--yes-flash"]
        argv += [rnd.choice(junk) for _ in range(rnd.randint(0, 3))]
        env.__dict__.pop("tool", None)
        try:
            C.run_cli(lambda a: F.main(a, tool_factory=env.factory()), argv)
        except SystemExit:
            pass
        t = getattr(env, "tool", None)
        for _, addr, ln in (t.writes if t else []):
            assert addr == 0x10000 and ln <= 0x500000
    # restore: writes always inside the table's regions
    for n in range(20):
        env.__dict__.pop("tool", None)
        try:
            C.run_cli(lambda a: R.main(a, tool_factory=env.factory()), ["fake", backup] + rnd.sample(
                ["--yes-flash", "--erase-all", "0x0"], rnd.randint(0, 3)))
        except SystemExit:
            pass
        t = getattr(env, "tool", None)
        for _, addr, ln in (t.writes if t else []):
            assert addr >= 0x2000 and addr + ln <= 0x800000


def test_wrapper_source_has_no_forbidden_commands():
    src = open(os.path.join(os.path.dirname(__file__), "..", "..", "tools", "hw", "hw_esptool_wrapper.py")).read()
    for bad in ("erase-flash", "erase_flash", "erase-region", "espefuse", "burn", "--flash-size\", \"16"):
        assert bad not in src
    assert src.count('"write-flash"') == 1
    assert '"--flash-size", "keep"' in src and '"--flash-mode", "keep"' in src
    # no script talks to esptool except through the wrapper. hw_guide.py runs the tools themselves as child
    # processes (and esptool only as `-m esptool version`, step 1.3): test_guide_docs.py checks it on its own terms.
    # hw_catch.py is exempted as narrowly: it reaches esptool only through the wrapper (ConsoleLink), and its only
    # child process is `pgrep -lx m80d` (step 1.2's check) -- test_catch.py asserts both of those directly.
    # hw_update.py runs preflight.sh / ctl.sh / m80d-session.sh and pgrep as children and reaches esptool only through
    # the wrapper (flash-app, info, hard_reset): test_update.py asserts that.
    # hw_release.py's one child is `git --no-optional-locks` (read-only), hw_store_update.py's one child is `cargo
    # build --release -p m80d -p m80ctl`; neither imports esptool, serial or the wrapper, each has exactly one
    # subprocess.run and no Popen: asserted just below (test_release.py / test_store_update.py check what they run).
    narrow = {"hw_release.py": '["git", "--no-optional-locks", "-C", cwd]',
              "hw_store_update.py": 'cmd, cwd=os.path.join(self.repo, "host")'}
    d = os.path.join(os.path.dirname(__file__), "..", "..", "tools", "hw")
    for f in os.listdir(d):
        if f.endswith(".py") and f not in ("hw_esptool_wrapper.py", "hw_guide.py", "hw_catch.py",
                                           "hw_update.py") + tuple(narrow):
            s = open(os.path.join(d, f)).read()
            assert "subprocess" not in s and "import esptool" not in s
    for f, call in narrow.items():
        s = open(os.path.join(d, f)).read()
        for bad in ("import esptool", "import serial", "hw_esptool_wrapper", "Popen", "shell=True", "os.system"):
            assert bad not in s, (f, bad)
        assert s.count("subprocess.run(") == 1 and call in s.split("subprocess.run(", 1)[1][:120], f
    assert 'cmd = [cargo] + BUILD_CMD + ["--target-dir", target]' in open(os.path.join(d, "hw_store_update.py")).read()
