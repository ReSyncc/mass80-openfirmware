//! @name@ — TODO: what this feature does (`docs/contracts/@name@/`, IPC `host/docs/ipc/@name@.md`).
//!
//! Scaffolded by `tools/new-feature.sh`. The [`Feature`] hooks you may need (see `crate::feature`):
//! `start` (own task), `on_linked` / `on_unlinked`, `device_channels` / `serves` / `on_request` /
//! `on_event` (device side), `methods` / `call` and `topics` / `subscribe` (IPC), plus `CONFIG` for a
//! `[@name@]` section in config.toml (read it with `h.config().section::<T>("@name@")`).

use std::sync::Arc;

use m80_ipc::api::@name@::{self as api, method};
use serde_json::Value;

use crate::feature::{
    method_not_found, to_json, BoxFuture, ConfigSection, Feature, FeatureInit, RpcResult,
};
use crate::service::ServiceHandle;

/// No `[@name@]` config section yet (declare one with a validator when needed).
pub const CONFIG: Option<ConfigSection> = None;

/// Builds the feature. Dependencies injected by tests come from `init.extensions.take::<T>()`.
pub fn build(_init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    Arc::new(@Name@Feature)
}

/// The @name@ feature.
#[derive(Debug)]
pub struct @Name@Feature;

impl Feature for @Name@Feature {
    fn name(&self) -> &'static str {
        "@name@"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn methods(&self) -> &'static [&'static str] {
        &[method::@NAME@_GET]
    }

    fn call<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        m: &'a str,
        _params: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            match m {
                method::@NAME@_GET => to_json(api::@Name@State {}),
                other => Err(method_not_found(other)),
            }
        })
    }
}
