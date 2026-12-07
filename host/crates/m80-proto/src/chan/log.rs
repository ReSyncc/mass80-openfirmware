//! Channel 255 — device log lines, sent as EVT with method 1.

use alloc::string::String;

use crate::msg::cbor_map;

/// Channel id.
pub const ID: u8 = crate::chan::LOG;

/// Method ids on the log channel.
pub mod method {
    /// A log line ([`super::LogLine`]).
    pub const LINE: u16 = 1;
}

cbor_map! {
    /// Log line payload.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct LogLine {
        /// Level (ESP-IDF convention: 1 error, 2 warn, 3 info, 4 debug, 5 verbose).
        pub lvl: u32,
        /// Component tag.
        pub tag: String,
        /// Message text.
        pub msg: String,
    }
}
