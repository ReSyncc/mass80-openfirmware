//! The transfer queue behind `files.push` / `files.pull` / `files.cancel` / `files.transfers`.
//!
//! * One device transfer at a time: a single worker task ([`Queue::run`]) takes transfers in
//!   `xfer_id` (submission) order.
//! * Every state change is a [`Transfer`] on the `transfers` broadcast: `queued` → `running`
//!   (bytes 0) → `running` progress (at most every [`PROGRESS_EVERY`], when `total` changes, when
//!   `bytes` reaches `total`, and whenever `bytes` goes backwards) → exactly one terminal state. Notifications are
//!   sent while the state lock is held, so their order is the order of the changes.
//! * Link loss: the transfer waits up to [`LINK_WAIT`] for the device, then resumes (push: the
//!   device's own transfer if it still has it on the same boot, else from byte 0; pull: at the
//!   same offset if the file is unchanged). At most [`MAX_LINK_LOSSES`] per transfer.
//! * Cancellation (`files.cancel`, or service shutdown) is observed between device requests, then
//!   the partial data is removed on both sides before the terminal `cancelled` notification.
//! * A transfer that ends `done` or `failed` is recorded in the activity history (kind `transfer`,
//!   [`super::report`]); a cancelled one is not.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use m80_ipc::api::files::{Transfer, TransferError, XferDir, XferState};
use m80_link::{LinkInfo, SessionHandle};
use serde_json::json;
use tokio::sync::{broadcast, Notify};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::download::Download;
use super::report::TransferLog;
use super::upload::{UpErr, Upload};
use crate::error::ServiceError;
use crate::service::ServiceHandle;

/// Progress notifications of one transfer are at most this frequent.
pub const PROGRESS_EVERY: Duration = Duration::from_millis(100);
/// How long a transfer waits for the device (at its start, or after the link dropped).
pub const LINK_WAIT: Duration = Duration::from_secs(30);
/// Link drops tolerated during one transfer.
pub const MAX_LINK_LOSSES: u32 = 5;
/// Restarts from byte 0 tolerated during one transfer (device lost it, file changed).
pub const MAX_RESTARTS: u32 = 3;
/// Finished transfers kept for `files.transfers`.
pub const KEEP_FINISHED: usize = 32;

/// The JSON-RPC-or-device error code of a failed transfer (contract: device ERR code when the
/// device rejected it, else the JSON-RPC code).
pub fn transfer_error(e: &ServiceError) -> TransferError {
    match e {
        ServiceError::Device { code, msg } => TransferError {
            code: i64::from(code.code()),
            message: e.to_string(),
            data: Some(json!({
                "device_code": code.code(),
                "device_error": code.name(),
                "device_msg": msg,
            })),
        },
        other => {
            let o = other.to_rpc();
            TransferError {
                code: o.code,
                message: o.message,
                data: o.data,
            }
        }
    }
}

#[derive(Debug)]
struct Record {
    t: Transfer,
    cancel: CancellationToken,
    last_emit: Option<Instant>,
    /// Why it failed (the service error behind `t.error`).
    failure: Option<ServiceError>,
}

#[derive(Debug, Default)]
struct State {
    records: BTreeMap<u64, Record>,
    pending: VecDeque<u64>,
    finished: VecDeque<u64>,
}

/// Outcome of [`Queue::cancel`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelOutcome {
    /// Will end (or ended) `cancelled`.
    Cancelled,
    /// Already finished: nothing to do.
    AlreadyFinished,
    /// No such transfer.
    Unknown,
}

/// The queue (shared by the IPC methods and the worker).
#[derive(Debug)]
pub struct Queue {
    state: Mutex<State>,
    next_id: AtomicU64,
    wake: Notify,
    tx: broadcast::Sender<Transfer>,
    /// The activity history's `transfer` entries.
    log: TransferLog,
}

enum Stop {
    Cancelled,
    Failed(ServiceError),
}

impl From<UpErr> for Stop {
    fn from(e: UpErr) -> Self {
        match e {
            UpErr::Cancelled => Stop::Cancelled,
            e => Stop::Failed(e.into_service()),
        }
    }
}

impl Default for Queue {
    fn default() -> Self {
        Queue {
            state: Mutex::new(State::default()),
            next_id: AtomicU64::new(1),
            wake: Notify::new(),
            tx: broadcast::channel(1024).0,
            log: TransferLog::default(),
        }
    }
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Transfer changes (the `transfers` topic).
    pub fn subscribe(&self) -> broadcast::Receiver<Transfer> {
        self.tx.subscribe()
    }

    /// Where finished transfers are recorded (the activity history, when there is one).
    pub fn log(&self) -> &TransferLog {
        &self.log
    }

    /// Queues a transfer (already validated) and returns its id. `cancel` should be a child of
    /// the service's shutdown token.
    pub fn enqueue(
        &self,
        dir: XferDir,
        local: &str,
        remote: &str,
        total: u64,
        cancel: CancellationToken,
    ) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let t = Transfer {
            xfer_id: id,
            dir,
            local: local.to_owned(),
            remote: remote.to_owned(),
            bytes: 0,
            total,
            state: XferState::Queued,
            error: None,
        };
        {
            let mut st = self.lock();
            st.records.insert(
                id,
                Record {
                    t: t.clone(),
                    cancel,
                    last_emit: None,
                    failure: None,
                },
            );
            st.pending.push_back(id);
            let _ = self.tx.send(t);
        }
        self.wake.notify_one();
        id
    }

    /// Every known transfer by id.
    pub fn list(&self) -> Vec<Transfer> {
        self.lock().records.values().map(|r| r.t.clone()).collect()
    }

    /// One transfer.
    pub fn get(&self, id: u64) -> Option<Transfer> {
        self.lock().records.get(&id).map(|r| r.t.clone())
    }

    /// The service error a failed transfer ended with.
    pub fn failure(&self, id: u64) -> Option<ServiceError> {
        self.lock().records.get(&id).and_then(|r| r.failure.clone())
    }

    /// Cancels a queued (immediately) or running (at its next check) transfer.
    pub fn cancel(&self, id: u64) -> CancelOutcome {
        let mut st = self.lock();
        let Some(rec) = st.records.get_mut(&id) else {
            return CancelOutcome::Unknown;
        };
        match rec.t.state {
            s if s.is_finished() => CancelOutcome::AlreadyFinished,
            XferState::Queued => {
                rec.cancel.cancel();
                st.pending.retain(|p| *p != id);
                drop(st);
                self.finish(id, XferState::Cancelled, None);
                CancelOutcome::Cancelled
            }
            _ => {
                rec.cancel.cancel();
                CancelOutcome::Cancelled
            }
        }
    }

    /// Forgets every finished transfer.
    pub fn clear_finished(&self) {
        let mut st = self.lock();
        st.records.retain(|_, r| !r.t.state.is_finished());
        st.finished.clear();
    }

    /// Waits until transfer `id` has finished; `None` if it is unknown (or was forgotten).
    pub async fn wait(&self, id: u64) -> Option<Transfer> {
        let mut rx = self.tx.subscribe();
        loop {
            match self.get(id) {
                Some(t) if t.state.is_finished() => return Some(t),
                None => return None,
                Some(_) => {}
            }
            loop {
                match rx.recv().await {
                    Ok(t) if t.xfer_id == id && t.state.is_finished() => return Some(t),
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => break,
                    Err(broadcast::error::RecvError::Closed) => return self.get(id),
                }
            }
        }
    }

    fn pop(&self) -> Option<(u64, Transfer, CancellationToken)> {
        let mut st = self.lock();
        while let Some(id) = st.pending.pop_front() {
            if let Some(r) = st.records.get(&id) {
                if r.t.state == XferState::Queued {
                    return Some((id, r.t.clone(), r.cancel.clone()));
                }
            }
        }
        None
    }

    /// Updates state/bytes/total and notifies (progress throttled to [`PROGRESS_EVERY`]).
    fn progress(&self, id: u64, state: XferState, bytes: u64, total: u64) {
        let mut st = self.lock();
        let Some(rec) = st.records.get_mut(&id) else {
            return;
        };
        if rec.t.state.is_finished() {
            return;
        }
        let now = Instant::now();
        let changed_state = rec.t.state != state || rec.t.total != total;
        let went_back = bytes < rec.t.bytes;
        let reached_end = bytes == total && rec.t.bytes != bytes;
        let due = rec
            .last_emit
            .is_none_or(|t| now.duration_since(t) >= PROGRESS_EVERY);
        rec.t.state = state;
        rec.t.bytes = bytes;
        rec.t.total = total;
        if changed_state || went_back || reached_end || due {
            rec.last_emit = Some(now);
            let _ = self.tx.send(rec.t.clone());
        }
    }

    /// Terminal state (exactly once per transfer); the transfer as it ended, None when it had
    /// already ended (or is unknown).
    fn finish(&self, id: u64, state: XferState, error: Option<TransferError>) -> Option<Transfer> {
        let mut st = self.lock();
        let rec = st.records.get_mut(&id)?;
        if rec.t.state.is_finished() {
            return None;
        }
        rec.t.state = state;
        rec.t.error = error;
        let ended = rec.t.clone();
        let _ = self.tx.send(ended.clone());
        st.finished.push_back(id);
        while st.finished.len() > KEEP_FINISHED {
            if let Some(old) = st.finished.pop_front() {
                st.records.remove(&old);
            }
        }
        Some(ended)
    }

    /// The worker: runs queued transfers one at a time until shutdown.
    pub async fn run(self: Arc<Self>, h: ServiceHandle) {
        let shutdown = h.shutdown_token();
        loop {
            if shutdown.is_cancelled() {
                return;
            }
            let Some((id, t, cancel)) = self.pop() else {
                tokio::select! {
                    _ = shutdown.cancelled() => return,
                    _ = self.wake.notified() => continue,
                }
            };
            let mut job = Job {
                q: &self,
                h: &h,
                id,
                cancel,
                link_losses: 0,
                restarts: 0,
                generation: None,
            };
            self.progress(id, XferState::Running, 0, t.total);
            let res = match t.dir {
                XferDir::Push => job.push(&t).await,
                XferDir::Pull => job.pull(&t).await,
            };
            match res {
                Ok(()) => {
                    tracing::info!(xfer_id = id, dir = ?t.dir, remote = %t.remote, "transfer done");
                    if let Some(ended) = self.finish(id, XferState::Done, None) {
                        self.log.ended(&ended, None);
                    }
                }
                Err(Stop::Cancelled) => {
                    tracing::info!(xfer_id = id, "transfer cancelled");
                    self.finish(id, XferState::Cancelled, None);
                }
                Err(Stop::Failed(e)) => {
                    tracing::warn!(xfer_id = id, error = %e, "transfer failed");
                    if let Some(r) = self.lock().records.get_mut(&id) {
                        r.failure = Some(e.clone());
                    }
                    if let Some(ended) =
                        self.finish(id, XferState::Failed, Some(transfer_error(&e)))
                    {
                        self.log.ended(&ended, Some(&e));
                    }
                }
            }
        }
    }
}

/// One running transfer.
struct Job<'a> {
    q: &'a Queue,
    h: &'a ServiceHandle,
    id: u64,
    cancel: CancellationToken,
    link_losses: u32,
    restarts: u32,
    /// Link generation the transfer last ran on.
    generation: Option<(u64, Option<u64>)>,
}

impl<'a> Job<'a> {
    /// Waits (≤ [`LINK_WAIT`]) for a live device session advertising `files`.
    async fn session(&mut self) -> Result<(SessionHandle, Arc<LinkInfo>), Stop> {
        let mut rx = self.h.watch_link();
        let deadline = tokio::time::sleep(LINK_WAIT);
        tokio::pin!(deadline);
        loop {
            if let Ok((s, info)) = self.h.linked() {
                if !s.is_closed() {
                    if !info.device.has_cap("files") {
                        return Err(Stop::Failed(ServiceError::Unsupported(
                            "the \"files\" capability".into(),
                        )));
                    }
                    return Ok((s, info));
                }
            }
            tokio::select! {
                _ = self.cancel.cancelled() => return Err(Stop::Cancelled),
                _ = &mut deadline => {
                    return Err(Stop::Failed(if self.generation.is_some() {
                        ServiceError::LinkLost(format!(
                            "the device did not come back within {} s",
                            LINK_WAIT.as_secs()
                        ))
                    } else {
                        ServiceError::NotLinked
                    }));
                }
                r = rx.changed() => if r.is_err() {
                    return Err(Stop::Failed(ServiceError::NotLinked));
                }
            }
        }
    }

    fn link_lost(&mut self, e: ServiceError) -> Result<(), Stop> {
        self.link_losses += 1;
        tracing::info!(xfer_id = self.id, losses = self.link_losses, error = %e, "link lost during transfer; waiting for the device");
        if self.link_losses > MAX_LINK_LOSSES {
            return Err(Stop::Failed(ServiceError::LinkLost(e.to_string())));
        }
        Ok(())
    }

    fn restart(&mut self, e: ServiceError) -> Result<(), Stop> {
        self.restarts += 1;
        tracing::info!(xfer_id = self.id, restarts = self.restarts, error = %e, "transfer restarts from byte 0");
        if self.restarts > MAX_RESTARTS {
            return Err(Stop::Failed(e));
        }
        Ok(())
    }

    /// Notes the session; true if it is the same device boot as the one the transfer last ran
    /// on (so device-side state may have survived).
    fn same_boot(&mut self, info: &LinkInfo) -> bool {
        let prev = self.generation.replace((info.generation, info.boot_id));
        match prev {
            Some((g, _)) if g == info.generation => true,
            Some((_, Some(b))) => info.boot_id == Some(b),
            _ => false,
        }
    }

    fn reporter(&self, state: XferState) -> impl FnMut(u64, u64) + Send + 'a {
        let (q, id) = (self.q, self.id);
        move |bytes, total| q.progress(id, state, bytes, total)
    }

    async fn push(&mut self, t: &Transfer) -> Result<(), Stop> {
        let local = PathBuf::from(&t.local);
        let Some(mut up) = Upload::open(&local, &t.remote, &self.cancel)
            .await
            .map_err(Stop::Failed)?
        else {
            return Err(Stop::Cancelled);
        };
        self.q.progress(self.id, XferState::Running, 0, up.size);
        let mut session: Option<SessionHandle> = None;
        let res = self.push_loop(&mut up, &mut session).await;
        if let (Err(_), Some(s)) = (&res, &session) {
            // Cancelled or failed with the device's transfer still open (cancel is only seen
            // between requests, so the device holds fewer bytes than the file): ending it now
            // makes the device discard the staged data and frees it for the next transfer.
            up.abort(s).await;
        }
        res
    }

    async fn push_loop(
        &mut self,
        up: &mut Upload,
        cur: &mut Option<SessionHandle>,
    ) -> Result<(), Stop> {
        loop {
            let (session, info) = self.session().await?;
            *cur = Some(session.clone());
            let same = self.same_boot(&info);
            let step: Result<(), UpErr> = async {
                let resumed = same && up.dev.is_some() && up.probe(&session).await?;
                if !resumed {
                    up.begin(&session, &self.cancel).await?;
                }
                let mut report = self.reporter(XferState::Running);
                up.send_all(&session, &self.cancel, &mut report).await?;
                up.end(&session).await
            }
            .await;
            match step {
                Ok(()) => return Ok(()),
                Err(UpErr::Link(e)) => self.link_lost(e)?,
                Err(UpErr::Restart(e)) => {
                    up.dev = None;
                    self.restart(e)?;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    async fn pull(&mut self, t: &Transfer) -> Result<(), Stop> {
        let local = PathBuf::from(&t.local);
        let mut dl = Download::new(&t.remote, &local, self.id);
        let res = self.pull_loop(&mut dl).await;
        if res.is_err() {
            dl.discard();
        }
        res
    }

    async fn pull_loop(&mut self, dl: &mut Download) -> Result<(), Stop> {
        loop {
            if self.cancel.is_cancelled() {
                return Err(Stop::Cancelled);
            }
            let (session, info) = self.session().await?;
            self.same_boot(&info);
            let step: Result<(), UpErr> = async {
                dl.prepare(&session).await?;
                let mut report = self.reporter(XferState::Running);
                dl.receive_all(&session, &self.cancel, &mut report).await?;
                dl.commit()
            }
            .await;
            match step {
                Ok(()) => return Ok(()),
                Err(UpErr::Link(e)) => self.link_lost(e)?,
                Err(UpErr::Restart(e)) => {
                    dl.reset();
                    self.restart(e)?;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
}
