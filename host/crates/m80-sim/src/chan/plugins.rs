//! Channel 3 — plugins: LIST/ENABLE/DISABLE/UNINSTALL/RESCAN over `<root>/plugins/`
//! ([`crate::plugins`]).

use m80_link::IncomingRequest;
use m80_proto::chan::plugins::{method as pm, Disable, Enable, ListRsp, Uninstall};
use m80_proto::chan::PLUGINS;
use m80_proto::msg::{Ack, ErrorCode, Message};

use super::{dec, Ctx, SimChannel};
use crate::sd::{DevErr, Reply};
use crate::SimState;

/// The plugins channel.
#[derive(Debug)]
pub struct Channel;

impl SimChannel for Channel {
    const ID: u8 = PLUGINS;
    const CAPS: &'static [&'static str] = &["plugins"];

    fn on_boot(s: &mut SimState) {
        s.plugins.scan();
    }

    fn request(ctx: &mut Ctx<'_>, req: &IncomingRequest) -> Reply {
        let sim = ctx.sim;
        match req.method {
            pm::LIST => Ok(sim
                .with(|s| ListRsp {
                    plugins: s.plugins.list(),
                })
                .encode()),
            pm::ENABLE => {
                let r: Enable = dec(req)?;
                sim.update(|s| s.plugins.set_enabled(&r.id, true))
                    .map(|_| Ack {}.encode())
            }
            pm::DISABLE => {
                let r: Disable = dec(req)?;
                sim.update(|s| {
                    s.channels.retain(|_, p| p != &r.id);
                    s.plugins.set_enabled(&r.id, false)
                })
                .map(|_| Ack {}.encode())
            }
            pm::UNINSTALL => {
                let r: Uninstall = dec(req)?;
                sim.update(|s| {
                    s.channels.retain(|_, p| p != &r.id);
                    s.plugins.uninstall(&r.id)
                })
                .map(|_| Ack {}.encode())
            }
            pm::RESCAN => {
                sim.update(|s| s.plugins.scan());
                Ok(Ack {}.encode())
            }
            _ => Err(DevErr::new(ErrorCode::UnknownMethod, "unknown method")),
        }
    }
}
