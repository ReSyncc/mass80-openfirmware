"""preflight.sh --manifest (hw_preflight.py): the image manifest of docs/contracts/fw-update/ipc.md section 4, written
only on PREFLIGHT: OK TO FLASH, beside the image or to --manifest-out. Against test_preflight's fake builds."""
import hashlib
import json
import os
import re
import subprocess
import time

import pytest

import hw_espimage as espimage
import hw_preflight as P
import hw_store as S
from store_world import HELLO_C, age
from test_preflight import GOOD_SDKCONFIG, HW, Build

REPO = os.path.abspath(os.path.join(HW, "..", ".."))
IPC = os.path.join(REPO, "docs", "contracts", "fw-update", "ipc.md")


def with_hello(b, proto=1):
    p = b.repo / P.HELLO_SOURCE
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(HELLO_C % proto)
    age([p])
    return b


def run(b, *extra, env=None):
    lines = []
    rc = P.main([str(b.dir), "--repo", str(b.repo)] + list(extra), out=lines.append,
                env={"M80_GIT_HEAD": "a" * 40, "M80_GIT_DIRTY": "0"} if env is None else env)
    return rc, "\n".join(lines)


def contract_example():
    """The manifest example in ipc.md section 4, parsed: the key set and order the contract gives."""
    text = open(IPC, encoding="utf-8").read()
    sec = text[text.index("### The image manifest"):text.index("### The journal")]
    block = re.search(r"```json\n(.*?)```", sec, re.S).group(1)
    return json.loads(block)


def test_the_manifest_is_the_contracts_and_the_images(tmp_path):
    b = with_hello(Build(tmp_path, version="0.3.0"))
    rc, out = run(b, "--manifest")
    assert rc == 0, out
    path = str(b.dir / "m80fw.bin.json")
    assert "manifest:      %s" % path in out and "PREFLIGHT: OK TO FLASH" in out
    m = json.load(open(path))
    assert list(m) == list(contract_example()), "key set and order as ipc.md section 4"
    img = espimage.parse_app_image(b.image)
    assert m == {
        "v": 1, "project": "m80fw", "version": "0.3.0", "build": "%s-hw" % b.elf_sha.hex()[:16],
        "sha256": hashlib.sha256(b.image).hexdigest(), "size": len(b.image), "chip_id": 18,
        "rev_min": img.min_rev_full, "rev_max": img.max_rev_full,
        "flash": {"size_mb": 8, "mode": "dio", "freq_mhz": 40}, "proto": 1,
        "idf": img.desc.idf_ver, "built": "%s %s" % (img.desc.date, img.desc.time), "made_by": "tools/hw/preflight.sh"}
    assert (m["rev_min"], m["rev_max"]) == (1, 199)
    # what preflight printed and what it wrote agree
    assert "image SHA-256: %s" % m["sha256"] in out and "build id:      %s" % m["build"] in out
    # and the store's acceptance (scripts/update.sh, the reader) takes it
    assert S.accept(str(b.dir / "m80fw.bin"), path, 1)["build"] == m["build"]
    assert [f for f in os.listdir(b.dir) if f.endswith(".tmp")] == []           # written atomically, nothing left


def test_manifest_out_writes_there_only(tmp_path):
    b = with_hello(Build(tmp_path))
    out_path = tmp_path / "elsewhere" / "x.json"
    out_path.parent.mkdir()
    rc, out = run(b, "--manifest-out", str(out_path))
    assert rc == 0, out
    assert json.load(open(out_path))["sha256"] == hashlib.sha256(b.image).hexdigest()
    assert not (b.dir / "m80fw.bin.json").exists()


def test_without_the_flag_nothing_is_written(tmp_path):
    b = with_hello(Build(tmp_path))
    rc, out = run(b)
    assert rc == 0 and not (b.dir / "m80fw.bin.json").exists() and "manifest" not in out


@pytest.mark.parametrize("kw,needle", [
    (dict(sdkconfig=GOOD_SDKCONFIG.replace("# CONFIG_M80_SAFEMODE_DEBUG is not set", "CONFIG_M80_SAFEMODE_DEBUG=y")),
     "CRASH-INJECTION"),
    (dict(name="build-test"), "CRASH-INJECTION"),
    (dict(elf_match=False), "image belongs to this build"),
    (dict(defaults="sdkconfig.defaults"), "build profile"),
    (dict(image_kw=dict(freq_nibble=0xF)), "header flash frequency"),
])
def test_no_manifest_on_a_stop(tmp_path, kw, needle):
    b = with_hello(Build(tmp_path, **kw))
    rc, out = run(b, "--manifest")
    assert rc == 2 and needle in out and "DO NOT FLASH" in out and "No manifest written." in out
    assert not (b.dir / "m80fw.bin.json").exists()


def test_no_manifest_for_a_dirty_checkout_or_newer_sources(tmp_path):
    b = with_hello(Build(tmp_path))
    rc, out = run(b, "--manifest", env={"M80_GIT_HEAD": "b" * 40, "M80_GIT_DIRTY": "2"})
    assert rc == 2 and not (b.dir / "m80fw.bin.json").exists()
    future = time.time() + 60
    os.utime(b.repo / "firmware" / "main" / "main.c", (future, future))         # now: newer than the image
    rc, out = run(b, "--manifest")
    assert rc == 2 and "sources newer than the image" in out and not (b.dir / "m80fw.bin.json").exists()


def test_proto_not_found_writes_no_manifest(tmp_path):
    """ipc.md section 4: "when preflight cannot find it, it writes no manifest"."""
    b = Build(tmp_path)                                                           # no hello_codec.c in this repo
    rc, out = run(b, "--manifest")
    assert rc == 1 and "PREFLIGHT: OK TO FLASH" in out and "MANIFEST NOT WRITTEN" in out and P.HELLO_SOURCE in out
    assert not (b.dir / "m80fw.bin.json").exists()
    # and a manifest without it (made some other way) is refused by the reader, naming proto
    info = {}
    _vs, sha, _t = P.check(str(b.dir), str(b.repo), {}, info)
    path = P.write_json_atomic(str(tmp_path / "m.json"), P.manifest_for(info, sha, None))
    with pytest.raises(S.Refused) as e:
        S.accept(str(b.dir / "m80fw.bin"), path, 1)
    assert e.value.kinds == ["manifest_mismatch"] and e.value.fields == ["proto"]


def test_the_manifest_has_the_fixtures_shape(tmp_path):
    """fixtures/manifest_030.json is "the bundled 0.3.0's manifest, as preflight.sh --manifest writes it"."""
    fx = json.load(open(os.path.join(REPO, "docs", "contracts", "fw-update", "fixtures", "manifest_030.json")))
    b = with_hello(Build(tmp_path, version="0.3.0"))
    assert run(b, "--manifest")[0] == 0
    text = open(b.dir / "m80fw.bin.json").read()
    m = json.loads(text)
    assert list(m) == list(fx) and list(m["flash"]) == list(fx["flash"])
    assert {k: m[k] for k in ("v", "project", "version", "chip_id", "flash", "proto", "made_by")} == {
        k: fx[k] for k in ("v", "project", "version", "chip_id", "flash", "proto", "made_by")}
    assert text == json.dumps(m, indent=1) + "\n"                               # the fixture's own layout


def test_the_proto_literal_is_the_firmwares():
    """hello_proto reads the HELLO writer of this checkout's firmware: protocol 1, as the host's m80-proto VERSION."""
    assert P.repo_proto(REPO) == 1 == S.host_proto(REPO)
    assert P.hello_proto(HELLO_C % 3) == 3 and P.hello_proto("nothing here") is None
    assert P.hello_proto((HELLO_C % 1) + (HELLO_C % 2)) is None                  # two different literals: unknown


def test_shell_wrapper_writes_the_manifest(tmp_path):
    b = with_hello(Build(tmp_path))
    p = subprocess.run([os.path.join(HW, "preflight.sh"), "--repo", str(b.repo), str(b.dir), "--manifest"],
                       capture_output=True, text=True, timeout=120)
    assert p.returncode == 0, p.stdout + p.stderr
    assert json.load(open(b.dir / "m80fw.bin.json"))["sha256"] == hashlib.sha256(b.image).hexdigest()
    assert "--manifest" in open(os.path.join(HW, "preflight.sh")).read().splitlines()[1]   # the usage line


def test_preflight_output_without_the_flag_is_unchanged(tmp_path):
    """The verdict table's rows and order are what they were before --manifest (the guide reads them)."""
    rc, out = run(Build(tmp_path))
    rows = [ln.split(":")[0][6:] for ln in out.splitlines() if ln[:4].strip() in ("OK", "NOTE", "STOP", "??", "WARN")
            and ln[4:6] == "  "]
    assert rows[:9] == ["image format", "chip id", "fits the factory slot", "header flash size",
                        "header flash frequency", "header flash mode", "chip revision range", "project / version",
                        "built"]
    assert rows[-3:] == ["git commit of the build", "checkout now", "sources newer than the image"]
