//! Channel 8 — media: the simulated device side (`docs/contracts/media/channel.md`). State lives in
//! `SimState::ext::<MediaState>()`.
//!
//! The simulator is the test's keyboard: it advertises `media`, checks every STATE with the device
//! rules (a missing or ill-typed key is ERR 2 naming it, and the previous state stays), records every
//! STATE it accepted (with the HELLO it arrived after) and keeps the current one, which a HELLO or a
//! boot discards. A test presses the widget's buttons with [`press`] (one COMMAND per press, the
//! answer returned and recorded) or sends any COMMAND payload with [`press_raw`].

use m80_link::{IncomingRequest, LinkError};
use m80_proto::chan::media::{self as chan, method, Cmd, CommandReq, CommandRsp, State};
use m80_proto::msg::{Ack, ErrorCode, Message, PayloadError};
use m80_proto::Frame;
use tokio::time::Instant;

use super::{Ctx, SimChannel};
use crate::sd::{DevErr, Reply};
use crate::{Sim, SimState};

/// One STATE the device accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    /// The state.
    pub state: State,
    /// Frame `seq`.
    pub seq: u16,
    /// Arrival time (Tokio clock).
    pub at: Instant,
    /// How many HELLOs the device had received when it arrived (its host session).
    pub hello: usize,
    /// The `host_id` of that HELLO.
    pub host_id: Option<Vec<u8>>,
}

/// One press of a widget button and its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Press {
    /// The button.
    pub cmd: Cmd,
    /// The answer (`Err`: an ERR or no answer, as text).
    pub answer: Result<CommandRsp, String>,
}

/// Simulated media state.
#[derive(Debug, Default)]
pub struct MediaState {
    /// Every STATE accepted, in arrival order.
    pub states: Vec<Received>,
    /// The keys of STATEs refused with ERR 2.
    pub refused: Vec<String>,
    /// The state the widget shows (None: discarded by a HELLO or a boot, or never set).
    pub current: Option<State>,
    /// Every press and its answer.
    pub presses: Vec<Press>,
}

/// The key an ERR 2 names for a payload error.
fn key_of(e: &PayloadError) -> &'static str {
    match e {
        PayloadError::Missing(k)
        | PayloadError::Type { key: k, .. }
        | PayloadError::Invalid { key: k, .. } => k,
        PayloadError::Cbor(_) | PayloadError::NotAMap => "form",
    }
}

fn state(sim: &Sim, req: &IncomingRequest) -> Reply {
    let st = match State::decode(&req.payload) {
        Ok(s) => s,
        Err(e) => {
            let k = key_of(&e);
            sim.update(|s| s.ext::<MediaState>().refused.push(k.into()));
            return Err(DevErr::new(ErrorCode::BadPayload, k));
        }
    };
    if let Err(k) = st.check() {
        sim.update(|s| s.ext::<MediaState>().refused.push(k.into()));
        return Err(DevErr::new(ErrorCode::BadPayload, k));
    }
    let seq = req.seq;
    sim.update(|s| {
        let hello = s.hellos.len();
        let host_id = s.hellos.last().and_then(|h| h.host_id.clone()).map(|b| b.0);
        let m = s.ext::<MediaState>();
        m.current = Some(st.clone());
        m.states.push(Received {
            state: st,
            seq,
            at: Instant::now(),
            hello,
            host_id,
        });
    });
    Ok(Ack {}.encode())
}

/// Every STATE accepted so far.
pub fn states(sim: &Sim) -> Vec<Received> {
    sim.with(|s| {
        s.ext_ref::<MediaState>()
            .map(|m| m.states.clone())
            .unwrap_or_default()
    })
}

/// The state the widget shows now (None: none, or discarded).
pub fn current(sim: &Sim) -> Option<State> {
    sim.with(|s| s.ext_ref::<MediaState>().and_then(|m| m.current.clone()))
}

/// Presses so far.
pub fn presses(sim: &Sim) -> Vec<Press> {
    sim.with(|s| {
        s.ext_ref::<MediaState>()
            .map(|m| m.presses.clone())
            .unwrap_or_default()
    })
}

/// A press of `cmd` on the widget: one COMMAND, answered by the host (recorded in
/// [`MediaState::presses`]).
pub async fn press(sim: &Sim, cmd: Cmd) -> Result<CommandRsp, LinkError> {
    let s = sim.session().ok_or(LinkError::NotLinked)?;
    let r = s.call(&CommandReq { cmd }).await;
    sim.note_answer(&r);
    let answer = match &r {
        Ok(rsp) => Ok(rsp.clone()),
        Err(e) => Err(e.to_string()),
    };
    sim.update(|st| st.ext::<MediaState>().presses.push(Press { cmd, answer }));
    r
}

/// A COMMAND with any payload (a malformed one, for tests of the host's rules): the host's RSP,
/// or its ERR as [`LinkError::Remote`].
pub async fn press_raw(sim: &Sim, payload: Vec<u8>) -> Result<Frame, LinkError> {
    sim.request_raw(chan::ID, method::COMMAND, payload).await
}

/// The media channel.
#[derive(Debug)]
pub struct Channel;

impl SimChannel for Channel {
    const ID: u8 = chan::ID;
    const CAPS: &'static [&'static str] = &[chan::CAP];

    fn request(ctx: &mut Ctx<'_>, req: &IncomingRequest) -> Reply {
        match req.method {
            method::STATE => state(ctx.sim, req),
            _ => Err(DevErr::new(ErrorCode::UnknownMethod, "unknown method")),
        }
    }

    /// A HELLO (a new session, another computer) discards the state.
    fn on_hello(s: &mut SimState) {
        s.ext::<MediaState>().current = None;
    }

    fn on_boot(s: &mut SimState) {
        s.ext::<MediaState>().current = None;
    }
}
