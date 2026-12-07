//! Channel 0 — control: HELLO, PING, TIME_SET, INFO, REBOOT, SET/GET (`brightness`,
//! `sleep_timeout_s`, `theme`, `wallpaper`; GET also `link.host_id` / `link.host_name` and `ui.page`),
//! OPEN/CLOSE of dynamic plugin channels (the device allocates odd ids 17..=253), and the EVT
//! PAGE_SHOWN (`docs/contracts/gaps1/README.md` "Row 3").
//!
//! Test switches: [`show_page`] (the person pages the keyboard: GET `ui.page` and a PAGE_SHOWN while a
//! session is live), [`set_ui_page_supported`] (`false`: a firmware before `ui.page`, GET → ERR 4, no
//! PAGE_SHOWN) and [`refuse_time_set`] (TIME_SET answered with an ERR).

use std::time::Duration;

use m80_link::IncomingRequest;
use m80_proto::chan::{self, control::method as cm};
use m80_proto::chan::control::{
    key, Close, Get, GetRsp, Hello, HelloRsp, Info, Open, OpenRsp, PageShown, Reboot, Set, TimeSet,
};
use m80_proto::msg::{Ack, Bytes, ErrorCode, Message};
use m80_proto::Value;
use tokio::time::Instant;

use super::{dec, Ctx, SimChannel};
use crate::sd::{DevErr, Reply};
use crate::{Sim, SimState, TimeRecord};

/// The page a booted keyboard shows.
const FIRST_PAGE: &str = "home";

/// What the control channel keeps besides the settings ([`SimState::ext`]).
#[derive(Debug)]
pub struct ControlState {
    /// The pager page shown now (GET `ui.page`); `home` after every boot.
    pub page: String,
    /// The firmware knows `ui.page` and PAGE_SHOWN (default true).
    pub ui_page: bool,
    /// TIME_SET is answered with this ERR instead of `{}` (default none).
    pub time_set_err: Option<(ErrorCode, String)>,
    /// PAGE_SHOWN events sent.
    pub pages_sent: u64,
}

impl Default for ControlState {
    fn default() -> Self {
        ControlState {
            page: FIRST_PAGE.into(),
            ui_page: true,
            time_set_err: None,
            pages_sent: 0,
        }
    }
}

/// ERR 4 `unknown key` (a key without `.set`, or one this firmware does not know).
fn unknown_key() -> DevErr {
    DevErr::new(ErrorCode::NotFound, "unknown key")
}

/// The person pages the keyboard to `page`: GET `ui.page` reports it from now on, and while a session
/// is live the device sends PAGE_SHOWN `{"page"}` (not with [`set_ui_page_supported`] false).
pub async fn show_page(sim: &Sim, page: &str) {
    let send = sim.update(|s| {
        let c = s.ext::<ControlState>();
        c.page = page.to_owned();
        c.ui_page
    });
    if !send {
        return;
    }
    if let Some(session) = sim.session().filter(|s| !s.is_closed()) {
        let evt = PageShown {
            page: page.to_owned(),
        };
        match session.notify(chan::CONTROL, cm::PAGE_SHOWN, evt.encode()).await {
            Ok(()) => sim.update(|s| s.ext::<ControlState>().pages_sent += 1),
            Err(e) => tracing::debug!(error = %e, "sim: PAGE_SHOWN not sent"),
        }
    }
}

/// `false`: the simulated firmware predates `ui.page` (GET and SET → ERR 4 `unknown key`, no
/// PAGE_SHOWN); `true` (the default): it knows them.
pub fn set_ui_page_supported(sim: &Sim, on: bool) {
    sim.update(|s| s.ext::<ControlState>().ui_page = on);
}

/// TIME_SET is answered with ERR `code` `msg` from now on (`None`: `{}` again, the default).
pub fn refuse_time_set(sim: &Sim, err: Option<(ErrorCode, &str)>) {
    sim.update(|s| {
        s.ext::<ControlState>().time_set_err = err.map(|(c, m)| (c, m.to_owned()));
    });
}

/// The page GET `ui.page` reports now.
pub fn page(sim: &Sim) -> String {
    sim.with(|s| {
        s.ext_ref::<ControlState>()
            .map_or_else(|| FIRST_PAGE.to_owned(), |c| c.page.clone())
    })
}

/// The control channel.
#[derive(Debug)]
pub struct Channel;

impl SimChannel for Channel {
    const ID: u8 = chan::CONTROL;

    fn init(s: &mut SimState) {
        s.ext::<ControlState>();
        s.settings.insert("brightness".into(), Value::from(80u64));
        s.settings.insert("sleep_timeout_s".into(), Value::from(300u64));
        s.settings.insert("theme".into(), Value::text("default"));
        s.settings
            .insert("wallpaper".into(), Value::text("/wallpapers/default.png"));
    }

    fn on_boot(s: &mut SimState) {
        s.channels.clear();
        s.negotiated_max_frame = m80_proto::MAX_FRAME;
        s.ext::<ControlState>().page = FIRST_PAGE.into();
    }

    fn setting(key: &str, v: &Value) -> Option<Result<(), DevErr>> {
        let bad = |m: &str| Some(Err(DevErr::new(ErrorCode::BadPayload, m)));
        match key {
            "brightness" => match v.as_integer() {
                Some(n) if (0..=100).contains(&n) => Some(Ok(())),
                _ => bad("brightness must be an integer 0-100"),
            },
            "sleep_timeout_s" => match v.as_integer() {
                Some(n) if (0..=86_400).contains(&n) => Some(Ok(())),
                _ => bad("sleep_timeout_s must be an integer 0-86400"),
            },
            "theme" | "wallpaper" => match v.as_text() {
                Some(t) if t.len() <= 255 => Some(Ok(())),
                _ => bad("expected text"),
            },
            // read-only
            key::UI_PAGE => Some(Err(unknown_key())),
            _ => None,
        }
    }

    fn request(ctx: &mut Ctx<'_>, req: &IncomingRequest) -> Reply {
        let sim = ctx.sim;
        match req.method {
            cm::HELLO => {
                let h: Hello = dec(req)?;
                if h.proto != 1 {
                    return Err(DevErr::new(ErrorCode::Unsupported, "protocol version"));
                }
                // max_frame = min(host, device), never below 256.
                let mf = (h.max_frame as usize)
                    .min(sim.inner.cfg.max_frame as usize)
                    .max(m80_proto::MIN_NEGOTIATED_FRAME);
                ctx.session.set_max_frame_tx(mf);
                // A new host session is never answered from the previous session's cache.
                ctx.session.clear_dedupe();
                sim.update(|s| {
                    s.hellos.push(h);
                    s.negotiated_max_frame = mf;
                    s.channels.clear();
                    super::on_hello(s);
                });
                if let Some(sub) = sim.inner.cfg.subscribe.clone() {
                    let s = ctx.session.clone();
                    let sim = sim.clone();
                    ctx.after(async move {
                        let r = s.call(&sub).await;
                        sim.note_answer(&r);
                        if let Err(e) = r {
                            tracing::warn!(error = %e, "sim: SUBSCRIBE failed");
                        }
                    });
                }
                let cfg = &sim.inner.cfg;
                Ok(HelloRsp {
                    proto: 1,
                    fw: cfg.fw.clone(),
                    fw_ver: cfg.fw_ver.clone(),
                    device_id: Bytes(cfg.device_id.clone()),
                    max_frame: cfg.max_frame,
                    caps: cfg.caps.clone(),
                    boot_id: Some(sim.with(|s| s.boot_id)),
                }
                .encode())
            }
            cm::PING => Ok(req.payload.clone()),
            cm::TIME_SET => {
                let t: TimeSet = dec(req)?;
                let refused = sim.update(|s| {
                    let refused = s.ext::<ControlState>().time_set_err.clone();
                    if refused.is_none() {
                        let boot = s.boot_count;
                        s.time_sets.push(TimeRecord {
                            at: Instant::now(),
                            boot,
                            msg: t,
                        });
                    }
                    refused
                });
                match refused {
                    Some((code, msg)) => Err(DevErr::new(code, msg)),
                    None => Ok(Ack {}.encode()),
                }
            }
            cm::INFO => {
                let c = sim.config();
                let (panel, pogo, extra) = (c.info_panel.clone(), c.info_pogo, c.info_extra.clone());
                Ok(sim
                .with(|s| Info {
                    uptime_ms: s.uptime_ms(),
                    heap_free: 312_000,
                    psram_free: 28 << 20,
                    sd_total: s.sd.total_bytes,
                    sd_free: s.sd.free_bytes(),
                    brightness: s
                        .settings
                        .get("brightness")
                        .and_then(Value::as_integer)
                        .unwrap_or(0) as u32,
                    boot_id: Some(s.boot_id),
                    boot_count: Some(0),
                    reset_reason: Some("poweron".into()),
                    panel,
                    pogo,
                    extra,
                })
                .encode())
            }
            cm::REBOOT => {
                let r: Reboot = dec(req)?;
                // Retries with the same seq are answered from the session's duplicate cache;
                // any other REBOOT while one is pending is acknowledged without a second reboot.
                let schedule = sim.update(|s| {
                    s.reboots_requested.push(r.mode);
                    !std::mem::replace(&mut s.reboot_pending, true)
                });
                if schedule {
                    let sim = sim.clone();
                    ctx.after(async move {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        if sim.inner.cfg.reboot_drops_connection {
                            sim.restart();
                        } else {
                            sim.reboot_in_place();
                        }
                    });
                }
                Ok(Ack {}.encode())
            }
            cm::SET => {
                let r: Set = dec(req)?;
                super::setting(&r.key, &r.value)?;
                sim.update(|s| s.settings.insert(r.key, r.value));
                Ok(Ack {}.encode())
            }
            cm::GET => {
                let r: Get = dec(req)?;
                if r.key == key::UI_PAGE {
                    return sim.update(|s| {
                        let c = s.ext::<ControlState>();
                        if c.ui_page {
                            Ok(GetRsp {
                                value: Value::text(c.page.clone()),
                            }
                            .encode())
                        } else {
                            Err(unknown_key())
                        }
                    });
                }
                let v = sim.with(|s| match r.key.as_str() {
                    // Session identity from the last HELLO (like the firmware).
                    "link.host_id" => Some(
                        s.hellos
                            .last()
                            .and_then(|h| h.host_id.clone())
                            .map_or(Value::Null, |b| Value::Bytes(b.0)),
                    ),
                    "link.host_name" => Some(Value::text(
                        s.hellos
                            .last()
                            .and_then(|h| h.host_name.clone())
                            .unwrap_or_default(),
                    )),
                    _ => s.settings.get(&r.key).cloned(),
                });
                match v {
                    Some(value) => Ok(GetRsp { value }.encode()),
                    None => Err(DevErr::new(
                        ErrorCode::NotFound,
                        format!("unknown setting {:?}", r.key),
                    )),
                }
            }
            cm::OPEN => {
                let r: Open = dec(req)?;
                sim.update(|s| {
                    if !s.plugins.is_enabled(&r.plugin) {
                        return Err(DevErr::new(
                            ErrorCode::NotFound,
                            "plugin not installed or not enabled",
                        ));
                    }
                    // The device allocates odd ids (the host even ones).
                    let free = chan::device_allocated()
                        .find(|c| !s.channels.contains_key(c))
                        .ok_or_else(|| DevErr::new(ErrorCode::Busy, "no free channel"))?;
                    s.channels.insert(free, r.plugin);
                    Ok(OpenRsp { chan: free }.encode())
                })
            }
            cm::CLOSE => {
                let r: Close = dec(req)?;
                sim.update(|s| match s.channels.remove(&r.chan) {
                    Some(_) => Ok(Ack {}.encode()),
                    None => Err(DevErr::new(ErrorCode::NotFound, "channel not open")),
                })
            }
            _ => Err(DevErr::new(ErrorCode::UnknownMethod, "unknown method")),
        }
    }
}
