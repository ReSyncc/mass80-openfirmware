//! `m80d` command line (`docs/contracts/lifecycle/ipc.md` §2).
//!
//! ```text
//! m80d [run] [--endpoint tcp://127.0.0.1:7880] [--socket PATH] [--config PATH] [--log LEVEL]
//!            [--lock-file PATH] [--log-file PATH|default] [--started-by login-item|app|other]
//! m80d login-item [status|on|off|repair] [--json]
//! m80d start [--json]
//! m80d stop [--json] [--timeout-ms N]
//! m80d diagnose [--json] [--log-lines N]
//! m80d install [--dry-run] [-- extra run args]
//! m80d uninstall [--dry-run]
//! m80d print-config
//! ```
//!
//! `m80d run` exits 0 (stopped: SIGTERM, Ctrl-C, `service.stop`), 1 (failed), 2 (usage),
//! 3 (already running), 4 (config invalid), 5 (socket) or 101 (panic), and writes the exit record
//! `m80d.exit.json` next to its lock file before each of them (README "How m80d ends"). The control
//! subcommands (`login-item`, `start`, `stop`, `diagnose`) exit 0 or 1; with `--json` they print
//! exactly one JSON object. They work without a valid config and never write the exit record.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum};
use m80_ipc::api::service::{ExitReason, StartedBy};
use m80_ipc::local::Listener;
use m80d::config::{Config, ConfigError};
use m80d::features::lifecycle::control::{self, CmdError, ErrorKind};
use m80d::features::lifecycle::exit::{self, RunEnd};
use m80d::features::lifecycle::log_file::LogFile;
use m80d::features::lifecycle::{
    self as lifecycle, sys, LifecycleEnv, LogFileError, LoginOp, RunInfo,
};
use m80d::stats::{StatsSource, SyntheticSource, SysinfoSource};
use m80d::{install, instance, ipc, SerialLister, Service, ServiceOptions};
use tokio_util::sync::CancellationToken;

/// How long after `service.stop` the service waits before it stops (its answer is written first).
const STOP_DELAY: Duration = Duration::from_millis(100);

#[derive(Debug, Parser)]
#[command(
    name = "m80d",
    version,
    about = "MASS80 screen-module background service"
)]
struct Cli {
    /// Config file (default: platform config dir, or $M80D_CONFIG).
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    /// Log filter, overrides config `log.level` and $M80D_LOG (e.g. `debug,m80_link=trace`).
    #[arg(long, global = true)]
    log: Option<String>,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Run the service in the foreground (default).
    Run(RunArgs),
    /// Start at login: show, turn on, turn off or repair the login item (never starts or stops
    /// the service).
    LoginItem {
        #[arg(value_enum, default_value = "status")]
        op: LoginOpArg,
        /// Print one JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Start the service in the background (launchd on macOS) unless it already runs.
    Start {
        /// Print one JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Stop the running service (service.stop, else launchd or a signal).
    Stop {
        /// Print one JSON object.
        #[arg(long)]
        json: bool,
        /// How long the service may take to stop before launchd or a signal stops it (100-60000).
        #[arg(long, default_value_t = control::STOP_TIMEOUT_DEFAULT_MS)]
        timeout_ms: u64,
    },
    /// What is known about the service: running, last exit, config, log, login item.
    Diagnose {
        /// Print one JSON object.
        #[arg(long)]
        json: bool,
        /// Last lines of the log to show (0-500).
        #[arg(long, default_value_t = control::LOG_LINES_DEFAULT)]
        log_lines: usize,
    },
    /// Start m80d at login for the current user (macOS: launchd agent) and start it now.
    Install {
        /// Print what would be done without changing anything.
        #[arg(long)]
        dry_run: bool,
        /// Extra arguments passed to `m80d run` by the login item.
        #[arg(last = true)]
        run_args: Vec<String>,
    },
    /// Remove the login item.
    Uninstall {
        /// Print what would be done without changing anything.
        #[arg(long)]
        dry_run: bool,
    },
    /// Print the effective configuration as TOML.
    PrintConfig,
}

/// `m80d login-item <op>`.
#[derive(Debug, Clone, Copy, ValueEnum)]
enum LoginOpArg {
    Status,
    On,
    Off,
    Repair,
}

impl From<LoginOpArg> for LoginOp {
    fn from(o: LoginOpArg) -> LoginOp {
        match o {
            LoginOpArg::Status => LoginOp::Status,
            LoginOpArg::On => LoginOp::On,
            LoginOpArg::Off => LoginOp::Off,
            LoginOpArg::Repair => LoginOp::Repair,
        }
    }
}

/// `m80d run --started-by`.
#[derive(Debug, Clone, Copy, Default, ValueEnum)]
enum StartedByArg {
    LoginItem,
    App,
    #[default]
    Other,
}

impl From<StartedByArg> for StartedBy {
    fn from(s: StartedByArg) -> StartedBy {
        match s {
            StartedByArg::LoginItem => StartedBy::LoginItem,
            StartedByArg::App => StartedBy::App,
            StartedByArg::Other => StartedBy::Other,
        }
    }
}

#[derive(Debug, Default, clap::Args)]
struct RunArgs {
    /// Device endpoint, overrides config `link.endpoint`.
    #[arg(long)]
    endpoint: Option<String>,
    /// IPC socket / pipe path, overrides config `ipc.path`.
    #[arg(long)]
    socket: Option<String>,
    /// Push synthetic stats instead of real ones (UI development).
    #[arg(long)]
    fake_stats: bool,
    /// Lock file (default: <data dir>/m80d.lock); the exit record goes next to it.
    #[arg(long)]
    lock_file: Option<PathBuf>,
    /// Write the log to this file instead of standard error (`default`: ~/Library/Logs/m80d.log,
    /// %LOCALAPPDATA%\m80\m80d.log, $XDG_STATE_HOME/m80d.log).
    #[arg(long, value_name = "PATH|default")]
    log_file: Option<String>,
    /// Who started this run (reported as `status.service.started_by`).
    #[arg(long, value_enum, default_value = "other")]
    started_by: StartedByArg,
}

/// Where `m80d: <message>` lines go: the log file, else standard error.
#[derive(Debug, Clone)]
struct Sink(Option<LogFile>);

impl Sink {
    fn line(&self, line: &str) {
        match &self.0 {
            Some(f) => f.write_line(line),
            None => eprintln!("{line}"),
        }
    }
}

fn init_logging(filter: &str, file: Option<LogFile>) {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    let targets: tracing_subscriber::filter::Targets = filter
        .parse()
        .unwrap_or_else(|_| "info".parse().expect("valid default filter"));
    match file {
        Some(f) => tracing_subscriber::registry()
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(f)
                    .with_ansi(false),
            )
            .with(targets)
            .init(),
        None => tracing_subscriber::registry()
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(std::io::stderr)
                    .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr())),
            )
            .with(targets)
            .init(),
    }
}

/// Waits for SIGTERM or Ctrl-C; the record's message for it.
async fn shutdown_signal() -> String {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => "stopped by SIGINT (Ctrl-C)".into(),
                    _ = term.recv() => "stopped by SIGTERM".into(),
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
                "stopped by SIGINT (Ctrl-C)".into()
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
        "stopped by Ctrl-C".into()
    }
}

fn config_end(f: m80d::config::ConfigFailure) -> RunEnd {
    RunEnd {
        reason: ExitReason::ConfigInvalid,
        message: f.message,
        file: Some(f.file),
        line: f.line,
        holder_pid: None,
    }
}

/// The service, from the validated config to its stop: how it ended.
async fn run(
    mut cfg: Config,
    config_path: PathBuf,
    args: RunArgs,
    lock_path: PathBuf,
    mut extensions: m80d::Extensions,
) -> RunEnd {
    if let Some(e) = args.endpoint {
        cfg.link.endpoint = e;
    }
    if let Some(s) = args.socket {
        cfg.ipc.path = s;
    }
    // the file itself was valid (`load_located`): a failure now is the command line's
    if let Err(e) = cfg.validate() {
        let msg = match e {
            ConfigError::Invalid(m) => m,
            other => other.to_string(),
        };
        return RunEnd {
            reason: ExitReason::ConfigInvalid,
            message: format!("invalid --endpoint or --socket: {msg}"),
            file: Some(config_path.display().to_string()),
            line: None,
            holder_pid: None,
        };
    }
    let _lock = match instance::acquire(&lock_path) {
        Ok(l) => l,
        Err(e @ instance::LockError::AlreadyRunning { pid, .. }) => {
            return RunEnd {
                holder_pid: pid,
                ..RunEnd::new(ExitReason::AlreadyRunning, e.to_string())
            }
        }
        Err(e) => return RunEnd::new(ExitReason::Failed, e.to_string()),
    };
    // Session identity (PROTOCOL.md v1 clarifications): a stable per-install host_id, generated
    // once and saved in the config file.
    match cfg.ensure_host_id(&config_path) {
        Ok(Some(id)) => {
            tracing::info!(host_id = %id, config = %config_path.display(), "generated host id")
        }
        Ok(None) => {}
        Err(e) => tracing::warn!(error = %e, "no host id: HELLO is sent without one"),
    }

    let endpoint = match cfg.endpoint() {
        Ok(e) => e,
        Err(e) => return config_end(Config::locate(e, &config_path.display().to_string(), None)),
    };
    let (connector, choice) = match m80d::features::devices::connector(&cfg, &endpoint) {
        Ok(c) => c,
        Err(e) => return RunEnd::new(ExitReason::Failed, e.to_string()),
    };
    extensions.insert(choice);
    let ipc_path = cfg.ipc_path();
    let listener = match Listener::bind(&ipc_path).await {
        Ok(l) => l,
        Err(e) => {
            return RunEnd::new(
                ExitReason::Socket,
                format!("cannot listen on {ipc_path}: {e}"),
            )
        }
    };
    let stats: Box<dyn StatsSource> = if args.fake_stats {
        Box::new(SyntheticSource::default())
    } else {
        Box::new(SysinfoSource::new(cfg.stats.temperatures))
    };
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        endpoint = %connector.describe(),
        ipc = %ipc_path,
        config = %config_path.display(),
        host_id = %cfg.link.host_id,
        "m80d starting"
    );
    extensions.insert(m80d::features::sound::platform_source());
    extensions.insert(m80d::features::fw::FwEnv::real());
    let service = Service::start(ServiceOptions {
        devices: Arc::new(SerialLister(cfg.usb_filter())),
        connector,
        stats,
        plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
        ipc_path,
        config_path,
        config: cfg,
        extensions,
    });
    let stop = lifecycle::stop_requested(&service.handle());
    let shutdown = CancellationToken::new();
    let ipc_task = tokio::spawn(ipc::serve(listener, service.handle(), shutdown.clone()));
    let why = tokio::select! {
        why = shutdown_signal() => why,
        _ = stop.cancelled() => {
            // the answer to `service.stop` is written first
            tokio::time::sleep(STOP_DELAY).await;
            "stopped on request (service.stop)".to_string()
        }
    };
    tracing::info!(reason = %why, "shutting down");
    shutdown.cancel();
    let _ = ipc_task.await;
    service.shutdown().await;
    tracing::info!("stopped");
    RunEnd::new(ExitReason::Stopped, why)
}

/// `m80d run`: the log file, the config, the runtime, the service; the exit record before every
/// exit (README "How m80d ends").
fn run_main(
    config: Option<PathBuf>,
    log: Option<String>,
    args: RunArgs,
    started_ms: u64,
) -> ExitCode {
    let lock_path = args
        .lock_file
        .clone()
        .unwrap_or_else(instance::default_path);
    let record_path = exit::record_path(&lock_path);
    exit::install_panic_hook(record_path.clone(), started_ms);

    // L1: the log file is opened before the config is loaded, so a config error is in it
    let (file, log_error) = match args.log_file.as_deref() {
        None => (None, None),
        Some(p) => {
            let path = if p == "default" {
                m80_ipc::paths::log_file()
            } else {
                PathBuf::from(p)
            };
            match LogFile::open(&path) {
                Ok(f) => (Some(f), None),
                Err(e) => (
                    None,
                    Some(LogFileError {
                        path: path.display().to_string(),
                        error: e.to_string(),
                    }),
                ),
            }
        }
    };
    if args.log_file.is_some() {
        sys::detach_console();
    }
    let sink = Sink(file.clone());
    let finish = |end: RunEnd| -> ExitCode {
        if end.reason != ExitReason::Stopped {
            sink.line(&format!("m80d: {}", end.message));
        }
        exit::write_or_warn(&record_path, &end.record(started_ms));
        ExitCode::from(u8::try_from(end.code()).unwrap_or(1))
    };

    let config_path = config.unwrap_or_else(Config::default_path);
    let cfg = match Config::load_located(&config_path) {
        Ok(c) => c,
        Err(f) => return finish(config_end(f)),
    };
    let filter = log
        .or_else(|| std::env::var("M80D_LOG").ok())
        .unwrap_or_else(|| cfg.log.level.clone());
    init_logging(&filter, file.clone());
    if let Some(e) = &log_error {
        tracing::warn!(path = %e.path, error = %e.error, "cannot open the log file; logging to standard error");
    }
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => return finish(RunEnd::new(ExitReason::Failed, format!("runtime: {e}"))),
    };
    let exe = std::env::current_exe()
        .ok()
        .map(|p| p.canonicalize().unwrap_or(p).display().to_string());
    let mut extensions = m80d::Extensions::default();
    extensions.insert(RunInfo {
        started_by: args.started_by.into(),
        log_path: file
            .as_ref()
            .map(|f| f.path().display().to_string())
            .or_else(sys::stderr_file),
        exe,
    });
    if let Some(e) = log_error {
        extensions.insert(e);
    }
    let end = rt.block_on(run(cfg, config_path, args, lock_path, extensions));
    finish(end)
}

/// Prints a control subcommand's result: one JSON object, or the text for people.
fn emit<T: serde::Serialize>(
    json: bool,
    r: Result<T, CmdError>,
    text: impl FnOnce(&T) -> String,
) -> ExitCode {
    match r {
        Ok(v) => {
            if json {
                println!("{}", serde_json::to_string(&v).unwrap_or_default());
            } else {
                print!("{}", text(&v));
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            if json {
                println!("{}", e.to_json());
            } else {
                eprintln!("m80d: {e}");
            }
            ExitCode::FAILURE
        }
    }
}

/// `login-item`, `start`, `stop`, `diagnose` against the real system.
fn control_main(config: Option<PathBuf>, cmd: Cmd) -> ExitCode {
    let json = matches!(
        cmd,
        Cmd::LoginItem { json: true, .. }
            | Cmd::Start { json: true }
            | Cmd::Stop { json: true, .. }
            | Cmd::Diagnose { json: true, .. }
    );
    let env = match LifecycleEnv::real() {
        Ok(e) => e,
        Err(e) => return emit::<()>(json, Err(CmdError::io(e)), |_| String::new()),
    };
    let env = match config {
        Some(p) => env.with_config(p),
        None => env,
    };
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => return emit::<()>(json, Err(CmdError::io(e)), |_| String::new()),
    };
    match cmd {
        Cmd::LoginItem { op, json } => {
            emit(json, lifecycle::login_item_cmd(&env, op.into()), |s| {
                s.text()
            })
        }
        Cmd::Start { json } => emit(json, rt.block_on(lifecycle::start(&env)), |s| s.text()),
        Cmd::Stop { json, timeout_ms } => emit(
            json,
            rt.block_on(lifecycle::stop(&env, Duration::from_millis(timeout_ms))),
            |s| s.text(),
        ),
        Cmd::Diagnose { json, log_lines } => emit(
            json,
            Ok(rt.block_on(lifecycle::diagnose(&env, log_lines))),
            |d| d.text(),
        ),
        _ => ExitCode::FAILURE,
    }
}

/// The first argument naming a subcommand (skipping the global options and their values).
fn subcommand_of(raw: &[OsString]) -> Option<String> {
    let mut it = raw.iter().skip(1).map(|a| a.to_string_lossy());
    while let Some(a) = it.next() {
        if a == "--config" || a == "--log" {
            it.next();
            continue;
        }
        if a.starts_with('-') {
            continue;
        }
        return Some(a.into_owned());
    }
    None
}

/// The value of `--name VALUE` or `--name=VALUE` in `raw`.
fn flag_value(raw: &[OsString], name: &str) -> Option<OsString> {
    let eq = format!("{name}=");
    let mut it = raw.iter();
    while let Some(a) = it.next() {
        let s = a.to_string_lossy();
        if s == name {
            return it.next().cloned();
        }
        if let Some(v) = s.strip_prefix(&eq) {
            return Some(v.into());
        }
    }
    None
}

/// A command line that is not understood: `run` writes its exit record (usage, 2) next to the lock
/// file it was given (else the default one); the control subcommands print the error (as JSON with
/// `--json`) and exit 1.
fn parse_error(e: clap::Error, raw: &[OsString], started_ms: u64) -> ExitCode {
    use clap::error::ErrorKind as K;
    if matches!(e.kind(), K::DisplayHelp | K::DisplayVersion) {
        let _ = e.print();
        return ExitCode::SUCCESS;
    }
    let text = e.render().to_string();
    let text = text.trim_end();
    match subcommand_of(raw).as_deref() {
        Some("login-item" | "start" | "stop" | "diagnose") => {
            if raw.iter().any(|a| a == "--json") {
                println!("{}", CmdError::new(ErrorKind::Usage, text).to_json());
            } else {
                let _ = e.print();
            }
            ExitCode::FAILURE
        }
        None | Some("run") => {
            let _ = e.print();
            let lock = flag_value(raw, "--lock-file")
                .map(PathBuf::from)
                .unwrap_or_else(instance::default_path);
            let end = RunEnd::new(ExitReason::Usage, text);
            exit::write_or_warn(&exit::record_path(&lock), &end.record(started_ms));
            ExitCode::from(2)
        }
        Some(_) => {
            let _ = e.print();
            ExitCode::from(2)
        }
    }
}

fn main() -> ExitCode {
    let started_ms = exit::now_ms();
    let raw: Vec<OsString> = std::env::args_os().collect();
    let cli = match Cli::try_parse_from(&raw) {
        Ok(c) => c,
        Err(e) => return parse_error(e, &raw, started_ms),
    };
    let result = match cli.cmd {
        None => return run_main(cli.config, cli.log, RunArgs::default(), started_ms),
        Some(Cmd::Run(args)) => return run_main(cli.config, cli.log, args, started_ms),
        Some(
            cmd @ (Cmd::LoginItem { .. }
            | Cmd::Start { .. }
            | Cmd::Stop { .. }
            | Cmd::Diagnose { .. }),
        ) => return control_main(cli.config, cmd),
        Some(Cmd::Install { dry_run, run_args }) => std::env::current_exe()
            .map_err(|e| e.to_string())
            .and_then(|exe| install::install_plan(&exe, &run_args))
            .and_then(|plan| {
                print!("{}", plan.describe());
                if dry_run {
                    Ok(())
                } else {
                    plan.execute()
                }
            }),
        Some(Cmd::Uninstall { dry_run }) => install::uninstall_plan().and_then(|plan| {
            print!("{}", plan.describe());
            if dry_run {
                Ok(())
            } else {
                plan.execute()
            }
        }),
        Some(Cmd::PrintConfig) => {
            let path = cli.config.clone().unwrap_or_else(Config::default_path);
            match Config::load(&path) {
                Ok(cfg) => toml::to_string_pretty(&cfg)
                    .map(|s| print!("# {}\n{s}", path.display()))
                    .map_err(|e| e.to_string()),
                Err(e) => {
                    eprintln!("m80d: {e}");
                    return ExitCode::from(2);
                }
            }
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("m80d: {e}");
            ExitCode::FAILURE
        }
    }
}
