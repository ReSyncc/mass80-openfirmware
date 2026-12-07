//! Plugin management (`plugins.*`, `host/docs/ipc/plugins.md`; channel 3): install / enable /
//! disable / uninstall / list through [`manager::PluginManager`], host halves synced after every
//! handshake, and the device's `control.OPEN` / `CLOSE` for plugin channels.

pub mod manager;

use std::sync::Arc;

use m80_ipc::api::{self, method};
use m80_link::{IncomingRequest, LinkInfo};
use m80_proto::chan::control::{self, Open};
use m80_proto::chan::CONTROL;
use m80_proto::msg::ErrorCode;
use serde_json::Value;

use crate::error::ServiceError;
use crate::feature::{
    method_not_found, params, rpc_err, to_json, BoxFuture, ConfigSection, Feature, FeatureInit,
    RpcResult,
};
use crate::features::files::transfer::absolute_local;
use crate::service::ServiceHandle;
use manager::PluginManager;

/// `[plugins]` is a core-typed section of [`crate::Config`] (kept for API stability).
pub const CONFIG: Option<ConfigSection> = None;

/// Builds the feature (takes [`FeatureInit::plugin_host`]; default: no WASM runtime).
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let host = init
        .plugin_host
        .take()
        .unwrap_or_else(|| Box::new(m80_plugin::NullPluginHost::default()));
    Arc::new(PluginsFeature {
        mgr: tokio::sync::Mutex::new(PluginManager::new(init.config.plugin_store(), host)),
    })
}

/// The plugins feature.
#[derive(Debug)]
pub struct PluginsFeature {
    mgr: tokio::sync::Mutex<PluginManager>,
}

impl PluginsFeature {
    /// `plugins.list`.
    pub async fn list(&self, h: &ServiceHandle) -> Result<api::PluginsList, ServiceError> {
        let (session, info) = h.linked()?;
        let mgr = self.mgr.lock().await;
        mgr.list(&session, &info.device.caps).await
    }

    /// `plugins.install`.
    pub async fn install(
        &self,
        h: &ServiceHandle,
        path: &str,
        enable: bool,
    ) -> Result<api::PluginsInstallResult, ServiceError> {
        let p = absolute_local(path)?;
        let (session, info) = h.linked()?;
        let mut mgr = self.mgr.lock().await;
        mgr.install(&session, &info.device.caps, &p, enable, |f| {
            tracing::debug!(file = f, "uploading plugin file");
        })
        .await
    }

    /// `plugins.enable`.
    pub async fn enable(&self, h: &ServiceHandle, id: &str) -> Result<(), ServiceError> {
        let (session, info) = h.linked()?;
        self.mgr
            .lock()
            .await
            .enable(&session, &info.device.caps, id)
            .await
    }

    /// `plugins.disable`.
    pub async fn disable(&self, h: &ServiceHandle, id: &str) -> Result<(), ServiceError> {
        let (session, info) = h.linked()?;
        self.mgr
            .lock()
            .await
            .disable(&session, &info.device.caps, id)
            .await
    }

    /// `plugins.uninstall`.
    pub async fn uninstall(&self, h: &ServiceHandle, id: &str) -> Result<(), ServiceError> {
        let (session, info) = h.linked()?;
        self.mgr
            .lock()
            .await
            .uninstall(&session, &info.device.caps, id)
            .await
    }

    async fn open(&self, req: IncomingRequest) {
        match req.decode::<Open>() {
            Ok(o) => {
                let r = match self.mgr.try_lock() {
                    Ok(mut mgr) => mgr.host_mut().open_channel(&o.plugin, 0),
                    Err(_) => {
                        req.error(ErrorCode::Busy, "plugin manager busy").await;
                        return;
                    }
                };
                match r {
                    Err(m80_plugin::PluginHostError::NotLoaded(_)) => {
                        req.error(ErrorCode::NotFound, "plugin has no host half loaded")
                            .await
                    }
                    Err(e) => req.error(ErrorCode::Unsupported, &e.to_string()).await,
                    Ok(()) => {
                        req.error(ErrorCode::Unsupported, "dynamic channels not implemented")
                            .await
                    }
                }
            }
            Err(e) => req.bad_payload(&e).await,
        }
    }
}

impl Feature for PluginsFeature {
    fn name(&self) -> &'static str {
        "plugins"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn on_linked(&self, h: &ServiceHandle, info: &Arc<LinkInfo>) {
        let h = h.clone();
        let caps = info.device.caps.clone();
        tokio::spawn(async move {
            if let Some(s) = h.link().session() {
                h.feature_ref::<PluginsFeature>()
                    .mgr
                    .lock()
                    .await
                    .sync_after_link(&s, &caps)
                    .await;
            }
        });
    }

    fn serves(&self, chan: u8, method: u16) -> bool {
        chan == CONTROL && (method == control::method::OPEN || method == control::method::CLOSE)
    }

    fn on_request<'a>(&'a self, _h: &'a ServiceHandle, req: IncomingRequest) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if req.method == control::method::OPEN {
                self.open(req).await
            } else {
                // The host implements no plugin channels yet, so none is open.
                req.error(ErrorCode::NotFound, "channel not open").await
            }
        })
    }

    fn methods(&self) -> &'static [&'static str] {
        &[
            method::PLUGINS_LIST,
            method::PLUGINS_INSTALL,
            method::PLUGINS_ENABLE,
            method::PLUGINS_DISABLE,
            method::PLUGINS_UNINSTALL,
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
                method::PLUGINS_LIST => to_json(self.list(h).await.map_err(rpc_err)?),
                method::PLUGINS_INSTALL => {
                    let a: api::PluginsInstallParams = params(p)?;
                    to_json(self.install(h, &a.path, a.enable).await.map_err(rpc_err)?)
                }
                method::PLUGINS_ENABLE => {
                    let a: api::PluginIdParams = params(p)?;
                    self.enable(h, &a.id).await.map_err(rpc_err)?;
                    to_json(api::Empty {})
                }
                method::PLUGINS_DISABLE => {
                    let a: api::PluginIdParams = params(p)?;
                    self.disable(h, &a.id).await.map_err(rpc_err)?;
                    to_json(api::Empty {})
                }
                method::PLUGINS_UNINSTALL => {
                    let a: api::PluginIdParams = params(p)?;
                    self.uninstall(h, &a.id).await.map_err(rpc_err)?;
                    to_json(api::Empty {})
                }
                other => Err(method_not_found(other)),
            }
        })
    }
}
