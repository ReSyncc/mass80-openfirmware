# Sound feasibility probes

Findings: [`docs/research/sound.md`](../../docs/research/sound.md). Contract: [`docs/contracts/sound/`](../../docs/contracts/sound/README.md).

Everything builds with the system `clang` into `$SOUND_OUT` (default `$TMPDIR/m80-sound-probe`), never into the
repository. No global installs, no private frameworks, no AppleScript, no synthesized events.

**Safety rules the probes keep** (so they can run on a Mac someone is using): no input stream is ever opened (no IO
proc, no AudioUnit), so there is no microphone prompt and no orange indicator; no value is ever changed. The only
write is `same-volume` / `same-mute`: the default output's volume or mute set to the exact value just read, and only
after the property reports itself settable. Device names and bundle ids print as their byte length unless
`SOUND_PROBE_SHOW=1` (a device name can carry a person's name).

| path | what |
|---|---|
| `run.sh` | `./run.sh build`, then one mode per observation (below) |
| `coreaudio/sound_probe.c` | public CoreAudio only (`AudioObjectGetPropertyData`, `AudioObjectIsPropertySettable`, `AudioObjectAddPropertyListenerBlock`, `AudioObjectAddPropertyListener`) |
| `coreaudio/tcc_status.m` | the microphone consent state of the responsible app, read without asking (`+[AVCaptureDevice authorizationStatusForMediaType:]`) |

How to rerun each observation of `docs/research/sound.md`:

| observation | command | what to look at |
|---|---|---|
| consent untouched | `./run.sh tcc` before and after everything else | the same state both times (here: `not determined`) |
| default devices, transports, controls | `./run.sh info` | `default-out` / `default-in`; per device `transport` (four-char code: `bltn` built-in, `blue` Bluetooth, `hdmi`, `dprt` DisplayPort, `usb `, `airp` AirPlay, `virt` virtual, `ccwd` Continuity), `vmvc` (virtual main volume), `volm[...]`, `mute[...]` with `(settable)` / `(read-only)` / `absent`, `running-somewhere` |
| microphone in use, which app | `./run.sh procs` | per HAL client: `in=1` while it runs an input stream; `bundle=<n bytes>` (the app's bundle id, `SOUND_PROBE_SHOW=1` to read it) |
| listeners and idle cost | `./run.sh watch 60` and, in parallel, `./run.sh idle 60` | each callback as it fires; the last line: this process's CPU and wake-ups over the window, with and without listeners |
| listener delivery | `./run.sh watch 6 &` then `./run.sh info` in another shell after 2 s | `prs#` (process list) fires when the second probe connects to and leaves the HAL |
| function-pointer listeners, no run loop | `./run.sh watchfn 5 &` then `./run.sh info` after 2 s | `fn(other thread)` lines: delivered on a HAL thread with no run loop anywhere |
| the volume and mute writes are accepted | `./run.sh same-volume`, `./run.sh same-mute` (only on a Mac where an unchanged write is acceptable) | `set status=0`, `read back ... identical bits` / `unchanged`; whether the listener fired |

Not exercised on purpose (each would change something or ask for consent): changing the volume, the mute or the
default device to another value; opening an input stream (to see `running-somewhere=1` / `in=1`, and whether a muted
input really delivers silence); creating aggregate devices or taps.
