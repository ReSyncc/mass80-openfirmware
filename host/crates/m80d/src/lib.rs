//! `m80d` — the always-running background service for the MASS80 screen module.
//!
//! ```text
//!                 ┌──────────────────────────── m80d ─────────────────────────────┐
//!  Tauri UI ──┐   │ ipc (JSON-RPC)  ──▶  ServiceHandle ──▶ files / plugins / time │
//!  m80ctl  ───┼──▶│      ▲                    │                                   │
//!             │   │      └── notifications ◀── controller ◀── stats::StatsSource  │
//!             │   │                             │  ▲                               │
//!             │   │                       m80_link::Link (reconnect, HELLO,      │
//!             │   │                       keepalive, restart detection)          │
//!             │   └──────────────────────────────┬────────────────────────────────┘
//!                                                │ COBS frames
//!                            USB CDC-ACM serial ─┴─ TCP (emulator / m80-sim)
//! ```
//!
//! Module map: [`config`], [`service`] (core + controller), [`feature`] (the seam every feature
//! plugs into), [`features`] (one directory per feature: `stats`, `time`, `plugins`, `devices`,
//! `settings`, `files`, `log`; registry in `features/mod.rs`), [`ipc`] (server), [`instance`]
//! (single-instance lock), [`install`] (login-item helpers), [`convert`] (protocol ⇄ IPC types),
//! [`error`].
//!
//! Adding a feature (`docs/EXTENDING.md`): create `features/<name>/mod.rs` implementing
//! [`feature::Feature`] and add one line to the registry in `features/mod.rs`; nothing in the
//! link, controller or IPC server changes. Keyboard management (channel 4, VIA raw HID to the
//! separate keyboard controller) would be such a feature owning its own transport (HID, not this
//! link) and a `keyboard.*` IPC namespace; if the screen module ever proxies keyboard traffic it can
//! use [`m80_link::LinkHandle::request_raw`] on `m80_proto::chan::KEYBOARD`.

// Dependencies pre-committed for features whose code is not here yet:
// m80-image (the imaging, media and deck features) and m80-np-helper (media). Named so cargo's
// `unused_dependencies` lint (Rust 1.100) does not report them meanwhile; redundant once that code uses them.
use m80_image as _;
use m80_np_helper as _;

pub mod config;
pub mod convert;
pub mod error;
pub mod feature;
pub mod features;
pub mod install;
pub mod instance;
pub mod ipc;
pub mod service;

/// System statistics sources (moved to [`features::stats::source`]; kept at this path).
pub use features::stats::source as stats;

pub use config::Config;
pub use error::ServiceError;
pub use feature::{Extensions, Feature, WithoutFeatures};
pub use service::{
    DeviceLister, SerialLister, Service, ServiceHandle, ServiceOptions, StaticLister,
};
