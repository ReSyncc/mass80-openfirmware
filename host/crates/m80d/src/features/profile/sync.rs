//! The device side of a sync (`docs/contracts/profiles/README.md` "Sync"), over one session:
//! STATE and LIST ([`state`], [`list`]), then BEGIN, the uploads through the files channel and
//! COMMIT ([`push`]). Uploads go straight over channel 2 (`m80_proto::chan::files`), one file at a
//! time, from memory; they are not files-feature transfers. A WRITE_BEGIN answered with ERR 3
//! (another transfer runs) is retried every [`BUSY_EVERY`] for up to [`BUSY_FOR`], then the sync
//! fails with `busy`.

use std::time::Duration;

use m80_ipc::api::profile::{DeviceProfile, SyncError};
use m80_link::{LinkError, SessionHandle};
use m80_proto::chan::files::{
    self, method as fm, Mkdir, Stat, WriteBegin, WriteBeginRsp, WriteChunk, WriteChunkErr,
    WriteChunkRsp, WriteEnd,
};
use m80_proto::chan::profile::{
    err, Begin, Commit, HostId, ListReq, ListRsp, Rev, StateReq, StateRsp, Files,
};
use m80_proto::msg::{Bytes, ErrorCode, Message};
use m80_proto::{Frame, Kind};
use tokio::time::Instant;

use super::section::SectionAsset;
use super::snapshot::{sha256, Snapshot};

/// While the device's files channel answers "busy", WRITE_BEGIN is retried this often...
pub const BUSY_EVERY: Duration = Duration::from_secs(2);
/// ...for up to this long; then the sync fails with `busy`.
pub const BUSY_FOR: Duration = Duration::from_secs(30);
/// Budget for requests the device may take long to answer (free-space scan, rename into place).
const SLOW: Duration = Duration::from_secs(30);
/// Bytes reserved in each WRITE_CHUNK frame for the map envelope.
const CHUNK_ENVELOPE: usize = 48;
/// Max consecutive resynchronisations of one upload.
const MAX_RESYNC: u32 = 16;

/// Why a sync step failed: a [`SyncError`] (code + message).
pub type Failure = SyncError;

/// What the device holds for this computer, as far as this session knows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceView {
    /// The cached profile's rev (None: nothing cached).
    pub rev: Option<Rev>,
    /// Its files.
    pub files: Files,
}

/// A link-layer error as a failure (`what` names the step for the message).
pub fn classify(what: &str, e: LinkError) -> Failure {
    match e {
        LinkError::NotLinked | LinkError::Closed | LinkError::Io(_) => SyncError::new(
            SyncError::LINK,
            format!("the link dropped during the sync ({what}: {e})"),
        ),
        LinkError::Timeout { .. } => SyncError::new(
            SyncError::LINK,
            format!("the device did not answer {what}"),
        ),
        LinkError::Remote { code, msg } => device_err(what, code, &msg),
        other => SyncError::new(SyncError::DEVICE, format!("{what}: {other}")),
    }
}

/// A device ERR as a failure: "no sd card" and "no host id" get their own codes.
fn device_err(what: &str, code: ErrorCode, msg: &str) -> Failure {
    match (code, msg) {
        (ErrorCode::NotFound, err::NO_SD_CARD) => {
            SyncError::new(SyncError::NO_SD_CARD, "the keyboard has no SD card")
        }
        (ErrorCode::Denied, err::NO_HOST_ID) => SyncError::new(
            SyncError::NO_HOST_ID,
            "the keyboard did not get this computer's host id",
        ),
        _ => SyncError::new(SyncError::DEVICE, format!("{what}: {msg} ({code})")),
    }
}

/// STATE: what the device has cached for this computer.
pub async fn state(session: &SessionHandle) -> Result<DeviceView, Failure> {
    let s: StateRsp = session
        .call(&StateReq)
        .await
        .map_err(|e| classify("STATE", e))?;
    if s.host_id.is_none() {
        return Err(SyncError::new(
            SyncError::NO_HOST_ID,
            "the keyboard did not get this computer's host id",
        ));
    }
    Ok(DeviceView {
        rev: s.rev,
        files: s.files.filter(|_| s.rev.is_some()).unwrap_or_default(),
    })
}

/// LIST: the profiles the device holds.
pub async fn list(session: &SessionHandle) -> Result<Vec<DeviceProfile>, LinkError> {
    let r: ListRsp = session.call(&ListReq).await?;
    Ok(r.profiles
        .into_iter()
        .map(|p| DeviceProfile {
            host_id: p.host_id.hex(),
            name: p.name,
            rev: p.rev.hex(),
            bytes: p.bytes,
            last_used: p.last_used,
        })
        .collect())
}

/// Brings the device's copy to `snap`: BEGIN, every section file whose hash differs from
/// `device` to `.incoming/`, every asset the device lacks, COMMIT with the full manifest. Returns
/// the names of the sections whose file was uploaded, sorted (the activity entry of the sync).
pub async fn push(
    session: &SessionHandle,
    host: &HostId,
    snap: &Snapshot,
    device: &DeviceView,
) -> Result<Vec<String>, Failure> {
    session
        .call(&Begin {
            rev: snap.rev,
            name: snap.name.clone(),
        })
        .await
        .map_err(|e| classify("BEGIN", e))?;
    let staging = format!("/hosts/{}/.incoming", host.hex());
    let manifest = snap.files();
    let mut uploaded = Vec::new();
    for (name, file) in &snap.sections {
        let path = m80_proto::chan::profile::section_file(name);
        if device.files.0.get(&path) == Some(&file.sha256) {
            continue;
        }
        upload(session, &format!("{staging}/{path}"), &file.content.bytes).await?;
        uploaded.push(name.clone());
    }
    for asset in snap.assets() {
        upload_asset(session, &asset).await?;
    }
    session
        .call(&Commit {
            rev: snap.rev,
            manifest,
        })
        .await
        .map_err(|e| classify("COMMIT", e))?;
    Ok(uploaded)
}

/// An asset is uploaded unless the device has a file of the same size at its path. A local file
/// that is missing or does not match its declared hash and size is left out (logged): the
/// section still syncs, and the device shows what it does without the file.
async fn upload_asset(session: &SessionHandle, a: &SectionAsset) -> Result<(), Failure> {
    match session.call(&Stat { path: a.remote.clone() }).await {
        Ok(st) if !st.dir && st.size == a.size => return Ok(()),
        Ok(_) | Err(LinkError::Remote { .. }) => {}
        Err(e) => return Err(classify("STAT", e)),
    }
    let data = match std::fs::read(&a.local) {
        Ok(d) if d.len() as u64 == a.size && sha256(&d) == a.sha256 => d,
        Ok(_) => {
            tracing::warn!(local = %a.local.display(), remote = %a.remote, "profile: asset does not match its hash or size; not uploaded");
            return Ok(());
        }
        Err(e) => {
            tracing::warn!(local = %a.local.display(), error = %e, "profile: asset unreadable; not uploaded");
            return Ok(());
        }
    };
    if let Some(parent) = files::parent(&a.remote) {
        mkdir_p(session, parent).await?;
    }
    upload(session, &a.remote, &data).await
}

async fn mkdir_p(session: &SessionHandle, dir: &str) -> Result<(), Failure> {
    let mut acc = String::new();
    for c in files::components(dir) {
        acc.push('/');
        acc.push_str(c);
        if let Err(e) = session.call_within(&Mkdir { path: acc.clone() }, SLOW).await {
            match session.call(&Stat { path: acc.clone() }).await {
                Ok(st) if st.dir => {}
                _ => return Err(classify("MKDIR", e)),
            }
        }
    }
    Ok(())
}

/// One upload of `data` to `remote` (WRITE_BEGIN → WRITE_CHUNK* → WRITE_END).
pub async fn upload(session: &SessionHandle, remote: &str, data: &[u8]) -> Result<(), Failure> {
    let req = WriteBegin {
        path: remote.to_string(),
        size: data.len() as u64,
        sha256: sha256(data),
    };
    let mut first_busy: Option<Instant> = None;
    let begin: WriteBeginRsp = loop {
        match session.call_within(&req, SLOW).await {
            Ok(b) => break b,
            Err(LinkError::Remote {
                code: ErrorCode::Busy,
                msg,
            }) => {
                let since = *first_busy.get_or_insert_with(Instant::now);
                if since.elapsed() >= BUSY_FOR {
                    return Err(SyncError::new(
                        SyncError::BUSY,
                        format!("the keyboard's file transfers stayed busy for 30 s ({msg})"),
                    ));
                }
                tokio::time::sleep(BUSY_EVERY).await;
            }
            Err(e) => return Err(classify("WRITE_BEGIN", e)),
        }
    };
    let room = Frame::max_payload(session.max_frame_tx()).saturating_sub(CHUNK_ENVELOPE);
    let chunk = (begin.chunk as usize).min(room).max(1);
    let size = data.len() as u64;
    let mut off = 0u64;
    let mut resyncs = 0u32;
    while off < size {
        let end = (off as usize + chunk).min(data.len());
        let payload = WriteChunk {
            xfer: begin.xfer,
            off,
            data: Bytes(data[off as usize..end].to_vec()),
        }
        .encode();
        let f = session
            .request_reply(files::ID, fm::WRITE_CHUNK, payload)
            .await
            .map_err(|e| classify("WRITE_CHUNK", e))?;
        let next = if f.kind == Kind::Rsp {
            WriteChunkRsp::decode(&f.payload)
                .map_err(|e| SyncError::new(SyncError::DEVICE, format!("WRITE_CHUNK: {e}")))?
                .next
        } else {
            let e = WriteChunkErr::decode(&f.payload).unwrap_or(WriteChunkErr {
                code: ErrorCode::Internal.code(),
                msg: None,
                next: None,
            });
            match (ErrorCode::from_code(e.code), e.next) {
                (ErrorCode::BadPayload, Some(n)) => {
                    resyncs += 1;
                    n
                }
                (code, _) => {
                    return Err(device_err(
                        "WRITE_CHUNK",
                        code,
                        e.msg.as_deref().unwrap_or(""),
                    ))
                }
            }
        };
        if resyncs > MAX_RESYNC || next > size {
            return Err(SyncError::new(
                SyncError::DEVICE,
                format!("WRITE_CHUNK: the keyboard keeps asking for offset {next}"),
            ));
        }
        off = next;
    }
    session
        .call_within(&WriteEnd { xfer: begin.xfer }, SLOW)
        .await
        .map_err(|e| classify("WRITE_END", e))?;
    Ok(())
}
