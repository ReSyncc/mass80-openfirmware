# Security

## Reporting a problem

Please report a vulnerability privately, not in a public issue. On GitHub, use this repository's
**Security** tab and choose "Report a vulnerability" (private vulnerability reporting), which opens a private security
advisory that only the maintainers can see. Include what you found, how to reproduce it, the version or commit
(`m80d --version`, the firmware version in Settings -> About) and what you think an attacker could do.

This is a hobby project maintained in spare time. Expect a reply when someone has the time, not within a fixed
period, and no bounty.

## What is in scope

* **The service's local IPC**: `m80d`'s JSON-RPC API on a per-user Unix socket (named pipe on Windows), used by
  `m80ctl` and the app (`host/docs/IPC.md`). For example: another local user or a web page reaching it, a method that
  does more than its documentation says, path handling in file transfers.
* **The update path**: `scripts/update.sh`, `scripts/release-firmware.sh`, the release store and its manifests, the
  service's firmware update (`fw.*`) and the guards in `tools/hw/` that decide what may be written to the keyboard.
  For example: getting a wrong or modified image written, or a guard bypassed. (The manifests are a check against
  mistakes, not a signature; they are not claimed to stop someone who can edit both the image and its manifest.)
* **The now-playing read helper** (macOS): the library `m80d` writes to its data folder and loads into `/usr/bin/perl`,
  and what it reads (`host/README.md`, "Now playing on macOS: the read helper"). For example: a way to make it load
  something else, or to make it send what it reads anywhere but to `m80d`.
* **The firmware's link**: the M80 Link protocol over USB (`docs/protocol/`) as parsed by m80fw, and the file and
  plugin handling behind it. For example: a malformed frame that crashes, hangs or corrupts the device, or writes
  outside the paths the protocol allows.

## Out of scope

* Anything that needs physical access to open the keyboard, or that the chip's ROM download mode allows by design.
  On the one unit examined, flash encryption and secure boot are off (`tools/hw/README.md`).
* The stock vendor firmware, the keyboard's separate key-matrix controller, and the operating system.
* Findings in third-party components that are already public and fixed upstream (tell us if we pin an affected version).
* Denial of service by someone who already controls the computer or the USB cable.

## Supported versions

Only the newest release in `releases/firmware/` and the current `main` branch.
