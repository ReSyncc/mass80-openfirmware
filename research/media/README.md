# Now-playing feasibility prototypes

Findings, matrix and recommendation: [`docs/research/media-now-playing.md`](../../docs/research/media-now-playing.md).
Everything builds into `research/media/build/` (git-ignored); delete it when done. No global installs: system
`clang`/`swiftc`, `cargo` with crates already in the local cache, the repo `.venv` Python.

| path | what |
|---|---|
| `mediaremote/mr_probe.m`, `run.sh` | One probe of every MediaRemote read API + `MRMediaRemoteSendCommand`, built as a CLI (an ordinary process) and as a dylib run inside `/usr/bin/perl` (`./run.sh build`, `./run.sh cli info`, `./run.sh perl info`, `./run.sh perl watch 30`, `./run.sh cli cmd toggle`). Values redacted unless `MRPROBE_SHOW=1`. |
| `mediaremote/now_playing.jxa.js`, `now_playing_loop.jxa.js` | The same read through `MRNowPlayingRequest` inside `/usr/bin/osascript` (one-shot / polling loop). |
| `mediaremote/np_helper.m` | The production-shaped read helper: hosted by perl, event-driven, one JSON line per change, artwork once per id, exits with its parent. |
| `testplayer/` | A silent native "media app" (MPNowPlayingInfoCenter + MPRemoteCommandCenter) that logs every command it receives: a session to observe without touching the user's media. `./build.sh`. |
| `browser/page.html`, `webplayer.swift` | A Media Session web page (silent audio, metadata, artwork, position, action handlers); `webplayer` hosts it in WKWebView (WebKit, Safari's engine) without launching Safari. Chrome was run as a throwaway instance (temporary profile, `--use-mock-keychain`) on the same page. |
| `applescript/tcc_probe.m` | Automation / Accessibility / PostEvent consent state, read **without** prompting. |
| `applescript/dnc_observe.m` | Distributed-notification observer for the per-app broadcasts (Music, Spotify). |
| `applescript/mediakey.m` | Synthesized media keys (transport fallback; needs PostEvent consent; refuses without it). |
| `tools/cost.c`, `tools/measure.sh` | CPU time and wake-ups per process over a window (`proc_pid_rusage`), and the measurement runs. |
| `rust-proto/` | The recommended `media` source seam in Rust: model + widget forms + position math (`lib.rs`), macOS source = perl helper supervisor + presence + direct commands (`macos.rs`, FFI in `macos_sys.rs`), Windows GSMTC source (`windows.rs`, compile-checked only), demo CLI `m80np`. `cargo test`, `cargo run --release --bin m80np`. |

Windows compile check without an installed Windows std (uses the toolchain's `rust-src`):
`RUSTC_BOOTSTRAP=1 cargo clippy --release --offline --target x86_64-pc-windows-msvc -Zbuild-std=std,panic_abort --all-targets -- -D warnings`
