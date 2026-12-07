//! Choosing the widget's form (`docs/contracts/media/README.md` "Choosing the form"; conformance
//! `fixtures/forms.json`): the first matching row decides.

use m80_proto::chan::media::Form;

use super::source::{Level, NowPlaying};

/// Where the current track's artwork stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Art {
    /// The system gave none, or it could not be decoded (row 8).
    None,
    /// Processed, its two files not (yet) on the card in this session (row 9).
    Pending,
    /// The upload gave up (busy for 10 s, no space): row 9, `artwork_failed`.
    Failed,
    /// Both files are on the card (row 10).
    OnCard,
}

/// What the form depends on.
#[derive(Debug, Clone, Copy)]
pub struct FormInput<'a> {
    /// `home::layout` `media`.
    pub enabled: bool,
    /// The power feature's user state is `locked` or `suspending`.
    pub locked: bool,
    /// The source's capability (None: not reported yet).
    pub level: Option<Level>,
    /// The session (after the 5 s hold).
    pub now: Option<&'a NowPlaying>,
    /// The session's app id is in `exclude_apps`.
    pub excluded: bool,
    /// `[media] artwork`.
    pub artwork_config: bool,
    /// The artwork's state.
    pub art: Art,
}

/// The form and its `why` (None with `full`).
pub fn choose(i: &FormInput<'_>) -> (Form, Option<&'static str>) {
    if !i.enabled {
        return (Form::Absent, Some("off"));
    }
    if i.locked {
        return (Form::Absent, Some("locked"));
    }
    if i.level == Some(Level::Unavailable) {
        return (Form::Absent, Some("unavailable"));
    }
    let Some(now) = i.now else {
        return (Form::Absent, Some("nothing_playing"));
    };
    if i.excluded {
        return (Form::Absent, Some("excluded"));
    }
    if !now.metadata || now.title.is_none() {
        return (Form::Transport, Some("presence_only"));
    }
    if !i.artwork_config {
        return (Form::NoArtwork, Some("artwork_off"));
    }
    match i.art {
        Art::None => (Form::NoArtwork, Some("no_artwork")),
        Art::Pending => (Form::NoArtwork, Some("artwork_pending")),
        Art::Failed => (Form::NoArtwork, Some("artwork_failed")),
        Art::OnCard => (Form::Full, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::media::source::{Artwork, Timeline};
    use serde_json::Value;

    #[test]
    fn forms_fixture() {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/media/fixtures/forms.json");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let cases = v["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 14);
        for c in cases {
            let ctx = &c["context"];
            let level = match ctx["capability"].as_str().unwrap() {
                "full" => Level::Full,
                "transport" => Level::Transport,
                "unavailable" => Level::Unavailable,
                other => panic!("{other}"),
            };
            let now = c["now"].as_object().map(|n| NowPlaying {
                app_id: n["app_id"].as_str().map(str::to_owned),
                playing: Some(true),
                title: n["title"].as_str().map(str::to_owned),
                artist: n.get("artist").and_then(Value::as_str).map(str::to_owned),
                album: None,
                timeline: n
                    .get("duration_ms")
                    .and_then(Value::as_u64)
                    .map(|d| Timeline {
                        duration_ms: d,
                        position_ms: 0,
                        at_unix_ms: 0,
                        rate: 1.0,
                    }),
                artwork: (n["artwork"] == true).then(|| Artwork {
                    id: "a".into(),
                    mime: None,
                    bytes: vec![1u8].into(),
                }),
                // the helper refused: presence only
                metadata: level != Level::Transport,
                can: None,
            });
            let art = match &now {
                Some(n) if n.artwork.is_some() => {
                    if c["now"]["art_on_device"] == true {
                        Art::OnCard
                    } else {
                        Art::Pending
                    }
                }
                _ => Art::None,
            };
            let input = FormInput {
                enabled: ctx["enabled"] == true,
                locked: matches!(ctx["user"].as_str(), Some("locked" | "suspending")),
                level: Some(level),
                now: now.as_ref(),
                excluded: ctx["excluded"] == true,
                artwork_config: ctx["artwork_config"] == true,
                art,
            };
            let (form, why) = choose(&input);
            assert_eq!(form.as_str(), c["form"].as_str().unwrap(), "{}", c["name"]);
            assert_eq!(why, c["why"].as_str(), "{}", c["name"]);
        }
    }

    #[test]
    fn the_upload_giving_up_is_artwork_failed() {
        let now = NowPlaying {
            title: Some("T".into()),
            metadata: true,
            ..NowPlaying::presence("x")
        };
        let i = FormInput {
            enabled: true,
            locked: false,
            level: None,
            now: Some(&now),
            excluded: false,
            artwork_config: true,
            art: Art::Failed,
        };
        assert_eq!(choose(&i), (Form::NoArtwork, Some("artwork_failed")));
    }
}
