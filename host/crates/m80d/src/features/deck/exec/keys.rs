//! Hotkey names (contract README "Action types", `hotkey`): 0–4 modifiers from `ctrl`, `alt`,
//! `shift`, `meta`, each at most once, then exactly one key, named by its position on a US layout.

/// A modifier, in the order they are pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Modifier {
    /// Control.
    Ctrl,
    /// Alt (Option on macOS).
    Alt,
    /// Shift.
    Shift,
    /// Command on macOS, the Windows key on Windows.
    Meta,
}

impl Modifier {
    /// Every modifier in press order.
    pub const ALL: [Modifier; 4] = [Modifier::Ctrl, Modifier::Alt, Modifier::Shift, Modifier::Meta];

    /// Its name.
    pub const fn name(self) -> &'static str {
        match self {
            Modifier::Ctrl => "ctrl",
            Modifier::Alt => "alt",
            Modifier::Shift => "shift",
            Modifier::Meta => "meta",
        }
    }

    /// By name.
    pub fn parse(s: &str) -> Option<Modifier> {
        Modifier::ALL.into_iter().find(|m| m.name() == s)
    }
}

/// The key names other than letters, digits and `f1`–`f20`.
pub const NAMED_KEYS: &[&str] = &[
    "space",
    "tab",
    "enter",
    "esc",
    "backspace",
    "delete",
    "insert",
    "home",
    "end",
    "pageup",
    "pagedown",
    "up",
    "down",
    "left",
    "right",
    "minus",
    "equal",
    "bracketleft",
    "bracketright",
    "backslash",
    "semicolon",
    "quote",
    "comma",
    "period",
    "slash",
    "grave",
];

/// True if `s` names a key (not a modifier).
pub fn is_key(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit()) {
        return true;
    }
    if let Some(n) = s.strip_prefix('f') {
        if !n.starts_with('0') && n.bytes().all(|c| c.is_ascii_digit()) {
            return n.parse::<u32>().is_ok_and(|n| (1..=20).contains(&n));
        }
    }
    NAMED_KEYS.contains(&s)
}

/// A validated hotkey: its modifiers in press order and the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hotkey {
    /// The modifiers, sorted in press order (ctrl, alt, shift, meta).
    pub modifiers: Vec<Modifier>,
    /// The key's name.
    pub key: String,
}

/// Parses `keys` as stored: modifiers (each at most once), then exactly one key, last.
pub fn parse(keys: &[String]) -> Option<Hotkey> {
    let (key, mods) = keys.split_last()?;
    if !is_key(key) || mods.len() > 4 {
        return None;
    }
    let mut modifiers = Vec::new();
    for m in mods {
        let m = Modifier::parse(m)?;
        if modifiers.contains(&m) {
            return None;
        }
        modifiers.push(m);
    }
    modifiers.sort();
    Some(Hotkey {
        modifiers,
        key: key.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(keys: &[&str]) -> Option<Hotkey> {
        parse(&keys.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn key_names_parse() {
        for k in ["a", "z", "0", "9", "f1", "f12", "f20", "space", "grave", "pagedown"] {
            assert!(is_key(k), "{k}");
        }
        for k in ["", "A", "f0", "f21", "f01", "ctrl", "return", "aa", "é", "F1"] {
            assert!(!is_key(k), "{k}");
        }
    }

    #[test]
    fn hotkeys_are_modifiers_then_one_key() {
        let h = p(&["shift", "meta", "m"]).unwrap();
        assert_eq!(h.modifiers, [Modifier::Shift, Modifier::Meta]);
        assert_eq!(h.key, "m");
        let h = p(&["meta", "shift", "ctrl", "alt", "f5"]).unwrap();
        assert_eq!(h.modifiers, Modifier::ALL, "pressed in the order ctrl, alt, shift, meta");
        assert_eq!(p(&["q"]).unwrap().modifiers, []);
        for bad in [
            &[][..],
            &["ctrl"],
            &["ctrl", "ctrl", "a"],
            &["a", "ctrl"],
            &["a", "b"],
            &["hyper", "a"],
            &["ctrl", "alt", "shift", "meta", "ctrl", "a"],
        ] {
            assert_eq!(p(bad), None, "{bad:?}");
        }
    }
}
