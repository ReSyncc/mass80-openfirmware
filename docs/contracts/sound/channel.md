# Channel 9 "sound" (device ↔ service)

Part of the sound contract (`README.md`); framing and shared rules: `docs/protocol/README.md`. Moves to
`docs/protocol/chan-9-sound.md` at integration (the maintainer adds the row to the protocol's channel table).
HELLO capability: **`"sound"`**. Golden frames: `fixtures/vectors.py` → `fixtures/vectors.json`; readable payloads
`fixtures/state_*.json`, `fixtures/set_*.json` (`fixtures/README.md`).

The computer owns every value. The keyboard shows the last state it was told and asks for changes; the service
applies them to the computer and answers with what the computer now reports (the "echo" of the design,
`design/components/keyboard/sound-panel.md` "Confirmation").

| method | name | dir | kind | request → response |
|---|---|---|---|---|
| 1 | STATE | host→dev | REQ | `State` (below) → `{}` |
| 2 | SET_VOLUME | dev→host | REQ | `{"vol": uint 0–100}` → `Answer` |
| 3 | SET_MUTE | dev→host | REQ | `{"muted": bool}` (the output) → `Answer` |
| 4 | SET_MIC_MUTE | dev→host | REQ | `{"muted": bool}` (the microphone) → `Answer` |

## STATE

The whole sound state of this computer as the keyboard should show it; it **replaces** the previous state (an absent
key means "not given", never "unchanged"). "Output" is the computer's default output device, "microphone" its
default input device (README "Which devices").

| key | type | content; when absent |
|---|---|---|
| `on` | bool | **required**. false: sound controls are off for this computer (`[home] sound`, README "On and off") or not available on it: no entry point, no level bar, an open panel closes; every other key is ignored |
| `hud` | bool | true: show the level bar when the volume or the mute changes from elsewhere (`[home] sound_level`). Absent or false: never |
| `name` | text | the output device's name as the computer gives it, at most 64 bytes of UTF-8 (the service cuts at a character boundary; the keyboard cuts with "..." to the room it has). Absent: there is no output device |
| `vol` | uint | the output's volume, 0–100 (README "Levels"). Present only when the computer can both read and set it. Absent: "this output has no volume control" (an HDMI or DisplayPort output, no output at all): the panel shows the no-volume line instead of the slider, and a SET_VOLUME is refused |
| `muted` | bool | the output is muted. Present only when the output has a mute control the computer can set ("mute supported"). Absent: no mute control: the mute button is disabled, the speaker glyph is the unmuted one |
| `mic` | bool | true: there is a microphone (a default input device). Absent or false: none ("No microphone" / "NOT FOUND"); `mic_muted` and `mic_use` are then ignored |
| `mic_muted` | bool | the microphone is muted. Present only when it has a mute control the computer can set. Absent: no mute control: the microphone row has no button |
| `mic_use` | bool | true: some app on the computer is running a microphone input right now (any microphone, not only the default; never which app; README "Microphone in use"). Absent: the computer cannot tell |

Examples: `sound_state_full_req` (and `fixtures/state_full.json`), `_muted_live_req`, `_mic_muted_req`, `_no_mic_req`,
`_no_volume_req` (HDMI), `_use_unknown_req` (no `mic_use`, no `hud`), `_off_req`, `_longest_req` (every key, the name
at 64 bytes: 128 bytes decoded).

Presence carries the capability ("mute supported", "no volume control") instead of separate flags, as `vol`'s and
`muted`'s absence; the media contract's STATE does the same for its optional keys and lists commands in `can`
(media decision M13); sound has no command list because each request has its own presence key.

**Device rules** (normative for sound-fw):
* `on` absent or not a bool, a text key that is not text or not valid UTF-8, a `uint` or `bool` key of another type →
  ERR 2 naming the key (`sound_state_err_on`), and the previous state stays. Otherwise the state is applied and
  answered `{}` at once.
* `vol` above 100 is 100. A `name` longer than 64 bytes is cut at the limit at a character boundary. Unknown keys are
  ignored.
* After a HELLO (a new session, another computer) and when the link is lost (`appstate_linked()` false), the state is
  discarded: no entry point and no level bar until the next STATE of the new session.
* A STATE never moves the volume thumb while the finger is down or while a volume request is unanswered (README
  "Requests from the keyboard"). Everything else a STATE carries shows at once.
* The level bar follows README "The level bar" (`fixtures/level_bar.json`).

**Service rules** (normative for sound-host): at most one STATE in flight; while one is, a newer state replaces the
pending one and is sent when the answer arrives. A STATE that gets no answer (after the link layer's retries) is not
re-sent as such: the newest state is sent at the next change, or 10 s later if nothing changed. Every new session
(handshake with a device advertising `"sound"`) starts with the current STATE. STATE is sent only to a device
advertising `"sound"`; the largest STATE (128 bytes) fits the v1 frame floor of 256 bytes, so no `max_frame` check.
Every STATE is built from the service's state at the moment it is sent, and the service updates that state from the
read-back of a request before it answers the request: **no STATE sent after an answer reports older values than that
answer.**

## SET_VOLUME, SET_MUTE, SET_MIC_MUTE

A person moved the volume slider, or tapped the output's mute button or the microphone's pill, in the keyboard's sound
panel. Each request is absolute (never "louder" or "toggle"), so a repeated or late request does no harm.

| request | members |
|---|---|
| SET_VOLUME | `vol` uint 0–100, **required**. Setting the volume also unmutes the output, as the systems' own volume sliders do (README decision S6) |
| SET_MUTE | `muted` bool, **required**: mute (true) or unmute (false) the output |
| SET_MIC_MUTE | `muted` bool, **required**: mute (true) or unmute (false) the microphone |

`Answer`:
* `{"ok": true, …}` — applied; the members are the values the computer reports **after** applying, read back, with
  the presence rules of STATE (absent = that control does not exist, or cannot be set, any more):

  | request | members of an ok answer |
  |---|---|
  | SET_VOLUME | `vol` (it may differ from the request: the computer quantises, e.g. 37 → 38, `sound_set_volume_quantised_rsp`), `muted` (false after the unmute, when the output has a mute control) |
  | SET_MUTE | `muted` |
  | SET_MIC_MUTE | `mic_muted` |

* `{"ok": false, "reason": text}` — not applied; `reason` 1–48 bytes of UTF-8 for the keyboard's toast "<Label>
  failed: <reason>". Reasons the service sends (*amended on 2026-11-15*, design hand-off, README: `turned off in app`
  was `sound is off`, `not accepted` was `refused`):

  | reason | when |
  |---|---|
  | `turned off in app` | sound controls are off for this computer (the frame `sound_set_off_rsp` still carries the earlier `sound is off`: README, the amendment of 2026-11-15) |
  | `not supported` | no source on this computer (capability unavailable) |
  | `no output` | there is no output device (SET_VOLUME, SET_MUTE) |
  | `no volume control` | the output's volume cannot be set (`sound_set_volume_refused_rsp`) |
  | `no mute control` | the output or the microphone has no mute control the computer can set (`sound_set_mute_refused_rsp`) |
  | `no microphone` | there is no input device (SET_MIC_MUTE, `sound_set_mic_mute_refused_rsp`) |
  | `no reply` | the system did not complete the change within 800 ms |
  | `not accepted` | the system returned an error |

Examples: `sound_set_volume_req` / `_rsp`, `_quantised_req` / `_rsp`, `_hdmi_req` + `sound_set_volume_refused_rsp`,
`sound_set_mute_req` / `_rsp`, `sound_set_unmute_hdmi_req` + `sound_set_mute_refused_rsp`, `sound_set_mic_mute_req` /
`_rsp`, `sound_set_mic_unmute_req` + `sound_set_mic_mute_refused_rsp`, `sound_set_off_rsp`, and the ERR cases
`sound_set_volume_err_vol`, `sound_set_mute_err_muted`.

**Device rules** (normative for sound-fw; the executable form is `fixtures/reconcile.json`, README "Requests from the
keyboard"):
* Requests are sent from the link task's tick (`M80_TICK`, at most every 100 ms): **per tick at most one request of
  each method, and at most one request of each method in flight.** So SET_VOLUME goes out at most 10 times a second
  however fast the finger moves, and the release value follows as soon as the one in flight is answered.
* While a request of a method is in flight, the newest value for that method waits in a one-value slot (a newer value
  replaces it) and is sent at the first tick after the answer. A value equal to the one in flight — or, with nothing in
  flight, equal to the computer's last reported value — is not sent. The last value of a drag is therefore always
  sent, unless the computer already has it.
* The mute button and the microphone pill ask for the opposite of what the computer last reported and change nothing
  on screen; their look changes with the answer or a STATE. The volume slider shows the finger while it is down and the
  requested value until the last request is answered.
* No answer within **1 s** of sending counts as a failure with the reason `no reply`; an ERR answer as the reason
  `not accepted`. Only the answer to the **last** request of a method (none newer in flight or waiting) moves the
  thumb back or shows a toast: "<Label> failed: <reason>" (`sd_toast(SD_TOAST_FAILED, …)`), `<Label>` = `Volume`,
  `Mute` (asked `muted` true), `Unmute` (false), `Mic mute`, `Mic unmute`. An answer that
  arrives after its 1 s is ignored (the next STATE shows the truth).
* Requests are not retried. At a HELLO and when the link is lost, what waits is dropped and answers that arrive later
  are ignored. No request is sent while the state is discarded or `on` is false.

**Service rules** (normative for sound-host): answers every request, at most **900 ms** after it arrived (the change
itself is given 800 ms, then `no reply`), also when sound is off or nothing can be done; deduplicates on (`chan`,
`seq`) for the session (a retried request gets the same answer and is applied once); applies requests in arrival
order, one at a time; reads the device's values back after every change and answers with them.

## Limits and rules

* Texts are UTF-8; limits are bytes. Integers are unsigned. The largest STATE is 128 bytes decoded
  (`sound_state_longest_req`); every message fits the v1 floor of 256 bytes.
* Unknown map keys are ignored; unknown methods get ERR 1 (protocol rules).
* Channel 9 carries no device list and no device switching in v1 (README decision S1).

## Errors

| method | ERR | msg | when |
|---|---|---|---|
| STATE | 2 | the key (`"on"`, `"hud"`, `"name"`, `"vol"`, `"muted"`, `"mic"`, `"mic_muted"`, `"mic_use"`) | a missing or ill-typed key (device rules above) |
| SET_VOLUME | 2 | `"vol"` | `vol` absent, not an unsigned integer, or above 100 (`sound_set_volume_err_vol`) |
| SET_MUTE, SET_MIC_MUTE | 2 | `"muted"` | `muted` absent or not a bool (`sound_set_mute_err_muted`) |
| any | 1 | `"unknown method"` | a method this side does not implement (an m80d without the sound feature answers the requests so; the keyboard never sends one then, since such a service sends no STATE) |
