"""The release store (hw_store.py): semantic version order, what a person may type, and the acceptance of an image by
its manifest -- every refusal -- plus the store committed in this repository (releases/firmware/)."""
import hashlib
import json
import os
import subprocess

import pytest

import hw_store as S
from store_world import elf_sha_for, image_for, manifest_of, put_release
from test_preflight import HW

REPO = os.path.abspath(os.path.join(HW, "..", ".."))


# ---- order and names ----------------------------------------------------------------------------------------------

def test_semantic_order_not_string_order(tmp_path):
    for v in ("0.9.0", "0.10.0", "0.2.0", "1.0.0", "0.10.1"):
        put_release(tmp_path, v)
    os.makedirs(tmp_path / "notes")                                   # not a version: left out
    (tmp_path / "README").write_text("x")
    os.makedirs(tmp_path / "0.3")                                     # not three numbers: left out
    vs = [r.version for r in S.list_store(str(tmp_path))]
    assert vs == ["1.0.0", "0.10.1", "0.10.0", "0.9.0", "0.2.0"]
    assert sorted(vs, reverse=True) != vs                              # string order would be wrong
    assert S.version_key("0.10.0") > S.version_key("0.9.0") and S.version_key("0.2") is None


def test_a_missing_store_is_empty(tmp_path):
    assert S.list_store(str(tmp_path / "nope")) == []


@pytest.mark.parametrize("typed", ["0.2.0", " 0.2.0 ", "v0.2.0", "fw-0.2.0", "m80fw 0.2.0"])
def test_what_a_person_may_type(tmp_path, typed):
    put_release(tmp_path, "0.2.0")
    put_release(tmp_path, "0.1.1")
    assert S.find(S.list_store(str(tmp_path)), typed).version == "0.2.0"


def test_unknown_version_is_not_found(tmp_path):
    put_release(tmp_path, "0.2.0")
    assert S.find(S.list_store(str(tmp_path)), "0.2.1") is None


def test_listing_problems_are_read_not_fatal(tmp_path):
    put_release(tmp_path, "0.2.0", manifest=False)
    put_release(tmp_path, "0.1.1", manifest="{not json")
    rels = {r.version: r for r in S.list_store(str(tmp_path))}
    assert rels["0.2.0"].problem == "no manifest" and "unreadable" in rels["0.1.1"].problem


# ---- acceptance ---------------------------------------------------------------------------------------------------

def accept(tmp_path, version="0.2.0", host=1, **kw):
    d, data = put_release(tmp_path, version, **kw)
    return S.accept_release(S.Release(str(tmp_path), kw.get("folder") or version), host), data


def refused(tmp_path, version="0.2.0", host=1, **kw):
    """The Refused of a store entry made with put_release(**kw): .kinds (the contract's words), .fields, .what."""
    with pytest.raises(S.Refused) as e:
        accept(tmp_path, version, host, **kw)
    assert e.value.what
    return e.value


def test_accepted(tmp_path):
    img, data = accept(tmp_path)
    sha = hashlib.sha256(data).hexdigest()
    assert img["sha"] == sha and img["short"] == "%s...%s" % (sha[:8], sha[-8:]) and img["version"] == "0.2.0"
    assert img["build"] == "%s-hw" % elf_sha_for("0.2.0").hex()[:16] and img["size"] == len(data)
    assert os.path.isabs(img["path"]) and img["path"].endswith(os.path.join("0.2.0", "m80fw.bin"))


def test_unknown_manifest_keys_are_ignored(tmp_path):
    accept(tmp_path, source={"commit": "a" * 40, "proof": "checkout"}, extra_key=[1, 2])


def test_manifest_missing(tmp_path):
    e = refused(tmp_path, manifest=False)
    assert e.kinds == ["manifest_missing"] and "no manifest" in e.what


def test_manifest_unreadable(tmp_path):
    e = refused(tmp_path, manifest="{oops")
    assert e.kinds == ["manifest_mismatch"] and e.fields == ["json"]


@pytest.mark.parametrize("key", S.REQUIRED)
def test_manifest_key_missing(tmp_path, key):
    m = manifest_of(image_for("0.2.0"))
    del m[key]
    e = refused(tmp_path, manifest=m)
    assert e.kinds == ["manifest_mismatch"] and e.fields == [key]


def test_manifest_other_version_of_the_format(tmp_path):
    e = refused(tmp_path, v=2)
    assert e.kinds == ["manifest_mismatch"] and e.fields == ["v"]


def test_wrong_sha(tmp_path):
    data = image_for("0.2.0")
    e = refused(tmp_path, data=data, manifest=manifest_of(data, sha256="0" * 64))
    assert e.fields == ["sha256"] and "the file was changed or damaged" in e.what


def test_sha_is_compared_exactly(tmp_path):
    data = image_for("0.2.0")
    m = manifest_of(data)
    e = refused(tmp_path, data=data, manifest=dict(m, sha256=m["sha256"].upper()))
    assert e.fields == ["sha256"]


def test_file_changed_after_the_manifest(tmp_path):
    data = image_for("0.2.0")
    m = manifest_of(data)
    other = bytearray(data)
    other[-1] ^= 1                                                     # same size, one bit of the appended hash
    e = refused(tmp_path, data=bytes(other), manifest=m)
    assert e.kinds == ["image_invalid"] and "not a valid firmware image" in e.what


def test_wrong_size(tmp_path):
    e = refused(tmp_path, size=12345)
    assert e.kinds == ["manifest_mismatch"] and e.fields == ["size"] and "changed or damaged" in e.what


def test_truncated_image(tmp_path):
    data = image_for("0.2.0")
    m = manifest_of(data)
    cut = data[:-100]
    assert refused(tmp_path, data=cut, manifest=m).kinds == ["image_invalid"]
    # a manifest made for the truncated bytes does not help: it is not a valid image
    m2 = dict(m, sha256=hashlib.sha256(cut).hexdigest(), size=len(cut))
    assert refused(tmp_path / "b", data=cut, manifest=m2).kinds == ["image_invalid"]


def test_version_mismatch(tmp_path):
    data = image_for("0.2.0")
    e = refused(tmp_path, data=data, manifest=manifest_of(data, version="0.2.1"))
    assert e.kinds == ["manifest_mismatch"] and e.fields == ["version"]


def test_build_mismatch(tmp_path):
    data = image_for("0.2.0")
    e = refused(tmp_path, data=data, manifest=manifest_of(data, build="1" * 16 + "-hw"))
    assert e.fields == ["build"]


def test_several_fields_in_one_refusal(tmp_path):
    data = image_for("0.2.0")
    e = refused(tmp_path, data=data, manifest=manifest_of(data, version="9.9.9", size=1, chip_id=9))
    assert e.kinds == ["manifest_mismatch"] and e.fields == ["version", "size", "chip_id"]


def test_test_profile_in_the_manifest(tmp_path):
    e = refused(tmp_path, profile="test")
    assert e.kinds == ["image_profile"] and "'test' profile" in e.what and "TEST build" in e.what


def test_test_build_marker_in_the_image(tmp_path):
    e = refused(tmp_path, data=image_for("0.2.0", extra=b"W (%lu) %s: debug hook: %s at stage %d\0"))
    assert e.kinds == ["image_test_build"] and "crash-injection TEST build" in e.what


@pytest.mark.parametrize("kw,kinds", [
    (dict(chip=0x09), ["image_chip"]),
    (dict(freq_nibble=0xF), ["image_flash_header"]),
    (dict(flash_nibble=4), ["image_flash_header"]),
    (dict(mode=0), ["image_flash_header"]),
    (dict(mode=0, freq_nibble=0xF), ["image_flash_header"]),             # one refusal for the rule
    (dict(min_rev=200), ["image_revision"]),                             # the store's own: v1.3, as preflight
    (dict(project=b"smartKeyboard"), ["image_project", "manifest_mismatch"]),   # as the contract's stock_project
    (dict(version=b"0.2"), ["image_version"]),
    (dict(elf_sha=bytes(32)), ["image_invalid"]),                        # no build id
])
def test_preflights_image_checks_still_run(tmp_path, kw, kinds):
    """Each with a manifest made from the same bytes: the manifest does not excuse the image."""
    version = kw.pop("version", b"0.2.0").decode()
    data = image_for(version, **kw)
    e = refused(tmp_path, version=version, data=data, folder="0.2.0")
    assert [k for k in e.kinds if k != "store_folder"] == kinds, (e.kinds, e.what)


def test_too_large_for_the_slot(tmp_path):
    e = refused(tmp_path, data=bytes(0x500001), manifest=False)
    assert e.kinds == ["image_too_large"] and "more than the app slot" in e.what


def test_proto_must_be_the_hosts(tmp_path):
    e = refused(tmp_path, host=1, proto=2)
    assert e.kinds == ["image_proto"] and "speaks protocol 2, the service tools speak 1" in e.what


def test_unknown_host_proto_refuses(tmp_path):
    assert refused(tmp_path, host=None).kinds == ["image_proto"]


def test_folder_must_hold_its_version(tmp_path):
    e = refused(tmp_path, data=image_for("0.1.1"), folder="0.2.0")
    assert e.kinds == ["store_folder"] and "folder 0.2.0 holds version 0.1.1" in e.what


def test_verdicts_explain_a_refusal(tmp_path):
    with pytest.raises(S.Refused) as e:
        accept(tmp_path, data=image_for("0.2.0", freq_nibble=0xF))
    names = [v.name for v in e.value.verdicts]
    assert "image format" in names and "header flash frequency" in names


# ---- the store committed in this repository ----------------------------------------------------------------------

KNOWN = {"0.3.0": ("c137984d9285c0e13e0568ef1e0bf76c77136a665a9460d74e2bea21962f716e", "34749245f6453618-hw",
                   "checkout"),
         "0.2.0": ("89c79867d03eb52c908d1a9d51617c38d640fbd6f3e9e31fac8296b354a553b9", "19bfab45d36c244b-hw",
                   "checkout"),
         "0.1.1": ("e794d72697757ec5da09369bfdf5e36667e54ef0ccf510dd74ef9e50022d8b77", "70e208be3c989358-hw", "tag")}


def test_the_committed_store_is_accepted():
    rels = S.list_store(os.path.join(REPO, S.STORE))
    versions = [r.version for r in rels]
    assert versions == sorted(versions, key=lambda v: tuple(int(x) for x in v.split(".")), reverse=True)
    assert {"0.3.0", "0.2.0", "0.1.1"} <= set(versions)
    for r in rels:
        img = S.accept_release(r, S.host_proto(REPO))
        src = r.manifest["source"]
        assert len(src["commit"]) == 40 and src["proof"] in ("checkout", "tag")
        if r.version in KNOWN:
            sha, build, proof = KNOWN[r.version]
            assert (img["sha"], img["build"], src["proof"]) == (sha, build, proof)
        if src["proof"] == "tag":
            assert src["tag"] == "fw-%s" % r.version
        p = subprocess.run(["git", "-C", REPO, "cat-file", "-e", src["commit"] + "^{commit}"], capture_output=True)
        assert p.returncode == 0, "the source commit of %s is in this repository" % r.version


def test_the_store_readme_explains_the_import():
    text = open(os.path.join(REPO, "releases", "README.md")).read()
    for needle in ("scripts/update.sh", "scripts/release-firmware.sh", "--import-build-dir", "--replace", "fw-0.1.1",
                   "never flashed"):
        assert needle in text, needle
    assert json.load(open(os.path.join(REPO, S.STORE, "0.1.1", S.MANIFEST)))["source"]["proof"] == "tag"


# ---- the contract's own cases (docs/contracts/fw-update/fixtures/image_cases.json: I1-I8 as data) ---------------------

FIXTURES = os.path.join(REPO, "docs", "contracts", "fw-update", "fixtures")


def image_cases():
    return json.load(open(os.path.join(FIXTURES, "image_cases.json")))


@pytest.mark.parametrize("case", [c["name"] for c in image_cases()["cases"]])
def test_the_contracts_image_cases(tmp_path, case):
    """The store accepts and refuses exactly as the contract's rules, with its refusal kinds in order and the keys a
    manifest_mismatch names; the store's own extra refusals (image_revision, store_folder) come after them."""
    import base64
    data = image_cases()
    c = next(x for x in data["cases"] if x["name"] == case)
    img, man = tmp_path / data["constants"]["file_name"], tmp_path / (data["constants"]["file_name"] + ".json")
    if "image_b64" in c:
        img.write_bytes(base64.b64decode(c["image_b64"]))
    elif "zeros" in c.get("recipe", {}):
        img.write_bytes(bytes(c["recipe"]["zeros"]))
    if "manifest_text" in c:
        man.write_text(c["manifest_text"])
    elif c.get("manifest") is not None:
        man.write_text(json.dumps(c["manifest"]))
    exp = c["expected"]
    try:
        got = S.accept(str(img), str(man), data["constants"]["proto"])
    except S.Refused as e:
        assert [k for k in e.kinds if k in S.CONTRACT_KINDS] == exp["refusals"], (e.kinds, e.what)
        assert set(e.kinds) - set(S.CONTRACT_KINDS) == set(), e.kinds          # these images allow v1.3
        if "manifest_fields" in exp:
            assert e.fields == exp["manifest_fields"]
        assert e.what
        return
    assert exp["refusals"] == [], "accepted, but the contract refuses %s" % exp["refusals"]
    acc = exp["accepted"]
    assert (got["version"], got["build"], got["sha"], got["size"]) == (acc["version"], acc["build"], acc["sha256"],
                                                                       acc["size"])
    assert (got["manifest"]["rev_min"], got["manifest"]["rev_max"]) == (acc["rev_min"], acc["rev_max"])


def test_the_required_keys_are_the_contracts():
    assert list(S.REQUIRED) == image_cases()["constants"]["manifest_required"]
    assert S.BUILD_RE.pattern == image_cases()["constants"]["build_re"].strip("^$")


# ---- strict version names; regular files only, bounded reads -------------------------------------------------------

@pytest.mark.parametrize("v", ["00.1.0", "0.01.0", "0.1.01", " 0.1.0", "0.1.0 ", "0.1.0\n", "٠.١.٢",
                               "0.1", "0.1.0.0", "0.1.0-dev", "+0.1.0", ""])
def test_version_names_are_strict(v):
    assert S.version_key(v) is None


def test_version_names_that_parse():
    assert S.version_key("0.0.0") == (0, 0, 0) and S.version_key("10.20.30") == (10, 20, 30)
    assert S.version_key(None) is None


def test_odd_folder_names_are_not_releases(tmp_path):
    put_release(tmp_path, "0.2.0")
    os.makedirs(tmp_path / "0.02.0")
    os.makedirs(tmp_path / "0.2.0 ")
    assert [r.version for r in S.list_store(str(tmp_path))] == ["0.2.0"]


def test_a_descriptor_version_with_a_leading_zero_is_refused(tmp_path):
    data = image_for("0.02.0")
    assert "image_version" in refused(tmp_path, version="0.02.0", data=data, folder="0.2.0").kinds


def test_a_fifo_image_is_refused_without_opening_it(tmp_path):
    d, data = put_release(tmp_path, "0.2.0")
    img = os.path.join(d, "m80fw.bin")
    os.unlink(img)
    os.mkfifo(img)                                    # opening it for reading would wait forever
    with pytest.raises(S.Refused) as e:
        S.accept_release(S.Release(str(tmp_path), "0.2.0"), 1)
    assert e.value.kinds == ["image_unreadable"] and "not a regular file" in e.value.what
    assert "not a regular file" in S.Release(str(tmp_path), "0.2.0").problem


def test_a_fifo_manifest_is_refused_without_opening_it(tmp_path):
    d, data = put_release(tmp_path, "0.2.0", manifest=False)
    os.mkfifo(os.path.join(d, "m80fw.bin.json"))
    r = S.Release(str(tmp_path), "0.2.0")              # listing does not hang either
    assert "not a regular file" in r.problem
    with pytest.raises(S.Refused) as e:
        S.accept_release(r, 1)
    assert e.value.kinds == ["manifest_mismatch"] and e.value.fields == ["json"]


def test_a_symlink_to_a_regular_file_is_followed(tmp_path):
    d, data = put_release(tmp_path / "real", "0.2.0")
    os.makedirs(tmp_path / "store" / "0.2.0")
    for f in ("m80fw.bin", "m80fw.bin.json"):
        os.symlink(os.path.join(d, f), tmp_path / "store" / "0.2.0" / f)
    assert S.accept_release(S.Release(str(tmp_path / "store"), "0.2.0"), 1)["size"] == len(data)


def test_never_reads_more_than_the_slot(tmp_path, monkeypatch):
    """A file that has grown past the slot since its size was read: at most slot + 1 bytes are read, then refused."""
    big = tmp_path / "m80fw.bin"
    big.write_bytes(bytes(0x500000 + 4096))
    real = S._stat

    class Small:
        def __init__(self, st):
            self.st_mode, self.st_size = st.st_mode, 1000
    monkeypatch.setattr(S, "_stat", lambda p: Small(real(p)))
    reads = []
    import builtins
    real_open = builtins.open

    def spy(path, mode="r", *a, **k):
        f = real_open(path, mode, *a, **k)
        if str(path) == str(big):
            orig = f.read
            f.read = lambda n=-1: (reads.append(n), orig(n))[1]
        return f
    monkeypatch.setattr(builtins, "open", spy)
    with pytest.raises(S.Refused) as e:
        S.accept(str(big), str(tmp_path / "m80fw.bin.json"), 1)
    assert e.value.kinds == ["image_too_large"] and reads == [0x500000 + 1]


def test_a_huge_manifest_is_not_read_whole(tmp_path):
    d, data = put_release(tmp_path, "0.2.0", manifest=" " * (S.MANIFEST_MAX + 10) + "{}")
    with pytest.raises(S.Refused) as e:
        S.accept_release(S.Release(str(tmp_path), "0.2.0"), 1)
    assert e.value.fields == ["json"]
