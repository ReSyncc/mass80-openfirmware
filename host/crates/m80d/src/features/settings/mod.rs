//! Device settings over control GET/SET (`settings.get` / `settings.set`,
//! `host/docs/ipc/settings.md`). Values cross JSON ⇄ CBOR with [`crate::convert`]. The keys
//! themselves are defined by the firmware (each device feature registers its own).

use std::sync::Arc;

use m80_ipc::api::{self, method};
use m80_proto::chan::control::{Get, Set};
use serde_json::Value;

use crate::convert;
use crate::error::ServiceError;
use crate::feature::{
    method_not_found, params, rpc_err, to_json, BoxFuture, ConfigSection, Feature, FeatureInit,
    RpcResult,
};
use crate::service::ServiceHandle;

/// No config section.
pub const CONFIG: Option<ConfigSection> = None;

/// Builds the feature.
pub fn build(_init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    Arc::new(SettingsFeature)
}

/// The settings feature.
#[derive(Debug)]
pub struct SettingsFeature;

impl SettingsFeature {
    /// `settings.get`.
    pub async fn get(&self, h: &ServiceHandle, key: &str) -> Result<api::SettingValue, ServiceError> {
        let (session, _) = h.linked()?;
        let rsp = session.call(&Get { key: key.into() }).await?;
        Ok(api::SettingValue {
            key: key.into(),
            value: convert::cbor_to_json(&rsp.value),
        })
    }

    /// `settings.set`.
    pub async fn set(&self, h: &ServiceHandle, key: &str, value: &Value) -> Result<(), ServiceError> {
        let v = convert::json_to_cbor(value).map_err(ServiceError::InvalidParams)?;
        let (session, _) = h.linked()?;
        session
            .call(&Set {
                key: key.into(),
                value: v,
            })
            .await?;
        Ok(())
    }
}

impl Feature for SettingsFeature {
    fn name(&self) -> &'static str {
        "settings"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn methods(&self) -> &'static [&'static str] {
        &[method::SETTINGS_GET, method::SETTINGS_SET]
    }

    fn call<'a>(
        &'a self,
        h: &'a ServiceHandle,
        m: &'a str,
        p: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            match m {
                method::SETTINGS_GET => {
                    let a: api::SettingsGetParams = params(p)?;
                    to_json(self.get(h, &a.key).await.map_err(rpc_err)?)
                }
                method::SETTINGS_SET => {
                    let a: api::SettingsSetParams = params(p)?;
                    self.set(h, &a.key, &a.value).await.map_err(rpc_err)?;
                    to_json(api::Empty {})
                }
                other => Err(method_not_found(other)),
            }
        })
    }
}
