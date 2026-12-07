//! `subscribe` / `unsubscribe` and the [`Topic`] type (core; `host/docs/IPC.md`).

use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Method names.
pub mod method {
    /// Subscribe to notification topics.
    pub const SUBSCRIBE: &str = "subscribe";
    /// Unsubscribe from notification topics.
    pub const UNSUBSCRIBE: &str = "unsubscribe";
}

/// Notification method names.
pub mod notify {}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &[];

/// A notification topic accepted by `subscribe`: the name of a topic declared by a namespace in
/// the [`api`](super) registry (`TOPICS` of each module). Deserialising an unknown name fails, so
/// the service answers it with `-32602`. Topics order by registration (core `link` first, then the
/// namespaces in registry order), which is the order `subscribe` results are reported in.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Topic(Cow<'static, str>);

#[allow(non_upper_case_globals)]
impl Topic {
    /// `link.state` notifications (the current state is sent immediately on subscribe).
    pub const Link: Topic = Topic::from_static("link");
    /// `stats` notifications.
    pub const Stats: Topic = Topic::from_static("stats");
    /// `device.log` notifications.
    pub const Log: Topic = Topic::from_static("log");
    /// `transfers` notifications (file transfers).
    pub const Transfers: Topic = Topic::from_static("transfers");

    /// A topic by its (registered) name, usable in constants.
    pub const fn from_static(name: &'static str) -> Topic {
        Topic(Cow::Borrowed(name))
    }

    /// Looks up a registered topic by name.
    pub fn named(name: &str) -> Option<Topic> {
        super::topic_names()
            .find(|t| *t == name)
            .map(Topic::from_static)
    }

    /// Every registered topic, in registration order.
    pub fn all() -> Vec<Topic> {
        super::topic_names().map(Topic::from_static).collect()
    }

    /// The topic name (the JSON string).
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn rank(&self) -> usize {
        super::topic_names()
            .position(|t| t == self.as_str())
            .unwrap_or(usize::MAX)
    }
}

impl fmt::Display for Topic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Ord for Topic {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.rank(), self.as_str()).cmp(&(other.rank(), other.as_str()))
    }
}

impl PartialOrd for Topic {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Serialize for Topic {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Topic {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        Topic::named(&name).ok_or_else(|| {
            let known: Vec<&str> = super::topic_names().collect();
            serde::de::Error::custom(format!(
                "unknown variant `{name}`, expected one of {}",
                known
                    .iter()
                    .map(|t| format!("`{t}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })
    }
}

/// Params of `subscribe` / `unsubscribe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicsParams {
    /// Topics to add / remove.
    pub topics: Vec<Topic>,
}

/// Result of `subscribe` / `unsubscribe`: the connection's topics afterwards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicsResult {
    /// Currently subscribed topics (sorted).
    pub topics: Vec<Topic>,
}
