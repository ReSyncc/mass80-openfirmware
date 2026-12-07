# IPC: `sound.*` (service ↔ UI/CLI)

Part of the sound contract (`README.md`). JSON-RPC 2.0 over the m80d socket; framing, conventions and the error table:
`host/docs/IPC.md`. Rust types: `m80_ipc::api::sound`. Examples: `fixtures/ipc_sound_*.json` (`fixtures/README.md`).
The two per-computer switches are not set here: they are `home.set {"sound"}` and `home.set {"sound_level"}` (the
home contract, requested in README "Requests to other contracts"); `sound.get` reports them.

| method | params | result |
|---|---|---|
| `sound.get` | — | `Sound` |
| `sound.set_volume` | `{"volume": uint 0–100}` | `Sound` after the change |
| `sound.set_mute` | `{"muted": bool}` (the output) | `Sound` after the change |
| `sound.set_mic_mute` | `{"muted": bool}` (the microphone) | `Sound` after the change |

Notification topic **`sound`** (via `subscribe`); the notification method is also `sound`, its params the whole
`Sound`, sent on subscribe and whenever a member changes (a level, a mute, the microphone in use, a device, a
capability, a switch); never periodically. Example: `fixtures/ipc_sound_notification.json`.

## Types

| type | shape |
|---|---|
| `Sound` | `{"enabled": bool, "level_bar": bool, "capability": Capability, "output": Output \| null, "input": Input \| null, "device": Device \| null}` |
| `Capability` | `{"level": "full" \| "unavailable" \| "unknown", "reason": text \| null, "message": text \| null, "source": "macos" \| "windows" \| "fake" \| "none", "volume": bool \| null, "mute": bool \| null, "microphone": bool \| null}` |
| `Output` | `{"name": text, "transport": Transport, "volume": uint 0–100 \| null, "volume_settable": bool, "muted": bool \| null, "mute_settable": bool}` |
| `Input` | `{"name": text, "muted": bool \| null, "mute_settable": bool, "in_use": bool \| null}` |
| `Transport` | `"built_in"` \| `"usb"` \| `"bluetooth"` \| `"hdmi"` \| `"display_port"` \| `"airplay"` \| `"virtual"` \| `"aggregate"` \| `"other"` |
| `Device` | `{"on": bool, "requests": uint}` — `on` of the last STATE the keyboard accepted in this session; `requests`: keyboard requests answered in this session |

* `enabled`: `[home] sound` — the entry point on the keyboard and reading the computer's sound at all (README "On and
  off"). While false, `output` and `input` are null, nothing is observed and nothing is sent but `{"on": false}`.
* `level_bar`: `[home] sound_level` — the keyboard shows its level bar for changes made elsewhere. Meaningful only
  while `enabled`; reported as stored either way.
* `capability`: what this computer offers, for the app's "This computer" row (`design/screens/desktop/appearance.md`,
  Sound). `level` `full`: a source runs or can run; `unavailable`: no source (`reason` `not_supported` — no source for
  this system; `no_source` — none was given to this service, as in tests; `source_none` — `[sound] source = "none"`;
  `coreaudio_failed` / `wasapi_failed` — the system's audio service could not be read); `unknown` only until the first
  read of this service run has finished. `volume`, `mute`, `microphone`: the current output has a volume control the
  computer can set, a mute it can set, and there is a microphone; null while `level` is not `full`. They are read
  once per `sound.get` while `enabled` is false (nothing is kept, nothing observed). `message` is for people (English,
  one line); do not parse it. `source`: which source kind runs.
* `output`: the default output as read now; `volume` is the level whenever the system reports one (null = no level at
  all), `volume_settable` whether it can be set; `muted` null = no mute control. `input`: the default input; `in_use`:
  some app is running a microphone input (any microphone; never which app); null = the system cannot tell. Both null
  when there is no such device, and while `enabled` is false.
* `device`: null while not linked or when the keyboard lacks `sound`.

## Methods

**`sound.get`** — never fails; works without a keyboard.

**`sound.set_volume`**, **`sound.set_mute`**, **`sound.set_mic_mute`** — the same path as a keyboard request (README
"Requests"): applied to the current default device, read back, answered with the resulting `Sound`. `set_volume` also
unmutes the output (decision S6). For the app's test controls and `m80ctl`; a change made here reaches the keyboard as
a STATE and, with `level_bar`, as the level bar.

## Errors

Codes are the existing ones of `host/docs/IPC.md` §4; this feature adds none.

| method | code | when |
|---|---|---|
| any | -32602 | ill-typed params; `data.key` names the param (`volume` not an integer 0–100, `muted` not a bool) |
| `sound.set_*` | -32602 | refused, `data: {"key": <param>, "reason": …}`: `off` (sound controls off for this computer, `fixtures/ipc_sound_set_off_error.json`), `no_output`, `no_volume_control` (`fixtures/ipc_sound_set_volume_error.json`), `no_mute_control`, `no_microphone` (`fixtures/ipc_sound_set_mic_mute_error.json`), `refused` (the system returned an error) |
| `sound.set_*` | -32003 | capability `unavailable`, `data: {"reason": <capability reason>}` (`fixtures/ipc_sound_set_unavailable_error.json`) |
| `sound.set_*` | -32002 | the system did not complete the change within 800 ms |

## Clarifications

* **Privacy**: these methods serve local clients of the same user only (the socket's access rules). Device names and
  the microphone-in-use fact are never logged above debug (README "Privacy").
* **Per computer, no scope**: like Media, sound controls are always this computer's; there is no `scope`.
* **No configuration methods**: `[sound]` (`source`, `fake_file`) is file-based like other features' sections; the two
  switches are the Home section's.
* `m80ctl sound get | volume <0-100> | mute on|off | mic-mute on|off` maps one-to-one onto these methods; the switches
  are `m80ctl home set --sound on|off --sound-level on|off` (home contract).
