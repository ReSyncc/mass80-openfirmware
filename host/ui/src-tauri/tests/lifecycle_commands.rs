//! Each app command against its `fixtures/app_*.json` (paths substituted, times compared loosely): the
//! login item, the log tail, `reveal` (its path is the bridge's own), Copy details, the notice and the
//! incident (and their state file), the incident found at start, the serialisation of the commands that
//! change something, and a command whose action is not offered.

mod support;

use std::time::Duration;

use m80_ui_lib::bridge::UiError;
use m80_ui_lib::lifecycle::RevealWhat;
use serde_json::{json, Value};
use support::*;
use tokio::time::Instant;

fn result(name: &str) -> Value {
    norm(fixture(name)["result"].clone(), M80D_FIX)
}

fn error(name: &str) -> Value {
    fixture(name)["error"].clone()
}

async fn running_rig() -> Rig {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::own(51515));
    r.run();
    r.until_state("running", 5.0).await;
    r
}

#[tokio::test(start_paused = true)]
async fn login_item_commands() {
    let r = running_rig().await;
    let v = |li| r.normalise(serde_json::to_value(li).unwrap());
    assert_eq!(v(r.sup.login_item().await), result("app_login_item.json"));

    assert_eq!(
        fixture("app_set_login_item_off.json")["args"],
        json!({"enabled": false})
    );
    assert_eq!(
        v(r.sup.set_login_item(false).await.unwrap()),
        result("app_set_login_item_off.json")
    );
    assert_eq!(
        v(r.sup.set_login_item(true).await.unwrap()),
        result("app_set_login_item_on.json")
    );
    assert_eq!(
        v(r.sup.use_this_copy().await.unwrap()),
        result("app_use_this_copy.json")
    );
    assert_eq!(
        r.world.calls_of("login-item")[r.world.calls_of("login-item").len() - 3..],
        [
            vec!["login-item", "off", "--json"],
            vec!["login-item", "on", "--json"],
            vec!["login-item", "repair", "--json"]
        ]
    );
    // m80d reports an error: UiError internal with its message.
    r.world
        .with(|w| w.login_on_error = Some(cli("cli_login_item_error.json")));
    let e = r.sup.set_login_item(true).await.unwrap_err();
    assert_eq!(
        serde_json::to_value(&e).unwrap(),
        error("app_set_login_item_error.json")
    );
    // Turning the switch on or off never loads, starts or stops anything.
    assert!(r.world.calls_of("start").is_empty() && r.world.calls_of("stop").is_empty());
    assert_eq!(r.state_name(), "running");
}

#[tokio::test(start_paused = true)]
async fn login_item_without_m80d_is_unknown() {
    let mut r = Rig::new(RigOpts {
        m80d: false,
        ..RigOpts::new(m80_ui_lib::lifecycle::Platform::Macos)
    });
    r.run();
    r.until_state("failed_to_start", 5.0).await;
    let li = serde_json::to_value(r.sup.login_item().await).unwrap();
    assert_eq!(li["health"], "unknown");
    assert_eq!(li["supported"], true);
    let e = r.sup.set_login_item(true).await.unwrap_err();
    assert!(matches!(e, UiError::Internal { .. }));
    assert!(r.world.calls().is_empty(), "nothing to run");
}

#[tokio::test(start_paused = true)]
async fn service_log_and_its_bounds() {
    let r = running_rig().await;
    let f = fixture("app_service_log.json");
    assert_eq!(f["args"], json!({"lines": 20}));
    let got = serde_json::to_value(r.sup.service_log(Some(20)).await).unwrap();
    assert_eq!(got, f["result"]);
    r.sup.service_log(None).await;
    r.sup.service_log(Some(0)).await;
    r.sup.service_log(Some(9999)).await;
    let asked: Vec<String> = r
        .world
        .calls_of("diagnose")
        .iter()
        .rev()
        .take(4)
        .rev()
        .map(|c| c[3].clone())
        .collect();
    assert_eq!(asked, ["20", "200", "1", "500"]);
}

#[tokio::test(start_paused = true)]
async fn reveal_takes_its_path_from_diagnose() {
    let r = running_rig().await;
    assert_eq!(
        fixture("app_reveal_log.json")["args"],
        json!({"what": "log"})
    );
    assert_eq!(
        r.sup.reveal(RevealWhat::Log).await.unwrap(),
        result("app_reveal_log.json")
    );
    // The config: the file must exist.
    let cfg = r.dir.path().join("config.toml");
    std::fs::write(&cfg, "[stats]\n").unwrap();
    r.world
        .with(|w| w.config["path"] = json!(cfg.display().to_string()));
    assert_eq!(
        fixture("app_reveal_config.json")["args"],
        json!({"what": "config"})
    );
    assert_eq!(
        r.sup.reveal(RevealWhat::Config).await.unwrap(),
        result("app_reveal_config.json")
    );
    assert_eq!(
        r.world.with(|w| w.reveals.clone()),
        vec![std::path::PathBuf::from(LOG_FIX), cfg]
    );
    // No log file: the error; no config file: the error; nothing revealed.
    r.world.with(|w| {
        w.log["exists"] = json!(false);
        w.config["path"] = json!(CONFIG_FIX);
    });
    let e = r.sup.reveal(RevealWhat::Log).await.unwrap_err();
    assert_eq!(
        serde_json::to_value(&e).unwrap(),
        error("app_reveal_error.json")
    );
    let e = r.sup.reveal(RevealWhat::Config).await.unwrap_err();
    assert_eq!(
        serde_json::to_value(&e).unwrap(),
        json!({"kind": "internal", "message": "there is no configuration file"})
    );
    assert_eq!(r.world.with(|w| w.reveals.len()), 2);
    // `what` is all the webview gives: a path is not a `what`.
    assert!(serde_json::from_value::<RevealWhat>(json!("/etc/passwd")).is_err());
    assert!(serde_json::from_value::<RevealWhat>(json!("log")).is_ok());
}

/// Three crashes within a minute: `crashed`, gave up (fixtures' pids 51515, 51990, 52200).
async fn crashed_gave_up(r: &mut Rig) {
    r.world
        .with(|w| w.exit_record = fixture("exit_record_stopped.json"));
    r.world.up(ServiceSpec::own(51515));
    let base = Instant::now();
    r.run();
    r.until_state("running", 5.0).await;
    for (t, next) in [(10.0, Some(51990)), (30.0, Some(52200)), (50.0, None)] {
        at(base, t).await;
        r.world.crash(11);
        match next {
            Some(pid) => {
                r.until_state("restarting", 5.0).await;
                at(base, t + 1.0).await;
                r.world.up(ServiceSpec::own(pid));
                r.until_state("running", 5.0).await;
            }
            None => r.until_state("crashed", 5.0).await,
        }
    }
}

#[tokio::test(start_paused = true)]
async fn service_details_text() {
    let mut r = Rig::macos();
    crashed_gave_up(&mut r).await;
    let text = r.sup.service_details().await["text"]
        .as_str()
        .unwrap()
        .to_owned();
    let want = fixture("app_service_details.json")["result"]["text"]
        .as_str()
        .unwrap()
        .to_owned();
    // Loosely in time and with the fixtures' paths: the `since` number and the app's m80d path.
    let fix = |s: &str| {
        let s = s.replace(&r.m80d.display().to_string(), M80D_FIX);
        let s = s.replace("MASS80 Manager 0.1.0 ", "MASS80 Manager 0.2.0 ");
        s.lines()
            .map(|l| match l.find(" since ") {
                Some(i) if l.starts_with("Service state:") => format!("{} since T", &l[..i]),
                _ => l.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(fix(&text), fix(&want));
    // 50 lines of log asked for.
    assert_eq!(r.world.calls_of("diagnose").last().unwrap()[3], "50");
}

#[tokio::test(start_paused = true)]
async fn dismiss_incident_and_the_state_file() {
    let mut r = Rig::macos();
    r.world.with(|w| {
        w.login_item = cli("cli_login_item_status_off.json");
        w.exit_record = fixture("exit_record_stopped.json");
        w.on_start = OnStart::Up {
            how: "login_item",
            after: Duration::from_millis(300),
            spec: ServiceSpec::own(51515),
        };
    });
    let base = Instant::now();
    r.run();
    r.until_state("running", 15.0).await;
    r.sup.ack_notice().await;
    at(base, 60.0).await;
    r.world.crash(11);
    r.until_state("restarting", 5.0).await;
    at(base, 61.0).await;
    r.world.up(ServiceSpec::own(51990));
    r.until_state("running", 5.0).await;
    let s = r.sup.dismiss_incident().await;
    assert_eq!(s.incident, None);
    assert_eq!(
        r.normalise(serde_json::to_value(&s).unwrap()),
        result("app_dismiss_incident.json")
    );
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(r.env.state_file()).unwrap()).unwrap();
    assert_eq!(
        norm(file, "-"),
        norm(fixture("app_state_file_acknowledged.json"), "-")
    );
}

#[tokio::test(start_paused = true)]
async fn an_incident_found_at_start_until_dismissed() {
    // The previous run ended badly while the app was closed; launchd restarted it (pid 51990).
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::own(51990));
    r.world
        .with(|w| w.launchd["last_exit"] = json!({"signal": 11}));
    r.run();
    r.until_state("running", 5.0).await;
    let inc = serde_json::to_value(r.sup.state().incident).unwrap();
    let want = fixture("app_service_state_running_after_crash.json")["result"]["incident"].clone();
    assert_eq!(inc["at_ms"], Value::Null, "found at start");
    assert_eq!(inc["recovered"], true);
    assert_eq!(inc["reason"], want["reason"]);
    // Wait for the first-run marker, then dismiss.
    r.until("state file", 5.0, |r| r.env.state_file().exists())
        .await;
    r.sup.dismiss_incident().await;
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(r.env.state_file()).unwrap()).unwrap();
    assert_eq!(file["incident_ack_pid"], 51990);

    // The next app start, same run of the service: not shown again.
    let mut r2 = r.next_app_start();
    r2.run();
    r2.until_state("running", 5.0).await;
    assert_eq!(r2.sup.state().incident, None);
}

#[tokio::test(start_paused = true)]
async fn a_sigterm_at_start_is_no_incident() {
    let mut r = Rig::macos();
    r.world.up(ServiceSpec::own(51990));
    r.world
        .with(|w| w.launchd["last_exit"] = json!({"signal": 15}));
    r.run();
    r.until_state("running", 5.0).await;
    assert_eq!(r.sup.state().incident, None);
}

#[tokio::test(start_paused = true)]
async fn commands_that_change_something_run_one_at_a_time() {
    let mut r = Rig::macos();
    r.world
        .with(|w| w.on_start = OnStart::Silent { how: "login_item" });
    r.run();
    r.until_state("failed_to_start", 15.0).await;
    // A Start whose confirmation takes its full 10 s ...
    let s1 = r.sup.clone();
    let start = tokio::spawn(async move { s1.start().await });
    r.until_state("starting", 5.0).await;
    // ... and a login-item change asked for meanwhile waits for it.
    let s2 = r.sup.clone();
    let switch = tokio::spawn(async move { s2.set_login_item(false).await });
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(!switch.is_finished());
    assert!(r.world.calls_of("login-item").iter().all(|c| c[1] != "off"));
    let s = start.await.unwrap();
    assert_eq!(s.state.as_str(), "failed_to_start");
    switch.await.unwrap().unwrap();
    assert!(r.world.calls_of("login-item").iter().any(|c| c[1] == "off"));
    // The failed attempt was counted twice now (the automatic one and the Start), Start reset it first.
    assert_eq!(s.restarts.recent, 1);
}

#[tokio::test(start_paused = true)]
async fn a_command_that_is_not_offered_changes_nothing() {
    let r = running_rig().await;
    let calls = r.world.calls().len();
    // Running: Start is not offered.
    assert_eq!(r.sup.start().await.state.as_str(), "running");
    assert_eq!(r.world.calls().len(), calls);
    // Stopped: Stop and Restart are not offered.
    r.sup.stop().await;
    let calls = r.world.calls().len();
    assert_eq!(r.sup.stop().await.state.as_str(), "stopped");
    assert_eq!(r.sup.restart().await.state.as_str(), "stopped");
    assert!(r.world.calls()[calls..]
        .iter()
        .all(|c| c[0] != "stop" && c[0] != "start"));
}

#[tokio::test(start_paused = true)]
async fn the_passthrough_answers_service_down_while_not_running() {
    let r = running_rig().await;
    assert!(r.bridge.rpc("power.get", None).await.is_ok());
    r.sup.stop().await;
    assert!(matches!(
        r.bridge.rpc("power.get", None).await,
        Err(UiError::ServiceDown { .. })
    ));
    assert_eq!(r.rec.connection_flags(), vec![false, true, false]);
}

#[tokio::test(start_paused = true)]
async fn quitting_the_app_leaves_the_service_running() {
    let r = running_rig().await;
    // The app goes away (its Supervisor task and everything it holds).
    let world = r.world.clone();
    drop(r);
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(world.live_pid(), Some(51515));
    assert!(world.calls_of("stop").is_empty());
}

#[tokio::test(start_paused = true)]
async fn start_service_that_fails() {
    let mut r = Rig::macos();
    r.world.with(|w| {
        w.on_start = OnStart::Fail {
            how: "login_item",
            record: fixture("exit_record_config_invalid.json"),
            last_exit: json!({"code": 4}),
        };
        w.config = cli("cli_diagnose_config_invalid.json")["config"].clone();
    });
    r.run();
    r.until_state("failed_to_start", 15.0).await;
    // "Try again": Start resets the count, the failed attempt counts once.
    let s = r.sup.start().await;
    assert_eq!(
        r.normalise(serde_json::to_value(&s).unwrap()),
        result("app_start_service_failed.json")
    );
    assert_eq!(r.world.calls_of("start").len(), 2);
}
