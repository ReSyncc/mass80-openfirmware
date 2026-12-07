# IPC: `media.*` (service ↔ UI/CLI)

Part of the media contract (`README.md`). JSON-RPC 2.0 over the m80d socket; framing, conventions and the error table:
`host/docs/IPC.md`. Rust types: `m80_ipc::api::media`. Examples: `fixtures/ipc_media_*.json` (`fixtures/README.md`).
The media on/off is not here: it is `home.set {"media"}` (`docs/contracts/home/ipc.md`); `media.get` reports it.

| method | params | result |
|---|---|---|
| `media.get` | — | `Media` |
| `media.command` | `{"cmd": "previous" \| "play_pause" \| "next"}` | `{}` |
| `media.artwork` | `{"kind": "cover" \| "background", "size"?: uint}` | `{"w": uint, "h": uint, "png_base64": text}` |

Notification topic **`media`** (via `subscribe`); the notification method is also `media`, its params the whole
`Media`, sent on subscribe and whenever a member changes — a new track, play or pause, a seek, a change of `now.can`, a
form, capability or on/off change; never once a second (the position is a timestamp and a rate). Example:
`fixtures/ipc_media_notification.json`.

## Types

| type | shape |
|---|---|
| `Media` | `{"enabled": bool, "capability": Capability, "form": Form, "why": text \| null, "now": NowPlaying \| null, "device": Device \| null}` |
| `Capability` | `{"level": "full" \| "transport" \| "unavailable" \| "unknown", "reason": text \| null, "message": text \| null, "source": "macos" \| "windows" \| "fake" \| "none"}` |
| `Form` | `"full"` \| `"no_artwork"` \| `"transport"` \| `"absent"` — the form the service chooses now (README "Choosing the form") |
| `NowPlaying` | `{"app_id": text \| null, "app": text \| null, "source": text \| null, "title": text \| null, "artist": text \| null, "album": text \| null, "playing": bool \| null, "duration_ms": uint \| null, "position_ms": uint \| null, "at_ms": uint \| null, "rate": number \| null, "artwork": {"cover": hex, "background": hex} \| null, "can"?: ["previous" \| "play_pause" \| "next"]}` |
| `Device` | `{"form": Form, "track": uint}` — the last STATE the keyboard accepted in this session (`track` 0 for `absent`) |

* `enabled`: `[home] media` (README "Privacy"). While false nothing is read: `now` is null.
* `capability`: what the source can deliver now. `level` `unknown` until the source has run in this service run (media
  off since start). `reason` codes: `helper_denied` (macOS refused the read helper), `helper_failed` (it could not
  start or kept failing), `helper_off` (`[media] helper = "off"`) — with `transport`; `no_media_remote`, `gsmtc_failed`,
  `not_supported` (no source for this system), `source_none` (`[media] source = "none"`) — with `unavailable`; `off` —
  with `unknown`; null with `full`. `message` is for people (English, one line); do not parse it. `source`: which
  source kind runs.
* `why`: the reason of `form` when it is not `full`, the codes of README "Choosing the form" (`off`, `locked`,
  `unavailable`, `nothing_playing`, `excluded`, `presence_only`, `artwork_off`, `no_artwork`, `artwork_pending`,
  `artwork_failed`); null with `full`.
* `now`: the session as read, before the form is applied (so the app can show what plays while the keyboard shows
  `absent` because the computer is locked); null when nothing plays or media is off. `position_ms` was true at the
  service wall-clock time `at_ms` and advances at `rate` (1.0 normal, 0 paused); the app extrapolates as the keyboard
  does. `artwork`: the hashes of the two processed files, when they exist. `can` (decision M13): the commands the player
  honours now, a subset of `previous`, `play_pause`, `next` in that order, no duplicates, exactly as channel 8's STATE
  carries it; **absent** when the source cannot tell (macOS in v1), which means all three are enabled; `[]` = none
  (`fixtures/ipc_media_get_can.json`). The app draws a button whose command is not listed disabled.
* `device`: null while not linked or when the device lacks `media`.

## Methods

**`media.get`** — never fails; works without a device.

**`media.command`** — the same path as a keyboard press (README "Commands"); lets the app and `m80ctl` test transport
without the keyboard. Answers when the system has taken the command (at most 2 s). A command not in the current
`now.can` (when present) is answered `-32602` with `reason` `not_supported` at once, without calling the source
(`fixtures/ipc_media_command_not_supported_error.json`).

**`media.artwork`** — the current track's processed cover (84 x 84) or background (480 x 480) as a PNG of `size` x `size`
(16–480; default the image's own size), drawn from the device file exactly as the keyboard shows it. For the app's Media
panel and a later Home preview.

## Errors

Codes are the existing ones of `host/docs/IPC.md` §4; this feature adds none.

| method | code | when |
|---|---|---|
| any | -32602 | ill-typed params; `data.key` names the param |
| `media.command` | -32602 | `cmd` not one of the three (`data.key: "cmd"`); nothing playing (`data: {"key": "cmd", "reason": "nothing_playing"}`, `fixtures/ipc_media_command_error.json`); media off (`reason` `off`); the command is not in `now.can` or the player has that button disabled (`reason` `not_supported`, `fixtures/ipc_media_command_not_supported_error.json`); the player refused (`reason` `refused`) |
| `media.command` | -32003 | capability `unavailable` (`data: {"reason": <capability reason>}`) |
| `media.command` | -32002 | the system did not answer within 2 s |
| `media.artwork` | -32602 | bad `kind` or `size` (`data.key`); no artwork for the current track, or not processed yet (`data: {"key": "kind", "reason": "no_artwork"}`, `fixtures/ipc_media_artwork_error.json`) |

## Clarifications

* **Privacy**: these methods serve local clients of the same user only (the socket's access rules). Nothing here is
  logged with its titles (README "Privacy").
* **No configuration methods**: `[media]` (`source`, `helper`, `artwork`, `exclude_apps`) is file-based like other
  features' sections; the on/off is the Home section's.
* `m80ctl media get | command previous|play_pause|next | artwork cover|background <out.png> [--size n]` maps one-to-one
  onto these methods.
