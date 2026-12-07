//! Files on the device SD card (channel 2): `files.list|stat|mkdir|delete|rename` (direct device
//! calls), `files.push|pull` (queued transfers, `xfer_id` returned at once), `files.cancel`,
//! `files.transfers`, `files.clear_finished` and the `transfers` topic. Contract:
//! `docs/contracts/files/ipc.md` (`files.rename`: `docs/contracts/gaps1/README.md` "Row 24");
//! reference `host/docs/ipc/files.md`.
//!
//! A transfer that ends `done` or `failed` is recorded in the activity history (kind `transfer`),
//! and the device's INFO (`sd_total`, `sd_free`) sets the problems `files.no_card` and
//! `files.card_full` while linked ([`report`]).
//!
//! Modules: [`queue`] (one-at-a-time transfer queue, notifications, reconnect/resume),
//! [`upload`] / [`download`] (the channel 2 protocol steps), [`transfer`] (one-shot upload used by
//! `plugins.install`), [`report`] (activity entries and card problems).

pub mod download;
pub mod queue;
pub mod report;
pub mod transfer;
pub mod upload;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use m80_ipc::api::files::{
    self as fapi, FileEntry, FileStat, FilesCancelParams, FilesDeleteParams, FilesList,
    FilesListParams, FilesPathParams, FilesPullParams, FilesPushParams, FilesPushResult,
    FilesRenameParams, Transfer, TransfersList, XferDir, XferState,
};
use m80_ipc::api::{method, notify, Empty};
use m80_ipc::rpc::ErrorObject;
use m80_link::{LinkError, LinkInfo, SessionHandle};
use m80_proto::chan::files::{validate_path, Delete, List, Mkdir, Rename, Stat};
use m80_proto::msg::ErrorCode;
use serde_json::{json, Value};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::error::ServiceError;
use crate::feature::{
    forward, params, to_json, BoxFuture, ConfigSection, Feature, FeatureInit, NotifySink,
    RpcResult,
};
use crate::features::activity::activity;
use crate::features::lifecycle::problems;
use crate::service::ServiceHandle;
use queue::{CancelOutcome, Queue};
use report::CardProblems;

/// No config section.
pub const CONFIG: Option<ConfigSection> = None;

/// How often the device's latest INFO (refreshed by the link's keepalive) is checked for the card
/// problems while linked.
pub const CARD_CHECK_EVERY: Duration = Duration::from_secs(2);

/// `files.rename` against a firmware that answers RENAME with ERR 1 (-32003).
pub const RENAME_UNSUPPORTED: &str = "renaming or moving files on the keyboard";

/// How long the device may work on a channel 2 request before m80d reports a timeout (`-32002`),
/// for the methods that can touch much of the card. Everything else gets the link's default (2 s
/// per attempt, 3 attempts). Within a budget the request is re-sent with the same `seq` every 2 s,
/// which only covers a lost frame: m80fw answers a retry of a request it is still working on with
/// nothing and a finished one from its duplicate cache, so the work is never done twice. When a
/// budget runs out the device still finishes the request (a later `files.list` shows the result).
pub mod budget {
    use std::time::Duration;

    /// DELETE: a recursive delete visits every entry of the tree and frees every cluster chain.
    pub const DELETE: Duration = Duration::from_secs(120);
    /// WRITE_BEGIN: the free-space check scans the whole FAT once per mount (seconds on a large
    /// card) and the staging directory may have to be created.
    pub const WRITE_BEGIN: Duration = Duration::from_secs(30);
    /// WRITE_END: the rename into place, and freeing the cluster chain of a file it replaces.
    pub const WRITE_END: Duration = Duration::from_secs(30);
    /// MKDIR: every missing parent is created (a cleared cluster each).
    pub const MKDIR: Duration = Duration::from_secs(15);
    /// LIST: one page; continuing after `after` in a large directory rescans it.
    pub const LIST: Duration = Duration::from_secs(15);
}

/// Builds the feature.
pub fn build(_init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    Arc::new(FilesFeature {
        queue: Arc::new(Queue::default()),
        card: Arc::new(CardProblems::default()),
    })
}

/// A files error: a [`ServiceError`] plus, for invalid params, the field at fault (`data.key`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesError {
    /// The error.
    pub error: ServiceError,
    /// The parameter at fault.
    pub key: Option<&'static str>,
}

impl FilesError {
    fn param(key: &'static str, msg: impl std::fmt::Display) -> FilesError {
        FilesError {
            error: ServiceError::InvalidParams(format!("{key}: {msg}")),
            key: Some(key),
        }
    }

    /// The JSON-RPC error.
    pub fn to_rpc(&self) -> ErrorObject {
        let o = self.error.to_rpc();
        match self.key {
            Some(k) => o.with_data(json!({ "key": k })),
            None => o,
        }
    }
}

impl From<ServiceError> for FilesError {
    fn from(error: ServiceError) -> Self {
        FilesError { error, key: None }
    }
}

impl From<FilesError> for ServiceError {
    fn from(e: FilesError) -> Self {
        e.error
    }
}

impl std::fmt::Display for FilesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

fn device_path(key: &'static str, path: &str) -> Result<(), FilesError> {
    validate_path(path).map_err(|e| FilesError::param(key, e))
}

/// The current session, if linked to a device with the `files` capability.
fn device(h: &ServiceHandle) -> Result<SessionHandle, ServiceError> {
    let (session, info) = h.linked()?;
    if !info.device.has_cap("files") {
        return Err(ServiceError::Unsupported("the \"files\" capability".into()));
    }
    Ok(session)
}

fn absolute(key: &'static str, p: &str) -> Result<PathBuf, FilesError> {
    let path = PathBuf::from(p);
    if !path.is_absolute() {
        return Err(FilesError::param(
            key,
            format!("{p:?} must be an absolute path"),
        ));
    }
    Ok(path)
}

/// The files feature.
#[derive(Debug)]
pub struct FilesFeature {
    queue: Arc<Queue>,
    card: Arc<CardProblems>,
}

impl FilesFeature {
    /// Transfer changes (the `transfers` topic).
    pub fn subscribe_transfers(&self) -> broadcast::Receiver<Transfer> {
        self.queue.subscribe()
    }

    /// The transfer queue.
    pub fn queue(&self) -> &Arc<Queue> {
        &self.queue
    }

    /// Waits for transfer `xfer_id` to finish (`None` if unknown).
    pub async fn wait(&self, xfer_id: u64) -> Option<Transfer> {
        self.queue.wait(xfer_id).await
    }

    /// `files.list`: follows the device's LIST paging up to `limit` entries.
    pub async fn list(
        &self,
        h: &ServiceHandle,
        path: &str,
        limit: Option<u32>,
    ) -> Result<FilesList, FilesError> {
        device_path("path", path)?;
        let limit = limit.unwrap_or(fapi::LIST_LIMIT_DEFAULT);
        if !(1..=fapi::LIST_LIMIT_MAX).contains(&limit) {
            return Err(FilesError::param(
                "limit",
                format!("must be 1..={}", fapi::LIST_LIMIT_MAX),
            ));
        }
        let limit = limit as usize;
        let session = device(h)?;
        let mut entries: Vec<FileEntry> = Vec::new();
        let mut after: Option<String> = None;
        loop {
            let page = session
                .call_within(
                    &List {
                        path: path.to_owned(),
                        after: after.clone(),
                    },
                    budget::LIST,
                )
                .await
                .map_err(ServiceError::from)?;
            let n = page.entries.len();
            for e in page.entries {
                if entries.len() == limit {
                    return Ok(FilesList {
                        entries,
                        truncated: true,
                    });
                }
                entries.push(FileEntry {
                    name: e.name,
                    size: e.size,
                    dir: e.dir,
                    mtime: e.mtime.filter(|&t| t != 0),
                });
            }
            if !page.more {
                return Ok(FilesList {
                    entries,
                    truncated: false,
                });
            }
            if entries.len() == limit {
                return Ok(FilesList {
                    entries,
                    truncated: true,
                });
            }
            let last = entries.last().map(|e| e.name.clone());
            if n == 0 || last.is_none() || last == after {
                return Err(ServiceError::Internal(
                    "device LIST reported more entries but made no progress".into(),
                )
                .into());
            }
            after = last;
        }
    }

    /// `files.stat`.
    pub async fn stat(&self, h: &ServiceHandle, path: &str) -> Result<FileStat, FilesError> {
        device_path("path", path)?;
        let st = device(h)?
            .call(&Stat {
                path: path.to_owned(),
            })
            .await
            .map_err(ServiceError::from)?;
        Ok(FileStat {
            size: st.size,
            dir: st.dir,
            // 0 is the device's "no timestamp"
            mtime: (st.mtime != 0).then_some(st.mtime),
        })
    }

    /// `files.mkdir` (creates parents; fine if it exists).
    pub async fn mkdir(&self, h: &ServiceHandle, path: &str) -> Result<(), FilesError> {
        device_path("path", path)?;
        device(h)?
            .call_within(
                &Mkdir {
                    path: path.to_owned(),
                },
                budget::MKDIR,
            )
            .await
            .map_err(ServiceError::from)?;
        Ok(())
    }

    /// `files.delete`.
    pub async fn delete(
        &self,
        h: &ServiceHandle,
        path: &str,
        recursive: bool,
    ) -> Result<(), FilesError> {
        device_path("path", path)?;
        if path == "/" {
            return Err(FilesError::param("path", "refusing to delete the SD root"));
        }
        device(h)?
            .call_within(
                &Delete {
                    path: path.to_owned(),
                    recursive: recursive.then_some(true),
                },
                budget::DELETE,
            )
            .await
            .map_err(ServiceError::from)?;
        Ok(())
    }

    /// `files.rename`: moves `from` to `to` on the card (RENAME, never through the transfer
    /// queue). Both paths are checked with the device's rules and `/` is refused for either
    /// (`-32602`, `data.key` `from` / `to`) before anything is sent; a firmware without RENAME
    /// (ERR 1) is `-32003`, any other refusal the device's error (`-32001`).
    pub async fn rename(&self, h: &ServiceHandle, from: &str, to: &str) -> Result<(), FilesError> {
        device_path("from", from)?;
        device_path("to", to)?;
        for (key, p) in [("from", from), ("to", to)] {
            if p == "/" {
                return Err(FilesError::param(key, "cannot rename the root"));
            }
        }
        let r = device(h)?
            .call(&Rename {
                from: from.to_owned(),
                to: to.to_owned(),
            })
            .await;
        match r {
            Ok(_) => Ok(()),
            Err(LinkError::Remote {
                code: ErrorCode::UnknownMethod,
                ..
            }) => Err(ServiceError::Unsupported(RENAME_UNSUPPORTED.into()).into()),
            Err(e) => Err(ServiceError::from(e).into()),
        }
    }

    /// `files.push`: validates, queues, returns the `xfer_id`.
    pub fn push(
        &self,
        h: &ServiceHandle,
        local: &str,
        remote: &str,
    ) -> Result<FilesPushResult, FilesError> {
        let lp = absolute("local", local)?;
        transfer::check_remote_file(remote).map_err(|e| FilesError::param("remote", e))?;
        let io = |e: std::io::Error| ServiceError::Io(format!("{local}: {e}"));
        let meta = std::fs::metadata(&lp).map_err(io)?;
        if !meta.is_file() {
            return Err(FilesError::param("local", format!("{local} is not a regular file")));
        }
        std::fs::File::open(&lp).map_err(io)?;
        device(h)?;
        let id = self.queue.enqueue(
            XferDir::Push,
            local,
            remote,
            meta.len(),
            h.shutdown_token().child_token(),
        );
        Ok(FilesPushResult { xfer_id: id })
    }

    /// `files.push` and wait for the end (the synchronous push of the earlier API, for Rust
    /// callers): the finished transfer, or the error it failed with.
    pub async fn push_wait(
        &self,
        h: &ServiceHandle,
        local: &str,
        remote: &str,
    ) -> Result<Transfer, ServiceError> {
        let id = self.push(h, local, remote)?.xfer_id;
        let t = self
            .queue
            .wait(id)
            .await
            .ok_or_else(|| ServiceError::Internal(format!("transfer {id} vanished")))?;
        match t.state {
            XferState::Done => Ok(t),
            XferState::Cancelled => Err(ServiceError::Internal(format!("transfer {id} cancelled"))),
            _ => Err(self.queue.failure(id).unwrap_or_else(|| {
                ServiceError::Internal(
                    t.error
                        .map(|e| e.message)
                        .unwrap_or_else(|| "transfer failed".into()),
                )
            })),
        }
    }

    /// `files.pull`: validates, queues, returns the `xfer_id`.
    pub fn pull(
        &self,
        h: &ServiceHandle,
        remote: &str,
        local: &str,
    ) -> Result<FilesPushResult, FilesError> {
        let lp = absolute("local", local)?;
        transfer::check_remote_file(remote).map_err(|e| FilesError::param("remote", e))?;
        download::check_local_dest(Path::new(&lp)).map_err(|(param, m)| {
            if param {
                FilesError::param("local", m)
            } else {
                ServiceError::Io(m).into()
            }
        })?;
        device(h)?;
        let id = self.queue.enqueue(
            XferDir::Pull,
            local,
            remote,
            0,
            h.shutdown_token().child_token(),
        );
        Ok(FilesPushResult { xfer_id: id })
    }

    /// `files.cancel`.
    pub fn cancel(&self, xfer_id: u64) -> Result<(), FilesError> {
        match self.queue.cancel(xfer_id) {
            CancelOutcome::Cancelled | CancelOutcome::AlreadyFinished => Ok(()),
            CancelOutcome::Unknown => Err(FilesError::param(
                "xfer_id",
                format!("no transfer {xfer_id}"),
            )),
        }
    }

    /// `files.transfers`.
    pub fn transfers(&self) -> TransfersList {
        TransfersList {
            transfers: self.queue.list(),
        }
    }

    /// `files.clear_finished`.
    pub fn clear_finished(&self) {
        self.queue.clear_finished();
    }

    async fn dispatch(&self, h: &ServiceHandle, m: &str, p: Option<Value>) -> RpcResult {
        let e = |e: FilesError| e.to_rpc();
        match m {
            method::FILES_LIST => {
                let a: FilesListParams = params(p)?;
                to_json(self.list(h, &a.path, a.limit).await.map_err(e)?)
            }
            method::FILES_STAT => {
                let a: FilesPathParams = params(p)?;
                to_json(self.stat(h, &a.path).await.map_err(e)?)
            }
            method::FILES_MKDIR => {
                let a: FilesPathParams = params(p)?;
                self.mkdir(h, &a.path).await.map_err(e)?;
                to_json(Empty {})
            }
            method::FILES_DELETE => {
                let a: FilesDeleteParams = params(p)?;
                self.delete(h, &a.path, a.recursive.unwrap_or(false))
                    .await
                    .map_err(e)?;
                to_json(Empty {})
            }
            method::FILES_PUSH => {
                let a: FilesPushParams = params(p)?;
                to_json(self.push(h, &a.local, &a.remote).map_err(e)?)
            }
            method::FILES_PULL => {
                let a: FilesPullParams = params(p)?;
                to_json(self.pull(h, &a.remote, &a.local).map_err(e)?)
            }
            method::FILES_CANCEL => {
                let a: FilesCancelParams = params(p)?;
                self.cancel(a.xfer_id).map_err(e)?;
                to_json(Empty {})
            }
            method::FILES_TRANSFERS => to_json(self.transfers()),
            method::FILES_CLEAR_FINISHED => {
                self.clear_finished();
                to_json(Empty {})
            }
            method::FILES_RENAME => {
                let a: FilesRenameParams = params(p)?;
                self.rename(h, &a.from, &a.to).await.map_err(e)?;
                to_json(Empty {})
            }
            other => Err(crate::feature::method_not_found(other)),
        }
    }
}

impl Feature for FilesFeature {
    fn name(&self) -> &'static str {
        "files"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        match activity(&h).map(|a| a.register("files", &[report::ACTIVITY_KIND])) {
            Some(Ok(sink)) => self.queue.log().connect(sink),
            Some(Err(e)) => tracing::warn!(error = %e, "files: transfers are not recorded in the activity history"),
            None => {}
        }
        match problems(&h).register("files", &[report::NO_CARD, report::CARD_FULL]) {
            Ok(sink) => self.card.connect(sink),
            Err(e) => tracing::warn!(error = %e, "files: card problems are not reported"),
        }
        let queue = self.queue.clone().run(h.clone());
        let card = watch_card(self.card.clone(), h);
        Some(tokio::spawn(async move {
            tokio::join!(queue, card);
        }))
    }

    fn on_linked(&self, _h: &ServiceHandle, info: &Arc<LinkInfo>) {
        if let Some(i) = &info.info {
            self.card.observe(info.generation, i);
        }
    }

    fn on_unlinked(&self, _h: &ServiceHandle) {
        self.card.unlinked();
    }

    fn methods(&self) -> &'static [&'static str] {
        &[
            method::FILES_LIST,
            method::FILES_STAT,
            method::FILES_MKDIR,
            method::FILES_DELETE,
            method::FILES_PUSH,
            method::FILES_PULL,
            method::FILES_CANCEL,
            method::FILES_TRANSFERS,
            method::FILES_CLEAR_FINISHED,
            method::FILES_RENAME,
        ]
    }

    fn call<'a>(
        &'a self,
        h: &'a ServiceHandle,
        method: &'a str,
        p: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(self.dispatch(h, method, p))
    }

    fn topics(&self) -> &'static [&'static str] {
        fapi::TOPICS
    }

    fn subscribe(&self, _h: &ServiceHandle, _topic: &str, out: NotifySink) -> Option<JoinHandle<()>> {
        Some(forward(self.queue.subscribe(), notify::TRANSFERS, out))
    }
}

/// Checks the device's latest INFO every [`CARD_CHECK_EVERY`] while linked (the keepalive refreshes
/// it), until the service stops.
async fn watch_card(card: Arc<CardProblems>, h: ServiceHandle) {
    let shutdown = h.shutdown_token();
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => return,
            _ = tokio::time::sleep(CARD_CHECK_EVERY) => {}
        }
        let state = h.link().state();
        let Some(li) = state.linked() else {
            continue;
        };
        if let Some(info) = h.link().device_info() {
            card.observe(li.generation, &info);
        }
    }
}
