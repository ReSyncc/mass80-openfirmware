//! `@name@.*` (`host/docs/ipc/@name@.md`).

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// Current @name@ state.
    pub const @NAME@_GET: &str = "@name@.get";
}

/// Notification method names.
pub mod notify {}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &[];

/// Result of `@name@.get`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct @Name@State {}
