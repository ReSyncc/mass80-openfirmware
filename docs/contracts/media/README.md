# Contract: media (now playing on Home)

> **Draft** by the Home-wave contract author (2026-11-14), for review. Nothing here is built.
> Every point marked **Decided by the author, to be confirmed** is listed again in "Decisions".

Behaviour: `design/components/keyboard/media-widget.md`, `design/patterns/home-widgets.md` "Media widget",
`design/SPEC.md` §11 ("Media must degrade cleanly"). Feasibility and the chosen route: `docs/research/media-now-playing.md`
with the prototypes in `research/media/` — the owner chose **the helper route with automatic fallback to transport-only**.
This directory is normative for interfaces. Feature id **`media`**. Device channel **8** (`channel.md`; channel 4 stays
reserved for keyboard management). Service ↔ UI: `ipc.md`. Fixtures and golden frames: `fixtures/`.

This contract owns:
1. **Reading now playing on the computer** (media-host): a `MediaSource` per OS — macOS through a helper that
   `/usr/bin/perl` loads for reading, with commands from m80d itself, a denial detector and the automatic fall back to
   transport-only, then absent; Windows through GSMTC (compile-checked only) — and the choice of the widget's form.
2. **Channel 8**: the now-playing state to the device (texts, playing, the commands the player honours, position with a
   timestamp and a rate, duration, form, artwork by SHA-256), transport commands from the device with their result.
3. **Artwork**: the cover (84 x 84) and the blurred, darkened background (480 x 480), made by the imaging contract's
   `m80-image` crate and uploaded to the content-addressed cache `/cache/media/`.
4. **The media widget on the device** (media-fw): its forms and content, plugged into Home's widget registry
   (`docs/contracts/home/` H1), its artwork drawn through imaging-fw (`docs/contracts/imaging/` S3).
5. **IPC** for the app (state for a preview, the capability and why, a test of the buttons) and the app's Media panel.

The per-computer **media on/off** (privacy) is the `media` key of the Home section (`docs/contracts/home/`, `home.set
{"media"}`): off means nothing about media is read or sent.

## Decisions

Decided by the author, to be confirmed:

Confirmed (2026-11-14). The upload time of the background (open point 5) stays to be measured on
hardware; no decision below depends on it.

| # | decision | where |
|---|---|---|
| M1 | Exactly the study's tiers on macOS: the perl-hosted read helper (full), presence + transport from m80d (transport only), absent. The study's optional JXA and AppleScript tiers are not built. | "macOS" |
| M2 | The helper is built by a new crate `host/crates/m80-np-helper` (Objective-C compiled by its `build.rs` with the system `clang`, universal arm64 / arm64e / x86_64), embedded in m80d and written to `<data dir>/media/np_helper.dylib` at start. Signing with the Developer ID is packaging's (open point). | "The helper" |
| M3 | STATE is a REQ (answered `{}`), not an EVT, so the service knows it arrived; a lost one is replaced by the newest state, never retried stale. | `channel.md` |
| M4 | The position travels as `pos_ms` at the host's Unix time `ts_ms` with a `rate`; the device extrapolates in its own wall time (set by TIME_SET), falling back to the time of receipt. | `channel.md` |
| M5 | The `full` form requires both image files on the card; until then the service sends `no_artwork`, and one more `full` STATE when they are there (the design's "late artwork", at most once per track). | "Choosing the form", "Artwork" |
| M6 | The media cache `/cache/media/` is cleaned by the device: emptied at boot, kept to 48–64 files by the last references. | "On the device" |
| M7 | The media on/off lives in the Home section (`home.cbor` `media`, `[home] media`), default **on**; the source does not run while it is off. | "Privacy" |
| M8 | While the computer is locked or going to sleep (the power feature's user state `locked` / `suspending`) the widget is absent. | "Choosing the form" |
| M9 | A command is refused (`nothing playing`) when no app owns now playing, and is then never sent: on macOS a command with no now-playing app would launch Music (observed in the study). | "Commands" |
| M10 | Texts are sent as the player gives them (cut to their limits); characters the keyboard's fonts lack are a fonts question (GAPS row 28), not this contract's. | `channel.md` |
| M11 | `/cache/media/` is flat (`/cache/media/<hex>`, no `<hh>/` fan-out as Quick Actions icons have): it never holds more than 64 files, a few dozen long names, so a linear FAT scan per open costs little. | "On the device" |
| M12 | Media records nothing in the activity history in this wave; the kind `media` is reserved for it (gaps1 "Activity kinds"), and an entry of that kind may only ever describe the capability (e.g. "the now-playing reader was refused"), never a title, artist, album or artwork. | "Privacy" |
| M13 | **Decided by design (2026-11-14), amended by the maintainer.** A transport button the current player cannot honour is drawn disabled and a tap on it does nothing; the keyboard raises no "not supported" toast for it. STATE and `media.get` carry `can`, the commands the player honours now (absent = all three enabled: the source cannot tell, macOS in v1); the service answers a command not in `can` with `not supported` without calling the source. | `channel.md` "STATE", "Commands", "On the device" |

**Ruled out** (not built, not to be added without a new decision; `docs/research/media-now-playing.md` §1, §3):
* **An Apple-prefixed bundle identifier** (`com.apple.…`) for m80d, the helper or any binary we ship: it passes
  mediaremoted's name check today, but it impersonates Apple's namespace and is not shippable.
* **Per-app AppleScript / ScriptingBridge** (Music, Spotify, VLC, QuickTime): an Automation consent prompt per player,
  scriptable apps only, no browsers.
* **Synthesized media keys** (`CGEventPost` of `NX_SYSDEFINED`): needs the Accessibility consent for m80d, and presses
  were dropped in the study (3 of 8).

## Privacy

* **What is read**: the title, artist, album, artwork and app id of whatever plays, system-wide (music, podcasts, the
  title of a video in a browser) — only while media is on for this computer. With media off the source is stopped (on
  macOS the helper is not running) and nothing is read.
* **Where it goes**: to the keyboard over the USB link (title, artist, source label, app name, position, the two
  processed images) and to local IPC clients of the same user (`media.get`, `media.artwork`). Never to a network, never
  to a file other than the in-memory artwork and the files sent to the keyboard.
* **On the keyboard**: texts live in RAM only; the images are in `/cache/media/` (emptied at boot, capped).
* **Locked computer**: the widget is absent while the computer is locked or going to sleep (decision M8).
* **Excluded apps**: `[media] exclude_apps` lists app ids that are never shown (exact match): while one owns now
  playing the widget is absent (`why` `excluded`) and commands answer `nothing playing`.
* **Logs**: titles, artists and albums never appear at `info` or above; `debug` logs give their lengths only. The app
  id, the form, the tier and the reason are logged. The helper's stderr is discarded.
* **The helper** reads and sends nothing but its JSON lines to m80d; its purpose and limits belong in the product's
  privacy notes (open point).
* **Activity history** (gaps1 contract "Row 4"): nothing is recorded in this wave; the reserved kind `media` may only
  ever carry the capability, never what plays (decision M12), because the history is kept on disk for 30 days.

## On the computer (media-host)

### Sources

```
 media controller (tokio task): form, settle window, de-duplication, uploads, STATE to the device, IPC
        ▲  SourceEvent (Changed(Option<NowPlaying>), Capability)        │ Command
        │                                                               ▼
  MediaSource: macOS (helper + presence + commands) | Windows (GSMTC) | fake | none
```

`host/crates/m80d/src/features/media/source.rs` (internal to media-host, fixed here so the structure is reviewable and
tests can inject a source through `ServiceOptions::extensions`, as power's `IdleSource`):

```rust
/// What the keyboard can show of one session; every field the system may not give is optional.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    pub app_id: Option<String>,          // bundle id (macOS) or AppUserModelID (Windows)
    pub playing: Option<bool>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub timeline: Option<Timeline>,      // only with a duration above 0
    pub artwork: Option<Artwork>,
    pub metadata: bool,                  // false: only "something plays in <app>" is known (presence)
    pub can: Option<Can>,                // the commands the player honours now; None: the source cannot tell (all enabled)
}
/// Which transport commands the player honours now (decision M13). Sent as STATE / `media.get` `can`: the names of the
/// true fields in the order previous, play_pause, next; `None` sends no `can`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Can { pub previous: bool, pub play_pause: bool, pub next: bool }
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timeline { pub duration_ms: u64, pub position_ms: u64, pub at_unix_ms: u64, pub rate: f64 }
/// Artwork exactly as the system gave it; `id` changes when the picture changes.
#[derive(Clone, PartialEq, Eq)]
pub struct Artwork { pub id: String, pub mime: Option<String>, pub bytes: std::sync::Arc<[u8]> }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capability { pub level: Level, pub reason: Option<&'static str>, pub message: Option<String> }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level { Full, Transport, Unavailable }

#[derive(Debug, Clone, PartialEq)]
pub enum SourceEvent { Changed(Option<NowPlaying>), Capability(Capability) }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command { Previous, PlayPause, Next }
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    #[error("nothing playing")] NoSession,
    #[error("not supported")] Unsupported,
    #[error("no reply")] Timeout,
    #[error("refused: {0}")] Refused(String),
}

pub trait MediaSource: Send + Sync + 'static {
    /// Starts the source's own thread(s) and returns at once; every change goes to `events`.
    fn start(&self, events: tokio::sync::mpsc::UnboundedSender<SourceEvent>) -> Result<(), SourceError>;
    /// Stops its threads and child processes; idempotent; `start` may follow.
    fn stop(&self);
    /// One transport command; may block up to 2 s (called through spawn_blocking).
    fn send(&self, cmd: Command) -> Result<(), SourceError>;
}
```

The source is chosen by `[media] source`: `"system"` (default) = the platform's (macOS, Windows; any other OS:
capability unavailable, reason `not_supported`), `"none"` = no source (unavailable, `source_none`), `"fake"` = the
fake source ("Fake source"). OS calls run on the source's own thread; the controller never blocks; `unsafe` stays in
`features/media/macos_sys.rs` with `#[allow(unsafe_code)]`, following the GPU-stats and idle-source precedent
(`host/crates/m80d/Cargo.toml` lint comment).

### macOS

Three layers, each still useful when the one above fails (study §8):

| tier | how | capability |
|---|---|---|
| 1. **read helper** | `/usr/bin/perl` loads `np_helper.dylib` ("The helper"), which registers for MediaRemote's now-playing notifications and writes one JSON line per visible change; event-driven (study: 0.1 ms CPU per minute and no idle wake-ups) | `full` |
| 2. **presence + transport** | m80d itself asks MediaRemote which app owns now playing (`MRNowPlayingRequest` `localNowPlayingPlayerPath` → client bundle id; allowed without any entitlement) and sends commands (`MRMediaRemoteSendCommand`) | `transport` |
| 3. **absent** | MediaRemote missing (`dlopen` fails) or its command symbol missing | `unavailable` (`no_media_remote`) |

Commands are **always** sent from m80d (`MRMediaRemoteSendCommand`: toggle for `play_pause`, next track, previous
track), never through the helper, so transport keeps working when reading is refused. **`can` is `None` on macOS in
v1**: the study gives no way to read which commands the player supports (`research/media/mediaremote/mr_probe.m`
calls `MRNowPlayingRequest.localSupportedCommands`, but the study records no result for it, neither for the helper nor
for m80d; open point 7), so every button is drawn enabled and a command the player cannot honour is answered as the
system reports it (`not supported` shows no toast on the keyboard, `refused` its toast). Every private symbol is
`dlsym`'d and every selector checked with `class_respondsToSelector` first: a renamed symbol degrades, never crashes.

**Fallback, automatic and re-evaluated at run time** (timings from the prototype, `research/media/rust-proto/src/macos.rs`):
* The helper cannot be spawned (perl missing, R2), or exits at once (perl refuses the library, R3) → tier 2, reason
  `helper_failed`; the helper is tried again every 10 min and at every m80d start.
* The helper exits after running → tier 2 meanwhile; restarted after 1 s, doubling to at most 60 s (reset after a run
  that delivered a state or lasted 60 s).
* **Denial detection** (R1): the helper says `none` while presence names an app. Checked 6 s after a `none` and then
  every 60 s while nothing plays (presence is otherwise not polled). On a denial: tier 2, reason `helper_denied`, the
  helper stopped and tried again every 10 min and at every m80d start. While in tier 2, presence is polled every 2 s.
* `[media] helper = "off"`: tier 2 from the start, reason `helper_off` (nothing is loaded into perl).

**The helper** (`host/crates/m80-np-helper/`, owned by media-host; source adopted from
`research/media/mediaremote/np_helper.m`):
* Built by the crate's `build.rs` on macOS targets only (`clang -fobjc-arc -O1 -dynamiclib -arch arm64 -arch arm64e
  -arch x86_64 -framework Foundation`); the crate exposes `pub fn dylib() -> Option<&'static [u8]>` (`None` elsewhere).
* At start m80d writes the bytes to `<data dir>/media/np_helper.dylib` (atomically, only when its SHA-256 differs) and
  spawns `/usr/bin/perl -e '<loader>' <that path>` — the loader is the prototype's one-line DynaLoader call of the
  exported `m80np_xs` — with every environment variable whose name starts with `PERL` removed (the user's Perl
  configuration must not inject code), stdin a pipe m80d holds open, stdout a pipe, stderr discarded, working
  directory `/`. Nothing else is ever spawned for media.
* It exits when m80d exits (kqueue `NOTE_EXIT` on its parent) or closes stdin, so it never outlives m80d.
* **Line protocol v1** (one JSON object per line, unknown members and unknown `type`s ignored; normative for both halves,
  which media-host owns): `{"v":1,"type":"hello","pid":N}`; `{"v":1,"type":"none"}` (no now-playing app);
  `{"v":1,"type":"state","app":{"bundle_id","parent_bundle_id","pid"},"playing":bool,"title","artist","album",
  "duration_ms","elapsed_ms","rate","at_unix_ms","artwork":{"id","mime","len"},"artwork_b64"}` (missing values omitted;
  `elapsed_ms` is the position at `at_unix_ms`; `artwork_b64` only when the bytes change — the same `id` and `len`
  without bytes keeps the last bytes; an `id` without `len` is artwork announced but not delivered: none);
  `{"v":1,"type":"error","error":text}`. Coalesced 50 ms; MediaRemote's brief drop of the artwork bytes on a track
  change is not a change. The app id is `parent_bundle_id` if present, else `bundle_id` (WebKit's GPU process →
  Safari). Conformance: `fixtures/helper_lines.json` (lines → `NowPlaying`).

### Windows

GSMTC (`Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager`) through the `windows` crate 0.62 (the
version m80d already uses; features `Foundation`, `Media_Control`, `Storage_Streams`, added to m80d's Cargo.toml by the
maintainer). **Compile-checked only, never run in this wave**: no Windows machine is available; the list of what must
be verified on one is the study's §7 ("Must be verified on a real Windows machine") and is copied into
`host/docs/ipc/media.md` by media-host.
* `RequestAsync()` once at start; watch the **current** session; re-attach its change events when
  `CurrentSessionChanged` / `SessionsChanged` fire; coalesce bursts and re-read every 2 s as a safety net (events are
  reported to stop firing).
* Timeline → `Timeline { position at LastUpdatedTime, rate }` (`PlaybackRate`, else 1.0 while playing, 0 paused).
* Thumbnail read once per track plus once 500 ms after a track change; `Artwork.id` = the bytes' SHA-256 (GSMTC gives no
  id).
* `can` from the playback info's `Controls`, re-read with it (`PlaybackInfoChanged` and the 2 s re-read): `previous` =
  `IsPreviousEnabled`, `next` = `IsNextEnabled`, `play_pause` = `IsPlayPauseToggleEnabled`, or `IsPauseEnabled` while
  playing, or `IsPlayEnabled` while paused. Windows always reports it (`Some`).
* Commands: `TrySkipPreviousAsync`, `TryTogglePlayPauseAsync` (`TryPauseAsync` / `TryPlayAsync` when only those are
  enabled), `TrySkipNextAsync`; a button the session reports disabled (`Controls.Is*Enabled` false) → `Unsupported`
  without calling; `false` from a `Try*` → `Refused("refused")`. Which flags each app sets is on the list of what must be
  verified on a real Windows machine (study §7, item 6).
* `RequestAsync` failing → unavailable, reason `gsmtc_failed`. Capability otherwise `full` (Windows has no transport-only
  tier).

### Fake source

`[media] source = "fake"` with `fake_file = "<path>"` (the cross-stack tests; never a product setting): the file holds
`{"capability": {"level", "reason"} | absent, "now": {…NowPlaying as JSON, "artwork_path": text | null, "can"?:
["previous" | "play_pause" | "next"] | null} | null}` (`can` absent or null: the fake cannot tell, `None`); the
source re-reads it when its modification time changes (checked every 200 ms) and reads the artwork bytes from
`artwork_path`; every command it receives is appended as one line `{"cmd": "next", "t_ms": <unix ms>}` to
`<fake_file>.commands`. Unit and service tests inject a `Box<dyn MediaSource>` instead.

### Source label and app name

From the app id: the first row of this table whose id **occurs in** the app id gives `source` and `app`:

| app id contains | `source` | `app` |
|---|---|---|
| `com.apple.Music` | `MUSIC` | `Music` |
| `com.apple.podcasts` | `PODCASTS` | `Podcasts` |
| `com.apple.TV` | `TV` | `TV` |
| `com.spotify.client`, `Spotify.exe` | `SPOTIFY` | `Spotify` |
| `com.google.Chrome`, `Chrome` | `CHROME` | `Chrome` |
| `com.apple.Safari`, `com.apple.WebKit.GPU` | `SAFARI` | `Safari` |
| `org.mozilla.firefox`, `308046B0AF4A39CB` | `FIREFOX` | `Firefox` |
| `com.brave.Browser` | `BRAVE` | `Brave` |
| `com.microsoft.edgemac`, `MSEdge` | `EDGE` | `Edge` |
| `AppleInc.AppleMusicWin` | `MUSIC` | `Music` |

Otherwise: the app id's last component after splitting on `.`, `\`, `/` and `!`, without a trailing `.exe`, is the `app`
name as written, and its upper case with every character outside `A`–`Z`, `0`–`9` and space dropped is `source`; both cut
to their limits (24 and 48 bytes). No app id: neither key. Conformance: `fixtures/labels.json`.

### Choosing the form

The first matching row decides (`fixtures/forms.json` holds a case per row):

| # | condition | form | `why` (IPC) |
|---|---|---|---|
| 1 | media is off for this computer (`home::layout(h)` `media` false) | `absent` | `off` |
| 2 | the power feature's user state is `locked` or `suspending` | `absent` | `locked` |
| 3 | capability `unavailable` | `absent` | `unavailable` |
| 4 | no session (after the 5 s hold, below) | `absent` | `nothing_playing` |
| 5 | the session's app id is in `exclude_apps` | `absent` | `excluded` |
| 6 | no metadata (presence only) or no title | `transport` | `presence_only` |
| 7 | `[media] artwork = false` | `no_artwork` | `artwork_off` |
| 8 | the system gave no artwork, or it could not be decoded | `no_artwork` | `no_artwork` |
| 9 | the two image files are not (yet) on the card in this session | `no_artwork` | `artwork_pending`, or `artwork_failed` once the upload gave up |
| 10 | otherwise | `full` | null |

The position (`dur_ms`, `pos_ms`, `ts_ms`, `rate`) is sent with `full` and `no_artwork` when the session has a duration
above 0; a live stream has none and the progress row is not drawn.

### Track identity and when STATE is sent

**Track identity** = (app id, title, artist, album, duration rounded to whole seconds). `track` starts at 1 in each
service run and increases by one at every identity change (wrapping from 4294967295 to 1).

1. **New session** (handshake with a device advertising `media`, `max_frame` ≥ 1024): the current state at once.
2. **New track**: held up to **500 ms** from the first sight of the new identity, for the artwork to arrive from the
   system and its files to be on the card; then sent once (`full` if both files are there, else `no_artwork`). If the
   files arrive later for the same track, one more STATE with `full` follows (the design's "late artwork", at most once
   per track; later artwork changes within the track are ignored).
3. **Same track**: a change of `playing`, of `rate`, a seek (the reported position more than 2,000 ms from the
   extrapolated one), a capability change, a change of `can` alone, or anything else that changes the payload → sent
   after a 100 ms coalescing window. Position updates consistent with the extrapolation are never sent, nor is a `can`
   re-read that did not change (Windows' 2 s re-read): **nothing is periodic**. `can` is not part of the track identity.
4. **Session ends**: held **5 s**; a new session within them is a new track (rule 2); otherwise `absent`.
5. **Locked / suspending, media turned off**: `absent` at once (no hold); unlocked or turned on: the current state at
   once (after the source has reported it).
6. At most one STATE in flight, newest wins (`channel.md`).

### Artwork

* A new system artwork (`Artwork.id`) is processed off the controller (`spawn_blocking`) with
  `m80_image::artwork_cover` and `m80_image::artwork_background` (imaging contract "Recipes"); the last 8 results are
  kept in memory by artwork id. Decoding errors count as no artwork (row 8).
* **Before a STATE refers to a file**, it must be known on the card in this session: STAT `/cache/media/<hex>` (present
  with exactly 14,124 / 460,812 bytes = known), else upload it: MKDIR `/cache/media` once per session, then the
  **cover first**, then the background, through the files channel directly (`m80_proto::chan::files`: WRITE_BEGIN,
  WRITE_CHUNK, WRITE_END; not through the files feature's queue, not shown in `files.transfers`).
* Busy (files ERR 3: the device runs another transfer, e.g. a profile sync) → WRITE_BEGIN retried every 1 s for up to
  10 s, then the upload gives up for this track (`artwork_failed`); no space (ERR 6) → artwork stays off until the next
  handshake; link lost → abandoned. Uploads never delay a STATE: the texts go out on time in `no_artwork`.
* The raw artwork bytes never leave the computer; only the two processed files do.

### Commands

A COMMAND from the device → `MediaSource::send` through `spawn_blocking`, at most 2 s, answered as `channel.md` says:
media off → `media is off`; capability `unavailable` → `not supported`; no session, or an excluded app's — on macOS
checked with presence first, and then **no command is sent** (decision M9) — → `nothing playing`; the session's `can` is
`Some` and does not allow the command → `not supported`, and the source's `send` is **not called** (decision M13);
`Unsupported` → `not supported`; `Timeout` → `no reply`; `Refused` → `refused`. The IPC method `media.command` takes the
same path (its `-32602` reasons: `ipc.md`).

### Link loss, other computers, sleep

* Link lost: nothing is sent; the device discards its state after 15 s. The next handshake sends the current state
  (rule 1); files known on the card are forgotten (a new session STATs again).
* Another computer (KVM): its HELLO makes the device discard this computer's state; that computer's service sends its
  own (or nothing). This service, unlinked, sends nothing.
* The computer locks or goes to sleep: `absent` at once (rule 5); a sleep usually also ends the link (USB suspend).
* With the power feature's `idle_source = "none"` the lock is not known; the widget then stays while the computer is
  locked (documented, like power's own limits).

### Configuration

`[media]` in `config.toml` (validated at load; an invalid section is reported and the defaults used):

```toml
[media]
source = "system"     # "system" | "none" | "fake"
helper = "auto"       # macOS: "auto" (helper, falling back to transport only) | "off" (transport only)
artwork = true        # false: never the full form; no artwork leaves the computer
exclude_apps = []     # app ids never shown, exact match, e.g. ["org.mozilla.firefox"]
fake_file = ""        # source = "fake" only
```

The media on/off is not here: it is `[home] media` (decision M7).

## On the device: the media widget (media-fw)

* **Channel 8** handler (`M80_CHANNEL(media, .chan = 8, .name = "media", .cap = "media", …)`): STATE and the device
  rules of `channel.md`; on accepting a STATE it loads the cover (`imaging_file_load("/cache/media/<hex>", 84, 84, …)`
  into one of two PSRAM image buffers, 2 x 14,112 bytes) and checks the background (`imaging_file_check(…, 480, 480,
  0)`) on the link task, so the widget's form is settled before the LVGL task reads it.
* **The widget** (`HOME_WIDGET(media, .kind = "media", …)`, home contract H1): height 0 for `absent` (or when the state
  was discarded), 188 for `transport`, 220 for `full` and `no_artwork`; `layout_gen` changes when the form shown changes;
  `background()` returns the `bg` hash while `full` is shown. Its content is exactly `design/components/keyboard/
  media-widget.md` "Anatomy" (cover or placeholder tile, title, artist, source, elapsed, the progress bar in the theme's
  bar style, total, previous / play or pause / next; the transport-only positions; the no-image and on-image colours by
  `home_look_t.on_image`), with the data of `channel.md` "STATE".
* **Between updates**: the elapsed time advances once a second while `rate` > 0 and only the elapsed box and, when the lit
  count changes, one progress segment are repainted; a play/pause change repaints only that button; a new `track` in the
  same form updates the head and progress row only (`49,920 px`); a form change and a change of background are home-fw's
  one full repaint; a change of `can` repaints only the buttons whose enabled state changed. Times use the total's
  pattern for both boxes (`M:SS` under 10 min, `MM:SS` under 1 h, else `H:MM:SS`), so the bar never resizes during a
  track.
* **Taps**: the three buttons only (84 x 56, 120 x 56); pressed look while held (`color.raise` / `image.track`); up
  inside → COMMAND (`channel.md`); the glyph changes only with the next STATE.
* **Disabled buttons** (decision M13, in every form that has buttons, the transport-only one included): a button whose
  command is not in a present `can` is drawn in the design's disabled look, which is `design/components/keyboard/media-widget.md` "States" and
  `design/foundations/states.md` "Disabled": without an image a `color.surface-2` fill, a `color.line` rim and the
  glyph in `color.off`; on an image an `image.control` fill, no rim and the glyph in `image.track`; all three buttons
  alike. A disabled play or pause loses the accent fill, keeps its size and place and shows the glyph of the action it
  would take. With `can` empty the widget still shows. Reference renders `home-media-limited` and
  `home-media-disabled` (they land with the design branch, `design-system`). A disabled button takes no pressed look, a tap on it sends nothing and shows nothing; it is enabled again by
  the next STATE whose `can` names it, or has no `can`. A COMMAND answered `not supported` (a press that crossed that
  STATE) shows no toast; every other failure keeps its toast (`channel.md` "COMMAND").
* **Glyphs**: `prev`, `play`, `pause`, `next` (filled) and `note` at 28 px, rasterised to A8 bitmaps by a generator in
  the component (as settings-device's `icons/gen_icons.py`) from `design/assets/icons/` and tinted at draw time.
* **Cache clean-up** (the folder is flat, decision M11): at start (after the SD card is mounted, before the link) every
  file in `/cache/media/` is deleted;
  media-fw keeps, in RAM, the hashes referenced by the last 16 states; on every STATE with a new `track`, if the directory
  holds more than 64 files, files not among those hashes are deleted (directory order) until 48 remain. The current
  state's files are never deleted.
* **HELLO** (`M80_ON_HELLO`) and link loss (`appstate_linked()` false): the state is discarded (height 0).
* Safe mode: never runs.

GET **`dbg.media`** →
`{"form": text, "shown": text, "track": uint, "playing": bool | null, "can": [text] | null, "title": text | null, "artist": text | null, "source": text | null, "app": text | null, "dur_ms": uint | null, "elapsed_ms": uint | null, "rate": uint, "cover": hex | null, "bg": hex | null, "cover_ok": bool, "bg_ok": bool, "states": uint, "commands": uint, "cache_files": uint}`
(`form` as received, `shown` the form drawn — `no_artwork` for a `full` whose files are not usable —, `can` the enabled
buttons' commands in the order `previous`, `play_pause`, `next`, or null when the STATE had no `can` (all enabled),
`states` STATEs applied since boot, `commands` COMMANDs sent).

## The app (media-ui)

A **"Media"** panel contributed to the Appearance page through the UI panel slot (`docs/contracts/imaging/`; slot
`appearance`, order 300), the author's layout (no design yet; design request D3 of the imaging contract):
* Panel head "Media" with the fixed note "<Computer> only".
* The capability line from `media.get`: `full` — "Now playing works on this computer."; `transport` — "Only the app's name
  and the buttons work here: <message>."; `unavailable` — "Not available on this computer: <message>."; media off
  (`enabled` false) — "Media is off for this computer. Turn it on in Home screen." (the switch is the Home screen panel's).
* While something plays: the cover (`media.artwork {"kind": "cover", "size": 84}`, shown at 42 px) or the placeholder, the
  title and artist (or the app's name), and Previous / Play or Pause / Next buttons calling `media.command` (a test without
  the keyboard; disabled when `form` is `absent`, and each one disabled whose command is not in a present `now.can`, as
  on the keyboard; a `-32602` `not_supported` answer shows no toast).
* A note: "Track titles and covers go only to the keyboard, over USB."
* `media` notifications update the panel; no colour literal in `src/features/media/**`.

The Overview's live preview with the media widget is the desktop redesign's; `media.get` and `media.artwork` are its data.

## Seams

This contract owns no cross-lane seam; it uses those of imaging and home. Its one new crate is media-host's own.

| lane | calls | owned by | until that lane merges |
|---|---|---|---|
| media-host | `m80_image::artwork_cover`, `artwork_background`, `preview_png`, `DeviceImage`, `MEDIA_DIR` | imaging-host (`docs/contracts/imaging/` S1) | the stub returns `Unsupported`: every track is `no_artwork` (`why` `no_artwork`); tests fake the recipes |
| media-host | `home::layout(h)` → `HomeLayout.media` | home-host (`docs/contracts/home/` H2) | the stub: media on |
| media-host | `h.feature::<PowerFeature>()` → `get().user.state`, `subscribe_notes()` | power (built) | — |
| media-host | the files channel (`m80_proto::chan::files`), `h.link()` session requests | built | — |
| media-fw | `HOME_WIDGET`, `home_media_enabled()` (`home_widget.h`) | home-fw (H1) | the stub keeps the registration and builds the widget alone with `SET dbg.home {"widget": "media"}` |
| media-fw | `imaging_file_load`, `imaging_file_check`, `imaging_img_free` (`imaging.h`) | imaging-fw (S3) | the stub returns false: the widget shows `no_artwork` for `full` states (placeholder, no artwork background) |
| media-fw | `sd_toast` (`sd_rows.h`) | settings-device-fw (merging in wave 2) | its stub logs the text |
| media-fw | `appstate_linked`, `appstate_time_valid`, `M80_ON_HELLO`, theme tokens, `UI_IMAGE_*`, `ui_font` | built | — |
| media-ui | the UI panel slot | maintainer (imaging contract) | in place before the lanes branch |

**The helper crate** (`host/crates/m80-np-helper`, owner media-host). **Stub** (maintainer, with the scaffold): the crate
with `pub fn dylib() -> Option<&'static [u8]> { None }` and no `build.rs`, and m80d's dependency on it.

## Lanes and ownership

| lane | branch | may touch |
|---|---|---|
| firmware | `media-fw` | `firmware/components/media/**` (channel 8 handler and `"media"` capability, the state and its extrapolation, the media widget, its glyphs and their generator, the cache clean-up, commands and toasts, `dbg.media`, its `test_host/`), `tests/test_m80fw_media*.py` |
| service | `media-host` | `host/crates/m80d/src/features/media/**` (controller, form, sources: macOS + `macos_sys.rs`, Windows, fake; artwork and uploads; commands; IPC), `host/crates/m80-np-helper/**`, `host/crates/m80-ipc/src/api/media.rs`, `host/crates/m80ctl/src/cmd/media.rs`, `host/crates/m80-proto/src/chan/media.rs`, `host/crates/m80-proto/tests/golden_media.rs`, `host/crates/m80-sim/src/chan/media.rs` (the simulated device side of channel 8: stores STATEs, test API to press a button), `host/tests/media*.rs`, `host/docs/ipc/media.md` |
| ui | `media-ui` | `host/ui/src/features/media/**` (client + mock slice, the Media panel in the `appearance` slot) |
| integration | maintainer | this contract, the stub crate, the registry lines (`features/mod.rs`, `api/mod.rs`, `cmd/mod.rs`, m80-proto `chan/mod.rs`, m80-sim `chan/mod.rs`: `media,`), `host/crates/m80d/Cargo.toml` (dependency `m80-np-helper`; `windows` features `Foundation`, `Media_Control`, `Storage_Streams`; the lint comment naming `features/media/macos_sys.rs`), the protocol table row and `docs/protocol/chan-8-media.md`, `tests/crossstack/test_media.py`, the registry lines |

Registry lines: `tools/new-feature.sh media --chan 8 --lanes firmware,service,ui,crossstack` (no `contract` lane), then
the stub crate, before the lanes branch. The whole wave's scaffold, in order: `docs/contracts/imaging/README.md` "The
Home wave's scaffold". Paths do not overlap with the imaging and home lanes or the Deck wave.

## Acceptance tests

Firmware (host tests under ASan/UBSan; emulator with an SD image, the test acting as the host; `tests/test_m80fw_media*.py`):
* Each request vector of `fixtures/vectors.json` gets its response vector byte for byte; every device rule of `channel.md`
  as a host test (each ill-typed key → ERR 2 naming it and the previous state kept; an unknown `form` → absent; a
  130-byte title cut to 128 at a character boundary; a `source` with `é` dropped; `rate` 9000 → 8000; `cover` in
  `no_artwork` ignored; `can` `7` and `["next", 3]` → ERR 2 `can`; `can` absent → all three enabled, `[]` → none,
  `["next", "rewind"]` → next only, `["next", "previous", "next"]` → previous and next).
* Extrapolation host tests (fake clocks): valid device time with `ts_ms` 1.5 s in the past → elapsed `pos_ms + 1500`;
  time not valid → from receipt; `ts_ms` in the future → 0 added; 11 min old → from receipt; `rate` 0 holds; 2000
  doubles; stops at `dur_ms`.
* Emulator, forms against `design/reference/png/keyboard/` (`home-media`, `home-media-noart`, `home-noart`,
  `home-transport`): `state_full.json` with both files on the card (written by the test from images it builds) → `shown`
  `full`, the cover drawn with rounded corners, the artwork background; the same without the background file →
  `shown` `no_artwork`; `state_no_artwork.json` → placeholder, no progress row (no `dur_ms`); `state_transport.json` and
  `_bare` → 188 high, the app name or no head text; `state_absent.json` → height 0; `state_can.json` → `dbg.media` `can`
  `["play_pause"]`, previous and next in the disabled look, play or pause as usual; `state_can_empty.json` → the
  transport-only form with all three disabled. Before home-fw merges these are taken with `SET dbg.home {"widget":
  "media"}` (with and without `on_image`), after it on Home; the disabled look is reviewed against the design's
  reference renders `home-media-limited` and `home-media-disabled` (media-widget.md "States").
* Emulator, repaint budget: one second of playback flushes only the elapsed box (and a progress segment when the lit count
  changes); a `playing` change flushes only the play/pause button (≤ 120 x 56); a new `track` in `no_artwork` flushes only
  the head and progress row (≤ 416 x 120); a STATE that changes only `can` flushes only the buttons whose state changed
  (previous and next: two areas ≤ 84 x 56); no flush at all while paused.
* Emulator, commands: a tap on next sends `media_command_next_req`'s payload (seq aside); answered with
  `media_command_refused_rsp` → the toast "Next failed: nothing playing" (`dbg.settings` `toast`, once settings-device is
  in); no answer → "Next failed: no reply" after 5 s; the play/pause glyph does not change before the next STATE; a fifth
  tap with four in flight sends nothing. With `state_can.json`: a tap on next or previous sends nothing (`dbg.media`
  `commands` unchanged), shows no pressed look (no flush while held) and no toast; play or pause still sends. A tap on
  previous under `state_full.json` answered with `media_command_not_supported_rsp` → no toast; the same tap answered
  with `media_command_refused_rsp` still toasts.
* Emulator: a HELLO and 15 s without a frame each discard the state (`dbg.media` `form` `absent`); a restart empties
  `/cache/media/`; with 70 files there and a new `track`, 48 remain and the current state's two are among them.

Service (`cargo test`, against `m80-sim` with a fake source):
* `golden_media.rs`: every vector decodes to its typed message and encodes back byte for byte.
* `fixtures/forms.json`: each case's context gives its `form` and `why`; `fixtures/labels.json`: each app id gives its
  `source` and `app`; `fixtures/helper_lines.json`: the translator gives each line's `kind` and `now`.
* Timing (paused tokio clock): a new track whose files are on the card is sent once, `full`, within 500 ms; without
  artwork it is sent at 500 ms as `no_artwork`; artwork arriving at 1.2 s gives exactly one more STATE, `full`, after its
  uploads; a second artwork for the same track gives none; 60 s of steady playback after the first STATE sends nothing; a
  seek of 3 s sends one STATE, a drift of 1 s none; a session gap of 4 s sends no `absent`, of 6 s one `absent` at 5 s;
  a change of `can` alone sends one STATE after 100 ms (and one `media` notification), the same `can` reported again
  sends nothing.
* `can`: a source giving `Can { previous: false, play_pause: true, next: false }` sends `can` `["play_pause"]`
  (`media_state_can_req`'s payload for that track), all false sends `[]`, all true `["previous", "play_pause", "next"]`,
  `None` no `can` key; in every form but `absent`.
* Uploads: the cover's WRITE_BEGIN precedes the background's; a file STAT shows present is not uploaded; no STATE refers to
  a hash before its WRITE_END succeeded; ERR 3 on WRITE_BEGIN is retried every 1 s and gives up after 10 s
  (`artwork_failed`, texts already sent); a new session STATs again.
* Lock and privacy: the fake power user state `locked` → `absent` at once, `active` → the state at once; `home::layout`
  media false → `absent` at once and the source's `stop` called (no further events read), true → `start` again;
  `exclude_apps` → `excluded`; `artwork = false` → never `full`, no upload, no artwork processing.
* Device handling: a device without `media` or with `max_frame` 512 gets no STATE; every handshake sends the current state;
  one STATE in flight, the newest sent after its answer; a STATE timeout followed by no change re-sends the newest after
  10 s.
* Commands (through `m80_sim` channel 8's press API): `next` reaches the fake source and is answered `{"ok": true}`; a
  repeated seq runs once and gets the same answer; with nothing playing → `nothing playing` and the source's `send` is not
  called; media off → `media is off`; a source taking 3 s → `no reply` within 3 s; `next` while `can` is `["play_pause"]`
  → `not supported` and `send` not called, the same through `media.command` → `fixtures/ipc_media_command_not_supported_error.json`.
* macOS source, unit tests with injected spawner, presence and clock: spawn failure → `transport` / `helper_failed`;
  `none` with presence naming an app for 6 s → `helper_denied` and the helper killed; retry after 10 min; backoff 1, 2, 4 …
  60 s; the spawned command is exactly `/usr/bin/perl -e <loader> <path>` with no `PERL*` variable; `helper = "off"` never
  spawns. A real run on the development Mac against `research/media/testplayer` is manual (documented in
  `host/docs/ipc/media.md`), not part of the suite.
* Windows: the Windows source compiles and passes clippy for `x86_64-pc-windows-msvc` (`make -C host check-targets`, or the
  study's `-Zbuild-std` command where that target's std is not installed); it is never run. Its `Controls` → `Can` mapping
  ("Windows") is a pure function with unit tests on every OS.
* IPC: every `fixtures/ipc_media_*.json` (`ipc_media_get_can.json`: an injected source giving that session with only
  `play_pause` in its `Can`; the macOS-shaped fixtures have no `can`); `media` notifications on subscribe and on every change
  of `Media` (not per second); `media.artwork` sizes 16–480.
* Two m80d instances (KVM, as the profiles tests): each sends its own state after its handshake; the unlinked one sends
  nothing.

UI (vitest, mock client answering with `fixtures/ipc_media_*.json`):
* The Media panel renders in the `appearance` slot at order 300 with the capability line for each of
  `ipc_media_get.json`, `_transport.json`, `_unavailable.json`, `_off.json`; the now-playing row and cover from
  `media.artwork`; the buttons call `media.command` and show `-32602` `reason` `nothing_playing` as a toast; `media`
  notifications (`ipc_media_notification.json`) update the play/pause button. With `ipc_media_get_can.json` Previous and
  Next are disabled and Play or Pause enabled; with `ipc_media_get.json` (no `can`) all three are enabled; a
  `media.command` answered with `ipc_media_command_not_supported_error.json` shows no toast.

## Cross-stack scenario (integration)

`tests/crossstack/test_media.py`, with imaging and home merged: m80d with `[media] source = "fake"` and a fake file
naming a playing track with a PNG artwork → within 2 s the emulated card holds both files and `dbg.media` shows `full` with
that track; Home's frame shows the widget at y 132–352 over the artwork with the on-image set; a tap on next in the
emulator → the fake's `.commands` file gains `{"cmd": "next"}`; the fake set to `"can": ["play_pause"]` → `dbg.media`
`can` `["play_pause"]`, previous and next in the disabled look and a tap on next adds nothing to `.commands` (no toast);
the fake back to no `can` → all three enabled; the fake set to paused → the play glyph, the elapsed time stops; the fake
power source reporting `locked` → `absent` and Home back to the wallpaper in one flush; `m80ctl home set --media off` →
`absent`; a second m80d with another `host_id` handshaking → the device discards the first one's state.

## Requests to other contracts

* **Protocol (`docs/protocol/README.md`)**, by the maintainer: the row `| 8 | media | now playing on Home (contract
  docs/contracts/media/) | chan-8-media.md |` (8–15 otherwise still reserved); `channel.md` moves to
  `docs/protocol/chan-8-media.md` at integration.
* **Home (`docs/contracts/home/`)**: none beyond what that contract states (`media` key, H1, H2).
* **Imaging (`docs/contracts/imaging/`)**: none beyond S1 and S3 (the media cache path `/cache/media/`, `MEDIA_DIR`).
* **Design system**: the Media panel on Appearance (imaging request D3). The disabled transport button is **settled**
  (design, 2026-11-14; decision M13): drawn disabled, a tap does nothing, no "not supported" toast. The design file change
  (a "Disabled" row in `media-widget.md` "States" and the reference renders `home-media-limited` and
  `home-media-disabled`) is landed on the design branch and awaits the owner's approval
  (design request, media widget); media-fw draws no interim look.
* **gaps1 (`docs/contracts/gaps1/` "Activity kinds")**: add the row `| media | media | — (later) | reserved, not recorded
  in the Home wave | — | — | capability facts only; never a title, artist, album or artwork |`.

## Open points

1. **Signing the helper** with m80d's Developer ID before it is embedded, and the product's privacy note about it
   (study §9, §10 R8): packaging, not this wave.
2. **Windows** is unverified (study §7 list).
3. **Browser artwork on macOS** stays unavailable (study R7): browser media shows `no_artwork`.
4. **Titles in scripts the keyboard cannot draw** (GAPS row 28).
5. **Upload time** of the 460,812-byte background over the real link (imaging contract "Sizes"): to measure on hardware;
   it decides how often a track's first STATE is `no_artwork` followed by `full`.
6. **The live preview** of the media widget in the app (Overview) is the desktop redesign's.
7. **Supported commands on macOS** (decision M13): the study does not show that the helper or m80d can read which
   commands the now-playing app supports (`research/media/mediaremote/mr_probe.m` calls
   `MRNowPlayingRequest.localSupportedCommands`; no result is recorded), so macOS sends no `can` in v1. If a later study
   finds a reliable source, macOS fills `NowPlaying::can` and nothing else in this contract changes.
