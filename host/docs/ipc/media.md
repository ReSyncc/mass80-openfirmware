# IPC: `media.*`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types:
`m80_ipc::api::media` (`host/crates/m80-ipc/src/api/media.rs`); served by
`host/crates/m80d/src/features/media/`. Contract: `docs/contracts/media/ipc.md` (normative), examples
`docs/contracts/media/fixtures/ipc_media_*.json`; behaviour `docs/contracts/media/README.md`.

Now playing on the keyboard's Home. The service reads what plays on this computer (while media is on), chooses
the widget's form, sends it to the keyboard on channel 8 (STATE) with the two artwork files put on its card
first, and runs the keyboard's transport buttons (COMMAND). The on/off is not here: it is the Home section's
`media` (`home.set {"media"}`, `m80ctl home set --media on|off`); `media.get` reports it.

| method | params | result |
|---|---|---|
| `media.get` | — | `Media` |
| `media.command` | `{"cmd": "previous" \| "play_pause" \| "next"}` | `{}` |
| `media.artwork` | `{"kind": "cover" \| "background", "size"?: 16–480}` | `{"w", "h", "png_base64"}` |

Topic **`media`**: notification method `media`, params the whole `Media`; sent on subscribe and whenever a member
changes (a new track, play or pause, a seek, a change of `now.can`, of the form, the capability or the on/off).
Never once a second: the position is a timestamp and a rate, and a reported position consistent with the
extrapolation (within 2 s) changes nothing.

## Types

* `Media`: `{"enabled": bool, "capability": Capability, "form": Form, "why": text | null, "now": NowPlaying |
  null, "device": Device | null}`.
* `Capability`: `{"level": "full" | "transport" | "unavailable" | "unknown", "reason": text | null, "message":
  text | null, "source": "macos" | "windows" | "fake" | "none"}`. `unknown` until the source has reported in this
  service run (with `reason` `off` while media has been off since the start). Reasons: `helper_denied`,
  `helper_failed`, `helper_off` (with `transport`); `no_media_remote`, `gsmtc_failed`, `not_supported`,
  `source_none` (with `unavailable`). `message` is for people; do not parse it.
* `Form`: `"full"` | `"no_artwork"` | `"transport"` | `"absent"`; `why` (null with `full`): `off`, `locked`,
  `unavailable`, `nothing_playing`, `excluded`, `presence_only`, `artwork_off`, `no_artwork`, `artwork_pending`,
  `artwork_failed` (README "Choosing the form").
* `NowPlaying`: `{"app_id", "app", "source", "title", "artist", "album", "playing", "duration_ms",
  "position_ms", "at_ms", "rate", "artwork": {"cover": hex, "background": hex} | null, "can"?: [text]}`. The
  session as read (kept 5 s after it ended, as the keyboard's), before the form is applied: the app sees what
  plays while the keyboard shows `absent` because the computer is locked. Null while nothing plays, while media is
  off, and while an excluded app (`[media] exclude_apps`) owns now playing (never shown). `position_ms` was true at
  the service wall-clock time `at_ms` and advances at `rate`. `can`: absent when the source cannot tell (macOS),
  meaning all three buttons are enabled.
* `Device`: `{"form", "track"}`, the last STATE the keyboard accepted in this session (`track` 0 for `absent`);
  null while not linked, when the keyboard lacks `media` or negotiated a `max_frame` below 1024 (it gets no STATE).

## Methods

**`media.get`** — never fails; works without a device.

**`media.command`** — the keyboard's path (one command at a time, in arrival order): media off → `-32602`
`{"key": "cmd", "reason": "off"}`; capability `unavailable` → `-32003` `{"reason": <capability reason>}`;
nothing playing (or an excluded app) → `-32602` `reason` `nothing_playing`; not in `now.can`, or the player has
the button disabled → `-32602` `reason` `not_supported` (the source is not called); the player refused →
`-32602` `reason` `refused`; no answer from the system within 2 s → `-32002`. A `cmd` that is not one of the
three → `-32602` `{"key": "cmd"}`.

**`media.artwork`** — the current track's processed cover (84 x 84) or background (480 x 480), the device file
exactly as the keyboard draws it, as a PNG of `size` x `size` (default the image's own). A bad `kind` or `size` →
`-32602` naming it; no processed artwork for the current track (none given, not decodable, not processed yet,
`[media] artwork = false`, media off) → `-32602` `{"key": "kind", "reason": "no_artwork"}`.

## Configuration

`[media]` in `config.toml` (validated at load):

```toml
[media]
source = "system"     # "system" (macOS, Windows; elsewhere unavailable, not_supported) | "none" | "fake"
helper = "auto"       # macOS: "auto" (the read helper, falling back to transport only) | "off" (transport only)
artwork = true        # false: never the full form; artwork is neither processed nor sent
exclude_apps = []     # app ids never shown (exact match)
fake_file = ""        # source = "fake" only
```

**The fake source** (`source = "fake"`; the cross-stack tests, never a product setting) reads `fake_file`
whenever its modification time (or length) changes, checked every 200 ms:
`{"capability": {"level", "reason"} | absent, "now": {...} | null}`. `now` holds `app_id`, `playing`, `title`,
`artist`, `album`, `metadata` (default true), `timeline` `{"duration_ms", "position_ms", "at_unix_ms", "rate"}`
(or the flat `duration_ms`, `position_ms`, `at_ms`, `rate`; a missing time is the moment the file was read, a
missing rate 1.0 while playing, else 0), `artwork_path` (the picture's bytes are read from it; its id is their
SHA-256; the file is watched too) and `can` (a list of `previous`, `play_pause`, `next`; absent or null: cannot
tell). Every command it receives is appended to `<fake_file>.commands` as `{"cmd": "next", "t_ms": <unix ms>}`.

## The sources

* **macOS**: `/usr/bin/perl -e <loader> <data dir>/media/np_helper.dylib` (the library built by
  `host/crates/m80-np-helper`, written at every start of the source when its SHA-256 differs), with every `PERL*`
  variable removed, stdin a held pipe, stderr discarded, working directory `/`; it writes one JSON line per visible
  change and exits with m80d. Presence (which app owns now playing) and every command go through MediaRemote
  from m80d itself. Fallback: the helper cannot start or exits at once → `transport` / `helper_failed`, tried
  again every 10 minutes; it exits after running → `transport` meanwhile, restarted after 1 s, doubling to 60 s
  (reset after a run that delivered a state or lasted 60 s); it says `none` while presence names an app (checked
  6 s after a `none`, then every 60 s) → `transport` / `helper_denied`, killed, tried again every 10 minutes;
  `helper = "off"` → `transport` / `helper_off`. In `transport`, presence is polled every 2 s. MediaRemote or its
  command symbol missing → `unavailable` / `no_media_remote`. A command is sent only when presence names a
  now-playing app that is not excluded (else `nothing playing`: with no app, a command would launch Music).
  `can` is never known on macOS (v1).
* **Windows**: GSMTC (`windows` 0.62). Not compiled or run in this wave (no Windows machine, no Windows target here).
* **Other systems**: none (`unavailable`, `not_supported`).

### Verifying the macOS source by hand (not part of the suite)

The suite never reads what plays on the computer: every test injects a scripted source or uses the fake one. On
the development Mac, with a player such as `research/media/testplayer` (`build.sh`, then run it and start a track):

1. Build m80d (`cargo build -p m80d`) and run it against the emulator or a keyboard with a private config whose
   `[media]` is the default (`source = "system"`).
2. `m80ctl media get`: `capability.level` `full`, `now` names the test player's track; the keyboard (or
   `dbg.media` in the emulator) shows the widget.
3. `m80ctl media command next` / `play_pause`: the player follows; quit the player: `now` null after 5 s.
4. `[media] helper = "off"` gives `transport` / `helper_off` with the app's name only and working buttons; the
   fallback's other branches are covered by the unit tests of `features/media/macos.rs`.

### Must be verified on a real Windows machine (study §7)

1. Runs from the unpackaged per-user `m80d` (Run-key launch, no console). Check COM/MTA initialisation through
   `windows-rs` and that `RequestAsync` succeeds.
2. The events fire at all; whether they stop over long uptimes; how often the 2 s re-read actually catches
   something.
3. Thumbnail stream (`OpenReadAsync` → `DataReader`) for Spotify, Chrome, Edge, Firefox and Apple Music: format,
   size, delay after the title.
4. Timeline quality per app; extrapolation against the app's own UI over a 4-minute track.
5. Which session `GetCurrentSession` picks with two players open; `SourceAppUserModelId` formats (Win32 vs
   packaged).
6. Commands when a button is disabled (expect `false`, not an error) and their latency; which `Controls` flags
   each app sets.
7. CPU and wake-ups idle (no session, paused session) and with a playing browser tab.
8. Windows 10 22H2 and Windows 11 24H2/25H2.
9. Behaviour across lock and unlock, sleep and resume, fast user switching (sessions belong to the interactive
   user).

## Privacy

Titles, artists and albums are never logged at `info` or above (`debug` logs their lengths); the app id, the
form, the capability and command outcomes are. Nothing is read while media is off (the source is stopped). The
raw artwork never leaves the computer: only the two processed files go to the keyboard's `/cache/media/`.
These methods serve local clients of the same user only.

## CLI

`m80ctl media get | command previous|play_pause|next | artwork cover|background OUT.png [--size N]`.
