//! Channel 0 — control: handshake, liveness, time, device info, reboot, settings, dynamic channels.

use alloc::string::String;
use alloc::vec::Vec;

use crate::msg::{cbor_map, no_payload, request, Ack, Bytes, Field, Message, PayloadError};
use crate::cbor::Value;
use crate::chan::CONTROL;

/// Channel id.
pub const ID: u8 = crate::chan::CONTROL;

/// Method ids on the control channel.
pub mod method {
    /// host→dev handshake.
    pub const HELLO: u16 = 1;
    /// Liveness echo (either direction).
    pub const PING: u16 = 2;
    /// host→dev wall-clock time.
    pub const TIME_SET: u16 = 3;
    /// host→dev device status.
    pub const INFO: u16 = 4;
    /// host→dev reboot.
    pub const REBOOT: u16 = 5;
    /// host→dev write a setting.
    pub const SET: u16 = 6;
    /// host→dev read a setting.
    pub const GET: u16 = 7;
    /// dev→host EVT carrying [`super::PageShown`]: the pager page the keyboard shows changed
    /// (`docs/contracts/gaps1/README.md` "Row 3"). (8 is CHANGED, `docs/contracts/settings-device/`.)
    pub const PAGE_SHOWN: u16 = 9;
    /// Open a dynamic plugin channel (either direction).
    pub const OPEN: u16 = 16;
    /// Close a dynamic plugin channel (either direction).
    pub const CLOSE: u16 = 17;
}

/// Length of [`Hello::host_id`].
pub const HOST_ID_LEN: usize = 16;
/// Length of [`Hello::profile_rev`].
pub const PROFILE_REV_LEN: usize = 8;

cbor_map! {
    /// HELLO request (host→dev).
    ///
    /// `host_id`, `host_name` and `profile_rev` are the optional session identity from the v1
    /// clarifications; devices that do not know them ignore them. A HELLO must fit in a 256-byte
    /// frame (see [`Hello::validate`]).
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct Hello {
        /// Protocol major version (1).
        pub proto: u32,
        /// Host software name.
        pub host: String,
        /// Host software version.
        pub host_ver: String,
        /// Largest decoded frame the host accepts.
        pub max_frame: u32,
        /// Stable per computer install, 16 bytes.
        pub host_id: Option<Bytes>,
        /// Human-readable computer name.
        pub host_name: Option<String>,
        /// Revision of the host's profile for this device, 8 bytes (multi-computer profiles).
        pub profile_rev: Option<Bytes>,
    }
}

impl Hello {
    /// Checks the lengths of the session-identity fields and that the request fits the 256-byte
    /// minimum frame.
    pub fn validate(&self) -> Result<(), PayloadError> {
        if self
            .host_id
            .as_ref()
            .is_some_and(|b| b.len() != HOST_ID_LEN)
        {
            return Err(PayloadError::Invalid {
                key: "host_id",
                reason: "must be 16 bytes",
            });
        }
        if self
            .profile_rev
            .as_ref()
            .is_some_and(|b| b.len() != PROFILE_REV_LEN)
        {
            return Err(PayloadError::Invalid {
                key: "profile_rev",
                reason: "must be 8 bytes",
            });
        }
        if self.encode().len() + crate::MIN_FRAME > crate::MIN_NEGOTIATED_FRAME {
            return Err(PayloadError::Invalid {
                key: "host_name",
                reason: "HELLO must fit in 256 bytes",
            });
        }
        Ok(())
    }
}

cbor_map! {
    /// HELLO response.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct HelloRsp {
        /// Protocol major version (1).
        pub proto: u32,
        /// Firmware name.
        pub fw: String,
        /// Firmware version.
        pub fw_ver: String,
        /// Unique device id, 6..=16 bytes.
        pub device_id: Bytes,
        /// Largest decoded frame the device accepts.
        pub max_frame: u32,
        /// Optional features, e.g. `"files"`, `"plugins"`, `"wasm"`, `"stats"`.
        pub caps: Vec<String>,
        /// Picked by the device at boot and kept until it restarts; a different value means the
        /// device restarted (v1 clarifications). `None` from devices predating it.
        pub boot_id: Option<u64>,
    }
}

impl HelloRsp {
    /// Checks protocol constraints the type system cannot express.
    pub fn validate(&self) -> Result<(), PayloadError> {
        if !(6..=16).contains(&self.device_id.len()) {
            return Err(PayloadError::Invalid {
                key: "device_id",
                reason: "must be 6..=16 bytes",
            });
        }
        Ok(())
    }

    /// True if the device advertises capability `cap`.
    pub fn has_cap(&self, cap: &str) -> bool {
        self.caps.iter().any(|c| c == cap)
    }
}

request!(Hello, CONTROL, method::HELLO, HelloRsp);

/// PING payload: any CBOR item, or no payload at all. The response echoes it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ping(pub Option<Value>);

impl Message for Ping {
    fn to_value(&self) -> Value {
        self.0.clone().unwrap_or(Value::Null)
    }
    fn from_value(v: &Value) -> Result<Self, PayloadError> {
        Ok(Ping(Some(v.clone())))
    }
    fn encode(&self) -> Vec<u8> {
        self.0.as_ref().map(Value::to_canonical).unwrap_or_default()
    }
    fn decode(bytes: &[u8]) -> Result<Self, PayloadError> {
        if bytes.is_empty() {
            return Ok(Ping(None));
        }
        Ok(Ping(Some(Value::decode(bytes)?)))
    }
}

request!(Ping, CONTROL, method::PING, Ping);

cbor_map! {
    /// TIME_SET request (host→dev).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct TimeSet {
        /// Milliseconds since the Unix epoch (UTC).
        pub unix_ms: u64,
        /// Local offset from UTC in minutes (e.g. -480 for PST).
        pub tz_min: i32,
        /// POSIX TZ rule (e.g. `MST7MDT,M3.2.0,M11.1.0`), not an IANA name. If absent or
        /// unparsable the device uses `tz_min`.
        pub tz: Option<String>,
    }
}

request!(TimeSet, CONTROL, method::TIME_SET, Ack);

no_payload! {
    /// INFO request (no payload).
    InfoReq
}

cbor_map! {
    /// INFO `panel`: the M-Panel trigger (`docs/contracts/hw-align`, "M-Panel trigger"). A sample is
    /// the contacts byte (bit n = contact n, 0xFF = no M-Panel); `None` (CBOR null) = not sampled
    /// (yet), unstable or unreadable, or nothing stored.
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct PanelInfo {
        /// Sampled early in this boot.
        pub early: Option<u64>,
        /// Sampled again when this boot was confirmed.
        pub late: Option<u64>,
        /// Stored by an earlier confirmed boot.
        pub seen: Option<u64>,
        /// The safe-mode panel trigger is armed (`seen` exists and is not 0xFF).
        pub armed: bool,
    }
}

/// INFO response.
///
/// Decoding is lenient about everything a firmware may add: the optional keys this version knows
/// (`panel`, `pogo`) are typed when they have the documented shape, and every other key, or a
/// known optional key of another shape, is kept as sent in [`Info::extra`] (so a newer firmware's
/// additions, such as a build id, reach the IPC `status` without a host change). Only the base
/// keys are required.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Info {
    /// Milliseconds since boot.
    pub uptime_ms: u64,
    /// Free internal heap, bytes.
    pub heap_free: u64,
    /// Free PSRAM, bytes.
    pub psram_free: u64,
    /// SD card capacity, bytes.
    pub sd_total: u64,
    /// SD card free space, bytes.
    pub sd_free: u64,
    /// Display brightness 0–100.
    pub brightness: u32,
    /// Same value as [`HelloRsp::boot_id`] for this boot.
    pub boot_id: Option<u64>,
    /// Consecutive boots that started and were not (yet) confirmed healthy, this one included
    /// until it is (m80fw: 30 s); the device enters safe mode after 3 failed starts
    /// (`docs/contracts/safemode`).
    pub boot_count: Option<u64>,
    /// Why the device last reset, e.g. `"poweron"`, `"sw"`, `"panic"`, `"task_wdt"`.
    pub reset_reason: Option<String>,
    /// The M-Panel trigger's samples and arming (hw-align).
    pub panel: Option<PanelInfo>,
    /// m80fw's raw M-Panel contacts byte of this boot's early read (an extra key).
    pub pogo: Option<u64>,
    /// Every other key, as sent, in the order received (keys whose name is not text are dropped).
    pub extra: Vec<(String, Value)>,
}

/// The keys of [`Info`] other than [`Info::extra`].
const INFO_KEYS: [&str; 11] = [
    "uptime_ms",
    "heap_free",
    "psram_free",
    "sd_total",
    "sd_free",
    "brightness",
    "boot_id",
    "boot_count",
    "reset_reason",
    "panel",
    "pogo",
];

impl Message for Info {
    fn to_value(&self) -> Value {
        let mut entries: Vec<(Value, Value)> = Vec::new();
        let mut put = |k: &str, v: Option<Value>| {
            if let Some(v) = v {
                entries.push((Value::text(k), v));
            }
        };
        put("uptime_ms", self.uptime_ms.to_field());
        put("heap_free", self.heap_free.to_field());
        put("psram_free", self.psram_free.to_field());
        put("sd_total", self.sd_total.to_field());
        put("sd_free", self.sd_free.to_field());
        put("brightness", self.brightness.to_field());
        put("boot_id", self.boot_id.to_field());
        put("boot_count", self.boot_count.to_field());
        put("reset_reason", self.reset_reason.to_field());
        put("panel", self.panel.to_field());
        put("pogo", self.pogo.to_field());
        for (k, v) in &self.extra {
            if !INFO_KEYS.contains(&k.as_str()) {
                put(k, Some(v.clone()));
            }
        }
        Value::Map(entries)
    }

    fn from_value(v: &Value) -> Result<Self, PayloadError> {
        let map = v.as_map().ok_or(PayloadError::NotAMap)?;
        let mut info = Info {
            uptime_ms: Field::from_field(v.get("uptime_ms"), "uptime_ms")?,
            heap_free: Field::from_field(v.get("heap_free"), "heap_free")?,
            psram_free: Field::from_field(v.get("psram_free"), "psram_free")?,
            sd_total: Field::from_field(v.get("sd_total"), "sd_total")?,
            sd_free: Field::from_field(v.get("sd_free"), "sd_free")?,
            brightness: Field::from_field(v.get("brightness"), "brightness")?,
            boot_id: Field::from_field(v.get("boot_id"), "boot_id")?,
            boot_count: Field::from_field(v.get("boot_count"), "boot_count")?,
            reset_reason: Field::from_field(v.get("reset_reason"), "reset_reason")?,
            panel: None,
            pogo: None,
            extra: Vec::new(),
        };
        for (k, val) in map {
            let Some(k) = k.as_text() else { continue };
            match k {
                "panel" => match <Option<PanelInfo> as Field>::from_field(Some(val), "panel") {
                    Ok(p) => info.panel = p,
                    Err(_) => info.extra.push((k.into(), val.clone())),
                },
                "pogo" => match <Option<u64> as Field>::from_field(Some(val), "pogo") {
                    Ok(p) => info.pogo = p,
                    Err(_) => info.extra.push((k.into(), val.clone())),
                },
                k if INFO_KEYS.contains(&k) => {}
                _ => info.extra.push((k.into(), val.clone())),
            }
        }
        Ok(info)
    }
}

request!(InfoReq, CONTROL, method::INFO, Info);

/// REBOOT mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebootMode {
    /// Normal restart.
    Normal,
    /// Restart into the USB bootloader (the chip's ROM download mode).
    Bootloader,
    /// Restart into safe mode: USB stays on the chip's USB-Serial-JTAG (flashing tool), no link
    /// (`docs/contracts/safemode`).
    Safe,
}

impl Field for RebootMode {
    fn to_field(&self) -> Option<Value> {
        Some(Value::text(match self {
            RebootMode::Normal => "normal",
            RebootMode::Bootloader => "bootloader",
            RebootMode::Safe => "safe",
        }))
    }
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        match String::from_field(v, key)?.as_str() {
            "normal" => Ok(RebootMode::Normal),
            "bootloader" => Ok(RebootMode::Bootloader),
            "safe" => Ok(RebootMode::Safe),
            _ => Err(PayloadError::Invalid {
                key,
                reason: "expected \"normal\", \"bootloader\" or \"safe\"",
            }),
        }
    }
}

cbor_map! {
    /// REBOOT request (host→dev). The device replies `{}` and then reboots.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Reboot {
        /// Reboot mode.
        pub mode: RebootMode,
    }
}

request!(Reboot, CONTROL, method::REBOOT, Ack);

cbor_map! {
    /// SET request (host→dev), e.g. `{"key": "brightness", "value": 0..=100}`.
    #[derive(Debug, Clone, PartialEq)]
    pub struct Set {
        /// Setting name.
        pub key: String,
        /// New value.
        pub value: Value,
    }
}

request!(Set, CONTROL, method::SET, Ack);

cbor_map! {
    /// GET request (host→dev).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Get {
        /// Setting name.
        pub key: String,
    }
}

cbor_map! {
    /// GET response.
    #[derive(Debug, Clone, PartialEq)]
    pub struct GetRsp {
        /// Current value.
        pub value: Value,
    }
}

request!(Get, CONTROL, method::GET, GetRsp);

/// Settings keys of the control channel the host reads itself.
pub mod key {
    /// GET only (SET → ERR 4 `unknown key`): the `.name` of the pager page the keyboard shows now
    /// (`home`, `stats`, `settings`, …; a page's sub-pages count as the page, overlays and the
    /// display being off do not change it). A firmware without it answers GET with ERR 4.
    pub const UI_PAGE: &str = "ui.page";
}

cbor_map! {
    /// PAGE_SHOWN event (dev→host, method 9): the pager page shown now changed. Sent within 200 ms
    /// of a change while a session is live; never after a HELLO by itself (the host reads
    /// [`key::UI_PAGE`] after its handshake).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PageShown {
        /// The page's `.name`, as GET `ui.page` reports it.
        pub page: String,
    }
}

cbor_map! {
    /// OPEN request (either direction): allocate a dynamic channel for a plugin.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Open {
        /// Plugin id.
        pub plugin: String,
    }
}

cbor_map! {
    /// OPEN response.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct OpenRsp {
        /// Allocated channel (16..=254).
        pub chan: u8,
    }
}

request!(Open, CONTROL, method::OPEN, OpenRsp);

cbor_map! {
    /// CLOSE request (either direction).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Close {
        /// Channel to close.
        pub chan: u8,
    }
}

request!(Close, CONTROL, method::CLOSE, Ack);

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn hello_rsp_validation() {
        let mut r = HelloRsp {
            proto: 1,
            fw: "fw".into(),
            fw_ver: "1".into(),
            device_id: Bytes(vec![0; 6]),
            max_frame: 4096,
            caps: vec!["stats".into()],
            boot_id: None,
        };
        assert!(r.validate().is_ok());
        assert!(r.has_cap("stats"));
        assert!(!r.has_cap("files"));
        r.device_id = Bytes(vec![0; 5]);
        assert!(r.validate().is_err());
        r.device_id = Bytes(vec![0; 17]);
        assert!(r.validate().is_err());
    }

    #[test]
    fn hello_session_identity_is_optional_and_validated() {
        let mut h = Hello {
            proto: 1,
            host: "m80d".into(),
            host_ver: "0.1.0".into(),
            max_frame: 4096,
            ..Hello::default()
        };
        assert!(h.validate().is_ok());
        let plain = h.encode();
        h.host_id = Some(Bytes(vec![7; HOST_ID_LEN]));
        h.host_name = Some("mac".into());
        h.profile_rev = Some(Bytes(vec![1; PROFILE_REV_LEN]));
        assert!(h.validate().is_ok());
        assert_eq!(Hello::decode(&h.encode()).unwrap(), h);
        // An old-style HELLO decodes with the identity absent.
        let old = Hello::decode(&plain).unwrap();
        assert_eq!(
            (old.host_id, old.host_name, old.profile_rev),
            (None, None, None)
        );
        h.host_id = Some(Bytes(vec![7; 15]));
        assert!(h.validate().is_err());
        h.host_id = Some(Bytes(vec![7; HOST_ID_LEN]));
        h.profile_rev = Some(Bytes(vec![1; 9]));
        assert!(h.validate().is_err());
        h.profile_rev = None;
        h.host_name = Some("x".repeat(200));
        assert!(h.validate().is_err(), "HELLO must fit in 256 bytes");
    }

    #[test]
    fn ping_preserves_empty_vs_item() {
        assert!(Ping(None).encode().is_empty());
        assert_eq!(Ping::decode(&[]).unwrap(), Ping(None));
        let p = Ping(Some(Value::text("hi")));
        assert_eq!(Ping::decode(&p.encode()).unwrap(), p);
    }

    #[test]
    fn info_req_has_no_payload() {
        assert!(InfoReq.encode().is_empty());
    }

    #[test]
    fn reboot_mode_text() {
        let r = Reboot {
            mode: RebootMode::Bootloader,
        };
        assert_eq!(Reboot::decode(&r.encode()).unwrap(), r);
        let bad = Value::Map(vec![(Value::text("mode"), Value::text("dfu"))]);
        assert!(Reboot::from_value(&bad).is_err());
    }

    #[test]
    fn page_shown_round_trip() {
        let p = PageShown {
            page: "settings".into(),
        };
        assert_eq!(PageShown::decode(&p.encode()).unwrap(), p);
        let bad = Value::Map(vec![(Value::text("page"), Value::from(3u64))]);
        assert!(PageShown::from_value(&bad).is_err());
        assert_eq!(key::UI_PAGE, "ui.page");
    }

    #[test]
    fn time_set_negative_offset() {
        let t = TimeSet {
            unix_ms: 1,
            tz_min: -480,
            tz: Some("America/Los_Angeles".into()),
        };
        assert_eq!(TimeSet::decode(&t.encode()).unwrap(), t);
    }
}
