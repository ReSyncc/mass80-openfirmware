#!/usr/bin/env python3
"""hw_release.py (scripts/release-firmware.sh): put a finished hw build into the release store,
releases/firmware/<version>/m80fw.bin and its manifest m80fw.bin.json, from which scripts/update.sh installs it.

  scripts/release-firmware.sh [--replace] [BUILD_DIR]
      BUILD_DIR (default firmware/build-hw of this checkout) may be in another checkout of this repository (a
      worktree): the checks run against the checkout that holds it; the release is written to this checkout's
      releases/. Refused unless: the checkout is clean (no modified tracked file outside releases/, nothing untracked
      under firmware/ or ref/components), preflight passes (tools/hw/hw_preflight.check, every check: the image, the
      ELF beside it, sdkconfig, the hw profile and not the test build, no source newer than the image), the image's
      version equals PROJECT_VER in that checkout's firmware/CMakeLists.txt, its commit is known here, and a tag
      fw-<version>, if there is one, points at it. The manifest is preflight's (hw_preflight.manifest_for) plus
      "source": the checkout's HEAD, proven by the checkout (clean, nothing newer than the image).

  scripts/release-firmware.sh --import-build-dir DIR --tag fw-X.Y.Z [--expect-sha256 PREFIX] [--replace]
      For a build directory whose checkout has moved on (preflight's "sources newer" and "checkout now" can no longer
      say anything about it). Every check that the build directory can answer by itself still runs (the same
      hw_preflight.check without its two checkout rows: the image, ELF SHA-256 in the image = the ELF beside it,
      sdkconfig facts, the hw profile, not the test build, sdkconfig older than the image); the version must be
      PROJECT_VER at the tag and the tag must be named fw-<version>. The manifest's "source" says the commit is the
      tag's, not proven by a checkout ("proof": "tag").

A version already in the store is never replaced without --replace, and --replace is only for a build that was never
flashed: a version that has been on the keyboard keeps its bytes forever (bump PROJECT_VER instead). Nothing is
committed; the git lines to do it are printed. Reads the build directory only; writes only releases/firmware/<version>/.
Exit codes: 0 released, 1 failed (could not write), 2 refused.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import hw_preflight as P  # noqa: E402
import hw_store as S  # noqa: E402
from hw_report import STOP  # noqa: E402

EXIT_OK, EXIT_FAILED, EXIT_REFUSED = 0, 1, 2
PROJECT_VER_RE = re.compile(r'set\(\s*PROJECT_VER\s+"([^"]+)"\s*\)')
CMAKE = "firmware/CMakeLists.txt"
REPLACE_NOTE = ("Only a build that was never flashed may be replaced (--replace). A version that has been on the "
                "keyboard keeps its bytes: give the new build a new version (PROJECT_VER in firmware/CMakeLists.txt).")


class Refused(Exception):
    pass


def git(cwd, *args):
    """git, read-only: --no-optional-locks, so not even the index's stat cache is written (the checkout may be
    someone else's)."""
    try:
        p = subprocess.run(["git", "--no-optional-locks", "-C", cwd] + list(args), capture_output=True, text=True,
                           env=dict(os.environ, GIT_OPTIONAL_LOCKS="0", LC_ALL="C"))
    except OSError as e:
        return 127, "", str(e)
    return p.returncode, p.stdout, p.stderr


def project_ver(text):
    m = PROJECT_VER_RE.search(text or "")
    return m.group(1) if m else None


def check_clean(checkout):
    rc, out, err = git(checkout, "status", "--porcelain", "--untracked-files=no", "--", ".", ":(exclude)releases")
    if rc != 0:
        raise Refused("git status failed in %s: %s" % (checkout, err.strip()))
    rc2, out2, err2 = git(checkout, "status", "--porcelain", "--untracked-files=all", "--", "firmware",
                          os.path.join("ref", "components"))
    if rc2 != 0:
        raise Refused("git status failed in %s: %s" % (checkout, err2.strip()))
    dirty = [ln for ln in out.splitlines() if ln.strip()]
    dirty += [ln for ln in out2.splitlines() if ln.startswith("??")]
    if dirty:
        raise Refused("the checkout %s is not clean (%d change(s): %s): commit or discard them, rebuild "
                      "(firmware/build.sh hw), then release" % (checkout, len(dirty), "; ".join(
                          ln.strip() for ln in dirty[:5]) + (" ..." if len(dirty) > 5 else "")))


def preflight(build_dir, repo, env, checkout):
    info = {}
    vs, sha, _test = P.check(build_dir, repo, env, info, checkout=checkout)
    stops = [v for v in vs if v.level == STOP]
    if stops or not sha:
        lines = ["%s: %s%s" % (v.name, v.value or "-", (" (%s)" % v.meaning) if v.meaning else "") for v in stops]
        raise Refused("preflight says DO NOT FLASH THIS IMAGE:\n  " + "\n  ".join(lines or ["no image"]) +
                      "\n  (tools/hw/preflight.sh %s shows every check)" % build_dir)
    if not str(info.get("build", "")).endswith("-hw"):
        raise Refused("not a hw-profile build (build id %s)" % info.get("build"))
    return info, sha


def store_write(store_root, version, image_path, manifest, replace, out):
    """Copy the image and write its manifest into store_root/<version>/. Both go to temporary files first; the copy's
    SHA-256 must be the manifest's (the bytes preflight checked) before either is renamed into place. On any failure
    the temporary files are removed, a folder this call made is removed again if it stays empty, and a release that
    --replace was replacing is left as it was."""
    dest = os.path.join(store_root, version)
    existed = os.path.exists(dest)
    if existed:
        if not replace:
            raise Refused("%s exists already. %s" % (os.path.join(S.STORE, version), REPLACE_NOTE))
        old = S.Release(store_root, version)
        if old.sha256 == manifest["sha256"]:
            out("Same image as in %s (sha256 %s): only its manifest is written again." % (dest, manifest["sha256"][:16]))
        else:
            out("Replacing %s (was build %s, sha256 %s): --replace, for a build that was never flashed." % (
                dest, old.build or "?", (old.sha256 or "?")[:16]))
    os.makedirs(dest, exist_ok=True)
    tmps = []
    try:
        fd, tmp_img = tempfile.mkstemp(prefix="." + S.IMAGE + ".", suffix=".tmp", dir=dest)
        tmps.append(tmp_img)
        h = hashlib.sha256()
        with os.fdopen(fd, "wb") as f, open(image_path, "rb") as src:
            shutil.copyfileobj(src, f)
            f.flush()
            os.fsync(f.fileno())
        with open(tmp_img, "rb") as f:                       # what is on disk now, not what was meant to be
            for block in iter(lambda: f.read(1 << 20), b""):
                h.update(block)
        if h.hexdigest() != manifest["sha256"]:
            raise OSError("the copy's SHA-256 %s is not the image's %s (the build changed, or the copy failed)" % (
                h.hexdigest(), manifest["sha256"]))
        fd, tmp_man = tempfile.mkstemp(prefix="." + S.MANIFEST + ".", suffix=".tmp", dir=dest)
        tmps.append(tmp_man)
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            f.write(json.dumps(manifest, indent=1) + "\n")
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp_img, os.path.join(dest, S.IMAGE))     # two renames in one directory: nothing can be
        os.replace(tmp_man, os.path.join(dest, S.MANIFEST))  # half-written; only the pair could be split by a crash
    except BaseException:
        for t in tmps:
            if os.path.exists(t):
                os.unlink(t)                                 # our own temporary files only
        if not existed:
            try:
                os.rmdir(dest)                               # only if still empty
            except OSError:
                pass
        raise
    try:
        dfd = os.open(dest, os.O_RDONLY)
        try:
            os.fsync(dfd)
        finally:
            os.close(dfd)
    except OSError:
        pass
    return dest


def release(a, out, repo=REPO):
    store_root = os.path.join(repo, S.STORE)
    if a.import_build_dir:
        bdir = os.path.abspath(a.import_build_dir)
        if not a.tag:
            raise Refused("--import-build-dir needs --tag fw-<version>: the commit the build was made from")
        rc, commit, err = git(repo, "rev-parse", "--verify", "--quiet", a.tag + "^{commit}")
        commit = commit.strip()
        if rc != 0 or not commit:
            raise Refused("the tag %s is not known in %s" % (a.tag, repo))
        rc, cm, _ = git(repo, "show", "%s:%s" % (a.tag, CMAKE))
        want_ver = project_ver(cm) if rc == 0 else None
        if not want_ver:
            raise Refused("no PROJECT_VER in %s at %s" % (CMAKE, a.tag))
        if not os.path.isfile(os.path.join(bdir, P.IMAGE_NAME)):
            raise Refused("no %s in %s" % (P.IMAGE_NAME, bdir))
        info, sha = preflight(bdir, os.path.dirname(bdir), {}, checkout=False)
        rc, hello, _ = git(repo, "show", "%s:%s" % (a.tag, P.HELLO_SOURCE))
        proto = P.hello_proto(hello) if rc == 0 else None
        # The build directory records no HELLO protocol (nothing in it but the compiled code carries the literal), so
        # only the tag's source can say; the manifest says so.
        source = {"commit": commit, "tag": a.tag, "proof": "tag",
                  "note": "imported with --import-build-dir: the build directory no longer matched its checkout, "
                          "so the commit is the tag's, not proven by the checkout; the image, the ELF beside it, "
                          "sdkconfig and the hw profile were checked from the build directory itself",
                  "proto_from": "the tag's %s; the build directory does not record it, so it is not proven by the "
                                "build" % P.HELLO_SOURCE}
    else:
        bdir = os.path.abspath(a.build_dir or os.path.join(repo, "firmware", "build-hw"))
        if not os.path.isfile(os.path.join(bdir, P.IMAGE_NAME)):
            raise Refused("no %s in %s: build it first (firmware/build.sh hw)" % (P.IMAGE_NAME, bdir))
        rc, top, _ = git(bdir, "rev-parse", "--show-toplevel")
        if rc != 0 or not top.strip():
            raise Refused("%s is not inside a git checkout" % bdir)
        checkout = os.path.realpath(top.strip())
        check_clean(checkout)
        rc, commit, _ = git(checkout, "rev-parse", "HEAD")
        commit = commit.strip()
        if rc != 0 or not commit:
            raise Refused("cannot read HEAD of %s" % checkout)
        if git(repo, "cat-file", "-e", commit + "^{commit}")[0] != 0:
            raise Refused("the commit %s of %s is not known in this repository" % (commit[:12], checkout))
        try:
            want_ver = project_ver(open(os.path.join(checkout, CMAKE), encoding="utf-8").read())
        except OSError:
            want_ver = None
        if not want_ver:
            raise Refused("no PROJECT_VER in %s" % os.path.join(checkout, CMAKE))
        info, sha = preflight(bdir, checkout, {"M80_GIT_HEAD": commit, "M80_GIT_DIRTY": "0"}, checkout=True)
        proto = P.repo_proto(checkout)
        source = {"commit": commit, "proof": "checkout",
                  "note": "the checkout was clean at this commit and nothing under firmware/ or ref/components was "
                          "newer than the image",
                  "proto_from": "the checkout's %s (clean, older than the image)" % P.HELLO_SOURCE}
    version = info["image"].desc.version
    if S.version_key(version) is None:
        raise Refused("the image's version %r is not three numbers" % version)
    if version != want_ver:
        raise Refused("the image is version %s, but PROJECT_VER is %s%s: rebuild (firmware/build.sh hw)" % (
            version, want_ver, " at %s" % a.tag if a.import_build_dir else ""))
    tag = "fw-%s" % version
    if a.import_build_dir and a.tag != tag:
        raise Refused("the image is version %s; its tag would be %s, not %s" % (version, tag, a.tag))
    if not a.import_build_dir:
        rc, tagged, _ = git(repo, "rev-parse", "--verify", "--quiet", tag + "^{commit}")
        if rc == 0 and tagged.strip() and tagged.strip() != commit:
            raise Refused("the tag %s exists and points at %s, not at %s: version %s was released from another "
                          "commit. Give this build a new version (PROJECT_VER)" % (
                              tag, tagged.strip()[:12], commit[:12], version))
    if a.expect_sha256 and not sha.startswith(a.expect_sha256.strip().lower()):
        raise Refused("the image's SHA-256 %s does not start with %s" % (sha, a.expect_sha256))
    if proto is None:
        raise Refused("the HELLO protocol version was not found in %s; the manifest needs it" % P.HELLO_SOURCE)
    made_by = "tools/hw/preflight.sh (scripts/release-firmware.sh%s)" % (
        " --import-build-dir, without the checkout checks" if a.import_build_dir else "")
    manifest = P.manifest_for(info, sha, proto, made_by=made_by, extra={"source": source})
    try:
        dest = store_write(store_root, version, os.path.join(bdir, P.IMAGE_NAME), manifest, a.replace, out)
    except OSError as e:
        out("FAILED: could not write the release: %s" % e)
        return EXIT_FAILED
    # the store's own acceptance, as scripts/update.sh will run it
    try:
        S.accept_release(S.Release(store_root, version), S.host_proto(repo))
    except S.Refused as e:
        out("FAILED: the written release is not accepted by scripts/update.sh: %s" % e.what)
        return EXIT_FAILED
    rel = os.path.relpath(dest, repo)
    out("RELEASED: m80fw %s (build %s, sha256 %s...%s)" % (version, info["build"], sha[:8], sha[-8:]))
    out("  in %s/ (%s, %s)" % (rel, S.IMAGE, S.MANIFEST))
    out("  source: %s (%s)" % (commit[:12], "from the tag %s, not proven by a checkout" % a.tag
                               if a.import_build_dir else "the clean checkout %s" % checkout))
    out("Not committed. To commit it:")
    out("  git add %s" % rel)
    out("  git commit -m \"releases: m80fw %s (build %s)\"" % (version, info["build"]))
    if not a.import_build_dir and git(repo, "rev-parse", "--verify", "--quiet", tag)[0] != 0:
        out("Once it has been flashed and works, tag its source:")
        out("  git tag %s %s" % (tag, commit))
    return EXIT_OK


def main(argv=None, out=print, repo=REPO):
    ap = argparse.ArgumentParser(prog="release-firmware.sh", description="Put a finished hw build into the release "
                                 "store (releases/firmware/<version>/) for scripts/update.sh. Never commits.",
                                 epilog=REPLACE_NOTE)
    ap.add_argument("build_dir", nargs="?", help="the build directory (default firmware/build-hw of this checkout)")
    ap.add_argument("--replace", action="store_true", help="replace a version already in the store (only a build "
                    "that was never flashed)")
    ap.add_argument("--import-build-dir", metavar="DIR", help="import a build directory whose checkout has moved on; "
                    "needs --tag")
    ap.add_argument("--tag", help="with --import-build-dir: the tag fw-<version> the build was made from")
    ap.add_argument("--expect-sha256", metavar="PREFIX", help="refuse unless the image's SHA-256 starts with this")
    a = ap.parse_args(argv)
    if a.import_build_dir and a.build_dir:
        ap.error("give either BUILD_DIR or --import-build-dir, not both")
    if a.tag and not a.import_build_dir:
        ap.error("--tag goes with --import-build-dir")
    try:
        return release(a, out, repo)
    except Refused as e:
        out("REFUSED: %s" % e)
        out("Nothing was written to the store.")
        return EXIT_REFUSED


if __name__ == "__main__":
    sys.exit(main())
