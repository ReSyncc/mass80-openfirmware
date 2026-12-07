//! Device log lines (channel 255 EVTs, `docs/protocol/chan-255-log.md`) into the service log and
//! the IPC topic `log` (`host/docs/ipc/log.md`).

use std::sync::Arc;

use m80_ipc::api::{self, notify};
use m80_proto::chan::log::{method, LogLine};
use m80_proto::chan::LOG;
use m80_proto::msg::Message;
use m80_proto::Frame;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::feature::{forward, ConfigSection, Feature, FeatureInit, NotifySink};
use crate::service::ServiceHandle;

/// No config section.
pub const CONFIG: Option<ConfigSection> = None;

/// Builds the feature.
pub fn build(_init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    Arc::new(LogFeature {
        tx: broadcast::channel(256).0,
    })
}

/// The log feature.
#[derive(Debug)]
pub struct LogFeature {
    tx: broadcast::Sender<api::DeviceLog>,
}

impl LogFeature {
    /// Device log lines.
    pub fn subscribe_lines(&self) -> broadcast::Receiver<api::DeviceLog> {
        self.tx.subscribe()
    }
}

impl Feature for LogFeature {
    fn name(&self) -> &'static str {
        "log"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn on_event(&self, _h: &ServiceHandle, f: &Frame) {
        if f.chan == LOG && f.method == method::LINE {
            if let Ok(l) = LogLine::decode(&f.payload) {
                tracing::info!(target: "device", lvl = l.lvl, tag = %l.tag, "{}", l.msg);
                let _ = self.tx.send(api::DeviceLog {
                    lvl: l.lvl,
                    tag: l.tag,
                    msg: l.msg,
                });
            }
        }
    }

    fn topics(&self) -> &'static [&'static str] {
        api::log::TOPICS
    }

    fn subscribe(&self, _h: &ServiceHandle, _topic: &str, out: NotifySink) -> Option<JoinHandle<()>> {
        Some(forward(self.tx.subscribe(), notify::DEVICE_LOG, out))
    }
}
