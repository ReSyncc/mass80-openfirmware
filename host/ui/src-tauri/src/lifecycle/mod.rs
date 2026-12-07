//! The app manages the service (`docs/contracts/lifecycle/`): the [`Supervisor`] starts, watches,
//! restarts and stops the m80d the app carries, turns Start at login on at the first run, and says in
//! plain words why the service is not running.
//!
//! | module | what |
//! |---|---|
//! | [`supervisor`] | the Supervisor: the nine states, the monitor, the app commands, `m80:service` |
//! | [`machine`] | the events, the allowed moves, the crash-loop count, the actions per state |
//! | [`reason`] | why the service is not running (the rule and the texts) |
//! | [`types`] | the app commands' wire types and the m80d control subcommands' JSON |
//! | [`env`] | [`AppEnv`], the app's m80d, [`Timing`] |
//! | [`runner`] | the seams: [`ProcessRunner`] (the app's m80d, revealing files), [`Dialer`] (IPC) |
//! | [`state_file`] | the app's `lifecycle.json` |
//! | [`details`] | the "Copy details" text |
//! | [`handshake`] | `status` on a fresh connection |

pub mod details;
pub mod env;
pub mod handshake;
pub mod machine;
pub mod reason;
pub mod runner;
pub mod state_file;
pub mod supervisor;
pub mod types;

pub use env::{AppEnv, Platform, Timing};
pub use runner::{Dialer, ExitInfo, LocalDialer, ProcessRunner, RealRunner, RunOutput, Spawned};
pub use supervisor::{RevealWhat, Supervisor, Transition, EV_SERVICE};
pub use types::{LogTail, LoginItem, ServiceLifecycle, State};
