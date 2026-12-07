//! profile — multi-computer profiles, the service side (`docs/contracts/profiles/`, IPC
//! `host/docs/ipc/profile.md`).
//!
//! A profile is the device-facing configuration of this computer: a name and one file per
//! section, contributed by other features through the [`SectionProvider`] seam ([`section`]). The
//! feature keeps the current [`snapshot::Snapshot`] and its rev, syncs it to the device over
//! channel 7 plus the files channel ([`sync`]) after every handshake and every change
//! ([`engine`]), persists what the device confirmed and every section's last good content
//! ([`store`]), and serves `profile.get`, `profile.rename`, `profile.export`, `profile.import`,
//! `profile.forget_on_device` and the `profile` topic. Archives: [`archive`]. What it reports outside
//! itself (the activity kind `profile_sync`, the problem `profile.sync_failed`): [`report`].
//!
//! Config: `[profile] name` ([`store`]). The sync state lives next to config.toml
//! (`<config dir>/profile/<host_id>/`).

pub mod archive;
pub mod engine;
pub mod report;
pub mod section;
pub mod snapshot;
pub mod store;
pub mod sync;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use m80_ipc::api::profile::{
    self as api, method, notify, ExportResult, ImportResult, RenameResult,
};
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::LinkInfo;
use m80_proto::chan::profile::{self as chan, ActiveEvt, Forget, HostId};
use m80_proto::msg::Message;
use m80_proto::Frame;
use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::error::ServiceError;
use crate::feature::{
    method_not_found, notification_line, rpc_err, to_json, BoxFuture, ConfigSection, Feature,
    FeatureInit, NotifySink, RpcResult,
};
use crate::service::ServiceHandle;
use engine::{Cmd, Core, ImportOutcome};
use store::{ProfileSection, StateStore};

pub use section::{
    sections, ProfileSections, SectionAsset, SectionContent, SectionError, SectionProvider,
};

/// The `[profile]` config section ([`store`]).
pub const CONFIG: Option<ConfigSection> = Some(ConfigSection {
    name: "profile",
    validate: store::validate_section,
});

/// Builds the feature.
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let section: ProfileSection = init.config.section("profile").unwrap_or_else(|e| {
        tracing::warn!(error = %e, "[profile]: using defaults");
        ProfileSection::default()
    });
    let name = section
        .name
        .as_deref()
        .and_then(|n| snapshot::check_name(n).ok());
    let fallback = snapshot::fallback_name(init.config.host_name().as_deref());
    let host = init.config.host_id().map(HostId);
    let sections = Arc::new(ProfileSections::default());
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    Arc::new(ProfileFeature {
        core: Arc::new(Core::new(sections.clone(), host, name, fallback)),
        sections,
        cmd_tx,
        task_init: Mutex::new(Some(cmd_rx)),
        config_lock: tokio::sync::Mutex::new(()),
    })
}

/// The profile feature.
#[derive(Debug)]
pub struct ProfileFeature {
    /// The section providers registered by other features ([`sections`]).
    sections: Arc<ProfileSections>,
    core: Arc<Core>,
    cmd_tx: mpsc::UnboundedSender<Cmd>,
    task_init: Mutex<Option<mpsc::UnboundedReceiver<Cmd>>>,
    /// Serialises `profile.rename`'s config writes.
    config_lock: tokio::sync::Mutex<()>,
}

/// `-32602` naming the offending param in `data.key`.
fn invalid(key: &str, msg: impl Into<String>) -> ErrorObject {
    ErrorObject::new(code::INVALID_PARAMS, msg).with_data(json!({ "key": key }))
}

fn params_object(p: Option<Value>) -> Result<Map<String, Value>, ErrorObject> {
    match p {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(m)) => Ok(m),
        Some(_) => Err(ErrorObject::new(
            code::INVALID_PARAMS,
            "params must be an object",
        )),
    }
}

fn text_param(o: &Map<String, Value>, key: &str) -> Result<String, ErrorObject> {
    o.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| invalid(key, format!("{key} must be text")))
}

fn io_err(msg: impl Into<String>) -> ErrorObject {
    ServiceError::Io(msg.into()).to_rpc()
}

fn task_gone<T>(_: T) -> ErrorObject {
    ErrorObject::new(code::INTERNAL_ERROR, "the profile feature is not running")
}

/// Writes `data` to `path` through a temporary file in the same directory, renamed into place;
/// nothing is left behind on failure.
fn write_through_temp(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.m80tmp"));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

impl ProfileFeature {
    /// `profile.get`.
    pub fn get(&self) -> api::Profile {
        self.core.profile()
    }

    /// Subscribes to `profile` notifications.
    pub fn subscribe_notes(&self) -> tokio::sync::broadcast::Receiver<api::Profile> {
        self.core.subscribe()
    }

    /// The snapshot the next sync carries.
    pub fn snapshot(&self) -> Arc<snapshot::Snapshot> {
        self.core.snapshot()
    }

    /// Where the sync state is kept (None: in memory).
    pub fn store_dir(&self) -> Option<PathBuf> {
        self.core.store_dir()
    }

    async fn rename(&self, h: &ServiceHandle, p: Option<Value>) -> RpcResult {
        let o = params_object(p)?;
        let raw = text_param(&o, "name")?;
        let name = snapshot::check_name(&raw).map_err(|e| invalid("name", e.to_string()))?;
        let path = PathBuf::from(h.status().service.config_path);
        {
            let _g = self.config_lock.lock().await;
            store::write_name(&path, &name).map_err(io_err)?;
        }
        self.cmd_tx
            .send(Cmd::Renamed(name.clone()))
            .map_err(task_gone)?;
        to_json(RenameResult { name })
    }

    async fn export(&self, p: Option<Value>) -> RpcResult {
        let o = params_object(p)?;
        let path = text_param(&o, "path")?;
        let target = PathBuf::from(&path);
        if !target.is_absolute() {
            return Err(invalid("path", "path must be absolute"));
        }
        if target.is_dir() {
            return Err(invalid("path", "path is a directory"));
        }
        let (tx, rx) = oneshot::channel();
        self.cmd_tx.send(Cmd::Export(tx)).map_err(task_gone)?;
        let parts = rx.await.map_err(task_gone)?.map_err(|(part, msg)| {
            ErrorObject::new(
                code::INTERNAL_ERROR,
                format!("the {part} section could not be exported: {msg}"),
            )
            .with_data(json!({ "part": part }))
        })?;
        let data = archive::encode(&self.core.snapshot().name, engine::wall_ms(), &parts);
        if data.len() as u64 > archive::MAX_BYTES {
            return Err(io_err("the archive would be larger than 4 MiB"));
        }
        write_through_temp(&target, &data).map_err(|e| io_err(format!("{path}: {e}")))?;
        to_json(ExportResult {
            path,
            bytes: data.len() as u64,
        })
    }

    async fn import(&self, p: Option<Value>) -> RpcResult {
        let o = params_object(p)?;
        let path = text_param(&o, "path")?;
        match o.get("replace") {
            Some(Value::Bool(true)) => {}
            _ => return Err(invalid("replace", "replace must be true")),
        }
        let source = PathBuf::from(&path);
        if !source.is_absolute() {
            return Err(invalid("path", "path must be absolute"));
        }
        let unreadable = |e: std::io::Error| io_err(format!("{path}: {e}"));
        let meta = std::fs::metadata(&source).map_err(unreadable)?;
        if meta.len() > archive::MAX_BYTES {
            return Err(io_err(format!("{path}: larger than 4 MiB")));
        }
        let bytes = std::fs::read(&source).map_err(unreadable)?;
        if bytes.len() as u64 > archive::MAX_BYTES {
            return Err(io_err(format!("{path}: larger than 4 MiB")));
        }
        let Some(parts) = archive::parse(&bytes) else {
            return Err(
                ErrorObject::new(code::INVALID_PARAMS, "not a profile archive")
                    .with_data(json!({"key": "path", "reason": "not_a_profile"})),
            );
        };
        let (tx, rx) = oneshot::channel();
        self.cmd_tx.send(Cmd::Import(parts, tx)).map_err(task_gone)?;
        match rx.await.map_err(task_gone)? {
            ImportOutcome::Applied(parts) => to_json(ImportResult { parts }),
            ImportOutcome::Refused(errors) => {
                let errors: Vec<Value> = errors
                    .into_iter()
                    .map(|(part, message)| json!({"part": part, "message": message}))
                    .collect();
                Err(
                    ErrorObject::new(code::INVALID_PARAMS, "a part of the archive was refused")
                        .with_data(json!({"key": "path", "reason": "part", "errors": errors})),
                )
            }
            ImportOutcome::Failed {
                applied,
                part,
                message,
            } => Err(io_err(format!("the {part} section could not be stored: {message}"))
                .with_data(json!({ "applied": applied, "part": part }))),
        }
    }

    async fn forget(&self, h: &ServiceHandle, p: Option<Value>) -> RpcResult {
        let o = params_object(p)?;
        let hex = text_param(&o, "host_id")?;
        let id = HostId::from_hex(&hex)
            .filter(|_| hex.len() == 32)
            .ok_or_else(|| invalid("host_id", "host_id must be 32 hex digits"))?;
        if Some(id) == self.core.host {
            return Err(ErrorObject::new(
                code::INVALID_PARAMS,
                "this computer's own profile cannot be forgotten",
            )
            .with_data(json!({"key": "host_id", "reason": "own"})));
        }
        let (session, info) = h.linked().map_err(rpc_err)?;
        if !info.device.has_cap(chan::CAP) {
            return Err(rpc_err(ServiceError::Unsupported("profile".into())));
        }
        session
            .call(&Forget { host_id: id })
            .await
            .map_err(|e| rpc_err(e.into()))?;
        match sync::list(&session).await {
            Ok(l) => self.core.set_device_profiles(l),
            Err(e) => tracing::debug!(error = %e, "profile: LIST after FORGET failed"),
        }
        to_json(m80_ipc::api::Empty {})
    }
}

impl Feature for ProfileFeature {
    fn name(&self) -> &'static str {
        "profile"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        let rx = self
            .task_init
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()?;
        if let Some(host) = self.core.host {
            let path = PathBuf::from(h.status().service.config_path);
            self.core.load(StateStore::open(&path, &host));
        }
        self.core.connect_reporters(report::Reporters::connect(&h));
        Some(tokio::spawn(engine::run(self.core.clone(), h, rx)))
    }

    fn on_linked(&self, _h: &ServiceHandle, info: &Arc<LinkInfo>) {
        self.core.on_linked(info.generation);
        let _ = self.cmd_tx.send(Cmd::Linked(info.clone()));
    }

    fn on_unlinked(&self, _h: &ServiceHandle) {
        self.core.on_unlinked();
        let _ = self.cmd_tx.send(Cmd::Unlinked);
    }

    fn on_event(&self, h: &ServiceHandle, f: &Frame) {
        if f.chan != chan::ID || f.method != chan::method::ACTIVE {
            return;
        }
        match ActiveEvt::decode(&f.payload) {
            Ok(e) => {
                let generation = h.link().state().linked().map(|i| i.generation);
                tracing::debug!(source = %e.source, rev = ?e.rev, "profile: ACTIVE");
                self.core.on_active(e, generation);
            }
            Err(e) => tracing::warn!(error = %e, "bad ACTIVE event"),
        }
    }

    fn methods(&self) -> &'static [&'static str] {
        &[
            method::PROFILE_GET,
            method::PROFILE_RENAME,
            method::PROFILE_EXPORT,
            method::PROFILE_IMPORT,
            method::PROFILE_FORGET_ON_DEVICE,
        ]
    }

    fn call<'a>(
        &'a self,
        h: &'a ServiceHandle,
        m: &'a str,
        p: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            match m {
                method::PROFILE_GET => to_json(self.get()),
                method::PROFILE_RENAME => self.rename(h, p).await,
                method::PROFILE_EXPORT => self.export(p).await,
                method::PROFILE_IMPORT => self.import(p).await,
                method::PROFILE_FORGET_ON_DEVICE => self.forget(h, p).await,
                other => Err(method_not_found(other)),
            }
        })
    }

    fn topics(&self) -> &'static [&'static str] {
        api::TOPICS
    }

    fn subscribe(
        &self,
        _h: &ServiceHandle,
        _topic: &str,
        out: NotifySink,
    ) -> Option<JoinHandle<()>> {
        // Subscribe first so nothing between the snapshot and the stream is lost.
        let rx = self.core.subscribe();
        let _ = out.try_send(notification_line(notify::PROFILE, self.get()));
        Some(crate::feature::forward(rx, notify::PROFILE, out))
    }
}
