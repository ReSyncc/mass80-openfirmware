//! The `theme` section provider (`docs/contracts/profiles/README.md` "Seams", service): the
//! section bytes for the next snapshot, and the profile part for `profile.export` /
//! `profile.import` (`docs/contracts/theme/README.md` "Profile part").

use std::sync::Arc;

use serde_json::Value;

use super::section::MAX_BYTES;
use super::Inner;
use crate::features::profile::{SectionContent, SectionError, SectionProvider};

/// Registered with the profile feature at start.
#[derive(Debug)]
pub(super) struct ThemeSectionProvider(pub(super) Arc<Inner>);

impl SectionProvider for ThemeSectionProvider {
    fn name(&self) -> &'static str {
        "theme"
    }

    fn max_bytes(&self) -> usize {
        MAX_BYTES
    }

    /// The current section, encoded at every change, plus the wallpaper keys of the active scope and
    /// their files as assets (imaging seam S2; never blocks: bytes and keys in memory). Every profile
    /// carries a theme section, so never `None`.
    fn build(&self) -> Result<Option<SectionContent>, SectionError> {
        Ok(Some(self.0.section_content()))
    }

    fn export(&self) -> Result<Option<Value>, SectionError> {
        Ok(Some(self.0.export_part()))
    }

    fn check_import(&self, part: Option<&Value>) -> Result<(), SectionError> {
        self.0.check_part(part).map_err(SectionError)
    }

    fn apply_import(&self, part: Option<&Value>) -> Result<(), SectionError> {
        self.0.apply_part(part).map_err(SectionError)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use m80_ipc::api::theme::Scope;
    use serde_json::Value as Json;

    use super::super::store::ThemeSection;
    use super::super::ThemeFeature;
    use super::*;
    use crate::features::imaging::{WallpaperKeys, WallpaperSource, Wallpapers};
    use crate::features::profile::SectionAsset;

    fn fixture(rel: &str) -> Json {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").join(rel);
        serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
    }

    fn bytes(v: &Json) -> Vec<u8> {
        m80_proto::from_hex(v.as_str().unwrap()).unwrap()
    }

    /// The imaging contract's two-entry example, for the global scope and graphite's starter.
    struct Example(Json);

    impl WallpaperSource for Example {
        fn keys(&self, scope: Scope, default_wallpaper: Option<&str>) -> WallpaperKeys {
            assert_eq!((scope, default_wallpaper), (Scope::Global, Some("contour")));
            let wp: Vec<[u8; 32]> = self.0["wp"]
                .as_array()
                .unwrap()
                .iter()
                .map(|h| bytes(h).try_into().unwrap())
                .collect();
            let assets = wp
                .iter()
                .map(|h| SectionAsset {
                    remote: format!("/cache/wallpapers/{}", m80_proto::to_hex(h)),
                    sha256: *h,
                    size: 460_812,
                    local: PathBuf::from("/nonexistent"),
                })
                .collect();
            WallpaperKeys {
                wp,
                rotate_s: self.0["rotate_s"].as_u64().unwrap() as u32,
                assets,
            }
        }
    }

    /// Theme amendment T1: with the imaging seam's stub the section is the theme's own; with a source,
    /// `build()` adds its keys and assets (`section_theme_wp.json`).
    #[test]
    fn build_adds_the_wallpaper_keys_of_the_imaging_seam() {
        let dir = tempfile::tempdir().unwrap();
        let f = ThemeFeature::new(dir.path().to_path_buf(), "local".into(), ThemeSection::default());
        let p = f.section_provider();
        let graphite = bytes(&fixture("docs/contracts/theme/fixtures/section_graphite.json")["cbor_hex"]);
        let own = SectionContent {
            bytes: graphite.clone(),
            assets: vec![],
        };
        assert_eq!(p.build().unwrap(), Some(own.clone()), "no imaging feature");
        let w = Arc::new(Wallpapers::new());
        f.inner.wallpapers.set(w.clone()).unwrap();
        assert_eq!(p.build().unwrap(), Some(own), "the imaging stub: no source");

        let example = fixture("docs/contracts/imaging/fixtures/section_theme_wp.json");
        w.set(Arc::new(Example(example.clone()))).unwrap();
        let c = p.build().unwrap().unwrap();
        assert_eq!(c.bytes, bytes(&example["cbor_hex"]));
        assert_eq!(c.assets.len(), 2);
        assert_eq!(f.section_bytes(), c.bytes);
    }
}
