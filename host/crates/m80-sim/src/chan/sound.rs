//! Channel 9 — sound: the simulated device side (`docs/contracts/sound/channel.md`). State lives in
//! `SimState::ext::<SoundState>()`.
//!
//! The simulator is the test's keyboard: it advertises `sound`, checks every STATE with the device
//! rules (a missing or ill-typed key is ERR 2 naming it, and the previous state stays; `vol` above
//! 100 is 100, a long `name` is cut at 64 bytes), records every STATE it accepted (with the HELLO it
//! arrived after) and keeps the current one, which a HELLO or a boot discards. A test sends the
//! sound panel's three requests with [`set_volume`], [`set_mute`] and [`set_mic_mute`] (the answer
//! returned and recorded), or any payload with [`request_raw`].

use m80_link::{IncomingRequest, LinkError};
use m80_proto::chan::sound::{self as chan, method, Answer, SetMicMute, SetMute, SetVolume, State};
use m80_proto::msg::{Ack, ErrorCode, Message, PayloadError};
use m80_proto::Frame;
use tokio::time::Instant;

use super::{Ctx, SimChannel};
use crate::sd::{DevErr, Reply};
use crate::{Sim, SimState};

/// One STATE the device accepted (as it applied it: [`State::normalized`]).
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

/// Which of the panel's controls a request was for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// SET_VOLUME.
    Volume(u32),
    /// SET_MUTE (the output).
    Mute(bool),
    /// SET_MIC_MUTE.
    MicMute(bool),
}

/// One request the keyboard sent and its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// What was asked.
    pub control: Control,
    /// When it was sent (Tokio clock).
    pub at: Instant,
    /// The answer (`Err`: an ERR or no answer, as text).
    pub answer: Result<Answer, String>,
}

/// Simulated sound state.
#[derive(Debug, Default)]
pub struct SoundState {
    /// Every STATE accepted, in arrival order.
    pub states: Vec<Received>,
    /// The keys of STATEs refused with ERR 2.
    pub refused: Vec<String>,
    /// The state the keyboard shows (None: discarded by a HELLO or a boot, or never set).
    pub current: Option<State>,
    /// Every request sent and its answer.
    pub asked: Vec<Asked>,
}

/// The key an ERR 2 names for a payload error.
fn key_of(e: &PayloadError) -> &'static str {
    match e {
        PayloadError::Missing(k)
        | PayloadError::Type { key: k, .. }
        | PayloadError::Invalid { key: k, .. } => k,
        PayloadError::Cbor(_) | PayloadError::NotAMap => "on",
    }
}

fn state(sim: &Sim, req: &IncomingRequest) -> Reply {
    let st = match State::decode(&req.payload) {
        Ok(s) => s.normalized(),
        Err(e) => {
            let k = key_of(&e);
            sim.update(|s| s.ext::<SoundState>().refused.push(k.into()));
            return Err(DevErr::new(ErrorCode::BadPayload, k));
        }
    };
    let seq = req.seq;
    sim.update(|s| {
        let hello = s.hellos.len();
        let host_id = s.hellos.last().and_then(|h| h.host_id.clone()).map(|b| b.0);
        let m = s.ext::<SoundState>();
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
        s.ext_ref::<SoundState>()
            .map(|m| m.states.clone())
            .unwrap_or_default()
    })
}

/// The state the keyboard shows now (None: none, or discarded).
pub fn current(sim: &Sim) -> Option<State> {
    sim.with(|s| s.ext_ref::<SoundState>().and_then(|m| m.current.clone()))
}

/// Requests sent so far.
pub fn asked(sim: &Sim) -> Vec<Asked> {
    sim.with(|s| {
        s.ext_ref::<SoundState>()
            .map(|m| m.asked.clone())
            .unwrap_or_default()
    })
}

async fn ask<R>(sim: &Sim, control: Control, req: R) -> Result<Answer, LinkError>
where
    R: m80_proto::msg::Request<Response = Answer>,
{
    let s = sim.session().ok_or(LinkError::NotLinked)?;
    let at = Instant::now();
    let r = s.call(&req).await;
    sim.note_answer(&r);
    let answer = match &r {
        Ok(a) => Ok(a.clone()),
        Err(e) => Err(e.to_string()),
    };
    sim.update(|st| {
        st.ext::<SoundState>().asked.push(Asked {
            control,
            at,
            answer,
        })
    });
    r
}

/// The slider: one SET_VOLUME, answered by the host (recorded in [`SoundState::asked`]).
pub async fn set_volume(sim: &Sim, vol: u32) -> Result<Answer, LinkError> {
    ask(sim, Control::Volume(vol), SetVolume { vol }).await
}

/// The output's mute button: one SET_MUTE.
pub async fn set_mute(sim: &Sim, muted: bool) -> Result<Answer, LinkError> {
    ask(sim, Control::Mute(muted), SetMute { muted }).await
}

/// The microphone's pill: one SET_MIC_MUTE.
pub async fn set_mic_mute(sim: &Sim, muted: bool) -> Result<Answer, LinkError> {
    ask(sim, Control::MicMute(muted), SetMicMute { muted }).await
}

/// A request of `method` with any payload (a malformed one, for tests of the host's rules): the
/// host's RSP, or its ERR as [`LinkError::Remote`].
pub async fn request_raw(sim: &Sim, method: u16, payload: Vec<u8>) -> Result<Frame, LinkError> {
    sim.request_raw(chan::ID, method, payload).await
}

/// The sound channel.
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
        s.ext::<SoundState>().current = None;
    }

    fn on_boot(s: &mut SimState) {
        s.ext::<SoundState>().current = None;
    }
}
