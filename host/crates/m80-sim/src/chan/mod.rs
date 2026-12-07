//! Device behaviour, one module per channel (`chan/<name>.rs`).
//!
//! Each module has a unit struct `Channel` implementing [`SimChannel`]: the channel id, the
//! capabilities it adds to HELLO by default, its request handler and optional hooks (host EVTs,
//! HELLO, boot, initial state, settings validation). A channel added by a feature keeps its own
//! state in [`SimState::ext`] and needs one registry line below — nothing else in the simulator.

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use m80_link::{IncomingRequest, SessionHandle};
use m80_proto::msg::{ErrorCode, Message};
use m80_proto::{Frame, Value};

use crate::sd::{DevErr, Reply};
use crate::{Sim, SimState};

type AfterFut = Pin<Box<dyn Future<Output = ()> + Send>>;

/// What a channel module sees while answering one request.
pub struct Ctx<'a> {
    /// The simulator.
    pub sim: &'a Sim,
    /// The session the request arrived on.
    pub session: &'a SessionHandle,
    after: Vec<AfterFut>,
}

impl fmt::Debug for Ctx<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ctx")
            .field("after", &self.after.len())
            .finish()
    }
}

impl<'a> Ctx<'a> {
    pub(crate) fn new(sim: &'a Sim, session: &'a SessionHandle) -> Self {
        Ctx {
            sim,
            session,
            after: Vec::new(),
        }
    }

    /// Runs `f` (spawned) once the reply to the current request has been sent, e.g. a request
    /// or EVT the device sends in response.
    pub fn after(&mut self, f: impl Future<Output = ()> + Send + 'static) {
        self.after.push(Box::pin(f));
    }

    pub(crate) fn take_after(&mut self) -> Vec<AfterFut> {
        std::mem::take(&mut self.after)
    }
}

/// Decodes a request payload; a decoding failure is ERR 2 (bad payload).
pub fn dec<M: Message>(req: &IncomingRequest) -> Result<M, DevErr> {
    req.decode::<M>()
        .map_err(|e| DevErr::new(ErrorCode::BadPayload, e.to_string()))
}

/// The simulated device side of one channel.
pub trait SimChannel {
    /// Channel id.
    const ID: u8;
    /// Capabilities this channel adds to the default HELLO `caps` ([`default_caps`]).
    const CAPS: &'static [&'static str] = &[];
    /// Answers a host REQ on this channel (unknown methods: ERR 1 "unknown method").
    fn request(ctx: &mut Ctx<'_>, req: &IncomingRequest) -> Reply;
    /// A host EVT on this channel.
    fn event(_sim: &Sim, _f: &Frame) {}
    /// Initial state when the simulator is created (default settings, `SimState::ext`).
    fn init(_s: &mut SimState) {}
    /// Every HELLO (a new host session), after control has recorded it.
    fn on_hello(_s: &mut SimState) {}
    /// Every boot (power cycle or in-place reboot), after the core state was reset.
    fn on_boot(_s: &mut SimState) {}
    /// Validates a control SET for a setting this channel owns; `None` = not ours.
    fn setting(_key: &str, _v: &Value) -> Option<Result<(), DevErr>> {
        None
    }
}

macro_rules! sim_channels {
    ($($m:ident),* $(,)?) => {
        $(pub mod $m;)*

        pub(crate) fn request(ctx: &mut Ctx<'_>, req: &IncomingRequest) -> Option<Reply> {
            $(if req.chan == <$m::Channel as SimChannel>::ID {
                return Some(<$m::Channel as SimChannel>::request(ctx, req));
            })*
            None
        }

        pub(crate) fn event(sim: &Sim, f: &Frame) {
            $(if f.chan == <$m::Channel as SimChannel>::ID {
                <$m::Channel as SimChannel>::event(sim, f);
            })*
        }

        pub(crate) fn init(s: &mut SimState) {
            $(<$m::Channel as SimChannel>::init(s);)*
        }

        pub(crate) fn on_hello(s: &mut SimState) {
            $(<$m::Channel as SimChannel>::on_hello(s);)*
        }

        pub(crate) fn on_boot(s: &mut SimState) {
            $(<$m::Channel as SimChannel>::on_boot(s);)*
        }

        pub(crate) fn setting(key: &str, v: &Value) -> Result<(), DevErr> {
            $(if let Some(r) = <$m::Channel as SimChannel>::setting(key, v) {
                return r;
            })*
            Err(DevErr::new(ErrorCode::NotFound, format!("unknown setting {key:?}")))
        }

        /// HELLO capabilities of every registered channel, in registry order.
        pub fn default_caps() -> Vec<String> {
            let mut v = Vec::new();
            $(v.extend(<$m::Channel as SimChannel>::CAPS.iter().map(|c| c.to_string()));)*
            v
        }
    };
}

// ---------------------------------------------------------------------------------------------
// Registry: one line per channel module. Append only; git merges this list with the `union` driver
// (see .gitattributes). Requests on channels not listed here (and not an open plugin channel) get
// ERR 1 "unknown channel".
sim_channels! {
    control,
    system,
    files,
    plugins,
    power,
    profile,
    deck,
    media,
    sound,
}
