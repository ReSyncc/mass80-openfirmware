Fixtures of the media contract (`../README.md`, `../channel.md`, `../ipc.md`); every lane's tests load them relative to
the repo root. Byte strings and hashes are lowercase hex text. Two generators:

    .venv/bin/python tools/m80link.py                                 # vectors.py -> vectors.json (with every other vector file)
    .venv/bin/python docs/contracts/media/fixtures/gen_fixtures.py    # everything else here (--check to compare)

**Golden frames** (`vectors.py` → `vectors.json`, names `media_*`; append only). One story: Music plays "Weightless" with
artwork (full form, cover and background hashes = SHA-256 of `m80 media example cover` / `background`), is paused 40 s
later, a browser tab plays a live stream without artwork or position (`no_artwork`), the macOS reader is refused
(`transport` with and without an app name), playback stops (`absent`); the keyboard presses next (accepted), play/pause
(refused: nothing playing) and previous. Plus the largest STATE of the first version (`media_state_longest_req`, every
text at its limit, 524 bytes decoded) and the two ERR cases. Appended for `can` (decision M13): the live stream offering
play/pause only (`media_state_can_req`), an app offering no button in the transport-only form
(`media_state_can_empty_req`, `can` `[]`), the largest STATE (`media_state_longest_can_req`: `_longest_req` with all
three commands in `can`, 554 bytes decoded), and the answer `not supported` to the previous press
(`media_command_not_supported_rsp`: a press that crossed the STATE disabling the button; the keyboard shows no toast).

Wire payloads, readable (`{"chan": 8, "kind", "method", "payload"}`; the frames of the same name in `vectors.json`):

| file | message |
|---|---|
| `state_full.json`, `state_paused.json`, `state_no_artwork.json`, `state_transport.json`, `state_transport_bare.json`, `state_absent.json`, `state_longest.json` | STATE requests |
| `state_can.json`, `state_can_empty.json` | STATE requests with `can` (`["play_pause"]`; `[]` in the transport-only form) |
| `command_next.json`, `command_ok.json`, `command_refused.json` | a COMMAND request and the two answers |
| `command_not_supported.json` | the answer `not supported` (no toast on the keyboard) |

Service:

| file | content |
|---|---|
| `forms.json` | `cases`: one per row of `../README.md` "Choosing the form": the `context` (`enabled`, power `user` state, `capability` level, `excluded`, `artwork_config`), the session `now` (`app_id`, `title`, `artist`, `duration_ms`, `artwork` given by the system, `art_on_device`) or null, and the expected `form` and `why` |
| `labels.json` | app ids → `source` label and `app` name (`../README.md` "Source label and app name"), known ones and the fallback |
| `helper_lines.json` | the macOS read helper's lines (protocol v1) and what each gives: `kind` (`hello`, `state`, `none`, `error`, `ignored`) and, for `state`, the `NowPlaying` (artwork as `{"id", "mime", "bytes"}` = its length; `can` is always `None` on macOS in v1, so not listed) |

IPC (`{"params": object | null, "result": object}`, or `{"params", "error": {"code", "message", "data"}}`; the
notification file is the params of one `media` notification). `at_ms` and `position_ms` are compared loosely by the
service tests (they depend on the clock); the PNGs are real flat-colour images of the stated size.

| file | method |
|---|---|
| `ipc_media_get.json` | `media.get` while Music plays with artwork (full) |
| `ipc_media_get_transport.json` | `media.get` on macOS with the reader refused (transport only, `helper_denied`) |
| `ipc_media_get_off.json` | `media.get` with media off for this computer |
| `ipc_media_get_unavailable.json` | `media.get` on a system without a source |
| `ipc_media_command.json` | `media.command {"cmd": "next"}` |
| `ipc_media_command_error.json` | `media.command` with nothing playing → `-32602`, `reason` `nothing_playing` |
| `ipc_media_artwork.json` | `media.artwork {"kind": "cover", "size": 84}` |
| `ipc_media_artwork_error.json` | `media.artwork` with no artwork → `-32602`, `reason` `no_artwork` |
| `ipc_media_notification.json` | the `media` notification when Music is paused |
| `ipc_media_get_can.json` | `media.get` on Windows while a live stream offers play/pause only (`now.can` `["play_pause"]`, the session of `state_can.json`) |
| `ipc_media_command_not_supported_error.json` | `media.command {"cmd": "next"}` while `next` is not in `now.can` → `-32602`, `reason` `not_supported`, the source not called |
