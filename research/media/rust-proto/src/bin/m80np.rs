//! m80np: run the platform's media source, print every event, and send commands typed on stdin
//! (`toggle`, `play`, `pause`, `next`, `previous`; `quit` or EOF to exit). Titles are redacted to their
//! length unless `--show` is given; `--art <dir>` writes each new artwork as <dir>/<id>.<ext>.
//! `--seconds N` exits after N seconds (for measurements).
use std::io::BufRead;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

use m80_media_proto::{default_source, unix_ms, Command, MediaEvent, NowPlaying};

fn red(s: &Option<String>, show: bool) -> String {
    match s {
        None => "-".into(),
        Some(s) if show => format!("{s:?}"),
        Some(s) => format!("<{} chars>", s.chars().count()),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let show = args.iter().any(|a| a == "--show");
    let art_dir = args
        .iter()
        .position(|a| a == "--art")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let secs = args
        .iter()
        .position(|a| a == "--seconds")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse::<u64>().ok());
    let t0 = Instant::now();
    let Some(mut src) = default_source() else {
        eprintln!("no media source on this platform");
        std::process::exit(1);
    };
    // One blocking channel for source events and typed commands: the demo itself never polls, so its
    // CPU and wake-ups are the source's.
    #[allow(clippy::large_enum_variant)]
    enum Msg {
        Ev(MediaEvent),
        Cmd(Command),
    }
    let (mtx, rx) = mpsc::channel::<Msg>();
    let (tx, srx) = mpsc::channel();
    if let Err(e) = src.start(tx) {
        eprintln!("start failed: {e:?}");
        std::process::exit(1);
    }
    let fwd = mtx.clone();
    std::thread::spawn(move || {
        for ev in srx {
            if fwd.send(Msg::Ev(ev)).is_err() {
                break;
            }
        }
    });
    let ctx = mtx;
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let c = match line.trim() {
                "toggle" => Command::TogglePlayPause,
                "play" => Command::Play,
                "pause" => Command::Pause,
                "next" => Command::Next,
                "previous" | "prev" => Command::Previous,
                "quit" => std::process::exit(0),
                _ => continue,
            };
            if ctx.send(Msg::Cmd(c)).is_err() {
                break;
            }
        }
    });
    let deadline = secs.map(|s| t0 + Duration::from_secs(s));
    loop {
        let wait = deadline
            .map(|d| d.saturating_duration_since(Instant::now()))
            .unwrap_or(Duration::from_secs(86_400));
        if wait.is_zero() {
            return;
        }
        match rx.recv_timeout(wait) {
            Ok(Msg::Cmd(c)) => println!(
                "[{:7.3}] command {c:?} -> {:?}",
                t0.elapsed().as_secs_f64(),
                src.send(c)
            ),
            Ok(Msg::Ev(MediaEvent::Tier(t))) => {
                println!("[{:7.3}] tier {t:?}", t0.elapsed().as_secs_f64())
            }
            Ok(Msg::Ev(MediaEvent::Changed(np))) => {
                let form = NowPlaying::form(np.as_ref());
                match np {
                    None => println!("[{:7.3}] none -> form {form:?}", t0.elapsed().as_secs_f64()),
                    Some(n) => {
                        let pos = n.timeline.map(|t| {
                            format!(
                                "{}/{} ms x{}",
                                t.position_at(unix_ms(SystemTime::now())),
                                t.duration_ms,
                                t.rate
                            )
                        });
                        println!(
                            "[{:7.3}] {:?} app={:?} ({}) title={} artist={} album={} pos={} art={:?} -> form {form:?}",
                            t0.elapsed().as_secs_f64(),
                            n.state,
                            n.app_id,
                            n.source_label().unwrap_or_default(),
                            red(&n.title, show),
                            red(&n.artist, show),
                            red(&n.album, show),
                            pos.unwrap_or_else(|| "-".into()),
                            n.artwork,
                        );
                        if let (Some(dir), Some(a)) = (&art_dir, &n.artwork) {
                            let ext = a
                                .mime
                                .as_deref()
                                .and_then(|m| m.split('/').nth(1))
                                .unwrap_or("bin");
                            let _ = std::fs::write(format!("{dir}/{}.{ext}", a.id), &a.bytes[..]);
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}
