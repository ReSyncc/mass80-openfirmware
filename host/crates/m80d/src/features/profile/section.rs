//! Section providers: the service seam of the profiles feature (`docs/contracts/profiles/README.md`
//! "Seams", "Service: section providers"). Owner: the profiles-host lane; consumer: theme-host
//! (the `theme` section), later deck-host and plugins.
//!
//! A feature contributes one file `<name>.cbor` to this computer's profile by registering a
//! [`SectionProvider`] from its `start` ([`sections`] → [`ProfileSections::register`]) and calling
//! [`ProfileSections::changed`] whenever its content may have changed. The profile feature's task
//! (`super::engine`) then, per the contract's rules:
//!
//! * calls [`SectionProvider::build`] once after `register`, and 200 ms after the first `changed`
//!   of a burst (never sooner; later calls within those 200 ms join it), never concurrently with
//!   itself, always on its own task;
//! * keeps a provider's last good content (persisted) when `build` fails, panics or returns more
//!   than [`SectionProvider::max_bytes`], and shows the message in `Profile.sections[].error`;
//! * puts the latest content of every section into one snapshot and syncs it to the device as a
//!   whole (one COMMIT), so sections that changed together arrive together;
//! * calls `export` / `check_import` / `apply_import` only inside `profile.export` /
//!   `profile.import`, on the same task.
//!
//! A `ProfileSections` made with `Default` (outside a running profile feature) only records:
//! [`register`](ProfileSections::register) checks and stores, [`changed`](ProfileSections::changed)
//! counts.
//!
//! Test surface (added by the scaffold, not in the contract's code block, kept): [`names`]
//! (`ProfileSections::names`) and [`changed_count`](ProfileSections::changed_count), so a
//! provider's owner can check in its tests that it registered at start and called `changed`
//! exactly when its content changed. A provider itself is unit-tested by calling its methods
//! directly.
//!
//! [`names`]: ProfileSections::names

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::Notify;

/// One section's content for a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionContent {
    /// The file `<name>.cbor`, at most `max_bytes()`.
    pub bytes: Vec<u8>,
    /// Files in the device's shared caches this section refers to (uploaded before the COMMIT).
    pub assets: Vec<SectionAsset>,
}

/// A file in one of the device's shared caches that a section refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionAsset {
    /// Device path, e.g. "/cache/wallpapers/<sha256 hex>".
    pub remote: String,
    /// SHA-256 of the file.
    pub sha256: [u8; 32],
    /// Size in bytes.
    pub size: u64,
    /// Where the service reads the bytes when the device lacks the file.
    pub local: std::path::PathBuf,
}

/// A provider's failure (its message is shown in `Profile.sections[].error`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SectionError(pub String);

/// A feature's section of this computer's profile.
pub trait SectionProvider: Send + Sync + 'static {
    /// Section name ([a-z][a-z0-9_]{0,23}), allocated in docs/contracts/profiles/README.md "Sections".
    fn name(&self) -> &'static str;
    /// Size limit of the section file (theme: 8192).
    fn max_bytes(&self) -> usize;
    /// The section for the next snapshot; Ok(None) = this computer's profile has no such file.
    fn build(&self) -> Result<Option<SectionContent>, SectionError>;
    /// This computer's configuration for profile.export (README "Export archive"); None = nothing to export.
    fn export(&self) -> Result<Option<serde_json::Value>, SectionError> {
        Ok(None)
    }
    /// profile.import, phase 1: may `part` (None = the file has no part) be applied? Changes nothing.
    fn check_import(&self, part: Option<&serde_json::Value>) -> Result<(), SectionError> {
        let _ = part;
        Ok(())
    }
    /// profile.import, phase 2: apply and persist `part` (None = reset to defaults), all or nothing for this
    /// provider; call `changed()` afterwards as for any other change.
    fn apply_import(&self, part: Option<&serde_json::Value>) -> Result<(), SectionError> {
        let _ = part;
        Ok(())
    }
}

/// What happened since the profile feature's task last looked ([`ProfileSections::take_pending`]).
#[derive(Debug, Default)]
pub(crate) struct Pending {
    /// Providers registered since (to build once, at once), in registration order.
    pub registered: Vec<&'static str>,
    /// Sections whose `changed` was called since.
    pub changed: BTreeSet<String>,
}

/// The registry, owned by the profile feature.
#[derive(Default)]
pub struct ProfileSections {
    providers: Mutex<Vec<Arc<dyn SectionProvider>>>,
    changed: Mutex<BTreeMap<String, u64>>,
    pending: Mutex<Pending>,
    wake: Notify,
}

impl std::fmt::Debug for ProfileSections {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfileSections")
            .field("names", &self.names())
            .finish()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `[a-z][a-z0-9_]{0,23}`, and not `manifest` (the device's own file, never a section).
fn valid_name(name: &str) -> bool {
    m80_proto::chan::profile::valid_section_name(name) && name != "manifest"
}

impl ProfileSections {
    /// Registers a provider (from the owning feature's `start`). Err if the name is taken or invalid.
    pub fn register(&self, provider: Arc<dyn SectionProvider>) -> Result<(), SectionError> {
        let name = provider.name();
        if !valid_name(name) {
            return Err(SectionError(format!("invalid section name {name:?}")));
        }
        {
            let mut providers = lock(&self.providers);
            if providers.iter().any(|p| p.name() == name) {
                return Err(SectionError(format!(
                    "section {name:?} is already registered"
                )));
            }
            providers.push(provider);
        }
        lock(&self.pending).registered.push(name);
        self.wake.notify_one();
        Ok(())
    }

    /// The provider's content may have changed: build a new snapshot 200 ms later (never sooner) and sync it.
    /// Never blocks and never fails; returns at once.
    pub fn changed(&self, name: &str) {
        *lock(&self.changed).entry(name.to_owned()).or_default() += 1;
        lock(&self.pending).changed.insert(name.to_owned());
        self.wake.notify_one();
    }

    /// The registered providers' section names, sorted (diagnostics, tests).
    pub fn names(&self) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = lock(&self.providers).iter().map(|p| p.name()).collect();
        v.sort_unstable();
        v
    }

    /// How often [`changed`](Self::changed)`(name)` was called since the service started (tests).
    pub fn changed_count(&self, name: &str) -> u64 {
        lock(&self.changed).get(name).copied().unwrap_or(0)
    }

    /// The registered providers, in registration order.
    pub(crate) fn providers(&self) -> Vec<Arc<dyn SectionProvider>> {
        lock(&self.providers).clone()
    }

    /// The registered provider of section `name`.
    pub(crate) fn provider(&self, name: &str) -> Option<Arc<dyn SectionProvider>> {
        lock(&self.providers)
            .iter()
            .find(|p| p.name() == name)
            .cloned()
    }

    /// Registrations and `changed` calls since the last call.
    pub(crate) fn take_pending(&self) -> Pending {
        std::mem::take(&mut *lock(&self.pending))
    }

    /// Resolves after the next `register` or `changed` (at once if one happened since the last
    /// wake-up).
    pub(crate) async fn notified(&self) {
        self.wake.notified().await;
    }
}

/// The profile feature's registry, or None if the profile feature is not part of this service.
pub fn sections(h: &crate::service::ServiceHandle) -> Option<Arc<ProfileSections>> {
    h.feature::<super::ProfileFeature>()
        .map(|f| f.sections.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A provider as a consumer lane writes one (theme-host: the `theme` section).
    struct Fake {
        name: &'static str,
        bytes: Vec<u8>,
    }

    impl SectionProvider for Fake {
        fn name(&self) -> &'static str {
            self.name
        }
        fn max_bytes(&self) -> usize {
            8192
        }
        fn build(&self) -> Result<Option<SectionContent>, SectionError> {
            Ok(Some(SectionContent {
                bytes: self.bytes.clone(),
                assets: vec![],
            }))
        }
    }

    fn fake(name: &'static str) -> Arc<dyn SectionProvider> {
        Arc::new(Fake {
            name,
            bytes: vec![0xa1, 0x61, 0x76, 0x01],
        })
    }

    #[test]
    fn register_keeps_providers_and_refuses_duplicates() {
        let s = ProfileSections::default();
        s.register(fake("theme")).unwrap();
        s.register(fake("deck")).unwrap();
        assert_eq!(s.names(), ["deck", "theme"]);
        let e = s.register(fake("theme")).unwrap_err();
        assert!(e.0.contains("already registered"), "{e}");
        assert_eq!(s.names(), ["deck", "theme"]);
        let p = s.take_pending();
        assert_eq!(p.registered, ["theme", "deck"], "registration order");
        assert_eq!(s.providers().len(), 2);
        assert!(s.provider("deck").is_some() && s.provider("nope").is_none());
    }

    #[test]
    fn register_refuses_invalid_names() {
        let s = ProfileSections::default();
        let long = "a23456789012345678901234"; // 24 bytes: the longest valid name
        for bad in ["", "Theme", "1theme", "_x", "the-me", "th.eme", "manifest", "a234567890123456789012345"] {
            assert!(s.register(fake(bad)).is_err(), "{bad:?}");
        }
        s.register(fake(long)).unwrap();
        s.register(fake("t9_x")).unwrap();
        assert_eq!(s.names(), [long, "t9_x"]);
    }

    #[test]
    fn changed_never_fails_and_is_counted() {
        let s = ProfileSections::default();
        assert_eq!(s.changed_count("theme"), 0);
        s.changed("theme"); // not registered: still fine
        s.register(fake("theme")).unwrap();
        s.changed("theme");
        assert_eq!(s.changed_count("theme"), 2);
        assert_eq!(s.changed_count("deck"), 0);
        let p = s.take_pending();
        assert_eq!(p.changed.into_iter().collect::<Vec<_>>(), ["theme"]);
        assert!(s.take_pending().changed.is_empty(), "taken once");
    }

    #[tokio::test]
    async fn changed_wakes_the_task_even_when_called_first() {
        let s = ProfileSections::default();
        s.changed("theme");
        tokio::time::timeout(std::time::Duration::from_secs(5), s.notified())
            .await
            .expect("a stored wake-up");
    }

    #[test]
    fn a_provider_is_tested_by_calling_its_methods() {
        let p = fake("theme");
        let c = p.build().unwrap().unwrap();
        assert!(c.bytes.len() <= p.max_bytes());
        assert!(c.assets.is_empty());
        // the trait's defaults: nothing to export, every part accepted and applied
        assert_eq!(p.export().unwrap(), None);
        p.check_import(None).unwrap();
        p.check_import(Some(&serde_json::json!({"scope": "global"})))
            .unwrap();
        p.apply_import(None).unwrap();
        assert_eq!(SectionError("boom".into()).to_string(), "boom");
    }
}
