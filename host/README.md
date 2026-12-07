# MASS80 host software

Computer-side software for the MASS80 screen module: a lightweight background service (`m80d`)
that owns the device link, plus a CLI (`m80ctl`), a device simulator (`m80-sim`) and the protocol
libraries. The desktop UI (Tauri, separate project) talks to the service over the local IPC API
documented in [`docs/IPC.md`](docs/IPC.md) (one file per namespace in [`docs/ipc/`](docs/ipc/)). The wire protocol is
[`../docs/protocol/`](../docs/protocol/README.md). Adding a feature: [`../docs/EXTENDING.md`](../docs/EXTENDING.md).

Rust stable 1.95 or later (the workspace's `rust-version`, raised from 1.90 for espflash 4.7.0,
`docs/contracts/fw-update/` FU-P1), edition 2021. Targets macOS and Windows (Windows paths untested); Linux compiles.

## Layout

| crate | what |
|---|---|
| `crates/m80-proto` | `no_std` (+`alloc`) protocol library: COBS, CRC-16/CCITT-FALSE, frames, streaming deframer, canonical CBOR (`minicbor`), typed messages for every method (one module per channel, `src/chan/<name>.rs`), error codes. Reproduces every golden vector in `docs/protocol/vectors/` byte-for-byte. |
| `crates/m80-link` | Async link layer (tokio): `Connector`/transport (serial with USB VID/PID discovery, TCP), sessions with `(chan, seq)` correlation, timeout + same-`seq` retry, duplicate-request suppression, events; HELLO handshake (incl. `host_id`/`host_name`); reconnecting supervisor with keepalive and device-restart detection by `boot_id`. |
| `crates/m80-sim` | Device simulator (library + `m80-sim` binary): the device side of every v1 method (one module per channel, `src/chan/<name>.rs`), SD card backed by a directory, plugin registry, fault injection (drop/corrupt/duplicate/delay frames, hang, corrupt storage, restart with or without transport loss). Listens on TCP or attaches in-process. |
| `crates/m80d` | The service: link manager and JSON-RPC IPC server; everything else is a feature (`src/features/<name>/`, the `Feature` trait in `src/feature.rs`): TIME_SET (`time`), system stats (`stats`, `StatsSource`), file push (`files`), plugin management (`plugins`), settings, device enumeration, device logs. Also config, logging, single-instance lock, login-item install helpers. |
| `crates/m80ctl` | CLI over the IPC API (one subcommand module per feature, `src/cmd/<name>.rs`). |
| `crates/m80-ipc` | IPC types (one definition shared by server and clients; one module per namespace, `src/api/<name>.rs`), socket/pipe paths, platform local sockets, async client. A Rust Tauri backend can use this crate directly. |
| `crates/m80-plugin` | Plugin package model: `manifest.json` parsing/validation, package validation, the `PluginHost` seam (WASM runtime = documented TODO behind feature `wasm`). |
| `tests/` | End-to-end regression suite: `m80d` core in-process against `m80-sim`. (The real `m80d` binary against the real firmware in the emulator is `../tests/crossstack/`.) |

## Architecture

```
  Tauri UI ─┐                       ┌──────────────────────── m80d ───────────────────────────┐
  m80ctl  ──┼── JSON-RPC 2.0 ──────▶│ ipc server ──▶ ServiceHandle ──▶ files / plugins / time │
  scripts ──┘  (Unix socket /       │    ▲  notifications              │                       │
               named pipe)          │    └──── controller ◀──── stats::StatsSource (sysinfo)   │
                                    │              │  ▲   (TIME_SET at link + hourly,          │
                                    │              │  │    STATS at device cadence,            │
                                    │              ▼  │    device REQs: SUBSCRIBE/PING/OPEN)    │
                                    │        m80_link::Link  (supervisor: connect → HELLO →     │
                                    │          INFO → linked → keepalive / restart detection    │
                                    │          → reconnect with backoff)                         │
                                    │              │ Session: deframer, (chan,seq) correlation, │
                                    │              │ retry, dedupe, events                      │
                                    └──────────────┼────────────────────────────────────────────┘
                                                   │  COBS frames (m80-proto)
                        ┌──────────────────────────┼──────────────────────────┐
                 USB CDC-ACM (hardware)   TCP 127.0.0.1:N (emulator)   TCP / in-process duplex (m80-sim)
```

Future keyboard management (VIA raw HID to the separate keyboard controller) slots in as a sibling
of `m80d::plugins` with its own HID transport and a `keyboard.*` IPC namespace; protocol channel 4 is
reserved for it and `LinkHandle::request_raw` already works on any channel.

## Quick start (simulator)

```sh
cd host
make test                     # full regression suite (~30 s incl. build)
make run-sim                  # terminal 1: simulator on tcp://127.0.0.1:7880
make run-d                    # terminal 2: m80d against it (socket: target/m80d.sock)
make ctl ARGS=status          # terminal 3
make ctl ARGS="watch --stats --link"
make ctl ARGS="set brightness 40"
make ctl ARGS="push README.md /docs/readme.md"
make ctl ARGS="plugins install path/to/package-dir"
```

Without make:

```sh
cargo run -p m80-sim -- --listen 127.0.0.1:7880 --root /tmp/simcard --subscribe-ms 1000
cargo run -p m80d   -- run --endpoint tcp://127.0.0.1:7880 --socket /tmp/m80d.sock --lock-file /tmp/m80d.lock
cargo run -p m80ctl -- --socket /tmp/m80d.sock status
```

The simulator reads commands on stdin: `status`, `restart` (drop connection + reboot), `reboot`
(in place, connection kept), `offline`/`online`, `subscribe <ms> [keys]`, `log <msg>`,
`faults drop=0.1 corrupt=0.05 dup=0 drop_rx=0 delay=20 mute=0 storage=0 reject=0`, `stats`
(`reject` = rate of WRITE_CHUNKs answered with ERR 2 "unexpected offset"). Fault flags
are also available at start-up (`--drop`, `--corrupt`, `--delay-ms`, `--seed`). For UI development
without CPU noise, run `m80d run --fake-stats`.

Unix socket paths are limited to 103 bytes; pick a short `--socket` path.

## Against the emulator

The emulator bridges the M80 Link UART (UART1) to TCP when started with `--link-port`
(custom firmware only — the stock firmware does not speak M80 Link):

```sh
.venv/bin/python emu/gui.py --fw <custom firmware> --link-port 5580     # or emu/run.py --link-port 5580
cd host && make run-emu PORT=5580                                       # = m80d run --endpoint tcp://127.0.0.1:5580
```

Notes:

* The bridge accepts one client; a new connection replaces the old one (same as `m80-sim`).
* A guest reboot does **not** drop the TCP connection. `m80d` detects it from the INFO keepalive,
  whose `boot_id` differs from the one in the HELLO response (PROTOCOL.md v1 clarifications; uptime
  is never used), or immediately for host-initiated REBOOTs, and repeats HELLO + TIME_SET.
* If the emulator answers slower than ~2 s wall time, raise `link.request_timeout_ms` in the
  config file.
* `../tests/crossstack/` runs exactly this setup automatically (see Testing).

## Against hardware

`endpoint = "auto"` (the default) discovers the USB CDC-ACM port on every connection attempt (on
macOS the `/dev/cu.*` callout device is preferred). m80fw keeps Espressif's generic TinyUSB VID/PID
`0x303A:0x4001`, which the stock vendor firmware and any esp_tinyusb CDC device share, so a port must
also report the USB product string `MASS80 Screen (m80fw)`; the chip's USB-Serial-JTAG (`303a:1001`)
is never picked. Set `link.usb_vid` / `usb_pid` / `usb_product` (`""` = VID/PID only), or use
`endpoint = "serial:///dev/cu.usbmodemXXXX"` / `"COM5"`. `m80ctl devices` lists ports, which ones
match, and the device id in an m80fw serial number (`M80-<mac>`). Tests never open serial ports.
Windows: whether the serial API reports the USB product string there is unverified; if discovery finds
nothing, set `usb_product = ""` or a fixed port.

## Running as a login item

```sh
m80d install --dry-run     # show the plan
m80d install               # macOS: ~/Library/LaunchAgents/dev.m80.m80d.plist + launchctl bootstrap gui/<uid>
m80d uninstall
m80d install -- --endpoint tcp://127.0.0.1:5580   # extra args for `m80d run`
```

macOS: per-user launchd agent, `RunAtLoad`, restarted on crash (`KeepAlive.SuccessfulExit=false`,
throttled to 10 s), `ProcessType=Background`, logs to `~/Library/Logs/m80d.log`.
Windows (**untested**): `HKCU\...\CurrentVersion\Run` value via `reg.exe` (no admin rights); a console
window will appear until the Windows build uses `windows_subsystem = "windows"`. Linux (**untested**):
systemd user unit.

## Configuration

`config.toml` in `~/Library/Application Support/dev.m80.m80d/` (macOS), `~/.config/m80d/` (Linux),
`%APPDATA%\m80\m80d\config\` (Windows), or `--config` / `$M80D_CONFIG`. Missing file = defaults;
unknown keys are rejected. `m80d print-config` prints the effective configuration. All keys:

```toml
[link]
endpoint = "auto"          # "auto" | "tcp://127.0.0.1:5580" | "serial:///dev/cu.usbmodem1101" | "COM3"
usb_vid = 0x303A           # Espressif's generic TinyUSB CDC id (m80fw keeps it) ...
usb_pid = 0x4001
usb_product = "MASS80 Screen (m80fw)"   # ... so `auto` also requires this product string; "" = VID/PID only
baud = 115200
request_timeout_ms = 2000  # per attempt; PROTOCOL.md says 2 s
retries = 2                # same-seq retries after the first attempt
keepalive_secs = 10        # INFO probe: liveness + boot_id restart detection; 1..=10 (the device
                           # drops "Host linked" after 15 s without a frame), 0 = off
backoff_max_secs = 30      # reconnect backoff: 250 ms doubling up to this
host_id = ""               # 32 hex digits sent as HELLO host_id; "" = generated on the first
                           # `m80d run` and written into this file (comments are preserved)
host_name = ""             # sent as HELLO host_name; "" = the OS host name

[stats]
enabled = true
default_interval_ms = 1000 # until the device sends SUBSCRIBE
min_interval_ms = 250      # clamp for device-requested intervals
temperatures = true

[time]
sync_interval_secs = 3600

[ipc]
path = ""                  # socket / pipe override

[log]
level = "info"             # tracing filter, e.g. "info,m80_link=debug"; also --log / $M80D_LOG

[plugins]
store_dir = ""             # local plugin store (default <data dir>/plugins)

[power]                    # display sleep (docs/ipc/power.md has the tables m80d writes here)
idle_source = "system"     # "system" (macOS / Windows idle, lock, display sleep, suspend) | "none":
                           # no USER_STATE, the device follows its own timers; policy and overrides still work
scope = "global"           # active policy slot: "global" | "this_computer" ([power.global], [power.computers.<host_id>])
```

## Now playing on macOS: the read helper

This applies to macOS with the default `[media]` settings, and only while now-playing media is switched on for the
computer (the Home page's media setting; with it off the source is stopped and nothing is read).

**What `m80d` does.** With `[media] helper = "auto"` (the default), `m80d` writes a small library, `np_helper.dylib`,
into its data folder (`media/np_helper.dylib` under `~/Library/Application Support/dev.m80.m80d/`; it is rewritten only
when its contents differ) and starts `/usr/bin/perl` with a short loader script that loads that library. The library
is compiled from Objective-C (`crates/m80-np-helper/objc/np_helper.m`) and is embedded in the `m80d` binary. The
command is exactly `/usr/bin/perl -e <loader> <path to the library>`, run with every `PERL*` environment variable
removed, working directory `/`, and its error output discarded. The helper exits when `m80d` does.

**Why.** macOS has no public way to read what another app is playing. The private MediaRemote framework, which has
the data, has refused to give it to an ordinary process since macOS 15.4; it still answers calls made inside an Apple
program whose identifier starts with `com.apple.`, such as `/usr/bin/perl`. Loading the library into perl is the way
to read what is playing. The measurements are in `docs/research/media-now-playing.md`. Apple can change this check in
any update; when the helper cannot read, `m80d` falls back by itself to "transport only" (it asks MediaRemote which app
is playing and sends previous / play-pause / next, without title or artwork).

**What it reads.** The title, artist, album, artwork and application id of whatever is playing on the computer, from any
app (music, podcasts, the title of a video in a browser). It writes one line of JSON per change to `m80d`, and nothing
else. Nothing leaves the computer except what `m80d` sends to the keyboard over USB: title, artist, the app's name,
the position and the processed artwork images; local clients of the same user (`m80ctl media get`, the app's preview)
can also ask `m80d` for it. It is never sent over a network. Titles, artists and albums are not written to the log at
`info` level or above. `[media] exclude_apps = ["<app id>"]` lists applications that are never shown, and
`[media] artwork = false` keeps artwork from being processed or sent.

**Security tools.** A library loaded into a system program is what some security and endpoint-monitoring tools report
as suspicious ("foreign dylib loaded into perl"), and it is the access Apple restricted in macOS 15.4. If your tool
flags it, this section is the explanation. The helper's source is in this repository.

**Turning it off.** In `config.toml` (see above):

```toml
[media]
helper = "off"      # "auto" (the default) | "off"
```

The service reads its configuration when it starts, so restart `m80d` afterwards (`m80d print-config` shows the
effective value). With `"off"` nothing is loaded into perl and `m80d` starts no perl process for this; the keyboard
shows the playing app's name and working previous / play-pause / next buttons, without title or artwork. `m80d` does not
delete a copy of `np_helper.dylib` that an earlier run wrote; you can delete it. To read nothing at all, switch media
off for the computer, or set `source = "none"` in the same section.

## Behaviour summary

* **Link:** connect → HELLO (with `host_id` + `host_name`; negotiates `min(host, device)` max
  frame, failing below 256; rejects other protocol versions) → INFO → linked (generation += 1) →
  TIME_SET → STATS. Requests time out after 2 s and are retried twice with the same `seq`;
  duplicate incoming requests are answered from a cache (10 s, keyed by `(chan, seq)` + payload
  fingerprint), so handlers need not be idempotent. Corrupt frames are dropped silently by the
  deframer; retries recover. Device requests on channels the host does not serve get ERR 1
  `"unknown channel"`.
* **Restart detection:** the device's `boot_id` (HELLO response, INFO keepalive). A different value
  → repeat HELLO + TIME_SET on the same transport. Also after a host-initiated REBOOT. A device
  without `boot_id` is only re-handshaken after transport loss or REBOOT; uptime is never used.
* **Reconnect:** transport loss or 3 unanswered keepalives (every 10 s) → back-off 250 ms, 500 ms,
  … 30 s.
* **Time:** TIME_SET after every handshake and hourly. `tz` is the POSIX TZ rule of the local zone
  (`$TZ` if it is a rule, else the TZif footer of the zone file / `/etc/localtime`, e.g.
  `MST7MDT,M3.2.0,M11.1.0`), as PROTOCOL.md requires; on Windows the IANA name is sent and the
  device falls back to `tz_min`.
* **Stats:** pushed only while linked and only if the device advertises `stats` or explicitly
  subscribed; cadence and key subset follow `system.SUBSCRIBE` (interval 0 stops; clamped to
  `min_interval_ms`); a new device session resets to the default 1 s.
* **Files:** device paths are checked with the device's own rules before anything is sent
  (`validate_path`, `docs/protocol/chan-2-files.md` "Paths"). Push: SHA-256 first, then chunks
  sized `min(device chunk, frame room)` read from disk one at a time; the device's `next` is
  authoritative, and a chunk refused with ERR 2 continues from the `next` in the ERR payload
  (bounded; verified against the real firmware by the cross-stack suite). Pushes and pulls are
  queued (one at a time) and survive a reconnect (contract `docs/contracts/files/ipc.md`). Methods
  that can take long on a real card get their own budget instead of 2 s × 3 (DELETE 120 s,
  WRITE_BEGIN/END 30 s, MKDIR/LIST 15 s).
* **Plugins:** install = validate package → MKDIR + upload all files except the host half to
  `/plugins/<id>/` → copy to the local store → RESCAN → ENABLE.

## Efficiency (measured)

macOS 27.2 / Apple M1 Max (10 cores, 28 network interfaces), release build, `m80d` linked to
`m80-sim` over TCP, 40–120 s windows, CPU time from `ps`:

| scenario | CPU | RSS |
|---|---|---|
| no device (unreachable endpoint, backing off) | ≈0.00 % (no measurable CPU time) | 5.7 MB |
| linked, synthetic stats (`--fake-stats`), 1 s | ≈0.00 % | 6.6 MB |
| linked, real stats at 1 s, temperatures off | ≈0.22 % of one core | 7.3 MB |
| linked, real stats at 1 s, temperatures on, no GPU source | ≈0.24–0.25 % of one core | 7.8–8.0 MB |
| linked, real stats at 1 s, temperatures on, GPU (Apple Silicon IOReport; the default) | ≈0.33 % of one core | 9.1 MB |

The GPU rows were measured later, 2 × 300 s on a fully loaded machine; one Apple Silicon GPU sample
costs ≈0.19 ms CPU in a tight loop, ≈0.7 ms at 1 Hz with cold caches. The power feature's macOS idle
source costs ≈0.1 ms per sample (≈0.5 ms when display sleep and lock are re-read), at most once a
second and less while the user is active.

Single-threaded Tokio runtime (2 OS threads total, plus the sensor thread). One real stats sample costs ≈2 ms of CPU,
dominated by `sysinfo`'s network counters on macOS (one `sysctl` per interface). Temperature reads
take ≈80 ms of blocking IOKit time on Apple Silicon, so they run on a short-lived background thread
every 10 s and never stall the event loop. Release binaries: `m80d` 2.4 MB, `m80ctl` 1.2 MB,
`m80-sim` 1.6 MB.

## GPU statistics

Implemented (`crates/m80d/src/features/stats/source/gpu.rs`, which has the details); keys are omitted
wherever a value is unavailable:

| platform | utilisation | memory | temperature |
|---|---|---|---|
| macOS, Apple Silicon (tested on an M1 Max) | IOReport GPU active residency (as `powermetrics`) | IOKit `In use system memory` / physical RAM | none exposed: absent |
| macOS, Intel | IOKit `PerformanceStatistics` | VRAM used / total | where the driver reports it |
| Windows (compiled, untested) | D3DKMT busiest engine | D3DKMT dedicated segments | NVML for NVIDIA |
| Linux | — | — | — |

With several GPUs the busiest adapter is reported (all keys from that one). Samples are taken on the
sensor thread, never on the async runtime.

## Testing

`cargo test --workspace` runs ≈320 tests: unit tests in every crate; golden vectors (all 15, typed); `proptest` properties (COBS
and frame round trips, deframer differential test against a model of the Python reference under
arbitrary streams, chunking and bit flips, canonical CBOR idempotence, decoders never panic);
link-layer tests against a scripted raw-frame device (incl. `boot_id` restart detection and "uptime
going backwards is not a restart"); simulator protocol tests (incl. the v1 clarifications: boot id,
duplicate cache cleared by HELLO, REBOOT retry, 256-byte floor, unknown channel, files rules,
channel parity); end-to-end tests in
`tests/` (handshake incl. session identity, TIME_SET values and hourly cadence, stats
cadence/keys/clamping, reconnect after restart with and without transport loss, hung device,
corrupted/dropped/duplicated frames, file push incl. hash mismatch, rejected chunks and link loss,
plugin flow, IPC round trips incl. notifications and JSON-RPC errors, TCP + config file); and tests
against the real `m80d` binary (single instance, SIGTERM shutdown, `install --dry-run`).
Timing-dependent tests use Tokio's paused clock, so virtual hours run in milliseconds and cadences
are asserted exactly.

The cross-stack suite (`../tests/crossstack/`, pytest) runs the real `m80d` and `m80ctl` binaries
against the real firmware in the emulator; `../tools/test-all.sh` runs everything.

`make lint` = `cargo fmt --check`, `clippy -D warnings` (default and all features) and a
`no_std` build of `m80-proto`. `make check-targets` cross-checks Linux and Windows (needs the rustup
targets). Verified during development: `clippy --all-targets --all-features -D warnings` is clean
for `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-msvc`, and `m80-proto` builds for the
bare-metal `riscv32imac-unknown-none-elf` target. `unsafe_code = "deny"` workspace-wide (it was `forbid` until
wave 1); the only opt-ins are m80d's platform FFI modules: GPU statistics (`features/stats/source/gpu.rs`:
`macos_sys`, `windows_sys`) and the power feature's idle sources (`features/power/idle/macos.rs`, `windows.rs`). A `cargo fuzz` target is
not included; the deframer/CBOR property tests cover the same surface.

## Status and limitations

* Windows: named-pipe IPC, Run-key install and serial discovery are implemented but untested.
* GPU stats: no Linux source; Windows untested. Display sleep: the Windows idle source is compiled,
  untested. WASM plugin runtime: not implemented (`m80-plugin` feature
  `wasm` compiles a stub; plan in `crates/m80-plugin/src/wasm.rs`). Host halves are tracked, not run;
  device-opened plugin channels get ERR 8.
* No log rotation (launchd appends to `~/Library/Logs/m80d.log`).
* Service config is file-only (no IPC to change it).

## Protocol notes

PROTOCOL.md's "v1 clarifications" section settled most former gaps (boot id, session identity,
duplicate-cache scope, `tz` format, 256-byte frame floor, sizes in bytes, unknown channel, files
rules, dynamic-channel parity, liveness). Interpretations that remain, consistent with
`tools/m80link.py`:

1. **Frame-size negotiation** is applied as `max(256, min(host, device))` for sending; each side
   still accepts up to its own advertised limit.
2. **Empty payload vs `{}`.** "—" requests are sent with an empty payload; `{}` responses as `a0`.
   Decoders accept either.
3. **Files:** whether WRITE_BEGIN creates parents and how `chunk` relates to the frame size are
   unspecified. Host: MKDIRs each ancestor, caps chunks to the negotiated frame minus 48 bytes.
   Sim: WRITE_BEGIN needs an existing parent (ERR 4).
4. **Keepalive:** the "PING at least every 10 s" is an INFO request (it also carries `boot_id`);
   PING is used for devices that do not answer INFO.
5. **Dynamic channels:** the responder of `control.OPEN` allocates (device: odd ids, host: even).
   The host does not open plugin channels yet; device OPENs get ERR 4/8.
6. **`tz_min` sign:** local minus UTC (−480 for PST), matching the golden vector.
7. **Unknown `kind` values** (> 3) are dropped as corrupt frames (the Python reference yields them;
   no observable difference since nothing handles them).
8. **Deframer overflow:** after an oversized block this implementation discards up to the next
   `0x00`; the Python reference restarts mid-block (only produces garbage frames that fail CRC).
9. `gpu_temp` is assumed signed like `cpu_temp`; log `lvl` uses the ESP-IDF scale (1 error … 5
   verbose); no minimum SUBSCRIBE interval is specified (host clamps to 250 ms); a response too
   large for the negotiated frame is replaced by ERR 7.
