//! Typed IPC API: method names, parameters, results, notifications — one module per namespace.
//!
//! Field names are the JSON keys. Optional fields are omitted when absent unless documented as
//! `null`. Units follow the device protocol where noted (e.g. CPU in percent ×10).
//!
//! Every namespace module (`api/<namespace>.rs`, documented in `host/docs/ipc/<namespace>.md`)
//! declares `pub mod method`, `pub mod notify` and `pub const TOPICS`; the registry below
//! aggregates them into [`method`], [`notify`] and the topic list behind [`Topic`]. A feature adds
//! its module and one registry line. The core (`status`, `subscribe`) lives in [`status`] and
//! [`topic`].

use serde::{Deserialize, Serialize};

pub mod status;
pub mod topic;

pub use status::*;
pub use topic::{Topic, TopicsParams, TopicsResult};

// The built-in namespaces' types, re-exported at the root as before (feature namespaces added
// later are used through their module, e.g. `api::power::PowerGet`).
pub use devices::{DevicesList, DevicesRebootParams, SerialPortEntry};
pub use files::{FilesPushParams, FilesPushResult, TransferProgress};
pub use log::DeviceLog;
pub use plugins::{
    PluginEntry, PluginIdParams, PluginsInstallParams, PluginsInstallResult, PluginsList,
};
pub use settings::{SettingValue, SettingsGetParams, SettingsSetParams};
pub use stats::{StatsSnapshot, StatsStream};
pub use time::TimeSyncResult;

/// Empty result object `{}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Empty {}

macro_rules! namespaces {
    ($($m:ident),* $(,)?) => {
        $(pub mod $m;)*

        /// Method names of every namespace (core and registered).
        #[allow(unused_imports)] // a namespace may have no methods
        pub mod method {
            pub use super::status::method::*;
            pub use super::topic::method::*;
            $(pub use super::$m::method::*;)*
        }

        /// Notification method names of every namespace.
        #[allow(unused_imports)] // a namespace may have no notifications
        pub mod notify {
            pub use super::status::notify::*;
            $(pub use super::$m::notify::*;)*
        }

        /// Topic names in registration order: core first, then the registry's.
        fn topic_names() -> impl Iterator<Item = &'static str> {
            status::TOPICS
                .iter()
                .chain(topic::TOPICS)
                $(.chain($m::TOPICS))*
                .copied()
        }
    };
}

// ---------------------------------------------------------------------------------------------
// Registry: one line per namespace. Append only; git merges this list with the `union` driver
// (see .gitattributes). Topic order (= `subscribe` result order) follows this list.
namespaces! {
    stats,
    log,
    files,
    devices,
    time,
    settings,
    plugins,
    power,
    profile,
    settings_device,
    theme,
    activity,
    deck,
    imaging,
    media,
    home,
    service,
    sound,
    fw,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stats_snapshot_omits_absent_keys() {
        let s = StatsSnapshot {
            cpu: Some(123),
            ..Default::default()
        };
        assert_eq!(serde_json::to_value(&s).unwrap(), json!({"cpu": 123}));
    }

    #[test]
    fn install_enable_defaults_true() {
        let p: PluginsInstallParams = serde_json::from_value(json!({"path": "/x"})).unwrap();
        assert!(p.enable);
    }

    #[test]
    fn topics_are_snake_case() {
        let t: TopicsParams =
            serde_json::from_value(json!({"topics": ["link", "stats", "log", "transfers"]}))
                .unwrap();
        assert_eq!(
            t.topics,
            vec![Topic::Link, Topic::Stats, Topic::Log, Topic::Transfers]
        );
        assert!(serde_json::from_value::<TopicsParams>(json!({"topics": ["nope"]})).is_err());
    }

    #[test]
    fn topics_order_by_registration_and_method_names_are_aggregated() {
        let mut t = vec![Topic::Transfers, Topic::Log, Topic::Stats, Topic::Link];
        t.sort();
        assert_eq!(
            t,
            vec![Topic::Link, Topic::Stats, Topic::Log, Topic::Transfers]
        );
        assert_eq!(Topic::all()[..4], t[..]);
        assert_eq!(method::STATUS, "status");
        assert_eq!(method::SUBSCRIBE, "subscribe");
        assert_eq!(method::FILES_PUSH, "files.push");
        assert_eq!(notify::LINK_STATE, "link.state");
        assert_eq!(notify::TRANSFERS, "transfers");
    }
}
