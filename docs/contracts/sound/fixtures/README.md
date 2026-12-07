Fixtures of the sound contract (`../README.md`, `../channel.md`, `../ipc.md`); every lane's tests load them relative to
the repo root. Two generators:

    .venv/bin/python tools/m80link.py                                 # vectors.py -> vectors.json (with every other vector file)
    .venv/bin/python docs/contracts/sound/fixtures/gen_fixtures.py    # everything else here (--check to compare)

`gen_fixtures.py` holds the reference model of the rules (the service's mapping to STATE, the keyboard's presentation,
its level bar and its requests); the expectations below are its output. A lane that finds the model and the prose
disagree stops and reports (contract rule 2).

**Golden frames** (`vectors.py` → `vectors.json`, names `sound_*`; append only once committed). One story: a Mac plays
through its built-in speakers at 50 % with the microphone idle and the level bar on (`full`); a call starts and the
output is muted (`muted_live`); the microphone is muted (`mic_muted`); headphones without a microphone (`no_mic`); an
HDMI display with no volume or mute control (`no_volume`); a Windows computer with no in-use fact and the level bar off
(`use_unknown`); sound turned off (`off`); every key with the name at 64 bytes (`longest`, 128 bytes decoded). The
keyboard sets the volume (35, answered with mute off; 37 quantised to 38; 60 on the HDMI output, refused), mutes the
output (accepted) and unmutes it on HDMI (refused), mutes the microphone (accepted) and unmutes it with none present
(refused); a request while sound is off; ERR 2 for STATE `on`, SET_VOLUME `vol`, SET_MUTE `muted`.

Wire payloads, readable (`{"chan": 9, "kind", "method", "payload"}`; the frames of the same name in `vectors.json`):

| file | message |
|---|---|
| `state_full.json`, `state_muted_live.json`, `state_mic_muted.json`, `state_no_mic.json`, `state_no_volume.json`, `state_use_unknown.json`, `state_off.json`, `state_longest.json` | STATE requests |
| `set_volume.json`, `set_volume_ok.json`, `set_volume_refused.json` | SET_VOLUME and two answers |
| `set_mute.json`, `set_mute_ok.json` | SET_MUTE and its answer |
| `set_mic_mute.json`, `set_mic_mute_ok.json`, `set_mic_mute_refused.json` | SET_MIC_MUTE and two answers |

Service:

| file | content |
|---|---|
| `levels.json` | `to_percent`: the system's scalar → 0–100 (README "Levels"); `to_scalar`: 0–100 → scalar (an f32, compare within 1e-6) |
| `states.json` | `cases`: a `context` (`enabled` = `[home] sound`, `level_bar` = `[home] sound_level`, capability `level`) and a `snapshot` (`output` {`name`, `transport`, `volume` scalar or null, `volume_settable`, `muted` or null, `mute_settable`} or null, `input` {`name`, `muted` or null, `mute_settable`} or null, `mic_in_use` bool or null) → the STATE payload the service sends |
| `fake_source.json` | an example of the fake source's file (README "Fake source"): the same snapshot shape plus `capability`, `refuse`, `delay_ms` |

Keyboard:

| file | content |
|---|---|
| `present.json` | `cases`: a STATE payload (`vector` names the golden frame, or null with a `name`) → what the keyboard draws with nothing pending: `entry` (`hidden`, or the `speaker` glyph `volu`/`volx` and the `mic` glyph `mic`/`micoff`/null) and `panel` (`output`: `name`, `value` text, `slider` {`level`, `lit` `accent`/`off`} or null, `no_volume_line`, `mute_button` {`enabled`, `glyph`}; `mic`: `glyph`, `title`, `status` text or null, `button` `MUTE`/`UNMUTE`/null, `button_enabled`, `in_use`) |
| `level_bar.json` | `cases`: the `previous` STATE of the session (null = none), the new `state`, a `context` (`panel_open`, `display` `on`/`dim`/`off`/`ambient`, `pager_started`) → `level_bar` null (not shown) or what it shows (`glyph`, `bar` {`level`, `lit`} or null, `value`, `hold_ms`) |
| `reconcile.json` | `cases`: a starting STATE and `steps`, each an `op` and its `expect`. Ops: `["state", payload]`, `["down", vol]`, `["move", vol]`, `["up"]` (the finger on the volume band), `["tap", "muted" \| "mic_muted"]`, `["tick"]` (one link tick), `["answer", ctl, answer]` (the answer to that control's request in flight), `["err", ctl]` (an ERR answer), `["timeout", ctl]` (its 1 s ran out), `["hello"]`. `expect`: `sent` (the requests sent at this step, `[method, payload]`), `shown` (`vol` the thumb, `muted` and `mic_muted` as drawn; null = no control) and `toast` (the failed toast's text, or null) |

IPC (`{"params": object | null, "result": object}`, or `{"params", "error": {"code", "message", "data"}}`; the
notification file is the params of one `sound` notification):

| file | method |
|---|---|
| `ipc_sound_get.json` | `sound.get`: built-in speakers at 50 %, microphone idle |
| `ipc_sound_get_off.json` | `sound.get` with sound controls off for this computer (capability flags still reported) |
| `ipc_sound_get_unavailable.json` | `sound.get` on a system without a source |
| `ipc_sound_get_hdmi.json` | `sound.get` with an HDMI output (no volume, no mute) and the level bar off |
| `ipc_sound_set_volume.json` | `sound.set_volume {"volume": 35}` |
| `ipc_sound_set_volume_error.json` | the output has no volume control → `-32602`, `reason` `no_volume_control` |
| `ipc_sound_set_mute.json` | `sound.set_mute {"muted": true}` |
| `ipc_sound_set_mic_mute.json` | `sound.set_mic_mute {"muted": true}` |
| `ipc_sound_set_mic_mute_error.json` | no microphone → `-32602`, `reason` `no_microphone` |
| `ipc_sound_set_off_error.json` | sound controls off → `-32602`, `reason` `off` |
| `ipc_sound_set_unavailable_error.json` | no source → `-32003`, `reason` `not_supported` |
| `ipc_sound_notification.json` | the `sound` notification: output muted, microphone in use |
