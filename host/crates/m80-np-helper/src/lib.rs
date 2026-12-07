//! m80-np-helper: the macOS now-playing read helper (`docs/contracts/media/README.md` "The helper"),
//! owned by media-host. `build.rs` compiles `objc/np_helper.m` with the system `clang` (macOS targets
//! only, universal arm64 / arm64e / x86_64) and this crate embeds the `np_helper.dylib` that m80d
//! writes to `<data dir>/media/np_helper.dylib` at start and `/usr/bin/perl` loads (the loader calls
//! the exported `m80np_xs`). It reads MediaRemote's now-playing notifications and writes the line
//! protocol v1 to its stdout; it sends nothing anywhere else and exits with its parent.
//!
//! This crate only builds and embeds the library; nothing here runs it.

/// The helper library's bytes on macOS; `None` elsewhere.
pub fn dylib() -> Option<&'static [u8]> {
    imp::dylib()
}

#[cfg(target_os = "macos")]
mod imp {
    static DYLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/np_helper.dylib"));

    pub fn dylib() -> Option<&'static [u8]> {
        Some(DYLIB)
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub fn dylib() -> Option<&'static [u8]> {
        None
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    #[test]
    fn a_universal_library_exporting_the_entry_point() {
        let d = super::dylib().expect("built on macOS");
        // fat Mach-O (big-endian magic), three slices
        assert_eq!(&d[..4], &[0xca, 0xfe, 0xba, 0xbe]);
        assert_eq!(u32::from_be_bytes(d[4..8].try_into().unwrap()), 3);
        let cputypes: Vec<u32> = (0..3)
            .map(|i| u32::from_be_bytes(d[8 + 20 * i..12 + 20 * i].try_into().unwrap()))
            .collect();
        // CPU_TYPE_X86_64, CPU_TYPE_ARM64 (arm64 and arm64e share the type)
        assert_eq!(cputypes.iter().filter(|t| **t == 0x0100_0007).count(), 1);
        assert_eq!(cputypes.iter().filter(|t| **t == 0x0100_000c).count(), 2);
        let has = |needle: &[u8]| d.windows(needle.len()).any(|w| w == needle);
        assert!(has(b"_m80np_xs"), "the DynaLoader entry point is exported");
        assert!(has(b"MRMediaRemoteRegisterForNowPlayingNotifications"));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn no_helper_elsewhere() {
        assert!(super::dylib().is_none());
    }
}
