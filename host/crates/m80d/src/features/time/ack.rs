//! R4 of the clock contract (`docs/contracts/clock/README.md` "On the computer"): the keyboard-wide
//! keys get a [`DeviceSettingHandler`] each, registered in the time feature's `start`. The keyboard
//! owns their values (clock K2), so `apply` checks nothing, stores nothing and answers ok: the report
//! log, the `settings_device` notification and the activity history then read `ok` instead of an
//! unknown key. It never refuses (`{"ok": false}` would make the keyboard revert a value it owns).

use std::sync::Arc;

use crate::feature::BoxFuture;
use crate::features::settings_device::{DeviceSettingHandler, Rejection};
use crate::service::ServiceHandle;

/// The keyboard-wide keys this feature acknowledges.
pub const KEYBOARD_WIDE_KEYS: [&str; 2] = ["clock.h12", "power.unlinked_off_s"];

/// The acknowledger of one keyboard-wide key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Acknowledger(pub &'static str);

impl DeviceSettingHandler for Acknowledger {
    fn key(&self) -> &'static str {
        self.0
    }

    fn apply<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        _value: m80_proto::Value,
    ) -> BoxFuture<'a, Result<(), Rejection>> {
        Box::pin(async { Ok(()) })
    }
}

/// One acknowledger per keyboard-wide key.
pub fn acknowledgers() -> Vec<Arc<dyn DeviceSettingHandler>> {
    KEYBOARD_WIDE_KEYS
        .iter()
        .map(|k| Arc::new(Acknowledger(k)) as Arc<dyn DeviceSettingHandler>)
        .collect()
}
