//! Channel 7 — profile (`docs/contracts/profiles/channel.md`): multi-computer profiles. Method ids,
//! typed payloads and the limits shared by the service and the simulator.
//!
//! | method | name | dir | kind | payload |
//! |---|---|---|---|---|
//! | 1 | STATE | host→dev | REQ | [`StateReq`] → [`StateRsp`] |
//! | 2 | BEGIN | host→dev | REQ | [`Begin`] → `{}` |
//! | 3 | COMMIT | host→dev | REQ | [`Commit`] → `{}` |
//! | 4 | ACTIVE | dev→host | EVT | [`ActiveEvt`] |
//! | 5 | FORGET | host→dev | REQ | [`Forget`] → `{}` |
//! | 6 | LIST | host→dev | REQ | [`ListReq`] → [`ListRsp`] |
//!
//! Every request refers to the session's host (the `host_id` of the HELLO that started the
//! session). A bad value is answered with ERR 2 whose `msg` is exactly the offending key
//! ([`error_key`]; `"rev"`, `"name"`, `"manifest"`, `"host_id"`). `host_id` and `rev` of STATE
//! and ACTIVE are always present, `null` when there is none.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::cbor::Value;
use crate::msg::{cbor_map, no_payload, request, Ack, Field, Message, PayloadError};

/// Channel id.
pub const ID: u8 = 7;

/// HELLO capability string implied by this channel.
pub const CAP: &str = "profile";

/// Method ids on the profile channel.
pub mod method {
    /// host→dev REQ (no payload) → [`super::StateRsp`].
    pub const STATE: u16 = 1;
    /// host→dev REQ carrying [`super::Begin`] → `{}`.
    pub const BEGIN: u16 = 2;
    /// host→dev REQ carrying [`super::Commit`] → `{}`.
    pub const COMMIT: u16 = 3;
    /// dev→host EVT carrying [`super::ActiveEvt`].
    pub const ACTIVE: u16 = 4;
    /// host→dev REQ carrying [`super::Forget`] → `{}`.
    pub const FORGET: u16 = 5;
    /// host→dev REQ (no payload) → [`super::ListRsp`].
    pub const LIST: u16 = 6;
}

/// `host_id` length in bytes.
pub const HOST_ID_LEN: usize = 16;
/// `rev` length in bytes.
pub const REV_LEN: usize = 8;
/// Longest profile name, bytes of UTF-8 (at least 1).
pub const NAME_MAX: usize = 48;
/// Most entries of a manifest (and most sections of a profile).
pub const MAX_FILES: usize = 16;
/// Most profiles a device keeps.
pub const MAX_PROFILES: usize = 16;
/// Longest section name (`[a-z][a-z0-9_]{0,23}`).
pub const SECTION_NAME_MAX: usize = 24;
/// The device's own file in a profile directory; never a section, never in a manifest.
pub const MANIFEST_FILE: &str = "manifest.cbor";
/// The smallest negotiated `max_frame` the channel needs (STATE with 16 files).
pub const MIN_FRAME: usize = 1024;

/// Messages of the device's ERR replies (`channel.md` "Errors").
pub mod err {
    /// ERR 4 (every request): no SD card mounted.
    pub const NO_SD_CARD: &str = "no sd card";
    /// ERR 5 (BEGIN, COMMIT): the session's HELLO carried no `host_id`.
    pub const NO_HOST_ID: &str = "no host id";
    /// ERR 4 (FORGET): no profile for that host.
    pub const NOT_CACHED: &str = "not cached";
    /// ERR 6 (COMMIT): the card is full.
    pub const NO_SPACE: &str = "no space";
    /// ERR 4 (COMMIT) prefix: `"missing <path>"`.
    pub const MISSING: &str = "missing ";
    /// ERR 7 (COMMIT) prefix: `"hash mismatch <path>"`.
    pub const HASH_MISMATCH: &str = "hash mismatch ";
}

/// `[a-z][a-z0-9_]{0,23}`: a section name (`docs/contracts/profiles/README.md` "Sections").
pub fn valid_section_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= SECTION_NAME_MAX
        && b[0].is_ascii_lowercase()
        && b[1..]
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

/// The file of section `name` in a profile: `<name>.cbor`.
pub fn section_file(name: &str) -> String {
    let mut s = String::from(name);
    s.push_str(".cbor");
    s
}

/// The section a manifest path names (`<section>.cbor`), if it is a valid manifest path
/// (`manifest.cbor`, the device's own file, is not).
pub fn manifest_section(path: &str) -> Option<&str> {
    let name = path.strip_suffix(".cbor")?;
    (valid_section_name(name) && path != MANIFEST_FILE).then_some(name)
}

/// A profile name on the wire: 1–[`NAME_MAX`] bytes of UTF-8.
pub fn valid_name(name: &str) -> bool {
    (1..=NAME_MAX).contains(&name.len())
}

macro_rules! fixed_bytes {
    ($(#[$meta:meta])* $name:ident, $n:expr, $reason:literal) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
        pub struct $name(pub [u8; $n]);

        impl $name {
            /// The bytes as lowercase hex.
            pub fn hex(&self) -> String {
                crate::to_hex(&self.0)
            }

            /// Parses hex of exactly the right length.
            pub fn from_hex(s: &str) -> Option<$name> {
                crate::from_hex(s).and_then(|b| $name::from_slice(&b))
            }

            /// From a byte slice of exactly the right length.
            pub fn from_slice(b: &[u8]) -> Option<$name> {
                <[u8; $n]>::try_from(b).ok().map($name)
            }
        }

        impl core::fmt::Debug for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                write!(f, "h'{}'", self.hex())
            }
        }

        impl core::fmt::Display for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str(&self.hex())
            }
        }

        impl Field for $name {
            fn to_field(&self) -> Option<Value> {
                Some(Value::Bytes(self.0.to_vec()))
            }
            fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
                match v {
                    None => Err(PayloadError::Missing(key)),
                    Some(Value::Bytes(b)) => $name::from_slice(b).ok_or(PayloadError::Invalid {
                        key,
                        reason: $reason,
                    }),
                    Some(_) => Err(PayloadError::Type {
                        key,
                        expected: "bytes",
                    }),
                }
            }
        }
    };
}

fixed_bytes!(
    /// A computer's `host_id` (16 bytes, control channel "Session identity").
    HostId,
    HOST_ID_LEN,
    "must be 16 bytes"
);
fixed_bytes!(
    /// A profile revision: the first 8 bytes of the SHA-256 of [`rev_input`].
    Rev,
    REV_LEN,
    "must be 8 bytes"
);

/// The files of a profile: section file name (`<section>.cbor`) → SHA-256. Encodes as a CBOR map
/// text → bytes(32). Any malformed entry is reported under the map's own key.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Files(pub BTreeMap<String, [u8; 32]>);

impl Files {
    /// The manifest rules: at most [`MAX_FILES`] entries, each a valid section file name.
    pub fn valid(&self) -> bool {
        self.0.len() <= MAX_FILES && self.0.keys().all(|p| manifest_section(p).is_some())
    }
}

impl Field for Files {
    fn to_field(&self) -> Option<Value> {
        Some(Value::Map(
            self.0
                .iter()
                .map(|(k, v)| (Value::Text(k.clone()), Value::Bytes(v.to_vec())))
                .collect(),
        ))
    }
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        let entries = match v {
            None => return Err(PayloadError::Missing(key)),
            Some(Value::Map(m)) => m,
            Some(_) => {
                return Err(PayloadError::Type {
                    key,
                    expected: "map",
                })
            }
        };
        let mut out = BTreeMap::new();
        for (k, v) in entries {
            let (Some(path), Some(hash)) = (k.as_text(), v.as_bytes()) else {
                return Err(PayloadError::Type {
                    key,
                    expected: "map of text to bytes",
                });
            };
            let hash = <[u8; 32]>::try_from(hash).map_err(|_| PayloadError::Invalid {
                key,
                reason: "hashes must be 32 bytes",
            })?;
            if out.insert(String::from(path), hash).is_some() {
                return Err(PayloadError::Invalid {
                    key,
                    reason: "duplicate path",
                });
            }
        }
        Ok(Files(out))
    }
}

/// The key to name in an ERR 2 for a payload that failed to decode (`None`: not a map / not
/// CBOR; the caller names the method's main key).
pub fn error_key(e: &PayloadError) -> Option<&'static str> {
    match e {
        PayloadError::Missing(k) => Some(k),
        PayloadError::Type { key, .. } | PayloadError::Invalid { key, .. } => Some(key),
        PayloadError::Cbor(_) | PayloadError::NotAMap => None,
    }
}

fn opt_bytes(v: Option<&[u8]>) -> Value {
    v.map_or(Value::Null, |b| Value::Bytes(b.to_vec()))
}

fn require_map(v: &Value) -> Result<(), PayloadError> {
    v.as_map().map(|_| ()).ok_or(PayloadError::NotAMap)
}

no_payload! {
    /// STATE request (no payload).
    StateReq
}

request!(StateReq, ID, method::STATE, StateRsp);

/// STATE response: what the device has cached for the session's host.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StateRsp {
    /// The session's host id (null when the HELLO carried none).
    pub host_id: Option<HostId>,
    /// The cached profile's rev (null when nothing is cached for this host).
    pub rev: Option<Rev>,
    /// With a `rev`: the cached profile's name.
    pub name: Option<String>,
    /// With a `rev`: every file of the cached profile with its SHA-256.
    pub files: Option<Files>,
}

impl Message for StateRsp {
    fn to_value(&self) -> Value {
        let mut m = alloc::vec![
            (
                Value::text("host_id"),
                opt_bytes(self.host_id.as_ref().map(|h| &h.0[..]))
            ),
            (
                Value::text("rev"),
                opt_bytes(self.rev.as_ref().map(|r| &r.0[..]))
            ),
        ];
        if let Some(n) = &self.name {
            m.push((Value::text("name"), Value::Text(n.clone())));
        }
        if let Some(f) = self.files.as_ref().and_then(Field::to_field) {
            m.push((Value::text("files"), f));
        }
        Value::Map(m)
    }

    fn from_value(v: &Value) -> Result<Self, PayloadError> {
        require_map(v)?;
        Ok(StateRsp {
            host_id: Field::from_field(v.get("host_id"), "host_id")?,
            rev: Field::from_field(v.get("rev"), "rev")?,
            name: Field::from_field(v.get("name"), "name")?,
            files: Field::from_field(v.get("files"), "files")?,
        })
    }
}

cbor_map! {
    /// BEGIN request: start a sync of the session's host's profile (its staging is emptied).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Begin {
        /// The rev the COMMIT will carry.
        pub rev: Rev,
        /// The new profile's name (1–48 bytes).
        pub name: String,
    }
}

impl Begin {
    /// The limits of `channel.md`; `Err(key)` names the offending key.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !valid_name(&self.name) {
            return Err("name");
        }
        Ok(())
    }
}

request!(Begin, ID, method::BEGIN, Ack);

cbor_map! {
    /// COMMIT request: finish the sync begun with the same `rev`; `manifest` lists every file of
    /// the new profile (not only the uploaded ones).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Commit {
        /// The rev of the BEGIN this finishes.
        pub rev: Rev,
        /// Every file of the new profile → SHA-256.
        pub manifest: Files,
    }
}

impl Commit {
    /// The limits of `channel.md`; `Err(key)` names the offending key.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.manifest.valid() {
            return Err("manifest");
        }
        Ok(())
    }
}

request!(Commit, ID, method::COMMIT, Ack);

/// ACTIVE `source`: why the device activated what it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// The session host's profile from the card, at the handshake (current or not).
    Cache,
    /// The profile a COMMIT just installed.
    Sync,
    /// No host profile.
    Neutral,
}

impl Source {
    /// Every value, in documentation order.
    pub const ALL: &'static [Source] = &[Source::Cache, Source::Sync, Source::Neutral];

    /// The wire text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Source::Cache => "cache",
            Source::Sync => "sync",
            Source::Neutral => "neutral",
        }
    }

    /// Parses the wire text.
    pub fn parse(s: &str) -> Option<Source> {
        Source::ALL.iter().copied().find(|v| v.as_str() == s)
    }
}

impl core::fmt::Display for Source {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Field for Source {
    fn to_field(&self) -> Option<Value> {
        Some(Value::text(self.as_str()))
    }
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        match v {
            None => Err(PayloadError::Missing(key)),
            Some(Value::Text(s)) => Source::parse(s).ok_or(PayloadError::Invalid {
                key,
                reason: "unknown value",
            }),
            Some(_) => Err(PayloadError::Type {
                key,
                expected: "text",
            }),
        }
    }
}

/// ACTIVE event (dev→host): sent on every activation while a session is live.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveEvt {
    /// The active profile's host (null for neutral).
    pub host_id: Option<HostId>,
    /// The active profile's rev (null for neutral).
    pub rev: Option<Rev>,
    /// Why.
    pub source: Source,
}

impl ActiveEvt {
    /// The neutral activation.
    pub const NEUTRAL: ActiveEvt = ActiveEvt {
        host_id: None,
        rev: None,
        source: Source::Neutral,
    };
}

impl Message for ActiveEvt {
    fn to_value(&self) -> Value {
        Value::Map(alloc::vec![
            (
                Value::text("host_id"),
                opt_bytes(self.host_id.as_ref().map(|h| &h.0[..]))
            ),
            (
                Value::text("rev"),
                opt_bytes(self.rev.as_ref().map(|r| &r.0[..]))
            ),
            (Value::text("source"), Value::text(self.source.as_str())),
        ])
    }

    fn from_value(v: &Value) -> Result<Self, PayloadError> {
        require_map(v)?;
        Ok(ActiveEvt {
            host_id: Field::from_field(v.get("host_id"), "host_id")?,
            rev: Field::from_field(v.get("rev"), "rev")?,
            source: Field::from_field(v.get("source"), "source")?,
        })
    }
}

cbor_map! {
    /// FORGET request: delete a cached profile (any host, also the session's own).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Forget {
        /// The profile's host.
        pub host_id: HostId,
    }
}

request!(Forget, ID, method::FORGET, Ack);

no_payload! {
    /// LIST request (no payload).
    ListReq
}

request!(ListReq, ID, method::LIST, ListRsp);

cbor_map! {
    /// One cached profile in a LIST response.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ProfileEntry {
        /// The profile's host.
        pub host_id: HostId,
        /// Its name.
        pub name: String,
        /// Its rev.
        pub rev: Rev,
        /// Total size of its section files (`manifest.cbor` not counted).
        pub bytes: u64,
        /// Unix seconds of its last activation (0 when the device had no valid time then).
        pub last_used: u64,
    }
}

cbor_map! {
    /// LIST response: every cached profile, most recently used first, cut to the frame.
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct ListRsp {
        /// The profiles.
        pub profiles: Vec<ProfileEntry>,
        /// True when entries were left out to fit the negotiated frame.
        pub more: bool,
    }
}

/// The manifest a device keeps in each profile directory (`README.md` "Device storage"):
/// `{"v": 1, "host_id": bytes(16), "rev": bytes(8), "name": text, "files": {text: bytes(32)}}`.
/// The simulator stores it; the service never reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredManifest {
    /// Format version (1).
    pub v: u32,
    /// The profile's host.
    pub host_id: HostId,
    /// Its rev.
    pub rev: Rev,
    /// Its name.
    pub name: String,
    /// Its files.
    pub files: Files,
}

impl Message for StoredManifest {
    fn to_value(&self) -> Value {
        Value::Map(alloc::vec![
            (Value::text("v"), Value::from(self.v)),
            (Value::text("host_id"), Value::Bytes(self.host_id.0.to_vec())),
            (Value::text("rev"), Value::Bytes(self.rev.0.to_vec())),
            (Value::text("name"), Value::Text(self.name.clone())),
            (
                Value::text("files"),
                self.files.to_field().unwrap_or(Value::Map(Vec::new()))
            ),
        ])
    }

    fn from_value(v: &Value) -> Result<Self, PayloadError> {
        require_map(v)?;
        Ok(StoredManifest {
            v: Field::from_field(v.get("v"), "v")?,
            host_id: Field::from_field(v.get("host_id"), "host_id")?,
            rev: Field::from_field(v.get("rev"), "rev")?,
            name: Field::from_field(v.get("name"), "name")?,
            files: Field::from_field(v.get("files"), "files")?,
        })
    }
}

/// The canonical CBOR a profile's rev hashes: `{"name": name, "files": {path: bytes(32)}}`
/// (`README.md` "What a profile is"); the rev is the first 8 bytes of its SHA-256.
pub fn rev_input(name: &str, files: &Files) -> Vec<u8> {
    Value::Map(alloc::vec![
        (Value::text("name"), Value::text(name)),
        (
            Value::text("files"),
            files.to_field().unwrap_or(Value::Map(Vec::new()))
        ),
    ])
    .to_canonical()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn section_names_and_manifest_paths() {
        assert!(valid_section_name("theme"));
        assert!(valid_section_name("a23456789012345678901234"));
        for bad in ["", "Theme", "1x", "_x", "a-b", "a234567890123456789012345"] {
            assert!(!valid_section_name(bad), "{bad:?}");
        }
        assert_eq!(manifest_section("theme.cbor"), Some("theme"));
        assert_eq!(manifest_section("manifest.cbor"), None);
        for bad in ["theme", "theme.json", "/theme.cbor", "a/b.cbor", ".cbor", "Theme.cbor"] {
            assert_eq!(manifest_section(bad), None, "{bad:?}");
        }
        assert_eq!(section_file("deck"), "deck.cbor");
    }

    #[test]
    fn state_and_active_carry_explicit_nulls() {
        let s = StateRsp::default();
        let v = Value::decode(&s.encode()).unwrap();
        assert_eq!(v.get("host_id"), Some(&Value::Null));
        assert_eq!(v.get("rev"), Some(&Value::Null));
        assert_eq!(v.get("name"), None);
        assert_eq!(StateRsp::decode(&s.encode()).unwrap(), s);
        let a = ActiveEvt::NEUTRAL;
        assert_eq!(ActiveEvt::decode(&a.encode()).unwrap(), a);
        let v = Value::decode(&a.encode()).unwrap();
        assert_eq!(v.get("rev"), Some(&Value::Null));
    }

    #[test]
    fn bad_values_name_their_key() {
        let begin = Value::Map(vec![
            (Value::text("rev"), Value::Bytes(vec![1; 7])),
            (Value::text("name"), Value::text("x")),
        ]);
        let e = Begin::decode(&begin.to_canonical()).unwrap_err();
        assert_eq!(error_key(&e), Some("rev"));
        for name in [String::new(), "x".repeat(49)] {
            let b = Begin {
                rev: Rev([0; 8]),
                name,
            };
            assert_eq!(b.validate(), Err("name"));
        }
        let commit = Value::Map(vec![
            (Value::text("rev"), Value::Bytes(vec![1; 8])),
            (
                Value::text("manifest"),
                Value::Map(vec![(Value::text("theme.cbor"), Value::Bytes(vec![0; 31]))]),
            ),
        ]);
        let e = Commit::decode(&commit.to_canonical()).unwrap_err();
        assert_eq!(error_key(&e), Some("manifest"));
        let mut files = BTreeMap::new();
        for i in 0..17 {
            files.insert(alloc::format!("s{i}.cbor"), [0u8; 32]);
        }
        let c = Commit {
            rev: Rev([0; 8]),
            manifest: Files(files),
        };
        assert_eq!(c.validate(), Err("manifest"));
        let mut one = BTreeMap::new();
        one.insert(String::from("manifest.cbor"), [0u8; 32]);
        let c = Commit {
            rev: Rev([0; 8]),
            manifest: Files(one),
        };
        assert_eq!(c.validate(), Err("manifest"));
        let forget = Value::Map(vec![(Value::text("host_id"), Value::text("x"))]);
        let e = Forget::decode(&forget.to_canonical()).unwrap_err();
        assert_eq!(error_key(&e), Some("host_id"));
    }

    #[test]
    fn hex_helpers() {
        let h = HostId::from_hex("000102030405060708090a0b0c0d0e0f").unwrap();
        assert_eq!(h.0[15], 15);
        assert_eq!(h.hex(), "000102030405060708090a0b0c0d0e0f");
        assert!(HostId::from_hex("0001").is_none());
        assert!(Rev::from_hex("f7d4aa004980f591").is_some());
    }

    #[test]
    fn stored_manifest_round_trips() {
        let mut files = BTreeMap::new();
        files.insert(String::from("theme.cbor"), [7u8; 32]);
        let m = StoredManifest {
            v: 1,
            host_id: HostId([1; 16]),
            rev: Rev([2; 8]),
            name: String::from("Work Mac"),
            files: Files(files),
        };
        assert_eq!(StoredManifest::decode(&m.encode()).unwrap(), m);
    }
}
