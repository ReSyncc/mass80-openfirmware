//! `m80-sim` — run the simulated screen module on a TCP port.
//!
//! ```text
//! m80-sim --listen 127.0.0.1:7880 --root ./simcard --subscribe-ms 500
//! m80d run --endpoint tcp://127.0.0.1:7880
//! ```
//!
//! While running, type commands on stdin (one per line): `status`, `restart`, `reboot` (in place),
//! `offline`, `online`, `subscribe <ms> [key,key]`, `log <msg>`, `faults drop=0.1 corrupt=0.05
//! delay=20 mute=0 storage=0 reject=0`, `stats` (last STATS received), `help`.

use std::path::PathBuf;
use std::time::Duration;

use clap::Parser;
use m80_proto::chan::system::Subscribe;
use m80_sim::{Faults, Sim, SimConfig};
use tokio::io::AsyncBufReadExt;

#[derive(Debug, Parser)]
#[command(
    name = "m80-sim",
    version,
    about = "Simulated MASS80 screen module (device side of M80 Link)"
)]
struct Args {
    /// TCP address to listen on.
    #[arg(long, default_value = "127.0.0.1:7880")]
    listen: String,
    /// Directory backing the simulated SD card (default: a fresh temporary directory).
    #[arg(long)]
    root: Option<PathBuf>,
    /// Send system.SUBSCRIBE with this interval after every HELLO.
    #[arg(long)]
    subscribe_ms: Option<u32>,
    /// Firmware name reported in HELLO.
    #[arg(long, default_value = "m80sim")]
    fw: String,
    /// Maximum frame size the device accepts.
    #[arg(long, default_value_t = 4096)]
    max_frame: u32,
    /// Comma-separated capabilities (default: every registered channel's).
    #[arg(long)]
    caps: Option<String>,
    /// Probability of dropping each outgoing frame.
    #[arg(long, default_value_t = 0.0)]
    drop: f64,
    /// Probability of corrupting each outgoing frame.
    #[arg(long, default_value_t = 0.0)]
    corrupt: f64,
    /// Extra latency per outgoing frame, ms.
    #[arg(long, default_value_t = 0)]
    delay_ms: u64,
    /// REBOOT keeps the TCP connection open (like the emulator's UART bridge).
    #[arg(long)]
    reboot_in_place: bool,
    /// Fault-injection seed.
    #[arg(long, default_value_t = 0x5EED)]
    seed: u64,
    /// Log filter, e.g. `info` or `m80_sim=debug,m80_link=trace`.
    #[arg(long, default_value = "info")]
    log: String,
    /// Do not read commands from stdin.
    #[arg(long)]
    no_stdin: bool,
}

fn parse_faults(base: &Faults, args: &[&str]) -> Result<Faults, String> {
    let mut f = base.clone();
    for a in args {
        let (k, v) = a
            .split_once('=')
            .ok_or_else(|| format!("expected key=value, got {a:?}"))?;
        let num = || v.parse::<f64>().map_err(|e| format!("{k}: {e}"));
        match k {
            "drop" => f.drop_rate = num()?,
            "corrupt" => f.corrupt_rate = num()?,
            "dup" => f.duplicate_rate = num()?,
            "drop_rx" => f.drop_rx_rate = num()?,
            "delay" => f.delay = Duration::from_millis(num()? as u64),
            "mute" => f.mute = num()? != 0.0,
            "storage" => f.corrupt_storage = num()? != 0.0,
            "reject" => f.reject_chunk_rate = num()?,
            _ => return Err(format!("unknown fault {k:?}")),
        }
    }
    Ok(f)
}

async fn command(sim: &Sim, line: &str) -> String {
    let parts: Vec<&str> = line.split_whitespace().collect();
    match parts.as_slice() {
        [] => String::new(),
        ["help"] => "commands: status | restart | reboot | offline | online | subscribe <ms> [keys] | log <msg> | faults k=v... | stats".into(),
        ["status"] => sim.with(|s| {
            format!(
                "connected={} boot={} uptime_ms={} hellos={} time_sets={} stats={} plugins={} faults={:?}",
                sim.is_connected(),
                s.boot_count,
                s.uptime_ms(),
                s.hellos.len(),
                s.time_sets.len(),
                s.stats_total,
                s.plugins.list().len(),
                sim.faults()
            )
        }),
        ["stats"] => sim.with(|s| format!("{:?}", s.stats.last())),
        ["restart"] => {
            sim.restart();
            "restarted (connection dropped)".into()
        }
        ["reboot"] => {
            sim.reboot_in_place();
            "rebooted in place".into()
        }
        ["offline"] => {
            sim.set_online(false);
            "offline".into()
        }
        ["online"] => {
            sim.set_online(true);
            "online".into()
        }
        ["subscribe", ms, rest @ ..] => {
            let Ok(ms) = ms.parse::<u32>() else { return "bad interval".into() };
            let keys = rest
                .first()
                .map(|k| k.split(',').map(String::from).collect::<Vec<_>>());
            match sim.subscribe(ms, keys).await {
                Ok(()) => "subscribed".into(),
                Err(e) => format!("error: {e}"),
            }
        }
        ["log", ..] => {
            let msg = line.trim_start_matches("log").trim();
            match sim.log(3, "sim", msg).await {
                Ok(()) => "sent".into(),
                Err(e) => format!("error: {e}"),
            }
        }
        ["faults", rest @ ..] => match parse_faults(&sim.faults(), rest) {
            Ok(f) => {
                sim.set_faults(f.clone());
                format!("{f:?}")
            }
            Err(e) => e,
        },
        _ => format!("unknown command {line:?} (try help)"),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    let args = Args::parse();
    let filter: tracing_subscriber::filter::Targets = args
        .log
        .parse()
        .unwrap_or_else(|_| "info".parse().expect("valid default filter"));
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(filter)
        .init();

    let (root, _tmp) = match &args.root {
        Some(r) => (r.clone(), None),
        None => {
            let t = tempfile::Builder::new().prefix("m80-sim-").tempdir()?;
            (t.path().to_path_buf(), Some(t))
        }
    };
    let mut cfg = SimConfig::new(&root);
    cfg.fw = args.fw.clone();
    cfg.max_frame = args.max_frame;
    if let Some(caps) = &args.caps {
        cfg.caps = caps
            .split(',')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
    }
    cfg.subscribe = args.subscribe_ms.map(|ms| Subscribe {
        interval_ms: ms,
        keys: None,
    });
    cfg.reboot_drops_connection = !args.reboot_in_place;
    cfg.seed = args.seed;
    let sim = Sim::new(cfg)?;
    sim.set_faults(Faults {
        drop_rate: args.drop,
        corrupt_rate: args.corrupt,
        delay: Duration::from_millis(args.delay_ms),
        ..Faults::default()
    });

    let listener = tokio::net::TcpListener::bind(&args.listen).await?;
    eprintln!(
        "m80-sim listening on tcp://{} (sd root {})",
        listener.local_addr()?,
        root.display()
    );
    let server = {
        let sim = sim.clone();
        tokio::spawn(async move { sim.serve_tcp(listener).await })
    };

    let stdin_task = async {
        if args.no_stdin {
            return std::future::pending::<()>().await;
        }
        let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let out = command(&sim, line.trim()).await;
            if !out.is_empty() {
                println!("{out}");
            }
        }
        // stdin closed (e.g. started in the background): keep serving.
        std::future::pending::<()>().await
    };

    tokio::select! {
        r = server => match r {
            Ok(Err(e)) => return Err(e),
            Err(e) => return Err(std::io::Error::other(e)),
            Ok(Ok(())) => {}
        },
        _ = stdin_task => {}
        _ = tokio::signal::ctrl_c() => eprintln!("m80-sim: shutting down"),
    }
    Ok(())
}
