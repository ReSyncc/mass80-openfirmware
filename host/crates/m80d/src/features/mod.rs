//! The service's features, one directory each (`features/<name>/mod.rs`), see [`crate::feature`].
//!
//! Each feature module provides `pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature>` and
//! `pub const CONFIG: Option<ConfigSection>`. Hooks run in registry order.

use std::sync::Arc;

use crate::feature::{ConfigSection, Feature, FeatureInit, WithoutFeatures, CORE_FEATURES};

macro_rules! features {
    ($($f:ident),* $(,)?) => {
        $(pub mod $f;)*

        /// The registered features' names, in registry order.
        pub fn names() -> Vec<&'static str> {
            vec![$(stringify!($f)),*]
        }

        /// Builds every registered feature, in registry order, except those a test leaves out
        /// with [`WithoutFeatures`].
        pub(crate) fn build(init: &mut FeatureInit<'_>) -> Vec<Arc<dyn Feature>> {
            let without = init.extensions.take::<WithoutFeatures>().unwrap_or_default();
            for name in &without.0 {
                assert!(
                    names().contains(name),
                    "WithoutFeatures: no feature is registered as {name:?}"
                );
                assert!(
                    !CORE_FEATURES.contains(name),
                    "WithoutFeatures: {name:?} is a core feature of the service and cannot be left out"
                );
            }
            let mut v: Vec<Arc<dyn Feature>> = Vec::new();
            $(
                if !without.0.contains(&stringify!($f)) {
                    v.push($f::build(init));
                }
            )*
            v
        }

        /// The `config.toml` sections owned by registered features.
        pub fn config_sections() -> Vec<ConfigSection> {
            let mut v = Vec::new();
            $(v.extend($f::CONFIG);)*
            v
        }
    };
}

// ---------------------------------------------------------------------------------------------
// Registry: one line per feature. Append only; git merges this list with the `union` driver
// (see .gitattributes).
features! {
    stats,
    time,
    plugins,
    devices,
    settings,
    files,
    log,
    power,
    profile,
    settings_device,
    theme,
    activity,
    deck,
    imaging,
    media,
    home,
    sound,
    lifecycle,
    fw,
}
