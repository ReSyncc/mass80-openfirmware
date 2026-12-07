//! The Home layout for media-host: a service seam of the home feature
//! (`docs/contracts/home/README.md` "Seams" H2). Owner: home-host; consumers: media-host (`media`:
//! whether media is read and shown at all), sound-host (`sound`, `sound_level`: the sound contract's
//! amendment of H2) and the stats layout contract (`stat_keys`, request G2).
//!
//! The home feature keeps the layout in force in a `watch` ([`super::store::Store`]): [`layout`]
//! returns a receiver of it, which sees the layout loaded from `[home]` at start and every change
//! after (`home.set`, a profile import), and nothing else: setting the current values again does
//! not wake it. Tests of a consumer may inject their own receiver instead (media-host's
//! `HomeLayoutWatch`).
//!
//! 12- or 24-hour time is not here: it is the keyboard's own setting `clock.h12` (clock contract N1).

/// One strip (v1: kind "stats").
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Widget {
    /// The strip's kind ("stats").
    pub kind: String,
    /// Its values: stat ids (`docs/contracts/gaps1/` "Stat ids"), three per strip.
    pub keys: Vec<String>,
}

/// This computer's Home layout (consumers build it with `..Default::default()`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeLayout {
    /// The media widget (and reading media) on this computer.
    pub media: bool,
    /// The strips, in order.
    pub widgets: Vec<Widget>,
    /// The sound controls on Home and reading the computer's sound (`docs/contracts/sound/`).
    pub sound: bool,
    /// The keyboard's level bar for volume changes made elsewhere.
    pub sound_level: bool,
}

impl Default for HomeLayout {
    /// Media on, no strips (decision H5); sound and the level bar on.
    fn default() -> Self {
        HomeLayout {
            media: true,
            widgets: Vec::new(),
            sound: true,
            sound_level: true,
        }
    }
}

impl HomeLayout {
    /// The distinct stat keys the strips show, in first-use order (e.g. ["cpu", "mem", "cpu_temp"]).
    pub fn stat_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = Vec::new();
        for k in self
            .widgets
            .iter()
            .filter(|w| w.kind == "stats")
            .flat_map(|w| &w.keys)
        {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
        keys
    }
}

/// The current layout, updated on every change; None if the home feature is not part of this service.
pub fn layout(
    h: &crate::service::ServiceHandle,
) -> Option<tokio::sync::watch::Receiver<HomeLayout>> {
    h.feature::<super::HomeFeature>()
        .map(|f| f.store().subscribe())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(keys: &[&str]) -> Widget {
        Widget {
            kind: "stats".into(),
            keys: keys.iter().map(|k| (*k).to_string()).collect(),
        }
    }

    #[test]
    fn default_and_stat_keys() {
        let d = HomeLayout::default();
        assert_eq!((d.media, d.widgets.len()), (true, 0));
        assert!(d.sound && d.sound_level);
        assert!(d.stat_keys().is_empty());
        let l = HomeLayout {
            widgets: vec![strip(&["cpu", "mem", "cpu_temp"]), strip(&["mem", "cpu", "gpu"])],
            ..HomeLayout::default()
        };
        assert_eq!(l.stat_keys(), ["cpu", "mem", "cpu_temp", "gpu"]);
    }
}
