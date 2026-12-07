//! Channel @chan@ — @name@: the simulated device side (`docs/contracts/@name@/channel.md`).
//! Feature state lives in `SimState::ext::<@Name@State>()`.

use m80_link::IncomingRequest;
use m80_proto::msg::ErrorCode;

use super::{Ctx, SimChannel};
use crate::sd::{DevErr, Reply};

/// Simulated @name@ state (per boot: reset it in `on_boot` if needed).
#[derive(Debug, Default)]
pub struct @Name@State {}

/// The @name@ channel.
#[derive(Debug)]
pub struct Channel;

impl SimChannel for Channel {
    const ID: u8 = m80_proto::chan::@name@::ID;
    // HELLO capability, once implemented: const CAPS: &'static [&'static str] = &["@name@"];

    fn request(_ctx: &mut Ctx<'_>, _req: &IncomingRequest) -> Reply {
        Err(DevErr::new(ErrorCode::UnknownMethod, "unknown method"))
    }
}
