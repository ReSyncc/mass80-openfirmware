//! Channel 2 — files, backed by a host directory ([`crate::sd`]): uploads are staged and verified
//! with SHA-256 before an atomic rename; RENAME (method 9, `docs/contracts/gaps1/README.md` "Row
//! 24") moves a file or directory with the device's checks ([`crate::sd::plan_rename`]).
//!
//! [`set_legacy`] makes the simulator a firmware before RENAME (ERR 1 "unknown method").
//!
//! Test knobs on [`crate::sd::SdCard`]: `absent` (no card: ERR 4 on everything), `list_page`,
//! `chunk_override`, `keep_xfers_on_hello`; fault injection: `Faults::reject_chunk_rate` (ERR 2
//! without `next`, as a pre-v1 device) and `Faults::corrupt_storage` (hash mismatch at WRITE_END).

use m80_link::IncomingRequest;
use m80_proto::chan::files::{
    method as fm, Delete, List, Mkdir, Read, Stat, WriteBegin, WriteChunk, WriteEnd,
};
use m80_proto::chan::FILES;
use m80_proto::msg::ErrorCode;

use super::{dec, Ctx, SimChannel};
use crate::sd::{DevErr, Reply};
use crate::{Sim, SimState};

/// The files channel's own switches (in [`SimState::ext`]).
#[derive(Debug, Default)]
pub struct FilesState {
    /// A firmware before `docs/contracts/gaps1/` "Row 24": RENAME is ERR 1 "unknown method".
    pub legacy: bool,
}

/// Makes the simulator a firmware without RENAME (`true`), or with it again (`false`).
pub fn set_legacy(sim: &Sim, legacy: bool) {
    sim.update(|s| s.ext::<FilesState>().legacy = legacy);
}

/// The files channel.
#[derive(Debug)]
pub struct Channel;

impl SimChannel for Channel {
    const ID: u8 = FILES;
    const CAPS: &'static [&'static str] = &["files"];

    fn on_hello(s: &mut SimState) {
        if !s.sd.keep_xfers_on_hello {
            s.sd.abort_all();
        }
    }

    fn on_boot(s: &mut SimState) {
        s.sd.abort_all();
    }

    fn request(ctx: &mut Ctx<'_>, req: &IncomingRequest) -> Reply {
        let sim = ctx.sim;
        let legacy = sim.with(|s| s.ext_ref::<FilesState>().is_some_and(|f| f.legacy));
        if req.method == fm::RENAME && legacy {
            return Err(DevErr::new(ErrorCode::UnknownMethod, "unknown method"));
        }
        if (fm::STAT..=fm::RENAME).contains(&req.method) && sim.with(|s| s.sd.absent) {
            // files contract: SD absent → ERR 4 on everything
            return Err(DevErr::new(ErrorCode::NotFound, "no SD card"));
        }
        // uploads idle for 60 s are gone before this request is served
        sim.update(|s| s.sd.expire_idle());
        match req.method {
            fm::STAT => sim.with(|s| s.sd.stat(&dec::<Stat>(req)?)),
            fm::LIST => sim.with(|s| s.sd.list(&dec::<List>(req)?)),
            fm::WRITE_BEGIN => {
                let r: WriteBegin = dec(req)?;
                sim.update(|s| {
                    let mf = s.negotiated_max_frame;
                    s.sd.write_begin(&r, mf)
                })
            }
            fm::WRITE_CHUNK => {
                let r: WriteChunk = dec(req)?;
                {
                    let mut f = sim.inner.faults.lock();
                    let rate = f.faults.reject_chunk_rate;
                    if f.rng.chance(rate) {
                        return Err(DevErr::new(
                            ErrorCode::BadPayload,
                            format!("unexpected offset {} (injected)", r.off),
                        ));
                    }
                }
                let corrupt = sim.faults().corrupt_storage;
                sim.update(|s| s.sd.write_chunk(&r, corrupt))
            }
            fm::WRITE_END => {
                let r: WriteEnd = dec(req)?;
                sim.update(|s| s.sd.write_end(&r))
            }
            fm::READ => {
                let r: Read = dec(req)?;
                sim.with(|s| s.sd.read(&r, s.negotiated_max_frame))
            }
            fm::DELETE => sim.update(|s| s.sd.delete(&dec::<Delete>(req)?)),
            fm::MKDIR => sim.with(|s| s.sd.mkdir(&dec::<Mkdir>(req)?)),
            fm::RENAME => sim.with(|s| s.sd.rename(&req.payload)),
            _ => Err(DevErr::new(ErrorCode::UnknownMethod, "unknown method")),
        }
    }
}
