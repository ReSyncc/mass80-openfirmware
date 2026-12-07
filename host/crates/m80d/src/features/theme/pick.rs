//! Picks made on the keyboard (`docs/contracts/theme/ipc.md` "Picks on the keyboard"): the
//! `DeviceSettingHandler` for the reported key `theme` (settings-device seam). A pick acts exactly
//! like `theme.set {"id"}` on the active scope: slot, persistence, `changed("theme")`, the `active`
//! notification; the resulting section reaches the device by the normal profile sync.

use std::sync::Arc;

use super::Inner;
use crate::feature::BoxFuture;
use crate::features::settings_device::{DeviceSettingHandler, Rejection};
use crate::service::ServiceHandle;

/// Registered with the settings_device feature at start.
#[derive(Debug)]
pub(super) struct ThemePickHandler(pub(super) Arc<Inner>);

impl DeviceSettingHandler for ThemePickHandler {
    fn key(&self) -> &'static str {
        "theme"
    }

    /// Rejects, changing nothing: a value that is not a text and an unknown id (`unknown theme`), a
    /// stored theme that fails validation (`theme needs fixing`), and a configuration that cannot
    /// be written (`could not save`). Picking the effective theme again is ok and changes nothing.
    fn apply<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        value: m80_proto::Value,
    ) -> BoxFuture<'a, Result<(), Rejection>> {
        Box::pin(async move { self.0.pick(&value) })
    }
}
