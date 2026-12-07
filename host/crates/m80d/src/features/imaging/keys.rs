//! Wallpaper keys for the theme section: a service seam of the imaging feature
//! (`docs/contracts/imaging/README.md` "Seams" S2, "The theme section keys"). Owner: imaging-host;
//! consumer: the theme feature's section provider, which adds `wp` / `wp_rotate_s` and their assets
//! to `theme.cbor` from [`Wallpapers::keys`] for the active scope and the effective theme's
//! `default-wallpaper` (theme amendment T1).
//!
//! The imaging feature sets its source at start (its slots and store, `model::State::keys`): until
//! then, and in a service without the imaging feature, the keys are empty and every theme section is
//! the theme's own, byte for byte.

use std::sync::OnceLock;

use m80_ipc::api::theme::Scope;

use crate::features::profile::SectionAsset;

/// The wallpaper keys of `theme.cbor` for one scope (README "The theme section keys").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WallpaperKeys {
    /// `wp`: SHA-256 of each device file, rotation order, at most 64. Empty: no `wp` key.
    pub wp: Vec<[u8; 32]>,
    /// `wp_rotate_s`; 0 (or an empty `wp`): no key.
    pub rotate_s: u32,
    /// One asset per distinct `wp` entry (`/cache/wallpapers/<hex>`, 460,812 bytes, the stored file).
    pub assets: Vec<SectionAsset>,
}

/// Where the wallpaper keys come from (the imaging feature's slots and store).
pub trait WallpaperSource: Send + Sync + 'static {
    /// The keys of `scope`, given the effective theme's `default-wallpaper`. In memory: never blocks, never fails.
    fn keys(&self, scope: Scope, default_wallpaper: Option<&str>) -> WallpaperKeys;
}

/// The imaging feature's registry; exists from the feature's build on, filled at its start.
pub struct Wallpapers {
    source: OnceLock<std::sync::Arc<dyn WallpaperSource>>,
}

impl std::fmt::Debug for Wallpapers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wallpapers")
            .field("source", &self.source.get().is_some())
            .finish()
    }
}

impl Wallpapers {
    /// No source yet (the imaging feature's build).
    pub(crate) fn new() -> Wallpapers {
        Wallpapers {
            source: OnceLock::new(),
        }
    }

    /// Sets the source (once; Err if already set).
    pub fn set(&self, source: std::sync::Arc<dyn WallpaperSource>) -> Result<(), String> {
        self.source
            .set(source)
            .map_err(|_| "the wallpaper source is already set".to_string())
    }

    /// The keys, or the empty keys while no source is set.
    pub fn keys(&self, scope: Scope, default_wallpaper: Option<&str>) -> WallpaperKeys {
        self.source
            .get()
            .map(|s| s.keys(scope, default_wallpaper))
            .unwrap_or_default()
    }
}

/// The imaging feature's registry, or None if the imaging feature is not part of this service.
pub fn wallpapers(h: &crate::service::ServiceHandle) -> Option<std::sync::Arc<Wallpapers>> {
    h.feature::<super::ImagingFeature>()
        .map(|f| f.wallpapers.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct Two;
    impl WallpaperSource for Two {
        fn keys(&self, scope: Scope, default_wallpaper: Option<&str>) -> WallpaperKeys {
            WallpaperKeys {
                wp: match default_wallpaper {
                    Some(_) => vec![[1; 32]],
                    None => vec![[1; 32], [2; 32]],
                },
                rotate_s: if scope == Scope::Global { 3600 } else { 0 },
                assets: vec![],
            }
        }
    }

    #[test]
    fn empty_until_a_source_is_set_then_its_keys() {
        let w = Wallpapers::new();
        assert_eq!(w.keys(Scope::Global, Some("contour")), WallpaperKeys::default());
        w.set(Arc::new(Two)).unwrap();
        assert!(w.set(Arc::new(Two)).is_err(), "set once");
        let k = w.keys(Scope::Global, None);
        assert_eq!((k.wp.len(), k.rotate_s), (2, 3600));
        let k = w.keys(Scope::ThisComputer, Some("orbit"));
        assert_eq!((k.wp.len(), k.rotate_s), (1, 0));
    }
}
