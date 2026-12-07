# System-wide "now playing" for the media widget: feasibility (macOS, Windows)

Investigation with working prototypes, 2026-11-13. Machine: Apple M1 Max, macOS 27.2 (`sw_vers` build 26B123).
Prototypes and how to rerun every observation: [`research/media/`](../../research/media/README.md). Windows: no machine,
design compile-checked only. The widget being fed: `design/components/keyboard/media-widget.md`.

Markers used throughout: **O** = observed on this Mac in this investigation; **D** = documented by Apple or
Microsoft; **R** = reported by developers (source and date in [Sources](#sources)); **—** = not available.

## 1. Executive answer

**What the media widget can rely on:**

| | Any app that publishes to the OS "Now Playing" service (browsers, Music, Spotify, native players) | Apps that do not publish (VLC 3, `afplay`, legacy players) |
|---|---|---|
| **Windows 10 1809+ / 11** | **Full form**, through a public API (GSMTC): title, artist, album, artwork when the app supplies it, play state, position (extrapolated), transport. No consent, no privileges. Compile-checked; **unverified on Windows**. | Absent |
| **macOS 27.2, with the read helper** (ships today) | **Full form** for native players. **No-artwork form** for browser media: Chrome 157 and WebKit announced artwork but never handed over the bytes. Transport for every publishing app. No consent prompt. Depends on a private framework plus an Apple-tolerated loophole, so treat it as revocable. | Absent |
| **macOS, helper broken by a future update** | **Transport-only form** ("Now playing", previous / play-pause / next), detected and switched automatically. No consent. | Absent |
| **macOS, Apple also blocks commands** | **Absent.** Media keys stay possible as transport only, with the Accessibility consent. | Absent |

The macOS answer in one paragraph:
- **Reading:** macOS (still, on 27.2) has no public API for reading another app's now-playing state. The private MediaRemote framework refuses to give metadata, play state or events to an ordinary process (O). It does serve the same calls when they run inside an Apple process whose identifier starts with `com.apple.`, such as `/usr/bin/perl` or `/usr/bin/osascript` (O).
- **Commands:** play, pause, toggle, next and previous are accepted from an ordinary process (O). So is the question "which app is now playing" (O).
- **What m80d should ship:** a small helper that `/usr/bin/perl` loads to read events, plus commands sent from m80d itself.
  - Cost: measured at ≈0 % CPU and 0 idle wake-ups while idle.
  - Fallback: if Apple closes the helper route, m80d detects the denial and degrades to the transport-only form.
- **What not to build on:** per-app AppleScript (an Automation consent prompt per player, and Music or Spotify only), synthesized media keys (Accessibility consent, and presses were dropped), and an Apple-prefixed bundle identifier (spoofing; works today, not shippable).

## 2. Method

**What I ran**
- One probe of every MediaRemote read and command call, built two ways:
  - as an ordinary ad-hoc-signed CLI (stands in for m80d);
  - as a dylib hosted by `/usr/bin/perl` (`com.apple.perl`, platform binary, no hardened runtime).
- The read again through JXA in `/usr/bin/osascript`.
- A non-prompting consent probe (`AEDeterminePermissionToAutomateTarget(..., askUserIfNeeded=false)`, `AXIsProcessTrusted`, `CGPreflightPostEventAccess`).
- A distributed-notification observer, a media-key poster, and a CPU and wake-up meter (`proc_pid_rusage`).
- The production-shaped helper, plus the Rust source seam that supervises it.

**Sessions to observe.** Nothing was playing on the machine. Every session was something I started and could restore:
- a **silent native test player** (`MPNowPlayingInfoCenter` + `MPRemoteCommandCenter`; it logs each command it receives);
- a **Media Session web page** with silent audio, run in a throwaway Chrome instance (temporary profile, mock keychain, autoplay flag; the user's profile was not touched) and in WKWebView (WebKit, Safari's engine; Safari itself was not launched);
- a generated silent WAV opened in VLC and QuickTime, and played with `afplay`.

**What I did not do**
- I sent no Apple Event to any app; Automation would have prompted.
- I did not start Music, Podcasts or TV: they would have played the user's library or streams aloud.
- I did not touch the running Firefox, the user's Safari session, or any library or playlist.
- I clicked no dialog.
- Probe output redacts strings to their length unless asked otherwise.

## 3. Capability matrix

### macOS

| Approach | Metadata | State | Position | Artwork | Transport | Events | Any-app coverage | Permissions / consent | Fragility | Idle cost |
|---|---|---|---|---|---|---|---|---|---|---|
| **A. MediaRemote, called by m80d directly** (ordinary signed process) | — (O: empty dictionary) | — (O: always "not playing"; `localPlaybackState` coarse and stale) | — (O) | — (O) | **yes** (O: play, pause, toggle, next, previous to the test player, Chrome, WebKit) | — (O: no notifications delivered) | Transport and **which app** (bundle id via `MRNowPlayingRequest.localNowPlayingPlayerPath`, O) for every publishing app | none (O) | medium: private API; reads blocked since 15.4 (R), commands still open (O, R) | presence poll 2.2 ms CPU/min at 1 Hz, 1 wake-up/s (O); commands: none |
| **B. MediaRemote in a `/usr/bin/perl`-hosted helper** (the mediaremote-adapter technique; ours is `np_helper.m`) | **yes** (O: title, artist, album) | **yes** (O) | **yes** (O: duration, elapsed at timestamp, rate) | **native players: yes** (O: original JPEG ≈1–2 s after the track starts); **Chrome 157, WebKit: no** (O: id, MIME and size announced, bytes never delivered) | via A | **yes** (O: `NowPlayingInfoDidChange` / `IsPlayingDidChange` on every change, nothing during steady playback; command → updated state 67–193 ms end to end) | every app that publishes to Now Playing (O: test player, Chrome, WebKit; R: Music, Spotify, Safari, Firefox) | none (O) | **high**: private API, a gate Apple tightened in 15.4, and a deprecated runtime (perl) | **0.1 ms CPU/min idle, 0 idle wake-ups**; ≈2.8 ms per track change with artwork; 15–19 MB RSS for the extra process (O) |
| **C. MediaRemote via JXA in `/usr/bin/osascript`** (`MRNowPlayingRequest`) | yes (O) | yes (O) | yes (O) | — (O; R: JXA cannot pass the block needed) | via A | — (polling only) | as B | none (O) | high (as B; osascript itself is not going away) | one-shot per poll: **7.7 % of a core at 1 Hz** (O); persistent loop: 0.14 % but **29 wake-ups/s** (O) |
| **D. Own binary identified as `com.apple.*`** | yes (O) | yes (O) | yes (O) | as B (O) | yes | yes | as B | none | highest; impersonates Apple's namespace: **do not ship** | as B |
| **E. Per-app AppleScript / ScriptingBridge** (Music, Spotify, VLC, QuickTime) | yes (R) | yes (R) | yes, `player position` (R) | Music raw data (R; Tahoe regressions for streamed tracks, R) | yes (R) | — (poll) | scriptable apps only; no browsers | **Automation prompt per target app** (O: Music and QuickTime return `-1744` "would prompt"); `AEDeterminePermission…` blocked >6 s for Firefox and Safari (O) | medium: public mechanism, but Music's dictionary regressed in 26 (R) | not measured (not exercised: it would prompt) |
| **F. Distributed notifications** (`com.apple.Music.playerInfo`, `com.spotify.client.PlaybackStateChanged`) | partial (R) | yes (R) | Spotify: position (R) | — | — | **yes** | Music and Spotify only | none (O: named observation delivers userInfo; observing all (nil) names delivers nothing) | low–medium: undocumented payloads | ≈0 |
| **G. Synthesized media keys** (`NX_SYSDEFINED` via `CGEventPost`) | — | — | — | — | partial (O: reached the now-playing app, but **3 of 8 presses were dropped**) | — | the now-playing app | **Accessibility / PostEvent** grant for m80d (O: iTerm2 has it here; m80d would need its own) | medium | 0 |
| **H. Public Now Playing APIs** (`MPNowPlayingInfoCenter`, WWDC26 `NowPlaying` framework) | publish own playback only (D) | — | — | — | — | — | none | — | — | — |

### Windows

| Approach | Metadata | State | Position | Artwork | Transport | Events | Any-app coverage | Permissions | Fragility | Idle cost |
|---|---|---|---|---|---|---|---|---|---|---|
| **W1. GSMTC** (`GlobalSystemMediaTransportControlsSessionManager`) | yes (D) | yes, plus per-button enabled flags (D) | yes, stale: `Position` as of `LastUpdatedTime`, apps update "about every 5 s" (D) → extrapolate | yes, thumbnail stream when the app supplies one (D); arrives after the title (R) | yes (D) | yes (D), but reported to stop firing → also poll (R) | apps that integrate SMTC: Chrome, Edge, Firefox, Spotify, Apple Music for Windows, new Media Player (R); not VLC 3, iTunes or legacy WMP (R) | none; works unpackaged (D, R) | low: public since 1809 | unmeasured (design: events plus a 2 s re-read) |
| W2. Media keys (`SendInput` `VK_MEDIA_*`) | — | — | — | — | yes (D) | — | the current session | none | low | 0 |

## 4. What was observed on this Mac, per app

| App (version) | Publishes to Now Playing | Read through the helper (B) | Artwork bytes | Commands from m80d's position (A) |
|---|---|---|---|---|
| Native test player (`MPNowPlayingInfoCenter`) | yes, as `testplayer` | title, artist, album, duration, elapsed, rate, timestamp, artwork id/MIME/size; events on every change | **yes**: 300×300 JPEG (as published), ≈1–2 s after the track starts, with a second change event | play, pause, toggle, next, previous: all delivered; command → updated state 67–193 ms end to end through the Rust prototype |
| Chrome 157.0.8103.51 (throwaway instance, Media Session page) | yes, as `com.google.Chrome` | title, artist, album, duration 120 s, elapsed, rate | **no**: id, MIME and 768×768 announced; no bytes over ≈3 min, with artwork over `file://` or `http://` | next, next, previous, pause, play: all reached the page |
| WebKit / WKWebView (Safari's engine; macOS 27.2) | yes, as `com.apple.WebKit.GPU` (no parent bundle id in our host) | title, artist, album, duration, elapsed, rate | **no**: `image/tiff` 300×300 announced, no bytes | next, play, previous reached the page; pause took effect (handled by WebKit) |
| Apple Music (27.2) | running but idle, not the now-playing app: **not observed** | — | — | not sent. Starting playback would play the user's library aloud; AppleScript would prompt (`-1744`) |
| Spotify | not installed | | | |
| Safari | not launched (it would restore the user's session); see WebKit | | | |
| Firefox | running (user's), not playing; **not touched** | | | |
| Brave | not tested | | | |
| VLC 3.0.20 | **no**: played the silent WAV, never appeared in Now Playing | — | — | not reachable through MediaRemote (commands go to the now-playing app) |
| QuickTime Player | not while paused after opening; **playing not tested** (needs AppleScript, which prompts, or input into its window) | — | — | — |
| `afplay` | **no** | — | — | — |

Also observed:
- With no now-playing app, a play command or media key would go to the system default and launch Music. That is why I sent nothing without first checking that the test player was the now-playing app.
- On every track change MediaRemote briefly drops the artwork bytes and re-attaches them about 60 ms later. Without a short settle window the widget would flicker Full → No artwork → Full (two full repaints).

## 5. How the macOS gate works (O, macOS 27.2)

I built the same probe with different identities:

| Info.plist `CFBundleIdentifier` | Code-signing identifier | Read result |
|---|---|---|
| none | `mr_probe` (linker ad-hoc) | denied |
| `dev.m80.probe` | `dev.m80.probe` | denied |
| `com.apple.m80probe` | `com.apple.m80probe` (ad-hoc) | **allowed** |
| `com.apple.m80probe` | `dev.m80.probe` | **allowed** |
| `dev.m80.probe` | `com.apple.m80probe` | denied |
| none | `com.apple.m80probe` | **allowed** |

What the table shows:
- mediaremoted checks the client's *bundle identifier*: the Info.plist one if present, else the code-signing identifier. Anything starting with `com.apple.` is allowed, even ad-hoc signed.
- It is not an entitlement check and not a platform-signature check. This matches the BetterTouchTool developer's statement (R, 2025-06). The earlier inference that it keys on the platform signature is contradicted by these rows.
- Implication: `perl` and `osascript` pass only because of their names. Apple can replace this name check with an entitlement or an allowlist in any update, and both hosts would stop working at once (risk R1).

**What an ordinary process still gets** (O):
- the now-playing app's bundle id (cleared when the app quits);
- `localLastPlayingDate`;
- a coarse `localPlaybackState` (0 = no player, 2 = a player exists, even while it plays);
- command delivery.

The bundle id plus command delivery is exactly the transport-only form, plus a denial detector: if the helper reports "nothing playing" while the presence query names an app, the helper is being refused.

## 6. Measured costs (O, 60 s windows, `proc_pid_rusage`)

| Scenario | CPU | Idle wake-ups | Interrupt wake-ups | RSS |
|---|---|---|---|---|
| perl helper, nothing playing | 0.1 ms/min | 0 | 0.02/s | 14.9 MB |
| perl helper, steady playback | 1.6 ms/min | 0 | 0.05/s | 17.7 MB |
| perl helper, a track change every 10 s (with artwork) | 16.8 ms/min (≈2.8 ms per change) | 0 | 0.27/s | 18.6 MB |
| Rust source (supervisor) + helper, steady playback | 0.0 + 0.1 ms/min | 0 | 0.02/s | 2.3 MB + 20 MB |
| Rust source + helper, nothing playing (one presence cross-check) | 6.9 + 0.1 ms/min | 0 | 0.03/s | 12.2 MB + 14 MB |
| JXA, one `osascript` per poll, 1 Hz | 4.6 s/min (7.7 % of a core) | | | |
| JXA, one persistent `osascript` polling at 1 Hz | 86 ms/min | 0 | 29/s | 10 MB |
| Ordinary-process presence poll (bundle id), 1 Hz | 2.2 ms/min | 0 | 1/s | 8 MB |

Notes:
- Loading MediaRemote into the parent (needed for commands and presence) took the prototype's RSS from 2.3 to 12 MB, mostly shared-cache pages. Today's `m80d` is 6–9 MB.
- The helper adds a second process of 15–20 MB RSS (perl plus Foundation).
- Both are event-driven. Nothing polls while the helper is healthy; while nothing plays, the presence cross-check runs once a minute.

## 7. Windows design (compile-checked, unverified)

**What was checked**
- `research/media/rust-proto/src/windows.rs` (no `unsafe`) builds cleanly with `cargo check` and `clippy -D warnings` against `windows` 0.62 for `x86_64-pc-windows-msvc`. That is the crate and version `m80d` already uses for GPU stats; it needs the features `Foundation`, `Media_Control` and `Storage_Streams`.
- No Windows std is installed here. The check builds std from the toolchain's `rust-src`: `RUSTC_BOOTSTRAP=1 cargo clippy --target x86_64-pc-windows-msvc -Zbuild-std=std,panic_abort --offline`. The same trick would let `host/`'s `make check-targets` run on a machine without rustup targets.

**Design**
- `RequestAsync().join()` once, on start.
- Watch the **current** session (the one the media keys control). Re-attach the session's three change events whenever `CurrentSessionChanged` / `SessionsChanged` fire.
- Coalesce bursts, and re-read every 2 s as a safety net, because events are reported to stop firing (R).
- Map the timeline to `(position at LastUpdatedTime, rate)`.
- Read the thumbnail once per track, plus one re-read 500 ms after a track change; there is no artwork id, so hash the bytes.
- Map `Controls.Is*Enabled` to which buttons are enabled.
- Commands: `TryTogglePlayPauseAsync`, `TryPlayAsync`, `TryPauseAsync`, `TrySkipNextAsync`, `TrySkipPreviousAsync`.

**Must be verified on a real Windows machine**
1. Runs from the unpackaged per-user `m80d` (Run-key launch, no console). Check COM/MTA initialisation through `windows-rs` and that `RequestAsync` succeeds.
2. The events fire at all; whether they stop over long uptimes; how often the 2 s re-read actually catches something.
3. Thumbnail stream (`OpenReadAsync` → `DataReader`) for Spotify, Chrome, Edge, Firefox and Apple Music: format, size, delay after the title.
4. Timeline quality per app; extrapolation against the app's own UI over a 4-minute track.
5. Which session `GetCurrentSession` picks with two players open; `SourceAppUserModelId` formats (Win32 vs packaged).
6. Commands when a button is disabled (expect `false`, not an error) and their latency.
7. CPU and wake-ups idle (no session, paused session) and with a playing browser tab.
8. Windows 10 22H2 and Windows 11 24H2/25H2.
9. Behaviour across lock and unlock, sleep and resume, fast user switching (sessions belong to the interactive user).

## 8. Recommended architecture for a `media` feature in `m80d`

```
 macOS                                                     Windows
 ┌─────────────── m80d (features/media/) ──────────────┐   ┌──────── m80d (features/media/) ──────┐
 │ MediaSource (trait)                                  │   │ MediaSource                          │
 │  MacSource: sensor thread                            │   │  WinSource: sensor thread            │
 │   ├─ helper supervisor ──spawn──► /usr/bin/perl      │   │   GSMTC: events + 2 s re-read        │
 │   │    JSON lines ◄─────────────── np_helper.dylib   │   │   commands: Try*Async                 │
 │   │    (MediaRemote reads, notifications)            │   └───────────────┬──────────────────────┘
 │   ├─ presence: MRNowPlayingRequest (no entitlement)  │                   │
 │   └─ commands: MRMediaRemoteSendCommand (direct)     │                   │
 └───────────────┬─────────────────────────────────────┘                   │
                 ▼  watch channel: Option<NowPlaying> + Tier                ▼
        media controller (tokio): form decision, art settle window, de-dup, pushes to device
                 │                         │
                 ▼                         ▼
        artwork → image pipeline       IPC media.* (UI preview, commands, config)
        (cover 84², background 480², M80I fmt 0, content-addressed)
```

**Seam.** `MediaSource` as in `research/media/rust-proto/src/lib.rs`: `start(events)` and `send(Command)`.
- One implementation per OS, picked at run time like `stats::GpuSource`. Unsupported platforms get a null source, so the widget is absent.
- OS calls block, so sources run on their own thread (as the GPU sampler does) and publish into a `tokio::sync::watch`. The controller never blocks.
- `unsafe` stays confined to `macos_sys` (dlopen MediaRemote, `objc_msgSend` presence), following the GPU-stats FFI precedent. The Windows source needs none.

**macOS fallback order** (automatic, re-evaluated at run time):
1. **Helper** (tier Full): `/usr/bin/perl -e <loader> <m80d dir>/np_helper.dylib`.
   - Strip `PERL5OPT` / `PERL5LIB` from its environment.
   - It exits with its parent (kqueue `NOTE_EXIT`, stdin EOF), so it cannot orphan; observed.
   - Restart with backoff 1 s → 60 s.
   - Ship the dylib signed with m80d's Developer ID next to the binary. perl has no library validation, so it loads.
2. **Presence + transport** (tier PresenceAndTransport → widget "Transport only").
   - Used when the helper cannot start, keeps crashing, or is **denied**: it says "none" while presence names an app. That check runs 6 s after a "none", then once a minute while idle; prototyped and observed with a refused host.
   - Retry the helper every 10 min and after every m80d start.
3. **Absent**: MediaRemote missing, or presence and commands also refused.
4. *(Optional, off by default)* A JXA host instead of perl if Apple removes perl: metadata without artwork, by polling. Use a persistent `osascript` at ≥2 s, accepting about 15 wake-ups/s, never one process per poll.
5. *(Optional, opt-in only)* Music/Spotify via AppleScript, behind an explicit user action in the UI that triggers the Automation prompt with `NSAppleEventsUsageDescription`. Only if tiers 1–2 are gone and users ask.

**Windows:** GSMTC → Absent. Media keys are not needed: GSMTC commands cover transport.

**What is sent to the device and when**
- On a change of track identity, play state, form, or a position discontinuity (seek, or a reported position more than 2 s from the extrapolated one); never periodically. The keyboard advances elapsed time once a second from the last `(position, rate)`, as the widget spec already says.
- New-track settle: hold a new track up to 500 ms for its artwork before sending the form, to avoid the observed double repaint. Then send No artwork; send Full later if the art arrives.
- Commands from the keyboard → `MediaSource::send` → reply ok or error. The play/pause glyph changes only on the next state update, as the spec requires.
- Forms (`NowPlaying::form`):

  | Condition | Form |
  |---|---|
  | title and artwork and duration > 0 | Full |
  | no artwork | No artwork (browser media on macOS today) |
  | no duration | No position (live streams; some apps) |
  | no metadata | Transport only (macOS tier 2) |
  | no session | Absent |

  Hysteresis: the widget leaves after 5 s of "none", so a track change that briefly passes through "none" does not cause two full repaints.
- **Source label:** derived from the app id (`MUSIC`, `CHROME`, `SAFARI` for WebKit's GPU process, etc.).

**Artwork flow** into the image pipeline:
1. The source hands over the bytes as the app gave them: JPEG/PNG from native apps on macOS, TIFF announced by WebKit, the thumbnail stream on Windows. It also gives an id: MediaRemote's artwork identifier, or a content hash on Windows.
2. m80d decodes (ImageIO / WIC, or the imaging crate the maintainer picks for wallpapers).
3. It produces two device images in the theme contract's `M80I` format, fmt 0 (RGB565 LE):
   - the cover at 84×84, cropped square;
   - the background at 480×480: blurred, darkened until `image.text` passes 7:1, dithered.
4. Both are pushed once per artwork id over the existing files channel to a content-addressed cache (e.g. `/cache/media/<sha256>.cover` / `.bg`), like wallpapers.
5. The state message then references the hashes. The device shows the placeholder until the file exists.
6. Cap the cache (e.g. 16 entries, LRU, cleaned by the firmware as wallpapers are). The raw bytes never leave the computer.

**Config** (`[media]` in `config.toml`):

```toml
enabled = true
artwork = true               # false: no-art form only
helper = "auto"              # "auto" | "perl" | "jxa" | "off"
exclude_apps = []            # bundle ids / AUMIDs never shown, e.g. a private browser
```

## 9. Privacy

- **What is read:** title, artist, album, artwork and the app id of whatever plays, **system-wide**: music, podcasts, and the tab titles of web media (a video title in a browser).
- **Where it goes:** it leaves m80d only to the keyboard over the USB link, and to local IPC clients of the same user (the UI preview). Never to a network.
- **Logs:** never log titles at `info` (log the app id, form and tier). Debug logs redact by default, as the probes here do. The helper's stderr is discarded.
- **On the keyboard:** artwork caches by hash; titles live only in RAM and are not written to SD.
- **User control:** `enabled = false` and `exclude_apps` in config; the UI should offer both. Media should also stop while the computer is locked (the power feature already tracks lock): the keyboard can show a title to anyone at the desk.
- **The helper:** reads but sends nothing. It holds MediaRemote's read access while it runs, which is exactly what Apple restricted in 15.4 (CVE-2025-46308, "an app may be able to leak sensitive user information", D, entry added 2026-06-10). Ship it only with this purpose and these limits stated in the product's privacy notes.

## 10. Risks and what would break it

| # | Future change | Effect | Detection / mitigation |
|---|---|---|---|
| R1 | mediaremoted switches from the `com.apple.` name check to an entitlement or allowlist (BTT's developer expects a "fix in a future security update", R) | perl and osascript hosts both lose reads | denial detector → Transport only, automatically (prototyped) |
| R2 | `/usr/bin/perl` removed (scripting runtimes deprecated since 10.15) | helper cannot start | spawn failure → JXA tier (no art, polling) or Transport only |
| R3 | perl gets hardened runtime / library validation | perl refuses to load our dylib | spawn exits immediately → backoff → Transport only |
| R4 | commands from ordinary processes blocked too | no transport | `SendCommand` returns false or no state change → widget Absent; optional media keys behind Accessibility consent |
| R5 | presence (player path) blocked | no transport-only form and no denial detector | the helper's own "none" is then trusted; widget Absent |
| R6 | private symbols renamed (`MRMediaRemoteGetNowPlayingInfo`, notification names, `MRNowPlayingRequest` selectors) | helper reports an error; presence returns `None` | every symbol is `dlsym`'d or `respondsToSelector`-checked: degrade, never crash |
| R7 | browser artwork stays unavailable | No artwork form for web media | acceptable degraded form. Possible follow-up: MediaRemote's playback-queue request with an explicit artwork size (attempted here, not finished) |
| R8 | security tools flag "foreign dylib loaded into perl" | user-visible warning | sign the dylib; document it; offer `helper = "off"` |
| R9 | Windows events stop firing (R) | stale widget | 2 s re-read |

**App Store vs notarised Developer ID**
- The Mac App Store is impossible for this design: private API (guideline 2.5.1) and sandboxing, which also blocks spawning perl with our dylib (D, R).
- Notarisation is an automated malware and signing scan, not App Review (D). Notarised apps already ship the perl technique (R: Music Presence 2.3.1, 2025-06-15).
- m80d is already a Developer ID per-user agent, so nothing changes there.
- If tier 5 (AppleScript) is ever added: the hardened-runtime entitlement `com.apple.security.automation.apple-events` plus `NSAppleEventsUsageDescription`. For a launchd agent, TCC needs a stable signed identity and an Info.plist (D, R).

## 11. Wire and IPC sketch (for the maintainer's contract; not a contract)

**Device channel:** a new fixed channel from the reserved 8–15 range, e.g. `8 media`.

| Dir | Kind | Method | Payload (CBOR map, short keys) |
|---|---|---|---|
| host → dev | EVT | `STATE` | `g` track generation (uint, bumps on track identity change); `f` form (0 full, 1 no art, 2 no position, 3 no art + no position, 4 transport only); `p` playing (bool; absent = unknown); `t` title, `a` artist, `s` source label (UTF-8, each ≤ 96 bytes, cut on a character boundary); `d` duration ms, `e` elapsed ms at send time, `r` rate ×1000 (0 paused); `c` / `b` cover / background image hash (bytes(32)); `en` enabled buttons bitmask (prev, play/pause, next). Absent keys = unknown, per the forms. Sent on change only. |
| host → dev | EVT | `CLEAR` | — (no session: the widget leaves) |
| dev → host | REQ | `CMD` | `{"c": 0 toggle, 1 play, 2 pause, 3 next, 4 previous}` → RSP `{}` or ERR (no session / unsupported). The glyph waits for the next `STATE`. |
| dev → host | REQ | `GET` | — → RSP: the last `STATE` payload or empty (after a device restart; the host also re-sends on link-up) |

- Discovery: the device advertises `media` like `stats`; the host sends nothing to a device that does not.
- Artwork: through the existing files channel into `/cache/media/<sha256 hex>` as `M80I` fmt 0, **before** the `STATE` that references it. A missing file = placeholder; the device never fetches.
- Sizes: the contract must size `STATE` against the negotiated frame. The v1 floor is 256 bytes; two 32-byte hashes plus three 96-byte strings need about 400. Either cap the strings (about 64 + 64 + 16 bytes fits) or require a larger negotiated frame for media.
- Cross-stack testability: a `FakeSource` in m80d (like `--fake-stats`) driving the emulator; fixtures for every form.

**IPC namespace `media.*`** (JSON-RPC):

| Method / topic | |
|---|---|
| `media.get` | → `{ tier, form, playing, app_id, source, title, artist, album, duration_ms, position_ms, at_unix_ms, rate, artwork: {id, mime} \| null }` |
| `media.command {cmd}` | → `ok` / error (lets the UI and `m80ctl` test transport without a keyboard) |
| topic `media.changed` | same object as `media.get`, on change |

Config stays file-based like the other features. The UI exposes `enabled`, `artwork`, `exclude_apps` and the current tier, e.g. "Media: transport only on this Mac".

## 12. Unverified or open

- **Apple Music, Spotify, Safari itself, Firefox, Brave, QuickTime playing:**
  - not observed (Section 2 says why);
  - MediaRemote coverage of Music, Spotify, Safari and Firefox is reported by every adapter-based project (R);
  - Music's and Spotify's notification payloads on 27.x are not checked;
  - whether Safari reports `com.apple.Safari` as the parent bundle id of the WebKit GPU client is not checked.
- **Artwork for browser media on macOS:** whether a playback-queue request with an explicit artwork size returns the bytes. Attempted; the private call signatures were not resolved in time.
- **Windows:** everything in Section 7 beyond compiling.
- **macOS 26.x and 27.0–27.1:** not tested here. Reports say the perl and osascript routes work on 26.x and 27.0 (R).
- **AppleScript consent prompts:** not triggered by design. Their wording and behaviour for an m80d launch agent remain to be tested on a machine where a prompt is acceptable.

## Sources

Local observations: this machine, 2026-11-13, prototypes in `research/media/`. Web sources, as collected by the research pass on 2026-11-13 (dates are publication, commit, issue or page-update dates):

- Apple, macOS Sequoia 15.4 security content (release 2025-03-31; MediaRemote CVE-2025-46308 entry added 2026-06-10): https://support.apple.com/en-us/122373
- 15.4 beta 3 (24E5228e) breakage, BetterTouchTool forum, 2025-03-13: https://community.folivora.ai/t/now-playing-is-no-longer-working-on-macos-15-4/42802 ; BTT note quoted at https://forum.keyboardmaestro.com/t/beware-upgrading-to-macos-15-4-if-you-need-now-playing-data/40285 (2025-03-31)
- LyricFever issue #94 (reads blocked, commands still work; entitlement names), 2025-03-22/23: https://github.com/aviwad/LyricFever/issues/94
- ungive/mediaremote-adapter (perl technique; README "last tested" 2026-09-04; release v0.7.7 2026-09-03; last commit 2026-11-11; issue #41 2026-09-28): https://github.com/ungive/mediaremote-adapter
- servitola/nowplayingseek, how-it-works (26.6, 2026-09-18) and compatibility (27.0 VM, 2026-10-01): https://github.com/servitola/nowplayingseek
- JXA `MRNowPlayingRequest` gist (last active 2026-03-24): https://gist.github.com/SKaplanOfficial/f9f5bdd6455436203d0d318c078358de
- boring.notch (perl reads, direct `MRMediaRemoteSendCommand`; v2.8-rc.0 ≈2026-10): https://github.com/TheBoredTeam/boring.notch
- SketchyBar issue #708 (built-in media events broken since 15.4, 2025-04-03): https://github.com/FelixKratz/SketchyBar/issues/708
- Music Presence releases (2.3.1 moved to mediaremote-adapter, signed and notarised, 2025-06-15): https://github.com/ungive/discord-music-presence/releases
- nowplaying-cli issue #28 (closed 2026-04-05): https://github.com/kirtan-shah/nowplaying-cli/issues/28
- Apple Developer Forums, Music AppleScript regression on Tahoe (2025-09/10): https://developer.apple.com/forums/thread/798267
- WWDC26 session 312 "Meet the Now Playing framework" (June 2026): https://developer.apple.com/videos/play/wwdc2026/312/
- Apple, `NSAppleEventsUsageDescription`: https://developer.apple.com/documentation/bundleresources/information-property-list/nsappleeventsusagedescription ; `com.apple.security.automation.apple-events`: https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.automation.apple-events ; `AppleEvents.h` and `CGEvent.h` in the macOS 27.2 SDK (read locally)
- Apple DTS on TCC and launchd agents / CGEvent posting (2021-11, 2023-02): https://developer.apple.com/forums/thread/694948 , https://developer.apple.com/forums/thread/724603
- Responsible-process mechanics, Qt blog (2022-02-04, updated 2024-06-11): https://www.qt.io/blog/the-curious-case-of-the-responsible-process
- Distributed notifications: Apple docs https://developer.apple.com/documentation/foundation/distributednotificationcenter ; nil-name observation privileged since Catalina (2019-10-04): https://mjtsai.com/blog/?p=26782 ; Spotify notification without Automation (2026-10-31): https://github.com/bkuberek/spmeta/pull/9
- App Review Guidelines 2.5.1 / 2.4.5: https://developer.apple.com/app-store/review/guidelines/ ; notarisation: https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution
- Microsoft Learn, `GlobalSystemMediaTransportControlsSessionManager` (updated 2025-11-21): https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessionmanager ; SMTC timeline guidance (2026-08-23): https://learn.microsoft.com/en-us/windows/apps/develop/media-playback/system-media-transport-controls ; desktop WinRT support (2026-07-22): https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/winrt-api-desktop-app-support
- Raymond Chen, GSMTC from a console program (2023-11-08): https://devblogs.microsoft.com/oldnewthing/20231108-00/?p=108980
- GSMTC events stop firing: https://github.com/DubyaDude/WindowsMediaController/issues/6 (2022), https://github.com/ModernFlyouts-Community/ModernFlyouts/issues/29 (2020–2022); late artwork: https://github.com/TymekTM/Pulpit/pull/31 (2026-10-29)
- App integration on Windows: Firefox timeline (bug 1689538): https://bugzilla.mozilla.org/show_bug.cgi?id=1689538 ; Apple Music for Windows media keys (2023-04-25): https://9to5mac.com/2023/04/25/apple-music-windows-media-keys-lyrics-more/ ; Spotify overlay setting: https://docs.musicpresence.app/setup/media-player/
