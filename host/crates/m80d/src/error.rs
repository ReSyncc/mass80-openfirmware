//! Service-level errors and their JSON-RPC mapping.

use m80_ipc::rpc::{code, ErrorObject};
use m80_link::LinkError;
use m80_proto::msg::ErrorCode;
use serde_json::json;

/// Errors returned by service operations (and mapped 1:1 onto IPC error codes).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServiceError {
    /// No device linked.
    #[error("no device is linked")]
    NotLinked,
    /// The device replied with ERR.
    #[error("device error: {msg} ({code})")]
    Device {
        /// Device error code.
        code: ErrorCode,
        /// Device message.
        msg: String,
    },
    /// No reply after retries.
    #[error("device did not respond ({0})")]
    Timeout(String),
    /// The device lacks a capability.
    #[error("device does not support {0}")]
    Unsupported(String),
    /// Local I/O.
    #[error("{0}")]
    Io(String),
    /// Invalid plugin package.
    #[error("invalid plugin package: {0}")]
    InvalidPackage(String),
    /// Link dropped mid-operation.
    #[error("link lost during the operation: {0}")]
    LinkLost(String),
    /// Bad parameters.
    #[error("{0}")]
    InvalidParams(String),
    /// Anything else.
    #[error("internal error: {0}")]
    Internal(String),
}

impl From<LinkError> for ServiceError {
    fn from(e: LinkError) -> Self {
        match e {
            LinkError::NotLinked => ServiceError::NotLinked,
            LinkError::Remote { code, msg } => ServiceError::Device { code, msg },
            LinkError::Timeout { .. } => ServiceError::Timeout(e.to_string()),
            LinkError::Closed | LinkError::Io(_) => ServiceError::LinkLost(e.to_string()),
            LinkError::Frame(f) => ServiceError::InvalidParams(f.to_string()),
            LinkError::Payload(p) => {
                ServiceError::Internal(format!("device sent a bad payload: {p}"))
            }
            LinkError::Incompatible(m) => ServiceError::Unsupported(m),
        }
    }
}

impl ServiceError {
    /// JSON-RPC error object for this error.
    pub fn to_rpc(&self) -> ErrorObject {
        let msg = self.to_string();
        match self {
            ServiceError::NotLinked => ErrorObject::new(code::NOT_LINKED, msg),
            ServiceError::Device { code: c, msg: m } => ErrorObject::new(code::DEVICE_ERROR, msg)
                .with_data(json!({
                    "device_code": c.code(),
                    "device_error": c.name(),
                    "device_msg": m,
                })),
            ServiceError::Timeout(_) => ErrorObject::new(code::TIMEOUT, msg),
            ServiceError::Unsupported(_) => ErrorObject::new(code::UNSUPPORTED, msg),
            ServiceError::Io(_) => ErrorObject::new(code::IO_ERROR, msg),
            ServiceError::InvalidPackage(_) => ErrorObject::new(code::INVALID_PACKAGE, msg),
            ServiceError::LinkLost(_) => ErrorObject::new(code::LINK_LOST, msg),
            ServiceError::InvalidParams(_) => ErrorObject::new(code::INVALID_PARAMS, msg),
            ServiceError::Internal(_) => ErrorObject::new(code::INTERNAL_ERROR, msg),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_errors_map_to_rpc_codes() {
        let cases = [
            (LinkError::NotLinked, code::NOT_LINKED),
            (
                LinkError::Remote {
                    code: ErrorCode::NotFound,
                    msg: "x".into(),
                },
                code::DEVICE_ERROR,
            ),
            (LinkError::Timeout { attempts: 3 }, code::TIMEOUT),
            (LinkError::Closed, code::LINK_LOST),
            (LinkError::Io("eof".into()), code::LINK_LOST),
        ];
        for (le, c) in cases {
            assert_eq!(ServiceError::from(le).to_rpc().code, c);
        }
        let e = ServiceError::from(LinkError::Remote {
            code: ErrorCode::BadPayload,
            msg: "sha256 mismatch".into(),
        })
        .to_rpc();
        let d = e.data.unwrap();
        assert_eq!(d["device_code"], 2);
        assert_eq!(d["device_msg"], "sha256 mismatch");
    }
}
