//! devices — the serial ports, the keyboard chosen among them, the page the keyboard shows, and the
//! safe-mode problem (`host/docs/ipc/devices.md`; `docs/contracts/gaps1/README.md` rows 3, 32 and 36).
//!
//! * `devices.list`: serial ports (enumerated, never opened), which ones match the configured USB filter
//!   (VID:PID and product string), the device identity in their serial number, each port's `role`
//!   (`keyboard`, `chip_port`: the chip's USB-Serial-JTAG `303a:1001` of safe mode or flash mode, or
//!   `other`), and the keyboard `selected` with `devices.select`.
//! * `devices.select {"device_id"}`: the keyboard the `auto` endpoint connects to, stored as
//!   `[devices] device_id` (this feature's own config section, written with `config::edit_section`) and
//!   put in the [`DeviceChoice`] cell the connector reads on every attempt ([`connector`]); a choice that
//!   differs from the keyboard linked now ends that session, so the next attempt (at the minimum back-off)
//!   finds the chosen one.
//! * `devices.reboot`: control.REBOOT on the linked device (normal, safe mode or ROM download mode); the
//!   link supervisor expects the restart and repeats the handshake.
//! * The page (`status.link.device.page`): after every handshake a GET `ui.page` (spawned off the
//!   controller), and every PAGE_SHOWN EVT; a PAGE_SHOWN that arrives after the GET was sent wins over the
//!   GET's answer. Forgotten when the session ends; every change wakes [`DevicesFeature::watch_page`], from
//!   which the IPC server sends a `link.state` notification.
//! * The problem `devices.safe_mode` (`docs/contracts/lifecycle/` "Problem ids"): while the link is not
//!   linked the ports are enumerated every 5 s (on the blocking pool), and the problem is set while a
//!   `chip_port` and no `keyboard` port are listed; cleared when linked or the chip's port is gone. Not
//!   set while a firmware update holds the link (`WaitCause::Held`, fw-update request R-G1: every update
//!   shows exactly that bus between its REBOOT and the restart), and not watched with a `tcp://` endpoint
//!   (no USB keyboard is used then, and no port is enumerated).

pub mod connector;

pub use connector::{connector, DeviceChoice};

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use m80_ipc::api::devices::{DevicesSelectParams, PortRole};
use m80_ipc::api::service::{ActionKind, ProblemAction, Severity};
use m80_ipc::api::{self, method};
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::supervisor::WaitCause;
use m80_link::transport::USB_SERIAL_JTAG;
use m80_link::{Endpoint, LinkInfo, PortInfo};
use m80_proto::chan::control::{self, key, Get, PageShown, Reboot, RebootMode};
use m80_proto::msg::Message;
use m80_proto::Frame;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::error::ServiceError;
use crate::feature::{
    method_not_found, params, rpc_err, to_json, BoxFuture, ConfigSection, Feature, FeatureInit,
    RpcResult,
};
use crate::features::lifecycle::{problems, NewProblem, ProblemSink};
use crate::service::{DeviceLister, ServiceHandle, StaticLister};

/// The config section's name.
pub const SECTION: &str = "devices";

/// `[devices]` (written by `devices.select`).
pub const CONFIG: Option<ConfigSection> = Some(ConfigSection {
    name: SECTION,
    validate: validate_section,
});

/// The problem this feature reports.
pub const SAFE_MODE: &str = "devices.safe_mode";
/// While not linked, the ports are enumerated this often for [`SAFE_MODE`].
pub const SAFE_MODE_EVERY: Duration = Duration::from_secs(5);

/// `[devices]`: `device_id = "<12 to 32 lowercase hex digits>"`, absent = any keyboard.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DevicesSection {
    /// The chosen keyboard's device id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
}

/// 12 to 32 lowercase hex digits (HELLO `device_id`, `SerialPortEntry.device_id`).
pub fn valid_device_id(id: &str) -> bool {
    (12..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn validate_section(v: &toml::Value) -> Result<(), String> {
    let s: DevicesSection = v.clone().try_into().map_err(|e| e.to_string())?;
    match s.device_id {
        Some(id) if !valid_device_id(&id) => Err(format!(
            "device_id {id:?} must be 12 to 32 lowercase hex digits"
        )),
        _ => Ok(()),
    }
}

/// A port's role (`docs/contracts/gaps1/README.md` "Row 32").
pub fn role_of(p: &PortInfo) -> PortRole {
    if p.matches {
        PortRole::Keyboard
    } else if p.vid == Some(USB_SERIAL_JTAG.vid) && p.pid == Some(USB_SERIAL_JTAG.pid) {
        PortRole::ChipPort
    } else {
        PortRole::Other
    }
}

/// The keyboard is in safe mode or flash mode by the bus alone: the chip's port and no keyboard port.
pub fn looks_like_safe_mode(ports: &[PortInfo]) -> bool {
    let roles: Vec<PortRole> = ports.iter().map(role_of).collect();
    roles.contains(&PortRole::ChipPort) && !roles.contains(&PortRole::Keyboard)
}

/// Owner-facing texts (English; the design's "Problem wording", apostrophes U+2019).
pub mod texts {
    /// `devices.safe_mode`'s title.
    pub const SAFE_MODE_TITLE: &str = "The keyboard is in safe mode or flash mode";
    /// `devices.safe_mode`'s detail.
    pub const SAFE_MODE_DETAIL: &str =
        "Only its own USB port is present (303a:1001), not the normal one. Device shows the ways out.";
    /// `devices.safe_mode`'s action label (`open` `device`).
    pub const OPEN_DEVICE: &str = "Open Device";
}

/// `devices.safe_mode`.
pub fn safe_mode_problem() -> NewProblem {
    NewProblem {
        id: SAFE_MODE,
        severity: Severity::Warning,
        title: texts::SAFE_MODE_TITLE.into(),
        detail: texts::SAFE_MODE_DETAIL.into(),
        action: Some(ProblemAction {
            kind: ActionKind::Open,
            target: "device".into(),
            params: None,
            label: texts::OPEN_DEVICE.into(),
        }),
    }
}

/// Builds the feature (takes [`FeatureInit::devices`], default an empty list, and the [`DeviceChoice`] of
/// `ServiceOptions::extensions`, default the cell of `[devices]`).
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let lister = init
        .devices
        .take()
        .unwrap_or_else(|| Arc::new(StaticLister::default()));
    let choice = init
        .extensions
        .take::<DeviceChoice>()
        .unwrap_or_else(|| DeviceChoice::from_config(init.config));
    Arc::new(DevicesFeature {
        lister,
        choice,
        page: Mutex::new(PageState::default()),
        page_changes: watch::channel(0).0,
        problems: OnceLock::new(),
        select_lock: tokio::sync::Mutex::new(()),
    })
}

/// The page of the session in progress.
#[derive(Debug, Default)]
struct PageState {
    /// The session's generation (None: not linked).
    generation: Option<u64>,
    /// The page (None: unknown).
    page: Option<String>,
    /// PAGE_SHOWN events of this session so far (a GET answer counts only if none came after it was sent).
    events: u64,
}

/// The devices feature.
pub struct DevicesFeature {
    lister: Arc<dyn DeviceLister>,
    choice: DeviceChoice,
    page: Mutex<PageState>,
    /// Bumped on every change of the page.
    page_changes: watch::Sender<u64>,
    problems: OnceLock<Arc<dyn ProblemSink>>,
    /// One `devices.select` at a time.
    select_lock: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for DevicesFeature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DevicesFeature")
            .field("choice", &self.choice.get())
            .finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `-32602` naming `device_id`.
fn invalid_id() -> ErrorObject {
    ErrorObject::new(
        code::INVALID_PARAMS,
        "device_id must be 12 to 32 lowercase hex digits",
    )
    .with_data(json!({"key": "device_id"}))
}

impl DevicesFeature {
    /// `devices.list`.
    pub fn list(&self, h: &ServiceHandle) -> Result<api::DevicesList, ServiceError> {
        let ports = self
            .lister
            .list()
            .map_err(|e| ServiceError::Io(format!("serial enumeration failed: {e}")))?;
        let cfg = h.config();
        Ok(api::DevicesList {
            endpoint: cfg.link.endpoint.clone(),
            usb_filter: cfg.usb_id().to_string(),
            usb_product: cfg.usb_filter().product,
            selected: self.choice.get(),
            ports: ports
                .into_iter()
                .map(|p| api::SerialPortEntry {
                    role: Some(role_of(&p)),
                    path: p.path,
                    vid: p.vid,
                    pid: p.pid,
                    manufacturer: p.manufacturer,
                    product: p.product,
                    serial_number: p.serial_number,
                    matches: p.matches,
                    device_id: p.device_id,
                })
                .collect(),
        })
    }

    /// The keyboard chosen now (`devices.list` `selected`).
    pub fn selected(&self) -> Option<String> {
        self.choice.get()
    }

    /// `devices.select`: validates, stores `[devices]`, updates the cell, and ends a session linked to
    /// another keyboard than the new choice.
    pub async fn select(&self, h: &ServiceHandle, p: Option<Value>) -> RpcResult {
        let raw = match p {
            None | Some(Value::Null) => json!({}),
            Some(v) => v,
        };
        let id = match raw.get("device_id") {
            Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            _ => {
                return Err(ErrorObject::new(
                    code::INVALID_PARAMS,
                    "device_id must be 12 to 32 lowercase hex digits, or null",
                )
                .with_data(json!({"key": "device_id"})))
            }
        };
        let a = DevicesSelectParams { device_id: id };
        let cfg = h.config();
        if !matches!(cfg.endpoint(), Ok(Endpoint::Auto)) {
            return Err(ErrorObject::new(
                code::INVALID_PARAMS,
                format!(
                    "the link endpoint is {:?}, not \"auto\": there is no keyboard to choose",
                    cfg.link.endpoint
                ),
            )
            .with_data(json!({"key": "device_id", "reason": "endpoint"})));
        }
        if a.device_id.as_deref().is_some_and(|id| !valid_device_id(id)) {
            return Err(invalid_id());
        }
        let _g = self.select_lock.lock().await;
        let path = std::path::PathBuf::from(h.status().service.config_path);
        let section = a.device_id.clone().map(|id| DevicesSection {
            device_id: Some(id),
        });
        crate::config::edit_section(&path, SECTION, |_| Ok(section))
            .map_err(|e| rpc_err(ServiceError::Io(e)))?;
        let changed = self.choice.set(a.device_id.clone());
        tracing::info!(device_id = ?a.device_id, changed, "devices: keyboard chosen");
        if let (true, Some(want)) = (changed, a.device_id.as_deref()) {
            if let Ok((session, info)) = h.linked() {
                if m80_proto::to_hex(&info.device.device_id) != want {
                    tracing::info!("devices: linked to another keyboard; ending that session");
                    session.close();
                }
            }
        }
        to_json(api::Empty {})
    }

    /// `devices.reboot`: replies once the device acknowledged the REBOOT.
    pub async fn reboot(&self, h: &ServiceHandle, mode: &str) -> Result<(), ServiceError> {
        let mode = match mode {
            "normal" => RebootMode::Normal,
            "safe" => RebootMode::Safe,
            "bootloader" => RebootMode::Bootloader,
            _ => {
                return Err(ServiceError::InvalidParams(
                    "mode must be \"normal\", \"safe\" or \"bootloader\"".into(),
                ))
            }
        };
        h.linked()?;
        h.link().call(&Reboot { mode }).await?;
        Ok(())
    }

    /// The page the keyboard shows in session `generation`, if known.
    pub fn page(&self, generation: u64) -> Option<String> {
        let p = lock(&self.page);
        p.page.clone().filter(|_| p.generation == Some(generation))
    }

    /// Changes whenever the page changes (the IPC server's `link.state` notifications).
    pub fn watch_page(&self) -> watch::Receiver<u64> {
        self.page_changes.subscribe()
    }

    /// Sets the page of session `generation` (nothing for another session or the same page).
    fn set_page(st: &mut PageState, page: String) -> bool {
        if st.page.as_deref() == Some(page.as_str()) {
            return false;
        }
        st.page = Some(page);
        true
    }

    fn page_changed(&self) {
        self.page_changes.send_modify(|v| *v += 1);
    }

    /// The answer to the handshake's GET `ui.page`, sent when the session had seen `events` PAGE_SHOWNs.
    fn got_page(&self, generation: u64, events: u64, page: String) {
        let changed = {
            let mut st = lock(&self.page);
            if st.generation != Some(generation) || st.events != events {
                return;
            }
            Self::set_page(&mut st, page)
        };
        if changed {
            self.page_changed();
        }
    }

    /// GET `ui.page` for session `generation` (spawned after the handshake): a text value sets the page;
    /// ERR 4 (a firmware without the key), any other error or no answer leaves it unknown.
    async fn read_page(h: ServiceHandle, generation: u64) {
        let f = h.feature_ref::<DevicesFeature>();
        let Ok((session, info)) = h.linked() else {
            return;
        };
        if info.generation != generation {
            return;
        }
        let events = lock(&f.page).events;
        match session
            .call(&Get {
                key: key::UI_PAGE.into(),
            })
            .await
        {
            Ok(r) => match r.value.as_text() {
                Some(page) => f.got_page(generation, events, page.to_owned()),
                None => tracing::debug!("devices: ui.page is not text; the page stays unknown"),
            },
            Err(e) => tracing::debug!(error = %e, "devices: no ui.page; the page stays unknown"),
        }
    }

    /// Clears or sets `devices.safe_mode` from what the bus shows (`ports` None: not enumerated).
    fn judge_safe_mode(&self, h: &ServiceHandle, ports: Option<&[PortInfo]>) {
        let Some(sink) = self.problems.get() else {
            return;
        };
        let quiet = link_quiet(h);
        match ports {
            Some(ports) if !quiet && looks_like_safe_mode(ports) => sink.set(safe_mode_problem()),
            Some(_) => sink.clear(SAFE_MODE),
            None if quiet => sink.clear(SAFE_MODE),
            None => {}
        }
    }
}

/// Linked, or held for a firmware update: no safe-mode problem then.
fn link_quiet(h: &ServiceHandle) -> bool {
    h.link().state().linked().is_some() || matches!(h.link().wait_cause(), Some(WaitCause::Held))
}

/// Watches the bus for `devices.safe_mode` while the link is not linked (module docs).
async fn safe_mode_watch(f: Arc<DevicesFeature>, h: ServiceHandle) {
    if f.problems.get().is_none() || matches!(h.config().endpoint(), Ok(Endpoint::Tcp(_))) {
        return;
    }
    let shutdown = h.shutdown_token();
    let mut link = h.watch_link();
    let mut causes = h.link().watch_wait_cause();
    let mut tick = tokio::time::interval(SAFE_MODE_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            r = link.changed() => {
                if r.is_err() {
                    break;
                }
                f.judge_safe_mode(&h, None);
            }
            r = causes.changed() => {
                if r.is_err() {
                    break;
                }
                f.judge_safe_mode(&h, None);
            }
            _ = tick.tick() => {
                if link_quiet(&h) {
                    f.judge_safe_mode(&h, None);
                    continue;
                }
                let lister = f.lister.clone();
                match tokio::task::spawn_blocking(move || lister.list()).await {
                    Ok(Ok(ports)) => f.judge_safe_mode(&h, Some(&ports)),
                    Ok(Err(e)) => tracing::debug!(error = %e, "devices: enumeration failed"),
                    Err(e) => tracing::debug!(error = %e, "devices: enumeration task failed"),
                }
            }
        }
    }
}

impl Feature for DevicesFeature {
    fn name(&self) -> &'static str {
        "devices"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        match problems(&h).register("devices", &[SAFE_MODE]) {
            Ok(sink) => {
                let _ = self.problems.set(sink);
            }
            Err(e) => tracing::warn!(error = %e, "devices: safe mode is not reported as a problem"),
        }
        Some(tokio::spawn(safe_mode_watch(self, h)))
    }

    fn on_linked(&self, h: &ServiceHandle, info: &Arc<LinkInfo>) {
        *lock(&self.page) = PageState {
            generation: Some(info.generation),
            page: None,
            events: 0,
        };
        if let Some(sink) = self.problems.get() {
            sink.clear(SAFE_MODE);
        }
        tokio::spawn(Self::read_page(h.clone(), info.generation));
    }

    fn on_unlinked(&self, _h: &ServiceHandle) {
        // The link state's own change notifies; the page goes with the session.
        *lock(&self.page) = PageState::default();
    }

    fn on_event(&self, h: &ServiceHandle, f: &Frame) {
        if f.chan != control::ID || f.method != control::method::PAGE_SHOWN {
            return;
        }
        let page = match PageShown::decode(&f.payload) {
            Ok(p) => p.page,
            Err(e) => {
                tracing::debug!(error = %e, "devices: bad PAGE_SHOWN");
                return;
            }
        };
        let current = h.link().state().linked().map(|i| i.generation);
        let changed = {
            let mut st = lock(&self.page);
            if st.generation.is_none() || st.generation != current {
                return;
            }
            st.events += 1;
            Self::set_page(&mut st, page)
        };
        if changed {
            self.page_changed();
        }
    }

    fn methods(&self) -> &'static [&'static str] {
        &[
            method::DEVICES_LIST,
            method::DEVICES_REBOOT,
            method::DEVICES_SELECT,
        ]
    }

    fn call<'a>(
        &'a self,
        h: &'a ServiceHandle,
        m: &'a str,
        p: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            match m {
                method::DEVICES_LIST => to_json(self.list(h).map_err(rpc_err)?),
                method::DEVICES_REBOOT => {
                    let a: api::DevicesRebootParams = params(p)?;
                    self.reboot(h, &a.mode).await.map_err(rpc_err)?;
                    to_json(api::Empty {})
                }
                method::DEVICES_SELECT => self.select(h, p).await,
                other => Err(method_not_found(other)),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use m80_link::UsbFilter;

    fn usb(path: &str, pid: u16, product: Option<&str>, serial: Option<&str>) -> PortInfo {
        PortInfo::usb(
            path.into(),
            0x303A,
            pid,
            serial.map(Into::into),
            Some("Espressif".into()),
            product.map(Into::into),
            &UsbFilter::default(),
        )
    }

    #[test]
    fn roles_and_the_safe_mode_rule() {
        let kb = usb(
            "/dev/cu.usbmodem1101",
            0x4001,
            Some(m80_link::transport::M80FW_USB_PRODUCT),
            Some("M80-A1B2C3D4E5F6"),
        );
        let chip = usb("/dev/cu.usbmodem3101", 0x1001, Some("USB JTAG/serial debug unit"), None);
        let stock = usb("/dev/cu.usbmodem4101", 0x4001, Some("TinyUSB CDC"), None);
        let bt = PortInfo::other("/dev/cu.Bluetooth-Incoming-Port".into());
        assert_eq!(role_of(&kb), PortRole::Keyboard);
        assert_eq!(role_of(&chip), PortRole::ChipPort);
        assert_eq!(role_of(&stock), PortRole::Other, "the stock firmware is not ours");
        assert_eq!(role_of(&bt), PortRole::Other);
        assert!(looks_like_safe_mode(&[chip.clone(), bt.clone()]));
        assert!(!looks_like_safe_mode(&[chip.clone(), kb.clone()]), "a keyboard is there");
        assert!(!looks_like_safe_mode(&[bt, stock]));
        assert!(!looks_like_safe_mode(&[]));
    }

    #[test]
    fn device_ids_and_the_section() {
        for ok in ["a1b2c3d4e5f6", "0123456789abcdef0123456789abcdef"] {
            assert!(valid_device_id(ok), "{ok}");
        }
        for bad in ["A1B2", "a1b2c3d4e5f", "A1B2C3D4E5F6", "a1b2c3d4e5fg", "0123456789abcdef0123456789abcdef0", ""] {
            assert!(!valid_device_id(bad), "{bad}");
        }
        let ok: toml::Value = toml::from_str("device_id = \"a1b2c3d4e5f6\"").unwrap();
        assert!(validate_section(&ok).is_ok());
        let bad: toml::Value = toml::from_str("device_id = \"A1B2\"").unwrap();
        assert!(validate_section(&bad).is_err());
        let unknown: toml::Value = toml::from_str("other = 1").unwrap();
        assert!(validate_section(&unknown).is_err());
        let empty: toml::Value = toml::from_str("").unwrap();
        assert!(validate_section(&empty).is_ok());
    }

    #[test]
    fn the_choice_from_the_section() {
        let mut cfg = crate::config::Config::default();
        assert_eq!(DeviceChoice::from_config(&cfg).get(), None);
        cfg.features
            .insert(SECTION.into(), toml::from_str("device_id = \"a1b2c3d4e5f6\"").unwrap());
        let c = DeviceChoice::from_config(&cfg);
        assert_eq!(c.get().as_deref(), Some("a1b2c3d4e5f6"));
        assert!(!c.set(Some("a1b2c3d4e5f6".into())), "unchanged");
        assert!(c.set(None));
        // not an id (a hand-made config that skipped validation): no choice
        cfg.features
            .insert(SECTION.into(), toml::from_str("device_id = \"XYZ\"").unwrap());
        assert_eq!(DeviceChoice::from_config(&cfg).get(), None);
    }

    #[test]
    fn the_problem_per_the_wording() {
        let p = safe_mode_problem();
        assert_eq!((p.id, p.severity), (SAFE_MODE, Severity::Warning));
        assert_eq!(p.title, "The keyboard is in safe mode or flash mode");
        assert_eq!(
            p.detail,
            "Only its own USB port is present (303a:1001), not the normal one. Device shows the ways out."
        );
        let a = p.action.unwrap();
        assert_eq!((a.kind, a.target.as_str(), a.label.as_str()), (ActionKind::Open, "device", "Open Device"));
    }
}
