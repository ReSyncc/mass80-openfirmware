//! home — the keyboard's Home screen on the computer: this computer's Home layout and its profile
//! section `home.cbor` (`docs/contracts/home/`, IPC `host/docs/ipc/home.md`).
//!
//! * the layout ([`HomeLayout`]: media on/off, the stats strips, the two sound switches) is this
//!   computer's own (no scope), persisted in `[home]` of `config.toml` ([`config`]) and kept by
//!   [`store::Store`];
//! * `home.get` / `home.set` and the topic `home` (sent on subscribe and on every change) ([`rules`]:
//!   the checks, with `-32602` `data.key` naming the offending member);
//! * it reaches the keyboard only through the profile sync: the section provider `home` builds
//!   `home.cbor` (canonical CBOR of `{"v": 1, "media", "widgets"}`, always written) and calls
//!   `changed("home")` exactly when those bytes change; the sound switches are not in it (they reach
//!   the keyboard over channel 9, `docs/contracts/sound/`); the profile part carries all four
//!   members;
//! * the seam H2 for media-host and sound-host ([`layout()`]): a watch of the layout in force.
//!
//! No method talks to the device, and the feature has no task of its own.

pub mod config;
pub mod layout;
pub mod rules;
pub mod store;

use std::sync::Arc;

use m80_ipc::api::home::{method, notify, TOPICS};
use m80_ipc::rpc::{code, ErrorObject};
use serde_json::Value;
use tokio::task::JoinHandle;

use crate::feature::{
    method_not_found, notification_line, to_json, BoxFuture, ConfigSection, Feature, FeatureInit,
    NotifySink, RpcResult,
};
use crate::features::profile;
use crate::service::ServiceHandle;
use store::{HomeSectionProvider, SetError, Store};

pub use layout::{layout, HomeLayout, Widget};

/// The `[home]` config section ([`config`]).
pub const CONFIG: Option<ConfigSection> = Some(ConfigSection {
    name: config::SECTION,
    validate: config::validate_section,
});

/// Builds the feature from `[home]` (the defaults when absent).
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    Arc::new(HomeFeature {
        store: Arc::new(Store::from_config(init.config)),
    })
}

/// The home feature.
#[derive(Debug)]
pub struct HomeFeature {
    /// The layout in force ([`layout()`]).
    store: Arc<Store>,
}

impl HomeFeature {
    /// The layout in force (`home.get`).
    pub fn layout(&self) -> HomeLayout {
        self.store.get()
    }

    /// The store behind [`layout()`].
    pub(crate) fn store(&self) -> &Arc<Store> {
        &self.store
    }

    /// The `home` section provider (the one registered at start; tests call its methods).
    pub fn section_provider(&self) -> Arc<dyn profile::SectionProvider> {
        Arc::new(HomeSectionProvider(self.store.clone()))
    }

    /// `home.set`: the layout after the change; `-32602` (`data.key`) for a bad value, `-32004`
    /// when the configuration could not be written (nothing changed).
    pub fn set(&self, params: Option<&Value>) -> Result<HomeLayout, ErrorObject> {
        let new = rules::apply_params(&self.store.get(), params)?;
        self.store.set(new).map_err(|SetError::Save(e)| {
            ErrorObject::new(
                code::IO_ERROR,
                format!("the configuration could not be written: {e}"),
            )
        })
    }
}

impl Feature for HomeFeature {
    fn name(&self) -> &'static str {
        "home"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        self.store
            .set_config_path(h.status().service.config_path.into());
        match profile::sections(&h) {
            Some(s) => {
                self.store.set_sections(s.clone());
                if let Err(e) = s.register(self.section_provider()) {
                    tracing::warn!(error = %e, "home: section provider not registered");
                }
            }
            None => tracing::info!("home: no profile feature; the layout reaches no device"),
        }
        None
    }

    fn methods(&self) -> &'static [&'static str] {
        &[method::HOME_GET, method::HOME_SET]
    }

    fn call<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        m: &'a str,
        params: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            match m {
                method::HOME_GET => to_json(rules::home_of(&self.store.get())),
                method::HOME_SET => to_json(rules::home_of(&self.set(params.as_ref())?)),
                other => Err(method_not_found(other)),
            }
        })
    }

    fn topics(&self) -> &'static [&'static str] {
        TOPICS
    }

    /// The whole `Home` at once, then after every change (only a change: setting the current
    /// values again sends nothing).
    fn subscribe(&self, _h: &ServiceHandle, _topic: &str, out: NotifySink) -> Option<JoinHandle<()>> {
        // take the receiver first, so nothing between the current value and the stream is lost
        let mut rx = self.store.subscribe();
        let now = rules::home_of(&rx.borrow_and_update());
        let _ = out.try_send(notification_line(notify::HOME, now));
        Some(tokio::spawn(async move {
            while rx.changed().await.is_ok() {
                let home = rules::home_of(&rx.borrow_and_update());
                if out.send(notification_line(notify::HOME, home)).await.is_err() {
                    break;
                }
            }
        }))
    }
}
