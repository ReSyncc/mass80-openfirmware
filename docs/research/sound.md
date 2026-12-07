# The computer's volume and microphone from the keyboard: feasibility (macOS, Windows)

Short study for the sound contract (`docs/contracts/sound/`), 2026-11-14. Machine: Apple M1 Max, macOS 27.2 (build
26B123), in use by other sessions, nobody at the desk. Probes and how to rerun every observation:
[`research/sound/`](../../research/sound/README.md). Windows: documentation only, **unverified on Windows**.

Markers: **O** observed on this Mac; **D** documented by Apple or Microsoft (headers of the macOS 27.2 SDK, Microsoft
Learn); **R** reported by developers; **—** not available. "Not exercised" = documented but deliberately not
triggered here (it would change something audible or ask for consent).

## 1. Executive answer

Everything the feature needs is public API on both systems, needs no consent prompt, and costs nothing measurable
while idle on macOS. The one thing to leave out of v1 is switching the output device: Windows has no public API for
it.

| question | macOS (this Mac) | Windows 10 / 11 (docs; unverified) |
|---|---|---|
| default output device, its name, its transport | **O** `kAudioHardwarePropertyDefaultOutputDevice`, `kAudioObjectPropertyName`, `kAudioDevicePropertyTransportType` (built-in speakers, `bltn`) | **D** `IMMDeviceEnumerator::GetDefaultAudioEndpoint(eRender, eConsole)`, `PKEY_Device_FriendlyName`, `PKEY_AudioEndpoint_FormFactor` |
| read the output volume | **O** `kAudioHardwareServiceDeviceProperty_VirtualMainVolume` (`vmvc`) through the ordinary `AudioObjectGetPropertyData`: 0.8750; the device also has a main-element `kAudioDevicePropertyVolumeScalar` with the same value | **D** `IAudioEndpointVolume::GetMasterVolumeLevelScalar` |
| does the device have a settable volume | **O** `AudioObjectIsPropertySettable` = true on the speakers; absent / read-only is reported per device (a Continuity microphone here has **no** volume and **no** mute control at all, **O**) | **D** `QueryHardwareSupport` tells hardware support; the endpoint volume exists in software otherwise |
| outputs with no volume (HDMI, DisplayPort, some USB DACs) | not observed (no such device here); **R** macOS greys its slider for them; the property is then absent or read-only, which the probe reports | **D**/R digital outputs usually keep a software endpoint volume |
| set the volume, mute | **O** the one write performed: `vmvc` and `mute` set to the exact values just read: status 0 (7 ms and < 1 ms), read back with identical bits; **no notification** fired for the unchanged value | **D** `SetMasterVolumeLevelScalar`, `SetMute` (with an event-context GUID to recognise one's own change) |
| output mute | **O** `kAudioDevicePropertyMute` (output scope) present and settable on the speakers | **D** `GetMute` / `SetMute` |
| list of outputs and inputs | **O** `kAudioHardwarePropertyDevices` (4 devices: built-in speakers, built-in microphone, a Continuity microphone, a third-party virtual device), streams per scope | **D** `EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE)` |
| default input, its volume and mute | **O** built-in microphone: input `vmvc` 0.4431 settable, input `mute` present and settable | **D** `GetDefaultAudioEndpoint(eCapture, eConsole)` + `IAudioEndpointVolume` |
| observe changes without polling | **O** listener blocks on a dispatch queue (53 installed: system defaults, device list, process list, output volume and mute, every input's mute, volume and running flag, every client's running-input flag); **O** delivered when the HAL's process list changed; **O** C function-pointer listeners (`AudioObjectAddPropertyListener`) are delivered on a HAL thread **with no run loop** anywhere in the process (what a Rust FFI without blocks gets). Volume, mute and default-device notifications: installed **O**, firing **not exercised** (nothing changed during the windows) | **D** `IMMNotificationClient` (`OnDefaultDeviceChanged`, `OnDeviceStateChanged`, `OnDeviceAdded/Removed`, `OnPropertyValueChanged`), `IAudioEndpointVolumeCallback::OnNotify` |
| "the microphone is in use by some app", without consent and without a stream | **O** readable: `kAudioDevicePropertyDeviceIsRunningSomewhere` on each input device and, per HAL client, `kAudioProcessPropertyIsRunningInput` (39 clients, all 0 here); the microphone consent state of the responsible app stayed **not determined** before and after every probe. The value 1 is **not exercised** (it needs a stream) | **D** `IAudioSessionManager2` on each active capture endpoint: a session in `AudioSessionStateActive`; `IAudioSessionNotification`, `IAudioSessionEvents::OnStateChanged` |
| can it name the app | **O** yes on this macOS: `kAudioProcessPropertyBundleID` (36 of 39 clients have one; command-line tools have none) with `kAudioProcessPropertyPID`. Process objects are public in the 27.2 SDK header; **R** available since macOS 14. Not used by the contract in v1 (privacy) | **D** `IAudioSessionControl2::GetProcessId` |
| CPU while idle with listeners | **O** 60 s with 53 listeners: **0.07 ms CPU per minute, 0 idle wake-ups, 0.03 interrupt wake-ups/s**, 10.4 MB RSS; baseline (HAL connected, no listener): 0.08 ms/min, 0, 0.03/s, 10.2 MB. No measurable cost | unverified (design: events only, no timer) |
| switch the default output | **D** `kAudioHardwarePropertyDefaultOutputDevice` is settable; **not exercised** (a different value is forbidden here) | **—** no public API (the `IPolicyConfig` interface Windows' own UI uses is undocumented, **R**) |
| consent prompts, indicators | **O** none: no input stream was opened, the consent state is unchanged | **D** none expected: no capture stream is opened |
| while the screen is locked, fast user switching | unknown, not exercised; **O** `kAudioHardwarePropertyUserSessionIsActiveOrHeadless` = 1 now (the HAL says whether this user's session is the active one) | unknown |

**What this means for the contract.**
* Read and observe the default output (name, transport, volume, mute, each with its settable flag) and the default
  input (name, mute, settable), event-driven, on both systems.
* "No volume control" and "no mute control" are real states: decide them from the settable flags, per device, at
  every change.
* "Microphone in use" is a system fact readable without consent. On macOS: some HAL client has
  `IsRunningInput` = 1 (per-process, input-only; this also counts a microphone that is not the default). Fallback
  where process objects are missing: `DeviceIsRunningSomewhere` on devices that have input streams and no output
  streams (on a combined headset device that flag is also 1 while it only plays). It means "an app is running an
  input stream", the same moment the system's orange indicator shows; it does **not** mean that sound is being
  recorded (an app may keep the stream open while muted in its own UI), and it says nothing about what the app does
  with it.
* A write of an unchanged value fires no notification: after a set, read the property back instead of waiting for
  a callback.
* Leave output switching out of v1 (Windows has no public API; macOS's was not exercised).

## 2. What was run

`research/sound/coreaudio/sound_probe.c` (C, public CoreAudio) and `tcc_status.m` (AVFoundation, read-only status):
`info` (default devices and every device's controls), `procs` (HAL clients), `watch 60` and `idle 60` in parallel
(listeners and their cost, `proc_pid_rusage` of the probe itself, measured after the listeners were added),
`watch 6` + a second probe connecting (listener delivery), `watchfn 5` (function-pointer listeners without a run
loop), `same-volume` and `same-mute` (the one permitted write), `tcc` before and after.

**The write performed**: on the built-in speakers (default output), `vmvc` 0.875000 → set 0.875000, and `mute` 0 →
set 0; both reported settable before the write, both read back unchanged. Nothing else was written.

**Not done**: no input stream, no change of any value, no default-device change, no aggregate device or tap, no
AppleScript, no synthesized keys, no private framework. Device names and bundle ids were not recorded (the probe
prints their lengths).

## 3. Windows (documentation only; every row unverified on Windows)

| need | API | notes |
|---|---|---|
| default output / input | `IMMDeviceEnumerator::GetDefaultAudioEndpoint(eRender \| eCapture, eConsole)` | `eConsole` is what Settings calls the default device; `eCommunications` can differ |
| name, kind | `IMMDevice::OpenPropertyStore(STGM_READ)`: `PKEY_Device_FriendlyName`, `PKEY_AudioEndpoint_FormFactor` (speakers, headphones, headset, SPDIF, digital display) | |
| volume, mute | `IMMDevice::Activate(IAudioEndpointVolume)`: `Get/SetMasterVolumeLevelScalar`, `Get/SetMute`, `QueryHardwareSupport` | the event-context GUID passed to `Set*` comes back in the callback |
| change events | `IAudioEndpointVolume::RegisterControlChangeNotify` (`IAudioEndpointVolumeCallback::OnNotify` with `AUDIO_VOLUME_NOTIFICATION_DATA`); `IMMDeviceEnumerator::RegisterEndpointNotificationCallback` (`IMMNotificationClient`) | callbacks arrive on arbitrary threads; COM (MTA) on the source's own thread; re-activate the volume interface on a default-device change |
| microphone in use | `IAudioSessionManager2::GetSessionEnumerator` on every active capture endpoint, `IAudioSessionControl::GetState` = `AudioSessionStateActive`; `RegisterSessionNotification`, per-session `RegisterAudioSessionNotification` | names the process (`IAudioSessionControl2::GetProcessId`); the `CapabilityAccessManager` registry keys some tools read are undocumented: not used |
| switch the default | — | no public API |

Must be verified on a real Windows machine: COM initialisation from the unpackaged per-user `m80d`; that the events
fire (volume keys, Settings, plugging headphones, default-device change); capture-session states for a call app, a
browser tab, a muted call; mute on USB and Bluetooth microphones; behaviour across lock, sleep and fast user
switching; idle CPU and wake-ups.

## 4. Limits

* One Mac with built-in speakers and microphone only: no HDMI, DisplayPort, USB DAC, Bluetooth or AirPlay output was
  present, so "no volume control" on an output, transport changes and default-device changes were not observed.
* Nothing played or recorded during the study: the listeners' delivery was observed on the process list only;
  `running-somewhere` and `IsRunningInput` were only ever 0.
* Whether a HAL input mute delivers silence to every app (and whether the system indicator stays on) needs an input
  stream: not exercised.
* The locked screen and fast user switching were not tested (nobody at the Mac).
* The machine was heavily loaded (load average 70 to 300); the cost figures are the probe's own CPU time, which load
  does not inflate.

## Sources

* macOS 27.2 SDK headers, read locally: `CoreAudio/AudioHardware.h` (process objects, `DeviceIsRunningSomewhere`,
  listener functions), `AudioHardwareBase.h` (`kAudioObjectPropertyElementMain`), `AudioHardwareDeprecated.h`
  (`kAudioHardwarePropertyRunLoop`: deprecated, "use libdispatch"), `AudioToolbox/AudioHardwareService.h`
  (`VirtualMainVolume`; the `AudioHardwareService*` functions deprecated since 10.11).
* Apple Developer Forums, process objects and `kAudioProcessPropertyPID` from the macOS 14 SDK on:
  https://developer.apple.com/forums/thread/798884 ; `kAudioProcessPropertyIsRunningInput`:
  https://developer.apple.com/documentation/coreaudio/kaudioprocesspropertyisrunninginput
* Microsoft Learn: `IAudioEndpointVolume` https://learn.microsoft.com/en-us/windows/win32/api/endpointvolume/nn-endpointvolume-iaudioendpointvolume ;
  `IMMNotificationClient` https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nn-mmdeviceapi-immnotificationclient ;
  `IAudioSessionManager2` https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nn-audiopolicy-iaudiosessionmanager2 ;
  `IAudioSessionControl2` https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nn-audiopolicy-iaudiosessioncontrol2 ;
  Audio endpoint devices https://learn.microsoft.com/en-us/windows/win32/coreaudio/audio-endpoint-devices
* Microsoft Q&A, detecting another app's microphone use through capture sessions (community answer):
  https://learn.microsoft.com/en-us/answers/questions/214055/is-it-possible-to-get-status-or-event-when-device
