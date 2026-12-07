//! Channel @chan@ — @name@ (`docs/contracts/@name@/channel.md`): method ids and typed payloads.

/// Channel id.
pub const ID: u8 = @chan@;

/// Method ids on the @name@ channel.
pub mod method {}

// Typed payloads: `crate::msg::cbor_map! { pub struct X { pub key: u32 } }` and
// `crate::msg::request!(X, ID, method::X, XRsp);`, see chan/control.rs.
