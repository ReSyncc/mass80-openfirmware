//! The lifecycle rules against their fixtures: the reason rule (`reason_cases.json`), the actions
//! (`actions.json`), the moves (`transitions.json`), the texts, the m80d JSON the bridge reads
//! (`cli_*.json`), the first-run step (`first_run_cases.json`), the app's m80d resolution, and the
//! `AppEnv::real` grep.

mod support;

use std::path::{Path, PathBuf};
use std::time::Duration;

use m80_ui_lib::lifecycle::machine::{actions, next, Event, TRANSITIONS};
use m80_ui_lib::lifecycle::reason::{classify, text, EndFacts};
use m80_ui_lib::lifecycle::types::{
    Action, Diagnosis, LoginItem, Managed, ReasonKind, StartResult, State, StopResult,
};
use m80_ui_lib::lifecycle::{AppEnv, Platform};
use serde_json::{json, Value};
use support::*;

fn state_of(s: &str) -> State {
    serde_json::from_value(json!(s)).unwrap()
}

// ---- why it is not running ----------------------------------------------------------------------------------------

#[test]
fn every_reason_case() {
    let f = fixture("reason_cases.json");
    let cases = f["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 22);
    for c in cases {
        let mut facts: EndFacts = serde_json::from_value(c["input"].clone())
            .unwrap_or_else(|e| panic!("{}: {e}", c["name"]));
        // The `no_answer` detail names where the app connects and the config file (the fixtures' paths).
        facts.endpoint = SOCKET_FIX.into();
        facts.config_path = CONFIG_FIX.into();
        let got = serde_json::to_value(classify(&facts)).unwrap();
        assert_eq!(got, c["reason"], "case {}", c["name"]);
    }
}

#[test]
fn the_texts_are_the_fixtures() {
    let f = fixture("reason_cases.json");
    let want = f["texts"].as_object().unwrap();
    assert_eq!(text::ALL.len(), want.len());
    for (k, v) in text::ALL {
        assert_eq!(want[*k], json!(v), "text {k}");
    }
}

/// `wrong_api` is worded by direction: a service above this app's protocol is "newer" (the fixture's
/// wrong-version states), one below it "older" (the `texts` key `wrong_api_older`).
#[test]
fn wrong_api_is_worded_by_direction() {
    use m80_ipc::api::service::API_MAJOR;
    use m80_ui_lib::lifecycle::reason::wrong_api;
    let newer = fixture("app_service_state_wrong_version_own.json")["result"]["reason"].clone();
    assert_eq!(
        serde_json::to_value(wrong_api("0.9.0", API_MAJOR + 1)).unwrap(),
        newer
    );
    assert!(newer["text"]
        .as_str()
        .unwrap()
        .contains("is newer than this app"));
    let texts = fixture("reason_cases.json")["texts"].clone();
    let older = wrong_api("0.1.0", API_MAJOR - 1);
    assert_eq!(serde_json::to_value(older.kind).unwrap(), "wrong_api");
    assert_eq!(
        older.text,
        texts["wrong_api_older"]
            .as_str()
            .unwrap()
            .replace("{version}", "0.1.0")
    );
    assert_eq!(
        older.text,
        "The running service (version 0.1.0) is older than this app works with."
    );
}

#[test]
fn signal_tables_and_crash_codes_are_the_fixtures() {
    use m80_ui_lib::lifecycle::reason::{signal_name, CRASH_SIGNALS, WINDOWS_CRASHES};
    let f = fixture("reason_cases.json");
    for (plat, p) in [("macos", Platform::Macos), ("linux", Platform::Linux)] {
        let table = f["signals"][plat].as_object().unwrap();
        for (n, name) in table {
            assert_eq!(
                json!(signal_name(p, n.parse().unwrap())),
                *name,
                "{plat} {n}"
            );
        }
        assert_eq!(signal_name(p, 30), "signal 30");
    }
    let mut crash: Vec<&str> = CRASH_SIGNALS.to_vec();
    crash.sort();
    assert_eq!(json!(crash), f["crash_signals"]);
    let wc = f["windows_crashes"].as_object().unwrap();
    assert_eq!(wc.len(), WINDOWS_CRASHES.len());
    for (code, name) in WINDOWS_CRASHES {
        assert_eq!(wc[&format!("0x{code:08X}")], json!(name));
    }
}

#[test]
fn a_detail_is_cut_to_2048_bytes_at_a_character_boundary() {
    let mut facts = EndFacts::new(Platform::Macos, Default::default());
    let mut rec = fixture("exit_record_panic.json");
    rec["message"] = json!("é".repeat(1500)); // 3000 bytes
    facts.known_pid = Some(4245);
    facts.exit_record = Some(serde_json::from_value(rec).unwrap());
    let d = classify(&facts).detail.unwrap();
    assert_eq!(d.len(), 2048);
    assert!(d.chars().all(|c| c == 'é'));
}

// ---- actions and moves --------------------------------------------------------------------------------------------

#[test]
fn every_actions_row() {
    let f = fixture("actions.json");
    let order: Vec<Action> = serde_json::from_value(f["order"].clone()).unwrap();
    let mut sorted = order.clone();
    sorted.sort();
    assert_eq!(order, sorted, "the Action enum's order is the fixture's");
    for row in f["rows"].as_array().unwrap() {
        let state = state_of(row["state"].as_str().unwrap());
        let managed: Option<Managed> = serde_json::from_value(row["managed"].clone()).unwrap();
        let reason: Option<ReasonKind> =
            serde_json::from_value(row.get("reason").cloned().unwrap_or(Value::Null)).unwrap();
        let log = row["log"].as_bool().unwrap();
        let stopping = row
            .get("stopping")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let got = actions(state, managed, reason, log, true, stopping);
        assert_eq!(serde_json::to_value(got).unwrap(), row["actions"], "{row}");
    }
    // `show_config` needs a known configuration file.
    assert!(!actions(
        State::FailedToStart,
        None,
        Some(ReasonKind::ConfigInvalid),
        true,
        false,
        false
    )
    .contains(&Action::ShowConfig));
}

fn event_of(name: &str) -> Event {
    const ALL: [Event; 19] = [
        Event::Boot,
        Event::ConnectedOk,
        Event::ConnectedOtherApi,
        Event::ConnectFailed,
        Event::NoM80d,
        Event::StartFailed,
        Event::ConfirmTimeout,
        Event::ProbeMissedTwice,
        Event::ProbeOk,
        Event::LostOwn,
        Event::LostOwnLimit,
        Event::LostElsewhere,
        Event::LostStopped,
        Event::StopDone,
        Event::RestartRequested,
        Event::LostAny,
        Event::StartRequested,
        Event::EndedAgain,
        Event::EndedAgainLimit,
    ];
    *ALL.iter()
        .find(|e| e.name() == name)
        .unwrap_or_else(|| panic!("no event {name}"))
}

#[test]
fn the_moves_are_transitions_json() {
    let f = fixture("transitions.json");
    let rows = f["transitions"].as_array().unwrap();
    assert_eq!(rows.len(), TRANSITIONS.len());
    for (row, (from, ev, to)) in rows.iter().zip(TRANSITIONS) {
        assert_eq!(row["from"], from.as_str());
        assert_eq!(row["event"], ev.name());
        assert_eq!(row["to"], to.as_str());
        assert_eq!(next(*from, *ev), Some(*to));
    }
    let states: Vec<&str> = f["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    for s in &states {
        assert_eq!(state_of(s).as_str(), *s);
    }
    // Nothing else moves.
    for s in &states {
        for e in rows.iter().map(|r| r["event"].as_str().unwrap()) {
            let (s, e) = (state_of(s), event_of(e));
            let listed = TRANSITIONS.iter().any(|(f, ev, _)| *f == s && *ev == e);
            assert_eq!(next(s, e).is_some(), listed, "{s:?} {e:?}");
        }
    }
    let counted: Vec<String> = serde_json::from_value(f["counted_events"].clone()).unwrap();
    for e in &counted {
        assert!(event_of(e).counted(), "{e} is counted");
    }
    for r in rows {
        let e = event_of(r["event"].as_str().unwrap());
        assert_eq!(
            e.counted(),
            counted.contains(&e.name().to_owned()),
            "{}",
            e.name()
        );
    }
    // Start resets the count (the fixture); so does Restart (README "Counted ends", ipc.md `gave_up`).
    for e in f["resetting_events"].as_array().unwrap() {
        assert!(event_of(e.as_str().unwrap()).resets());
    }
    assert!(Event::RestartRequested.resets());
    assert_eq!(f["window_s"], 60);
    assert_eq!(f["limit"], 3);
    let t = m80_ui_lib::lifecycle::Timing::default();
    assert_eq!(t.crash_window, Duration::from_secs(60));
    assert_eq!(t.crash_limit, 3);
}

#[test]
fn the_timings_are_the_readmes() {
    let t = m80_ui_lib::lifecycle::Timing::default();
    assert_eq!(t.first_connect, Duration::from_secs(1));
    assert_eq!(t.confirm, Duration::from_secs(10));
    assert_eq!(t.probe_every, Duration::from_secs(10));
    assert_eq!(t.probe_timeout, Duration::from_secs(5));
    assert_eq!(t.probe_misses, 2);
    assert_eq!(t.stop_grace, Duration::from_secs(5));
    assert_eq!(t.launchd_restart_wait, Duration::from_secs(15));
    assert_eq!(t.restart_delay, Duration::from_secs(1));
    assert_eq!(t.diagnose_every, Duration::from_secs(5));
    assert_eq!(t.reconnect_every, Duration::from_secs(2));
    assert_eq!(t.wrong_version_recheck, Duration::from_secs(5));
    assert_eq!(t.version_timeout, Duration::from_secs(2));
    assert_eq!(t.event_coalesce, Duration::from_millis(100));
}

// ---- the m80d JSON the bridge reads -------------------------------------------------------------------------------

fn cli_files(prefix: &str) -> Vec<(String, Value)> {
    let mut v: Vec<(String, Value)> = std::fs::read_dir(fixtures_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with(prefix) && n.ends_with(".json"))
        .map(|n| {
            let f = fixture(&n);
            (n, f)
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

#[test]
fn decodes_every_diagnose_fixture_without_loss() {
    let files = cli_files("cli_diagnose_");
    assert_eq!(files.len(), 4);
    for (name, f) in files {
        let d: Diagnosis = serde_json::from_value(f["stdout_json"].clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&d).unwrap(),
            f["stdout_json"],
            "{name}"
        );
    }
}

#[test]
fn decodes_every_login_item_start_and_stop_fixture() {
    for (name, f) in cli_files("cli_login_item_") {
        let out = &f["stdout_json"];
        if out.get("error").is_some() {
            assert_eq!(f["exit_code"], 1, "{name}");
            continue;
        }
        let li: LoginItem = serde_json::from_value(out.clone()).unwrap();
        assert_eq!(serde_json::to_value(&li).unwrap(), *out, "{name}");
    }
    for (name, f) in cli_files("cli_start_") {
        let out = &f["stdout_json"];
        if out.get("error").is_none() {
            let s: StartResult = serde_json::from_value(out.clone()).unwrap();
            assert_eq!(serde_json::to_value(&s).unwrap(), *out, "{name}");
        }
    }
    for (name, f) in cli_files("cli_stop_") {
        let s: StopResult = serde_json::from_value(f["stdout_json"].clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            f["stdout_json"],
            "{name}"
        );
    }
    // Lenient: an older or newer m80d's unknown values do not break the bridge.
    let li: LoginItem = serde_json::from_value(
        json!({"supported": true, "health": "sleepy", "mechanism": "smappservice"}),
    )
    .unwrap();
    assert_eq!(serde_json::to_value(li.health).unwrap(), "unknown");
    assert_eq!(li.mechanism, None);
    let d: Diagnosis =
        serde_json::from_value(json!({"exit_record": {"v": 2, "what": "?"}})).unwrap();
    assert!(d.exit_record.is_none());
}

#[test]
fn the_status_fixtures_and_their_defaults() {
    use m80_ui_lib::lifecycle::types::ServiceSeen;
    let st = fixture("ipc_status.json")["result"].clone();
    let s = ServiceSeen::from_status(&st);
    assert_eq!(
        (s.api_major, s.pid, s.exe.as_deref(), s.log_path.as_deref()),
        (1, 51515, Some(M80D_FIX), Some(LOG_FIX))
    );
    assert_eq!(serde_json::to_value(s.started_by).unwrap(), "login_item");
    let old = fixture("ipc_status_old_service.json");
    let s = ServiceSeen::from_status(&old["result"]);
    let d = &old["decoded_defaults"];
    assert_eq!(json!(s.api_major), d["api_major"]);
    assert_eq!(json!(s.exe), d["exe"]);
    assert_eq!(serde_json::to_value(s.started_by).unwrap(), d["started_by"]);
    assert_eq!(json!(s.log_path), d["log_path"]);
    // The real status type decodes all three too.
    for f in [
        "ipc_status.json",
        "ipc_status_no_problems.json",
        "ipc_status_old_service.json",
    ] {
        let st: m80_ipc::api::Status = serde_json::from_value(fixture(f)["result"].clone())
            .unwrap_or_else(|e| panic!("{f}: {e}"));
        assert_eq!(st.service.process.api_major, 1);
    }
}

// ---- the first-run step ---------------------------------------------------------------------------------------------

/// Runs one `first_run_cases.json` case: the service runs (the step runs in the background then).
async fn first_run_case(c: &Value) {
    let name = c["name"].as_str().unwrap();
    let input = &c["input"];
    let blocked = input["write_ok"] == json!(false);
    let mut r = Rig::new(RigOpts {
        state_dir_blocked: blocked,
        ..RigOpts::new(Platform::Macos)
    });
    let path = r.env.state_file();
    let health = input["health"].as_str().unwrap();
    let status_file = format!("cli_login_item_status_{health}.json");
    r.world.with(|w| {
        w.login_item = cli(&status_file);
        if input["on_ok"] == json!(false) {
            w.login_on_error = Some(cli("cli_login_item_error.json"));
        }
    });
    let mut written: Option<String> = None;
    match input["state_file"].as_str().unwrap() {
        "absent" => {}
        "valid" => {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text = serde_json::to_string_pretty(&input["file"]).unwrap();
            std::fs::write(&path, &text).unwrap();
            written = Some(text);
        }
        "malformed" => {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"{\"v\": 1, \"first_run_ms\": tru").unwrap();
        }
        other => panic!("{other}"),
    }
    r.world.up(ServiceSpec::own(51515));
    r.run();
    r.until_state("running", 5.0).await;
    let want: Vec<Vec<String>> = serde_json::from_value(c["commands"].clone()).unwrap();
    r.until(name, 5.0, |r| {
        r.world.calls_of("login-item").len() >= want.len()
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(r.world.calls_of("login-item"), want, "{name}: commands");
    // The marker is on disk before `login-item on` runs.
    assert!(
        r.world.with(|w| w.state_file_at_on.iter().all(|e| *e)),
        "{name}: marker first"
    );
    match c["file_after"].clone() {
        Value::Null => assert!(!path.exists(), "{name}: no file"),
        after => {
            let got: Value =
                serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            assert_eq!(norm(got, "-"), norm(after, "-"), "{name}: file");
        }
    }
    if c["writes_file"] == json!(false) {
        if let Some(text) = written {
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                text,
                "{name}: untouched"
            );
        }
    }
    assert_eq!(
        serde_json::to_value(r.sup.state().notice).unwrap(),
        c["notice"],
        "{name}: notice"
    );
}

#[tokio::test(start_paused = true)]
async fn every_first_run_case() {
    let f = fixture("first_run_cases.json");
    let cases = f["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 11);
    for c in cases {
        first_run_case(c).await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_switch_turned_off_stays_off() {
    // A later run with the item off: the app never turns it back on, at app start or after restarts.
    let mut r = Rig::macos();
    let f = fixture("first_run_cases.json")["cases"][7].clone();
    assert_eq!(f["name"], "later_run_user_turned_off");
    let path = r.env.state_file();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, f["input"]["file"].to_string()).unwrap();
    r.world.with(|w| {
        w.login_item = cli("cli_login_item_status_off.json");
        w.on_start = OnStart::Up {
            how: "session",
            after: Duration::from_millis(300),
            spec: ServiceSpec {
                started_by: "app".into(),
                ..ServiceSpec::own(51515)
            },
        };
    });
    r.run();
    r.until_state("running", 15.0).await;
    // The session job: managed by the app.
    assert_eq!(serde_json::to_value(r.sup.state().managed).unwrap(), "app");
    tokio::time::sleep(Duration::from_secs(5)).await;
    let writes: Vec<Vec<String>> = r
        .world
        .calls_of("login-item")
        .into_iter()
        .filter(|c| c[1] != "status")
        .collect();
    assert!(writes.is_empty(), "{writes:?}");
}

// ---- the app's m80d -----------------------------------------------------------------------------------------------

fn env_in(dir: &Path, platform: Platform) -> AppEnv {
    AppEnv {
        platform,
        exe_dir: dir.join("app"),
        m80d_bin: None,
        path_var: None,
        socket_override: None,
        state_dir: dir.join("state"),
        spawn_stderr: dir.join("m80d.log"),
    }
}

fn touch(p: &Path) -> PathBuf {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"").unwrap();
    p.to_path_buf()
}

#[test]
fn m80d_resolution_order() {
    let d = tempfile::tempdir().unwrap();
    let mut env = env_in(d.path(), Platform::Macos);
    // None anywhere → not_found.
    assert_eq!(env.m80d(), None);
    // PATH (development).
    let on_path = touch(&d.path().join("bin2/m80d"));
    env.path_var =
        Some(std::env::join_paths([d.path().join("bin1"), d.path().join("bin2")]).unwrap());
    assert_eq!(env.m80d(), Some(on_path));
    // Next to the app's executable beats PATH (the bundle's Contents/MacOS/m80d).
    let next_to_app = touch(&d.path().join("app/m80d"));
    assert_eq!(env.m80d(), Some(next_to_app));
    // $M80D_BIN beats both, as given.
    let custom = d.path().join("custom/m80d-dev");
    env.m80d_bin = Some(custom.clone());
    assert_eq!(env.m80d(), Some(custom));
    // Windows: m80d.exe.
    let mut w = env_in(d.path(), Platform::Windows);
    assert_eq!(w.m80d(), None);
    let exe = touch(&d.path().join("app/m80d.exe"));
    assert_eq!(w.m80d(), Some(exe));
    w.exe_dir = d.path().join("nowhere");
    assert_eq!(w.m80d(), None);
    assert_eq!(env.state_file(), d.path().join("state/lifecycle.json"));
}

#[test]
fn app_env_real_is_called_only_in_lib_rs() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut hits = Vec::new();
    fn walk(dir: &Path, hits: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, hits);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                for (n, l) in text.lines().enumerate() {
                    if l.contains("AppEnv::real(") && !l.trim_start().starts_with("//") {
                        hits.push(format!("{}:{}", p.display(), n + 1));
                    }
                }
            }
        }
    }
    walk(&src, &mut hits);
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert!(hits[0].contains("src/lib.rs"), "{hits:?}");
    // And the real runner / dialer are built only there too.
    let lib = std::fs::read_to_string(src.join("lib.rs")).unwrap();
    assert!(lib.contains("Arc::new(RealRunner)") && lib.contains("Arc::new(LocalDialer)"));
}

// ---- the state file -------------------------------------------------------------------------------------------------

#[test]
fn state_file_fixtures_round_trip() {
    use m80_ui_lib::lifecycle::state_file::{load, store, Loaded, StateFile};
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("dev.m80.manager/lifecycle.json");
    for name in [
        "app_state_file_first_run.json",
        "app_state_file_acknowledged.json",
    ] {
        let f: StateFile = serde_json::from_value(fixture(name)).unwrap();
        store(&p, &f).unwrap();
        assert_eq!(load(&p), Loaded::Valid(f.clone()), "{name}");
        let back: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(back, fixture(name), "{name}");
    }
    std::fs::write(&p, b"[]").unwrap();
    assert_eq!(load(&p), Loaded::Damaged);
    std::fs::write(&p, br#"{"v": 2, "first_run_ms": null, "login_item_default": "enabled", "notice": null, "incident_ack_pid": null}"#).unwrap();
    assert_eq!(load(&p), Loaded::Damaged);
    assert_eq!(load(&d.path().join("nope.json")), Loaded::Absent);
}
