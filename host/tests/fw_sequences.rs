//! The job's notifications against the contract's three sequences (`docs/contracts/fw-update/fixtures/
//! fw_notification_sequence_*.json`; README "The job"): the service is driven through the same steps — m80-sim for
//! the keyboard while it runs m80fw, the test's USB bus for its ports, `m80_flash::fake::FakeChip` for the ROM
//! downloader — on tokio's paused clock, and every notification the fixture marks `progress_only: false` must come,
//! in order, equal to the fixture's (times loosely: `*_ms` are not compared; the images' hashes and sizes are this
//! world's synthetic images'; `Reason.detail` is informative). Between them only progress notifications may come
//! (`progress.done` never going back within a stage) — and, in `write_interrupted` only, the keyboard's own changes
//! during `entering`, which that fixture leaves out (see `write_interrupted`).

mod common;
mod fw_world;

use std::time::Duration;

use fw_world::*;
use m80_flash::fake::{FakeChip, Fault};
use m80_ipc::api::fw::{FwStatus, Stage};
use serde_json::{json, Value};

/// A resolved journal of job `id` (so that the next job is `id + 1`, as in the fixtures).
fn resolved_journal(id: u64) -> Value {
    let mut j = fixture("journal_updated.json");
    j["job_id"] = json!(id);
    j
}

fn sv(s: &FwStatus) -> Value {
    serde_json::to_value(s).unwrap()
}

/// `v` without the members `drop` (`job.progress`, `keyboard`, `offer`), comparable.
fn without(v: &Value, drop: &[&str]) -> Value {
    let mut c = comparable(v);
    for d in drop {
        match *d {
            "progress" => {
                if let Some(j) = c.get_mut("job").and_then(Value::as_object_mut) {
                    j.remove("progress");
                }
            }
            k => {
                if let Some(o) = c.as_object_mut() {
                    o.remove(k);
                }
            }
        }
    }
    c
}

/// Reads the notifications against a fixture's.
struct Replay {
    notes: Notes,
    last: Option<Value>,
    /// Keyboard-only changes are let through while the job is in one of these stages.
    keyboard_only_in: Vec<Stage>,
    seen: usize,
}

impl Replay {
    /// Waits for the notification equal to `want`; anything before it must be a progress step of the last one.
    async fn expect(&mut self, want: &Value, cause: &str) -> FwStatus {
        loop {
            let s = self.notes.next().await;
            self.seen += 1;
            let v = sv(&s);
            if comparable(&v) == comparable(want) {
                self.check_progress(&v);
                self.last = Some(v);
                return s;
            }
            let last = self.last.clone().unwrap_or(Value::Null);
            let progress_only = without(&last, &["progress"]) == without(&v, &["progress"]);
            let keyboard_only = s
                .job
                .as_ref()
                .is_some_and(|j| self.keyboard_only_in.contains(&j.stage))
                && without(&last, &["progress", "keyboard", "offer"])
                    == without(&v, &["progress", "keyboard", "offer"]);
            if !(progress_only || keyboard_only) {
                let d = diff(&comparable(&v), &comparable(want), "").unwrap_or_default();
                panic!(
                    "notification {} is neither the fixture's next one ({cause}) nor a progress step: {d}\n have: {}\n want: {}",
                    self.seen,
                    comparable(&v),
                    comparable(want)
                );
            }
            self.check_progress(&v);
            self.last = Some(v);
        }
    }

    /// `progress.done` never goes back within a stage.
    fn check_progress(&self, v: &Value) {
        let Some(last) = &self.last else { return };
        let (a, b) = (&last["job"], &v["job"]);
        if a["stage"] == b["stage"] && a["job_id"] == b["job_id"] {
            if let (Some(x), Some(y)) = (
                a["progress"]["done"].as_u64(),
                b["progress"]["done"].as_u64(),
            ) {
                assert!(
                    y >= x,
                    "progress went back within {}: {x} -> {y}",
                    b["stage"]
                );
            }
        }
    }
}

/// The fixture's notifications that are not progress-only, with their causes and problems.
fn steps(f: &Value) -> Vec<(String, Value, Option<Value>)> {
    f["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["progress_only"] == false)
        .map(|n| {
            (
                n["cause"].as_str().unwrap().to_string(),
                n["params"].clone(),
                n.get("problems").cloned(),
            )
        })
        .collect()
}

fn call_of(f: &Value, method: &str, nth: usize) -> Value {
    f["calls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["method"] == method)
        .nth(nth)
        .unwrap_or_else(|| panic!("no {method} call #{nth}"))
        .clone()
}

fn assert_problems(w: &World, want: &Option<Value>, cause: &str) {
    if let Some(p) = want {
        let want: Vec<String> = serde_json::from_value(p.clone()).unwrap();
        assert_eq!(w.problems(), want, "problems after: {cause}");
    }
}

/// m80fw 0.2.0 linked, the bundled 0.3.0 by command, updated and confirmed, then dismissed.
#[tokio::test(start_paused = true)]
async fn command_update() {
    let f = fixture("fw_notification_sequence_command_update.json");
    let w = World::new(Setup {
        journal: Some(resolved_journal(6)),
        ..Setup::default()
    })
    .await;
    let mut r = Replay {
        notes: w.subscribe(),
        last: None,
        keyboard_only_in: vec![],
        seen: 0,
    };
    let steps = steps(&f);
    let mut it = steps.iter();
    let (cause, want, problems) = it.next().unwrap();
    r.expect(want, cause).await;
    assert_problems(&w, problems, cause);
    // the person's review, then the update
    let check = call_of(&f, "fw.check", 0);
    let have = w.check(check["params"]["source"].clone()).await;
    assert_like(
        &have,
        &fixture(check["result_file"].as_str().unwrap())["result"],
        "fw.check",
    );
    let start = call_of(&f, "fw.start", 0);
    let mut params = start["params"].clone();
    params["confirm"]["sha256"] = have["image"]["sha256"].clone();
    let res = w.call("fw.start", params).await.unwrap();
    assert_eq!(res, start["result"], "fw.start");
    let sim = w.kb.current().unwrap();
    for (cause, want, problems) in it {
        let s = r.expect(want, cause).await;
        assert_problems(&w, problems, cause);
        match cause.as_str() {
            c if c.starts_with("stage: REBOOT bootloader") => {
                // the keyboard drops USB into its FLASH MODE screen: no link port from now on
                sim.wait_until(|s| !s.reboots_requested.is_empty()).await;
                w.kb.set(None);
                w.bus.set(vec![controller()]);
            }
            c if c.starts_with("the session ended") => {
                tokio::time::sleep(Duration::from_millis(3800)).await;
                w.bus.console(); // the console appears
            }
            c if c.starts_with("stage: journal \"written\"") => {
                assert_eq!(s.job.as_ref().unwrap().stage, Stage::Restarting);
                // the new firmware starts and links (INFO boot_count as the sim says: 0)
                w.bus.keyboard();
                w.kb.run("0.3.0", B030);
            }
            c if c.starts_with("INFO boot_count 0") => {
                let d = call_of(&f, "fw.dismiss", 0);
                let res = w.call("fw.dismiss", d["params"].clone()).await.unwrap();
                assert_like(&res, &d["result"], "fw.dismiss");
            }
            _ => {}
        }
    }
    // the journal of the job and the keyboard record (fixtures/keyboard_record.json's shape)
    let j = w.journal().unwrap();
    assert_eq!(j["job_id"], 7);
    assert_eq!(j["resolved"], true);
    assert_eq!(j["result"]["outcome"], "updated");
    let stages: Vec<&str> = j["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["stage"].as_str().unwrap())
        .collect();
    assert_eq!(
        stages,
        [
            "preparing",
            "entering",
            "connecting",
            "checked",
            "writing",
            "verifying",
            "written"
        ]
    );
    let rec = w.record(KB).unwrap();
    let want = fixture("keyboard_record.json");
    for k in ["v", "device_id", "fw_ver", "build"] {
        assert_eq!(rec[k], want[k], "record {k}");
    }
    assert_eq!(rec["chip"]["revision"], 103);
    assert_eq!(rec["previous_sha256"], json!(sha_hex(&img020().0)));
    assert_eq!(rec["target_sha256"], json!(sha_hex(&img030().0)));
    assert_eq!(
        w.chips.chip().flash()[0x10000..0x10000 + img030().0.len()],
        img030().0[..]
    );
    w.shutdown().await;
}

/// m80fw 0.1.0 linked (its flash mode does not work): the catch, lost once, `fw.retry`, caught, updated.
#[tokio::test(start_paused = true)]
async fn catch_lost_race() {
    let f = fixture("fw_notification_sequence_catch_lost_race.json");
    let w = World::new(Setup {
        journal: Some(resolved_journal(7)),
        ..Setup::linked("0.1.0", B010)
    })
    .await;
    w.chips
        .script
        .lose_next
        .store(1, std::sync::atomic::Ordering::SeqCst);
    let mut r = Replay {
        notes: w.subscribe(),
        last: None,
        keyboard_only_in: vec![],
        seen: 0,
    };
    let steps = steps(&f);
    let mut it = steps.iter();
    let (cause, want, _) = it.next().unwrap();
    r.expect(want, cause).await;
    let check = w.check(json!({"kind": "bundled"})).await;
    assert_eq!(check["route"], "catch");
    assert_eq!(check["notes"], json!(["catch_route"]));
    let start = call_of(&f, "fw.start", 0);
    let mut params = start["params"].clone();
    params["confirm"]["sha256"] = check["image"]["sha256"].clone();
    assert_eq!(w.call("fw.start", params).await.unwrap(), start["result"]);
    let mut unplugs = 0;
    for (cause, want, problems) in it {
        let s = r.expect(want, cause).await;
        assert_problems(&w, problems, cause);
        let job = s.job.as_ref().unwrap();
        match cause.as_str() {
            c if c.starts_with("stage: the link held") || c.starts_with("fw.retry") => {
                // "Unplug the keyboard": off the 100 ms grid of the unplug polls, so that the end of the link session
                // and the empty bus are seen as one change
                tokio::time::sleep(Duration::from_millis(4450)).await;
                unplugs += 1;
                w.kb.set(None);
                w.bus.unplug();
            }
            c if c.starts_with("unplugged") => {
                // "Plug the keyboard in": the console appears (the first time m80fw wins the race)
                tokio::time::sleep(Duration::from_millis(3300)).await;
                w.bus.console();
            }
            c if c.starts_with("the console appeared and left") => {
                assert_eq!(job.retry_reason.as_ref().unwrap().kind, "catch_lost_race");
                tokio::time::sleep(Duration::from_millis(6900)).await;
                let rt = call_of(&f, "fw.retry", 0);
                let res = w.call("fw.retry", rt["params"].clone()).await.unwrap();
                assert_like(
                    &res,
                    &fixture(rt["result_file"].as_str().unwrap())["result"],
                    "fw.retry",
                );
            }
            c if c.starts_with("stage: hard reset") => {
                w.bus.keyboard();
                w.kb.run("0.3.0", B030);
            }
            _ => {}
        }
    }
    assert_eq!(unplugs, 2);
    assert_eq!(
        w.chips.connects.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "one lost race, one catch"
    );
    let j = w.journal().unwrap();
    let stages: Vec<&str> = j["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["stage"].as_str().unwrap())
        .collect();
    assert_eq!(
        stages,
        [
            "preparing",
            "catch",
            "connecting",
            "checked",
            "writing",
            "verifying",
            "written"
        ]
    );
    assert_eq!(j["route"], "catch");
    w.shutdown().await;
}

/// Route command; the cable is pulled while writing (`fw.recovery`); the console comes back; the recovery (job 8,
/// route console) writes the image again.
///
/// The fixture shows job 7's `entering` without the keyboard's own changes the same route shows in
/// `command_update` (the link session ending, the console appearing): an implementation cannot leave them out in one
/// sequence and show them in the other, so here — and only in job 7's `entering` — keyboard-only notifications are let
/// through (reported as a contract problem).
#[tokio::test(start_paused = true)]
async fn write_interrupted() {
    let f = fixture("fw_notification_sequence_write_interrupted.json");
    let w = World::new(Setup {
        journal: Some(resolved_journal(6)),
        ..Setup::default()
    })
    .await;
    let half = (img030().0.len() / 2) as u64;
    w.chips
        .put(FakeChip::unit(KB, &img020().0).with(Fault::DisconnectAt {
            stage: "writing",
            byte: half,
        }));
    let mut r = Replay {
        notes: w.subscribe(),
        last: None,
        keyboard_only_in: vec![Stage::Entering],
        seen: 0,
    };
    let steps = steps(&f);
    let mut it = steps.iter();
    let (cause, want, _) = it.next().unwrap();
    r.expect(want, cause).await;
    let start = call_of(&f, "fw.start", 0);
    let check = w.check(json!({"kind": "bundled"})).await;
    let mut params = start["params"].clone();
    params["confirm"]["sha256"] = check["image"]["sha256"].clone();
    assert_eq!(w.call("fw.start", params).await.unwrap(), start["result"]);
    let sim = w.kb.current().unwrap();
    for (cause, want, problems) in it {
        let s = r.expect(want, cause).await;
        assert_problems(&w, problems, cause);
        let job = s.job.as_ref().unwrap();
        match cause.as_str() {
            "stage: entering" => {
                sim.wait_until(|s| !s.reboots_requested.is_empty()).await;
                w.kb.set(None);
                w.bus.set(vec![controller()]);
                tokio::time::sleep(Duration::from_millis(4000)).await;
                w.bus.console();
            }
            c if c.starts_with("the cable was pulled") => {
                assert_eq!(job.result.as_ref().unwrap().reason.kind, "write_lost");
                assert_eq!(w.journal().unwrap()["result"]["kind"], "write_lost");
                assert_eq!(w.journal().unwrap()["resolved"], false);
                // the slot does not start: the next chip has the half-written slot and no fault
                let flash = w.chips.chip().flash();
                w.chips
                    .put(FakeChip::unit(KB, &flash[0x10000..0x10000 + 0x50_0000]));
                tokio::time::sleep(Duration::from_millis(12900)).await;
                w.bus.console(); // plugged in again: the ROM's console stays on the bus
                r.keyboard_only_in.clear();
            }
            c if c.starts_with("plugged in again") => {
                let ck = call_of(&f, "fw.check", 0);
                let have = w.check(ck["params"]["source"].clone()).await;
                assert_like(
                    &have,
                    &fixture(ck["result_file"].as_str().unwrap())["result"],
                    "fw.check recovery",
                );
                let st = call_of(&f, "fw.start", 1);
                let mut params = st["params"].clone();
                params["confirm"]["sha256"] = have["image"]["sha256"].clone();
                assert_eq!(w.call("fw.start", params).await.unwrap(), st["result"]);
            }
            "stage: restarting" => {
                w.bus.keyboard();
                w.kb.run("0.3.0", B030);
            }
            _ => {}
        }
    }
    assert!(w.problems().is_empty());
    assert_eq!(w.status().await.recovery, None);
    let j = w.journal().unwrap();
    assert_eq!(
        (j["job_id"].as_u64(), j["resolved"].as_bool()),
        (Some(8), Some(true))
    );
    assert_eq!(j["source"], "recovery");
    w.shutdown().await;
}
