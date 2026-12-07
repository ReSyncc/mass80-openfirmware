# IPC: `sound.*`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types:
`m80_ipc::api::sound` (`host/crates/m80-ipc/src/api/sound.rs`); served by
`host/crates/m80d/src/features/sound/`. Contract: `docs/contracts/sound/ipc.md` (normative), examples
`docs/contracts/sound/fixtures/ipc_sound_*.json`; behaviour `docs/contracts/sound/README.md`, wire
`docs/contracts/sound/channel.md`.

The computer's volume, mute and microphone on the keyboard. The service reads the default output and input
of this computer (while sound is on), sends the keyboard what it should show on channel 9 (STATE, on change)
and applies the keyboard's three requests (SET_VOLUME, SET_MUTE, SET_MIC_MUTE), answering each with the values
read back. The two per-computer switches are not here: they are the Home section's `sound` and `sound_level`
(`home.set {"sound"}`, `home.set {"sound_level"}`; `m80ctl home set --sound on|off --sound-level on|off`);
`sound.get` reports them.

| method | params | result |
|---|---|---|
| `sound.get` | — | `Sound` |
| `sound.set_volume` | `{"volume": uint 0–100}` | `Sound` after the change |
| `sound.set_mute` | `{"muted": bool}` (the output) | `Sound` after the change |
| `sound.set_mic_mute` | `{"muted": bool}` (the microphone) | `Sound` after the change |

Topic **`sound`**: notification method `sound`, params the whole `Sound`; sent on subscribe and whenever a
member changes (a level, a mute, the microphone in use, a device or its name, the capability, a switch, the
keyboard's `device`). Never periodically.

## Types

* `Sound`: `{"enabled": bool, "level_bar": bool, "capability": Capability, "output": Output | null, "input":
  Input | null, "device": Device | null}`. `enabled` is `[home] sound`, `level_bar` `[home] sound_level`
  (reported as stored either way). While `enabled` is false `output` and `input` are null and nothing is
  observed.
* `Capability`: `{"level": "full" | "unavailable" | "unknown", "reason": text | null, "message": text | null,
  "source": "macos" | "windows" | "fake" | "none", "volume": bool | null, "mute": bool | null, "microphone":
  bool | null}`. Reasons (with `unavailable`): `not_supported` (no source for this system), `no_source` (none
  was given to this service: every test, every embedder but `main.rs`), `source_none` (`[sound] source =
  "none"`), `coreaudio_failed` / `wasapi_failed` (the system's audio service could not be read). `unknown` until
  the running source has reported its first snapshot. `volume`, `mute`, `microphone`: the current output has a
  volume / a mute the computer can set, there is a microphone; null unless `full`. **While sound is off**
  (`enabled` false) `sound.get` reads them once per call (one `read` of the source, nothing kept, no listener);
  the notification sent when sound is switched off carries one read made then. `message` is for people; do not
  parse it.
* `Output`: `{"name", "transport", "volume": 0–100 | null, "volume_settable", "muted": bool | null,
  "mute_settable"}`; `volume` is the level whenever the system reports one, `percent = floor(scalar × 100 +
  0.5)` (README "Levels"); `muted` null: no mute control. `transport`: `built_in`, `usb`, `bluetooth`, `hdmi`,
  `display_port`, `airplay`, `virtual`, `aggregate`, `other`.
* `Input`: `{"name", "muted": bool | null, "mute_settable", "in_use": bool | null}`; `in_use`: some app runs a
  microphone input (any microphone; never which app); null: the system cannot tell.
* `Device`: `{"on": bool, "requests": uint}`: `on` of the last STATE the keyboard accepted in this session
  (false before the first), `requests` the keyboard's requests answered in this session (IPC calls do not
  count); null while not linked or when the keyboard lacks `sound`.

## Methods

**`sound.get`** — never fails; works without a keyboard.

**`sound.set_volume`**, **`sound.set_mute`**, **`sound.set_mic_mute`** — the keyboard's path (one request at a
time, in arrival order, with the keyboard's): applied to the default device at that moment, read back, answered
with the resulting `Sound`. `set_volume` also unmutes the output when its mute can be set (decision S6). A
change made here reaches the keyboard as a STATE (and, with `level_bar`, as its level bar).

| when | error |
|---|---|
| `volume` not an integer 0–100, `muted` not a bool | `-32602` `{"key": <param>}` |
| sound off for this computer | `-32602` `{"key": <param>, "reason": "off"}` |
| capability `unavailable` (the source is not called) | `-32003` `{"reason": <capability reason>}` |
| no output device / no volume control / no mute control / no microphone | `-32602` `reason` `no_output` / `no_volume_control` / `no_mute_control` / `no_microphone` |
| the system returned an error | `-32602` `reason` `refused` |
| the system did not complete the change within 800 ms | `-32002` |

The keyboard gets the same outcomes as `{"ok": false, "reason"}` with the reasons of `channel.md` (`turned off
in app`, `not supported`, `no output`, `no volume control`, `no mute control`, `no microphone`, `not accepted`,
`no reply`), every request answered within 900 ms of its arrival; a malformed request is ERR 2 naming `vol` or
`muted`.

## When STATE is sent (channel 9)

Only to a keyboard advertising `sound`. At once on a new session (waiting up to 1 s for the source's first
snapshot, `{"on": false}` if it has not come; the real state at once when it does), on switching sound off and on
a lost capability (`{"on": false}`), and on switching sound on (after the source's first snapshot); otherwise
100 ms after the first change (later changes join it), never an identical payload, one in flight (the newest
after its answer), a STATE without an answer followed by the newest 10 s later if nothing changed. A request's
read-back becomes the service's state before its answer is sent, so no STATE sent after an answer reports older
values. Only the output's name crosses the link (cut to 64 bytes); the microphone's name stays on the computer.

## Configuration

`[sound]` in `config.toml` (validated at load; an invalid section is reported and the defaults used):

```toml
[sound]
source = "system"     # "system" | "none" | "fake"
fake_file = ""        # source = "fake" only
```

`"system"` is the source `m80d`'s `main.rs` gives the service (`features::sound::platform_source()`, its only
caller): CoreAudio on macOS, the endpoint APIs on Windows, none elsewhere (`not_supported`). Any other embedder
of the service, every test included, gives none and gets `no_source`. `"none"`: `source_none`. `"fake"`: the fake
source below, whatever was given.

**Every test that starts the real `m80d` binary sets `[sound] source = "none"` (or `"fake"`)** — the
`m80d` tests `cli.rs`, `lifecycle_run.rs`, `stop_on_request.rs`, the bridge's `lifecycle_real_m80d.rs` and the
cross-stack harness do — so no test reads or changes this computer's sound.

**The fake source** (`source = "fake"`; the cross-stack tests, never a product setting) reads `fake_file`
whenever its modification time (or length) changes, checked every 200 ms: `{"capability": {"level": "full" |
"unavailable", "reason": text | null} | absent (= full), "output": {"name", "transport", "volume": scalar |
null, "volume_settable", "muted": bool | null, "mute_settable"} | null, "input": {"name", "muted",
"mute_settable"} | null, "mic_in_use": bool | null, "refuse": text | null, "delay_ms": uint}` (example
`docs/contracts/sound/fixtures/fake_source.json`; the settable flags default to whether the value is given). A
request waits `delay_ms`, is appended to `<fake_file>.requests` as `{"req": "volume" | "mute" | "mic_mute",
"value": uint | bool, "t_ms": <unix ms>}` (every request that reaches it, refused ones too), fails with
`refuse` when set, else follows the macOS rules on the in-memory state and is reported. The file is never
rewritten: a later change of it wins.

## The sources

* **macOS** (`features/sound/macos.rs`, FFI `macos_sys.rs`): public CoreAudio only (frameworks CoreAudio,
  CoreFoundation and AudioToolbox, which declares the virtual main volume). The default output (`dOut`: name,
  transport, `vmvc` level and `mute` on the output scope with their settable flags) and input (`dIn `: name,
  input `mute`); in use = some HAL client but m80d runs input (`prs#` → `piri`, `ppid`), or, without the
  process list, an input-only device running somewhere (`gone`). Listeners (`AudioObjectAddPropertyListener`, a
  C callback that only wakes the source's thread): the defaults, the device list, the process list and `srst`
  on the system object; level, mute, alive and has-changed on the default output; mute and alive on the default
  input; `piri` on every process object. The thread re-reads, moves the listeners to the new defaults and
  processes, and reports a changed snapshot; `srst` adds every listener again; no timer runs. A request checks
  the property and its settable flag first (nothing written otherwise), writes, clears a settable mute that
  reads 1 for `Volume`, and reads everything back. The system object unreadable at start → `unavailable` /
  `coreaudio_failed` (tried again at every switch-on and every start). The logic is unit-tested against an
  injected property layer; **the real layer is not run by any test**.
* **Windows** (`features/sound/windows.rs`): COM (MTA) on the source's own thread, `IMMDeviceEnumerator` +
  `IMMNotificationClient`, `IAudioEndpointVolume` + `IAudioEndpointVolumeCallback` on the default render and
  capture endpoints, `IAudioSessionManager2` + `IAudioSessionNotification` + per-session `IAudioSessionEvents`
  on every active capture endpoint; name `PKEY_Device_FriendlyName`, transport from
  `PKEY_AudioEndpoint_FormFactor` and the device's enumerator name. **Not compiled and not run in this wave**
  (no Windows machine, no Windows target on the development Mac); the pure mappings are unit-tested.
* **Other systems**: none (`unavailable`, `not_supported`).

### Verifying the macOS source by hand (not part of the suite)

Not done by sound-host (the lane's rules forbid reading or setting this Mac's sound). On the development Mac,
with a private config whose `[sound]` is the default (`source = "system"`), against the emulator or a keyboard:

1. `m80ctl sound get`: `capability` `full` (`macos`), `output` the speakers or headphones in use with the menu
   bar's level, `input` the default microphone; `in_use` true while a call app has the microphone open (and the
   orange indicator shows).
2. The volume keys and the menu bar's slider: `m80ctl sound get` (or the `sound` notification) follows at once;
   the keyboard's level bar shows the change.
3. Only same-value writes are safe on a shared machine: `m80ctl sound volume <the current level>` and `m80ctl
   sound mute off` on an unmuted output must answer with the same values.
4. Plug headphones in, switch the default output: the snapshot follows; an HDMI display's output shows no volume
   control.
5. Open point 4 of the contract: whether the microphone's HAL mute silences an app that holds a stream, and
   whether the system indicator stays on (a call app needed). Open point 5: the locked screen and fast user
   switching (`kAudioHardwarePropertyUserSessionIsActiveOrHeadless` is logged at debug at every start).

### Must be verified on a real Windows machine (study §3)

1. COM initialisation from the unpackaged per-user `m80d`; that the enumerator is created (else `wasapi_failed`).
2. That the events fire: the volume keys, Settings, plugging headphones, a default-device change.
3. Capture-session states for a call app, a browser tab, a muted call; m80d's own sessions excluded.
4. Mute on USB and Bluetooth microphones; endpoints whose `IAudioEndpointVolume` does not activate.
5. `DEVPKEY_Device_EnumeratorName` on an endpoint's property store (the bus for `transport`); otherwise
   `other`.
6. Behaviour across lock, sleep and fast user switching.
7. Idle CPU and wake-ups.
8. Windows 10 22H2 and Windows 11 24H2/25H2; and that the module compiles for `x86_64-pc-windows-msvc`
   (`make -C host check-targets`).

## Privacy

At `info` and above only the capability (level, reason, source kind) and the switches are logged; device
names, levels, requests and the in-use fact at `debug`. Nothing is observed while sound is off (the source is
stopped). Which app uses the microphone is never read. Nothing is written to a file (the fake source's
`.requests` excepted) and nothing goes to the activity history. These methods serve local clients of the same
user only.

## CLI

`m80ctl sound get | volume <0-100> | mute on|off | mic-mute on|off` (one-to-one onto the methods; `--json` prints
the `Sound`); the switches are `m80ctl home set --sound on|off --sound-level on|off`.
