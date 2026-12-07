# Channel 8 "media" (device ↔ service)

Part of the media contract (`README.md`); framing and shared rules: `docs/protocol/README.md`. Moves to
`docs/protocol/chan-8-media.md` at integration (the maintainer adds the row `| 8 | media | now playing on Home |` to
the protocol's channel table). HELLO capability: **`"media"`**. Golden frames: `fixtures/vectors.py` →
`fixtures/vectors.json`; readable payloads `fixtures/state_*.json`, `fixtures/command_*.json` (`fixtures/README.md`).

| method | name | dir | kind | request → response |
|---|---|---|---|---|
| 1 | STATE | host→dev | REQ | `State` (below) → `{}` |
| 2 | COMMAND | dev→host | REQ | `{"cmd": "previous" \| "play_pause" \| "next"}` → `{"ok": true}` \| `{"ok": false, "reason": text}` |

## STATE

The whole now-playing state as the widget should show it; it **replaces** the previous state (a key that is absent
means "not given", never "unchanged"). The service chooses the form (README "Choosing the form"); the keyboard never
decides one, except that it shows `no_artwork` when a `full` state's image files are not usable on its card.

| key | type | in forms | content |
|---|---|---|---|
| `form` | text | all | `"full"` \| `"no_artwork"` \| `"transport"` \| `"absent"` |
| `track` | uint | all but `absent` | track generation, 1–4294967295: changes exactly when the track's identity changes (README "Track identity") |
| `playing` | bool | all but `absent`; optional | true: the pause glyph; false or absent: the play glyph |
| `can` | [text] | all but `absent`; optional | the commands the current player honours now: a subset of `"previous"`, `"play_pause"`, `"next"`, in that order, no duplicates; a button whose command is not listed is drawn disabled (README "On the device", decision M13). Absent = all three enabled (the source cannot tell: macOS in v1); `[]` = all three disabled |
| `title` | text | `full`, `no_artwork` | at most 128 bytes of UTF-8 |
| `artist` | text | `full`, `no_artwork`; optional | at most 128 bytes |
| `source` | text | `full`, `no_artwork`; optional | upper-case label, `A`–`Z`, `0`–`9` and space only, at most 24 bytes (`MUSIC`, `CHROME`) |
| `app` | text | `transport`; optional (ignored in other forms) | the app's name for the transport-only head, at most 48 bytes (`Spotify`) |
| `dur_ms` | uint | `full`, `no_artwork`; optional | the track's length; absent or 0 = no position: the progress row is not drawn |
| `pos_ms` | uint | with `dur_ms`; optional | the position at the instant `ts_ms`; absent = 0 |
| `ts_ms` | uint | with `dur_ms`; optional | host Unix time in ms at which `pos_ms` was true; absent = the moment the device received the STATE |
| `rate` | uint | with `dur_ms`; optional | playback speed in thousandths (1000 normal, 0 paused), at most 8000; absent = 1000 if `playing` is true, else 0 |
| `cover` | bytes(32) | `full` | SHA-256 of the 84 x 84 fmt 0 cover file `/cache/media/<hex>` |
| `bg` | bytes(32) | `full` | SHA-256 of the 480 x 480 fmt 0 background file `/cache/media/<hex>` |

Examples: `media_state_full_req` (and `fixtures/state_full.json`), `_paused_req`, `_no_artwork_req` (a live stream:
no position), `_transport_req`, `_transport_bare_req` (no app name), `_absent_req`, `_longest_req` (every text at its
limit: 524 bytes decoded), `_can_req` (the live stream offering play/pause only, `fixtures/state_can.json`),
`_can_empty_req` (transport only, no button offered: `fixtures/state_can_empty.json`), `_longest_can_req` (`_longest_req`
with all three commands in `can`: the largest STATE, 554 bytes decoded).

**Key order.** The table is in reading order (and so are the readable `fixtures/state_*.json`: `can` after `playing`,
or after `track` when there is no `playing`). On the wire every map is canonical CBOR (`docs/protocol/README.md`: keys
sorted by their encoded form, so shorter keys first, then bytewise), which puts `can` between `app` and `form`; the
whole STATE order is `bg`, `app`, `can`, `form`, `rate`, `cover`, `title`, `track`, `ts_ms`, `artist`, `dur_ms`,
`pos_ms`, `source`, `playing`. The entries of `can` keep their order (an array).

**Device rules** (normative for media-fw):
* `form` absent or not text, `track` absent (in a form that needs it) or not an unsigned integer, a text key that is
  not text or not valid UTF-8, a `bool` / `uint` key of another type, `cover` / `bg` not exactly 32 bytes, `can` not an
  array or holding an entry that is not text → ERR 2 naming the key (`media_state_err_form`), and the previous state
  stays. Otherwise the state is applied and answered `{}` at once.
* An unknown `form` text (a newer service) is treated as `absent`. A text longer than its limit is cut at the limit at a
  character boundary. A `source` character outside its set is dropped. `rate` above 8000 is 8000. `cover` / `bg` in a
  form other than `full` are ignored. Unknown keys are ignored.
* **`can`**: absent → previous, play or pause and next are all enabled; present → exactly the buttons whose command it
  names are enabled, the others disabled (`[]`: all three). Names other than the three are ignored (a newer service's
  commands); order and repeats do not matter to the device. A disabled button is drawn in the design's disabled look,
  shows no pressed look and sends no COMMAND (README "On the device"); the same rule holds in the transport-only form.
* The **elapsed time** shown is `min(dur_ms, pos_ms + delta · rate / 1000)` with `delta` = now − `ts_ms` in device wall
  time when the device's clock is valid (`appstate_time_valid()`) and `0 ≤ delta ≤ 600 000`, else the time since the
  STATE was received (`0` when `ts_ms` is in the future). It advances once a second while `rate` > 0 and stops at
  `dur_ms`. No message is needed to keep it moving.
* `full` is shown only if both files are usable: the cover a valid 84 x 84 fmt 0 image, the background a valid 480 x 480
  fmt 0 image (the theme contract's header rules); otherwise the keyboard shows the `no_artwork` form for that state.
* After a HELLO (a new session, another computer) and when the link is lost (15 s), the state is discarded: no widget
  until the next STATE.

**Service rules** (normative for media-host): `can` is sent whenever the source reports which commands the player
honours (Windows, the fake source), as the enabled ones in the order `previous`, `play_pause`, `next` (all three when
all are), and never when it cannot tell (macOS in v1); a change of `can` alone is a change of the state (README "Track
identity and when STATE is sent", rule 3). At most one STATE in flight; while one is, a newer state replaces the
pending one and is sent when the answer arrives. A STATE that gets no answer (the link layer's retries) is not
re-sent as such: the newest state is sent at the next change, or 10 s later if nothing changed. Every new session
(handshake) starts with the current STATE. STATE is sent only to a device advertising `"media"` with a negotiated
`max_frame` of at least 1024 bytes.

## COMMAND

A person pressed previous, play or pause, or next on the keyboard's media widget. `play_pause` toggles; the service
never infers play or pause from its own state (the player decides).

* `{"ok": true}` — the command was handed to the player. The widget changes only with the next STATE (the design: the
  play or pause glyph waits for the computer).
* `{"ok": false, "reason": text}` — not done; `reason` 1–48 bytes of UTF-8 for the keyboard's toast "<Label> failed:
  <reason>". Reasons the service sends: `nothing playing`, `not supported` (the command is not in the session's `can`,
  the player has disabled that button, or the system cannot send it), `media is off`, `no reply` (the system did not
  answer within 2 s), `refused`.

**Device rules**: one COMMAND per tap (up inside an enabled button; a button disabled by `can` sends none), at most 4 in
flight (a tap beyond that does nothing); it is not retried; `{"ok": false, "reason"}` shows the toast "<Label> failed:
<reason>" (the settings-device toast, `sd_toast(SD_TOAST_FAILED, …)`) — **except** `reason` `not supported`, which shows
nothing (a press that crossed the STATE disabling the button: `media_command_not_supported_rsp`; the next STATE draws
it disabled) —, any ERR answer "<Label> failed: not accepted", no answer within 5 s "<Label> failed: no reply";
`{"ok": true}` shows nothing. `<Label>` is `Previous`, `Play`, `Pause` (by the glyph shown when tapped) or `Next`.

**Service rules**: answers every COMMAND (also when media is off or nothing plays), at most 3 s after it arrived; a
command not in the session's current `can` is answered `not supported` without calling the source (README "Commands");
deduplicates on (`chan`, `seq`) for the session (a retried request gets the same answer and runs the command once);
runs commands in arrival order.

## Limits and rules

* Texts are UTF-8; limits are bytes. Hashes exactly 32 bytes. The largest STATE is 554 bytes decoded
  (`_longest_can_req`: every text at its limit and all three commands in `can`, 30 bytes more than `_longest_req`'s 524;
  payload 545 bytes, 557 on the wire), so the channel needs a negotiated `max_frame` of at least 1024 (m80d negotiates
  4096); 1024 leaves 470 bytes of room.
* Image files are uploaded by the service through the files channel (channel 2) to `/cache/media/<64 lowercase hex>`
  **before** a STATE refers to them (README "Artwork"); the device never fetches anything.
* Unknown map keys are ignored; unknown methods get ERR 1 (protocol rules).

## Errors

| method | ERR | msg | when |
|---|---|---|---|
| STATE | 2 | the key (`"form"`, `"track"`, `"title"`, `"cover"`, `"can"`, …) | a missing or ill-typed key (device rules above) |
| COMMAND | 2 | `"cmd"` | `cmd` absent, not text or not one of the three (`media_command_err_cmd`) |
| any | 1 | `"unknown method"` | a method this side does not implement (an m80d without the media feature answers COMMAND so; the device then shows the toast "<Label> failed: not accepted") |
