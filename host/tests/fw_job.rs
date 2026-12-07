//! The firmware update job (`docs/contracts/fw-update/README.md` "Who may start an update", "The route", "Port
//! ownership", "The job", "Outcomes", "When the app or the service dies"), each rule by name: the service in-process
//! with the guard's `FakeChip`, the test's USB bus and m80-sim for the keyboard, on tokio's paused clock
//! (`fw_world`). Nothing here reaches a device.

mod common;
mod fw_world;

use std::sync::atomic::Ordering;
use std::time::Duration;

use fw_world::*;
use m80_flash::fake::{FakeChip, Fault};
use m80_ipc::api::fw::{Outcome, Stage, Verdict, WaitingFor};
use m80_link::supervisor::{WaitCause, HELD_ERROR};
use serde_json::{json, Value};

fn outcome(s: &m80_ipc::api::fw::FwStatus) -> Option<Outcome> {
    s.job
        .as_ref()
        .and_then(|j| j.result.as_ref())
        .map(|r| r.outcome)
}

/// An update starts only from `fw.start` with a confirmation equal to what the job finds; nothing happens by
/// itself while an update is offered.
#[tokio::test(start_paused = true)]
async fn an_update_starts_only_from_fw_start_with_a_matching_confirmation() {
    let w = World::new(Setup::default()).await;
    assert_eq!(w.status().await.offer, m80_ipc::api::fw::Offer::Update);
    tokio::time::sleep(Duration::from_secs(600)).await;
    let c = w.check(json!({"kind": "bundled"})).await;
    let sha = c["image"]["sha256"].as_str().unwrap().to_string();
    let last = if sha.ends_with('0') { '1' } else { '0' };
    let wrong = format!("{}{last}", &sha[..63]);
    for (confirm, kind) in [
        (
            json!({"sha256": wrong, "device_id": KB}),
            "confirm_mismatch",
        ),
        (
            json!({"sha256": sha, "device_id": OTHER}),
            "confirm_mismatch",
        ),
    ] {
        let e = w
            .call(
                "fw.start",
                json!({"source": {"kind": "bundled"}, "confirm": confirm}),
            )
            .await
            .unwrap_err();
        assert_eq!(e["code"], -32010);
        assert_eq!(e["data"]["kind"], "refused");
        assert_eq!(e["data"]["refusals"][0]["kind"], kind);
    }
    let e = w
        .call("fw.start", json!({"source": {"kind": "bundled"}, "confirm": {"sha256": &sha[..8], "device_id": KB}}))
        .await
        .unwrap_err();
    assert_eq!(
        e,
        json!({"code": -32602, "message": "invalid params: sha256", "data": {"key": "sha256"}})
    );
    // nothing was started or touched
    assert!(w.status().await.job.is_none());
    assert_eq!(w.chips.connects.load(Ordering::SeqCst), 0);
    assert!(w.bus.opened().is_empty());
    assert!(w
        .kb
        .current()
        .unwrap()
        .with(|s| s.reboots_requested.is_empty()));
    let r = w
        .call(
            "fw.start",
            json!({"source": {"kind": "bundled"}, "confirm": {"sha256": sha, "device_id": KB}}),
        )
        .await;
    assert_eq!(
        r.unwrap()["job_id"],
        7,
        "the journal keeps the last job id (6)"
    );
    w.shutdown().await;
}

/// Never by itself: not at link, not at start-up, not for a pending recovery (it is offered and waits).
#[tokio::test(start_paused = true)]
async fn never_by_itself_not_at_start_up_and_not_for_a_recovery() {
    let (target, _) = img030();
    let mut j = fixture("journal_write_interrupted.json");
    j["target"]["sha256"] = json!(sha_hex(&target));
    let w = World::new(Setup {
        journal: Some(j),
        stored: vec![img030()],
        ..Setup::console("0.2.0", B020)
    })
    .await;
    let s = w.status().await;
    assert!(s.recovery.is_some(), "the recovery is offered");
    assert_eq!(w.problems(), ["fw.recovery"]);
    assert!(
        s.job.as_ref().unwrap().result.is_some(),
        "the restored job is shown, finished"
    );
    tokio::time::sleep(Duration::from_secs(1800)).await;
    // the keyboard links running m80fw: still nothing starts (and the recovery is no longer needed)
    assert_eq!(w.chips.connects.load(Ordering::SeqCst), 0);
    assert!(w.bus.opened().is_empty());
    let s = w.status().await;
    assert!(s.job.as_ref().is_some_and(|j| j.result.is_some()));
    assert_eq!(
        w.check(json!({"kind": "recovery"})).await["verdict"],
        "reinstall"
    );
    w.shutdown().await;
}

/// `fw.start` is refused `locked` while the computer is locked; a lock during a job does not stop it.
#[tokio::test(start_paused = true)]
async fn refused_while_the_computer_is_locked() {
    let w = World::new(Setup::default()).await;
    w.locked.store(true, Ordering::SeqCst);
    let c = w.check(json!({"kind": "bundled"})).await;
    let p = json!({"source": {"kind": "bundled"}, "confirm": {"sha256": c["image"]["sha256"], "device_id": KB}});
    let e = w.call("fw.start", p.clone()).await.unwrap_err();
    assert_eq!(e, fixture("ipc_fw_error_locked.json")["error"]);
    assert!(w.status().await.job.is_none());
    w.locked.store(false, Ordering::SeqCst);
    w.call("fw.start", p).await.unwrap();
    w.flash_mode(Duration::from_secs(1)).await;
    w.stage(Stage::Writing).await;
    w.locked.store(true, Ordering::SeqCst);
    w.stage(Stage::Restarting).await;
    w.boots("0.3.0", B030);
    assert_eq!(outcome(&w.finished().await), Some(Outcome::Updated));
    w.shutdown().await;
}

/// One job per service (`busy`, which wins over `locked`); a service without its environment cannot update.
#[tokio::test(start_paused = true)]
async fn one_job_at_a_time_and_none_without_the_environment() {
    let w = World::new(Setup::default()).await;
    let c = w.check(json!({"kind": "bundled"})).await;
    let p = json!({"source": {"kind": "bundled"}, "confirm": {"sha256": c["image"]["sha256"], "device_id": KB}});
    w.call("fw.start", p.clone()).await.unwrap();
    w.stage(Stage::Entering).await;
    assert_eq!(
        w.call("fw.start", p.clone()).await.unwrap_err(),
        fixture("ipc_fw_error_busy.json")["error"]
    );
    w.locked.store(true, Ordering::SeqCst);
    assert_eq!(
        w.call("fw.start", p.clone()).await.unwrap_err()["data"]["kind"],
        "busy"
    );
    w.shutdown().await;

    let w = World::new(Setup {
        inert: true,
        ..Setup::default()
    })
    .await;
    assert_eq!(
        w.call("fw.start", p).await.unwrap_err(),
        fixture("ipc_fw_error_unavailable.json")["error"]
    );
    let s = w.status_json().await;
    assert_eq!(s["bundled"], Value::Null);
    assert_eq!(s["keyboard"]["linked"], true);
    w.shutdown().await;
}

/// FU-S2: the link is held from before the REBOOT until the console is closed after the last command: no connect
/// attempt meanwhile, `link.last_error` "held for a firmware update"; the console is opened once, by the path the
/// listing gave; after the hard reset the link comes back.
#[tokio::test(start_paused = true)]
async fn the_link_is_held_from_the_reboot_until_the_console_is_closed() {
    let w = World::new(Setup::default()).await;
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.flash_mode(Duration::from_secs(2)).await;
    let held = w.t.h.link_status();
    assert_eq!(held.last_error.as_deref(), Some(HELD_ERROR), "{held:?}");
    assert_eq!(w.t.h.link().wait_cause(), Some(WaitCause::Held));
    let tries = w.kb.connects.load(Ordering::SeqCst);
    let gate = w.gate("verify");
    w.reach(&gate).await; // the console settled 6 s later, then the checks and the write
    assert_eq!(
        w.kb.connects.load(Ordering::SeqCst),
        tries,
        "no connect attempt while held"
    );
    assert!(w.t.h.link().is_held());
    assert_eq!(w.bus.opened(), [CONSOLE_PATH], "one console, opened once");
    gate.open();
    w.stage(Stage::Restarting).await;
    w.boots("0.3.0", B030);
    let s = w.finished().await;
    assert_eq!(outcome(&s), Some(Outcome::Updated));
    assert!(
        w.kb.connects.load(Ordering::SeqCst) > tries,
        "the link is back after the hold"
    );
    assert!(!w.t.h.link().is_held());
    w.shutdown().await;
}

/// The console route: safe mode (no link, the console with the MAC as serial, the record): `update`.
#[tokio::test(start_paused = true)]
async fn the_console_route_from_safe_mode() {
    let w = World::new(Setup::console("0.2.0", B020)).await;
    let c = w.check(json!({"kind": "bundled"})).await;
    assert_eq!(
        (c["verdict"].as_str(), c["route"].as_str()),
        (Some("update"), Some("console"))
    );
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    let s = w.stage(Stage::Entering).await;
    assert_eq!(
        s.job.as_ref().unwrap().route,
        Some(m80_ipc::api::fw::Route::Console)
    );
    w.stage(Stage::Restarting).await;
    w.boots("0.3.0", B030);
    assert_eq!(outcome(&w.finished().await), Some(Outcome::Updated));
    w.shutdown().await;
}

/// The command route falls back to the catch by itself when no console settles within 30 s after REBOOT.
#[tokio::test(start_paused = true)]
async fn the_command_route_falls_back_to_the_catch_when_no_console_settles() {
    let w = World::new(Setup::default()).await;
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    let sim = w.kb.current().unwrap();
    sim.wait_until(|s| !s.reboots_requested.is_empty()).await;
    w.kb.set(None);
    w.bus.set(vec![controller()]);
    let s = w
        .until("the catch", |s| {
            s.job.as_ref().is_some_and(|j| j.stage == Stage::Catch)
        })
        .await;
    let job = s.job.unwrap();
    assert_eq!(job.route, Some(m80_ipc::api::fw::Route::Catch));
    assert_eq!(job.waiting_for, Some(WaitingFor::Unplug));
    assert_eq!(job.attempt, 1);
    let j = w.journal().unwrap();
    let stages: Vec<&str> = j["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["stage"].as_str().unwrap())
        .collect();
    assert_eq!(stages, ["preparing", "entering", "catch"]);
    assert_eq!(j["route"], "catch");
    w.shutdown().await;
}

/// A rehearsal (`dry_run`) passes every check, reads the previous image, waits `hold_s` in the downloader and reads
/// the boot region again (FU-H3), then hard-resets: nothing is written; the journal ends `checked` / `rehearsed`.
#[tokio::test(start_paused = true)]
async fn a_rehearsal_writes_nothing() {
    let w = World::new(Setup::default()).await;
    let before = w.chips.chip().flash();
    w.start(
        json!({"kind": "bundled"}),
        json!({"dry_run": true, "hold_s": 30}),
    )
    .await;
    w.flash_mode(Duration::from_secs(1)).await;
    let t0 = tokio::time::Instant::now();
    let s = w.finished().await;
    let r = s.job.as_ref().unwrap().result.as_ref().unwrap();
    assert_eq!(
        (r.outcome, r.code, r.reason.kind.as_str()),
        (Outcome::Rehearsed, 0, "rehearsed")
    );
    assert!(
        t0.elapsed() >= Duration::from_secs(36),
        "the console's 6 s and the 30 s hold"
    );
    assert!(s.job.as_ref().unwrap().dry_run);
    let calls = w.chips.chip().calls();
    assert!(
        !calls.iter().any(|c| c.starts_with("write_region")),
        "{calls:?}"
    );
    assert_eq!(
        calls
            .iter()
            .filter(|c| c.as_str() == "read 0x2000 0x7000")
            .count(),
        2,
        "the boot region twice: {calls:?}"
    );
    assert_eq!(calls.last().map(String::as_str), Some("hard_reset"));
    assert_eq!(w.chips.chip().flash(), before);
    assert_eq!(
        s.previous.as_ref().map(|p| p.version.as_str()),
        Some("0.2.0")
    );
    let j = w.journal().unwrap();
    assert_eq!(
        (j["stage"].as_str(), j["resolved"].as_bool()),
        (Some("checked"), Some(true))
    );
    assert_eq!(j["result"]["outcome"], "rehearsed");
    assert!(w.problems().is_empty());
    w.shutdown().await;
}

/// The journal says `writing` before the first byte is written; the previous image was read back and cached before
/// the write; the sleep assertion is held for the job and released after.
#[tokio::test(start_paused = true)]
async fn the_journal_says_writing_before_the_first_byte_and_the_previous_image_is_cached_before_it()
{
    let w = World::new(Setup::default()).await;
    let gate = w.gate("write");
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.flash_mode(Duration::from_secs(1)).await;
    w.reach(&gate).await;
    let j = w.journal().unwrap();
    assert_eq!(j["stage"], "writing");
    assert_eq!(j["previous"]["version"], "0.2.0");
    let calls = w.chips.chip().calls();
    assert!(
        !calls.iter().any(|c| c.starts_with("write_region")),
        "{calls:?}"
    );
    let installed = img020().0.len();
    assert!(
        calls.contains(&format!("read 0x10000 0x{installed:x}")),
        "the installed app read back: {calls:?}"
    );
    let prev = sha_hex(&img020().0);
    assert!(
        w.stored().contains(&format!("{prev}.bin")),
        "{:?}",
        w.stored()
    );
    assert_eq!(w.record(KB).unwrap()["previous_sha256"], json!(prev));
    assert_eq!(
        w.awake.held.load(Ordering::SeqCst),
        1,
        "the computer is kept awake"
    );
    gate.open();
    w.stage(Stage::Restarting).await;
    w.boots("0.3.0", B030);
    assert_eq!(outcome(&w.finished().await), Some(Outcome::Updated));
    assert_eq!(w.awake.held.load(Ordering::SeqCst), 0);
    assert_eq!(w.awake.holds.load(Ordering::SeqCst), 1);
    // the store keeps the keyboard's target and previous image, nothing else
    let target = sha_hex(&img030().0);
    let mut want = vec![
        format!("{prev}.bin"),
        format!("{prev}.json"),
        format!("{target}.bin"),
        format!("{target}.json"),
    ];
    want.sort();
    assert_eq!(w.stored(), want);
    w.shutdown().await;
}

/// `stopped` / `other_build`: the keyboard links with another build.
#[tokio::test(start_paused = true)]
async fn stopped_other_build() {
    let w = World::new(Setup::default()).await;
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.flash_mode(Duration::from_secs(1)).await;
    w.stage(Stage::Restarting).await;
    w.boots("0.3.0", B030_STRAY);
    let s = w.finished().await;
    assert_like(
        &serde_json::to_value(&s).unwrap(),
        &fixture("ipc_fw_status_stopped_other_build.json")["result"],
        "other_build",
    );
    assert!(w.problems().is_empty(), "other_build sets no problem");
    w.shutdown().await;
}

/// `stopped` / `not_started`: no link within 30 s, the replug request, 60 s more; `fw.unconfirmed`.
#[tokio::test(start_paused = true)]
async fn stopped_not_started_after_the_replug_request() {
    let w = World::new(Setup::default()).await;
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.flash_mode(Duration::from_secs(1)).await;
    w.stage(Stage::Restarting).await;
    let t0 = tokio::time::Instant::now();
    let s = w
        .until("replug", |s| {
            s.job
                .as_ref()
                .is_some_and(|j| j.waiting_for == Some(WaitingFor::Replug))
        })
        .await;
    assert_like(
        &serde_json::to_value(&s).unwrap(),
        &fixture("ipc_fw_status_restarting_replug.json")["result"],
        "replug",
    );
    assert!(t0.elapsed() >= Duration::from_secs(30));
    let s = w.finished().await;
    assert!(t0.elapsed() >= Duration::from_secs(90));
    assert_like(
        &serde_json::to_value(&s).unwrap(),
        &fixture("ipc_fw_status_stopped_not_started.json")["result"],
        "not_started",
    );
    assert_eq!(w.problems(), ["fw.unconfirmed"]);
    let p = w.problem("fw.unconfirmed").unwrap();
    assert_eq!(
        p.detail,
        "The keyboard did not start m80fw 0.3.0 after the update. Write it again or put back the previous firmware on the Device page."
    );
    w.shutdown().await;
}

/// `stopped` / `unconfirmed`: linked with the new build, then a new `boot_id` before `boot_count` 0; the previous
/// image is kept, so "Put back" is offered; `fw.unconfirmed`. Then "Write it again" sends the `recovery` source
/// (available while that journal is unresolved) and "Put back" the `previous` one.
#[tokio::test(start_paused = true)]
async fn stopped_unconfirmed_then_recovery_and_put_back() {
    let w = World::new(Setup::default()).await;
    w.kb.boot_count(Some(1));
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.flash_mode(Duration::from_secs(1)).await;
    w.stage(Stage::Restarting).await;
    w.boots("0.3.0", B030);
    w.stage(Stage::Confirming).await;
    tokio::time::sleep(Duration::from_secs(18)).await;
    w.kb.current().unwrap().restart(); // restarted by itself
    let s = w.finished().await;
    assert_like(
        &serde_json::to_value(&s).unwrap(),
        &fixture("ipc_fw_status_stopped_unconfirmed.json")["result"],
        "unconfirmed",
    );
    assert_eq!(w.problems(), ["fw.unconfirmed"]);
    assert_eq!(
        w.problem("fw.unconfirmed").unwrap().detail,
        fixture("problem_cases.json")["examples"]["fw.unconfirmed"]["detail"]
    );
    let j = w.journal().unwrap();
    assert_eq!(
        (j["stage"].as_str(), j["resolved"].as_bool()),
        (Some("written"), Some(false))
    );
    // "Write it again": the last job's target, verdict reinstall
    let c = w.check(json!({"kind": "recovery"})).await;
    assert_eq!(c["verdict"], "reinstall");
    assert_eq!(c["image"]["version"], "0.3.0");
    assert_eq!(c["image"]["source"], "recovery");
    // "Put back m80fw 0.2.0": older, with the caution notes
    let p = w.check(json!({"kind": "previous"})).await;
    assert_eq!(p["verdict"], "older");
    assert_eq!(p["notes"], json!(["older", "settings_may_reset"]));
    let e = w
        .call("fw.start", json!({"source": {"kind": "previous"}, "confirm": {"sha256": p["image"]["sha256"], "device_id": KB}}))
        .await
        .unwrap_err();
    assert_eq!(e["data"]["refusals"][0]["kind"], "older");
    w.kb.boot_count(None);
    w.start(json!({"kind": "previous"}), json!({"allow_older": true}))
        .await;
    let gate = w.gate("write");
    w.flash_mode(Duration::from_secs(1)).await;
    w.reach(&gate).await;
    assert!(
        w.problems().is_empty(),
        "a later job to that keyboard reached writing: fw.unconfirmed cleared"
    );
    gate.open();
    w.stage(Stage::Restarting).await;
    w.boots("0.2.0", B020);
    let s = w.finished().await;
    assert_eq!(result_kind(&s).as_deref(), Some("updated"));
    assert_eq!(s.job.as_ref().unwrap().target.version, "0.2.0");
    w.shutdown().await;
}

/// `stopped` / `unconfirmed_no_previous`: no previous image kept (the installed app's build is not the one the
/// keyboard reported), `boot_count` not 0 within 45 s.
#[tokio::test(start_paused = true)]
async fn stopped_unconfirmed_no_previous_after_45_s() {
    let w = World::new(Setup {
        installed: image("0.2.0", "aaaaaaaaaaaaaaaa", 1000).0,
        ..Setup::default()
    })
    .await;
    w.kb.boot_count(Some(2));
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.flash_mode(Duration::from_secs(1)).await;
    w.stage(Stage::Restarting).await;
    w.boots("0.3.0", B030);
    w.stage(Stage::Confirming).await;
    let t0 = tokio::time::Instant::now();
    let s = w.finished().await;
    assert!(t0.elapsed() >= Duration::from_secs(44));
    assert_like(
        &serde_json::to_value(&s).unwrap(),
        &fixture("ipc_fw_status_stopped_unconfirmed_no_previous.json")["result"],
        "unconfirmed_no_previous",
    );
    assert!(w
        .problem("fw.unconfirmed")
        .unwrap()
        .detail
        .contains("Unplug the keyboard and plug it in."));
    w.shutdown().await;
}

/// Another program holds the console: `not_flashed` / `port_busy`, nothing written.
#[tokio::test(start_paused = true)]
async fn port_busy() {
    let w = World::new(Setup::default()).await;
    w.bus.hold(CONSOLE_PATH);
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.flash_mode(Duration::from_secs(1)).await;
    let s = w.finished().await;
    assert_like(
        &serde_json::to_value(&s).unwrap(),
        &fixture("ipc_fw_status_not_flashed_port_busy.json")["result"],
        "port_busy",
    );
    assert_eq!(w.chips.connects.load(Ordering::SeqCst), 0);
    w.shutdown().await;
}

/// The catch's tries that do not catch wait for "Try again" with their reason; 10 minutes without an answer end the
/// job `not_flashed` / `timed_out`.
#[tokio::test(start_paused = true)]
async fn the_catch_waits_for_try_again_and_times_out_after_ten_minutes() {
    let w = World::new(Setup::linked("0.1.0", B010)).await;
    let id = w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.stage(Stage::Catch).await;
    // still plugged in after 120 s of "Unplug"
    let s = w
        .until("still plugged", |s| {
            s.job
                .as_ref()
                .is_some_and(|j| j.waiting_for == Some(WaitingFor::Retry))
        })
        .await;
    // the fixture's job is a 0.2.0 keyboard's on the catch route; here 0.1.0 takes it: its catch members compared
    let want = fixture("ipc_fw_status_catch_retry_still_plugged.json")["result"]["job"].clone();
    let have = serde_json::to_value(s.job.as_ref().unwrap()).unwrap();
    for k in ["stage", "route", "waiting_for", "attempt", "cancellable"] {
        assert_eq!(have[k], want[k], "{k}");
    }
    assert_like(
        &have["retry_reason"],
        &want["retry_reason"],
        "still plugged",
    );
    // try again: unplugged, but nothing appears within 60 s
    w.call("fw.retry", json!({"job_id": id})).await.unwrap();
    w.kb.set(None);
    w.bus.unplug();
    let s = w
        .until("never appeared", |s| {
            s.job.as_ref().is_some_and(|j| {
                j.retry_reason
                    .as_ref()
                    .is_some_and(|r| r.kind == "catch_never_appeared")
            })
        })
        .await;
    let want = fixture("ipc_fw_status_catch_retry_never_appeared.json")["result"]["job"].clone();
    let have = serde_json::to_value(s.job.as_ref().unwrap()).unwrap();
    for k in ["stage", "route", "waiting_for", "cancellable"] {
        assert_eq!(have[k], want[k], "{k}");
    }
    assert_eq!(have["attempt"], 2);
    assert_like(
        &have["retry_reason"],
        &want["retry_reason"],
        "never appeared",
    );
    assert_eq!(
        w.call("fw.retry", json!({"job_id": 99})).await.unwrap_err()["data"]["kind"],
        "no_job"
    );
    let t0 = tokio::time::Instant::now();
    let s = w.finished().await;
    assert!(t0.elapsed() >= Duration::from_secs(600));
    assert_eq!(result_kind(&s).as_deref(), Some("timed_out"));
    assert_eq!(s.job.as_ref().unwrap().attempt, 2);
    assert_eq!(
        w.call("fw.retry", json!({"job_id": id})).await.unwrap_err()["data"]["kind"],
        "bad_state"
    );
    w.shutdown().await;
}

/// A try whose chip does not answer the sync waits for "Try again" (`catch_sync_failed`); nothing written.
#[tokio::test(start_paused = true)]
async fn the_catch_sync_failed() {
    let w = World::new(Setup::linked("0.1.0", B010)).await;
    w.chips
        .put(FakeChip::unit(KB, &img010().0).with(Fault::NoSync));
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.stage(Stage::Catch).await;
    w.kb.set(None);
    w.bus.unplug();
    w.until("plug in", |s| {
        s.job
            .as_ref()
            .is_some_and(|j| j.waiting_for == Some(WaitingFor::PlugIn))
    })
    .await;
    w.bus.console();
    let s = w
        .until("sync failed", |s| {
            s.job.as_ref().is_some_and(|j| {
                j.retry_reason
                    .as_ref()
                    .is_some_and(|r| r.kind == "catch_sync_failed")
            })
        })
        .await;
    let r = s.job.as_ref().unwrap().retry_reason.clone().unwrap();
    assert_eq!(r.text, "The keyboard did not answer.");
    assert!(!w
        .chips
        .chip()
        .calls()
        .iter()
        .any(|c| c.starts_with("write_region")));
    w.shutdown().await;
}

/// A new job replaces an unresolved journal only once it reaches `writing`: a job that ends before (cancelled)
/// leaves the pending recovery as it was; one that writes takes the journal.
#[tokio::test(start_paused = true)]
async fn a_new_job_replaces_an_unresolved_journal_only_once_it_reaches_writing() {
    let (target, _) = img030();
    let mut j = fixture("journal_write_interrupted.json");
    j["target"]["sha256"] = json!(sha_hex(&target));
    let w = World::new(Setup {
        journal: Some(j.clone()),
        stored: vec![img030()],
        ..Setup::console("0.2.0", B020)
    })
    .await;
    assert_eq!(w.problems(), ["fw.recovery"]);
    let id = w.start(json!({"kind": "bundled"}), Value::Null).await;
    assert_eq!(id, 8, "the journal keeps the last job id");
    w.stage(Stage::Entering).await;
    let s = w.call("fw.cancel", json!({"job_id": id})).await.unwrap();
    assert_eq!(
        s["job"]["result"]["reason"]["kind"],
        "cancelled_in_flash_mode"
    );
    assert_eq!(
        w.journal().unwrap()["job_id"],
        7,
        "the unresolved journal is untouched"
    );
    assert_eq!(w.journal().unwrap()["result"]["kind"], "write_lost");
    assert!(s["recovery"].is_object(), "the pending recovery stays");
    assert_eq!(w.problems(), ["fw.recovery"]);
    assert!(
        w.stored().contains(&format!("{}.bin", sha_hex(&target))),
        "the journal's target stays in the store"
    );
    // "Write it again" reaches writing: the journal is the new job's from then on
    let gate = w.gate("write");
    let id = w.start(json!({"kind": "recovery"}), Value::Null).await;
    w.reach(&gate).await;
    let jr = w.journal().unwrap();
    assert_eq!(
        (jr["job_id"].as_u64(), jr["stage"].as_str()),
        (Some(id), Some("writing"))
    );
    assert_eq!(
        w.problems(),
        ["fw.recovery"],
        "cleared only by a verified write"
    );
    gate.open();
    w.stage(Stage::Restarting).await;
    assert!(w.problems().is_empty(), "the write verified");
    w.boots("0.3.0", B030);
    assert_eq!(outcome(&w.finished().await), Some(Outcome::Updated));
    w.shutdown().await;
}

/// A stop from a terminal mid-write (`m80d stop`, a crash) ends the job with the service; the journal says
/// `writing`, and the next start shows `write_interrupted` / `ended_while_writing` and sets `fw.recovery`.
#[tokio::test(start_paused = true)]
async fn a_stop_mid_write_is_an_interruption_the_journal_recovers_from() {
    let w = World::new(Setup::default()).await;
    let gate = w.gate("write");
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.flash_mode(Duration::from_secs(1)).await;
    w.reach(&gate).await;
    assert_eq!(w.journal().unwrap()["stage"], "writing");
    let w = w.reopen().await;
    let s = w.status().await;
    assert_eq!(result_kind(&s).as_deref(), Some("ended_while_writing"));
    assert_eq!(outcome(&s), Some(Outcome::WriteInterrupted));
    assert!(s.recovery.is_some());
    assert_eq!(w.problems(), ["fw.recovery"]);
    // the old job's write ends now: it writes nothing more (the service it belonged to has ended)
    gate.open();
    tokio::time::sleep(Duration::from_secs(5)).await;
    let j = w.journal().unwrap();
    assert_eq!(j["result"]["kind"], "ended_while_writing");
    assert_eq!(j["stage"], "writing");
    assert_eq!(
        w.check(json!({"kind": "recovery"})).await["verdict"],
        json!(Verdict::Reinstall)
    );
    w.shutdown().await;
}
