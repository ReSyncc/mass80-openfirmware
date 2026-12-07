//! Snapshots: the name and the section files of this computer's profile at one moment, and their
//! rev (`docs/contracts/profiles/README.md` "What a profile is"), plus the name rules.

use std::collections::BTreeMap;

use m80_proto::chan::profile::{rev_input, section_file, Files, Rev, NAME_MAX};
use sha2::{Digest, Sha256};

use super::section::{SectionAsset, SectionContent};

/// The name used when nothing else is left of a fallback name.
pub const DEFAULT_NAME: &str = "Computer";

/// SHA-256 of `data`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// The rev of a profile: the first 8 bytes of SHA-256 over the canonical CBOR of
/// `{"name": name, "files": {path: sha256}}`.
pub fn rev_of(name: &str, files: &Files) -> Rev {
    let h = sha256(&rev_input(name, files));
    let mut r = [0u8; 8];
    r.copy_from_slice(&h[..8]);
    Rev(r)
}

/// `s` cut to at most `max` bytes at a character boundary.
fn cut(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// The name of a profile without `[profile] name`: the HELLO host name with control characters
/// removed and surrounding whitespace trimmed, cut to 48 bytes at a character boundary, or
/// [`DEFAULT_NAME`] when nothing is left.
pub fn fallback_name(host_name: Option<&str>) -> String {
    let clean: String = host_name
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let name = cut(clean.trim(), NAME_MAX);
    if name.is_empty() {
        DEFAULT_NAME.to_string()
    } else {
        name.to_string()
    }
}

/// Why a name is refused by [`check_name`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    /// Nothing left after trimming.
    Empty,
    /// More than 48 bytes after trimming.
    TooLong,
    /// A control character.
    Control,
}

impl std::fmt::Display for NameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            NameError::Empty => "the name is empty",
            NameError::TooLong => "the name is longer than 48 bytes",
            NameError::Control => "the name contains a control character",
        })
    }
}

/// `profile.rename`'s rule: surrounding whitespace trimmed, then 1–48 bytes of UTF-8 without
/// control characters. Returns the name to store.
pub fn check_name(raw: &str) -> Result<String, NameError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name.chars().any(char::is_control) {
        return Err(NameError::Control);
    }
    if name.len() > NAME_MAX {
        return Err(NameError::TooLong);
    }
    Ok(name.to_string())
}

/// One section file of a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionFile {
    /// The content (bytes and assets).
    pub content: SectionContent,
    /// SHA-256 of the bytes.
    pub sha256: [u8; 32],
}

/// The profile at one moment: name, the files of the sections that have one, and the rev.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// The profile name.
    pub name: String,
    /// Section name → file (sections without a file are absent).
    pub sections: BTreeMap<String, SectionFile>,
    /// The rev of `name` + the files.
    pub rev: Rev,
}

impl Snapshot {
    /// A snapshot of `name` and the given section contents.
    pub fn new(name: String, contents: BTreeMap<String, SectionContent>) -> Snapshot {
        let sections: BTreeMap<String, SectionFile> = contents
            .into_iter()
            .map(|(n, c)| {
                let sha = sha256(&c.bytes);
                (
                    n,
                    SectionFile {
                        content: c,
                        sha256: sha,
                    },
                )
            })
            .collect();
        let files = files_of(&sections);
        let rev = rev_of(&name, &files);
        Snapshot {
            name,
            sections,
            rev,
        }
    }

    /// The manifest: every section file `<name>.cbor` → SHA-256.
    pub fn files(&self) -> Files {
        files_of(&self.sections)
    }

    /// The assets every section refers to, once each (by device path), in section order.
    pub fn assets(&self) -> Vec<SectionAsset> {
        let mut seen = std::collections::BTreeSet::new();
        self.sections
            .values()
            .flat_map(|f| f.content.assets.iter())
            .filter(|a| seen.insert(a.remote.clone()))
            .cloned()
            .collect()
    }
}

fn files_of(sections: &BTreeMap<String, SectionFile>) -> Files {
    Files(
        sections
            .iter()
            .map(|(n, f)| (section_file(n), f.sha256))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_names() {
        assert_eq!(fallback_name(Some("Work Mac")), "Work Mac");
        assert_eq!(fallback_name(Some("  Work\u{7}Mac \t")), "WorkMac");
        assert_eq!(fallback_name(Some(" \n ")), DEFAULT_NAME);
        assert_eq!(fallback_name(None), DEFAULT_NAME);
        // cut at a character boundary: 47 ASCII bytes + a 2-byte character would be 49
        let long = format!("{}é", "a".repeat(47));
        assert_eq!(fallback_name(Some(&long)), "a".repeat(47));
        assert_eq!(fallback_name(Some(&"x".repeat(60))).len(), 48);
    }

    #[test]
    fn rename_rule() {
        assert_eq!(check_name("  Work Mac  ").unwrap(), "Work Mac");
        assert_eq!(check_name("   "), Err(NameError::Empty));
        assert_eq!(check_name(&"x".repeat(49)), Err(NameError::TooLong));
        assert_eq!(check_name(&"é".repeat(24)).unwrap().len(), 48);
        assert_eq!(check_name(&"é".repeat(25)), Err(NameError::TooLong));
        assert_eq!(check_name("a\u{0}b"), Err(NameError::Control));
        assert_eq!(check_name("a\nb"), Err(NameError::Control));
    }

    #[test]
    fn rev_depends_on_name_and_bytes_only() {
        let c = |b: &[u8]| SectionContent {
            bytes: b.to_vec(),
            assets: vec![],
        };
        let a = Snapshot::new("A".into(), BTreeMap::from([("theme".into(), c(b"x"))]));
        let same = Snapshot::new("A".into(), BTreeMap::from([("theme".into(), c(b"x"))]));
        assert_eq!(a.rev, same.rev);
        let renamed = Snapshot::new("B".into(), BTreeMap::from([("theme".into(), c(b"x"))]));
        assert_ne!(a.rev, renamed.rev);
        let other = Snapshot::new("A".into(), BTreeMap::from([("theme".into(), c(b"y"))]));
        assert_ne!(a.rev, other.rev);
        assert_eq!(a.files().0.keys().collect::<Vec<_>>(), ["theme.cbor"]);
    }
}
