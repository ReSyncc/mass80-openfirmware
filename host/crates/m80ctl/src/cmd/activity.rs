//! `m80ctl activity [--limit N] [--kind KIND]...` — the activity history (`activity.recent`,
//! `docs/contracts/gaps1/README.md` "Row 4"; IPC `host/docs/ipc/activity.md`). Newest first, one line per
//! entry: `<t_ms> <kind> <title> — <detail>`; `--json` prints the result as the service sent it.

use m80_ipc::api::activity::{method, RecentParams, RecentResult};

use super::{err, print_json, Ctx};

/// The `activity` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// What happened recently, newest first.
    Activity {
        /// How many entries (1–200; the service's default is 50).
        #[arg(long)]
        limit: Option<u32>,
        /// Only entries of this kind (repeat for several).
        #[arg(long = "kind", value_name = "KIND")]
        kinds: Vec<String>,
    },
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Activity { limit, kinds } = self;
        let params = RecentParams {
            limit,
            kinds: (!kinds.is_empty()).then_some(kinds),
        };
        let r: RecentResult = ctx
            .client
            .call(method::ACTIVITY_RECENT, &params)
            .await
            .map_err(err)?;
        if ctx.json {
            print_json(&r);
        } else {
            for e in &r.entries {
                let detail = if e.detail.is_empty() {
                    String::new()
                } else {
                    format!(" — {}", e.detail)
                };
                println!("{} {:<16} {}{detail}", e.t_ms, e.kind, e.title);
            }
        }
        Ok(())
    }
}
