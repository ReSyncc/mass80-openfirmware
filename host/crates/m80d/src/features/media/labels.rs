//! The source label and the app's name from an app id (`docs/contracts/media/README.md` "Source label
//! and app name"; conformance `fixtures/labels.json`).

use m80_proto::chan::media::{cut, APP_MAX, SOURCE_MAX};

/// Known apps: the first row one of whose ids occurs in the app id gives `source` and `app`.
const KNOWN: &[(&[&str], &str, &str)] = &[
    (&["com.apple.Music"], "MUSIC", "Music"),
    (&["com.apple.podcasts"], "PODCASTS", "Podcasts"),
    (&["com.apple.TV"], "TV", "TV"),
    (&["com.spotify.client", "Spotify.exe"], "SPOTIFY", "Spotify"),
    (&["com.google.Chrome", "Chrome"], "CHROME", "Chrome"),
    (&["com.apple.Safari", "com.apple.WebKit.GPU"], "SAFARI", "Safari"),
    (&["org.mozilla.firefox", "308046B0AF4A39CB"], "FIREFOX", "Firefox"),
    (&["com.brave.Browser"], "BRAVE", "Brave"),
    (&["com.microsoft.edgemac", "MSEdge"], "EDGE", "Edge"),
    (&["AppleInc.AppleMusicWin"], "MUSIC", "Music"),
];

/// `(source, app)` for an app id; None without one (neither key is sent).
pub fn label(app_id: Option<&str>) -> Option<(String, String)> {
    let id = app_id?;
    if let Some((_, source, app)) = KNOWN
        .iter()
        .find(|(ids, _, _)| ids.iter().any(|k| id.contains(k)))
    {
        return Some(((*source).into(), (*app).into()));
    }
    let trimmed = match id.len().checked_sub(4) {
        Some(i) if id.is_char_boundary(i) && id[i..].eq_ignore_ascii_case(".exe") => &id[..i],
        _ => id,
    };
    let name = trimmed
        .split(['.', '\\', '/', '!'])
        .rfind(|c| !c.is_empty())?;
    let source: String = name
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == ' ')
        .collect();
    Some((
        cut(&source, SOURCE_MAX).to_string(),
        cut(name, APP_MAX).to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn labels_fixture() {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/media/fixtures/labels.json");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let cases = v["labels"].as_array().unwrap();
        assert!(cases.len() >= 20);
        for c in cases {
            let got = label(c["app_id"].as_str());
            let want = c["source"]
                .as_str()
                .map(|s| (s.to_string(), c["app"].as_str().unwrap().to_string()));
            assert_eq!(got, want, "{}", c["app_id"]);
        }
    }

    #[test]
    fn long_names_are_cut() {
        let id = format!("com.example.{}", "Ä".repeat(40));
        let (source, app) = label(Some(&id)).unwrap();
        assert_eq!(source, "");
        assert_eq!(app.len(), 48);
        let id = format!("com.example.{}", "A".repeat(40));
        assert_eq!(label(Some(&id)).unwrap().0.len(), 24);
    }
}
