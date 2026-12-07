//! `m80ctl status` (core).

use m80_ipc::api;

use super::{err, print_json, Ctx};

/// Status subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Service, link and device status.
    Status,
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let s = ctx.client.status().await.map_err(err)?;
        if ctx.json {
            print_json(&s)
        } else {
            print_status(&s)
        }
        Ok(())
    }
}

fn print_status(s: &api::Status) {
    let l = &s.link;
    println!(
        "service   m80d {} (pid {}, up {} s)",
        s.service.version,
        s.service.pid,
        s.service.uptime_ms / 1000
    );
    println!("ipc       {}", s.service.ipc_path);
    if let Some(t) = s.service.last_time_sync_ms {
        println!("clock     set on the device at {t} (Unix ms)");
    }
    println!("endpoint  {}", l.endpoint);
    print!("link      {}", l.state);
    if let Some(a) = l.attempt {
        print!(" (attempt {a})");
    }
    if let Some(r) = l.retry_in_ms {
        print!(", retry in {r} ms");
    }
    if let Some(e) = &l.last_error {
        print!(", last error: {e}");
    }
    println!(" [generation {}]", l.generation);
    if let Some(d) = &l.device {
        println!(
            "device    {} {} id {} caps {:?} max_frame {}{}",
            d.fw,
            d.fw_ver,
            d.device_id,
            d.caps,
            d.max_frame,
            d.boot_id
                .map(|b| format!(" boot {b:#x}"))
                .unwrap_or_default()
        );
        if let Some(page) = &d.page {
            println!("showing   {page}");
        }
        if let Some(st) = &d.status {
            println!(
                "          uptime {} s, brightness {}, sd {}/{} MiB free",
                st.uptime_ms / 1000,
                st.brightness,
                st.sd_free >> 20,
                st.sd_total >> 20
            );
            if let Some(p) = &st.panel {
                let byte = |v: Option<u64>| v.map_or_else(|| "-".to_string(), |v| format!("{v:#04x}"));
                println!(
                    "          panel early {}, late {}, seen {}, armed {}{}",
                    byte(p.early),
                    byte(p.late),
                    byte(p.seen),
                    if p.armed { "yes" } else { "no" },
                    st.pogo.map(|v| format!(", pogo {v:#04x}")).unwrap_or_default()
                );
            }
            for (k, v) in &st.extra {
                println!("          {k} {v}");
            }
        }
    }
    println!(
        "stats     {} every {} ms{}",
        if s.stats_stream.active {
            "streaming"
        } else {
            "idle"
        },
        s.stats_stream.interval_ms,
        s.stats_stream
            .keys
            .as_ref()
            .map(|k| format!(" keys {k:?}"))
            .unwrap_or_default()
    );
    if let Some(st) = &s.last_stats {
        println!(
            "last      {}",
            serde_json::to_string(st).unwrap_or_default()
        );
    }
}
