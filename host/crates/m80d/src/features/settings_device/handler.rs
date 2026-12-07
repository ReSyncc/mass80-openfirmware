//! Handlers of settings changed on the keyboard: the service seam of the settings-device feature
//! (`docs/contracts/settings-device/README.md` "Seams", "Service: handlers"). Owner: the
//! settings-device-host lane; consumers: theme-host (key `theme`), power-host2 (key `power.override`).
//!
//! An owning feature implements [`DeviceSettingHandler`] for its key and registers it from its
//! `start` through [`device_settings`]. The settings_device feature serves CHANGED (control method 8):
//! it decodes each report, finds the handler registered for its key ([`DeviceSettings`]) and calls
//! [`DeviceSettingHandler::apply`] with the value, one report at a time in arrival order, from its own
//! task; `Ok` is answered `{"ok": true}`, a [`Rejection`] `{"ok": false, "reason"}` (the reason cut to 48
//! bytes at a character boundary), and a key with no handler ERR 4 "unknown key" (`super` module docs).
//!
//! Consumers test their handler by calling `apply` directly. [`DeviceSettings::keys`] (the sorted keys
//! with a handler, also `settings_device.get` `keys`) lets them check that they registered at start.

use std::sync::{Arc, Mutex};

/// Why the owning feature refused a value; shown on the keyboard as "<what> failed: <reason>".
/// At most 48 bytes of UTF-8 on the wire (the settings_device feature cuts it at a character boundary).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection(pub String);

/// The owning feature's handler for one reported key.
pub trait DeviceSettingHandler: Send + Sync + 'static {
    /// The wire key (channel.md "Keys in v1"); one handler per key.
    fn key(&self) -> &'static str;
    /// Apply `value`, set by a person on the keyboard, to this computer's active scope exactly as the feature's
    /// own IPC "set" would (validation, persistence, notifications, hand-off to the device). Ok also when nothing
    /// changed. Must not hold the controller task (it is called from a spawned task).
    fn apply<'a>(
        &'a self,
        h: &'a crate::service::ServiceHandle,
        value: m80_proto::Value,
    ) -> crate::feature::BoxFuture<'a, Result<(), Rejection>>;
}

/// The registry, owned by the settings_device feature.
#[derive(Default)]
pub struct DeviceSettings {
    handlers: Mutex<Vec<Arc<dyn DeviceSettingHandler>>>,
}

impl std::fmt::Debug for DeviceSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceSettings")
            .field("keys", &self.keys())
            .finish()
    }
}

/// `[a-z][a-z0-9_.]{0,22}` (channel.md "Keys in v1": shorter than 24 bytes, like control setting keys).
/// The rule for registered keys and for the key of a report alike.
pub(crate) fn valid_key(key: &str) -> bool {
    let b = key.as_bytes();
    !b.is_empty()
        && b.len() <= 23
        && b[0].is_ascii_lowercase()
        && b[1..]
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_' || *c == b'.')
}

impl DeviceSettings {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Arc<dyn DeviceSettingHandler>>> {
        self.handlers.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Registers a handler (from the owning feature's `start`). Err (and logged) if the key is taken or invalid.
    pub fn register(&self, handler: Arc<dyn DeviceSettingHandler>) -> Result<(), String> {
        let key = handler.key();
        let res = if !valid_key(key) {
            Err(format!("invalid device setting key {key:?}"))
        } else {
            let mut handlers = self.lock();
            if handlers.iter().any(|h| h.key() == key) {
                Err(format!("device setting key {key:?} already has a handler"))
            } else {
                handlers.push(handler);
                Ok(())
            }
        };
        match &res {
            Ok(()) => tracing::debug!(key, "settings_device: handler registered"),
            Err(e) => tracing::warn!("settings_device: {e}"),
        }
        res
    }

    /// The keys a handler is registered for, sorted (`settings_device.get` `keys`; tests).
    pub fn keys(&self) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = self.lock().iter().map(|h| h.key()).collect();
        v.sort_unstable();
        v
    }

    /// The handler registered for `key`, if any (a clone of its `Arc`, so no lock is held while it runs).
    pub(crate) fn handler(&self, key: &str) -> Option<Arc<dyn DeviceSettingHandler>> {
        self.lock().iter().find(|h| h.key() == key).cloned()
    }
}

/// The settings_device feature's registry, or None if that feature is not part of this service.
pub fn device_settings(h: &crate::service::ServiceHandle) -> Option<Arc<DeviceSettings>> {
    h.feature::<super::SettingsDeviceFeature>()
        .map(|f| f.settings.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(&'static str);

    impl DeviceSettingHandler for Fake {
        fn key(&self) -> &'static str {
            self.0
        }
        fn apply<'a>(
            &'a self,
            _h: &'a crate::service::ServiceHandle,
            _value: m80_proto::Value,
        ) -> crate::feature::BoxFuture<'a, Result<(), Rejection>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[test]
    fn register_keeps_handlers_and_refuses_duplicates() {
        let s = DeviceSettings::default();
        s.register(Arc::new(Fake("theme"))).unwrap();
        s.register(Arc::new(Fake("power.override"))).unwrap();
        s.register(Arc::new(Fake("brightness"))).unwrap();
        assert_eq!(s.keys(), ["brightness", "power.override", "theme"]);
        assert!(s
            .register(Arc::new(Fake("theme")))
            .unwrap_err()
            .contains("already"));
        assert_eq!(s.keys(), ["brightness", "power.override", "theme"]);
    }

    #[test]
    fn register_refuses_invalid_keys() {
        let s = DeviceSettings::default();
        for bad in ["", "Theme", "1key", ".key", "the-me", "a23456789012345678901234"] {
            assert!(s.register(Arc::new(Fake(bad))).is_err(), "{bad:?}");
        }
        s.register(Arc::new(Fake("a2345678901234567890123")))
            .unwrap(); // 23 bytes: the longest valid key
        assert_eq!(s.keys(), ["a2345678901234567890123"]);
    }

    #[test]
    fn handler_finds_the_registered_key_only() {
        let s = DeviceSettings::default();
        assert!(s.handler("theme").is_none());
        s.register(Arc::new(Fake("theme"))).unwrap();
        s.register(Arc::new(Fake("power.override"))).unwrap();
        assert_eq!(s.handler("theme").map(|h| h.key()), Some("theme"));
        assert_eq!(
            s.handler("power.override").map(|h| h.key()),
            Some("power.override")
        );
        assert!(s.handler("brightness").is_none());
        assert!(s.handler("them").is_none());
    }
}
