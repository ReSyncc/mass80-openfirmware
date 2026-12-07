//! Every `fixtures/scenarios.json` sequence against a fake world on tokio's paused clock (in-memory
//! services, a recording m80d): the state, `restarts.recent` and `gave_up` after each step; the
//! `app_service_state_*.json` snapshots on the way; the crash loop's `m80d stop` on macOS; the
//! Windows/Linux starts through `spawn_detached`.

mod support;

use std::time::Duration;

use m80_ui_lib::lifecycle::{ExitInfo, Platform};
use serde_json::{json, Value};
use support::*;
use tokio::time::Instant;

/// `(event, state, recent, gave_up)` of every step of a scenario.
fn expected(name: &str) -> Vec<(String, String, u64, bool)> {
    fixture("scenarios.json")[name]
        .as_array()
        .unwrap_or_else(|| panic!("no scenario {name}"))
        .iter()
        .map(|s| {
            (
                s["event"].as_str().unwrap().to_owned(),
                s["state"].as_str().unwrap().to_owned(),
                s["recent"].as_u64().unwrap(),
                s["gave_up"].as_bool().unwrap(),
            )
        })
        .collect()
}

fn got(r: &Rig) -> Vec<(String, String, u64, bool)> {
    r.history()
        .into_iter()
        .map(|t| {
            (
                t.event.to_owned(),
                t.to.as_str().to_owned(),
                u64::from(t.recent),
                t.gave_up,
            )
        })
        .collect()
}

fn check(r: &Rig, name: &str) {
    assert_eq!(got(r), expected(name), "scenario {name}");
    // Every step is a row of transitions.json.
    let rows = fixture("transitions.json")["transitions"].clone();
    for t in r.history().iter().skip(1) {
        let from = t.from.unwrap().as_str();
        assert!(
            rows.as_array()
                .unwrap()
                .iter()
                .any(|row| row["from"] == from
                    && row["event"] == t.event
                    && row["to"] == t.to.as_str()),
            "{name}: {from} --{}--> {} is not in transitions.json",
            t.event,
            t.to.as_str()
        );
    }
}

fn assert_state_fixture(r: &Rig, name: &str) {
    assert_eq!(
        r.snapshot(),
        state_fixture(name),
        "app_service_state_{name}.json"
    );
}

fn config_invalid_record() -> Value {
    fixture("exit_record_config_invalid.json")
}

/// The m80:connection flag is true exactly while running.
fn assert_connected_iff_running(r: &Rig) {
    assert_eq!(
        r.bridge.connection_state()["connected"] == json!(true),
        r.state_name() == "running",
        "connection vs state {}",
        r.state_name()
    );
}

#[tokio::test(start_paused = true)]
async fn app_start_running() {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::own(51515));
    r.run();
    r.until_state("running", 5.0).await;
    check(&r, "app_start_running");
    assert_state_fixture(&r, "running");
    assert_connected_iff_running(&r);
    // The handshake was the first status; no m80d start.
    assert!(r.world.calls_of("start").is_empty());
    // checking → running within 100 ms is one `m80:service` event: the last state.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let ev = r.rec.of("m80:service");
    assert!(!ev.is_empty());
    assert!(ev.iter().all(|e| e["state"] == "running"), "{ev:?}");
}

#[tokio::test(start_paused = true)]
async fn checking_is_the_first_state() {
    let mut r = Rig::macos();
    r.world.with(|w| w.hold_dial = true);
    r.run();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(r.state_name(), "checking");
    assert_state_fixture(&r, "checking");
}

#[tokio::test(start_paused = true)]
async fn app_start_autostart() {
    let mut r = Rig::macos();
    r.world.with(|w| {
        w.on_start = OnStart::Up {
            how: "login_item",
            after: Duration::from_millis(600),
            spec: ServiceSpec::own(51515),
        }
    });
    r.run();
    r.until_state("running", 15.0).await;
    check(&r, "app_start_autostart");
    // macOS starts through `m80d start --json`.
    assert_eq!(r.world.calls_of("start"), vec![vec!["start", "--json"]]);
    assert!(r.world.with(|w| w.spawns.is_empty()));
    assert_state_fixture(&r, "running");
}

#[tokio::test(start_paused = true)]
async fn app_start_config_invalid() {
    let mut r = Rig::macos();
    r.world.with(|w| {
        w.on_start = OnStart::Fail {
            how: "login_item",
            record: config_invalid_record(),
            last_exit: json!({"code": 4}),
        };
        w.config = cli("cli_diagnose_config_invalid.json")["config"].clone();
    });
    let base = Instant::now();
    r.run();
    r.until_state("failed_to_start", 15.0).await;
    assert_state_fixture(&r, "failed_to_start_config");

    // launchd retries (ThrottleInterval 10 s) and fails again, twice.
    at(base, 11.2).await;
    r.world
        .failed_again(config_invalid_record(), 4250, json!({"code": 4}));
    r.until("ended_again", 10.0, |r| r.history().len() == 4)
        .await;
    at(base, 21.2).await;
    r.world
        .failed_again(config_invalid_record(), 4251, json!({"code": 4}));
    r.until("ended_again_limit", 10.0, |r| r.history().len() == 5)
        .await;
    // The app gives up: `m80d stop` (launchctl bootout) so launchd stops retrying.
    r.until("m80d stop", 5.0, |r| !r.world.calls_of("stop").is_empty())
        .await;
    assert!(r.sup.state().restarts.gave_up);

    // The user fixes the config and presses Start.
    at(base, 40.0).await;
    r.world.with(|w| {
        w.config = cli("cli_diagnose_running.json")["config"].clone();
        w.on_start = OnStart::Up {
            how: "login_item",
            after: Duration::from_millis(500),
            spec: ServiceSpec::own(51515),
        };
    });
    let s = r.sup.start().await;
    assert_eq!(s.state.as_str(), "running");
    check(&r, "app_start_config_invalid");
}

#[tokio::test(start_paused = true)]
async fn crash_and_recover() {
    let mut r = Rig::macos();
    r.world
        .with(|w| w.exit_record = fixture("exit_record_stopped.json"));
    r.world.up(ServiceSpec::own(51515));
    let base = Instant::now();
    r.run();
    r.until_state("running", 5.0).await;
    at(base, 60.0).await;
    r.world.crash(11);
    r.until_state("restarting", 5.0).await;
    assert_state_fixture(&r, "restarting");
    assert_connected_iff_running(&r);
    // launchd brings it back by itself.
    at(base, 61.0).await;
    r.world.up(ServiceSpec::own(51990));
    r.until_state("running", 5.0).await;
    check(&r, "crash_and_recover");
    assert_state_fixture(&r, "running_after_crash");
    // launchd restarted it: the app did not run m80d start.
    assert!(r.world.calls_of("start").is_empty());
    // The `m80:service` event while restarting (fixtures/event_m80_service.json).
    let ev = r.rec.of("m80:service");
    let restarting = ev
        .iter()
        .find(|e| e["state"] == "restarting")
        .expect("a restarting event");
    assert_eq!(
        r.normalise(restarting.clone()),
        norm(fixture("event_m80_service.json"), M80D_FIX)
    );
}

#[tokio::test(start_paused = true)]
async fn macos_relaunch_runs_m80d_start_when_launchd_does_not() {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::own(51515));
    r.world.with(|w| {
        w.on_start = OnStart::Up {
            how: "login_item",
            after: Duration::from_millis(300),
            spec: ServiceSpec::own(51990),
        }
    });
    let base = Instant::now();
    r.run();
    r.until_state("running", 5.0).await;
    at(base, 10.0).await;
    r.world.crash(11);
    r.until_state("restarting", 5.0).await;
    // Up to 15 s for launchd, then the app's own `m80d start`.
    at(base, 24.0).await;
    assert!(r.world.calls_of("start").is_empty());
    r.until_state("running", 15.0).await;
    assert_eq!(r.world.calls_of("start"), vec![vec!["start", "--json"]]);
    assert!(Instant::now() >= base + Duration::from_secs(25));
}

/// The crash loop: three unexpected ends within 60 s and the app stops restarting.
#[tokio::test(start_paused = true)]
async fn crash_loop() {
    let mut r = Rig::macos();
    r.world
        .with(|w| w.exit_record = fixture("exit_record_stopped.json"));
    r.world.up(ServiceSpec::own(51515));
    let base = Instant::now();
    r.run();
    r.until_state("running", 5.0).await;
    for (t_crash, next_pid) in [(10.0, 51990), (30.0, 52200)] {
        at(base, t_crash).await;
        r.world.crash(11);
        r.until_state("restarting", 5.0).await;
        at(base, t_crash + 1.0).await;
        r.world.up(ServiceSpec::own(next_pid));
        r.until_state("running", 5.0).await;
    }
    at(base, 50.0).await;
    r.world.crash(11);
    r.until_state("crashed", 5.0).await;
    assert_state_fixture(&r, "crashed_gave_up");
    // macOS: launchd's job is unloaded so it stops retrying.
    r.until("m80d stop", 5.0, |r| !r.world.calls_of("stop").is_empty())
        .await;
    assert_eq!(r.world.calls_of("stop")[0][..2], ["stop", "--json"]);
    // No restart while gave_up.
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(r.state_name(), "crashed");
    assert!(r.world.calls_of("start").is_empty());

    at(base, 120.0).await;
    r.world.with(|w| {
        w.on_start = OnStart::Up {
            how: "login_item",
            after: Duration::from_millis(500),
            spec: ServiceSpec::own(52300),
        }
    });
    let s = r.sup.start().await;
    assert_eq!(s.state.as_str(), "running");
    check(&r, "crash_loop");
}

#[tokio::test(start_paused = true)]
async fn crashes_far_apart() {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::own(51515));
    let base = Instant::now();
    r.run();
    r.until_state("running", 5.0).await;
    for (t, pid) in [(10.0, 51990), (50.0, 52000), (80.0, 52010)] {
        at(base, t).await;
        r.world.crash(11);
        r.until_state("restarting", 5.0).await;
        at(base, t + 1.0).await;
        r.world.up(ServiceSpec::own(pid));
        r.until_state("running", 5.0).await;
    }
    check(&r, "crashes_far_apart");
}

#[tokio::test(start_paused = true)]
async fn stop_then_start() {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::own(51515));
    let base = Instant::now();
    r.run();
    r.until_state("running", 5.0).await;
    at(base, 30.0).await;
    let s = r.sup.stop().await;
    assert_eq!(s.state.as_str(), "stopped");
    assert_state_fixture(&r, "stopped_by_user");
    assert_eq!(
        r.normalise(serde_json::to_value(&s).unwrap()),
        norm(fixture("app_stop_service.json")["result"].clone(), M80D_FIX)
    );
    assert_connected_iff_running(&r);
    // Nothing restarts it.
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert_eq!(r.state_name(), "stopped");

    at(base, 60.0).await;
    r.world.with(|w| {
        w.on_start = OnStart::Up {
            how: "login_item",
            after: Duration::from_millis(500),
            spec: ServiceSpec::own(51515),
        }
    });
    let s = r.sup.start().await;
    assert_eq!(
        r.normalise(serde_json::to_value(&s).unwrap()),
        norm(
            fixture("app_start_service.json")["result"].clone(),
            M80D_FIX
        )
    );
    check(&r, "stop_then_start");
}

#[tokio::test(start_paused = true)]
async fn elsewhere_stopped_by_its_owner() {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::elsewhere(6100));
    let base = Instant::now();
    r.run();
    r.until_state("running", 5.0).await;
    assert_state_fixture(&r, "running_elsewhere");
    // A service from elsewhere is left alone: no Stop, no Restart.
    let before = r.world.calls().len();
    assert_eq!(r.sup.stop().await.state.as_str(), "running");
    assert_eq!(r.sup.restart().await.state.as_str(), "running");
    assert!(r.world.calls()[before..]
        .iter()
        .all(|c| c[0] != "stop" && c[0] != "start"));
    at(base, 30.0).await;
    r.world.stop_normally();
    r.until_state("stopped", 5.0).await;
    check(&r, "elsewhere_stopped_by_its_owner");
    assert_eq!(
        r.sup.state().reason.unwrap().text,
        "The service was stopped outside the app."
    );
    // And the app does not start its own.
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert!(r.world.calls_of("start").is_empty());
}

#[tokio::test(start_paused = true)]
async fn elsewhere_crashed() {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::elsewhere(6100));
    let base = Instant::now();
    r.run();
    r.until_state("running", 5.0).await;
    at(base, 30.0).await;
    r.world.crash(11);
    r.until_state("crashed", 5.0).await;
    check(&r, "elsewhere_crashed");
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert!(r.world.calls_of("start").is_empty());
}

#[tokio::test(start_paused = true)]
async fn wrong_version_own_restart() {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::own(51515).api(2, "0.9.0"));
    let base = Instant::now();
    r.run();
    r.until_state("wrong_version", 5.0).await;
    assert_state_fixture(&r, "wrong_version_own");
    // Not driven: every passthrough answers service_down, m80:connection stays false.
    assert!(matches!(
        r.bridge.rpc("power.get", None).await,
        Err(m80_ui_lib::bridge::UiError::ServiceDown { .. })
    ));
    assert!(r.rec.connection_flags().iter().all(|c| !c));
    at(base, 5.0).await;
    r.world.with(|w| {
        w.on_start = OnStart::Up {
            how: "login_item",
            after: Duration::from_secs(2),
            spec: ServiceSpec::own(51990),
        }
    });
    let s = r.sup.restart().await;
    assert_eq!(s.state.as_str(), "running");
    assert_eq!(
        r.normalise(serde_json::to_value(&s).unwrap())["state"],
        norm(
            fixture("app_restart_service.json")["result"].clone(),
            M80D_FIX
        )["state"]
    );
    // Restart is `m80d stop`, then `m80d start`.
    let order: Vec<String> = r
        .world
        .calls()
        .into_iter()
        .map(|c| c[0].clone())
        .filter(|c| c == "stop" || c == "start")
        .collect();
    assert_eq!(order, ["stop", "start"]);
    check(&r, "wrong_version_own_restart");
}

#[tokio::test(start_paused = true)]
async fn wrong_version_elsewhere_goes_away() {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::elsewhere(6100).api(2, "0.9.0"));
    let base = Instant::now();
    r.run();
    r.until_state("wrong_version", 5.0).await;
    assert_state_fixture(&r, "wrong_version_elsewhere");
    // Elsewhere: left alone (no Restart).
    assert_eq!(r.sup.restart().await.state.as_str(), "wrong_version");
    r.world.with(|w| {
        w.on_start = OnStart::Up {
            how: "session",
            after: Duration::from_millis(500),
            spec: ServiceSpec::own(51515),
        }
    });
    at(base, 40.0).await;
    r.world.crash(15);
    r.until_state("running", 20.0).await;
    check(&r, "wrong_version_elsewhere_goes_away");
}

async fn not_responding(r: &mut Rig, base: Instant) {
    r.world.up(ServiceSpec::own(51515));
    r.run();
    r.until_state("running", 5.0).await;
    at(base, 15.0).await;
    r.world.set_answering(false);
    // A miss is known 5 s after a probe; two in a row.
    r.until_state("not_responding", 30.0).await;
    assert!(Instant::now() >= base + Duration::from_secs(30));
    assert_state_fixture(r, "not_responding");
    assert_connected_iff_running(r);
}

#[tokio::test(start_paused = true)]
async fn not_responding_recovers() {
    let mut r = Rig::macos();
    let base = Instant::now();
    not_responding(&mut r, base).await;
    r.world.set_answering(true);
    r.until_state("running", 15.0).await;
    assert_connected_iff_running(&r);
    check(&r, "not_responding_recovers");
}

#[tokio::test(start_paused = true)]
async fn not_responding_restart() {
    let mut r = Rig::macos();
    let base = Instant::now();
    not_responding(&mut r, base).await;
    at(base, 40.0).await;
    r.world.with(|w| {
        w.on_start = OnStart::Up {
            how: "login_item",
            after: Duration::from_secs(1),
            spec: ServiceSpec::own(51990),
        }
    });
    let s = r.sup.restart().await;
    assert_eq!(s.state.as_str(), "running");
    check(&r, "not_responding_restart");
}

/// A crash counted, then the user's Restart: the count starts again (Restart resets it as Start does;
/// maintainer 2026-11-14, `transitions.json` `resetting_events`).
#[tokio::test(start_paused = true)]
async fn restart_resets_the_count() {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::own(51515));
    let base = Instant::now();
    r.run();
    r.until_state("running", 5.0).await;
    at(base, 10.0).await;
    r.world.crash(11);
    r.until_state("restarting", 5.0).await;
    at(base, 11.0).await;
    r.world.up(ServiceSpec::own(51990));
    r.until_state("running", 5.0).await;
    assert_eq!(r.sup.state().restarts.recent, 1);
    at(base, 20.0).await;
    r.world.with(|w| {
        w.on_start = OnStart::Up {
            how: "login_item",
            after: Duration::from_secs(1),
            spec: ServiceSpec::own(52000),
        }
    });
    let s = r.sup.restart().await;
    assert_eq!(s.state.as_str(), "running");
    assert_eq!(s.restarts.recent, 0);
    check(&r, "restart_resets_the_count");
}

#[tokio::test(start_paused = true)]
async fn no_m80d() {
    let mut r = Rig::new(RigOpts {
        m80d: false,
        ..RigOpts::new(Platform::Macos)
    });
    r.run();
    r.until_state("failed_to_start", 5.0).await;
    check(&r, "no_m80d");
    assert_state_fixture(&r, "failed_to_start_not_found");
    // No m80d: no first-run marker either.
    assert!(!r.env.state_file().exists());
    // "Try again" with still no m80d: failed again (not_found).
    let s = r.sup.start().await;
    assert_eq!(s.state.as_str(), "failed_to_start");
    assert_eq!(
        serde_json::to_value(s.reason.unwrap().kind).unwrap(),
        "not_found"
    );
}

#[tokio::test(start_paused = true)]
async fn no_answer() {
    let mut r = Rig::macos();
    r.world
        .with(|w| w.on_start = OnStart::Silent { how: "login_item" });
    let base = Instant::now();
    r.run();
    r.until_state("starting", 5.0).await;
    at(base, 2.0).await;
    assert_state_fixture(&r, "starting");
    r.until_state("failed_to_start", 15.0).await;
    // 10 s after the start was issued.
    assert!(Instant::now() >= base + Duration::from_secs(10));
    check(&r, "no_answer");
    assert_eq!(
        r.sup.state().reason.unwrap().text,
        "The service started but did not answer within 10 seconds."
    );
}

#[tokio::test(start_paused = true)]
async fn no_answer_names_a_live_process() {
    let mut r = Rig::macos();
    r.world
        .with(|w| w.on_start = OnStart::Silent { how: "login_item" });
    r.run();
    r.until_state("starting", 5.0).await;
    // launchd runs it, but it listens somewhere else.
    r.world.with(|w| w.launchd["pid"] = json!(4300));
    r.until_state("failed_to_start", 15.0).await;
    let reason = r.sup.state().reason.unwrap();
    assert_eq!(
        reason.detail.as_deref(),
        Some(
            format!(
                "It runs as process 4300 but does not answer at {SOCKET_FIX}. Check [ipc] path in {CONFIG_FIX}."
            )
            .as_str()
        )
    );
}

#[tokio::test(start_paused = true)]
async fn running_update_offers_the_restart() {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::own(51515).version("0.1.0"));
    r.run();
    r.until_state("running", 5.0).await;
    assert_state_fixture(&r, "running_update");
}

#[tokio::test(start_paused = true)]
async fn first_run_enables_start_at_login_and_starts() {
    let mut r = Rig::macos();
    r.world.with(|w| {
        w.login_item = cli("cli_login_item_status_off.json");
        w.on_start = OnStart::Up {
            how: "login_item",
            after: Duration::from_millis(400),
            spec: ServiceSpec::own(51515),
        };
    });
    r.run();
    r.until_state("running", 15.0).await;
    assert_state_fixture(&r, "running_first_run");
    // The marker first, then the login item, then the start through it.
    let li: Vec<Vec<String>> = r
        .world
        .calls()
        .into_iter()
        .filter(|c| c[0] == "login-item" || c[0] == "start")
        .collect();
    assert_eq!(
        li,
        vec![
            vec!["login-item", "status", "--json"],
            vec!["login-item", "on", "--json"],
            vec!["start", "--json"]
        ]
    );
    assert_eq!(r.world.with(|w| w.state_file_at_on.clone()), vec![true]);
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(r.env.state_file()).unwrap()).unwrap();
    assert_eq!(
        norm(file, ""),
        norm(fixture("app_state_file_first_run.json"), "")
    );
    // OK: the notice is acknowledged and stays so.
    let s = r.sup.ack_notice().await;
    assert_eq!(s.notice, None);
    assert_eq!(
        r.normalise(serde_json::to_value(&s).unwrap()),
        norm(fixture("app_ack_notice.json")["result"].clone(), M80D_FIX)
    );
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(r.env.state_file()).unwrap()).unwrap();
    assert_eq!(file["notice"], Value::Null);
}

// ---- Windows and Linux: the bridge spawns the service itself ----------------------------------------------------

fn spawn_args() -> Vec<String> {
    ["run", "--log-file", "default", "--started-by", "app"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn linux_autostart_spawns_detached() {
    let mut r = Rig::new(RigOpts::new(Platform::Linux));
    r.world.with(|w| {
        w.on_spawn = OnSpawn::Up {
            after: Duration::from_millis(500),
            spec: ServiceSpec::spawned(0),
        }
    });
    r.run();
    r.until_state("running", 15.0).await;
    check(&r, "app_start_autostart");
    let spawns = r.world.with(|w| w.spawns.clone());
    assert_eq!(spawns.len(), 1);
    assert_eq!(spawns[0].0, r.m80d);
    assert_eq!(spawns[0].1, spawn_args());
    assert_eq!(spawns[0].2, r.env.spawn_stderr);
    assert!(r.world.calls_of("start").is_empty());
    assert_eq!(serde_json::to_value(r.sup.state().managed).unwrap(), "app");
}

#[tokio::test(start_paused = true)]
async fn linux_crash_and_recover_respawns_after_a_second() {
    let mut r = Rig::new(RigOpts::new(Platform::Linux));
    // The app's own service from an earlier app run (started by the app: `started_by` app).
    r.world.up(ServiceSpec::spawned(5000));
    r.world.with(|w| {
        w.on_spawn = OnSpawn::Up {
            after: Duration::from_millis(200),
            spec: ServiceSpec::spawned(0),
        }
    });
    let base = Instant::now();
    r.run();
    r.until_state("running", 5.0).await;
    at(base, 60.0).await;
    r.world.crash(11);
    r.until_state("restarting", 5.0).await;
    // Not the bridge's child, no exit record: nothing says why.
    let inc = r.sup.state().incident.unwrap();
    assert_eq!(inc.reason.text, "The service stopped without saying why.");
    // Elsewhere than macOS the app starts it again after 1 s.
    at(base, 60.9).await;
    assert!(r.world.with(|w| w.spawns.is_empty()));
    r.until_state("running", 15.0).await;
    check(&r, "crash_and_recover");
    let spawns = r.world.with(|w| w.spawns.clone());
    assert_eq!(spawns.len(), 1);
    assert_eq!(spawns[0].1, spawn_args());
}

#[tokio::test(start_paused = true)]
async fn linux_childs_exit_status_explains_a_crash() {
    let mut r = Rig::new(RigOpts::new(Platform::Linux));
    r.world.with(|w| {
        w.on_spawn = OnSpawn::Up {
            after: Duration::from_millis(200),
            spec: ServiceSpec::spawned(0),
        }
    });
    let base = Instant::now();
    r.run();
    r.until_state("running", 15.0).await;
    at(base, 60.0).await;
    r.world.crash(7);
    r.until_state("restarting", 5.0).await;
    // The child's exit status says why (SIGBUS is 7 on Linux).
    let inc = r.sup.state().incident.unwrap();
    assert_eq!(inc.reason.text, "The service crashed.");
    assert_eq!(
        serde_json::to_value(&inc.reason.exit).unwrap(),
        json!({"signal": 7, "name": "SIGBUS"}),
        "the signal is the details view's, not the sentence's"
    );
    assert_eq!(serde_json::to_value(inc.reason.source).unwrap(), "process");
    r.until_state("running", 15.0).await;
    let events: Vec<&str> = r.history().iter().map(|t| t.event).collect();
    assert_eq!(
        events,
        [
            "boot",
            "connect_failed",
            "connected_ok",
            "lost_own",
            "connected_ok"
        ]
    );
    assert_eq!(r.world.with(|w| w.spawns.len()), 2);
}

#[tokio::test(start_paused = true)]
async fn linux_crash_loop_gives_up_without_m80d_stop() {
    let mut r = Rig::new(RigOpts::new(Platform::Linux));
    r.world.with(|w| {
        w.on_spawn = OnSpawn::Up {
            after: Duration::from_millis(200),
            spec: ServiceSpec::spawned(0),
        }
    });
    let base = Instant::now();
    r.run();
    r.until_state("running", 15.0).await;
    for t in [10.0, 30.0] {
        at(base, t).await;
        r.world.crash(11);
        r.until_state("restarting", 5.0).await;
        r.until_state("running", 15.0).await;
    }
    at(base, 50.0).await;
    r.world.crash(11);
    r.until_state("crashed", 5.0).await;
    assert!(r.sup.state().restarts.gave_up);
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(r.world.calls_of("stop").is_empty());
    assert_eq!(r.world.with(|w| w.spawns.len()), 3);
}

#[tokio::test(start_paused = true)]
async fn linux_child_exit_explains_a_failed_start() {
    let mut r = Rig::new(RigOpts::new(Platform::Linux));
    r.world.with(|w| {
        w.on_spawn = OnSpawn::Exit {
            status: ExitInfo::Code(5),
            record: Some(fixture("exit_record_socket.json")),
        }
    });
    r.run();
    r.until_state("failed_to_start", 15.0).await;
    let reason = r.sup.state().reason.unwrap();
    assert_eq!(serde_json::to_value(reason.kind).unwrap(), "socket");
    assert_eq!(serde_json::to_value(reason.source).unwrap(), "exit_record");
    assert_eq!(r.sup.state().restarts.recent, 1);
}

#[tokio::test(start_paused = true)]
async fn spawn_refused_is_spawn_failed() {
    let mut r = Rig::new(RigOpts::new(Platform::Windows));
    r.world.with(|w| {
        w.on_spawn = OnSpawn::Refuse("Access is denied. (os error 5)".into());
    });
    r.run();
    r.until_state("failed_to_start", 15.0).await;
    assert_eq!(
        r.sup.state().reason.unwrap().text,
        "The service could not be started: Access is denied. (os error 5)."
    );
}

#[tokio::test(start_paused = true)]
async fn windows_spawns_m80d_exe_with_the_same_arguments() {
    let mut r = Rig::new(RigOpts::new(Platform::Windows));
    r.world.with(|w| {
        w.on_spawn = OnSpawn::Up {
            after: Duration::from_millis(200),
            spec: ServiceSpec::spawned(0),
        }
    });
    r.run();
    r.until_state("running", 15.0).await;
    let spawns = r.world.with(|w| w.spawns.clone());
    assert!(spawns[0].0.ends_with("m80d.exe"));
    assert_eq!(spawns[0].1, spawn_args());
}

// ---- the m80d start errors ----------------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn m80d_start_not_answering_is_no_answer() {
    let mut r = Rig::macos();
    r.world.with(|w| {
        w.on_start = OnStart::Error {
            kind: "not_answering",
            message: format!("the service runs (pid 4300) but does not answer at {SOCKET_FIX}"),
        };
        w.launchd["pid"] = json!(4300);
    });
    r.run();
    r.until_state("failed_to_start", 15.0).await;
    let reason = r.sup.state().reason.unwrap();
    assert_eq!(serde_json::to_value(reason.kind).unwrap(), "no_answer");
    assert!(reason.detail.unwrap().contains("process 4300"));
}

#[tokio::test(start_paused = true)]
async fn m80d_start_spawn_error_is_spawn_failed() {
    let mut r = Rig::macos();
    r.world.with(|w| {
        w.on_start = OnStart::Error {
            kind: "spawn",
            message: "Permission denied (os error 13)".into(),
        }
    });
    r.run();
    r.until_state("failed_to_start", 15.0).await;
    assert_eq!(
        r.sup.state().reason.unwrap().text,
        "The service could not be started: Permission denied (os error 13)."
    );
}

/// The endpoint: `M80D_SOCKET` when set, else `Diagnosis.endpoint` of the app's m80d, else the default.
#[tokio::test(start_paused = true)]
async fn follows_the_endpoint_of_the_apps_m80d() {
    let mut r = Rig::new(RigOpts {
        socket_override: None,
        ..RigOpts::new(Platform::Macos)
    });
    r.world.with(|w| w.endpoint = "mem://configured".into());
    r.world.up(ServiceSpec::own(51515));
    r.run();
    r.until_state("running", 5.0).await;
    check(&r, "app_start_running");
    assert_eq!(r.bridge.endpoint(), "mem://configured");
    assert!(r.world.calls_of("start").is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_override_wins_over_the_m80d_endpoint() {
    let mut r = Rig::macos();
    r.world.with(|w| {
        w.endpoint = SOCKET_FIX.into();
        w.config = cli("cli_diagnose_running.json")["config"].clone();
    });
    r.world.up(ServiceSpec::own(51515));
    r.run();
    r.until_state("running", 5.0).await;
    assert_eq!(r.bridge.endpoint(), SOCKET_FIX);
}

/// m80d reports `launchd: null` on macOS when the label is not loaded (`cli_diagnose_already_running.json`):
/// not loaded, so who manages the service comes from `started_by`, and nothing is read from launchd.
#[tokio::test(start_paused = true)]
async fn macos_launchd_null_is_not_loaded() {
    let mut r = Rig::macos();
    r.world.with(|w| w.launchd = Value::Null);
    r.world.up(ServiceSpec::own(51515));
    r.run();
    r.until_state("running", 5.0).await;
    let s = r.sup.state();
    assert_eq!(serde_json::to_value(s.managed).unwrap(), "login_item");
    assert_eq!(s.incident, None);
    // It crashes: an unexpected end of the app's own service, explained by nothing launchd says.
    r.world.crash(11);
    r.until_state("restarting", 5.0).await;
    let inc = r.sup.state().incident.unwrap();
    assert_eq!(serde_json::to_value(inc.reason.kind).unwrap(), "unknown");
}

/// A control subcommand's usage error has no message: the app still says something.
#[tokio::test(start_paused = true)]
async fn a_usage_error_without_a_message() {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::own(51515));
    r.world
        .with(|w| w.login_on_error = Some(json!({"error": {"kind": "usage"}})));
    r.run();
    r.until_state("running", 5.0).await;
    let e = r.sup.set_login_item(true).await.unwrap_err();
    assert_eq!(
        serde_json::to_value(&e).unwrap(),
        json!({"kind": "internal", "message": "m80d: usage"})
    );
}
