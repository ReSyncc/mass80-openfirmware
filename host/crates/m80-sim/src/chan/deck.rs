//! Channel 5 — deck: the simulated device side (`docs/contracts/deck/channel.md`). State lives in
//! `SimState::ext::<DeckState>()`.
//!
//! The simulator is the test's keyboard: it advertises `deck`, records every STATE_SET, PAGE and ACK
//! the host sends (with the profile activation each arrived in), answers every host REQ with ERR 1
//! "unknown method" (the retired LAYOUT_SET included), and lets a test press buttons of the active
//! layout ([`press`], [`long_press`], [`input`]): the layout is the active profile's `deck.cbor` on
//! the simulated card ([`layout`], read through `chan::profile::cached`). Press ids count from 1 at
//! every boot, as the firmware's.

use m80_link::{IncomingRequest, LinkError};
use m80_proto::chan::deck::{self as chan, method, Ack, Input, InputEvent, Page, StateSet};
use m80_proto::chan::profile::section_file;
use m80_proto::msg::{ErrorCode, Message};
use m80_proto::{Frame, Value};

use super::profile::{self as simprofile, ProfileState};
use super::{Ctx, SimChannel};
use crate::sd::{DevErr, Reply};
use crate::{Sim, SimState};

/// One message received from the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received<T> {
    /// The message.
    pub msg: T,
    /// Frame `seq` (the host's free-running EVT counter).
    pub seq: u16,
    /// `ProfileState::activations` when it arrived (live state is cleared at every activation).
    pub activation: u64,
    /// How many ACTIVE EVTs the simulator had sent when it arrived (`ProfileState::sent`).
    pub actives_sent: usize,
}

/// Simulated deck state.
#[derive(Debug, Default)]
pub struct DeckState {
    /// The last press id of this boot (the next press is this + 1).
    pub press: u64,
    /// Every STATE_SET received.
    pub state_sets: Vec<Received<StateSet>>,
    /// Every host PAGE received.
    pub pages: Vec<Received<Page>>,
    /// Every ACK received.
    pub acks: Vec<Received<Ack>>,
    /// Host EVTs that broke the channel's rules (dropped).
    pub dropped: u64,
    /// Every INPUT the simulator sent.
    pub inputs: Vec<Input>,
}

fn record(sim: &Sim, f: &Frame) {
    let (activation, actives_sent) = sim.with(|s| {
        s.ext_ref::<ProfileState>()
            .map_or((0, 0), |p| (p.activations, p.sent.len()))
    });
    let seq = f.seq;
    let p = &f.payload;
    sim.update(|s| {
        let d = s.ext::<DeckState>();
        let ok = match f.method {
            method::STATE_SET => StateSet::decode(p)
                .ok()
                .filter(|m| chan::valid_id(&m.button))
                .map(|msg| {
                    d.state_sets.push(Received {
                        msg,
                        seq,
                        activation,
                        actives_sent,
                    })
                })
                .is_some(),
            method::PAGE => Page::decode(p)
                .ok()
                .filter(Page::valid)
                .map(|msg| {
                    d.pages.push(Received {
                        msg,
                        seq,
                        activation,
                        actives_sent,
                    })
                })
                .is_some(),
            method::ACK => Ack::decode(p)
                .ok()
                .filter(|m| chan::valid_id(&m.button))
                .map(|msg| {
                    d.acks.push(Received {
                        msg,
                        seq,
                        activation,
                        actives_sent,
                    })
                })
                .is_some(),
            _ => false,
        };
        if !ok {
            d.dropped += 1;
        }
    });
}

/// The active profile's `deck.cbor` on the card, if any.
pub fn layout(sim: &Sim) -> Option<Vec<u8>> {
    let host = simprofile::active(sim).host_id?;
    let c = simprofile::cached(sim.root(), &host)?;
    let file = section_file("deck");
    c.manifest.files.0.get(&file)?;
    std::fs::read(simprofile::profile_dir(sim.root(), &host).join(file)).ok()
}

/// The active layout decoded (`None` without one).
pub fn layout_value(sim: &Sim) -> Option<Value> {
    Value::decode(&layout(sim)?).ok()
}

/// The page of the active layout that has `button`.
pub fn page_of(sim: &Sim, button: &str) -> Option<String> {
    let v = layout_value(sim)?;
    v.get("pages")?.as_array()?.iter().find_map(|p| {
        let has = p
            .get("buttons")?
            .as_array()?
            .iter()
            .any(|b| b.get("id").and_then(Value::as_text) == Some(button));
        has.then(|| p.get("id")?.as_text().map(str::to_owned))?
    })
}

/// Sends one INPUT to the host.
pub async fn input(sim: &Sim, i: Input) -> Result<(), LinkError> {
    let s = sim.session().ok_or(LinkError::NotLinked)?;
    sim.update(|st| st.ext::<DeckState>().inputs.push(i.clone()));
    s.notify(chan::ID, method::INPUT, i.encode()).await
}

/// Sends a channel 5 EVT with any payload (a malformed message, for tests of the host's rules).
pub async fn raw(sim: &Sim, method: u16, payload: Vec<u8>) -> Result<(), LinkError> {
    let s = sim.session().ok_or(LinkError::NotLinked)?;
    s.notify(chan::ID, method, payload).await
}

/// A new press id (from 1 at boot).
pub fn next_press(sim: &Sim) -> u64 {
    sim.update(|s| {
        let d = s.ext::<DeckState>();
        d.press += 1;
        d.press
    })
}

fn ms(sim: &Sim) -> u64 {
    sim.with(SimState::uptime_ms)
}

async fn events(sim: &Sim, button: &str, evs: &[InputEvent]) -> Result<u64, LinkError> {
    let page = page_of(sim, button).unwrap_or_else(|| "main".into());
    let press = next_press(sim);
    for &ev in evs {
        input(
            sim,
            Input {
                page: page.clone(),
                button: button.into(),
                ev,
                t_ms: ms(sim),
                press,
            },
        )
        .await?;
    }
    Ok(press)
}

/// A tap on `button` (`down`, `up`) on the page of the active layout that has it; returns the press id.
pub async fn press(sim: &Sim, button: &str) -> Result<u64, LinkError> {
    events(sim, button, &[InputEvent::Down, InputEvent::Up]).await
}

/// A long press (`down`, `long`, `up`).
pub async fn long_press(sim: &Sim, button: &str) -> Result<u64, LinkError> {
    events(
        sim,
        button,
        &[InputEvent::Down, InputEvent::Long, InputEvent::Up],
    )
    .await
}

/// A press that is cancelled (`down`, `cancel`).
pub async fn cancelled_press(sim: &Sim, button: &str) -> Result<u64, LinkError> {
    events(sim, button, &[InputEvent::Down, InputEvent::Cancel]).await
}

/// Sends PAGE (the keyboard shows `page`).
pub async fn page(sim: &Sim, page: &str) -> Result<(), LinkError> {
    let s = sim.session().ok_or(LinkError::NotLinked)?;
    s.notify(chan::ID, method::PAGE, Page { page: page.into() }.encode())
        .await
}

/// The ACKs received so far.
pub fn acks(sim: &Sim) -> Vec<Ack> {
    sim.with(|s| {
        s.ext_ref::<DeckState>()
            .map(|d| d.acks.iter().map(|r| r.msg.clone()).collect())
            .unwrap_or_default()
    })
}

/// The ACKs of press `press` so far.
pub fn acks_of(sim: &Sim, press: u64) -> Vec<Ack> {
    acks(sim).into_iter().filter(|a| a.press == press).collect()
}

/// The STATE_SETs received so far.
pub fn state_sets(sim: &Sim) -> Vec<Received<StateSet>> {
    sim.with(|s| {
        s.ext_ref::<DeckState>()
            .map(|d| d.state_sets.clone())
            .unwrap_or_default()
    })
}

/// The host PAGEs received so far.
pub fn host_pages(sim: &Sim) -> Vec<String> {
    sim.with(|s| {
        s.ext_ref::<DeckState>()
            .map(|d| d.pages.iter().map(|r| r.msg.page.clone()).collect())
            .unwrap_or_default()
    })
}

/// Every channel 5 message from the host so far, in arrival order: (seq, method).
pub fn received(sim: &Sim) -> Vec<(u16, u16)> {
    sim.with(|s| {
        let Some(d) = s.ext_ref::<DeckState>() else {
            return Vec::new();
        };
        let mut v: Vec<(u16, u16)> = d
            .state_sets
            .iter()
            .map(|r| (r.seq, method::STATE_SET))
            .chain(d.pages.iter().map(|r| (r.seq, method::PAGE)))
            .chain(d.acks.iter().map(|r| (r.seq, method::ACK)))
            .collect();
        v.sort_unstable();
        v
    })
}

/// The deck channel.
#[derive(Debug)]
pub struct Channel;

impl SimChannel for Channel {
    const ID: u8 = chan::ID;
    const CAPS: &'static [&'static str] = &[chan::CAP];

    fn request(_ctx: &mut Ctx<'_>, _req: &IncomingRequest) -> Reply {
        // every message of channel 5 is an EVT; a host REQ (the retired LAYOUT_SET included) is unknown
        Err(DevErr::new(ErrorCode::UnknownMethod, "unknown method"))
    }

    fn event(sim: &Sim, f: &Frame) {
        record(sim, f);
    }

    fn on_boot(s: &mut SimState) {
        s.ext::<DeckState>().press = 0;
    }
}
