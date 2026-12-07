//! `m80ctl stats layout [--shown cpu,gpu,mem,net] [--interval-ms 2000]` — which stats the keyboard
//! shows, their order and cadence (`docs/contracts/gaps1/README.md` "Rows 10 and 11"; IPC
//! `host/docs/ipc/stats.md`). Without an option it shows the layout (`stats.layout.get`); with one
//! or both it changes it (`stats.layout.set`, all or nothing) and shows the layout after the change.
//! The ids and the cadence are checked by the service, which names the offending option.

use m80_ipc::api::stats::{method, StatsLayout};
use serde_json::{json, Map, Value};

use super::{err, print_json, Ctx};

/// The `stats` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// The stats the keyboard shows.
    Stats {
        #[command(subcommand)]
        cmd: StatsCmd,
    },
}

/// `m80ctl stats` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum StatsCmd {
    /// Show the layout (no option), or change it.
    Layout {
        /// The stats shown, in screen order (1 to 4 of cpu, gpu, mem, net, cpu_temp, gpu_mem,
        /// gpu_temp; comma-separated).
        #[arg(long, value_delimiter = ',')]
        shown: Option<Vec<String>>,
        /// The cadence: 1000, 2000 or 5000 ms.
        #[arg(long)]
        interval_ms: Option<u64>,
    },
}

/// The method and params for the given options: `stats.layout.get` without any, else
/// `stats.layout.set` with the ones given.
fn request(shown: Option<Vec<String>>, interval_ms: Option<u64>) -> (&'static str, Value) {
    let mut params = Map::new();
    if let Some(s) = shown {
        params.insert("shown".into(), json!(s));
    }
    if let Some(i) = interval_ms {
        params.insert("interval_ms".into(), json!(i));
    }
    if params.is_empty() {
        (method::STATS_LAYOUT_GET, json!({}))
    } else {
        (method::STATS_LAYOUT_SET, Value::Object(params))
    }
}

/// The layout for people: one line per position, then the cadence.
fn describe(l: &StatsLayout) -> String {
    let mut out = String::new();
    for (i, s) in l.shown.iter().enumerate() {
        out.push_str(&format!("{}. {s}\n", i + 1));
    }
    out.push_str(&format!("every {} ms", l.interval_ms));
    out
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Stats {
            cmd: StatsCmd::Layout { shown, interval_ms },
        } = self;
        let (m, p) = request(shown, interval_ms);
        let layout: StatsLayout = ctx.client.call(m, &p).await.map_err(err)?;
        if ctx.json {
            print_json(&layout);
        } else {
            println!("{}", describe(&layout));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use m80_ipc::api::stats::StatId;

    #[derive(Debug, clap::Parser)]
    struct Cli {
        #[command(subcommand)]
        cmd: StatsCmd,
    }

    fn parse(args: &[&str]) -> (&'static str, Value) {
        let mut all = vec!["x"];
        all.extend_from_slice(args);
        let StatsCmd::Layout { shown, interval_ms } = Cli::try_parse_from(all).unwrap().cmd;
        request(shown, interval_ms)
    }

    #[test]
    fn options_become_get_or_set_with_the_members_given() {
        assert_eq!(parse(&["layout"]), ("stats.layout.get", json!({})));
        assert_eq!(
            parse(&["layout", "--shown", "mem,cpu,net,gpu_temp", "--interval-ms", "2000"]),
            (
                "stats.layout.set",
                json!({"shown": ["mem", "cpu", "net", "gpu_temp"], "interval_ms": 2000})
            )
        );
        assert_eq!(
            parse(&["layout", "--interval-ms", "5000"]),
            ("stats.layout.set", json!({"interval_ms": 5000}))
        );
        // the service checks the ids (and names `shown` in its refusal)
        assert_eq!(
            parse(&["layout", "--shown", "fan"]),
            ("stats.layout.set", json!({"shown": ["fan"]}))
        );
        assert!(Cli::try_parse_from(["x", "layout", "--interval-ms", "fast"]).is_err());
    }

    #[test]
    fn the_layout_is_shown_by_position() {
        let l = StatsLayout {
            shown: vec![StatId::Mem, StatId::GpuTemp],
            interval_ms: 2000,
        };
        assert_eq!(describe(&l), "1. mem\n2. gpu_temp\nevery 2000 ms");
    }
}
