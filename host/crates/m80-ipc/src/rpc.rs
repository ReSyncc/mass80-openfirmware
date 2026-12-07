//! JSON-RPC 2.0 envelopes.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Standard and application error codes.
pub mod code {
    /// Invalid JSON.
    pub const PARSE_ERROR: i64 = -32700;
    /// Not a valid request object.
    pub const INVALID_REQUEST: i64 = -32600;
    /// Unknown method.
    pub const METHOD_NOT_FOUND: i64 = -32601;
    /// Bad parameters.
    pub const INVALID_PARAMS: i64 = -32602;
    /// Unexpected server failure.
    pub const INTERNAL_ERROR: i64 = -32603;

    /// No device is linked.
    pub const NOT_LINKED: i64 = -32000;
    /// The device answered with an ERR frame; `data` has `device_code` and `device_error`.
    pub const DEVICE_ERROR: i64 = -32001;
    /// The device did not answer in time (after retries).
    pub const TIMEOUT: i64 = -32002;
    /// The device does not advertise the capability needed.
    pub const UNSUPPORTED: i64 = -32003;
    /// Local file-system error (reading the file to push, the plugin package, ...).
    pub const IO_ERROR: i64 = -32004;
    /// The plugin package is invalid.
    pub const INVALID_PACKAGE: i64 = -32005;
    /// The link dropped while the operation was in progress.
    pub const LINK_LOST: i64 = -32006;
}

/// JSON-RPC version marker; always serialises as `"2.0"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct V2;

impl Serialize for V2 {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str("2.0")
    }
}

impl<'de> Deserialize<'de> for V2 {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        if s == "2.0" {
            Ok(V2)
        } else {
            Err(serde::de::Error::custom("jsonrpc must be \"2.0\""))
        }
    }
}

/// A request (with `id`) or notification (without).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// Always "2.0".
    pub jsonrpc: V2,
    /// Request id (number or string); absent for notifications.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    /// Method name.
    pub method: String,
    /// Parameters (object).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

/// Error object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[error("{message} ({code})")]
pub struct ErrorObject {
    /// Error code (see [`code`]).
    pub code: i64,
    /// Human-readable message.
    pub message: String,
    /// Optional structured details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl ErrorObject {
    /// Builds an error without data.
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        ErrorObject {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// Adds structured data.
    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }
}

/// A response: exactly one of `result` / `error`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    /// Always "2.0".
    pub jsonrpc: V2,
    /// Id of the request (null if it could not be determined).
    pub id: Value,
    /// Success value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorObject>,
}

impl Response {
    /// Success.
    pub fn ok(id: Value, result: Value) -> Self {
        Response {
            jsonrpc: V2,
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Failure.
    pub fn err(id: Value, error: ErrorObject) -> Self {
        Response {
            jsonrpc: V2,
            id,
            result: None,
            error: Some(error),
        }
    }
}

/// A server→client notification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notification {
    /// Always "2.0".
    pub jsonrpc: V2,
    /// Notification name (see [`crate::api::notify`]).
    pub method: String,
    /// Payload.
    pub params: Value,
}

impl Notification {
    /// Builds a notification from a serialisable payload.
    pub fn new(method: &str, params: impl Serialize) -> Self {
        Notification {
            jsonrpc: V2,
            method: method.into(),
            params: serde_json::to_value(params).unwrap_or(Value::Null),
        }
    }
}

/// Anything the server can send.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum ServerMessage {
    /// A response (has `id`).
    Response(Response),
    /// A notification (has `method`, no `id`).
    Notification(Notification),
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn version_marker() {
        assert_eq!(serde_json::to_value(V2).unwrap(), json!("2.0"));
        assert!(serde_json::from_value::<V2>(json!("1.0")).is_err());
    }

    #[test]
    fn response_shapes() {
        let ok = serde_json::to_value(Response::ok(json!(1), json!({"a": 1}))).unwrap();
        assert_eq!(ok, json!({"jsonrpc": "2.0", "id": 1, "result": {"a": 1}}));
        let err = serde_json::to_value(Response::err(
            json!("x"),
            ErrorObject::new(code::NOT_LINKED, "not linked"),
        ))
        .unwrap();
        assert_eq!(
            err,
            json!({"jsonrpc": "2.0", "id": "x", "error": {"code": -32000, "message": "not linked"}})
        );
    }

    #[test]
    fn server_message_discriminates() {
        let n: ServerMessage =
            serde_json::from_value(json!({"jsonrpc": "2.0", "method": "stats", "params": {}}))
                .unwrap();
        assert!(matches!(n, ServerMessage::Notification(_)));
        let r: ServerMessage =
            serde_json::from_value(json!({"jsonrpc": "2.0", "id": 3, "result": null})).unwrap();
        assert!(matches!(r, ServerMessage::Response(_)));
    }
}
