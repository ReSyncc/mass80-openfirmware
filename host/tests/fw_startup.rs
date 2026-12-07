//! What the service does at start with each journal (`docs/contracts/fw-update/README.md` "When the app or the
//! service dies", "When a journal is resolved"; `fixtures/startup_cases.json`, every row and its `then` steps), and
//! the problems `fw.recovery` / `fw.unconfirmed` set and cleared (`fixtures/problem_cases.json`). Journals in
//! temporary directories; the keyboard (m80-sim) links later where a row says so; paused clock.

mod common;
mod fw_world;

use std::time::Duration;

use fw_world::*;
use m80_ipc::api::fw::Outcome;
use m80d::features::lifecycle::problems;
use serde_json::{json, Value};

/// A fixture journal whose target and previous are this world's images (stored), so that a `recovery` source can
/// write it.
fn journal(name: &str) -> Value {
    let mut j = fixture(name);
    j["target"]["sha256"] = json!(sha_hex(&img030().0));
    j["target"]["size"] = json!(img030().0.len());
    if j["previous"].is_object() {
        j["previous"]["sha256"] = json!(sha_hex(&img020().0));
    }
    j
}

/// The keyboard not linked, nothing on the bus, its record with the previous image 0.2.0.
fn setup(j: Option<Value>, text: Option<String>) -> Setup {
    Setup {
        linked: None,
        bus: Some(vec![]),
        records: vec![(
            KB.into(),
            Some("0.2.0".into()),
            Some(format!("{B020}-hw")),
            Some(103),
        )],
        previous: Some(sha_hex(&img020().0)),
        stored: vec![img020(), img030()],
        journal: j,
        journal_text: text,
        last_job_id: None,
        ..Setup::default()
    }
}

async fn until_journal(w: &World, what: &str, pred: impl Fn(&Value) -> bool) {
    for _ in 0..600 {
        if w.journal().as_ref().is_some_and(&pred) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("the journal never got {what}: {:?}", w.journal());
}

/// Every row of `startup_cases.json`.
#[tokio::test(start_paused = true)]
async fn every_startup_case() {
    let f = fixture("startup_cases.json");
    let cases = f["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 16);
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let j = c["journal"].as_str().map(journal);
        let text = c["journal_text"].as_str().map(String::from);
        let w = World::new(setup(j.clone(), text)).await;
        let e = &c["expected"];
        let s = w.status().await;
        // the result shown
        match e["result"].as_object() {
            None => assert!(s.job.is_none(), "{name}: no job shown"),
            Some(r) => {
                let res = s
                    .job
                    .as_ref()
                    .unwrap_or_else(|| panic!("{name}: a job shown"))
                    .result
                    .clone()
                    .unwrap();
                assert_eq!(json!(res.outcome), r["outcome"], "{name}");
                assert_eq!(json!(res.code), r["code"], "{name}");
                assert_eq!(json!(res.reason.kind), r["kind"], "{name}");
                if let Some(step) = e["next_step"].as_str() {
                    assert!(
                        res.reason.next.contains(step),
                        "{name}: {}",
                        res.reason.next
                    );
                }
            }
        }
        assert_eq!(s.job.is_some(), e["job_shown"].as_bool().unwrap(), "{name}");
        assert_eq!(
            s.recovery.is_some(),
            e["recovery"].as_bool().unwrap(),
            "{name}: recovery"
        );
        let want: Vec<String> = serde_json::from_value(e["problems"].clone()).unwrap();
        assert_eq!(w.problems(), want, "{name}: problems");
        // the journal after
        match &e["journal_after"] {
            Value::String(u) if u == "unchanged" => match &j {
                Some(j) => assert_eq!(w.journal().as_ref(), Some(j), "{name}: unchanged"),
                None => assert!(w.journal().is_none(), "{name}: still none"),
            },
            Value::String(_) => {
                // unreadable: kept as journal.bad-<ms>.json, counts as none
                assert!(w.journal().is_none(), "{name}");
                let bad: Vec<String> = std::fs::read_dir(w.data_dir())
                    .unwrap()
                    .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .filter(|n| n.starts_with("journal.bad-") && n.ends_with(".json"))
                    .collect();
                assert_eq!(bad.len(), 1, "{name}: {bad:?}");
            }
            after => {
                let have = w.journal().unwrap();
                for k in ["outcome", "code", "kind"] {
                    assert_eq!(
                        have["result"][k], after["result"][k],
                        "{name}: journal result {k}"
                    );
                }
                assert_eq!(have["resolved"], after["resolved"], "{name}: resolved");
                assert_eq!(
                    have["stage"],
                    j.as_ref().unwrap()["stage"],
                    "{name}: the stage is kept"
                );
            }
        }
        // the steps after start
        for step in c["then"].as_array().into_iter().flatten() {
            let ev = step["event"].as_str().unwrap();
            let before = w.journal().unwrap();
            if ev.starts_with("fw.check") {
                let ck = w.check(json!({"kind": "recovery"})).await;
                assert_eq!(ck["verdict"], "reinstall", "{name}: {ck}");
                assert_eq!(ck["image"]["sha256"], json!(sha_hex(&img030().0)), "{name}");
            } else if ev.contains("boot_count 1") || ev.contains("INFO build 9f8e") {
                // the keyboard links, not yet confirmed
                w.kb.boot_count(Some(1));
                let build = if ev.contains("9f8e") {
                    B030_STRAY
                } else {
                    B030
                };
                w.boots("0.3.0", build);
                w.until("linked", |s| s.keyboard.as_ref().is_some_and(|k| k.linked))
                    .await;
                tokio::time::sleep(Duration::from_secs(12)).await;
            } else if ev.starts_with("INFO boot_count 0") {
                w.kb.boot_count(None);
            } else if ev.contains("links running m80fw") {
                w.kb.boot_count(None);
                w.boots("0.3.0", B030);
            } else {
                panic!("{name}: an event this test does not know: {ev}");
            }
            if step["resolved"] == true {
                until_journal(&w, "resolved", |j| j["resolved"] == true).await;
            } else {
                tokio::time::sleep(Duration::from_secs(12)).await;
                assert_eq!(
                    w.journal().unwrap()["resolved"],
                    before["resolved"],
                    "{name}: {ev}"
                );
            }
            match step["result"].as_object() {
                None => {
                    if step["resolved"] != true {
                        assert_eq!(
                            w.journal().unwrap()["result"],
                            before["result"],
                            "{name}: {ev}: unchanged"
                        );
                    }
                }
                Some(r) => {
                    let have = w.journal().unwrap();
                    assert_eq!(have["result"]["outcome"], r["outcome"], "{name}: {ev}");
                    assert_eq!(have["result"]["kind"], r["kind"], "{name}: {ev}");
                    // the restored job shows it too (not dismissed)
                    let s = w.status().await;
                    assert_eq!(
                        json!(s.job.unwrap().result.unwrap().reason.kind),
                        r["kind"],
                        "{name}: {ev}"
                    );
                }
            }
            if let Some(p) = step.get("problems") {
                let want: Vec<String> = serde_json::from_value(p.clone()).unwrap();
                assert_eq!(w.problems(), want, "{name}: {ev}: problems");
            }
            if step.get("recovery") == Some(&json!(false)) {
                assert!(w.status().await.recovery.is_none(), "{name}: {ev}");
            }
        }
        w.shutdown().await;
    }
}

/// The service restarted over a `writing` journal: the status of `ipc_fw_status_recovery_at_start.json`.
#[tokio::test(start_paused = true)]
async fn recovery_at_start() {
    let w = World::new(setup(Some(journal("journal_writing.json")), None)).await;
    let s = w.status_json().await;
    assert_like(
        &s,
        &fixture("ipc_fw_status_recovery_at_start.json")["result"],
        "recovery_at_start",
    );
    w.shutdown().await;
}

/// A job dismissed with `fw.dismiss` is never shown again: when its journal resolves later
/// (`not_confirmed_after_restart` → `updated` at the next link), only the journal and the problems change.
#[tokio::test(start_paused = true)]
async fn a_dismissed_job_stays_dismissed_when_its_journal_resolves() {
    let w = World::new(setup(Some(journal("journal_written.json")), None)).await;
    let s = w.status().await;
    let id = s.job.unwrap().job_id;
    w.call("fw.dismiss", json!({"job_id": id})).await.unwrap();
    w.boots("0.3.0", B030);
    until_journal(&w, "resolved", |j| j["resolved"] == true).await;
    assert_eq!(w.journal().unwrap()["result"]["kind"], "updated");
    assert!(w.status().await.job.is_none());
    w.shutdown().await;
}

/// `problem_cases.json`: the register call (area `fw` belongs to the fw feature), the full problem objects.
#[tokio::test(start_paused = true)]
async fn the_problems_are_registered_and_shaped_as_the_contract_says() {
    let f = fixture("problem_cases.json");
    let w = World::new(setup(Some(journal("journal_write_interrupted.json")), None)).await;
    let reg = problems(&w.t.h);
    assert!(
        reg.register("other", &["fw.recovery"]).is_err(),
        "claimed by fw"
    );
    assert!(
        reg.register("fw", &["fw.unconfirmed"]).is_err(),
        "claimed by fw"
    );
    assert_eq!(
        f["register"],
        json!({"feature": "fw", "ids": ["fw.recovery", "fw.unconfirmed"]})
    );
    let p = serde_json::to_value(w.problem("fw.recovery").unwrap()).unwrap();
    let mut want = f["examples"]["fw.recovery"].clone();
    want["since_ms"] = p["since_ms"].clone();
    assert_eq!(p, want);
    w.shutdown().await;
    // fw.unconfirmed after an unresolved `unconfirmed` journal
    let w = World::new(setup(Some(journal("journal_unconfirmed.json")), None)).await;
    let p = serde_json::to_value(w.problem("fw.unconfirmed").unwrap()).unwrap();
    let mut want = f["examples"]["fw.unconfirmed"].clone();
    want["since_ms"] = p["since_ms"].clone();
    assert_eq!(p, want);
    let s = w.status().await;
    let r = s.job.unwrap().result.unwrap();
    assert_eq!(
        (r.outcome, r.reason.next.as_str()),
        (Outcome::Stopped, "You can put back m80fw 0.2.0.")
    );
    w.shutdown().await;
}

/// `problem_cases.json` "cases": each event's sets and clears, with the test that shows it.
#[test]
fn every_problem_case_is_covered() {
    let f = fixture("problem_cases.json");
    let covered = [
        ("a job ends write_interrupted", "fw_faults.rs fault_disconnect_at_writing, fault_readback_flip"),
        ("the service starts with a journal at writing", "fw_startup.rs every_startup_case (writing, verifying, unresolved_result)"),
        ("a later job to that keyboard ends verifying", "fw_job.rs a_new_job_replaces_an_unresolved_journal_only_once_it_reaches_writing; fw_sequences.rs write_interrupted"),
        ("that keyboard links running m80fw", "fw_startup.rs every_startup_case (writing_then_repaired_elsewhere)"),
        ("a job ends stopped / unconfirmed", "fw_job.rs stopped_unconfirmed_then_recovery_and_put_back, stopped_unconfirmed_no_previous_after_45_s, stopped_not_started_after_the_replug_request"),
        ("a job ends stopped / other_build", "fw_job.rs stopped_other_build; fw_startup.rs every_startup_case (written)"),
        ("the keyboard links and INFO boot_count is 0", "fw_startup.rs every_startup_case (unresolved_stopped)"),
        ("a later job to that keyboard reaches writing", "fw_job.rs stopped_unconfirmed_then_recovery_and_put_back"),
    ];
    for c in f["cases"].as_array().unwrap() {
        let ev = c["event"].as_str().unwrap();
        assert!(
            covered.iter().any(|(p, _)| ev.starts_with(p)),
            "not covered: {ev}"
        );
    }
    assert_eq!(f["cases"].as_array().unwrap().len(), covered.len());
}
