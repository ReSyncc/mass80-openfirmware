//! Test-only package: the end-to-end regression suite lives in `host/tests/`.
//!
//! It starts the `m80d` service core in-process against the `m80-sim` device simulator (over an
//! in-memory duplex transport or TCP) and exercises the full stack: handshake, time sync, stats
//! cadence, reconnects, fault tolerance, file push, plugin management and the IPC API.
