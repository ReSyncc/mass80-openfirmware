//! `m80ctl fw status [--watch] | check [--file PATH] | rehearse [--file PATH] [--route auto|catch] [--hold-s N]` —
//! firmware update, read-only and the write-free rehearsal (`docs/contracts/fw-update/ipc.md` §2; IPC
//! `host/docs/ipc/fw.md`). **No command writes the keyboard** (contract README A11): `status` and `check` only read,
//! and `rehearse` sends `fw.start` with `dry_run: true` always (the job ends after the device checks with a hard reset;
//! nothing is written), which is how the owner proves the route before the first real update (FU-H1 to FU-H3).
//!
//! Exit codes: `status` 0; `check` 0 when the update would be accepted, 2 when refused, 1 otherwise; `rehearse` the
//! job's `result.code` (0 `rehearsed`, 2 refused, 4 not flashed), 1 when it could not start. A service that cannot be
//! reached is 1 (`main.rs`).

use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use m80_ipc::api::fw::{
    method, FwCheck, FwJob, FwStatus, ImageInfo, JobResult, Keyboard, Outcome, Reason, Stage, StartResult,
    WaitingFor,
};
use m80_ipc::api::Topic;
use m80_ipc::ClientError;
use serde_json::{json, Value};

use super::{absolute, err, print_json, Ctx};

/// The `fw` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Firmware update from the desktop app (read-only; the rehearsal writes nothing).
    Fw {
        #[command(subcommand)]
        cmd: FwCmd,
    },
}

/// `m80ctl fw` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum FwCmd {
    /// The keyboard, the offer, the job's stage or result, a recovery.
    Status {
        /// Subscribe to `fw` and print each change.
        #[arg(long)]
        watch: bool,
    },
    /// What an update with the bundled image (or PATH) would do: exit 0 accepted, 2 refused, 1 otherwise.
    Check {
        /// An image file (its manifest is PATH.json) instead of the bundled image.
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// The whole route up to the device checks and the previous-image read, then a hard reset; nothing written.
    Rehearse {
        /// An image file (its manifest is PATH.json) instead of the bundled image.
        #[arg(long)]
        file: Option<PathBuf>,
        /// auto or catch.
        #[arg(long, default_value = "auto")]
        route: String,
        /// Seconds to wait in the downloader after the checks (0-120), then read the boot region again.
        #[arg(long, default_value_t = 0)]
        hold_s: u32,
    },
}

/// How long `rehearse` waits for the keyboard to link again after a `rehearsed` result (FU-H1 reads it).
const LINK_BACK: Duration = Duration::from_secs(90);

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Fw { cmd } = self;
        match cmd {
            FwCmd::Status { watch } => status(ctx, watch).await,
            FwCmd::Check { file } => {
                let source = source(file.as_ref())?;
                let c: FwCheck = ctx
                    .client
                    .call(method::FW_CHECK, &json!({"source": source}))
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&c);
                } else {
                    print!("{}", check_text(&c));
                }
                exit(if c.refusals.is_empty() { 0 } else { 2 })
            }
            FwCmd::Rehearse { file, route, hold_s } => rehearse(ctx, file, &route, hold_s).await,
        }
    }
}

/// Flushes stdout and ends the process with `code` (the contract's exit codes; `main.rs` knows only 0 and 1).
fn exit(code: i32) -> ! {
    let _ = std::io::stdout().flush();
    std::process::exit(code)
}

/// The `Source` for the bundled image or a file (an absolute path: the service's directory is not ours).
fn source(file: Option<&PathBuf>) -> Result<Value, String> {
    Ok(match file {
        None => json!({"kind": "bundled"}),
        Some(p) => json!({"kind": "file", "path": absolute(p)?}),
    })
}

/// `fw.start`'s params for a rehearsal: always `dry_run` (README A11, A12).
pub fn rehearsal_params(source: Value, check: &FwCheck, route: &str, hold_s: u32) -> Result<Value, String> {
    if !matches!(route, "auto" | "catch") {
        return Err(format!("--route must be auto or catch, not {route:?}"));
    }
    if hold_s > 120 {
        return Err("--hold-s must be 0-120".into());
    }
    let image = check.image.as_ref().ok_or("the check shows no image")?;
    let kb = check.keyboard.as_ref().ok_or("the check shows no keyboard")?;
    Ok(json!({
        "source": source,
        "confirm": {"sha256": image.sha256, "device_id": kb.device_id},
        "dry_run": true,
        "route": route,
        "hold_s": hold_s,
    }))
}

fn image_text(i: &ImageInfo) -> String {
    format!("m80fw {} ({})", i.version, i.build)
}

fn keyboard_text(k: &Keyboard) -> String {
    let mut s = format!("{} ", k.device_id);
    s += if k.linked { "linked" } else { "not linked" };
    match (&k.fw, &k.fw_ver) {
        (Some(fw), Some(v)) => s += &format!(", {fw} {v}"),
        (None, _) => s += ", firmware unknown",
        _ => {}
    }
    if let Some(b) = &k.build {
        s += &format!(" ({b})");
    }
    if k.console {
        s += ", its console (303a:1001) on the bus";
    }
    if !k.recorded {
        s += ", never seen running m80fw on this computer";
    }
    s
}

fn reason_text(r: &Reason) -> String {
    let mut s = format!("{}: {}", r.kind, r.text);
    if !r.next.is_empty() {
        s += &format!(" {}", r.next);
    }
    if let Some(d) = &r.detail {
        s += &format!(" [{d}]");
    }
    s
}

fn stage_name(s: Stage) -> String {
    serde_json::to_value(s)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

fn job_text(j: &FwJob) -> String {
    let mut s = format!("job {}{}: {}", j.job_id, if j.dry_run { " (rehearsal)" } else { "" }, stage_name(j.stage));
    if let Some(r) = j.route {
        s += &format!(", route {}", serde_json::to_value(r).unwrap_or_default().as_str().unwrap_or(""));
    }
    if let Some(p) = &j.progress {
        if let Some(pct) = (p.done * 100).checked_div(p.total) {
            s += &format!(", {pct}% ({} of {} bytes)", p.done, p.total);
        }
    }
    if let Some(w) = j.waiting_for {
        s += &format!(", waiting for {}", serde_json::to_value(w).unwrap_or_default().as_str().unwrap_or(""));
    }
    if let Some(r) = &j.retry_reason {
        s += &format!(" ({})", reason_text(r));
    }
    s += &format!(", target {}", image_text(&j.target));
    if let Some(r) = &j.result {
        s += &format!("\nresult:   {:?} (code {}): {}", r.outcome, r.code, reason_text(&r.reason));
        for x in r.refusals.iter().skip(1) {
            s += &format!("\n          {}", reason_text(x));
        }
    }
    s
}

/// `fw status` as text.
pub fn status_text(s: &FwStatus) -> String {
    let mut out = String::new();
    match &s.keyboard {
        Some(k) => out += &format!("keyboard: {}\n", keyboard_text(k)),
        None => out += "keyboard: none\n",
    }
    match &s.bundled {
        Some(b) => out += &format!("bundled:  {}\n", image_text(b)),
        None => out += "bundled:  none (this service carries no firmware)\n",
    }
    out += &format!("offer:    {}\n", serde_json::to_value(s.offer).unwrap_or_default().as_str().unwrap_or(""));
    if let Some(p) = &s.previous {
        out += &format!("previous: {}\n", image_text(p));
    }
    if let Some(j) = &s.job {
        out += &format!("{}\n", job_text(j));
    }
    if let Some(r) = &s.recovery {
        out += &format!(
            "recovery: the write of job {} to {} did not verify ({}); \"Write it again\" writes {}\n",
            r.job_id,
            r.device_id,
            stage_name(r.stage),
            image_text(&r.image)
        );
    }
    out
}

/// `fw check` as text.
pub fn check_text(c: &FwCheck) -> String {
    let mut out = String::new();
    match &c.image {
        Some(i) => out += &format!("image:    {}, sha256 {}, {} bytes\n", image_text(i), i.sha256, i.size),
        None => out += "image:    none\n",
    }
    match &c.keyboard {
        Some(k) => out += &format!("keyboard: {}\n", keyboard_text(k)),
        None => out += "keyboard: none\n",
    }
    out += &format!("verdict:  {}\n", serde_json::to_value(c.verdict).unwrap_or_default().as_str().unwrap_or(""));
    if let Some(r) = c.route {
        out += &format!("route:    {}\n", serde_json::to_value(r).unwrap_or_default().as_str().unwrap_or(""));
    }
    if !c.notes.is_empty() {
        out += &format!("notes:    {}\n", c.notes.join(", "));
    }
    for r in &c.refusals {
        out += &format!("refused:  {}\n", reason_text(r));
    }
    out
}

async fn status(ctx: &mut Ctx, watch: bool) -> Result<(), String> {
    if !watch {
        let s: FwStatus = ctx.client.call(method::FW_STATUS, &json!({})).await.map_err(err)?;
        if ctx.json {
            print_json(&s);
        } else {
            print!("{}", status_text(&s));
        }
        return Ok(());
    }
    let topic = Topic::named("fw").ok_or("this m80ctl knows no topic fw")?;
    let mut notes = ctx.client.take_notifications().ok_or("notifications unavailable")?;
    ctx.client.subscribe(&[topic]).await.map_err(err)?;
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => return Ok(()),
            n = notes.recv() => match n {
                Some(n) if n.method == "fw" => {
                    if ctx.json {
                        println!("{}", n.params);
                    } else if let Ok(s) = serde_json::from_value::<FwStatus>(n.params) {
                        println!("{}", status_text(&s));
                    }
                }
                Some(_) => {}
                None => return Err("connection closed by m80d".into()),
            }
        }
    }
}

/// The person's answer to "Try again? [Y/n]" (stdin, off the runtime).
async fn ask_retry() -> bool {
    print!("Try again? [Y/n] ");
    let _ = std::io::stdout().flush();
    tokio::task::spawn_blocking(|| {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        !matches!(line.trim().to_ascii_lowercase().as_str(), "n" | "no")
    })
    .await
    .unwrap_or(false)
}

/// What the rehearsal does with a `fw` notification.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// A line for the person (the caller adds the time).
    Say(String),
    /// Ask "Try again? [Y/n]" and answer with `fw.retry` or `fw.cancel`.
    AskRetry,
    /// The job's result.
    Done(JobResult),
}

/// Follows one job through its notifications: a line per stage and per prompt, progress in quarters, the retry
/// question once per failed try, the result.
#[derive(Debug)]
pub struct Follower {
    job_id: u64,
    last: Option<(Stage, Option<WaitingFor>, u32)>,
    last_pct: Option<u64>,
}

impl Follower {
    pub fn new(job_id: u64) -> Follower {
        Follower {
            job_id,
            last: None,
            last_pct: None,
        }
    }

    pub fn on(&mut self, s: &FwStatus) -> Vec<Act> {
        let mut out = vec![];
        let Some(job) = s.job.as_ref().filter(|j| j.job_id == self.job_id) else {
            return out;
        };
        let now = (job.stage, job.waiting_for, job.attempt);
        let changed = self.last != Some(now);
        if changed {
            self.last_pct = None;
            let mut line = stage_name(job.stage);
            if let Some(r) = job.route {
                line += &format!(" (route {})", serde_json::to_value(r).unwrap_or_default().as_str().unwrap_or(""));
            }
            if job.stage == Stage::Catch {
                line += &format!(", attempt {}", job.attempt);
            }
            out.push(Act::Say(line));
            match job.waiting_for {
                Some(WaitingFor::Unplug) => out.push(Act::Say("Unplug the keyboard now".into())),
                Some(WaitingFor::PlugIn) => out.push(Act::Say("Plug it in now".into())),
                Some(WaitingFor::Replug) => out.push(Act::Say("Unplug the keyboard and plug it in again".into())),
                Some(WaitingFor::Retry) => {
                    if let Some(r) = &job.retry_reason {
                        out.push(Act::Say(reason_text(r)));
                    }
                    out.push(Act::AskRetry);
                }
                None => {}
            }
        }
        if let Some(p) = &job.progress {
            let pct = (p.done * 100).checked_div(p.total).unwrap_or(0);
            if self.last_pct.is_none_or(|l| pct >= l + 25 || (pct == 100 && l != 100)) {
                out.push(Act::Say(format!("{}: {} of {} bytes", stage_name(job.stage), p.done, p.total)));
                self.last_pct = Some(pct);
            }
        }
        self.last = Some(now);
        if let Some(r) = &job.result {
            out.push(Act::Done(r.clone()));
        }
        out
    }
}

async fn rehearse(ctx: &mut Ctx, file: Option<PathBuf>, route: &str, hold_s: u32) -> Result<(), String> {
    let source = source(file.as_ref())?;
    let topic = Topic::named("fw").ok_or("this m80ctl knows no topic fw")?;
    let mut notes = ctx.client.take_notifications().ok_or("notifications unavailable")?;
    ctx.client.subscribe(&[topic]).await.map_err(err)?;
    let check: FwCheck = ctx
        .client
        .call(method::FW_CHECK, &json!({"source": source}))
        .await
        .map_err(err)?;
    if !ctx.json {
        print!("{}", check_text(&check));
    }
    if !check.refusals.is_empty() {
        if ctx.json {
            print_json(&check);
        }
        eprintln!("m80ctl: the rehearsal cannot start: the check refuses it");
        exit(1);
    }
    let params = rehearsal_params(source, &check, route, hold_s)?;
    let started: Result<StartResult, ClientError> = ctx.client.call(method::FW_START, &params).await;
    let job_id = match started {
        Ok(r) => r.job_id,
        Err(e) => {
            eprintln!("m80ctl: the rehearsal cannot start: {e}");
            exit(1);
        }
    };
    let t0 = Instant::now();
    let stamp = move || format!("[+{:6.1}s]", t0.elapsed().as_secs_f64());
    if !ctx.json {
        println!("{} rehearsal: job {job_id} (nothing is written; Ctrl-C cancels)", stamp());
    }
    let mut follow = Follower::new(job_id);
    let result = loop {
        let n = tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                println!("{} cancelling (fw.cancel)", stamp());
                if let Err(e) = ctx.client.call::<_, Value>(method::FW_CANCEL, &json!({"job_id": job_id})).await {
                    eprintln!("m80ctl: could not cancel: {e}");
                }
                continue;
            }
            n = notes.recv() => n,
        };
        let Some(n) = n else {
            eprintln!("m80ctl: connection closed by m80d during the rehearsal");
            exit(1);
        };
        if n.method != "fw" {
            continue;
        }
        if ctx.json {
            println!("{}", n.params);
        }
        let Ok(s) = serde_json::from_value::<FwStatus>(n.params) else {
            continue;
        };
        let mut done = None;
        for act in follow.on(&s) {
            match act {
                Act::Say(line) => {
                    if !ctx.json {
                        println!("{} {line}", stamp());
                    }
                }
                Act::AskRetry => {
                    let m = if ask_retry().await { method::FW_RETRY } else { method::FW_CANCEL };
                    if let Err(e) = ctx.client.call::<_, Value>(m, &json!({"job_id": job_id})).await {
                        eprintln!("m80ctl: {m}: {e}");
                    }
                }
                Act::Done(r) => done = Some(r),
            }
        }
        if let Some(r) = done {
            break (r, s);
        }
    };
    let (r, _) = &result;
    if !ctx.json {
        println!("{} result: {:?} (code {}): {}", stamp(), r.outcome, r.code, reason_text(&r.reason));
        for x in r.refusals.iter().skip(1) {
            println!("              {}", reason_text(x));
        }
    }
    if r.outcome == Outcome::Rehearsed {
        // FU-H1: does the keyboard link again after the hard reset, without a replug?
        if !ctx.json {
            println!("{} waiting up to {} s for the keyboard to link again", stamp(), LINK_BACK.as_secs());
        }
        let until = tokio::time::Instant::now() + LINK_BACK;
        let mut linked = result.1.keyboard.clone().filter(|k| k.linked);
        while linked.is_none() {
            let n = tokio::select! {
                _ = tokio::time::sleep_until(until) => break,
                _ = tokio::signal::ctrl_c() => break,
                n = notes.recv() => n,
            };
            let Some(n) = n else { break };
            if let Ok(s) = serde_json::from_value::<FwStatus>(n.params) {
                linked = s.keyboard.filter(|k| k.linked);
            }
        }
        if !ctx.json {
            match linked {
                Some(k) => println!("{} linked again: {}", stamp(), keyboard_text(&k)),
                None => println!(
                    "{} the keyboard did not link again within {} s: unplug it and plug it in",
                    stamp(),
                    LINK_BACK.as_secs()
                ),
            }
        }
    }
    exit(i32::from(r.code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[derive(Debug, clap::Parser)]
    struct Cli {
        #[command(subcommand)]
        cmd: crate::cmd::Cmd,
    }

    fn fixture(name: &str) -> Value {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/fw-update/fixtures")
            .join(name);
        serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
    }

    /// README A11: `m80ctl fw` has exactly the contract's three commands, none of which writes.
    #[test]
    fn m80ctl_fw_has_only_the_contracts_commands() {
        let cli = Cli::command();
        let fw = cli.find_subcommand("fw").expect("m80ctl fw");
        let mut names: Vec<&str> = fw.get_subcommands().map(|c| c.get_name()).collect();
        names.sort();
        assert_eq!(names, ["check", "rehearse", "status"]);
        // and no other m80ctl command reaches the fw namespace (one generic call would be a way in)
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut offenders = vec![];
        let mut stack = vec![src];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("cmd/fw.rs") {
                    let t = std::fs::read_to_string(&p).unwrap();
                    if t.contains("\"fw.") || t.contains("api::fw") {
                        offenders.push(p.display().to_string());
                    }
                }
            }
        }
        assert!(offenders.is_empty(), "{offenders:?}");
    }

    /// The rehearsal's `fw.start` always carries `dry_run: true` and the check's confirmation.
    #[test]
    fn the_rehearsal_never_writes() {
        let check: FwCheck = serde_json::from_value(fixture("ipc_fw_check_update_command.json")["result"].clone()).unwrap();
        let p = rehearsal_params(json!({"kind": "bundled"}), &check, "catch", 30).unwrap();
        assert_eq!(p["dry_run"], true);
        assert_eq!(p["route"], "catch");
        assert_eq!(p["hold_s"], 30);
        assert_eq!(p["confirm"]["sha256"], check.image.as_ref().unwrap().sha256.as_str());
        assert_eq!(p["confirm"]["device_id"], "a1b2c3d4e5f6");
        let want = fixture("ipc_fw_start_rehearsal.json")["params"].clone();
        for k in ["source", "dry_run", "route", "hold_s"] {
            assert_eq!(p[k], want[k], "{k}");
        }
        assert!(rehearsal_params(json!({"kind": "bundled"}), &check, "command", 0).is_err());
        assert!(rehearsal_params(json!({"kind": "bundled"}), &check, "auto", 121).is_err());
        // and every fw.start of this file goes through it
        let me = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/cmd/fw.rs")).unwrap();
        let code = me.split("#[cfg(test)]").next().unwrap();
        assert_eq!(code.matches("method::FW_START").count(), 1);
        assert!(code.contains("let params = rehearsal_params("));
    }

    /// The rehearsal's follower over the catch sequence: the prompts, the retry question once, the result.
    #[test]
    fn the_follower_prompts_the_person() {
        let f = fixture("fw_notification_sequence_catch_lost_race.json");
        let mut follow = Follower::new(8);
        let mut acts = vec![];
        for n in f["notifications"].as_array().unwrap() {
            let s: FwStatus = serde_json::from_value(n["params"].clone()).unwrap();
            acts.extend(follow.on(&s));
        }
        let says: Vec<String> = acts
            .iter()
            .filter_map(|a| match a {
                Act::Say(s) => Some(s.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(says[0], "preparing");
        assert_eq!(says[1], "catch (route catch), attempt 1");
        assert_eq!(says[2], "Unplug the keyboard now");
        assert_eq!(says[4], "Plug it in now");
        assert!(says[6].starts_with("catch_lost_race: The keyboard started too quickly."), "{says:?}");
        assert_eq!(acts.iter().filter(|a| **a == Act::AskRetry).count(), 1);
        assert!(says.contains(&"catch (route catch), attempt 2".to_string()));
        assert!(says.iter().any(|s| s.starts_with("writing: ")), "{says:?}");
        match acts.last() {
            Some(Act::Done(r)) => assert_eq!(r.outcome, Outcome::Updated),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_texts_show_the_fixtures() {
        let s: FwStatus = serde_json::from_value(fixture("ipc_fw_status_writing.json")["result"].clone()).unwrap();
        let t = status_text(&s);
        assert!(t.contains("keyboard: a1b2c3d4e5f6 not linked, m80fw 0.2.0 (e82efec393f8f089-hw)"), "{t}");
        assert!(t.contains("job 7: writing, route command, 50% (561728 of 1123456 bytes)"), "{t}");
        let s: FwStatus =
            serde_json::from_value(fixture("ipc_fw_status_recovery_at_start.json")["result"].clone()).unwrap();
        let t = status_text(&s);
        assert!(t.contains("result:   WriteInterrupted (code 3): ended_while_writing"), "{t}");
        assert!(t.contains("recovery: the write of job 7"), "{t}");
        let c: FwCheck =
            serde_json::from_value(fixture("ipc_fw_check_refused_two_consoles.json")["result"].clone()).unwrap();
        let t = check_text(&c);
        assert!(t.contains("verdict:  refused"), "{t}");
        assert!(t.contains("refused:  two_consoles: Another Espressif device is connected."), "{t}");
    }
}
