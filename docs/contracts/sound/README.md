# Contract: sound (the computer's volume, mute and microphone on the keyboard)

> Written by the sound contract author (2026-11-14) and confirmed the same day. Nothing here is
> built.
> Every point marked **Decided by the author, to be confirmed** is listed again in "Decisions".
>
> **Amended on 2026-11-15 (design hand-off; `design/foundations/wording.md` "Toast reasons (keyboard)", Sound;
> answered by the design and the maintainer).** Two
> of the reasons the service sends the keyboard change, so every keyboard toast speaks one language: `sound is off`
> becomes **`turned off in app`** ("sound is off" reads as muted) and `refused` (a `SourceError::Refused`, the system
> returned an error) becomes **`not accepted`**. Unchanged: `no volume control`, `no mute control`, `no microphone`,
> `no output`, `not supported`, `no reply`, and the keyboard's own `not accepted` for an ERR. Strings only: the IPC
> `data.reason` codes of `ipc.md` (`off`, `refused`, …, for the app, not shown on the keyboard), `SourceError` and
> every type are unchanged. Applied to "Requests", "On and off", the service tests and `channel.md`'s reason table;
> written in the contract, not in code (sound-host is not built; carried by wording-host). **Fixtures not changed:**
> the golden frame `sound_set_off_rsp` (`fixtures/vectors.json`, append only once committed) keeps `sound is off` and
> stays a valid frame — the service's answer while sound is off is `{"ok": false, "reason": "turned off in app"}`, and
> the lane that tests it against a frame appends one (e.g. `sound_set_off_app_rsp`) rather than changing this one;
> `fixtures/reconcile.json`'s two answers with the reason `refused` stay (they test that the keyboard shows whatever
> reason arrives, as `tests/test_m80fw_wave2.py` does).

The owner's request: a volume slider on the touch panel, entered from a speaker at the top right of Home, opening the
volume "and other controls that may be useful involving that", with the microphone's status. Behaviour and looks:
`design/components/keyboard/sound-entry.md`, `sound-panel.md`, `level-bar.md`, `design/screens/keyboard/home.md`,
`design/patterns/home-widgets.md` "Sound controls", `design/patterns/absent-data.md`, `design/screens/desktop/
appearance.md` (the Sound panel) — drafted by the design on 2026-11-14 (branch `design-system`; looks
provisional until the owner approves, the facts this contract relies on are stable). Feasibility:
`docs/research/sound.md` with the probes in `research/sound/`. Background: the screen module cannot change the
computer's volume itself; the vendor firmware's volume bar asked the vendor app to do it (`re/FINDINGS.md` §4); ours
asks `m80d`. The M-Panel faceplate is not an input device, and the key matrix, knobs and HID stay on the other
controller (channel 4 stays reserved for that).

This directory is normative for interfaces. Feature id **`sound`**. Device channel **9** (`channel.md`), HELLO
capability **`"sound"`**. Service ↔ UI: `ipc.md`. Fixtures, golden frames and the reference model: `fixtures/`.

This contract owns:
1. **Reading and setting the computer's sound** (sound-host): a `SoundSource` per OS — macOS through public CoreAudio,
   Windows through the documented endpoint and session APIs (compile-checked only), a fake for tests and the
   cross-stack scenario — observed by listeners, never polled.
2. **Channel 9**: the state to the keyboard on change (output name, volume or "no volume control", mute or "no mute
   control"; microphone present, muted, in use; the two per-computer switches) and three requests from the keyboard
   (SET_VOLUME, SET_MUTE, SET_MIC_MUTE), each answered with the read-back values or a reason.
3. **On the keyboard** (sound-fw): the entry point's content on Home, the sound panel's content (the output block, the
   microphone row, one further row registered by another feature), the requests with their rate limit and 1 s
   confirmation, and the level bar on every page.
4. **IPC** `sound.*`, topic `sound`, and the app's Sound panel on Appearance.

It does not own (requests in "Requests to other contracts"): the entry point's place on Home, Home's layout switch and
the panel's frame and closing rules (home contract, new seam **H3**); where the two switches are stored (home
contract, `[home] sound` and `[home] sound_level`); the toast's box the level bar shares (settings-device contract).

Not in v1: switching the output device and a device list (decision S1); the microphone's input level; naming the app
that uses the microphone; per-app volumes.

## Decisions

**S1–S20 are confirmed (2026-11-14)**, S10 as the author chose it (the two switches travel in channel 9 STATE and are stored in `[home]`).

**Decided by the maintainer** (2026-11-14), written in:

| # | decision | where |
|---|---|---|
| O1 | The computer is the only owner of the values. The keyboard shows the last state it was told and asks for changes; the service applies them and reports the result. No private API, no synthesized media keys, no AppleScript. | "On the computer", `channel.md` |
| O2 | A STATE on change only; SET_VOLUME (absolute, 0–100), SET_MUTE (output), SET_MIC_MUTE, each answered with a result and a reason like media's COMMAND; a rate limit on the device; bounds on every string; rules for link loss, HELLO, another computer, lock and sleep. | `channel.md`, "Link loss, other computers, lock and sleep" |
| O3 | An entry point on Home at the top right opening a controls panel with the volume and mute, the microphone, and room for rows of other features through a small registry seam; the panel never shows in safe mode; the seam between sound-fw and home-fw is stated with its stub. | "On the keyboard", "Seams" |
| O4 | A per-computer on/off for the feature, default on, consistent with Home's `media` flag. | "On and off" |
| O5 | Privacy: the microphone-in-use fact goes only to the keyboard (and local clients, S12), never to a log above debug nor to the activity history; device and app names likewise. | "Privacy" |
| O6 | IPC `sound.get`, `sound.set_volume`, `sound.set_mute`, `sound.set_mic_mute`, topic `sound`, with capability and reason fields like `media.get`. | `ipc.md` |
| O7 | A `SoundSource` trait per OS (macOS, Windows, fake); tests never touch the real audio system: the real source is inserted only in `main.rs`, like gaps1's login-item seam. | "Sources" |

**Decided by the author, to be confirmed** (the design's needs of 2026-11-14 are folded in;
where a decision follows the design it says so):

| # | decision | where |
|---|---|---|
| S1 | **No output switching and no device list in v1.** macOS has a public, settable default-device property (not exercised: a different value was forbidden in the study); Windows has no public API to set the default endpoint (only the undocumented `IPolicyConfig`). STATE has room for it later (unknown keys are ignored). | `channel.md` "Limits" |
| S2 | STATE is a REQ answered `{}` (as media M3), at most one in flight, the newest replacing a pending one. | `channel.md` |
| S3 | Presence means "controllable": `vol`, `muted` and `mic_muted` are sent only when the property exists **and** is settable; a level the computer can read but not set shows as "no volume control". | `channel.md` "STATE" |
| S4 | An ok answer carries the values read back after the change ("the computer echoes the new state", design); no STATE sent after an answer reports older values. A write of an unchanged value fires no system notification (observed), so the service never waits for one. | `channel.md`, "Requests" |
| S5 | Rate limit: requests leave on the link tick (100 ms): per method at most one per tick and one in flight; the newest value waits and replaces older ones; the last value of a drag is always sent unless the computer already has it (design: "at most every 100 ms while dragging and once more on release"). | `channel.md` "Device rules", `fixtures/reconcile.json` |
| S6 | **SET_VOLUME also unmutes** the output, as the systems' own volume sliders do; the keyboard never changes the mute look itself (design: "if the computer unmutes on a volume change, its echo shows it"). | `channel.md` |
| S7 | **Locked or asleep: nothing is refused and nothing is hidden**, the microphone in use included. The volume keys work on a locked computer; muting a call from the keyboard while the computer is locked is a reason to have the feature; a level and a mute are no secret. (Media hides titles while locked; these are not content.) | "Link loss, other computers, lock and sleep" |
| S8 | No computer, sound off or no source: **no entry point** (not a disabled one), following `absent-data.md` "Media absent" and the design's states. | "On the keyboard" |
| S9 | **Seam split.** home-fw owns the entry point's target and place, Home's layout switch while the panel is open, the panel's frame (the widget-panel look) and every closing rule; sound-fw draws what is inside the target and the panel, owns the requests, the further-row registry and the level bar. New seam **H3** (`home_corner.h`, owner home-fw), requested from the home contract. | "Seams" |
| S10 | **The two switches** live in this computer's Home settings: `[home] sound` (show sound controls on Home; also: read the computer's sound at all) and `[home] sound_level` (show the level bar), default on, set by `home.set`, part of the Home profile part; they reach the keyboard **over channel 9** (STATE `on`, `hud`), **not** in `home.cbor`: the keyboard needs them only with a STATE, so neither home-fw nor the section's bytes change. (The design asks for them "stored with this computer's Home settings so they reach the keyboard in its profile": the storage follows it, the delivery does not; see open point 3.) | "On and off" |
| S11 | **Microphone in use** = some app runs an input stream on any microphone: macOS `kAudioProcessPropertyIsRunningInput` of any HAL client but m80d (fallback `kAudioDevicePropertyDeviceIsRunningSomewhere` on input-only devices); Windows an active session on any active capture endpoint. It is the moment the system's microphone indicator shows; it does not mean sound is recorded (an app may hold a muted stream). | "Microphone in use" |
| S12 | IPC carries the device names and the in-use fact to local clients of the same user (the app's "This computer" row and test controls), like media's titles; never above debug in logs. | "Privacy", `ipc.md` |
| S13 | Sound records nothing in the activity history; no kind is allocated. | "Privacy" |
| S14 | Only the output's name crosses the link (64 bytes); the microphone's name stays on the computer (IPC only). | `channel.md` |
| S15 | Levels: `percent = floor(scalar × 100 + 0.5)` clamped to 0–100 (computed in f64 from the system's f32), `scalar = percent / 100`. | "Levels" |
| S16 | No mute emulation: an output or microphone without a mute control has none on the keyboard (no "volume 0 and remember"). | `channel.md` |
| S17 | **Confirmation within 1 s** (design): the keyboard gives up 1 s after sending; the service gives the system 800 ms and answers within 900 ms. The study measured 7 ms for a volume write on macOS; Windows is unmeasured. | `channel.md` |
| S18 | **One further row in v1** (design: three rows in all); among registered rows the first in (`order`, `id`) order whose `shown()` is true when the panel opens is shown. Registration order is link order and not stable, so it does not decide. | "S2. Further rows" |
| S19 | The level bar is sound-fw's; it shares the toast's box through two small calls requested from the settings-device contract (`sd_toast_dismiss`, `sd_toast_set_show_hook`). | "The level bar", "Requests" |
| S20 | With sound off, `sound.get` still reports the three capability flags (one read per call, nothing kept, no in-use, no names), so the app's "This computer" row can say what this computer offers. | `ipc.md` |

## Privacy

* **What is read**: the default output's name, transport, level and mute; the default input's name and mute; whether
  any app runs a microphone input — only while sound is on for this computer (`[home] sound`). With sound off no
  listener runs; `sound.get` reads the capability flags once per call (S20) and keeps nothing.
* **Where it goes**: to the keyboard over the USB link (the output's name, level, mutes, microphone present and in
  use) and to local IPC clients of the same user. Never to a network, never to a file.
* **Which app**: never read or sent. macOS can name it through public API (the study observed bundle ids for 36 of
  39 HAL clients without consent); this contract does not use it.
* **Logs**: at info and above only the capability (level, reason, source kind) and the switches; device names, levels
  and the in-use fact at debug only.
* **Activity history**: nothing is recorded (S13), because the history is kept on disk for 30 days.
* **On the keyboard**: everything lives in RAM; nothing is written to the SD card.

## On the computer (sound-host)

### Sources

```
 sound controller (tokio task): switches, snapshot, STATE to the device, requests, IPC
        ▲  SourceEvent (Changed(Snapshot), Capability)        │ read() / apply(Request) through spawn_blocking
        │                                                     ▼
  SoundSource: macOS (CoreAudio) | Windows (endpoints, sessions) | fake | none
```

`host/crates/m80d/src/features/sound/source.rs` (internal to sound-host, fixed here so the structure is reviewable and
tests can inject a source):

```rust
/// How the output reaches the person (IPC `Output.transport`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport { BuiltIn, Usb, Bluetooth, Hdmi, DisplayPort, Airplay, Virtual, Aggregate, Other }

/// The default output device as read now.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub name: String,
    pub transport: Transport,
    /// 0.0..=1.0 as the system reports it; None = no level at all.
    pub volume: Option<f32>,
    pub volume_settable: bool,
    /// None = no mute control.
    pub muted: Option<bool>,
    pub mute_settable: bool,
}

/// The default input device as read now.
#[derive(Debug, Clone, PartialEq)]
pub struct Input { pub name: String, pub muted: Option<bool>, pub mute_settable: bool }

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    pub output: Option<Output>,     // None = no output device
    pub input: Option<Input>,       // None = no input device
    /// Some app runs an input stream on any microphone (README "Microphone in use"); None = cannot tell.
    pub mic_in_use: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level { Full, Unavailable }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capability { pub level: Level, pub reason: Option<&'static str>, pub message: Option<String> }

#[derive(Debug, Clone, PartialEq)]
pub enum SourceEvent { Changed(Snapshot), Capability(Capability) }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// 0..=100; also unmutes the output when it has a settable mute (decision S6).
    Volume(u8),
    Mute(bool),
    MicMute(bool),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    #[error("no output")] NoOutput,
    #[error("no volume control")] NoVolumeControl,
    #[error("no mute control")] NoMuteControl,
    #[error("no microphone")] NoMicrophone,
    #[error("refused: {0}")] Refused(String),
    #[error("not supported")] Unsupported,
}

pub trait SoundSource: Send + Sync + 'static {
    /// Starts observing (system listeners, no polling) and returns at once. Sends `Changed` with the first snapshot
    /// as soon as it is read, then after every change; a change is reported once, never repeated unchanged.
    fn start(&self, events: tokio::sync::mpsc::UnboundedSender<SourceEvent>) -> Result<(), SourceError>;
    /// Removes every listener and stops the source's thread; idempotent; `start` may follow.
    fn stop(&self);
    /// One read of the current devices, also while stopped. Blocks (called through spawn_blocking).
    fn read(&self) -> Result<Snapshot, SourceError>;
    /// Applies `req` to the current default device and returns the snapshot read back right after it. Blocks.
    fn apply(&self, req: Request) -> Result<Snapshot, SourceError>;
}
```

In `host/crates/m80d/src/features/sound/mod.rs`:

```rust
/// The real source for this system, put into `ServiceOptions::extensions` by `main.rs` **only**.
pub struct InjectedSource(pub std::sync::Arc<dyn source::SoundSource>);   // Debug implemented by hand
/// macOS: CoreAudio; Windows: endpoints and sessions; elsewhere: the none source (`not_supported`).
pub fn platform_source() -> InjectedSource;
```

**Which source runs** (`[sound] source`): `"system"` (default) = the `InjectedSource` taken from
`init.extensions` in `build`, and when none was injected (every test, every embedder but `main.rs`) the none source
with capability unavailable, reason `no_source`; `"none"` = the none source, reason `source_none`; `"fake"` = the fake
source ("Fake source"), whatever was injected. Tests inject their own `InjectedSource(Arc<FakeSound>)`; no test calls
`platform_source()`. OS calls run on the source's own thread or in `spawn_blocking`; the controller never blocks;
`unsafe` stays in `features/sound/macos_sys.rs` and `features/sound/windows.rs` with `#[allow(unsafe_code)]`, following
the GPU-stats and idle-source precedent (`host/crates/m80d/Cargo.toml` lint comment).

### Which devices

The **output** is the system's default output device (macOS `kAudioHardwarePropertyDefaultOutputDevice`; Windows
`GetDefaultAudioEndpoint(eRender, eConsole)`), the one the menu bar's or the taskbar's volume controls. The
**microphone** is the default input device (`kAudioHardwarePropertyDefaultInputDevice`; `eCapture, eConsole`). When
the default changes (headphones plugged in, a display connected), the source follows it and reports the new snapshot;
a request always goes to the default **at the moment it is applied**, as the volume keys do.

### macOS (CoreAudio, public API only; observed in `docs/research/sound.md`)

| need | property (scope; element main) |
|---|---|
| name, transport | `kAudioObjectPropertyName` (CFString), `kAudioDevicePropertyTransportType`: `bltn` built_in, `usb ` usb, `blue` / `blea` bluetooth, `hdmi`, `dprt` display_port, `airp` airplay, `virt` virtual, `grup` aggregate, else other |
| level | `kAudioHardwareServiceDeviceProperty_VirtualMainVolume` (output) through `AudioObjectGetPropertyData` / `AudioObjectSetPropertyData` (Float32); settable from `AudioObjectIsPropertySettable` |
| mute | `kAudioDevicePropertyMute` (output; input for the microphone), UInt32 |
| in use | `kAudioHardwarePropertyProcessObjectList`, per process `kAudioProcessPropertyIsRunningInput` and `kAudioProcessPropertyPID` (m80d's own pid excluded); without the list (`AudioObjectHasProperty` false): any device with input streams and **no** output streams whose `kAudioDevicePropertyDeviceIsRunningSomewhere` is 1; no such device readable: None |

* **Listeners** with `AudioObjectAddPropertyListener` (C callbacks; the study observed them delivered on a HAL thread
  with no run loop anywhere in the process): on the system object `DefaultOutputDevice`, `DefaultInputDevice`,
  `Devices`, `ProcessObjectList`, `ServiceRestarted`; on the default output its level, mute, `DeviceIsAlive`,
  `DeviceHasChanged`; on the default input its mute and `DeviceIsAlive`; on every process object
  `IsRunningInput` (added and removed as the list changes). A callback only wakes the source's thread, which re-reads
  the snapshot and sends `Changed` if it differs; on a default-device change the per-device listeners move; on
  `ServiceRestarted` every listener is added again. No timer runs (the study: 53 listeners cost 0.07 ms of CPU per
  minute and no idle wake-up).
* **apply**: check `AudioObjectHasProperty` and the settable flag (else `NoVolumeControl` / `NoMuteControl`, no write),
  write, then read every value back. `Volume(p)`: write `p / 100` to the level, then, if the mute exists, is settable
  and reads 1, write 0. A non-zero `OSStatus` → `Refused("refused")` (the status logged at debug). No default device →
  `NoOutput` / `NoMicrophone`.
* `start` fails when the system object cannot be read → capability unavailable, reason `coreaudio_failed`; tried again
  at every switch-on and every m80d start.
* Frameworks `CoreAudio` and `CoreFoundation` through `#[link(name = …, kind = "framework")]`, as the idle source does;
  no new crate.

### Windows (documented APIs; compile-checked only, never run in this wave)

As `docs/research/sound.md` §3: COM (MTA) on the source's own thread; `IMMDeviceEnumerator` with an
`IMMNotificationClient` (default device, state, added, removed); `IAudioEndpointVolume` on the default render and
capture endpoints with `IAudioEndpointVolumeCallback` (`Get/SetMasterVolumeLevelScalar`, `Get/SetMute`; settable =
the interface activates); `PKEY_Device_FriendlyName` and `PKEY_AudioEndpoint_FormFactor` (headphones, speakers,
headset → built_in or usb by the endpoint's bus where known, else other; `DigitalAudioDisplayDevice` → hdmi);
`IAudioSessionManager2` on every active capture endpoint with `IAudioSessionNotification` and per-session
`IAudioSessionEvents` (in use = a session in `AudioSessionStateActive` whose process is not m80d). Failure to create
the enumerator → unavailable, reason `wasapi_failed`. The list of what must be verified on a real machine is the
study's §3 and is copied into `host/docs/ipc/sound.md` by sound-host.

### Fake source

`[sound] source = "fake"` with `fake_file = "<path>"` (the cross-stack tests; never a product setting). The file
(example `fixtures/fake_source.json`) holds `{"capability": {"level": "full" | "unavailable", "reason": text | null} |
absent (= full), "output": {…Output, volume as a scalar} | null, "input": {…Input} | null, "mic_in_use": bool | null,
"refuse": text | null, "delay_ms": uint}`. The source re-reads it when its modification time changes (checked every
200 ms) and reports the snapshot. `apply` follows the macOS rules on its in-memory state (settable flags, unmute on
`Volume`, the errors), waits `delay_ms` first, fails with `Refused(refuse)` when `refuse` is set, reports the new
snapshot, and appends one line `{"req": "volume" | "mute" | "mic_mute", "value": uint | bool, "t_ms": <unix ms>}` to
`<fake_file>.requests`. It never rewrites the file (a later change of the file wins, as a change on the computer would).

### Levels

The system's level is a scalar 0.0–1.0 (macOS's virtual main volume: the menu bar slider's position; Windows' master
volume scalar). `percent = floor(f64(scalar) × 100 + 0.5)`, clamped to 0–100; not a number → no level. `scalar = p /
100` as an f32. `percent(scalar(p)) == p` for every p (`fixtures/levels.json`).

### From the snapshot to STATE

`fixtures/states.json` holds a case per rule:
* Sound off (`[home] sound` false) or capability unavailable → `{"on": false}`.
* Otherwise `on` true; `hud` true when `[home] sound_level` is true (else absent); with an output: `name` (cut to 64
  bytes at a character boundary), `vol` when the level exists and is settable, `muted` when the mute exists and is
  settable; `mic` = there is an input; with one: `mic_muted` when its mute exists and is settable, `mic_use` when the
  source can tell.

### When STATE is sent

1. **New session** (handshake with a device advertising `sound`): the current STATE at once. If the source has not
   reported its first snapshot in this service run, the first STATE waits for it up to 1 s and is `{"on": false}` if
   it has not come by then (the real one follows when it does).
2. **A change** of the payload: after a 100 ms coalescing window from the first change (later changes join it);
   identical payloads are not sent; nothing is periodic.
3. **Switched off, capability lost**: `{"on": false}` at once (no window). **Switched on**: the source starts; the
   STATE follows its first snapshot.
4. One STATE in flight, the newest replacing a pending one (`channel.md`).
5. After a request: the controller's snapshot is the one `apply` returned, before the answer is sent; a STATE that
   follows (rule 2) is never older than the answer.

### Requests

A SET_* from the device (or the IPC method of the same name) is decoded (ERR 2 naming the key, `channel.md`), then:
sound off → `turned off in app`; capability unavailable → `not supported`; else `apply` through `spawn_blocking` with
an 800 ms limit (`no reply` after it; the late result, if any, is reported by the source as a change); `SourceError` →
its reason (`no output`, `no volume control`, `no mute control`, `no microphone`, `not accepted` for `Refused(_)`, `not
supported`; *amended 2026-11-15*, were `sound is off` and `refused`). One
request at a time, in arrival order, deduplicated on (`chan`, `seq`) for the session; every request answered within
900 ms. An ok answer's members are read from the returned snapshot with STATE's presence rules.

### On and off

`[home] sound` (show sound controls on Home; the design's "Show sound controls on Home", default on) and `[home]
sound_level` ("Show the level when volume changes", default on), owned by the home feature and read by sound-host
through `home::layout(h)` (`HomeLayout.sound`, `HomeLayout.sound_level`, the home contract's seam H2 as amended by the
request below). sound off: the source is stopped (no listener, nothing observed), `{"on": false}` is sent, every
request is answered `turned off in app`. The level-bar switch only changes `hud`.

### Microphone in use

As decision S11. The fact is the system's, readable without the microphone consent and without opening a stream
(observed: the consent state stayed "not determined"). It is **true** while any app runs an input stream, also on a
microphone that is not the default, and also while that app shows itself muted; **false** when none does; absent when
the system cannot tell (the fallback found no input-only device, a Windows endpoint whose sessions cannot be read).

### Link loss, other computers, lock and sleep

* **Link lost**: nothing is sent; the device discards its state after 15 s. The next handshake sends the current STATE
  (rule 1). Requests in flight are answered if the link still carries them; the device has given up after 1 s.
* **Another computer (KVM)**: its HELLO makes the device discard this computer's state; that computer's service sends
  its own (the state shown is always the active computer's). This service, unlinked, sends nothing.
* **Locked** (the power feature's user state `locked`): nothing changes (decision S7): the state is sent and requests
  are applied as usual.
* **Going to sleep** (`suspending`): requests are answered as usual (the system may not apply them); a sleep usually
  ends the link (USB suspend), and the next handshake sends the state of the woken computer.

### Configuration

`[sound]` in `config.toml` (validated at load; an invalid section is reported and the defaults used):

```toml
[sound]
source = "system"     # "system" | "none" | "fake"
fake_file = ""        # source = "fake" only
```

The two switches are not here: they are `[home] sound` and `[home] sound_level` (decision S10).

## On the keyboard (sound-fw)

Everything below is `firmware/components/sound/` (`REQUIRES home settings_device power appstate ui`, linked
whole-archive). Looks: the design files named at the top; the regions are screen pixels of the 480 x 480 panel.

### Channel 9 and the state

* `M80_CHANNEL(sound, .chan = 9, .name = "sound", .cap = "sound", …)`: STATE (`channel.md` device rules) into
  sound-fw's own state (a mutex shared by the link task and the LVGL task); requests are sent from an `M80_TICK`.
* `M80_ON_HELLO` and `appstate_linked()` false: the state is discarded (`on` false), what waits is dropped, answers in
  flight are ignored, the panel closes (`home_corner_panel_close()`), the level bar leaves.
* Safe mode: never runs (the safe-mode loop starts no component); so neither the entry point nor the panel nor the
  level bar ever shows there.

### The entry point (`design/components/keyboard/sound-entry.md`)

sound-fw is the H3 corner item (`HOME_CORNER(sound_entry, …)`, "Seams"); home-fw places its target (x 392–463,
y 10–65) on Home in both layouts and tells it the look and whether the panel is open.
* `visible()`: a STATE of this session was applied and its `on` is true.
* Inside the target: the speaker glyph (28 px at 428, 24) `volu`, or `volx` while the output is muted; the microphone
  glyph (20 px at 392, 28) only while `mic_use` is true: `mic` (in use), `micoff` (in use and muted); the open box
  (420, 16, 44 x 44) filled while the panel is open; the pressed look while a finger is on the target. Colours and
  tokens: the design file (no image / on an image by `home_look_t.on_image`).
* Every glyph follows the computer's state, never the tap. Conformance: `fixtures/present.json` `entry`.

### The sound panel (`design/components/keyboard/sound-panel.md`)

home-fw opens it on a tap of the target, switches Home to the with-widgets layout, hides the widgets, draws the panel
body (x 16–463 from y 132, the widget-panel look) and closes it by its rules (H3). sound-fw fills it
(`panel_build`, `panel_refresh`; `panel_height()` = 200, or 272 with a further row):
* **Output block** (panel y 16–128): label `OUTPUT`, the device's name (cut with "..." to the room before the value),
  the value (`<n>%`, `MUTED`, or `—` without a volume control), the mute button (32, 188, 56 x 56; `volu` / `volx`;
  disabled without a mute control), the slider band (100, 188, 348 x 56; bar 100, 206, 348 x 20) or, without a volume
  control, the line `THIS OUTPUT HAS NO VOLUME CONTROL` and no target there.
* **Microphone row** (panel y 128–200): glyph, title, status line and pill per `fixtures/present.json` `panel.mic`
  (the design's microphone table): `MUTE` / `UNMUTE`; no pill with no microphone ("No microphone", `NOT FOUND`).
  Two states the design does not show are this contract's until it does (design request D-S6): a microphone without a
  mute control shows no pill; an in-use fact the computer cannot give shows no status line (or `MUTED` when muted).
* **A further row** (panel y 200–272), from the registry "S2. Further rows", at most one (decision S18).
* Changes from the computer (the knob, the menu bar) while open update the panel in place and raise no level bar.

### Requests from the keyboard

The executable rules are `fixtures/reconcile.json` (the reference model is `Keyboard` in `fixtures/gen_fixtures.py`);
the wire rules are `channel.md` "Device rules". In words:
* **Volume**: touch down on the band moves the thumb to the finger at once; dragging follows it (value =
  round((x − 100) / 348 × 100), clamped to 0–100). Requests leave on the tick (S5). While the finger is down and until
  the last request is answered the thumb shows the finger's (then the requested) value: a STATE or an earlier answer
  never moves it. The last answer places it (the computer's value, e.g. 38 for 37); a refusal, an ERR or 1 s without an
  answer puts it back to the computer's last value with the toast. The mute look follows the computer: a volume change
  while muted shows "MUTED" until the answer says otherwise (S6).
* **Output mute** (the button) and **microphone mute** (the pill): a tap asks for the opposite of what the computer
  last reported; nothing on screen changes until the answer (or a STATE). A second tap before the answer asks for the
  same value and sends nothing.
* **Toasts** (`sd_toast(SD_TOAST_FAILED, …)`): `Volume failed: <reason>`, `Mute failed: <reason>`, `Unmute failed:
  <reason>`, `Mic mute failed: <reason>`, `Mic unmute failed: <reason>` (design's labels, D-S2: the longest fits the
  384 px toast box in both typefaces); reasons as the
  service sent them, `no reply` after 1 s, `not accepted` for an ERR. Only the last request of a method shows one.
* A request is never sent while the state is discarded, `on` is false or the link is down.

### The level bar (`design/components/keyboard/level-bar.md`)

sound-fw's own overlay on `lv_layer_top()` in the toast's box (16, 408, 448 x 56): glyph (32, 426, 20 px), bar (64,
432, 308 x 8, `bar.md`), value box (384, 418, 64 x 36). Conformance: `fixtures/level_bar.json`.
* **Shown or updated** when a STATE of the session changes `vol` or `muted` from the previous STATE of the same session
  (both present before and after; a control appearing or going, another output with the same level, the first STATE
  of a session never show it), while `hud` is true, the panel is closed, the display is ON or DIM
  (`power_core_state()`), and the pager has started (the `screen` UI text is not empty: never over the start-up
  screen). Held `UI_MOTION_HUD_MS` (2000) after the last change. Not shown while OFF or on the ambient clock; it never
  wakes the display.
* Never takes touches (not clickable: a touch goes to the page under it). Like a toast it closes the navigation strip
  (`ui_chrome_set_hidden(true)`).
* **The toast's box is shared**: before showing, sound-fw calls `sd_toast_dismiss()`; through
  `sd_toast_set_show_hook()` it removes the level bar right before any toast shows (request to settings-device).
* Leaves at once when `on` turns false, the link is lost or a HELLO comes.

### Glyphs

`volu`, `volx`, `mic`, `micoff` at 28 and 20 px (`design/assets/icons/map.json`; `volx` and `mic` are in the design
session's icon set and arrive with its hand-off), rasterised to A8 bitmaps by a generator in the component (as
settings-device's `icons/gen_icons.py`) and tinted at draw time.

### Diagnostics and test hooks

GET **`dbg.sound`** → `{"on": bool, "hud": bool, "name": text | null, "vol": uint | null, "muted": bool | null,
"mic": bool, "mic_muted": bool | null, "mic_use": bool | null, "thumb": uint | null, "pending": [text], "entry":
"hidden" | "volu" | "volx", "mic_glyph": "mic" | "micoff" | null, "panel": bool, "row": text | null, "level_bar": text |
null, "states": uint, "requests": uint}` (`thumb` the volume shown; `pending` the methods with a request in flight or
waiting; `row` the further row shown; `level_bar` its value text while shown; `states` STATEs applied since boot,
`requests` requests sent).
SET **`dbg.sound`** `{"entry": bool}`: builds (true) or removes the entry point's target alone at its place on a
full-screen container on `lv_layer_top()` (`color.bg`), refreshed every `UI_REFRESH_MS`, a tap opening `{"panel"}`;
`{"panel": bool}`: builds or removes the panel content in a widget-panel body that sound-fw draws itself at 16, 132 in
the same container; `{"on_image": bool}` with either: the on-image look over a black backdrop. These let sound-fw test
before home-fw implements H3.

## The app (sound-ui)

A **"Sound"** panel contributed to the Appearance page through the UI panel slot (`docs/contracts/imaging/` "The UI
panel slot"; slot `appearance`, **order 400**), as `design/screens/desktop/appearance.md` (Sound) specifies:
* Head "Sound" with the fixed pill "<Computer> only" (`profile.get` `name`; "This computer only" when unknown), the
  description "Volume and microphone controls on the keyboard’s Home screen."
* Row "Show sound controls on Home" with its caption and a switch → `home.set {"sound"}`; row "Show the level when
  volume changes" with its caption and a switch → `home.set {"sound_level"}` (disabled while the first is off).
* Row "This computer" with the capability value from `sound.get` `capability` (`volume`, `mute`, `microphone`), the
  glyphs and words of the design's table; unavailable: "Not available on this computer" with `message` as the caption
  and both switches disabled.
* `sound` and `home` notifications update the panel; no colour literal in `src/features/sound/**`. Its own client
  method for `home.set` (as home-ui's `homeComputerName()` calls `profile.get`).
* Test controls (a level and the two mutes through `sound.set_*`) are not in the design's panel; the methods are there
  for `m80ctl` and a later design.

## Seams

Stubs are committed by the maintainer with the scaffold, before the lanes branch; the owning lane keeps the
signatures (`docs/contracts/README.md` "Seams between lanes").

### H3. Home corner item and its panel (owner **home-fw**; consumer sound-fw) — requested from the home contract

`firmware/components/home/include/home_corner.h` (the consumer component `REQUIRES home` and is linked
whole-archive):

```c
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "lvgl.h"
#include "m80_reg.h"
#include "home_widget.h"            /* home_look_t, HOME_PANEL_W */

/* The corner item's target, screen pixels, the same in both Home layouts (design sound-entry.md). */
#define HOME_CORNER_X 392
#define HOME_CORNER_Y 10
#define HOME_CORNER_W 72
#define HOME_CORNER_H 56
/* Nothing else of Home's enters x HOME_CORNER_CLEAR_X..463, y 10..65 (the target plus an 8 px gap). */
#define HOME_CORNER_CLEAR_X 384
/* While the corner item is visible, the idle layout's chip is cut with "..." at this width (centred: x 96..383). */
#define HOME_CHIP_IDLE_MAX_W_CORNER 288
/* The corner item's panel replaces every widget, from this y (x 16, HOME_PANEL_W wide). */
#define HOME_CORNER_PANEL_Y 132

typedef struct home_corner {
    struct home_corner *next;   /* registry use */
    const char *id;             /* set by the macro */
    /** LVGL task, every UI_REFRESH_MS: show the target now? Never shown in Home's no-computer state. */
    bool (*visible)(void *ctx);
    /** LVGL task: fill `target` (HOME_CORNER_W x HOME_CORNER_H at its place; transparent, clickable, LV_STATE_PRESSED
     *  while a finger is on it); at every build of Home's layout or look. */
    void (*build)(void *ctx, lv_obj_t *target, const home_look_t *look);
    /** LVGL task, every UI_REFRESH_MS while built: update inner parts only. */
    void (*refresh)(void *ctx, const home_look_t *look, bool panel_open);
    /** LVGL task: the target and its children are about to be deleted. Optional. */
    void (*release)(void *ctx);
    /** LVGL task, when the panel opens: its height (it must end by y 464). */
    int (*panel_height)(void *ctx);
    /** LVGL task: fill `panel` (HOME_PANEL_W x height at 16, HOME_CORNER_PANEL_Y; fill, rim, corners are home-fw's). */
    void (*panel_build)(void *ctx, lv_obj_t *panel, const home_look_t *look);
    /** LVGL task, every UI_REFRESH_MS while open: update inner boxes only. */
    void (*panel_refresh)(void *ctx, const home_look_t *look);
    /** LVGL task: the panel is closing; it and its children are about to be deleted. Optional. */
    void (*panel_release)(void *ctx);
    /** No touch on the panel for this long closes it (sound: UI_MOTION_SOUND_CLOSE_MS); 0 = never. */
    uint32_t panel_close_ms;
    void *ctx;
} home_corner_t;

/*   HOME_CORNER(sound_entry, .visible = se_visible, .build = se_build, .refresh = se_refresh,
 *               .panel_height = sp_height, .panel_build = sp_build, .panel_refresh = sp_refresh,
 *               .panel_release = sp_release, .panel_close_ms = UI_MOTION_SOUND_CLOSE_MS);           */
#define HOME_CORNER(id_, ...)                                                                          \
    static home_corner_t home_corner_##id_;                                                           \
    M80_REG_CTOR(home_corner_##id_##_ctor) { home_corner_register(&home_corner_##id_); }              \
    static home_corner_t home_corner_##id_ = { .id = #id_, __VA_ARGS__ }

void home_corner_register(home_corner_t *c);
/** The corner item's panel is open now. Any task. */
bool home_corner_panel_open(void);
/** Close the panel if it is open (one full repaint). LVGL task. */
void home_corner_panel_close(void);
```

Rules (normative for home-fw):
1. **One corner item** (a second registration is reported as a registry conflict and ignored). Callbacks run on the
   LVGL task with the LVGL lock held and must not block.
2. **The target** exists in the idle and widgets states while `visible()` is true, above every other Home object; never
   in the no-computer state. Showing or hiding it repaints the target only (and the idle chip, rule 3), never the
   layout. Pixel shift moves it with Home.
3. **Clear zone**: while the target is visible the idle chip is cut with "..." at 288 px (centred, it ends at x 384);
   nothing of Home's (chip, clock run, date line) enters x 384–463, y 10–65 in either layout.
4. **A tap** (press and release inside the target) opens the panel when it is closed and closes it when it is open.
5. **Open**: Home uses its widgets layout (an idle Home switches to it: compact clock, date line with the chip); no
   widget is built (their `release` is called) and the panel body is drawn at 16, 132, `HOME_PANEL_W` x
   `panel_height()`, with the widget-panel look of the current look (`color.surface` + `color.line`, or `image.panel`
   + `image.line`), then `panel_build`; the background stays what it was when the panel opened (a background change
   asked meanwhile applies at closing). One full repaint.
6. **While open**: every press, drag and release on the panel restarts the `panel_close_ms` timer; a press anywhere
   else on the screen (the target excepted, rule 4) closes the panel and is not delivered (no button presses, the pager
   does not move); `panel_refresh` and the minute clock keep running.
7. **Closes** on: a tap on the target; a press outside (rule 6); `panel_close_ms` without a touch; the display leaving
   ON (`power_core_state()`: dimming, off, ambient); the no-computer state; `visible()` false; Home no longer the page
   shown; `home_corner_panel_close()`. Closing calls `panel_release` and rebuilds the layout Home had, with its widgets
   and the current background, in one full repaint.
8. GET `dbg.home` gains `"corner": {"id": text, "visible": bool, "panel": bool} | null`.

**Stub** (maintainer, with the scaffold, in `firmware/components/home/`): the header; `home_corner_register` keeps the
item (conflicts as rule 1); `home_corner_panel_open` returns false; `home_corner_panel_close` does nothing; Home builds
no target (nothing observable changes). sound-fw tests its item through its own `dbg.sound` hooks.

### S2. Further rows of the sound panel (owner **sound-fw**; consumers: later features, first candidates the keyboard's screen brightness and media transport — not specified here)

`firmware/components/sound/include/sound_panel.h` (the consumer component `REQUIRES sound` and is linked
whole-archive):

```c
#pragma once
#include <stdbool.h>
#include "lvgl.h"
#include "m80_reg.h"
#include "home_widget.h"            /* home_look_t */

#define SOUND_ROW_W 416             /* row x 0 = screen x 32 */
#define SOUND_ROW_H 72              /* the hairline at its top is sound-fw's */
#define SOUND_ROWS_MAX 1            /* further rows shown at once in v1: three rows in all (design) */

typedef struct sound_row {
    struct sound_row *next;         /* registry use */
    const char *id;                 /* set by the macro */
    int order;                      /* candidates in (order, id) order; 100 and up */
    /** LVGL task, when the panel opens: offer this row now? The first offering row in (order, id) order is shown. */
    bool (*shown)(void *ctx);
    /** LVGL task: fill `row` (SOUND_ROW_W x SOUND_ROW_H at screen 32, 332): an icon tile with a title, a status line
     *  and at most one pill, or a title, a value and a slider band (design sound-panel.md "Rows", "Slider row"). */
    void (*build)(void *ctx, lv_obj_t *row, const home_look_t *look);
    /** LVGL task, every UI_REFRESH_MS while the panel is open: update inner boxes only. */
    void (*refresh)(void *ctx, const home_look_t *look);
    /** LVGL task: the panel is closing. Optional. */
    void (*release)(void *ctx);
    void *ctx;
} sound_row_t;

/*   SOUND_ROW(screen_brightness, .order = 100, .shown = sb_shown, .build = sb_build, .refresh = sb_refresh);  */
#define SOUND_ROW(id_, ...)                                                                            \
    static sound_row_t sound_row_##id_;                                                               \
    M80_REG_CTOR(sound_row_##id_##_ctor) { sound_row_register(&sound_row_##id_); }                    \
    static sound_row_t sound_row_##id_ = { .id = #id_, __VA_ARGS__ }

void sound_row_register(sound_row_t *r);
```

Rules: a row is one action and never scrolls or opens a sub-page (design); a touch in the row restarts the panel's
timer (home-fw sees it, H3 rule 6); a second registration of a row id is a registry conflict and ignored. **Stub**
(maintainer, with the scaffold): the header and a `sound_row_register` that keeps the list, so a later lane can
register a row before sound-fw merges.

### Service

* **`platform_source()`** (owner sound-host): **stub** with the scaffold in `features/sound/mod.rs`, returning the none
  source (`not_supported`), so that `main.rs`'s one line compiles before sound-host merges.
* **`HomeLayout.sound`, `HomeLayout.sound_level`** (owner home-host, seam H2 amended by the request below): stub fields
  defaulting to true, so sound-host builds and tests with its own fake receiver.

### Seams this contract uses

| lane | calls | owned by | until that lane merges |
|---|---|---|---|
| sound-fw | `HOME_CORNER`, `home_corner_panel_open/close` (`home_corner.h`), `home_look_t` | home-fw (H3, requested) | the stub: no target on Home; sound-fw tests with `dbg.sound` |
| sound-fw | `sd_toast` (`sd_rows.h`) | settings-device-fw (built) | — |
| sound-fw | `sd_toast_dismiss`, `sd_toast_set_show_hook` (`sd_rows.h`) | settings-device (requested) | implemented (`sd_widgets.c`, `sd_toast_q.c`): a toast and the level bar never overlap |
| sound-fw | `power_core_state()` (`power_core.h`), `appstate_linked`, `appstate_get_ui_text("screen")`, `M80_ON_HELLO`, `ui_chrome_set_hidden`, theme tokens, `UI_IMAGE_*`, `ui_font` | built | — |
| sound-fw | `UI_MOTION_SOUND_CLOSE_MS`, `UI_MOTION_HUD_MS` (`ui_tokens.h`), icons `volx`, `mic` | the design hand-off (generated tokens, vendored icons) | must be on `main` before sound-fw branches |
| sound-host | `home::layout(h)` → `HomeLayout.sound`, `.sound_level` | home-host (H2, amended) | the stub fields: both true |
| sound-host | `h.link()` session requests, `feature::params`, `rpc_err` | built | — |
| sound-ui | the UI panel slot; `home.set {"sound", "sound_level"}` | maintainer (in place); home-host (requested) | `home.set` refusing the new members: the switches show an error toast |

## Lanes and ownership

| lane | branch | may touch |
|---|---|---|
| firmware | `sound-fw` | `firmware/components/sound/**` (channel 9 handler and `"sound"` capability, the state, the corner item, the panel content, `SOUND_ROW` registry, requests and their rate limit and confirmation, toasts, the level bar, glyphs and their generator, `dbg.sound`, its `test_host/`), `tests/test_m80fw_sound*.py` |
| service | `sound-host` | `host/crates/m80d/src/features/sound/**` (controller, sources: macOS + `macos_sys.rs`, Windows `windows.rs`, fake, none; IPC), `host/crates/m80-ipc/src/api/sound.rs`, `host/crates/m80ctl/src/cmd/sound.rs`, `host/crates/m80-proto/src/chan/sound.rs`, `host/crates/m80-proto/tests/golden_sound.rs`, `host/crates/m80-sim/src/chan/sound.rs` (the simulated device side of channel 9: stores STATEs, a test API to send the three requests), `host/tests/sound*.rs`, `host/docs/ipc/sound.md` |
| ui | `sound-ui` | `host/ui/src/features/sound/**` (client + mock slice, the Sound panel in the `appearance` slot) |
| integration | maintainer | this contract, the stubs and pre-commits below, `tests/crossstack/test_sound.py`, the protocol table row and `docs/protocol/chan-9-sound.md` |

No path overlaps the other contracts' lanes. The home-fw work for H3 and the home-host / home-ui work
for the two switches are the home contract's (requests below), done by home lanes or a follow-up of them.

**Pre-commits by the maintainer, before the sound lanes branch** (the shared files):
1. `tools/new-feature.sh sound --chan 9 --lanes firmware,service,ui,crossstack`: the five Rust registry lines
   (`host/crates/m80d/src/features/mod.rs`, `host/crates/m80-ipc/src/api/mod.rs`, `host/crates/m80ctl/src/cmd/mod.rs`,
   `host/crates/m80-proto/src/chan/mod.rs`, `host/crates/m80-sim/src/chan/mod.rs`: `sound,`).
2. `docs/protocol/README.md`: the row `| 9 | sound | the computer's volume, mute and microphone on the keyboard
   (contract docs/contracts/sound/) | chan-9-sound.md |` (9 leaves the reserved 9–15; 10–15 stay reserved).
3. `host/crates/m80d/src/main.rs`: one line, `extensions.insert(m80d::features::sound::platform_source());` into the
   `ServiceOptions::extensions` it builds (with gaps1's login item, if that line is there).
4. Stubs: `firmware/components/home/include/home_corner.h` + its stub source (H3); `firmware/components/sound/
   include/sound_panel.h` + `sound_row_register` (S2); `platform_source()` in `host/crates/m80d/src/features/sound/
   mod.rs`; `HomeLayout.sound` and `.sound_level` in `host/crates/m80d/src/features/home/layout.rs` (default true);
   `sd_toast_dismiss` and `sd_toast_set_show_hook` in `firmware/components/settings_device/include/sd_rows.h` with
   their stub (or their real few lines in `sd_widgets.c`: dismiss = the toast's hide on the LVGL task, the hook called
   first when a toast shows).
5. `host/crates/m80d/Cargo.toml`: the `windows` crate gains the features `"implement"`, `"Win32_Media_Audio"`,
   `"Win32_Media_Audio_Endpoints"`, `"Win32_System_Com"`, `"Win32_System_Com_StructuredStorage"`,
   `"Win32_System_Variant"`, `"Win32_UI_Shell_PropertiesSystem"`, `"Win32_Devices_FunctionDiscovery"` (sound-host reports
   a missing one rather than adding it); the lint comment names `src/features/sound/{macos_sys,windows}.rs`.
6. The design hand-off on `main`: the tokens `motion.sound-close` (6000 ms) and `motion.hud` (2000 ms) generated into
   `ui_tokens.h` (`UI_MOTION_SOUND_CLOSE_MS`, `UI_MOTION_HUD_MS`), the icons `volx` (volume-x) and `mic`.

## Acceptance tests

Firmware (host tests under ASan/UBSan with a fake link and clock; emulator with the test acting as the host;
`tests/test_m80fw_sound*.py`):
* Each request vector of `fixtures/vectors.json` gets its response vector byte for byte; every device rule of
  `channel.md` as a host test (each ill-typed key → ERR 2 naming it and the previous state kept; `vol` 150 → 100; a
  70-byte name cut to 64 at a character boundary; `on` false hides everything).
* `fixtures/reconcile.json`: every case, step by step, through the portable request logic with a fake tick and clock
  (sent frames, the thumb, the drawn mutes, the toast text); plus the 1 s timeout measured in fake time and an answer
  after it ignored.
* `fixtures/present.json` (entry glyphs, panel texts, buttons) and `fixtures/level_bar.json` (shown or not, and what)
  as host tests of the portable presentation.
* Emulator, before home-fw's H3 (with `dbg.sound` `{"entry"}` / `{"panel"}`, with and without `on_image`), and on Home
  after it: the target at 392, 10 (72 x 56), `volu` / `volx`, the microphone glyph only while in use; the panel at
  16, 132, 200 high (272 with a test-build further row) with the design's layout; goldens of `home-sound-idle`,
  `home-sound-widgets`, `sound-panel`, `sound-panel-muted`, `sound-panel-rows`, `sound-panel-fixed`, `level-bar`
  reviewed against the design's references; every filled area a theme token (the seam's audit).
* Emulator, interaction: a drag from 50 to 80 sends at most 1 + (drag time / 100 ms) SET_VOLUME, the last carrying 80;
  the thumb never shows a value the finger did not choose while the finger is down (with a STATE of 60 injected
  mid-drag); answered with `sound_set_volume_quantised_rsp` the thumb lands on 38; no answer → after 1 s the thumb
  returns and the toast reads "Volume failed: no reply" (`dbg.settings` `toast`); a mute tap changes nothing before the
  answer and `volx` after `sound_set_mute_rsp`; `sound_set_mute_refused_rsp` → "Mute failed: no mute control".
* Emulator, the level bar: a STATE with another `vol` on the Stats page shows it with the new value for 2 s; the same
  with the panel open, with `hud` absent, on the ambient clock or with the display off shows none; a toast during it
  replaces it (with the settings-device calls in place).
* Emulator: a HELLO and 15 s without a frame each hide the entry point and close the panel; in safe mode nothing of
  this component runs.

Service (`cargo test`, against `m80-sim` with an injected fake source):
* `golden_sound.rs`: every vector decodes to its typed message and encodes back byte for byte.
* `fixtures/levels.json`, `fixtures/states.json`: each case's mapping.
* Timing (paused tokio clock): a change is sent once after 100 ms; three changes in 50 ms give one STATE; an unchanged
  payload none; a handshake sends the current STATE at once; with a source that reports late, `{"on": false}` at 1 s and
  the real state when it comes; one STATE in flight, the newest after its answer; no answer → the newest after 10 s.
* Requests (through `m80_sim` channel 9's API): each SET_* reaches the fake source as the right `Request` and is
  answered with its read-back (`sound_set_volume_rsp`'s payload for 35); the answer's values are never older than a
  STATE sent after it; a repeated seq applies once and gets the same answer; sound off → `turned off in app` and `apply`
  not called; a source taking 1.5 s → `no reply` within 900 ms; each `SourceError` → its reason (`Refused(_)` →
  `not accepted`).
* Switches: `HomeLayout.sound` false → `{"on": false}` at once and the source's `stop` called; true → `start` and the
  state; `sound_level` toggles `hud` only.
* `main.rs` is the only caller of `platform_source()` (a grep test); a service built without injection reports
  `no_source`.
* macOS source, unit tests with an injected property-access layer (no real CoreAudio): the transport table; the
  settable rules; `Volume` unmutes only a settable, muted output; process-list in-use with m80d's own pid excluded; the
  fallback; listener bookkeeping on a default-device change. A real run on the development Mac (read-only, the
  same-value write only) is manual and documented in `host/docs/ipc/sound.md`, not part of the suite.
* Windows: the source compiles and passes clippy for `x86_64-pc-windows-msvc` (`make -C host check-targets`, or the
  study's `-Zbuild-std` command); it is never run.
* IPC: every `fixtures/ipc_sound_*.json`; `sound` notifications on subscribe and on every change; with sound off,
  `capability` still carries its flags and nothing else is read.
* Two m80d instances (KVM): each sends its own state after its handshake; the unlinked one sends nothing.

UI (vitest, mock client answering with `fixtures/ipc_sound_*.json` and `home.set`):
* The Sound panel renders in the `appearance` slot at order 400 with the design's strings; the two switches send
  `home.set {"sound"}` / `{"sound_level"}` and the second is disabled while the first is off; the "This computer" value
  for each capability combination of the design's table (`ipc_sound_get.json`, `_hdmi.json`, `_unavailable.json`);
  `sound` notifications update it.

## Cross-stack scenario (integration)

`tests/crossstack/test_sound.py`, with home's H3 and the switches merged: m80d with `[sound] source = "fake"` and a fake
file (built-in speakers at 50 %, microphone idle) → within 2 s `dbg.sound` shows `on`, `vol` 50 and Home's frame the
speaker at 428, 24; a tap on the target opens the panel (`dbg.home` `corner.panel` true, Home in its widgets layout);
a drag on the band from 50 to 80 → the fake's `.requests` gains volume lines spaced ≥ 100 ms, the last 80, and
`sound.get` `output.volume` 80; the fake file changed to muted → `volx` on the entry point within 1 s; `mic_in_use`
true → the microphone glyph; 6 s without a touch → the panel closes and the widgets return; with the panel closed the
fake's level changed to 30 → the level bar on the Stats page, gone after 2 s; `m80ctl home set --sound-level off` → no
level bar; `m80ctl sound volume 40` → `dbg.sound` `vol` 40; `m80ctl home set --sound off` → no entry point; a second
m80d (another `host_id`, a fake with no microphone) handshaking → the first state is discarded and the panel's
microphone row reads "No microphone".

## Requests to other contracts

**R1 — Protocol (`docs/protocol/README.md`)**, maintainer: the row `| 9 | sound | the computer's volume, mute and
microphone on the keyboard (contract docs/contracts/sound/) | chan-9-sound.md |`, and the reserved range becomes
`10–15`. `channel.md` moves to `docs/protocol/chan-9-sound.md` at integration.

**R2 — Home (`docs/contracts/home/README.md`, on `main` at cf16f96)**, five edits:
1. Under "Seams", after H2, add: "### H3. Home corner item and its panel (owner **home-fw**; consumer sound-fw)" with
   the declarations of `docs/contracts/sound/README.md` "H3" verbatim, its rules 1–8 and its stub paragraph.
2. In "States and layout", the **idle** row: "chip centred at y 16–40" becomes "chip centred at y 16–40, cut with "..."
   at 288 px while the corner item shows (H3)"; add a row: "| **sound panel open** | linked, the corner item's panel
   open (H3) | the widgets layout with the panel in place of every widget (16, 132, 448 x 200 or 272); the background as
   when it opened; the target's open box filled |". In "Chip": "cut with `...` to the room left (448 idle; …)" becomes
   "(448 idle, 288 while the corner item shows; …)".
3. In H2 (`layout.rs`): `pub struct HomeLayout { pub media: bool, pub clock_12h: bool, pub widgets: Vec<Widget>, pub
   sound: bool, pub sound_level: bool }` with `Default` giving both true; consumers build it with `..Default::default()`.
4. In "On the computer": `[home]` gains `sound = true  # the sound controls on Home and reading the computer's sound
   (docs/contracts/sound/)` and `sound_level = true  # the keyboard's level bar for volume changes made elsewhere`; the
   profile part gains `"sound": bool, "sound_level": bool`; neither is written to `home.cbor` (the keyboard gets them
   over channel 9). In `ipc.md`: `Home` gains `"sound": bool, "sound_level": bool`; `home.set` accepts `"sound"?:
   bool, "sound_level"?: bool` (ill-typed → `-32602` `data.key`); `m80ctl home set` gains `--sound on|off`,
   `--sound-level on|off`; the IPC fixtures are regenerated with both members true.
5. Under "Acceptance tests", firmware: "With a test-build corner item: the target at 392, 10 in both layouts and never
   in the no-computer state; the idle chip cut at 288 while it shows; a tap opens the panel (one full repaint, idle
   switches to the widgets layout, widgets released, background unchanged) and a second tap closes it (one full
   repaint, widgets back); a press outside closes and is not delivered (a media button under it is not pressed, the
   pager does not move); `panel_close_ms` without a touch closes, a touch on the panel restarts it; dimming, link loss
   and `visible()` false close it." Service: "`home.set {"sound": false}` notifies `home` and `layout(h)` with `sound`
   false; `home.cbor`'s bytes do not change." UI: "the Home screen panel is unchanged; the switches are the Sound
   panel's (sound contract)."

**R3 — Imaging (`docs/contracts/imaging/README.md` "Legibility")**: the 7:1 check already covers the entry point:
every pixel it draws (glyphs at y 24–52, the open box at y 16–59, x 392–463) lies inside the Home text region's band
x 16–463 by y 16–119; only its undrawn touch target reaches y 10. Requested text, no change of pixels or fixtures:
after "…y 288–307 (large date), 116,480 pixels." add "The band at y 16–119 also holds the sound entry point's glyphs
and open box (x 392–463; `docs/contracts/sound/`), so it is checked with the clock and the chip." (Extending the
region to y 10 would change the pixel count and the committed `pipeline_legible.json` results for no drawn pixel.)

**R4 — Settings-device (`docs/contracts/settings-device/README.md` "Seams", Firmware: rows)**: add to `sd_rows.h`:

```c
/** The toast's box is shared with the sound level bar (design level-bar.md): one of them at a time. */
/** Hide a shown toast now (no-op without one). LVGL task. */
void sd_toast_dismiss(void);
/** `hook` runs on the LVGL task right before any toast is shown, so another user of the box leaves it first.
 *  One hook; a second call replaces it; NULL removes it. */
void sd_toast_set_show_hook(void (*hook)(void));
```

with: "Owner settings-device-fw (built in wave 2; the two functions are a few lines in `sd_widgets.c`, which the
maintainer may write with the sound scaffold). Consumer: sound-fw."

**R5 — Design**, all against the design's drafts of
2026-11-14:

> **Answered by design on 2026-11-14 (design commit 56c1b52, on `main`).** D-S1, D-S3, D-S4, D-S5 and D-S7 are confirmed
> as this contract has them. D-S2: the toast labels are shortened to `Volume`, `Mute`, `Unmute`, `Mic mute`,
> `Mic unmute` (written into "Toasts", `channel.md` and the fixtures). D-S6: a microphone with no mute control shows
> no pill and has no target; when the computer cannot tell whether the microphone is in use (`mic_use` absent) the
> row has no status line while not muted, shows `MUTED` while muted, and Home's entry point draws no microphone
> glyph. The looks are `design/components/keyboard/sound-panel.md`, `sound-entry.md` and `level-bar.md`; where a
> request below and those files differ, the design files win.

* D-S1 `design/components/keyboard/sound-panel.md` "Confirmation" and "States": "Waiting for the computer: the
  dragged or tapped state stays shown" reads as if a tap changed the mute look before the echo, while "Behaviour"
  says the mute and microphone looks change on the echo. The contract follows "Behaviour" (only the slider is
  optimistic); please make "States" say "the dragged level stays shown".
* D-S2 the same file: the toast labels the contract uses are "Volume", "Output mute", "Output unmute", "Microphone
  mute", "Microphone unmute"; reasons as the computer sends them (`no volume control`, `no mute control`, `no
  microphone`, `no output`, `sound is off`, `not supported`, `refused`, `no reply`, `not accepted`). "Microphone unmute
  failed: no mute control" is 41 characters and is cut by the toast's 384 px: confirm or shorten.
* D-S3 `design/components/keyboard/level-bar.md` "Behaviour": state that a level bar shows only for a change of a
  level or a mute the output had before and still has (not when the output changes to one with the same level, nor
  when a control appears or goes), that the first state after a connection never shows it, and that it is "Updated",
  not shown anew, for every change while shown. Also: what "start-up" means for the keyboard (the contract: until the
  pager has shown its first page).
* D-S4 `design/screens/keyboard/home.md` "States": the sound panel open over a Home whose background changes meanwhile
  (a new track's artwork): the contract keeps the background until the panel closes; confirm.
* D-S5 `design/components/keyboard/sound-entry.md`: the open box (420, 16, 44 x 44) is part of the 72 x 56 target, and
  its pressed fill covers only the box, not the microphone glyph: confirm.
* D-S6 `sound-panel.md` "Microphone row": two states without a row in the table: a microphone with **no mute control**
  (the contract: no pill, the status as usual) and a computer that **cannot tell** whether the microphone is in use
  (Windows when its sessions cannot be read; the contract: no status line, or "MUTED" when muted).
* D-S7 `design/screens/desktop/appearance.md` (Sound): the two switches are stored as `[home] sound` and `[home]
  sound_level` and set with `home.set`, but reach the keyboard over the sound channel, not in `home.cbor`; the
  capability row reads `sound.get` `capability` (`volume`, `mute`, `microphone`), also while "Show sound controls on
  Home" is off. Remove "no contract yet" once this contract is confirmed.

**R6 — gaps1, profiles, media, deck**: none. (Deck's `media` action keys `volume_up`, `volume_down`, `mute` stay
synthesized key presses with the Accessibility consent; see open point 6.)

## Open points

1. **Output switching** and a device list (S1): a later contract; macOS has a public settable property, Windows has
   no public API.
2. **Windows** is unverified (`docs/research/sound.md` §3 list).
3. **Where the switches reach the keyboard** (S10): if the maintainer prefers them in `home.cbor` like `media`, home-fw
   would decode two more keys and expose them (`home_sound_enabled()`), and STATE `on` / `hud` would still be needed for
   "sound unavailable"; the contract's choice avoids the double gate.
4. **The microphone mute's effect** on apps that hold a stream, and whether the system indicator stays on, were not
   exercised (no input stream may be opened in the study); a manual check on the development Mac with a call app is
   listed for sound-host's documentation.
5. **Locked screen, fast user switching**: not exercised; macOS reports `kAudioHardwarePropertyUserSessionIsActiveOrHeadless`
   (1 during the study), which sound-host logs at debug.
6. **Deck's volume keys** need the Accessibility consent; a later change could route them through `SoundSource` (no
   consent needed). Not requested now.
7. **Names the keyboard cannot draw** (GAPS row 28): the output name is shown in `type.text-s` (Latin-1); other
   characters are a fonts question.
8. **One further row** (S18): if two features both want the third row often, the panel would need a choice (in the app)
   or a fourth row the design rules out.
