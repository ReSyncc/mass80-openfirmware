# Firmware releases

Each folder `firmware/<version>/` holds one m80fw release for the keyboard:

* `m80fw.bin` — the image, byte for byte the build that was checked (about 1.1 MB);
* `m80fw.bin.json` — its manifest (`docs/contracts/fw-update/ipc.md` section 4): version, build id, SHA-256, size,
  chip and flash header, protocol, and `source` (the commit it was built from, and how that is known).

The manifest is what lets an image be checked **without its build folder**: `tools/hw/preflight.sh` wrote it after
every check it makes with the build folder had passed (the ELF beside the image, `sdkconfig`, the `hw` profile and not
the crash-injection `test` build, nothing newer than the image). It is not a signature: it stops the wrong file, not
someone who edits both.

**The `source` commit ids.** Each manifest's `source` records the commit of the project's development history that the
image was built from (and, for 0.1.1, a `fw-<version>` tag). If this repository is published as a fresh history, those
commit ids and tags will not exist in it and will not resolve. Nothing that installs or checks an image uses them: the
required manifest keys are `v`, `project`, `version`, `build`, `sha256`, `size`, `chip_id`, `rev_min`, `rev_max`,
`flash` and `proto` (`tools/hw/hw_store.py`, `REQUIRED`), `source` is not among them, and unknown keys are ignored by
the service (`host/crates/m80d/src/features/fw/`). The commit and tag are consulted only by
`scripts/release-firmware.sh` when a release is added.

## Installing one: `scripts/update.sh`

In the repository folder, keyboard plugged in:

```sh
scripts/update.sh            # the list, newest proposed (Enter), one question, then it installs
scripts/update.sh 0.1.1      # a given version (an older one asks one more question: settings may reset)
scripts/update.sh --list     # only the list
```

Before anything touches the keyboard, the chosen image must match its manifest exactly (SHA-256 and size; the app
descriptor's project, version and build id; `hw`, never `test`) and pass every image check that needs no build folder
(a valid ESP app image for chip id 0x12, fits the 5 MB app slot, header 8 MB / 40 MHz / DIO, chip revision v1.3
allowed). Then it is `tools/hw/update.sh`'s path, unchanged: the stock backup, flash mode or the unplug / plug-in,
`flash-app.sh`'s guards (the keyboard's identity against the backup, the app slot only, the full SHA-256, read-back),
the restart, the version and build checked over the link. Details: `tools/hw/README.md` "scripts/update.sh".

## Adding one: `scripts/release-firmware.sh`

From a checkout with a fresh `firmware/build.sh hw` build in `firmware/build-hw/`:

```sh
scripts/release-firmware.sh                 # or: scripts/release-firmware.sh path/to/other-checkout/firmware/build-hw
git add releases/firmware/<version>
git commit -m "releases: m80fw <version> (build <id>-hw)"
```

It refuses anything but a clean `hw`-profile build that passes preflight, whose version equals `PROJECT_VER`
(`firmware/CMakeLists.txt`), whose checkout is clean (no modified tracked file outside `releases/`, nothing untracked
under `firmware/` or `ref/components`), and whose tag `fw-<version>`, if it exists, points at the checkout's commit.
It writes the manifest with `"source": {"commit": <HEAD>, "proof": "checkout"}` and copies the image (to temporary
files first; the copy's SHA-256 must be the checked image's before either is renamed into place, and a failure leaves
nothing behind). `--replace` with the same bytes only writes the manifest again. It does not
commit; it prints the lines above, and the `git tag fw-<version> <commit>` to make once the release has been flashed
and works.

**A version is never overwritten** without `--replace`, and `--replace` is only for a build that was never flashed.
Once a version has been on the keyboard its bytes stay as they are; a new build gets a new version.

## Importing an old build folder: `--import-build-dir`

A build folder whose checkout has moved on (its sources are now newer than the image, and `PROJECT_VER` is another
version) cannot pass the normal path, rightly. To keep such an image installable:

```sh
scripts/release-firmware.sh --import-build-dir DIR --tag fw-<version> --expect-sha256 <prefix>
```

Every check the build folder can answer by itself still runs (`hw_preflight.check` without its two checkout rows): the
image, the ELF SHA-256 inside the image equals `DIR/m80fw.elf`, the `sdkconfig` facts, the `hw` profile and not
`test`, `sdkconfig` older than the image. The image's version must be `PROJECT_VER` at the tag, and the tag must be
named `fw-<version>`. The manifest records `"source": {"commit": <the tag's>, "tag": "fw-<version>", "proof": "tag",
"proto_from": …}`: the commit, and the HELLO protocol (a build folder does not record it), are **taken from the tag,
not proven by a checkout or by the build**.

## What is here

| version | build | SHA-256 | source |
|---|---|---|---|
| 0.4.0 | `7965f864c706b92b-hw` | `e42372a1bd0b752ea3bed15a3ccc7f4327b684a627cd0e808be17753637db53c` | `0e75b86`, proven by its clean checkout. Installed on the one tested keyboard; tag `fw-0.4.0`. |
| 0.3.0 | `34749245f6453618-hw` | `c137984d9285c0e13e0568ef1e0bf76c77136a665a9460d74e2bea21962f716e` | `392b0e2`, proven by its clean checkout. Tag `fw-0.3.0`. |
| 0.2.0 | `19bfab45d36c244b-hw` | `89c79867d03eb52c908d1a9d51617c38d640fbd6f3e9e31fac8296b354a553b9` | `ffc0e6d`, proven by its clean checkout. Tag `fw-0.2.0`. |
| 0.1.1 | `70e208be3c989358-hw` | `e794d72697757ec5da09369bfdf5e36667e54ef0ccf510dd74ef9e50022d8b77` | tag `fw-0.1.1` (`f4a65ab`), imported with `--import-build-dir` from the session folder's `firmware/build-hw-0.1.1` (the checkout had moved on to 0.2.0). The image from the first update; the way back from a newer release. |
