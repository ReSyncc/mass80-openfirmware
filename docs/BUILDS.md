# Prebuilt builds

The workflow [`.github/workflows/build.yml`](../.github/workflows/build.yml) ("Builds") builds the keyboard firmware
and the desktop app, MASS80 Manager, for three kinds of computer. Each app carries that firmware, so its firmware
update needs no separate download. A tagged version's builds go into a draft release, which is checked and published
by hand on the repository's Releases page.

**Nothing here is signed with a developer certificate or notarised.** macOS is the tested computer, but the builds
this workflow makes have not been opened on any computer. Read "What is proven" below before you install anything.

## When it runs

* **By hand**: Actions → Builds → Run workflow. The `platforms` field takes `all` (the default) or a comma-separated
  list of `linux`, `windows` and `macos`; `none` builds only the firmware. The files are attached to the run as
  artifacts.
* **On a tag `v*`**: all three platforms, then a **draft** release with every file (see "Cutting a release").

It does not run on ordinary pushes or pull requests: a full run takes about 40 minutes of runner time (firmware about
6, Linux about 10, Windows about 15, macOS about 5, without a warm Rust cache), and macOS and Windows minutes cost
more on private repositories.

## What it does

### 1. Firmware (Ubuntu)

1. `firmware/build.sh hw`: the hardware profile, in the `espressif/idf:v5.5.1` container, as on a developer's machine.
   The third-party components are in `ref/components`, so the build downloads nothing but the container.
2. The release folder (`releases/README.md`), made the store's way:
   * If `releases/firmware/<PROJECT_VER>/` is already committed, that image is the one shipped. A version keeps its
     bytes once it is in the store, and a rebuild is not byte-identical (the build time is part of the image), so
     shipping the rebuild would put a second, never-flashed image into the world under the same version. The fresh
     build is still checked with `tools/hw/preflight.sh`, so a tree that no longer builds or passes fails here.
   * Otherwise `scripts/release-firmware.sh` makes the release folder from the fresh build, with every check it makes
     on a developer's machine (a clean checkout, preflight, the version equal to `PROJECT_VER`). This happens in the
     runner's checkout only; nothing is committed.
3. The store's own acceptance check, the one `scripts/update.sh` runs before it installs a release.
4. Artifact **`m80fw-<version>`**: `m80fw.bin`, `m80fw.bin.json` (the manifest) and `SHA256SUMS`. The run's summary
   says which image shipped and where it came from.

### 2. App (one job per platform)

Each job downloads the firmware artifact, runs `npm ci` in `host/ui`, then

```sh
node scripts/bundle.mjs --firmware <the artifact's folder> -- --bundles <formats>
```

which builds `m80d` and `m80ctl` from the same tree, stages them and the firmware, and runs `tauri build`
(`host/ui/README.md`, "Build"). On macOS it also passes `--config src-tauri/tauri.adhoc.conf.json`, which signs the
whole bundle ad hoc (below). A check step then reads each bundle without running it: the artifact's `m80fw.bin` (same
SHA-256) and its manifest must sit where the service looks for them, relative to `m80d` (in the .dmg's app, the
installer's files, the .deb and the AppImage), and on macOS the bundle's signature must verify and be an ad hoc one.

| platform | runner | files |
|---|---|---|
| macOS, Apple Silicon | `macos-15` | `MASS80-Manager_<version>_aarch64.dmg` |
| Windows 10/11, x64 | `windows-2025` | `MASS80-Manager_<version>_x64-setup.exe` (NSIS installer) |
| Linux, x86_64 | `ubuntu-22.04` | `MASS80-Manager_<version>_amd64.deb`, `MASS80-Manager_<version>_amd64.AppImage` |

Each platform's files are one artifact, `MASS80-Manager-<version>-<platform>`. `<version>` is the app's version
(`host/ui/src-tauri/tauri.conf.json`), not the firmware's. Intel Macs are not built; `node scripts/bundle.mjs
--target universal-apple-darwin` makes a bundle for both on a Mac.

Toolchains: Rust stable (at least the workspace's `rust-version`, 1.95; cargo refuses an older one), Node 24, and the
ESP-IDF container above. The Rust build output is cached between runs (`Swatinem/rust-cache`).

### 3. Release (tags only)

On a `v*` tag the last job creates a **draft** GitHub release with the app files, `m80fw.bin`, `m80fw.bin.json` and
one `SHA256SUMS` over all of them. Its notes name the firmware version, build, SHA-256 and where the image came from.
Only this job may write to the repository (`contents: write`); the others only read.

## Cutting a release

1. Pick the app version and set it in `host/ui/src-tauri/tauri.conf.json` (keep `host/ui/package.json` and
   `host/ui/src-tauri/Cargo.toml` the same).
2. If the firmware changed: raise `PROJECT_VER`, build, test on a keyboard, add the release with
   `scripts/release-firmware.sh` and commit it (`releases/README.md`). Otherwise the app carries the committed release
   of the current `PROJECT_VER`.
3. Tag the commit and push the tag:

   ```sh
   git tag v0.1.0
   git push origin v0.1.0
   ```

4. When the run is green, open the draft on the Releases page. Check the notes, above all the firmware line: "the
   release store" means the image that is in `releases/firmware/`; "built by this workflow" means an image no keyboard
   has run yet. Then publish it.

## Opening the downloaded app

Check the download first: put `SHA256SUMS` next to the files and run `shasum -a 256 -c SHA256SUMS --ignore-missing`
(macOS, Linux), or compare `Get-FileHash <file>` with its line (Windows PowerShell). A checksum catches a damaged
download, not a replaced one: it is not a signature.

* **macOS (Apple Silicon)**: open the `.dmg` and drag MASS80 Manager to Applications. The bundle is signed ad hoc (as
  a whole, with no developer identity) and not notarised, so macOS refuses to open it the first time. Either try to
  open it once, then choose "Open Anyway" in System Settings → Privacy & Security, or clear the quarantine flag in
  Terminal:

  ```sh
  xattr -dr com.apple.quarantine "/Applications/MASS80 Manager.app"
  ```

  On its first run the app turns on "start at login" for its service (`host/ui/README.md`, "Start at login and
  removing the app").
* **Windows**: the installer is not signed, so SmartScreen shows "Windows protected your PC". Choose "More info", then
  "Run anyway". The app, its service and the installer have **never been run on Windows**.
* **Linux**: `sudo apt install ./MASS80-Manager_<version>_amd64.deb`, or make the AppImage executable
  (`chmod +x`) and run it. The Linux builds have **never been run**; the app has no Linux "start at login".

## What is proven

What a green run shows:

* the firmware builds from the commit it ran on and passes preflight; the shipped image passes the store's
  acceptance;
* the app, `m80d` and `m80ctl` compile and bundle on each platform, and each bundle carries the shipped image byte
  for byte;
* the macOS bundle has a valid ad hoc signature.

What it does not show:

* No test runs in this workflow, and nothing is started: the app is never launched, on any platform. The test suites
  run on a Mac (`tools/test-all.sh`).
* **Windows**: compiled and packaged only. Nothing has run there: not the app, the service, the installer, its
  uninstall hook, or a firmware update (`docs/contracts/fw-update/README.md`, "macOS and Windows").
* **Linux**: compiled and packaged only, never run, and never used with a keyboard.
* **macOS**: macOS is the tested computer, with the app built on that Mac. The bundles made by this workflow have not
  been opened; they differ from a local bundle by their ad hoc signature.
* **The firmware update from the app** is unproven on a keyboard on every platform (the contract's hardware checklist,
  FU-H4).
* **The release job** has not run yet: it runs only on a tag.
* **The firmware image**: one from the release store is the one `releases/README.md` lists, with what is known about
  it. An image "built by this workflow" has never been flashed.

## The firmware in the app

Each build carries one image and its manifest: in `MASS80 Manager.app/Contents/Resources/firmware/` on macOS,
`<install dir>\firmware\` on Windows and `/usr/lib/MASS80 Manager/firmware/` on Linux (in the AppImage, under its
`usr/`). That is where the service looks for it (`docs/contracts/fw-update/README.md`, "Where images come from");
whether an installed Windows or Linux service finds it has not been tried. The Device page offers the image when it is
newer than the keyboard's firmware; an older bundled image is never offered. The app updates a keyboard that already
runs m80fw; the first install over the stock firmware is not done by the app (`docs/FIRST-FLASH.md`).

### Installing a downloaded `m80fw.bin`

The `m80fw.bin` and `m80fw.bin.json` of a release (or of an `m80fw-<version>` artifact) can be installed with any
build of the app, including one that carries no firmware:

1. Put both files in one folder and keep their names: the manifest must sit next to the image as `<image name>.json`.
2. Check them against `SHA256SUMS` (above).
3. In the app: Device → the Keyboard panel's "More" → "Install from a file…", and pick `m80fw.bin`.

The service checks the image against its manifest and against every acceptance rule before anything is written
(`docs/contracts/fw-update/README.md`, "Image acceptance rules"). The review says "This file did not come with the
app."; an older version asks for one more confirmation, because the keyboard's settings may return to their defaults.
