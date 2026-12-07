"""Helpers for the release-store tests: synthetic m80fw images with their manifests (made by the real manifest writer,
hw_preflight.manifest_for), store folders, and throw-away git checkouts around test_preflight's fake build. Nothing
here touches a device."""
import hashlib
import json
import os
import subprocess
import time

import hw_espimage as espimage
import hw_preflight as P
from conftest import build_image
from test_preflight import Build

HELLO_C = 'void m80_hello_write_rsp(void) {\n    m80_cbor_kv_uint(w, "proto", %d);\n}\n'
PROTO_RS = "/// Protocol major version carried in every frame (`ver` byte).\npub const VERSION: u8 = %d;\n"


def elf_sha_for(version, salt=b""):
    return hashlib.sha256(b"elf of " + version.encode() + salt).digest()


def image_for(version, elf_sha=None, **kw):
    """A valid hw image as the unit takes it: 8 MB / 40 MHz / DIO, revisions v0.1..v1.99, project m80fw."""
    args = dict(freq_nibble=0x0, elf_sha256=elf_sha or elf_sha_for(version), version=version.encode(), max_rev=199,
                min_rev=1, seed=sum(map(ord, version)))
    args.update(kw)
    return build_image(**args)


def manifest_of(data, profile="hw", proto=1, **override):
    """The manifest preflight would write for these bytes (hw_preflight.manifest_for), with `override` applied."""
    img = espimage.parse_app_image(data)
    info = {"image": img, "size": len(data), "build": "%s-%s" % (espimage.build_id(img.desc) or "0" * 16, profile)}
    m = P.manifest_for(info, hashlib.sha256(data).hexdigest(), proto)
    m.update(override)
    return m


def put_release(store, version, data=None, manifest=None, folder=None, **mkw):
    """releases/firmware/<folder or version>/m80fw.bin and m80fw.bin.json. manifest=False writes none."""
    data = image_for(version) if data is None else data
    d = os.path.join(str(store), folder or version)
    os.makedirs(d, exist_ok=True)
    with open(os.path.join(d, "m80fw.bin"), "wb") as f:
        f.write(data)
    if manifest is not False:
        m = manifest_of(data, **mkw) if manifest is None else manifest
        with open(os.path.join(d, "m80fw.bin.json"), "w") as f:
            f.write(m if isinstance(m, str) else json.dumps(m, indent=1))
    return d, data


def git(cwd, *args):
    p = subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false",
                        "-c", "tag.gpgsign=false", "-c", "init.defaultBranch=main", "-C", str(cwd)] + list(args),
                       capture_output=True, text=True)
    assert p.returncode == 0, (args, p.stdout, p.stderr)
    return p.stdout.strip()


def age(paths, seconds=3600):
    old = time.time() - seconds
    for p in paths:
        os.utime(p, (old, old))


class GitBuild(Build):
    """test_preflight's fake repository and build directory, made a git checkout with everything a release needs:
    firmware/CMakeLists.txt (PROJECT_VER), the HELLO source (proto), the host's protocol constant, a .gitignore for
    build output. All sources older than the image, committed; the build directory is ignored, as in the real repo."""

    def __init__(self, tmp, version="0.2.0", project_ver=None, proto=1, **kw):
        super().__init__(tmp, version=version, **kw)
        r = self.repo
        files = {
            "firmware/CMakeLists.txt": 'cmake_minimum_required(VERSION 3.16)\nset(PROJECT_VER "%s")\n' % (
                project_ver or version),
            P.HELLO_SOURCE: HELLO_C % proto,
            "host/crates/m80-proto/src/lib.rs": PROTO_RS % proto,
            ".gitignore": "firmware/build*/\n",
        }
        for rel, text in files.items():
            p = r / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(text)
        age([r / rel for rel in files])
        git(r, "init", "-q")
        git(r, "add", "-A")
        git(r, "commit", "-q", "-m", "fw %s" % version)
        self.commit = git(r, "rev-parse", "HEAD")
