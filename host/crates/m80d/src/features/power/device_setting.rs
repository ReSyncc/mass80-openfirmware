//! The settings-device keys the power feature owns: what a person sets on the keyboard's Settings
//! page reaches the service as a report (`docs/contracts/settings-device/README.md` "Keys"). The
//! power feature registers both handlers with the settings_device feature at start.
//!
//! * `power.override` ([`OverrideSetting`]): Sleep now and Keep awake (power contract "Overrides and
//!   lost contact", "Keyboard overrides"); `apply` is exactly the `power.override` IPC path
//!   ([`super::PowerFeature::apply_reported`]): the same validation, then OVERRIDE (which replaces
//!   the keyboard's override by a `link` one with the same end), then the record and the
//!   `{"override": ...}` notification. Nothing is recorded when the OVERRIDE fails.
//! * `brightness` ([`BrightnessSetting`], `docs/contracts/gaps1/` "Row 6": the power feature owns
//!   brightness): `apply` is exactly `power.set_policy {"policy": {"brightness": value}}` on the
//!   active scope ([`super::PowerFeature::apply_reported_brightness`]): validation, persistence,
//!   the `{"policy", "scope"}` notification, POLICY_SET (whose `brightness` the device holds back
//!   while the report is pending).

use crate::feature::BoxFuture;
use crate::features::settings_device::{DeviceSettingHandler, Rejection};
use crate::service::ServiceHandle;

use super::PowerFeature;

/// The wire key of the override.
pub const KEY: &str = "power.override";
/// The value is not one `power.override` accepts (the design's "not supported").
pub const NOT_SUPPORTED: &str = "not supported";
/// The OVERRIDE was not answered (timeout) or could not be sent (link lost, not linked).
pub const NO_REPLY: &str = "no reply";
/// The device refused the OVERRIDE (an ERR, e.g. `for_s` above 30 days), or has no `power`
/// capability (the design's "not accepted").
pub const NOT_ACCEPTED: &str = "not accepted";

/// The wire key of the brightness.
pub const BRIGHTNESS_KEY: &str = "brightness";
/// The value is not an integer 0–100 (`gaps1_control_changed_brightness_refused_rsp`).
pub const NOT_A_BRIGHTNESS: &str = "not a brightness";
/// The configuration could not be written.
pub const COULD_NOT_SAVE: &str = "could not save";
/// The device refused the POLICY_SET.
pub const REFUSED: &str = "refused";

/// The `power.override` handler (registered through `settings_device::device_settings(h)`).
#[derive(Debug, Default, Clone, Copy)]
pub struct OverrideSetting;

impl DeviceSettingHandler for OverrideSetting {
    fn key(&self) -> &'static str {
        KEY
    }

    fn apply<'a>(
        &'a self,
        h: &'a ServiceHandle,
        value: m80_proto::Value,
    ) -> BoxFuture<'a, Result<(), Rejection>> {
        Box::pin(async move {
            match h.feature::<PowerFeature>() {
                Some(f) => f.apply_reported(h, value).await,
                None => Err(Rejection(NO_REPLY.into())),
            }
        })
    }
}

/// The `brightness` handler (registered through `settings_device::device_settings(h)`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BrightnessSetting;

impl DeviceSettingHandler for BrightnessSetting {
    fn key(&self) -> &'static str {
        BRIGHTNESS_KEY
    }

    fn apply<'a>(
        &'a self,
        h: &'a ServiceHandle,
        value: m80_proto::Value,
    ) -> BoxFuture<'a, Result<(), Rejection>> {
        Box::pin(async move {
            match h.feature::<PowerFeature>() {
                Some(f) => f.apply_reported_brightness(h, value).await,
                None => Err(Rejection(REFUSED.into())),
            }
        })
    }
}
