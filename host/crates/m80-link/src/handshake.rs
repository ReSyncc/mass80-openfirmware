//! HELLO exchange and frame-size negotiation.

use m80_proto::chan::control::{Hello, HelloRsp, HOST_ID_LEN};
use m80_proto::msg::{Bytes, Message};
use m80_proto::{MAX_FRAME, MIN_FRAME, MIN_NEGOTIATED_FRAME, VERSION};

use crate::session::SessionHandle;
use crate::LinkError;

/// What the host announces in HELLO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelloConfig {
    /// Host software name (`"m80d"`).
    pub host: String,
    /// Host software version.
    pub host_ver: String,
    /// Largest decoded frame the host accepts.
    pub max_frame: u32,
    /// Stable per-install id sent as `host_id` (session identity); `None` omits it.
    pub host_id: Option<[u8; HOST_ID_LEN]>,
    /// Computer name sent as `host_name` (truncated so HELLO fits in 256 bytes); `None` omits it.
    pub host_name: Option<String>,
}

impl Default for HelloConfig {
    fn default() -> Self {
        HelloConfig {
            host: "m80d".into(),
            host_ver: env!("CARGO_PKG_VERSION").into(),
            max_frame: MAX_FRAME as u32,
            host_id: None,
            host_name: None,
        }
    }
}

impl HelloConfig {
    /// The HELLO request. `host_name` is shortened (at a character boundary) if the request would
    /// not fit in the 256-byte minimum frame.
    pub fn hello(&self) -> Hello {
        let mut h = Hello {
            proto: VERSION as u32,
            host: self.host.clone(),
            host_ver: self.host_ver.clone(),
            max_frame: self.max_frame,
            host_id: self.host_id.map(|id| Bytes(id.to_vec())),
            host_name: self.host_name.clone().filter(|n| !n.is_empty()),
            profile_rev: None,
        };
        while h.encode().len() + MIN_FRAME > MIN_NEGOTIATED_FRAME {
            match h.host_name.as_mut() {
                Some(n) if !n.is_empty() => {
                    n.pop();
                }
                _ => break,
            }
        }
        h
    }
}

/// Result of a successful handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Negotiated {
    /// The device's HELLO response.
    pub device: HelloRsp,
    /// `min(host max_frame, device max_frame)`; applied to the session's outgoing limit.
    pub max_frame: usize,
}

/// Sends HELLO and applies the negotiated frame limit to `session`.
///
/// Fails with [`LinkError::Incompatible`] if the device speaks another protocol major version or
/// offers a frame limit below 256 (v1 clarifications: `max_frame = min(host, device)`, never below
/// 256). A malformed `device_id` length is logged but tolerated (it is informational for the host).
pub async fn handshake(
    session: &SessionHandle,
    cfg: &HelloConfig,
) -> Result<Negotiated, LinkError> {
    let rsp = session.call(&cfg.hello()).await?;
    if rsp.proto != VERSION as u32 {
        return Err(LinkError::Incompatible(format!(
            "device speaks protocol {} (host supports {VERSION})",
            rsp.proto
        )));
    }
    if let Err(e) = rsp.validate() {
        tracing::warn!(error = %e, "device HELLO response violates the spec; continuing");
    }
    let max_frame = (cfg.max_frame as usize).min(rsp.max_frame as usize);
    if max_frame < MIN_NEGOTIATED_FRAME {
        return Err(LinkError::Incompatible(format!(
            "device max_frame {} is below the minimum of {MIN_NEGOTIATED_FRAME}",
            rsp.max_frame
        )));
    }
    session.set_max_frame_tx(max_frame);
    Ok(Negotiated {
        device: rsp,
        max_frame,
    })
}
