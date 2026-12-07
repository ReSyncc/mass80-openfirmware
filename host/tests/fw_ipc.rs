//! `fw.*` round trips (`docs/contracts/fw-update/ipc.md` §1): every `fixtures/ipc_fw_*.json` reproduced through the
//! service's methods (its params in, its result or error out, compared member for member: times loosely, the
//! images' hashes and sizes this world's, `Reason.detail` informative), and every row of `check_cases.json`,
//! `start_cases.json` and `cancel_cases.json` through the running service, not only its rules. One test speaks the
//! real local socket (real clock); the others call the feature in-process on the paused clock (`fw_world`).

mod common;
mod fw_world;

use std::path::PathBuf;
use std::time::Duration;

use fw_world::*;
use m80_flash::image::Manifest;
use m80_flash::ports::PortEntry;
use m80_ipc::api::fw::{Stage, WaitingFor};
use serde_json::{json, Value};

fn ipc(name: &str) -> Value {
    fixture(name)
}

/// The fixture's keyboard and `from` of 0.2.0 as the 0.1.0 that takes the catch here (the fixtures' catch statuses
/// show a 0.2.0 keyboard on the catch route, which only 0.1.0 or a rehearsal takes).
fn as_010(v: &Value) -> Value {
    let s = v
        .to_string()
        .replace("\"0.2.0\"", "\"0.1.0\"")
        .replace(&format!("{B020}-hw"), &format!("{B010}-hw"));
    serde_json::from_str(&s).unwrap()
}

// ---- worlds for the case tables -----------------------------------------------------------------------------

/// The world of one `check_cases.json` input: the link (a sim), the bus, the records, a pending recovery, the
/// source's image; and the source to send (a file's path is this world's).
struct CaseWorld {
    w: World,
    source: Value,
    image: Option<(Vec<u8>, Manifest)>,
    _files: tempfile::TempDir,
}

fn port_of(p: &Value) -> PortEntry {
    PortEntry {
        path: p["path"].as_str().unwrap_or("usb:4d57:0080").to_string(),
        vid: p["vid"].as_u64().map(|x| x as u16),
        pid: p["pid"].as_u64().map(|x| x as u16),
        serial: p["serial"].as_str().map(Into::into),
        product: p["product"].as_str().map(Into::into),
    }
}

async fn case_world(inp: &Value, inert: bool) -> CaseWorld {
    let files = tempfile::tempdir().unwrap();
    let kind = inp["source"]["kind"].as_str().unwrap();
    let img = (!inp["image"].is_null()).then(|| {
        let i = &inp["image"];
        let build16 = &i["build"].as_str().unwrap()[..16];
        let (lo, hi) = (
            i["rev_min"].as_u64().unwrap() as u16,
            i["rev_max"].as_u64().unwrap() as u16,
        );
        if (lo, hi) == (0, 199) {
            std_image(i["version"].as_str().unwrap(), build16)
        } else {
            image_rev(i["version"].as_str().unwrap(), build16, lo, hi)
        }
    });
    let no_manifest = inp["image"]["refusals"]
        .as_array()
        .is_some_and(|r| r.iter().any(|k| k == "manifest_missing"));
    let mut setup = Setup {
        linked: None,
        bus: Some(
            inp["ports"]
                .as_array()
                .unwrap()
                .iter()
                .map(port_of)
                .collect(),
        ),
        installed: img020().0,
        bundled: None,
        records: inp["records"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(d, r)| {
                (
                    d.clone(),
                    r["fw_ver"].as_str().map(Into::into),
                    r["build"].as_str().map(Into::into),
                    r["revision"].as_u64().map(|x| x as u16),
                )
            })
            .collect(),
        last_job_id: Some(6),
        inert,
        ..Setup::default()
    };
    let l = &inp["link"];
    if !l.is_null() {
        setup.link_raw = Some((
            l["fw"].as_str().unwrap().into(),
            l["fw_ver"].as_str().unwrap().into(),
            l["build"].as_str().map(Into::into),
        ));
    }
    let mut source = inp["source"].clone();
    match (kind, &img) {
        ("bundled", Some(i)) => setup.bundled = Some(i.clone()),
        ("file", Some(i)) => {
            let p = files.path().join("m80fw.bin");
            if no_manifest {
                std::fs::write(&p, &i.0).unwrap();
            } else {
                write_image(&p, i);
            }
            source["path"] = json!(p.display().to_string());
            setup.bundled = Some(img030());
        }
        ("recovery", Some(i)) => {
            let dev = inp["recovery"].as_str().unwrap();
            let base = if l.is_null() {
                "journal_write_interrupted.json"
            } else {
                "journal_unconfirmed.json"
            };
            let mut j = fixture(base);
            j["device_id"] = json!(dev);
            j["target"]["sha256"] = json!(sha_hex(&i.0));
            j["target"]["version"] = json!(i.1.version().unwrap());
            j["target"]["build"] = json!(i.1.build().unwrap());
            setup.journal = Some(j);
            setup.stored = vec![i.clone()];
            setup.bundled = Some(img030());
        }
        ("previous", Some(i)) => {
            setup.stored = vec![i.clone()];
            setup.previous = Some(sha_hex(&i.0));
            setup.bundled = Some(img030());
        }
        _ => {}
    }
    let w = World::new(setup).await;
    CaseWorld {
        w,
        source,
        image: img,
        _files: files,
    }
}

/// Every row of `check_cases.json` through the running service's `fw.check`.
#[tokio::test(start_paused = true)]
async fn every_check_case_through_the_service() {
    let f = fixture("check_cases.json");
    for c in f["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let cw = case_world(&c["input"], false).await;
        let have = cw.w.check(cw.source.clone()).await;
        let e = &c["expected"];
        assert_eq!(have["verdict"], e["verdict"], "{name}: {have}");
        assert_eq!(have["route"], e["route"], "{name}");
        let kinds: Vec<Value> = have["refusals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["kind"].clone())
            .collect();
        assert_eq!(Value::Array(kinds), e["refusals"], "{name}");
        assert_eq!(have["notes"], e["notes"], "{name}");
        assert_eq!(have["keyboard"], e["keyboard"], "{name}");
        if e["refusals"].as_array().unwrap().is_empty() {
            assert_eq!(
                have["image"]["sha256"],
                json!(sha_hex(&cw.image.as_ref().unwrap().0)),
                "{name}"
            );
        }
        cw.w.shutdown().await;
    }
}

/// The `fw.check` results of `ipc_fw_check_*.json`, each a case of `check_cases.json` with its full objects.
#[tokio::test(start_paused = true)]
async fn every_check_result_file() {
    let names = [
        ("update_command", "update_command"),
        ("update_catch_010", "update_catch"),
        ("update_console_safe_mode", "update_console"),
        ("same_version_other_build", "same_version_file"),
        ("file_older", "older_file"),
        ("previous_put_back", "older_previous"),
        ("recovery_console", "reinstall_recovery_console"),
        ("same_build", "refused_same_build"),
        ("bundled_older", "refused_bundled_older"),
        ("stock_port", "refused_stock"),
        ("file_refused_by_image", "refused_manifest_missing"),
        ("two_consoles", "refused_two_consoles"),
        ("console_unknown_mac", "refused_unknown_keyboard"),
        ("safe_mode_same_build", "reinstall_safe_mode_same_build"),
    ];
    let files: Vec<String> = std::fs::read_dir(fixtures_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("ipc_fw_check_"))
        .collect();
    assert_eq!(files.len(), names.len(), "{files:?}");
    let f = fixture("check_cases.json");
    for (case, file) in names {
        let c = f["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == case)
            .unwrap();
        let cw = case_world(&c["input"], false).await;
        let have = cw.w.check(cw.source.clone()).await;
        let want = ipc(&format!("ipc_fw_check_{file}.json"));
        let mut want_r = want["result"].clone();
        want_r["source"] = cw.source.clone();
        if let Some(i) = &cw.image {
            // the fixture's image stands for this world's
            let mut map = ImageMap::standard();
            map.add(i);
            let n = normalize(&want_r, &map);
            want_r = n;
        }
        assert_like(&have, &want_r, file);
        cw.w.shutdown().await;
    }
}

/// Every row of `start_cases.json` through the running service's `fw.start`: the params, then `unavailable`,
/// `busy`, `locked`, then the check's refusals, `confirm_mismatch`, `older`; else the job (its route, `dry_run`).
#[tokio::test(start_paused = true)]
async fn every_start_case_through_the_service() {
    let f = fixture("start_cases.json");
    for c in f["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let env = &c["env"];
        let cw = case_world(&c["check"], env["unavailable"] == true).await;
        let w = &cw.w;
        if env["busy"] == true {
            // a job runs (held in `entering`: no console comes)
            w.start(json!({"kind": "bundled"}), Value::Null).await;
            w.stage(Stage::Entering).await;
        }
        if env["locked"] == true {
            w.locked.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        let mut p = c["params"].clone();
        if c["confirm_matches"]["sha256"] == true {
            if let Some(i) = &cw.image {
                if p["confirm"]["sha256"]
                    .as_str()
                    .is_some_and(|s| s.len() == 64)
                {
                    p["confirm"]["sha256"] = json!(sha_hex(&i.0));
                }
            }
        }
        if p["source"]["kind"] == "file"
            && p["source"]["path"]
                .as_str()
                .is_some_and(|s| s.starts_with('/'))
        {
            p["source"]["path"] = cw.source["path"].clone();
        }
        let r = w.call("fw.start", p).await;
        let e = &c["expected"];
        match (r, e.get("error")) {
            (Err(err), Some(want)) => {
                assert_eq!(err["code"], want["code"], "{name}: {err}");
                if want["code"] == -32602 {
                    assert_eq!(err, *want, "{name}");
                } else {
                    assert_eq!(err["data"]["kind"], want["data"]["kind"], "{name}: {err}");
                    if let Some(rs) = want["data"].get("refusals") {
                        let kinds: Vec<Value> = err["data"]["refusals"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|r| r["kind"].clone())
                            .collect();
                        assert_eq!(Value::Array(kinds), *rs, "{name}");
                        assert_eq!(err["message"], err["data"]["refusals"][0]["text"], "{name}");
                    } else {
                        assert_eq!(err["message"], want["message"], "{name}");
                    }
                }
            }
            (Ok(res), None) => {
                let want = &e["job"];
                let id = res["job_id"].as_u64().unwrap();
                let s = w
                    .until("the route", |s| {
                        s.job
                            .as_ref()
                            .is_some_and(|j| j.job_id == id && j.route.is_some())
                    })
                    .await;
                let job = s.job.unwrap();
                assert_eq!(json!(job.route), want["route"], "{name}");
                assert_eq!(json!(job.dry_run), want["dry_run"], "{name}");
            }
            (r, want) => panic!("{name}: {r:?}, expected {want:?}"),
        }
        cw.w.shutdown().await;
    }
}

/// Every row of `cancel_cases.json` through the running service's `fw.cancel`.
#[tokio::test(start_paused = true)]
async fn every_cancel_case_through_the_service() {
    let f = fixture("cancel_cases.json");
    for c in f["cases"].as_array().unwrap() {
        let stage = c["stage"].as_str().unwrap();
        let waiting = c["waiting_for"].as_str();
        let route = c["route"].as_str().unwrap();
        let what = format!("{stage}/{waiting:?}/{route}");
        let setup = match route {
            "catch" => Setup::linked("0.1.0", B010),
            "console" => Setup::console("0.2.0", B020),
            _ => Setup::default(),
        };
        let w = World::new(setup).await;
        let mut gate = None;
        let id;
        match stage {
            "preparing" => {
                id = w.start(json!({"kind": "bundled"}), Value::Null).await;
                // the job has not run yet: still preparing
                assert_eq!(w.status().await.job.unwrap().stage, Stage::Preparing);
            }
            "entering" => {
                id = w.start(json!({"kind": "bundled"}), Value::Null).await;
                w.stage(Stage::Entering).await;
            }
            "catch" => {
                id = w.start(json!({"kind": "bundled"}), Value::Null).await;
                w.stage(Stage::Catch).await;
                match waiting {
                    Some("plug_in") | Some("retry") => {
                        w.kb.set(None);
                        w.bus.unplug();
                        w.until("plug in", |s| {
                            s.job
                                .as_ref()
                                .is_some_and(|j| j.waiting_for == Some(WaitingFor::PlugIn))
                        })
                        .await;
                    }
                    _ => {}
                }
                if waiting == Some("retry") {
                    w.until("retry", |s| {
                        s.job
                            .as_ref()
                            .is_some_and(|j| j.waiting_for == Some(WaitingFor::Retry))
                    })
                    .await;
                }
            }
            "connecting" | "checking" | "writing" | "verifying" => {
                let at = match stage {
                    "connecting" => "connecting",
                    "checking" => "read_installed",
                    "writing" => "write",
                    _ => "verify",
                };
                let g = w.gate(at);
                id = w.start(json!({"kind": "bundled"}), Value::Null).await;
                if route == "catch" {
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
                } else {
                    w.flash_mode(Duration::from_secs(1)).await;
                }
                w.reach(&g).await;
                gate = Some(g);
            }
            "restarting" | "confirming" => {
                id = w.start(json!({"kind": "bundled"}), Value::Null).await;
                w.flash_mode(Duration::from_secs(1)).await;
                w.stage(Stage::Restarting).await;
                if waiting == Some("replug") {
                    w.until("replug", |s| {
                        s.job
                            .as_ref()
                            .is_some_and(|j| j.waiting_for == Some(WaitingFor::Replug))
                    })
                    .await;
                }
                if stage == "confirming" {
                    w.kb.boot_count(Some(1));
                    w.boots("0.3.0", B030);
                    w.stage(Stage::Confirming).await;
                }
            }
            "finished" => {
                id = w
                    .start(json!({"kind": "bundled"}), json!({"dry_run": true}))
                    .await;
                w.flash_mode(Duration::from_secs(1)).await;
                w.finished().await;
            }
            other => panic!("{other}"),
        }
        let job_id = if c.get("job_id").is_some() {
            id + 100
        } else {
            id
        };
        let calls_before = w.chips.chip().calls().len();
        let fut = w.call("fw.cancel", json!({"job_id": job_id}));
        // a cancel accepted while an operation is held takes effect once it is let go
        let r = match &gate {
            Some(g) if rules_cancellable(stage) && c.get("job_id").is_none() => {
                let g = g.clone();
                let opener = async move {
                    tokio::task::yield_now().await;
                    g.open();
                };
                let (r, ()) = tokio::join!(fut, opener);
                r
            }
            _ => fut.await,
        };
        let e = &c["expected"];
        if let Some(want) = e.get("error") {
            let err = r.unwrap_err();
            assert_eq!(err["code"], want["code"], "{what}");
            assert_eq!(err["data"]["kind"], want["data"]["kind"], "{what}");
        } else {
            let s = r.unwrap();
            let res = &s["job"]["result"];
            for k in ["outcome", "code", "written"] {
                assert_eq!(res[k], e["result"][k], "{what}: {k}");
            }
            assert_eq!(res["reason"]["kind"], e["result"]["kind"], "{what}");
            let calls = w.chips.chip().calls();
            let reset = calls[calls_before.min(calls.len())..]
                .iter()
                .any(|c| c == "hard_reset");
            assert_eq!(reset, e["hard_reset"] == true, "{what}: {calls:?}");
            assert!(!w.t.h.link().is_held(), "{what}: the hold is released");
            assert!(
                !calls.iter().any(|c| c.starts_with("write_region")),
                "{what}"
            );
        }
        if let Some(g) = gate {
            g.open();
        }
        w.shutdown().await;
    }
}

fn rules_cancellable(stage: &str) -> bool {
    matches!(stage, "connecting" | "checking")
}

// ---- status files ---------------------------------------------------------------------------------------------

async fn status_like(w: &World, file: &str) {
    let have = w.status_json().await;
    assert_like(&have, &ipc(file)["result"], file);
}

#[tokio::test(start_paused = true)]
async fn the_idle_statuses() {
    let w = World::new(Setup::default()).await;
    status_like(&w, "ipc_fw_status_idle_update.json").await;
    // the topic's first notification is the status now (ipc_fw_subscribe.json)
    let mut n = w.subscribe();
    let first = serde_json::to_value(n.next().await).unwrap();
    let sub = ipc("ipc_fw_subscribe.json");
    assert_eq!(sub["params"], json!({"topics": ["fw"]}));
    assert_like(&first, &sub["first_notification"]["params"], "subscribe");
    w.shutdown().await;

    let w = World::new(Setup {
        previous: Some(sha_hex(&img020().0)),
        stored: vec![img020()],
        ..Setup::linked("0.3.0", B030)
    })
    .await;
    status_like(&w, "ipc_fw_status_idle_up_to_date.json").await;
    w.shutdown().await;

    let w = World::new(Setup::linked("0.3.0", B030_STRAY)).await;
    status_like(&w, "ipc_fw_status_idle_same_version.json").await;
    w.shutdown().await;

    let w = World::new(Setup::linked("0.4.0", B040)).await;
    status_like(&w, "ipc_fw_status_idle_older.json").await;
    w.shutdown().await;

    let w = World::new(Setup {
        bundled: None,
        ..Setup::default()
    })
    .await;
    status_like(&w, "ipc_fw_status_idle_no_bundled_image.json").await;
    w.shutdown().await;

    let w = World::new(Setup {
        linked: None,
        bus: Some(vec![]),
        ..Setup::default()
    })
    .await;
    status_like(&w, "ipc_fw_status_idle_no_keyboard.json").await;
    w.shutdown().await;

    let w = World::new(Setup::console("0.2.0", B020)).await;
    w.until("the console", |s| {
        s.keyboard.as_ref().is_some_and(|k| k.console)
    })
    .await;
    status_like(&w, "ipc_fw_status_idle_safe_mode.json").await;
    w.shutdown().await;
}

/// The statuses of one command-route update, stage by stage (the operations held where the fixture shows
/// progress), and its `fw.start` / `fw.dismiss`.
#[tokio::test(start_paused = true)]
async fn the_statuses_of_an_update_by_command() {
    let w = World::new(Setup::default()).await;
    let c = w.check(json!({"kind": "bundled"})).await;
    let mut p = ipc("ipc_fw_start.json")["params"].clone();
    p["confirm"]["sha256"] = c["image"]["sha256"].clone();
    assert_eq!(
        w.call("fw.start", p).await.unwrap(),
        ipc("ipc_fw_start.json")["result"]
    );
    status_like(&w, "ipc_fw_status_preparing.json").await;
    let sim = w.kb.current().unwrap();
    sim.wait_until(|s| !s.reboots_requested.is_empty()).await;
    w.kb.set(None);
    w.bus.unplug();
    w.until("unlinked", |s| {
        s.keyboard.as_ref().is_some_and(|k| !k.linked)
    })
    .await;
    status_like(&w, "ipc_fw_status_entering.json").await;
    let g = w.gate("connecting");
    w.bus.console();
    w.reach(&g).await;
    status_like(&w, "ipc_fw_status_connecting.json").await;
    let g2 = w.gate("read_installed");
    g.open();
    w.reach(&g2).await;
    status_like(&w, "ipc_fw_status_checking.json").await;
    let g3 = w.gate("write");
    g2.open();
    w.reach(&g3).await;
    status_like(&w, "ipc_fw_status_writing.json").await;
    let g4 = w.gate("verify");
    g3.open();
    w.reach(&g4).await;
    status_like(&w, "ipc_fw_status_verifying.json").await;
    g4.open();
    w.stage(Stage::Restarting).await;
    status_like(&w, "ipc_fw_status_restarting.json").await;
    w.kb.boot_count(Some(1));
    w.boots("0.3.0", B030);
    w.stage(Stage::Confirming).await;
    status_like(&w, "ipc_fw_status_confirming.json").await;
    w.kb.boot_count(None);
    w.finished().await;
    status_like(&w, "ipc_fw_status_updated.json").await;
    let d = ipc("ipc_fw_dismiss.json");
    let res = w.call("fw.dismiss", d["params"].clone()).await.unwrap();
    assert_like(&res, &d["result"], "fw.dismiss");
    // a second dismiss of the same job changes nothing
    assert_like(
        &w.call("fw.dismiss", d["params"].clone()).await.unwrap(),
        &d["result"],
        "fw.dismiss again",
    );
    let e = ipc("ipc_fw_error_no_job.json");
    assert_eq!(
        w.call("fw.dismiss", e["params"].clone()).await.unwrap_err(),
        e["error"]
    );
    w.shutdown().await;
}

/// The catch's statuses (a 0.1.0 keyboard; the fixtures' 0.2.0 stands for it).
#[tokio::test(start_paused = true)]
async fn the_statuses_of_the_catch() {
    let w = World::new(Setup::linked("0.1.0", B010)).await;
    w.chips
        .put(m80_flash::fake::FakeChip::unit(KB, &img010().0).with(m80_flash::fake::Fault::NoSync));
    let id = w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.stage(Stage::Catch).await;
    let like = |have: Value, file: &str| assert_like(&have, &as_010(&ipc(file)["result"]), file);
    like(w.status_json().await, "ipc_fw_status_catch_unplug.json");
    w.kb.set(None);
    w.bus.unplug();
    w.until("plug in", |s| {
        s.job
            .as_ref()
            .is_some_and(|j| j.waiting_for == Some(WaitingFor::PlugIn))
    })
    .await;
    like(w.status_json().await, "ipc_fw_status_catch_plug_in.json");
    w.until("retry", |s| {
        s.job
            .as_ref()
            .is_some_and(|j| j.waiting_for == Some(WaitingFor::Retry))
    })
    .await;
    like(
        w.status_json().await,
        "ipc_fw_status_catch_retry_never_appeared.json",
    );
    // try again: the chip does not answer the sync (it starts m80fw instead)
    w.call("fw.retry", json!({"job_id": id})).await.unwrap();
    w.bus.unplug();
    w.until("plug in 2", |s| {
        s.job
            .as_ref()
            .is_some_and(|j| j.waiting_for == Some(WaitingFor::PlugIn))
    })
    .await;
    w.bus.console();
    w.until("retry 2", |s| {
        s.job
            .as_ref()
            .is_some_and(|j| j.waiting_for == Some(WaitingFor::Retry))
    })
    .await;
    like(
        w.status_json().await,
        "ipc_fw_status_catch_retry_sync_failed.json",
    );
    w.shutdown().await;

    // still plugged in after 120 s, then 10 minutes without an answer
    let w = World::new(Setup::linked("0.1.0", B010)).await;
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.until("retry", |s| {
        s.job
            .as_ref()
            .is_some_and(|j| j.waiting_for == Some(WaitingFor::Retry))
    })
    .await;
    like(
        w.status_json().await,
        "ipc_fw_status_catch_retry_still_plugged.json",
    );
    w.finished().await;
    like(
        w.status_json().await,
        "ipc_fw_status_not_flashed_timed_out.json",
    );
    w.shutdown().await;
}

/// A rehearsal (job 9) and its `fw.start` (`ipc_fw_start_rehearsal.json`: through the catch, holding 30 s).
#[tokio::test(start_paused = true)]
async fn the_rehearsal_status_and_start() {
    let w = World::new(Setup {
        last_job_id: Some(8),
        ..Setup::default()
    })
    .await;
    let c = w.check(json!({"kind": "bundled"})).await;
    let st = ipc("ipc_fw_start_rehearsal.json");
    let mut p = st["params"].clone();
    p["confirm"]["sha256"] = c["image"]["sha256"].clone();
    assert_eq!(w.call("fw.start", p).await.unwrap(), st["result"]);
    let s = w.stage(Stage::Catch).await;
    assert!(s.job.as_ref().unwrap().dry_run);
    w.shutdown().await;
    // the rehearsal of ipc_fw_status_rehearsed.json: route command; the keyboard links again after
    let w = World::new(Setup {
        last_job_id: Some(8),
        ..Setup::default()
    })
    .await;
    w.start(json!({"kind": "bundled"}), json!({"dry_run": true}))
        .await;
    w.flash_mode(Duration::from_secs(1)).await;
    w.finished().await;
    w.boots("0.2.0", B020);
    w.until("linked again", |s| {
        s.keyboard.as_ref().is_some_and(|k| k.linked)
    })
    .await;
    status_like(&w, "ipc_fw_status_rehearsed.json").await;
    w.shutdown().await;
}

/// Cancelled in `connecting` (a hard reset: the installed firmware starts again; `ipc_fw_cancel.json`) and in
/// `entering` (the keyboard waits in flash mode).
#[tokio::test(start_paused = true)]
async fn the_cancelled_statuses() {
    let w = World::new(Setup::default()).await;
    let g = w.gate("connecting");
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.flash_mode(Duration::from_secs(1)).await;
    w.reach(&g).await;
    let cancel = ipc("ipc_fw_cancel.json");
    let fut = w.call("fw.cancel", cancel["params"].clone());
    let opener = {
        let g = g.clone();
        async move {
            tokio::task::yield_now().await;
            g.open();
        }
    };
    let (res, ()) = tokio::join!(fut, opener);
    let res = res.unwrap();
    assert_eq!(res["job"]["result"]["reason"]["kind"], "cancelled");
    // the installed firmware starts again and links: the fixture's status
    w.boots("0.2.0", B020);
    w.until("linked again", |s| {
        s.keyboard.as_ref().is_some_and(|k| k.linked)
    })
    .await;
    assert_like(&w.status_json().await, &cancel["result"], "fw.cancel");
    status_like(&w, "ipc_fw_status_not_flashed_cancelled.json").await;
    w.shutdown().await;

    let w = World::new(Setup::default()).await;
    let id = w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.flash_mode(Duration::from_secs(1)).await;
    w.until("the console", |s| {
        s.keyboard.as_ref().is_some_and(|k| k.console)
    })
    .await;
    let s = w.call("fw.cancel", json!({"job_id": id})).await.unwrap();
    assert_eq!(
        s["job"]["result"]["reason"]["kind"],
        "cancelled_in_flash_mode"
    );
    status_like(&w, "ipc_fw_status_not_flashed_cancelled_in_flash_mode.json").await;
    assert!(
        w.chips.chip().calls().is_empty(),
        "the console was never opened"
    );
    w.shutdown().await;
}

/// `fw.start` of a recovery (job 8) and of the previous image (job 10, `allow_older`).
#[tokio::test(start_paused = true)]
async fn the_recovery_and_previous_starts() {
    let mut j = fixture("journal_write_interrupted.json");
    j["target"]["sha256"] = json!(sha_hex(&img030().0));
    let w = World::new(Setup {
        journal: Some(j),
        stored: vec![img030()],
        ..Setup::console("0.2.0", B020)
    })
    .await;
    let st = ipc("ipc_fw_start_recovery.json");
    let mut p = st["params"].clone();
    p["confirm"]["sha256"] = json!(sha_hex(&img030().0));
    assert_eq!(w.call("fw.start", p).await.unwrap(), st["result"]);
    w.shutdown().await;

    let w = World::new(Setup {
        last_job_id: Some(9),
        previous: Some(sha_hex(&img020().0)),
        stored: vec![img020()],
        ..Setup::linked("0.3.0", B030)
    })
    .await;
    let st = ipc("ipc_fw_start_previous.json");
    let mut p = st["params"].clone();
    p["confirm"]["sha256"] = json!(sha_hex(&img020().0));
    assert_eq!(w.call("fw.start", p).await.unwrap(), st["result"]);
    w.shutdown().await;
}

/// The `-32010` and `-32602` errors of `ipc_fw_error_*.json` not reproduced elsewhere (busy, locked, unavailable:
/// `fw_job.rs`; no_job: above).
#[tokio::test(start_paused = true)]
async fn the_error_files() {
    let err_like = |have: &Value, file: &str| {
        let want = ipc(file)["error"].clone();
        assert_like(have, &want, file);
    };
    // the same build
    let w = World::new(Setup::linked("0.3.0", B030)).await;
    let e = ipc("ipc_fw_error_refused_same_build.json");
    let mut p = e["params"].clone();
    p["confirm"]["sha256"] = json!(sha_hex(&img030().0));
    err_like(
        &w.call("fw.start", p).await.unwrap_err(),
        "ipc_fw_error_refused_same_build.json",
    );
    // an older file without allow_older
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("m80fw.bin");
    write_image(&file, &img020());
    let e = ipc("ipc_fw_error_refused_older.json");
    let mut p = e["params"].clone();
    p["source"]["path"] = json!(file.display().to_string());
    p["confirm"]["sha256"] = json!(sha_hex(&img020().0));
    err_like(
        &w.call("fw.start", p).await.unwrap_err(),
        "ipc_fw_error_refused_older.json",
    );
    w.shutdown().await;
    // another keyboard confirmed
    let w = World::new(Setup::default()).await;
    let e = ipc("ipc_fw_error_refused_confirm_mismatch.json");
    let mut p = e["params"].clone();
    p["confirm"]["sha256"] = json!(sha_hex(&img030().0));
    err_like(
        &w.call("fw.start", p).await.unwrap_err(),
        "ipc_fw_error_refused_confirm_mismatch.json",
    );
    // three refusals of the image: another chip, a 16 MB header, no manifest
    let (mut bytes, _) = img030();
    bytes[12..14].copy_from_slice(&0x0Du16.to_le_bytes());
    bytes[3] = (4 << 4) | (bytes[3] & 0x0F);
    let n = bytes.len() - 32;
    use sha2::Digest;
    let h = sha2::Sha256::digest(&bytes[..n]);
    bytes[n..].copy_from_slice(&h);
    let bad = dir.path().join("odd").join("m80fw.bin");
    std::fs::create_dir_all(bad.parent().unwrap()).unwrap();
    std::fs::write(&bad, &bytes).unwrap();
    let e = ipc("ipc_fw_error_refused_image.json");
    let mut p = e["params"].clone();
    p["source"]["path"] = json!(bad.display().to_string());
    err_like(
        &w.call("fw.start", p).await.unwrap_err(),
        "ipc_fw_error_refused_image.json",
    );
    // -32602
    let e = ipc("ipc_fw_error_invalid_params.json");
    assert_eq!(
        w.call("fw.start", e["params"].clone()).await.unwrap_err(),
        e["error"]
    );
    // not cancellable while writing; fw.retry while not waiting for an answer
    let g = w.gate("write");
    let id = w.start(json!({"kind": "bundled"}), Value::Null).await;
    assert_eq!(id, 7);
    w.flash_mode(Duration::from_secs(1)).await;
    w.reach(&g).await;
    let e = ipc("ipc_fw_error_not_cancellable.json");
    assert_eq!(
        w.call("fw.cancel", e["params"].clone()).await.unwrap_err(),
        e["error"]
    );
    let e = ipc("ipc_fw_error_bad_state.json");
    assert_eq!(
        w.call("fw.retry", e["params"].clone()).await.unwrap_err(),
        e["error"]
    );
    g.open();
    w.shutdown().await;
}

/// The same methods over the real local socket (JSON-RPC as `host/docs/IPC.md`), real clock.
#[cfg(unix)]
#[tokio::test]
async fn over_the_real_socket() {
    use m80_ipc::local::Listener;
    use m80_ipc::Client;
    let w = World::new(Setup::default()).await;
    let dir = tempfile::tempdir().unwrap();
    let path: PathBuf = dir.path().join("m80d.sock");
    let listener = Listener::bind(&path.display().to_string()).await.unwrap();
    let stop = tokio_util::sync::CancellationToken::new();
    tokio::spawn(m80d::ipc::serve(listener, w.t.h.clone(), stop.clone()));
    let mut client = Client::connect(&path.display().to_string()).await.unwrap();
    let s: Value = client.call("fw.status", &json!({})).await.unwrap();
    assert_like(
        &s,
        &ipc("ipc_fw_status_idle_update.json")["result"],
        "fw.status over the socket",
    );
    let c: Value = client
        .call("fw.check", &json!({"source": {"kind": "bundled"}}))
        .await
        .unwrap();
    assert_like(
        &c,
        &ipc("ipc_fw_check_update_command.json")["result"],
        "fw.check over the socket",
    );
    w.locked.store(true, std::sync::atomic::Ordering::SeqCst);
    let e = client
        .call::<_, Value>("fw.start", &json!({"source": {"kind": "bundled"}, "confirm": {"sha256": c["image"]["sha256"], "device_id": KB}}))
        .await
        .unwrap_err();
    match e {
        m80_ipc::ClientError::Rpc(obj) => {
            assert_eq!(
                serde_json::to_value(obj).unwrap(),
                ipc("ipc_fw_error_locked.json")["error"]
            )
        }
        other => panic!("{other:?}"),
    }
    let mut notes = client.take_notifications().unwrap();
    client
        .subscribe(&[m80_ipc::api::Topic::named("fw").unwrap()])
        .await
        .unwrap();
    let n = tokio::time::timeout(Duration::from_secs(10), notes.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(n.method, "fw");
    assert_like(
        &n.params,
        &ipc("ipc_fw_subscribe.json")["first_notification"]["params"],
        "subscribe",
    );
    stop.cancel();
    w.shutdown().await;
}

/// Every `ipc_fw_*.json` is reproduced by a test (this map names it), so a fixture added later fails here until it
/// is.
#[test]
fn every_ipc_file_is_reproduced() {
    let by: &[(&str, &str)] = &[
        ("ipc_fw_cancel.json", "fw_ipc.rs the_cancelled_statuses"),
        ("ipc_fw_check_", "fw_ipc.rs every_check_result_file"),
        (
            "ipc_fw_dismiss.json",
            "fw_ipc.rs the_statuses_of_an_update_by_command; fw_sequences.rs command_update",
        ),
        ("ipc_fw_error_bad_state.json", "fw_ipc.rs the_error_files"),
        (
            "ipc_fw_error_busy.json",
            "fw_job.rs one_job_at_a_time_and_none_without_the_environment",
        ),
        (
            "ipc_fw_error_invalid_params.json",
            "fw_ipc.rs the_error_files",
        ),
        (
            "ipc_fw_error_locked.json",
            "fw_job.rs refused_while_the_computer_is_locked; fw_ipc.rs over_the_real_socket",
        ),
        (
            "ipc_fw_error_no_job.json",
            "fw_ipc.rs the_statuses_of_an_update_by_command",
        ),
        (
            "ipc_fw_error_not_cancellable.json",
            "fw_ipc.rs the_error_files",
        ),
        ("ipc_fw_error_refused_", "fw_ipc.rs the_error_files"),
        (
            "ipc_fw_error_unavailable.json",
            "fw_job.rs one_job_at_a_time_and_none_without_the_environment",
        ),
        ("ipc_fw_retry.json", "fw_sequences.rs catch_lost_race"),
        (
            "ipc_fw_start.json",
            "fw_ipc.rs the_statuses_of_an_update_by_command",
        ),
        (
            "ipc_fw_start_previous.json",
            "fw_ipc.rs the_recovery_and_previous_starts",
        ),
        (
            "ipc_fw_start_recovery.json",
            "fw_ipc.rs the_recovery_and_previous_starts",
        ),
        (
            "ipc_fw_start_rehearsal.json",
            "fw_ipc.rs the_rehearsal_status_and_start",
        ),
        (
            "ipc_fw_status_catch_",
            "fw_ipc.rs the_statuses_of_the_catch",
        ),
        (
            "ipc_fw_status_checking.json",
            "fw_ipc.rs the_statuses_of_an_update_by_command",
        ),
        (
            "ipc_fw_status_confirming.json",
            "fw_ipc.rs the_statuses_of_an_update_by_command",
        ),
        (
            "ipc_fw_status_connecting.json",
            "fw_ipc.rs the_statuses_of_an_update_by_command",
        ),
        (
            "ipc_fw_status_entering.json",
            "fw_ipc.rs the_statuses_of_an_update_by_command",
        ),
        ("ipc_fw_status_idle_", "fw_ipc.rs the_idle_statuses"),
        (
            "ipc_fw_status_not_flashed_cancelled",
            "fw_ipc.rs the_cancelled_statuses",
        ),
        (
            "ipc_fw_status_not_flashed_port_busy.json",
            "fw_job.rs port_busy",
        ),
        (
            "ipc_fw_status_not_flashed_timed_out.json",
            "fw_ipc.rs the_statuses_of_the_catch",
        ),
        (
            "ipc_fw_status_preparing.json",
            "fw_ipc.rs the_statuses_of_an_update_by_command",
        ),
        (
            "ipc_fw_status_recovery_at_start.json",
            "fw_startup.rs recovery_at_start",
        ),
        (
            "ipc_fw_status_refused_boot_region.json",
            "fw_faults.rs fault_boot_region",
        ),
        (
            "ipc_fw_status_refused_device_mac.json",
            "fw_faults.rs fault_mac",
        ),
        (
            "ipc_fw_status_rehearsed.json",
            "fw_ipc.rs the_rehearsal_status_and_start",
        ),
        (
            "ipc_fw_status_restarting.json",
            "fw_ipc.rs the_statuses_of_an_update_by_command",
        ),
        (
            "ipc_fw_status_restarting_replug.json",
            "fw_job.rs stopped_not_started_after_the_replug_request",
        ),
        (
            "ipc_fw_status_stopped_not_started.json",
            "fw_job.rs stopped_not_started_after_the_replug_request",
        ),
        (
            "ipc_fw_status_stopped_other_build.json",
            "fw_job.rs stopped_other_build",
        ),
        (
            "ipc_fw_status_stopped_unconfirmed.json",
            "fw_job.rs stopped_unconfirmed_then_recovery_and_put_back",
        ),
        (
            "ipc_fw_status_stopped_unconfirmed_no_previous.json",
            "fw_job.rs stopped_unconfirmed_no_previous_after_45_s",
        ),
        (
            "ipc_fw_status_updated.json",
            "fw_ipc.rs the_statuses_of_an_update_by_command",
        ),
        (
            "ipc_fw_status_verifying.json",
            "fw_ipc.rs the_statuses_of_an_update_by_command",
        ),
        (
            "ipc_fw_status_write_interrupted_verify_failed.json",
            "fw_faults.rs fault_readback_flip",
        ),
        (
            "ipc_fw_status_writing.json",
            "fw_ipc.rs the_statuses_of_an_update_by_command",
        ),
        (
            "ipc_fw_subscribe.json",
            "fw_ipc.rs the_idle_statuses, over_the_real_socket",
        ),
    ];
    let mut names: Vec<String> = std::fs::read_dir(fixtures_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("ipc_fw_"))
        .collect();
    names.sort();
    assert!(names.len() >= 60, "{}", names.len());
    for n in &names {
        let hit = by
            .iter()
            .filter(|(p, _)| {
                if p.ends_with(".json") {
                    n == p
                } else {
                    n.starts_with(p)
                }
            })
            .count();
        assert_eq!(hit, 1, "{n}: reproduced by which test?");
    }
}
