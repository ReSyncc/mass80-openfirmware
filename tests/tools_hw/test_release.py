"""scripts/release-firmware.sh (hw_release.py): a finished hw build into releases/firmware/<version>/, and its
refusals; --import-build-dir for a build whose checkout has moved on. In throw-away git checkouts around
test_preflight's fake build (store_world.GitBuild). Nothing touches a device."""
import os
import time

import pytest

import hw_release as R
import hw_store as S
from store_world import GitBuild, age, git
from test_preflight import GOOD_SDKCONFIG


def release(repo, *args):
    out = []
    rc = R.main(list(args), out=out.append, repo=str(repo))
    return rc, "\n".join(out)


def store_entry(repo, version):
    return S.Release(os.path.join(str(repo), S.STORE), version)


# ---- the normal path -------------------------------------------------------------------------------------------------

def test_releases_a_clean_build(tmp_path):
    b = GitBuild(tmp_path, version="0.2.0")
    commits = git(b.repo, "rev-list", "--count", "HEAD")
    rc, out = release(b.repo, str(b.dir))
    assert rc == R.EXIT_OK, out
    r = store_entry(b.repo, "0.2.0")
    img = S.accept_release(r, 1)
    assert open(r.image, "rb").read() == b.image and img["build"] == "%s-hw" % b.elf_sha.hex()[:16]
    src = r.manifest["source"]
    assert (src["commit"], src["proof"]) == (b.commit, "checkout") and set(src) == {"commit", "proof", "note",
                                                                                       "proto_from"}
    assert "checkout's firmware/components/services/hello_codec.c" in src["proto_from"]
    assert r.manifest["made_by"].startswith("tools/hw/preflight.sh")
    assert "RELEASED: m80fw 0.2.0 (build %s" % img["build"] in out
    assert "  git add releases/firmware/0.2.0" in out and 'git commit -m "releases: m80fw 0.2.0' in out
    assert "  git tag fw-0.2.0 %s" % b.commit in out
    assert git(b.repo, "rev-list", "--count", "HEAD") == commits                 # it does not commit
    assert "?? releases/" in git(b.repo, "status", "--porcelain")


def test_default_build_dir_is_firmware_build_hw(tmp_path):
    b = GitBuild(tmp_path)
    rc, out = release(b.repo)
    assert rc == R.EXIT_OK, out


def test_a_build_in_another_checkout_goes_into_this_store(tmp_path):
    a = GitBuild(tmp_path / "a")
    store_repo = tmp_path / "b"
    git(tmp_path, "clone", "-q", str(a.repo), str(store_repo))
    rc, out = release(store_repo, str(a.dir))
    assert rc == R.EXIT_OK, out
    assert S.accept_release(store_entry(store_repo, "0.2.0"), 1) and not (a.repo / "releases").exists()
    assert "the clean checkout %s" % os.path.realpath(a.repo) in out


def test_nothing_is_written_into_the_build_directory(tmp_path):
    b = GitBuild(tmp_path)
    before = sorted(os.listdir(b.dir)), {f: os.path.getmtime(b.dir / f) for f in os.listdir(b.dir)}
    assert release(b.repo, str(b.dir))[0] == R.EXIT_OK
    assert (sorted(os.listdir(b.dir)), {f: os.path.getmtime(b.dir / f) for f in os.listdir(b.dir)}) == before


# ---- refusals ----------------------------------------------------------------------------------------------------------

def refused(repo, *args):
    rc, out = release(repo, *args)
    assert rc == R.EXIT_REFUSED, out
    assert "Nothing was written to the store." in out
    assert not os.path.exists(os.path.join(str(repo), S.STORE)) or "exists already" in out
    return out


def test_refuses_a_modified_tracked_file(tmp_path):
    b = GitBuild(tmp_path)
    p = b.repo / "host" / "crates" / "m80-proto" / "src" / "lib.rs"
    p.write_text(p.read_text() + "// edit\n")
    age([p])
    assert "is not clean" in refused(b.repo, str(b.dir))


def test_refuses_an_untracked_file_under_firmware(tmp_path):
    b = GitBuild(tmp_path)
    p = b.repo / "firmware" / "main" / "new.c"
    p.write_text("int x;\n")
    age([p])
    assert "is not clean" in refused(b.repo, str(b.dir)) and "firmware/main/new.c" in refused(b.repo, str(b.dir))


def test_untracked_elsewhere_and_changes_under_releases_are_not_dirt(tmp_path):
    b = GitBuild(tmp_path)
    (b.repo / "notes.txt").write_text("scratch\n")
    assert release(b.repo, str(b.dir))[0] == R.EXIT_OK


def test_refuses_a_version_other_than_project_ver(tmp_path):
    b = GitBuild(tmp_path, version="0.2.0", project_ver="0.3.0")
    out = refused(b.repo, str(b.dir))
    assert "the image is version 0.2.0, but PROJECT_VER is 0.3.0" in out


def test_refuses_the_test_build(tmp_path):
    b = GitBuild(tmp_path, sdkconfig=GOOD_SDKCONFIG.replace("# CONFIG_M80_SAFEMODE_DEBUG is not set",
                                                            "CONFIG_M80_SAFEMODE_DEBUG=y"))
    out = refused(b.repo, str(b.dir))
    assert "DO NOT FLASH" in out and "CRASH-INJECTION" in out


def test_refuses_a_build_older_than_its_sources(tmp_path):
    b = GitBuild(tmp_path)
    future = time.time() + 60
    os.utime(b.repo / "firmware" / "main" / "main.c", (future, future))      # same content: git says clean
    out = refused(b.repo, str(b.dir))
    assert "sources newer than the image" in out


def test_refuses_a_build_of_another_elf(tmp_path):
    assert "image belongs to this build" in refused(GitBuild(tmp_path, elf_match=False).repo)


def test_refuses_without_a_build(tmp_path):
    b = GitBuild(tmp_path)
    os.unlink(b.dir / "m80fw.bin")
    assert "build it first" in refused(b.repo, str(b.dir))


def test_refuses_outside_git(tmp_path):
    from test_preflight import Build
    b = Build(tmp_path)
    assert "not inside a git checkout" in refused(b.repo, str(b.dir))


def test_never_overwrites_without_replace(tmp_path):
    b = GitBuild(tmp_path)
    assert release(b.repo, str(b.dir))[0] == R.EXIT_OK
    first = open(store_entry(b.repo, "0.2.0").image, "rb").read()
    out = refused(b.repo, str(b.dir))
    assert "releases/firmware/0.2.0 exists already" in out and "never flashed" in out and "--replace" in out
    from store_world import put_release
    put_release(os.path.join(str(b.repo), S.STORE), "0.2.0")              # another (unflashed) build is in the store
    rc, out = release(b.repo, "--replace", str(b.dir))
    assert rc == R.EXIT_OK and "Replacing" in out and "never flashed" in out
    assert open(store_entry(b.repo, "0.2.0").image, "rb").read() == first


def test_refuses_when_the_versions_tag_is_another_commit(tmp_path):
    b = GitBuild(tmp_path)
    git(b.repo, "tag", "fw-0.2.0")
    (b.repo / "README").write_text("later\n")
    git(b.repo, "add", "README")
    git(b.repo, "commit", "-q", "-m", "later")
    out = refused(b.repo, str(b.dir))
    assert "the tag fw-0.2.0 exists and points at" in out and "new version" in out


def test_a_tag_on_this_commit_is_fine_and_not_suggested_again(tmp_path):
    b = GitBuild(tmp_path)
    git(b.repo, "tag", "fw-0.2.0")
    rc, out = release(b.repo, str(b.dir))
    assert rc == R.EXIT_OK and "git tag" not in out


def test_expect_sha256(tmp_path):
    b = GitBuild(tmp_path)
    assert "does not start with" in refused(b.repo, "--expect-sha256", "00000000", str(b.dir))


# ---- --import-build-dir ------------------------------------------------------------------------------------------------

def moved_on(b, version="0.2.0"):
    """Tag the build's commit fw-<version>, then move the checkout on (newer sources, the next PROJECT_VER), as the
    session folder was moved from 0.1.1 to 0.2.0."""
    git(b.repo, "tag", "fw-%s" % version)
    (b.repo / "firmware" / "CMakeLists.txt").write_text('set(PROJECT_VER "9.9.9")\n')
    future = time.time() + 60
    os.utime(b.repo / "firmware" / "CMakeLists.txt", (future, future))
    git(b.repo, "commit", "-q", "-am", "next")


def test_import_a_moved_on_build_by_its_tag(tmp_path):
    b = GitBuild(tmp_path, version="0.1.1")
    moved_on(b, "0.1.1")
    out = refused(b.repo, str(b.dir))                                             # the normal path: rightly no
    assert "sources newer than the image" in out
    rc, out = release(b.repo, "--import-build-dir", str(b.dir), "--tag", "fw-0.1.1")
    assert rc == R.EXIT_OK, out
    r = store_entry(b.repo, "0.1.1")
    assert S.accept_release(r, 1)["build"] == "%s-hw" % b.elf_sha.hex()[:16]
    src = r.manifest["source"]
    assert (src["commit"], src["tag"], src["proof"]) == (b.commit, "fw-0.1.1", "tag")
    assert "not proven by the checkout" in src["note"] and "--import-build-dir" in r.manifest["made_by"]
    assert "the tag's" in src["proto_from"] and "not proven by the build" in src["proto_from"]
    assert "from the tag fw-0.1.1, not proven by a checkout" in out and "git tag" not in out


@pytest.mark.parametrize("kw,needle", [
    (dict(elf_match=False), "image belongs to this build"),
    (dict(sdkconfig=GOOD_SDKCONFIG.replace("# CONFIG_M80_SAFEMODE_DEBUG is not set", "CONFIG_M80_SAFEMODE_DEBUG=y")),
     "CRASH-INJECTION"),
    (dict(defaults="sdkconfig.defaults"), "build profile"),
    (dict(sdkconfig=GOOD_SDKCONFIG.replace('FLASHFREQ="40m"', 'FLASHFREQ="80m"')), "CONFIG_ESPTOOLPY_FLASHFREQ"),
])
def test_import_still_checks_the_build_directory(tmp_path, kw, needle):
    b = GitBuild(tmp_path, version="0.1.1", **kw)
    moved_on(b, "0.1.1")
    assert needle in refused(b.repo, "--import-build-dir", str(b.dir), "--tag", "fw-0.1.1")


def test_import_refuses_a_tag_of_another_version(tmp_path):
    b = GitBuild(tmp_path, version="0.1.1")
    git(b.repo, "tag", "fw-0.1.2")
    out = refused(b.repo, "--import-build-dir", str(b.dir), "--tag", "fw-0.1.2")
    assert "its tag would be fw-0.1.1, not fw-0.1.2" in out


def test_import_refuses_when_project_ver_at_the_tag_differs(tmp_path):
    b = GitBuild(tmp_path, version="0.1.1", project_ver="0.1.0")
    git(b.repo, "tag", "fw-0.1.1")
    assert "PROJECT_VER is 0.1.0 at fw-0.1.1" in refused(b.repo, "--import-build-dir", str(b.dir), "--tag",
                                                          "fw-0.1.1")


def test_import_refuses_an_unknown_tag_or_none(tmp_path):
    b = GitBuild(tmp_path, version="0.1.1")
    assert "is not known" in refused(b.repo, "--import-build-dir", str(b.dir), "--tag", "fw-0.1.1")
    assert "needs --tag" in refused(b.repo, "--import-build-dir", str(b.dir))


def test_import_refuses_a_sha_it_was_not_told(tmp_path):
    b = GitBuild(tmp_path, version="0.1.1")
    git(b.repo, "tag", "fw-0.1.1")
    assert "does not start with" in refused(b.repo, "--import-build-dir", str(b.dir), "--tag", "fw-0.1.1",
                                            "--expect-sha256", "deadbeef")


def test_import_needs_the_hello_proto_at_the_tag(tmp_path):
    b = GitBuild(tmp_path, version="0.1.1")
    hello = b.repo / "firmware" / "components" / "services" / "hello_codec.c"
    hello.write_text("/* no literal */\n")
    age([hello])
    git(b.repo, "commit", "-q", "-am", "no proto")
    git(b.repo, "tag", "fw-0.1.1")
    assert "HELLO protocol version was not found" in refused(b.repo, "--import-build-dir", str(b.dir), "--tag",
                                                              "fw-0.1.1")


def test_the_options_do_not_mix(tmp_path):
    b = GitBuild(tmp_path)
    with pytest.raises(SystemExit):
        R.main([str(b.dir), "--import-build-dir", str(b.dir)], out=lambda s: None, repo=str(b.repo))
    with pytest.raises(SystemExit):
        R.main(["--tag", "fw-0.2.0"], out=lambda s: None, repo=str(b.repo))


def test_the_store_readme_and_help_say_replace_is_for_unflashed_builds():
    assert "never flashed" in R.REPLACE_NOTE
    sh = open(os.path.join(os.path.dirname(R.__file__), "..", "..", "scripts", "release-firmware.sh")).read()
    assert "never" in sh and "--replace" in sh and "flashed" in sh


# ---- the copy into the store is verified, and a failure leaves nothing behind ------------------------------------------

def corrupt_copy(monkeypatch):
    import shutil as _sh
    real = _sh.copyfileobj

    def bad(src, dst, *a, **k):
        real(src, dst, *a, **k)
        dst.write(b"\0")                                                      # one byte too many
    monkeypatch.setattr(R.shutil, "copyfileobj", bad)


def test_a_bad_copy_fails_and_leaves_no_folder(tmp_path, monkeypatch):
    b = GitBuild(tmp_path)
    corrupt_copy(monkeypatch)
    rc, out = release(b.repo, str(b.dir))
    assert rc == R.EXIT_FAILED and "FAILED: could not write the release" in out and "SHA-256" in out
    assert not os.path.exists(os.path.join(str(b.repo), S.STORE, "0.2.0"))


def test_a_bad_copy_under_replace_keeps_the_old_release(tmp_path, monkeypatch):
    b = GitBuild(tmp_path)
    assert release(b.repo, str(b.dir))[0] == R.EXIT_OK
    d = os.path.join(str(b.repo), S.STORE, "0.2.0")
    before = {f: open(os.path.join(d, f), "rb").read() for f in os.listdir(d)}
    corrupt_copy(monkeypatch)
    rc, out = release(b.repo, "--replace", str(b.dir))
    assert rc == R.EXIT_FAILED
    assert {f: open(os.path.join(d, f), "rb").read() for f in os.listdir(d)} == before    # same files, no temp
    assert S.accept_release(store_entry(b.repo, "0.2.0"), 1)



def test_replace_with_the_same_bytes_only_rewrites_the_manifest(tmp_path):
    b = GitBuild(tmp_path)
    assert release(b.repo, str(b.dir))[0] == R.EXIT_OK
    rc, out = release(b.repo, "--replace", str(b.dir))
    assert rc == R.EXIT_OK and "Same image as in" in out and "only its manifest is written again" in out
    assert "never flashed" not in out
