//! `m80ctl watch [--stats] [--link] [--log] [--transfers] [--topic NAME]...` (core).

use m80_ipc::api::Topic;

use super::{err, Ctx};

/// Notification subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Print notifications until interrupted (default: link + stats).
    Watch {
        /// Stats pushed to the device.
        #[arg(long)]
        stats: bool,
        /// Link state changes.
        #[arg(long)]
        link: bool,
        /// Device log lines.
        #[arg(long)]
        log: bool,
        /// File transfer progress.
        #[arg(long)]
        transfers: bool,
        /// Any other registered topic by name (repeatable), e.g. one added by a feature.
        #[arg(long = "topic", value_name = "TOPIC")]
        topics: Vec<String>,
    },
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Watch {
            stats,
            link,
            log,
            transfers,
            topics: named,
        } = self;
        let mut topics = vec![];
        for (on, t) in [
            (stats, Topic::Stats),
            (link, Topic::Link),
            (log, Topic::Log),
            (transfers, Topic::Transfers),
        ] {
            if on {
                topics.push(t);
            }
        }
        for n in named {
            topics.push(Topic::named(&n).ok_or_else(|| format!("unknown topic {n:?}"))?);
        }
        if topics.is_empty() {
            topics = vec![Topic::Link, Topic::Stats];
        }
        let c = &mut ctx.client;
        let mut notes = c.take_notifications().ok_or("notifications unavailable")?;
        c.subscribe(&topics).await.map_err(err)?;
        loop {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => break,
                n = notes.recv() => match n {
                    Some(n) => println!("{} {}", n.method, n.params),
                    None => return Err("connection closed by m80d".into()),
                }
            }
        }
        Ok(())
    }
}
