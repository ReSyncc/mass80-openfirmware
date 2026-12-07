//! Channel 1 — system: records STATS EVTs (with timestamps). SUBSCRIBE is device→host; the
//! simulator sends it via [`crate::Sim::subscribe`] or automatically after HELLO
//! ([`crate::SimConfig::subscribe`]).

use m80_link::IncomingRequest;
use m80_proto::chan::system::{method, Stats};
use m80_proto::chan::SYSTEM;
use m80_proto::msg::{ErrorCode, Message};
use m80_proto::Frame;
use tokio::time::Instant;

use super::{Ctx, SimChannel};
use crate::sd::{DevErr, Reply};
use crate::{Sim, StatsRecord, MAX_STATS_RECORDS};

/// The system channel.
#[derive(Debug)]
pub struct Channel;

impl SimChannel for Channel {
    const ID: u8 = SYSTEM;
    const CAPS: &'static [&'static str] = &["stats"];

    fn request(_ctx: &mut Ctx<'_>, _req: &IncomingRequest) -> Reply {
        Err(DevErr::new(ErrorCode::UnknownMethod, "unknown method"))
    }

    fn event(sim: &Sim, f: &Frame) {
        if f.method != method::STATS {
            return;
        }
        let decoded = Stats::decode(&f.payload);
        sim.update(|s| {
            s.stats_total += 1;
            match decoded {
                Ok(stats) => {
                    if s.stats.len() >= MAX_STATS_RECORDS {
                        s.stats.remove(0);
                    }
                    s.stats.push(StatsRecord {
                        at: Instant::now(),
                        seq: f.seq,
                        stats,
                    });
                }
                Err(_) => s.bad_stats += 1,
            }
        });
    }
}
