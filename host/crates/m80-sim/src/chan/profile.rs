//! Channel 7 — profile: the simulated device side (`docs/contracts/profiles/channel.md`), backed by
//! the simulated SD card. State lives in `SimState::ext::<ProfileState>()`.
//!
//! Storage, as on the device (`docs/contracts/profiles/README.md` "Device storage"):
//! `/hosts/<host_id hex>/manifest.cbor` + one `<section>.cbor` per file, staging in
//! `/hosts/<host_id hex>/.incoming/` (filled by the host through the files channel). A directory
//! without a valid manifest, or whose listed files are missing, does not exist for any purpose and
//! is removed at boot. Staging is discarded at boot, on every HELLO and by the next BEGIN.
//!
//! Activation ("Activation (device)"): neutral at boot; at every HELLO the session host's cached
//! profile (`cache`, current or not) or neutral; `sync` after a COMMIT; neutral after a FORGET of
//! the active profile. While a session is live every activation is announced with an ACTIVE EVT,
//! sent a tick ([`ACTIVE_DELAY`]) later by this module's task, so it follows the reply that caused
//! it (HELLO, COMMIT, FORGET). The task starts with the first request on this channel or with
//! [`start`]; activations before that are sent once it runs.
//!
//! Device time for `last_used`: the last TIME_SET of the current boot plus the time since; 0
//! before the first, and the active profile is stamped once the clock is valid. Eviction: a BEGIN
//! of a 17th host removes the least recently used profile that is neither active nor the
//! session's. Errors: every row of `channel.md` "Errors" (ERR 6 when the card has no free byte).

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use m80_link::IncomingRequest;
use m80_proto::chan::profile::{
    self as chan, err, method, ActiveEvt, Begin, Commit, Files, Forget, HostId, ListRsp,
    ProfileEntry, Rev, Source, StateRsp, StoredManifest, MAX_PROFILES,
};
use m80_proto::msg::{Ack, ErrorCode, Message};
use m80_proto::Frame;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::{Ctx, SimChannel};
use crate::sd::{DevErr, Reply};
use crate::{lock, Sim, SimState};

/// How long after the activation its ACTIVE EVT is sent (the firmware's next link tick).
pub const ACTIVE_DELAY: Duration = Duration::from_millis(50);

/// Name of the staging directory inside a profile directory.
pub const STAGING: &str = ".incoming";

/// Simulated profile state.
#[derive(Debug)]
pub struct ProfileState {
    /// The active profile (neutral at boot).
    pub active: ActiveEvt,
    /// The active profile's name ("" for neutral).
    pub active_name: String,
    /// Activations so far (the boot activation included).
    pub activations: u64,
    /// Every ACTIVE EVT sent to the host, in order.
    pub sent: Vec<ActiveEvt>,
    /// Profiles evicted by BEGIN so far.
    pub evicted: Vec<HostId>,
    /// Profiles a COMMIT installed so far: (host, rev).
    pub commits: Vec<(HostId, Rev)>,
    session_host: Option<HostId>,
    live: bool,
    begun: Option<(Rev, String)>,
    pending: VecDeque<ActiveEvt>,
    last_used: BTreeMap<HostId, u64>,
    outbox: Option<mpsc::UnboundedSender<()>>,
}

impl Default for ProfileState {
    fn default() -> Self {
        ProfileState {
            active: ActiveEvt::NEUTRAL,
            active_name: String::new(),
            activations: 0,
            sent: Vec::new(),
            evicted: Vec::new(),
            commits: Vec::new(),
            session_host: None,
            live: false,
            begun: None,
            pending: VecDeque::new(),
            last_used: BTreeMap::new(),
            outbox: None,
        }
    }
}

impl ProfileState {
    /// The session's host id (the last HELLO's), if it carried one.
    pub fn session_host(&self) -> Option<HostId> {
        self.session_host
    }

    /// The rev of the BEGIN of this session, if any.
    pub fn begun(&self) -> Option<Rev> {
        self.begun.as_ref().map(|(r, _)| *r)
    }

    /// The recorded last activation time of a profile (Unix seconds, 0 unknown).
    pub fn last_used(&self, h: &HostId) -> u64 {
        self.last_used.get(h).copied().unwrap_or(0)
    }
}

/// A cached profile on the card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cached {
    /// Its manifest.
    pub manifest: StoredManifest,
    /// Total size of its section files.
    pub bytes: u64,
}

/// `/hosts/<hex>` under the card root.
pub fn profile_dir(root: &Path, h: &HostId) -> PathBuf {
    root.join("hosts").join(h.hex())
}

/// The valid cached profile of `h`, if any.
pub fn cached(root: &Path, h: &HostId) -> Option<Cached> {
    let dir = profile_dir(root, h);
    let m = StoredManifest::decode(&fs::read(dir.join(chan::MANIFEST_FILE)).ok()?).ok()?;
    if m.v != 1 || m.host_id != *h || !m.files.valid() || !chan::valid_name(&m.name) {
        return None;
    }
    let mut bytes = 0;
    for path in m.files.0.keys() {
        bytes += fs::metadata(dir.join(path)).ok().filter(|md| md.is_file())?.len();
    }
    Some(Cached { manifest: m, bytes })
}

fn host_dirs(root: &Path) -> Vec<(HostId, PathBuf)> {
    let Ok(rd) = fs::read_dir(root.join("hosts")) else {
        return Vec::new();
    };
    let mut v: Vec<(HostId, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let h = HostId::from_hex(&name).filter(|h| h.hex() == name)?;
            e.path().is_dir().then(|| (h, e.path()))
        })
        .collect();
    v.sort();
    v
}

/// Every valid cached profile on the card, by host id.
pub fn all_cached(root: &Path) -> Vec<Cached> {
    host_dirs(root)
        .iter()
        .filter_map(|(h, _)| cached(root, h))
        .collect()
}

fn clear_staging(root: &Path) {
    for (_, dir) in host_dirs(root) {
        let _ = fs::remove_dir_all(dir.join(STAGING));
    }
}

/// Boot clean-up: staging, and directories that are not a complete profile.
fn boot_cleanup(root: &Path) {
    clear_staging(root);
    for (h, dir) in host_dirs(root) {
        if cached(root, &h).is_none() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

fn bad(key: &str) -> DevErr {
    DevErr::new(ErrorCode::BadPayload, key)
}

fn io(e: std::io::Error) -> DevErr {
    DevErr::new(ErrorCode::Internal, e.to_string())
}

fn decode<M: Message>(req: &IncomingRequest, main_key: &'static str) -> Result<M, DevErr> {
    M::decode(&req.payload).map_err(|e| bad(chan::error_key(&e).unwrap_or(main_key)))
}

/// Device time in Unix seconds, 0 while the clock is not valid (no TIME_SET this boot).
fn device_now(s: &SimState) -> u64 {
    s.time_sets
        .iter()
        .rev()
        .find(|t| t.boot == s.boot_count)
        .map_or(0, |t| {
            t.msg.unix_ms / 1000 + Instant::now().saturating_duration_since(t.at).as_secs()
        })
}

/// Makes `evt` the active profile; announced to the host while a session is live.
fn activate(s: &mut SimState, evt: ActiveEvt, name: String) {
    let now = device_now(s);
    let p = s.ext::<ProfileState>();
    p.active = evt;
    p.active_name = name;
    p.activations += 1;
    if let Some(h) = evt.host_id {
        p.last_used.insert(h, now);
    }
    if p.live {
        p.pending.push_back(evt);
        if let Some(tx) = &p.outbox {
            let _ = tx.send(());
        }
    }
}

/// The active profile activated before the clock was valid gets the current time.
fn stamp_clock(s: &mut SimState) {
    let now = device_now(s);
    let p = s.ext::<ProfileState>();
    if let Some(h) = p.active.host_id {
        if now != 0 && p.last_used(&h) == 0 {
            p.last_used.insert(h, now);
        }
    }
}

fn state(s: &SimState) -> Reply {
    let host = s.ext_ref::<ProfileState>().and_then(|p| p.session_host);
    let Some(h) = host else {
        return Ok(StateRsp::default().encode());
    };
    Ok(match cached(s.sd.root(), &h) {
        Some(c) => StateRsp {
            host_id: Some(h),
            rev: Some(c.manifest.rev),
            name: Some(c.manifest.name),
            files: Some(c.manifest.files),
        },
        None => StateRsp {
            host_id: Some(h),
            ..StateRsp::default()
        },
    }
    .encode())
}

fn begin(s: &mut SimState, b: Begin) -> Reply {
    let root = s.sd.root().to_path_buf();
    let p = s.ext::<ProfileState>();
    let h = p
        .session_host
        .ok_or_else(|| DevErr::new(ErrorCode::Denied, err::NO_HOST_ID))?;
    let active = p.active.host_id;
    let all = all_cached(&root);
    if all.len() >= MAX_PROFILES && !all.iter().any(|c| c.manifest.host_id == h) {
        let victim = all
            .iter()
            .map(|c| c.manifest.host_id)
            .filter(|v| *v != h && Some(*v) != active)
            .min_by_key(|v| (p.last_used(v), *v));
        if let Some(v) = victim {
            fs::remove_dir_all(profile_dir(&root, &v)).map_err(io)?;
            p.last_used.remove(&v);
            p.evicted.push(v);
        }
    }
    let staging = profile_dir(&root, &h).join(STAGING);
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(io)?;
    p.begun = Some((b.rev, b.name));
    Ok(Ack {}.encode())
}

fn commit(s: &mut SimState, c: Commit) -> Reply {
    let root = s.sd.root().to_path_buf();
    let free = s.sd.free_bytes();
    let p = s.ext::<ProfileState>();
    let h = p
        .session_host
        .ok_or_else(|| DevErr::new(ErrorCode::Denied, err::NO_HOST_ID))?;
    let name = match &p.begun {
        Some((rev, name)) if *rev == c.rev => name.clone(),
        _ => return Err(bad("rev")),
    };
    let dir = profile_dir(&root, &h);
    let staging = dir.join(STAGING);
    let current = cached(&root, &h).map(|c| c.manifest.files);
    let mut staged = Vec::new();
    for (path, hash) in &c.manifest.0 {
        let file = staging.join(path);
        if file.is_file() {
            if sha256(&fs::read(&file).map_err(io)?) != *hash {
                return Err(DevErr::new(
                    ErrorCode::Internal,
                    format!("{}{path}", err::HASH_MISMATCH),
                ));
            }
            staged.push(path.clone());
        } else if current.as_ref().and_then(|f| f.0.get(path)) != Some(hash) {
            return Err(DevErr::new(
                ErrorCode::NotFound,
                format!("{}{path}", err::MISSING),
            ));
        }
    }
    if free == 0 {
        return Err(DevErr::new(ErrorCode::NoSpace, err::NO_SPACE));
    }
    // Install: staged files into place, files the manifest does not list removed, then the
    // manifest (written last and renamed into place: the profile switches at once).
    for path in &staged {
        fs::rename(staging.join(path), dir.join(path)).map_err(io)?;
    }
    for e in fs::read_dir(&dir).map_err(io)?.flatten() {
        let n = e.file_name().into_string().unwrap_or_default();
        if n != chan::MANIFEST_FILE && n != STAGING && !c.manifest.0.contains_key(&n) {
            let _ = fs::remove_file(e.path());
        }
    }
    let manifest = StoredManifest {
        v: 1,
        host_id: h,
        rev: c.rev,
        name: name.clone(),
        files: Files(c.manifest.0.clone()),
    };
    let tmp = dir.join("manifest.tmp");
    fs::write(&tmp, manifest.encode()).map_err(io)?;
    fs::rename(&tmp, dir.join(chan::MANIFEST_FILE)).map_err(io)?;
    let _ = fs::remove_dir_all(&staging);
    p.begun = None;
    p.commits.push((h, c.rev));
    let evt = ActiveEvt {
        host_id: Some(h),
        rev: Some(c.rev),
        source: Source::Sync,
    };
    activate(s, evt, name);
    Ok(Ack {}.encode())
}

fn forget(s: &mut SimState, f: Forget) -> Reply {
    let root = s.sd.root().to_path_buf();
    if cached(&root, &f.host_id).is_none() {
        return Err(DevErr::new(ErrorCode::NotFound, err::NOT_CACHED));
    }
    fs::remove_dir_all(profile_dir(&root, &f.host_id)).map_err(io)?;
    let p = s.ext::<ProfileState>();
    p.last_used.remove(&f.host_id);
    if p.active.host_id == Some(f.host_id) {
        activate(s, ActiveEvt::NEUTRAL, String::new());
    }
    Ok(Ack {}.encode())
}

fn list(s: &mut SimState) -> Reply {
    let root = s.sd.root().to_path_buf();
    let room = Frame::max_payload(s.negotiated_max_frame);
    let p = s.ext::<ProfileState>();
    let mut profiles: Vec<ProfileEntry> = all_cached(&root)
        .into_iter()
        .map(|c| ProfileEntry {
            last_used: p.last_used(&c.manifest.host_id),
            host_id: c.manifest.host_id,
            name: c.manifest.name,
            rev: c.manifest.rev,
            bytes: c.bytes,
        })
        .collect();
    profiles.sort_by(|a, b| b.last_used.cmp(&a.last_used).then(a.host_id.cmp(&b.host_id)));
    let mut rsp = ListRsp {
        profiles,
        more: false,
    };
    while rsp.encode().len() > room && !rsp.profiles.is_empty() {
        rsp.profiles.pop();
        rsp.more = true;
    }
    Ok(rsp.encode())
}

fn on_session(s: &mut SimState) {
    let root = s.sd.root().to_path_buf();
    let absent = s.sd.absent;
    let host = s
        .hellos
        .last()
        .and_then(|h| h.host_id.as_ref())
        .and_then(|b| HostId::from_slice(b));
    if !absent {
        clear_staging(&root);
    }
    let p = s.ext::<ProfileState>();
    p.session_host = host;
    p.begun = None;
    p.live = true;
    match host.filter(|_| !absent).and_then(|h| cached(&root, &h)) {
        Some(c) => {
            let evt = ActiveEvt {
                host_id: Some(c.manifest.host_id),
                rev: Some(c.manifest.rev),
                source: Source::Cache,
            };
            activate(s, evt, c.manifest.name);
        }
        None => activate(s, ActiveEvt::NEUTRAL, String::new()),
    }
}

fn on_power_up(s: &mut SimState) {
    if !s.sd.absent {
        boot_cleanup(s.sd.root());
    }
    let p = s.ext::<ProfileState>();
    p.session_host = None;
    p.begun = None;
    p.live = false;
    p.pending.clear();
    activate(s, ActiveEvt::NEUTRAL, String::new());
}

/// Starts the task that sends ACTIVE EVTs for this simulator (idempotent; the first request on
/// channel 7 calls it). Tests call it right after creating the simulator, so the first session's
/// handshake activation is announced without waiting for a request.
pub fn start(sim: &Sim) {
    let rx = {
        let mut s = lock(&sim.inner.state);
        let p = s.ext::<ProfileState>();
        if p.outbox.is_some() {
            return;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        p.outbox = Some(tx);
        rx
    };
    tokio::spawn(driver(sim.clone(), rx));
}

async fn driver(sim: Sim, mut wake: mpsc::UnboundedReceiver<()>) {
    loop {
        tokio::time::sleep(ACTIVE_DELAY).await;
        while wake.try_recv().is_ok() {}
        let evts: Vec<ActiveEvt> = sim.update(|s| s.ext::<ProfileState>().pending.drain(..).collect());
        for evt in evts {
            let Some(session) = sim.session() else { break };
            match session.notify(chan::ID, method::ACTIVE, evt.encode()).await {
                Ok(()) => sim.update(|s| s.ext::<ProfileState>().sent.push(evt)),
                Err(e) => tracing::debug!(error = %e, "sim: ACTIVE not sent"),
            }
        }
        if wake.recv().await.is_none() {
            return;
        }
    }
}

/// The active profile.
pub fn active(sim: &Sim) -> ActiveEvt {
    sim.with(|s| s.ext_ref::<ProfileState>().map_or(ActiveEvt::NEUTRAL, |p| p.active))
}

/// The ACTIVE EVTs sent so far.
pub fn sent(sim: &Sim) -> Vec<ActiveEvt> {
    sim.with(|s| s.ext_ref::<ProfileState>().map_or_else(Vec::new, |p| p.sent.clone()))
}

/// Sets the recorded last activation time of a profile (tests: LIST order and values).
pub fn set_last_used(sim: &Sim, h: HostId, unix_s: u64) {
    sim.update(|s| {
        s.ext::<ProfileState>().last_used.insert(h, unix_s);
    });
}

/// Writes a complete cached profile onto the card, as a COMMIT would have left it (tests): the
/// section files and the manifest. Returns its manifest.
pub fn seed(
    root: &Path,
    h: HostId,
    rev: Rev,
    name: &str,
    sections: &[(&str, &[u8])],
) -> std::io::Result<StoredManifest> {
    let dir = profile_dir(root, &h);
    fs::create_dir_all(&dir)?;
    let mut files = BTreeMap::new();
    for (section, bytes) in sections {
        let path = chan::section_file(section);
        fs::write(dir.join(&path), bytes)?;
        files.insert(path, sha256(bytes));
    }
    let m = StoredManifest {
        v: 1,
        host_id: h,
        rev,
        name: name.to_string(),
        files: Files(files),
    };
    fs::write(dir.join(chan::MANIFEST_FILE), m.encode())?;
    Ok(m)
}

/// The profile channel.
#[derive(Debug)]
pub struct Channel;

impl SimChannel for Channel {
    const ID: u8 = chan::ID;
    const CAPS: &'static [&'static str] = &[chan::CAP];

    fn init(s: &mut SimState) {
        on_power_up(s);
    }

    fn on_boot(s: &mut SimState) {
        on_power_up(s);
    }

    fn on_hello(s: &mut SimState) {
        on_session(s);
    }

    fn request(ctx: &mut Ctx<'_>, req: &IncomingRequest) -> Reply {
        let sim = ctx.sim;
        start(sim);
        if !matches!(
            req.method,
            method::STATE | method::BEGIN | method::COMMIT | method::FORGET | method::LIST
        ) {
            return Err(DevErr::new(ErrorCode::UnknownMethod, "unknown method"));
        }
        if sim.with(|s| s.sd.absent) {
            return Err(DevErr::new(ErrorCode::NotFound, err::NO_SD_CARD));
        }
        sim.update(stamp_clock);
        match req.method {
            method::STATE => sim.with(state),
            method::BEGIN => {
                let b: Begin = decode(req, "rev")?;
                b.validate().map_err(bad)?;
                sim.update(|s| begin(s, b))
            }
            method::COMMIT => {
                let c: Commit = decode(req, "rev")?;
                c.validate().map_err(bad)?;
                sim.update(|s| commit(s, c))
            }
            method::FORGET => {
                let f: Forget = decode(req, "host_id")?;
                sim.update(|s| forget(s, f))
            }
            _ => sim.update(list),
        }
    }
}
