//! The six starter wallpapers (README "Wallpapers on the computer" Starters): the PNGs of
//! `design/assets/wallpapers/`, embedded at build time, in `wallpapers.json` order with its names, and
//! their device files.
//!
//! Processing a starter (`m80_image::wallpaper(png, None)`) depends only on the embedded bytes and the
//! pipeline's version, so it is done once per process ([`processed`]) and every service of the process
//! (one in the service binary, many in tests) shares the result; each service then writes the files into
//! its own store.

use std::sync::{Arc, OnceLock};

use m80_image::DeviceImage;
use serde::Deserialize;

/// `design/assets/wallpapers/wallpapers.json`.
const LIST: &[u8] = include_bytes!("../../../../../../design/assets/wallpapers/wallpapers.json");

/// The embedded pictures, by id.
const PNGS: [(&str, &[u8]); 6] = [
    (
        "contour",
        include_bytes!("../../../../../../design/assets/wallpapers/contour.png"),
    ),
    (
        "phase",
        include_bytes!("../../../../../../design/assets/wallpapers/phase.png"),
    ),
    (
        "orbit",
        include_bytes!("../../../../../../design/assets/wallpapers/orbit.png"),
    ),
    (
        "tide",
        include_bytes!("../../../../../../design/assets/wallpapers/tide.png"),
    ),
    (
        "fold",
        include_bytes!("../../../../../../design/assets/wallpapers/fold.png"),
    ),
    (
        "lanes",
        include_bytes!("../../../../../../design/assets/wallpapers/lanes.png"),
    ),
];

/// One starter: its id, name and source picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Starter {
    /// `contour` …
    pub id: String,
    /// `Contour` …
    pub name: String,
    /// The 480 x 480 PNG.
    pub png: &'static [u8],
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: String,
}

/// The starters in `wallpapers.json` order (an entry without an embedded picture is left out).
pub fn starters() -> &'static [Starter] {
    static S: OnceLock<Vec<Starter>> = OnceLock::new();
    S.get_or_init(|| {
        let list: Vec<Entry> = serde_json::from_slice(LIST).unwrap_or_else(|e| {
            tracing::error!(error = %e, "wallpapers.json is not readable; no starters");
            vec![]
        });
        list.into_iter()
            .filter_map(|e| {
                let png = PNGS.iter().find(|(id, _)| *id == e.id)?.1;
                Some(Starter {
                    id: e.id,
                    name: e.name,
                    png,
                })
            })
            .collect()
    })
}

/// Whether `id` names a starter.
pub fn is_starter(id: &str) -> bool {
    starters().iter().any(|s| s.id == id)
}

/// A starter's device file.
#[derive(Debug, Clone)]
pub struct Processed {
    /// The starter's id.
    pub id: String,
    /// `m80_image::wallpaper(png, None)`; None if the pipeline refused the picture (logged; never
    /// expected for the embedded files).
    pub file: Option<Arc<DeviceImage>>,
}

/// Every starter processed (once per process; blocks the caller for the first call: run it off the
/// controller task).
pub fn processed() -> &'static [Processed] {
    static P: OnceLock<Vec<Processed>> = OnceLock::new();
    P.get_or_init(|| {
        starters()
            .iter()
            .map(|s| Processed {
                id: s.id.clone(),
                file: match m80_image::wallpaper(s.png, None) {
                    Ok((file, leg)) => {
                        tracing::debug!(id = %s.id, k = leg.k, contrast = leg.contrast, "starter processed");
                        Some(Arc::new(file))
                    }
                    Err(e) => {
                        tracing::error!(id = %s.id, error = %e, "starter wallpaper not processed");
                        None
                    }
                },
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_starters_follow_wallpapers_json() {
        let ids: Vec<&str> = starters().iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["contour", "phase", "orbit", "tide", "fold", "lanes"]);
        let names: Vec<&str> = starters().iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Contour", "Phase", "Orbit", "Tide", "Fold", "Lanes"]);
        assert!(is_starter("orbit") && !is_starter("dunes") && !is_starter("0123456789abcdef"));
        for s in starters() {
            let p = m80_image::probe(s.png, &m80_image::Limits::PICTURE).unwrap();
            assert_eq!((p.w, p.h), (480, 480), "{}", s.id);
        }
    }
}
