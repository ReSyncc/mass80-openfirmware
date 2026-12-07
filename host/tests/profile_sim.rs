//! m80-sim channel 7 (`docs/contracts/profiles/channel.md`), driven by a bare host session (no
//! m80d): every request vector of `fixtures/vectors.json` gets its response vector byte for byte
//! from a matching SD state, the ACTIVE EVTs equal theirs, and every row of "Errors" holds.

use std::path::Path;
use std::time::Duration;

use m80_link::handshake::{handshake, HelloConfig};
use m80_link::{Connector, IncomingRequest, Session, SessionConfig, SessionHandle};
use m80_proto::chan::files::{WriteBegin, WriteChunk, WriteEnd};
use m80_proto::chan::profile::{
    self as chan, method, ActiveEvt, Begin, Commit, Files, Forget, HostId, ListRsp, Rev, StateRsp,
};
use m80_proto::msg::{Bytes, Message};
use m80_proto::{from_hex, to_hex, Frame, Kind};
use m80_sim::chan::profile::{self as simprofile, ProfileState};
use m80_sim::{Sim, SimConfig};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::{broadcast, mpsc};
use tokio::time::timeout;

const WORK: &str = "000102030405060708090a0b0c0d0e0f";
const STUDIO: &str = "a0a1a2a3a4a5a6a7a8a9aaabacadaeaf";
const REV_OLD: &str = "f7d4aa004980f591";
const REV_NEW: &str = "ba334df4ccf02199";
const REV_STUDIO: &str = "afeb709bae33cfc5";

fn repo() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn json(rel: &str) -> Value {
    let p = repo().join(rel);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// The bytes of a theme section fixture (`docs/contracts/theme/fixtures/section_<id>.json`).
fn section(id: &str) -> Vec<u8> {
    from_hex(
        json(&format!("docs/contracts/theme/fixtures/section_{id}.json"))["cbor_hex"]
            .as_str()
            .unwrap(),
    )
    .unwrap()
}

fn sha(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}

fn host(h: &str) -> HostId {
    HostId::from_hex(h).unwrap()
}

fn rev(r: &str) -> Rev {
    Rev::from_hex(r).unwrap()
}

/// A golden vector by name: (kind, method, payload).
fn vector(name: &str) -> (Kind, u16, Vec<u8>) {
    let all = json("docs/contracts/profiles/fixtures/vectors.json");
    let v = all
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == name)
        .unwrap_or_else(|| panic!("no vector {name}"));
    (
        Kind::from_u8(v["kind"].as_u64().unwrap() as u8).unwrap(),
        v["method"].as_u64().unwrap() as u16,
        from_hex(v["payload_hex"].as_str().unwrap()).unwrap(),
    )
}

struct Dev {
    sim: Sim,
    _sd: tempfile::TempDir,
}

impl Dev {
    fn new() -> Dev {
        let sd = tempfile::tempdir().unwrap();
        let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
        simprofile::start(&sim);
        Dev { sim, _sd: sd }
    }

    fn root(&self) -> &Path {
        self.sim.root()
    }

    fn seed_work_graphite(&self) {
        simprofile::seed(
            self.root(),
            host(WORK),
            rev(REV_OLD),
            "Work Mac",
            &[("theme", &section("graphite"))],
        )
        .unwrap();
    }

    fn state(&self) -> (ActiveEvt, Option<Rev>, u64) {
        self.sim.with(|s| {
            let p = s.ext_ref::<ProfileState>().unwrap();
            (p.active, p.begun(), p.activations)
        })
    }
}

/// A host session: HELLO with `host_id`, the device's EVTs on the receiver.
struct Host {
    s: SessionHandle,
    evts: broadcast::Receiver<Frame>,
    _reqs: mpsc::Receiver<IncomingRequest>,
}

async fn connect(sim: &Sim, host_id: Option<&str>, max_frame: u32) -> Host {
    let transport = sim.connector().connect().await.unwrap();
    let (in_tx, reqs) = mpsc::channel(16);
    let (ev_tx, evts) = broadcast::channel(64);
    let s = Session::spawn(transport, SessionConfig::default(), in_tx, ev_tx);
    let hello = HelloConfig {
        host_id: host_id.map(|h| host(h).0),
        max_frame,
        ..HelloConfig::default()
    };
    handshake(&s, &hello).await.unwrap();
    Host {
        s,
        evts,
        _reqs: reqs,
    }
}

impl Host {
    /// A REQ; the reply as (kind, payload).
    async fn req(&self, m: u16, payload: Vec<u8>) -> (Kind, Vec<u8>) {
        let f = self.s.request_reply(chan::ID, m, payload).await.unwrap();
        (f.kind, f.payload)
    }

    /// The next ACTIVE EVT.
    async fn active(&mut self) -> Vec<u8> {
        timeout(Duration::from_secs(60), async {
            loop {
                let f = self.evts.recv().await.unwrap();
                if f.chan == chan::ID && f.method == method::ACTIVE {
                    assert_eq!(f.kind, Kind::Evt);
                    return f.payload;
                }
            }
        })
        .await
        .expect("ACTIVE")
    }

    /// Uploads `data` to `path` through the files channel.
    async fn put(&self, path: &str, data: &[u8]) {
        let b = self
            .s
            .call(&WriteBegin {
                path: path.into(),
                size: data.len() as u64,
                sha256: sha(data),
            })
            .await
            .unwrap();
        let mut off = 0usize;
        while off < data.len() {
            let end = (off + b.chunk as usize).min(data.len());
            self.s
                .call(&WriteChunk {
                    xfer: b.xfer,
                    off: off as u64,
                    data: Bytes(data[off..end].to_vec()),
                })
                .await
                .unwrap();
            off = end;
        }
        self.s.call(&WriteEnd { xfer: b.xfer }).await.unwrap();
    }
}

fn err(code: u32, msg: &str) -> (Kind, Vec<u8>) {
    (
        Kind::Err,
        m80_proto::msg::ErrPayload::new(m80_proto::msg::ErrorCode::from_code(code), msg).encode(),
    )
}

fn assert_vector(got: (Kind, Vec<u8>), name: &str) {
    let (kind, _, payload) = vector(name);
    assert_eq!(got.0, kind, "{name}");
    assert_eq!(to_hex(&got.1), to_hex(&payload), "{name}");
}

fn begin(r: &str) -> Vec<u8> {
    Begin {
        rev: rev(r),
        name: "Work Mac".into(),
    }
    .encode()
}

fn commit(r: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    Commit {
        rev: rev(r),
        manifest: Files(files.iter().map(|(p, b)| (p.to_string(), sha(b))).collect()),
    }
    .encode()
}

#[tokio::test(start_paused = true)]
async fn state_vectors_from_matching_sd_states() {
    // cached Work Mac (graphite, old rev)
    let d = Dev::new();
    d.seed_work_graphite();
    let mut h = connect(&d.sim, Some(WORK), 4096).await;
    let (_, _, req) = vector("profile_state_req");
    assert_vector(h.req(method::STATE, req.clone()).await, "profile_state_rsp");
    assert_vector((Kind::Evt, h.active().await), "profile_active_cache");
    // nothing cached for this host
    let d = Dev::new();
    let h = connect(&d.sim, Some(WORK), 4096).await;
    assert_vector(
        h.req(method::STATE, req.clone()).await,
        "profile_state_rsp_not_cached",
    );
    // no host id in HELLO
    let mut h = connect(&d.sim, None, 4096).await;
    assert_vector(h.req(method::STATE, req).await, "profile_state_rsp_no_host");
    assert_vector((Kind::Evt, h.active().await), "profile_active_neutral");
}

#[tokio::test(start_paused = true)]
async fn begin_commit_vectors_and_the_sync_activation() {
    let d = Dev::new();
    d.seed_work_graphite();
    let mut h = connect(&d.sim, Some(WORK), 4096).await;
    assert_vector((Kind::Evt, h.active().await), "profile_active_cache");
    let paper = section("paper");
    // COMMIT without BEGIN: rev
    let (_, _, commit_req) = vector("profile_commit_req");
    assert_vector(
        h.req(method::COMMIT, commit_req.clone()).await,
        "profile_commit_err_rev",
    );
    let (_, _, begin_req) = vector("profile_begin_req");
    assert_vector(
        h.req(method::BEGIN, begin_req.clone()).await,
        "profile_begin_rsp",
    );
    assert_eq!(d.state().1, Some(rev(REV_NEW)));
    // nothing staged, and the cached file has another hash: missing
    assert_vector(
        h.req(method::COMMIT, commit_req.clone()).await,
        "profile_commit_err_missing",
    );
    // a staged file of the wrong content: hash mismatch; nothing changed, BEGIN still valid
    let staging = format!("/hosts/{WORK}/.incoming/theme.cbor");
    h.put(&staging, &section("slate")).await;
    assert_vector(
        h.req(method::COMMIT, commit_req.clone()).await,
        "profile_commit_err_hash",
    );
    assert_eq!(simprofile::active(&d.sim).rev, Some(rev(REV_OLD)));
    // the right file: committed, then ACTIVE sync
    h.put(&staging, &paper).await;
    assert_vector(
        h.req(method::COMMIT, commit_req).await,
        "profile_commit_rsp",
    );
    assert_vector((Kind::Evt, h.active().await), "profile_active_sync");
    let c = simprofile::cached(d.root(), &host(WORK)).unwrap();
    assert_eq!(c.manifest.rev, rev(REV_NEW));
    assert_eq!(c.bytes, paper.len() as u64);
    assert!(
        !d.root().join(format!("hosts/{WORK}/.incoming")).exists(),
        "staging cleared"
    );
    // STATE now reports the new profile
    let (k, p) = h.req(method::STATE, vec![]).await;
    assert_eq!(k, Kind::Rsp);
    let s = StateRsp::decode(&p).unwrap();
    assert_eq!(
        (s.rev, s.name.as_deref()),
        (Some(rev(REV_NEW)), Some("Work Mac"))
    );
    // BEGIN without a host id in HELLO
    let h2 = connect(&d.sim, None, 4096).await;
    assert_vector(
        h2.req(method::BEGIN, begin_req).await,
        "profile_begin_err_no_host",
    );
}

#[tokio::test(start_paused = true)]
async fn commit_keeps_files_with_a_matching_hash_and_removes_unlisted_ones() {
    let d = Dev::new();
    let theme = section("graphite");
    let deck = b"deck v1".to_vec();
    simprofile::seed(
        d.root(),
        host(WORK),
        rev(REV_OLD),
        "Work Mac",
        &[("theme", &theme), ("deck", &deck)],
    )
    .unwrap();
    let h = connect(&d.sim, Some(WORK), 4096).await;
    // keep theme (same hash), drop deck (not listed), add plugins (staged)
    let plugins = b"plugins".to_vec();
    assert_eq!(h.req(method::BEGIN, begin(REV_NEW)).await.0, Kind::Rsp);
    h.put(&format!("/hosts/{WORK}/.incoming/plugins.cbor"), &plugins)
        .await;
    h.put(&format!("/hosts/{WORK}/.incoming/stray.cbor"), b"stray")
        .await;
    let c = commit(
        REV_NEW,
        &[("theme.cbor", &theme), ("plugins.cbor", &plugins)],
    );
    assert_eq!(h.req(method::COMMIT, c).await.0, Kind::Rsp);
    let dir = d.root().join(format!("hosts/{WORK}"));
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["manifest.cbor", "plugins.cbor", "theme.cbor"]);
}

#[tokio::test(start_paused = true)]
async fn forget_and_list_vectors() {
    let d = Dev::new();
    let paper = section("paper");
    simprofile::seed(
        d.root(),
        host(WORK),
        rev(REV_NEW),
        "Work Mac",
        &[("theme", &paper)],
    )
    .unwrap();
    simprofile::seed(
        d.root(),
        host(STUDIO),
        rev(REV_STUDIO),
        "Studio Mac",
        &[("theme", &paper)],
    )
    .unwrap();
    let mut h = connect(&d.sim, Some(WORK), 4096).await;
    h.active().await;
    simprofile::set_last_used(&d.sim, host(WORK), 1_794_500_000);
    simprofile::set_last_used(&d.sim, host(STUDIO), 1_794_413_600);
    let (_, _, list_req) = vector("profile_list_req");
    assert_vector(
        h.req(method::LIST, list_req.clone()).await,
        "profile_list_rsp",
    );
    let (_, _, forget_req) = vector("profile_forget_req");
    assert_vector(
        h.req(method::FORGET, forget_req.clone()).await,
        "profile_forget_rsp",
    );
    assert!(!d.root().join(format!("hosts/{STUDIO}")).exists());
    assert_vector(
        h.req(method::FORGET, forget_req).await,
        "profile_forget_err",
    );
    let l = ListRsp::decode(&h.req(method::LIST, list_req).await.1).unwrap();
    assert_eq!(l.profiles.len(), 1);
    // FORGET of the active profile: neutral, announced
    let own = Forget {
        host_id: host(WORK),
    }
    .encode();
    assert_eq!(h.req(method::FORGET, own).await.0, Kind::Rsp);
    assert_vector((Kind::Evt, h.active().await), "profile_active_neutral");
    assert_eq!(simprofile::active(&d.sim), ActiveEvt::NEUTRAL);
}

#[tokio::test(start_paused = true)]
async fn no_sd_card_answers_err_4_everywhere_and_runs_neutral() {
    let d = Dev::new();
    d.seed_work_graphite();
    d.sim.update(|s| s.sd.absent = true);
    let mut h = connect(&d.sim, Some(WORK), 4096).await;
    assert_vector((Kind::Evt, h.active().await), "profile_active_neutral");
    let (_, _, state_req) = vector("profile_state_req");
    assert_vector(h.req(method::STATE, state_req).await, "profile_err_no_sd");
    for (m, p) in [
        (method::BEGIN, begin(REV_NEW)),
        (method::COMMIT, commit(REV_NEW, &[])),
        (
            method::FORGET,
            Forget {
                host_id: host(STUDIO),
            }
            .encode(),
        ),
        (method::LIST, vec![]),
    ] {
        assert_eq!(
            h.req(m, p).await,
            err(4, chan::err::NO_SD_CARD),
            "method {m}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn errors_table() {
    use m80_proto::Value;
    let d = Dev::new();
    let h = connect(&d.sim, Some(WORK), 4096).await;
    let map = |e: Vec<(&str, Value)>| {
        Value::Map(e.into_iter().map(|(k, v)| (Value::text(k), v)).collect()).to_canonical()
    };
    // ERR 2 naming the key: missing, ill-typed, outside the limits
    for (m, payload, key) in [
        (method::BEGIN, map(vec![("name", Value::text("x"))]), "rev"),
        (
            method::BEGIN,
            map(vec![
                ("rev", Value::Bytes(vec![1; 7])),
                ("name", Value::text("x")),
            ]),
            "rev",
        ),
        (
            method::BEGIN,
            map(vec![("rev", Value::Bytes(vec![1; 8]))]),
            "name",
        ),
        (
            method::BEGIN,
            map(vec![
                ("rev", Value::Bytes(vec![1; 8])),
                ("name", Value::text("")),
            ]),
            "name",
        ),
        (
            method::BEGIN,
            map(vec![
                ("rev", Value::Bytes(vec![1; 8])),
                ("name", Value::text("x".repeat(49))),
            ]),
            "name",
        ),
        (
            method::BEGIN,
            map(vec![
                ("rev", Value::Bytes(vec![1; 8])),
                ("name", Value::from(3u64)),
            ]),
            "name",
        ),
        (
            method::COMMIT,
            map(vec![("rev", Value::Bytes(vec![1; 8]))]),
            "manifest",
        ),
        (
            method::COMMIT,
            map(vec![
                ("rev", Value::Bytes(vec![1; 8])),
                (
                    "manifest",
                    Value::Map(vec![(Value::text("a/b.cbor"), Value::Bytes(vec![0; 32]))]),
                ),
            ]),
            "manifest",
        ),
        (
            method::COMMIT,
            map(vec![
                ("rev", Value::Bytes(vec![1; 8])),
                (
                    "manifest",
                    Value::Map(vec![(
                        Value::text("manifest.cbor"),
                        Value::Bytes(vec![0; 32]),
                    )]),
                ),
            ]),
            "manifest",
        ),
        (
            method::COMMIT,
            map(vec![
                ("rev", Value::Bytes(vec![1; 8])),
                (
                    "manifest",
                    Value::Map(
                        (0..17)
                            .map(|i| (Value::text(format!("s{i}.cbor")), Value::Bytes(vec![0; 32])))
                            .collect(),
                    ),
                ),
            ]),
            "manifest",
        ),
        (
            method::COMMIT,
            map(vec![
                ("rev", Value::Bytes(vec![1; 8])),
                (
                    "manifest",
                    Value::Map(vec![(Value::text("theme.cbor"), Value::Bytes(vec![0; 31]))]),
                ),
            ]),
            "manifest",
        ),
        (
            method::FORGET,
            map(vec![("host_id", Value::Bytes(vec![1; 15]))]),
            "host_id",
        ),
        (method::FORGET, map(vec![]), "host_id"),
    ] {
        assert_eq!(h.req(m, payload).await, err(2, key), "method {m} key {key}");
    }
    // unknown methods (ACTIVE is an EVT of the device)
    for m in [method::ACTIVE, 7, 99] {
        assert_eq!(
            h.req(m, vec![]).await,
            err(1, "unknown method"),
            "method {m}"
        );
    }
    // ERR 5 without a host id
    let anon = connect(&d.sim, None, 4096).await;
    assert_eq!(
        anon.req(method::BEGIN, begin(REV_NEW)).await,
        err(5, chan::err::NO_HOST_ID)
    );
    assert_eq!(
        anon.req(method::COMMIT, commit(REV_NEW, &[])).await,
        err(5, chan::err::NO_HOST_ID)
    );
    // COMMIT rev: another rev than BEGIN, and a BEGIN discarded by a HELLO
    let h = connect(&d.sim, Some(WORK), 4096).await;
    assert_eq!(h.req(method::BEGIN, begin(REV_NEW)).await.0, Kind::Rsp);
    assert_eq!(
        h.req(method::COMMIT, commit(REV_OLD, &[])).await,
        err(2, "rev")
    );
    let h = connect(&d.sim, Some(WORK), 4096).await;
    assert_eq!(
        h.req(method::COMMIT, commit(REV_NEW, &[])).await,
        err(2, "rev")
    );
    // missing, hash mismatch: messages name the path
    assert_eq!(h.req(method::BEGIN, begin(REV_NEW)).await.0, Kind::Rsp);
    let theme = section("paper");
    assert_eq!(
        h.req(method::COMMIT, commit(REV_NEW, &[("theme.cbor", &theme)]))
            .await,
        err(4, "missing theme.cbor")
    );
    h.put(&format!("/hosts/{WORK}/.incoming/theme.cbor"), b"other")
        .await;
    assert_eq!(
        h.req(method::COMMIT, commit(REV_NEW, &[("theme.cbor", &theme)]))
            .await,
        err(7, "hash mismatch theme.cbor")
    );
    // the card is full
    h.put(&format!("/hosts/{WORK}/.incoming/theme.cbor"), &theme)
        .await;
    let used = d.sim.with(|s| s.sd.used_bytes());
    d.sim.update(|s| s.sd.total_bytes = used);
    assert_eq!(
        h.req(method::COMMIT, commit(REV_NEW, &[("theme.cbor", &theme)]))
            .await,
        err(6, chan::err::NO_SPACE)
    );
    d.sim.update(|s| s.sd.total_bytes = 8 << 30);
    assert_eq!(
        h.req(method::COMMIT, commit(REV_NEW, &[("theme.cbor", &theme)]))
            .await
            .0,
        Kind::Rsp,
        "nothing changed on error: the same COMMIT succeeds once there is space"
    );
    // FORGET of a host nothing is cached for
    assert_eq!(
        h.req(
            method::FORGET,
            Forget {
                host_id: host(STUDIO)
            }
            .encode()
        )
        .await,
        err(4, chan::err::NOT_CACHED)
    );
}

#[tokio::test(start_paused = true)]
async fn staging_is_discarded_by_hello_and_boot_and_broken_profiles_vanish() {
    let d = Dev::new();
    d.seed_work_graphite();
    let h = connect(&d.sim, Some(WORK), 4096).await;
    assert_eq!(h.req(method::BEGIN, begin(REV_NEW)).await.0, Kind::Rsp);
    h.put(
        &format!("/hosts/{WORK}/.incoming/theme.cbor"),
        &section("paper"),
    )
    .await;
    let staging = d.root().join(format!("hosts/{WORK}/.incoming"));
    assert!(staging.join("theme.cbor").is_file());
    let _h2 = connect(&d.sim, Some(WORK), 4096).await;
    assert!(!staging.exists(), "HELLO discards the staging");
    assert_eq!(
        simprofile::active(&d.sim).rev,
        Some(rev(REV_OLD)),
        "previous profile active"
    );
    // a directory whose listed file is missing does not exist, and is removed at boot
    std::fs::remove_file(d.root().join(format!("hosts/{WORK}/theme.cbor"))).unwrap();
    assert!(simprofile::cached(d.root(), &host(WORK)).is_none());
    d.sim.restart();
    assert!(!d.root().join(format!("hosts/{WORK}")).exists());
    assert_eq!(d.state().0, ActiveEvt::NEUTRAL, "neutral after boot");
}

#[tokio::test(start_paused = true)]
async fn begin_of_a_17th_host_evicts_the_least_recently_used_other_profile() {
    let d = Dev::new();
    let ids: Vec<HostId> = (0..16u8).map(|i| HostId([i + 1; 16])).collect();
    for (i, id) in ids.iter().enumerate() {
        simprofile::seed(
            d.root(),
            *id,
            Rev([i as u8; 8]),
            &format!("Mac {i}"),
            &[("theme", b"t")],
        )
        .unwrap();
    }
    // host 0 is active (handshake), host 1 is the least recently used of the others
    let _h0 = connect(&d.sim, Some(&ids[0].hex()), 4096).await;
    for (i, id) in ids.iter().enumerate() {
        let t = if i == 0 {
            1
        } else if i == 1 {
            2
        } else {
            100 + i as u64
        };
        simprofile::set_last_used(&d.sim, *id, t);
    }
    // a session of a 17th host (nothing cached: neutral, so host 0 is no longer active)
    let h = connect(&d.sim, Some(STUDIO), 1024).await;
    assert_eq!(h.req(method::BEGIN, begin(REV_NEW)).await.0, Kind::Rsp);
    let evicted = d
        .sim
        .with(|s| s.ext_ref::<ProfileState>().unwrap().evicted.clone());
    assert_eq!(
        evicted,
        [ids[0]],
        "LRU of the others (host 0 is not active any more)"
    );
    // LIST is cut to the negotiated frame: `more`
    let (k, p) = h.req(method::LIST, vec![]).await;
    assert_eq!(k, Kind::Rsp);
    let l = ListRsp::decode(&p).unwrap();
    assert!(
        l.more && l.profiles.len() < 15,
        "{} entries",
        l.profiles.len()
    );
    assert!(Frame::max_payload(1024) >= p.len());
    let used: Vec<u64> = l.profiles.iter().map(|p| p.last_used).collect();
    let sorted = {
        let mut s = used.clone();
        s.sort_by(|a, b| b.cmp(a));
        s
    };
    assert_eq!(used, sorted, "most recently used first");
    // with the active one being the session's own and 16 cached, a 17th BEGIN spares both
    let d = Dev::new();
    for (i, id) in ids.iter().enumerate() {
        simprofile::seed(
            d.root(),
            *id,
            Rev([i as u8; 8]),
            &format!("Mac {i}"),
            &[("theme", b"t")],
        )
        .unwrap();
    }
    let h = connect(&d.sim, Some(&ids[3].hex()), 4096).await;
    for (i, id) in ids.iter().enumerate() {
        simprofile::set_last_used(&d.sim, *id, if i == 3 { 0 } else { 10 + i as u64 });
    }
    assert_eq!(h.req(method::BEGIN, begin(REV_NEW)).await.0, Kind::Rsp);
    let evicted = d
        .sim
        .with(|s| s.ext_ref::<ProfileState>().unwrap().evicted.clone());
    assert!(
        evicted.is_empty(),
        "the session's own profile exists: nothing to evict"
    );
}

#[tokio::test(start_paused = true)]
async fn last_used_follows_the_device_clock() {
    let d = Dev::new();
    d.seed_work_graphite();
    let mut h = connect(&d.sim, Some(WORK), 4096).await;
    h.active().await;
    assert_eq!(
        d.sim
            .with(|s| s.ext_ref::<ProfileState>().unwrap().last_used(&host(WORK))),
        0
    );
    let t = m80_proto::chan::control::TimeSet {
        unix_ms: 1_794_500_000_000,
        tz_min: 0,
        tz: None,
    };
    h.s.call(&t).await.unwrap();
    let l = ListRsp::decode(&h.req(method::LIST, vec![]).await.1).unwrap();
    assert_eq!(
        l.profiles[0].last_used, 1_794_500_000,
        "stamped once the clock is valid"
    );
    assert_eq!(l.profiles[0].name, "Work Mac");
}
