//! `m80ctl service stop | problems [--watch]` — the service's own process (`service.stop`, the
//! topic `problems`; `docs/contracts/lifecycle/ipc.md` §1, which replaces gaps1 row 2's
//! `m80ctl service login-item`; IPC `host/docs/ipc/service.md`).

use std::io::Write;

use m80_ipc::api::service::{method, notify, Problem, ProblemsNotification, Severity};
use m80_ipc::api::Topic;
use serde_json::json;

use super::{err, print_json, Ctx};

/// The `service` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// The service's own process.
    Service {
        #[command(subcommand)]
        cmd: ServiceCmd,
    },
}

/// `m80ctl service` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum ServiceCmd {
    /// Stop the service (it answers first, then stops as on SIGTERM; launchd does not restart it).
    Stop,
    /// The service's problems, one per line (severity, id, title, detail).
    Problems {
        /// Subscribe to `problems` and print each list.
        #[arg(long)]
        watch: bool,
    },
}

fn severity(s: Severity) -> &'static str {
    match s {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "info",
    }
}

/// The problem list for people: one line per problem (severity, id, title, detail), or a line
/// saying there is none.
pub fn problems_text(ps: &[Problem]) -> String {
    if ps.is_empty() {
        return "no problems\n".into();
    }
    let mut s = String::new();
    for p in ps {
        s.push_str(&format!("{:<7} {:<22} {}", severity(p.severity), p.id, p.title));
        if !p.detail.is_empty() {
            s.push_str(&format!(" — {}", p.detail));
        }
        s.push('\n');
    }
    s
}

fn print_text(s: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(s.as_bytes());
    let _ = out.flush();
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Service { cmd } = self;
        match cmd {
            ServiceCmd::Stop => {
                let r = ctx
                    .client
                    .call_raw(method::SERVICE_STOP, json!({}))
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    println!("the service is stopping");
                }
            }
            ServiceCmd::Problems { watch: false } => {
                let st = ctx.client.status().await.map_err(err)?;
                if ctx.json {
                    print_json(&st.problems);
                } else {
                    print_text(&problems_text(&st.problems));
                }
            }
            ServiceCmd::Problems { watch: true } => {
                let c = &mut ctx.client;
                let mut notes = c.take_notifications().ok_or("notifications unavailable")?;
                c.subscribe(&[Topic::from_static("problems")])
                    .await
                    .map_err(err)?;
                loop {
                    tokio::select! {
                        _ = tokio::signal::ctrl_c() => break,
                        n = notes.recv() => match n {
                            Some(n) if n.method == notify::PROBLEMS => {
                                let list: ProblemsNotification = serde_json::from_value(n.params)
                                    .map_err(|e| format!("bad problems notification: {e}"))?;
                                if ctx.json {
                                    println!("{}", serde_json::to_string(&list.problems).unwrap_or_default());
                                } else {
                                    print_text(&problems_text(&list.problems));
                                    println!("--");
                                }
                            }
                            Some(_) => {}
                            None => return Err("connection closed by m80d".into()),
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    //! Against an in-process m80d serving IPC on a temporary socket (linked to nothing): every
    //! location the service uses is in a temp dir.
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Duration;

    use m80_ipc::local::Listener;
    use m80_ipc::Client;
    use m80d::config::Config;
    use m80d::features::activity::ActivityDataDir;
    use m80d::features::lifecycle::{problems, stop_requested};
    use m80d::features::imaging::ImagingStoreDir;
    use m80d::features::theme::ThemeStoreDir;
    use m80d::stats::SyntheticSource;
    use m80d::{Extensions, Service, ServiceOptions, StaticLister};
    use tokio_util::sync::CancellationToken;

    use super::*;

    fn problem(id: &str, severity: Severity, title: &str, detail: &str) -> Problem {
        Problem {
            id: id.into(),
            severity,
            title: title.into(),
            detail: detail.into(),
            since_ms: 1,
            feature: id.split('.').next().unwrap().into(),
            action: None,
        }
    }

    #[test]
    fn text_has_one_line_per_problem() {
        assert_eq!(problems_text(&[]), "no problems\n");
        let t = problems_text(&[
            problem("link.port_busy", Severity::Error, "Busy", "/dev/cu.x is open"),
            problem("stats.disabled", Severity::Info, "Stats are off", ""),
        ]);
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("error   link.port_busy"), "{t}");
        assert!(lines[0].ends_with("Busy — /dev/cu.x is open"), "{t}");
        assert!(lines[1].starts_with("info    stats.disabled"), "{t}");
        assert!(lines[1].ends_with("Stats are off"), "{t}");
    }

    async fn serve(dir: &Path) -> (Service, String, CancellationToken) {
        let unused = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = unused.local_addr().unwrap().port();
        drop(unused);
        let mut config = Config::default();
        // nothing listens there: the link waits (no serial port is ever opened)
        config.link.endpoint = format!("tcp://127.0.0.1:{port}");
        config.plugins.store_dir = dir.join("plugins").display().to_string();
        let endpoint = config.endpoint().unwrap();
        let mut extensions = Extensions::default();
        extensions.insert(ThemeStoreDir(dir.join("themes")));
        extensions.insert(ImagingStoreDir(dir.join("wallpapers")));
        extensions.insert(ActivityDataDir(dir.to_path_buf()));
        let socket = dir.join("m80d.sock").display().to_string();
        let service = Service::start(ServiceOptions {
            connector: m80_link::connector_for(&endpoint, &config.usb_filter(), 115_200).unwrap(),
            config,
            config_path: dir.join("config/config.toml"),
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(vec![])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: socket.clone(),
            extensions,
        });
        let listener = Listener::bind(&socket).await.unwrap();
        let stop = CancellationToken::new();
        tokio::spawn(m80d::ipc::serve(listener, service.handle(), stop.clone()));
        (service, socket, stop)
    }

    #[tokio::test]
    async fn stop_and_problems_against_a_service() {
        let dir = tempfile::tempdir().unwrap();
        let (service, socket, ipc) = serve(dir.path()).await;
        let h = service.handle();
        let requested = stop_requested(&h);

        // problems: the list of status (none set in a test service but its own, none here)
        let mut ctx = Ctx {
            client: Client::connect(&socket).await.unwrap(),
            json: true,
        };
        Cmd::Service {
            cmd: ServiceCmd::Problems { watch: false },
        }
        .run(&mut ctx)
        .await
        .unwrap();
        assert!(problems(&h).list().is_empty());

        // --watch: the list at once on subscribe, then after a change (stopped by closing the service)
        // an id of a test area (no allocated id: their features may claim them)
        let sink = problems(&h)
            .register("m80ctl_test", &["m80ctl_test.example"])
            .unwrap();
        let watch = tokio::spawn({
            let socket = socket.clone();
            async move {
                let mut ctx = Ctx {
                    client: Client::connect(&socket).await.unwrap(),
                    json: false,
                };
                Cmd::Service {
                    cmd: ServiceCmd::Problems { watch: true },
                }
                .run(&mut ctx)
                .await
            }
        });
        tokio::time::sleep(Duration::from_millis(200)).await;
        sink.set(m80d::features::lifecycle::NewProblem {
            id: "m80ctl_test.example",
            severity: Severity::Warning,
            title: "An example".into(),
            detail: String::new(),
            action: None,
        });

        // stop: `{}` and the service's stop token
        assert!(!requested.is_cancelled());
        let mut ctx = Ctx {
            client: Client::connect(&socket).await.unwrap(),
            json: true,
        };
        Cmd::Service {
            cmd: ServiceCmd::Stop,
        }
        .run(&mut ctx)
        .await
        .unwrap();
        tokio::time::timeout(Duration::from_secs(10), requested.cancelled())
            .await
            .expect("service.stop cancels the stop token");

        // what main.rs does on it: the IPC server closes, so the watcher sees the end
        ipc.cancel();
        let r = tokio::time::timeout(Duration::from_secs(10), watch)
            .await
            .expect("watch ends when the connection closes")
            .unwrap();
        assert_eq!(r, Err("connection closed by m80d".to_string()));
        service.shutdown().await;
    }
}
