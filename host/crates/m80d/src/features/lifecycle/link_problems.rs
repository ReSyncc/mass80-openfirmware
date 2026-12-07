//! The link reporter (`docs/contracts/lifecycle/README.md` "The link reporter"), owner
//! lifecycle-problems: watches the link supervisor's `WaitCause` and sets or clears `link.port_busy`,
//! `link.port_denied` and `link.incompatible`.
//!
//! * `PortBusy` / `PortDenied` set `link.port_busy` / `link.port_denied`, naming the keyboard's port: the
//!   configured serial path, else the matching port of `devices.list` (enumerated on the blocking pool,
//!   off the controller task; the callout `cu.*` device first, as the connector picks it);
//! * `Incompatible` sets `link.incompatible` (newer, older, or cannot talk), with the action `open`
//!   `device` when the firmware is newer or for any other reason, and none when it is older (the design
//!   shows no button there until the app can update firmware);
//! * every other cause (no device, timeouts, a lost session) and a linked session clear all three.
//!
//! While the link retries the same cause the problem stays set (and the port is not enumerated again).
//! The wording is in `problems::texts`.
//!
//! [`start`] is the hook the lifecycle feature's `start` calls; it also connects the service's problems to
//! the activity history (`problems::connect_activity`).

use std::sync::Arc;

use m80_ipc::api::SerialPortEntry;
use m80_ipc::api::service::{ActionKind, ProblemAction, Severity};
use m80_link::supervisor::WaitCause;
use m80_link::{Endpoint, LinkState};
use tokio::task::JoinHandle;

use super::problems::{connect_activity, problems, texts, NewProblem, ProblemSink};
use crate::service::ServiceHandle;

/// Another program holds the keyboard's port.
const PORT_BUSY: &str = "link.port_busy";
/// No permission to open the keyboard's port.
const PORT_DENIED: &str = "link.port_denied";
/// The handshake refused the keyboard.
const INCOMPATIBLE: &str = "link.incompatible";
/// The link reporter's ids (feature `lifecycle`, area `link`).
const IDS: &[&str] = &[PORT_BUSY, PORT_DENIED, INCOMPATIBLE];

/// Starts the reporter's task (from the lifecycle feature's `start`), after connecting the service's problems
/// to its activity history. None if the ids cannot be claimed (logged).
pub fn start(h: &ServiceHandle) -> Option<JoinHandle<()>> {
    connect_activity(h);
    let sink = match problems(h).register("lifecycle", IDS) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(error = %e, "problems: the link reporter does not run");
            return None;
        }
    };
    Some(tokio::spawn(run(h.clone(), sink)))
}

async fn run(h: ServiceHandle, sink: Arc<dyn ProblemSink>) {
    let shutdown = h.shutdown_token();
    let mut states = h.watch_link();
    let mut causes = h.link().watch_wait_cause();
    // The cause the problems show now (None: none of them is set by a cause).
    let mut applied: Option<WaitCause> = None;
    loop {
        let linked = match &*states.borrow_and_update() {
            LinkState::Linked(_) => true,
            LinkState::Stopped => break,
            _ => false,
        };
        let cause = causes.borrow_and_update().clone();
        if linked {
            clear_except(&*sink, None);
            applied = None;
        } else if let Some(c) = cause {
            if applied.as_ref() != Some(&c) {
                apply(&h, &*sink, &c).await;
                applied = Some(c);
            }
        }
        tokio::select! {
            _ = shutdown.cancelled() => break,
            r = states.changed() => if r.is_err() { break },
            r = causes.changed() => if r.is_err() { break },
        }
    }
}

/// Clears the link problems but `keep`.
fn clear_except(sink: &dyn ProblemSink, keep: Option<&'static str>) {
    for id in IDS {
        if Some(*id) != keep {
            sink.clear(id);
        }
    }
}

async fn apply(h: &ServiceHandle, sink: &dyn ProblemSink, cause: &WaitCause) {
    let problem = match cause {
        WaitCause::PortBusy => NewProblem {
            id: PORT_BUSY,
            severity: Severity::Error,
            title: texts::PORT_BUSY_TITLE.into(),
            detail: texts::port_busy_detail(port_path(h).await.as_deref()),
            action: None,
        },
        WaitCause::PortDenied => NewProblem {
            id: PORT_DENIED,
            severity: Severity::Error,
            title: texts::PORT_DENIED_TITLE.into(),
            detail: texts::port_denied_detail(
                port_path(h).await.as_deref(),
                cfg!(target_os = "linux"),
            ),
            action: None,
        },
        WaitCause::Incompatible {
            device_proto,
            message,
        } => {
            let host = u32::from(m80_proto::VERSION);
            let how = texts::Incompatibility::of(*device_proto, host);
            NewProblem {
                id: INCOMPATIBLE,
                severity: Severity::Error,
                title: texts::incompatible_title(how).into(),
                detail: texts::incompatible_detail(how, *device_proto, host, message),
                action: how.opens_device().then(|| ProblemAction {
                    kind: ActionKind::Open,
                    target: "device".into(),
                    params: None,
                    label: texts::OPEN_DEVICE.into(),
                }),
            }
        }
        // No device, anything else, and causes a newer link adds.
        _ => return clear_except(sink, None),
    };
    if h.link().state().linked().is_some() {
        // Linked while the port was looked up: nothing to report (the loop clears).
        return;
    }
    clear_except(sink, Some(problem.id));
    sink.set(problem);
}

/// The keyboard's port: the configured serial path, else the matching port `devices.list` shows (the callout
/// `cu.*` device first, then by path). None when there is none or enumeration fails.
async fn port_path(h: &ServiceHandle) -> Option<String> {
    if let Ok(Endpoint::Serial(path)) = h.config().endpoint() {
        return Some(path);
    }
    let h = h.clone();
    let list = tokio::task::spawn_blocking(move || h.devices())
        .await
        .ok()?
        .ok()?;
    pick(&list.ports)
}

fn pick(ports: &[SerialPortEntry]) -> Option<String> {
    let mut matching: Vec<&SerialPortEntry> = ports.iter().filter(|p| p.matches).collect();
    matching.sort_by_key(|p| (!p.path.contains("/cu."), p.path.clone()));
    matching.first().map(|p| p.path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(path: &str, matches: bool) -> SerialPortEntry {
        SerialPortEntry {
            path: path.into(),
            vid: Some(0x303A),
            pid: Some(0x4001),
            manufacturer: None,
            product: None,
            serial_number: None,
            matches,
            device_id: None,
            role: None,
        }
    }

    #[test]
    fn the_matching_callout_port_is_named() {
        assert_eq!(pick(&[]), None);
        assert_eq!(pick(&[port("/dev/cu.other", false)]), None);
        assert_eq!(
            pick(&[
                port("/dev/tty.usbmodem1101", true),
                port("/dev/cu.other", false),
                port("/dev/cu.usbmodem1101", true),
            ]),
            Some("/dev/cu.usbmodem1101".into())
        );
        assert_eq!(
            pick(&[port("COM7", true), port("COM3", true)]),
            Some("COM3".into())
        );
    }
}
