//! The link's connector for the configured endpoint, and the keyboard choice it reads
//! (`docs/contracts/gaps1/README.md` "Row 36", seam; owner gaps1-core-host). `main.rs` calls
//! [`connector`] and puts the [`DeviceChoice`] into `ServiceOptions::extensions` (lifecycle pre-commit
//! L7, since `main.rs` is lifecycle-host's); the devices feature takes it from there and writes it on
//! `devices.select`.
//!
//! The cell starts as `[devices] device_id` (absent, or not 12 to 32 lowercase hex digits: any
//! keyboard). With the `auto` endpoint the connector is m80-link's
//! [`SerialConnector::auto_with_choice`](m80_link::SerialConnector::auto_with_choice), which reads the
//! cell on every connection attempt; any other endpoint gets the plain connector (the cell is kept, and
//! `devices.list` reports it, but it has no effect).

use std::sync::{Arc, RwLock};

use m80_link::{Connector, Endpoint, LinkError};

use crate::config::Config;

use super::{valid_device_id, DevicesSection, SECTION};

/// The chosen keyboard's device id (None: any matching keyboard), shared with the `auto` connector.
#[derive(Debug, Clone, Default)]
pub struct DeviceChoice(pub Arc<RwLock<Option<String>>>);

impl DeviceChoice {
    /// The cell as `[devices] device_id` of `cfg` says (an invalid id is no choice).
    pub fn from_config(cfg: &Config) -> DeviceChoice {
        let id = cfg
            .section::<DevicesSection>(SECTION)
            .ok()
            .and_then(|s| s.device_id)
            .filter(|id| valid_device_id(id));
        DeviceChoice(Arc::new(RwLock::new(id)))
    }

    /// The choice now.
    pub fn get(&self) -> Option<String> {
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Sets the choice; true if it changed.
    pub(crate) fn set(&self, id: Option<String>) -> bool {
        let mut c = self.0.write().unwrap_or_else(|e| e.into_inner());
        let changed = *c != id;
        *c = id;
        changed
    }
}

/// The connector for `endpoint` and the choice cell it reads.
pub fn connector(
    cfg: &Config,
    endpoint: &Endpoint,
) -> Result<(Arc<dyn Connector>, DeviceChoice), LinkError> {
    let choice = DeviceChoice::from_config(cfg);
    let c: Arc<dyn Connector> = match endpoint {
        #[cfg(feature = "serial")]
        Endpoint::Auto => Arc::new(m80_link::SerialConnector::auto_with_choice(
            cfg.usb_filter(),
            cfg.link.baud,
            choice.0.clone(),
        )),
        other => m80_link::connector_for(other, &cfg.usb_filter(), cfg.link.baud)
            .map_err(|e| LinkError::Io(e.to_string()))?,
    };
    Ok((c, choice))
}
