//! macOS FFI for the GPU sources — the only `unsafe` code they use. Safe wrappers over:
//!
//! * the IOKit registry: [`Accelerator`] (`IOAccelerator` services, their `PerformanceStatistics`
//!   dictionary and the `VRAM,totalMB` property of their PCI device);
//! * IOReport, a private library (`/usr/lib/libIOReport.dylib`) opened with `dlopen` at run time —
//!   no link-time dependency, so its absence just disables the Apple Silicon utilisation:
//!   [`GpuResidency`] subscribes to `GPU Stats` / `GPU Performance States` and returns the
//!   `GPUPH` state residencies;
//! * CoreFoundation → Rust conversion that keeps only well-typed values (numbers / strings), so
//!   malformed OS data cannot reach the rest of the code as anything but "missing".
//!
//! Everything returned is plain Rust data; CF objects never leave this module.

use std::ffi::{c_void, CStr};
use std::ptr::{self, NonNull};
use std::sync::OnceLock;

use objc2_core_foundation::{
    CFArray, CFDictionary, CFMutableDictionary, CFNumber, CFRetained, CFString, CFType,
};
use objc2_io_kit::{
    io_iterator_t, io_registry_entry_t, kIORegistryIterateParents, kIORegistryIterateRecursively,
    kIOServicePlane, IOIteratorNext, IOObjectCopyClass, IOObjectRelease,
    IORegistryEntryCreateCFProperty, IORegistryEntrySearchCFProperty,
    IOServiceGetMatchingServices, IOServiceMatching,
};

use super::perfstats::Props;
use super::residency::Residencies;

/// `kIOMainPortDefault` (`MACH_PORT_NULL` selects the default main port).
const MAIN_PORT_DEFAULT: u32 = 0;

/// A CF number as `f64` (integers first, so 64-bit counters stay exact up to 2^53); `None` for
/// anything that is not a number or does not convert losslessly.
fn number(v: &CFType) -> Option<f64> {
    let n = v.downcast_ref::<CFNumber>()?;
    n.as_i64().map(|i| i as f64).or_else(|| n.as_f64())
}

/// The numeric entries of a dictionary with string keys; other entries are skipped.
fn numbers(d: &CFDictionary) -> Props {
    // SAFETY: dictionaries from IOKit, IOReport and property lists hold CF objects as keys and
    // values (standard CFType callbacks); we only use them as `CFType` and check every type before
    // use. We hold a reference to the dictionary and nobody mutates it while we read.
    let d = unsafe { d.cast_unchecked::<CFType, CFType>() };
    let (keys, values) = d.to_vecs();
    keys.iter()
        .zip(&values)
        .filter_map(|(k, v)| Some((k.downcast_ref::<CFString>()?.to_string(), number(v)?)))
        .collect()
}

/// An `IOAccelerator` service (one per GPU).
#[derive(Debug)]
pub(super) struct Accelerator {
    entry: io_registry_entry_t,
    class: String,
}

impl Drop for Accelerator {
    fn drop(&mut self) {
        IOObjectRelease(self.entry);
    }
}

impl Accelerator {
    /// Every registered accelerator, in registry order; empty on any failure.
    pub(super) fn all() -> Vec<Accelerator> {
        // SAFETY: a valid NUL-terminated class name.
        let Some(matching) = (unsafe { IOServiceMatching(c"IOAccelerator".as_ptr()) }) else {
            return Vec::new();
        };
        let mut iter: io_iterator_t = 0;
        // SAFETY: the call consumes the extra reference passed to it (the wrapper hands it over);
        // `iter` is a valid out pointer.
        let kr = unsafe {
            IOServiceGetMatchingServices(
                MAIN_PORT_DEFAULT,
                Some(CFRetained::<CFDictionary>::from(&*matching)),
                &mut iter,
            )
        };
        if kr != 0 || iter == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        // Bounded: a registry iterator cannot be endless, but malformed state must not hang us.
        for _ in 0..64 {
            let entry = IOIteratorNext(iter);
            if entry == 0 {
                break;
            }
            let class = IOObjectCopyClass(entry)
                .map(|c| c.to_string())
                .unwrap_or_default();
            out.push(Accelerator { entry, class });
        }
        IOObjectRelease(iter);
        out
    }

    /// IOKit class name (e.g. `AGXAcceleratorG13X`, `AMDRadeonX6000_AMDNavi14GraphicsAccelerator`).
    pub(super) fn class(&self) -> &str {
        &self.class
    }

    /// The numeric entries of the `PerformanceStatistics` property.
    pub(super) fn perf_stats(&self) -> Option<Props> {
        let key = CFString::from_static_str("PerformanceStatistics");
        // SAFETY: `entry` is a registry entry we hold a reference to; the result is +1 (Create
        // rule) and owned by the returned `CFRetained`.
        let v = unsafe { IORegistryEntryCreateCFProperty(self.entry, Some(&key), None, 0) }?;
        Some(numbers(v.downcast_ref::<CFDictionary>()?))
    }

    /// `VRAM,totalMB` of the accelerator or its parents (the PCI device of a discrete GPU).
    pub(super) fn vram_total_mb(&self) -> Option<f64> {
        let key = CFString::from_static_str("VRAM,totalMB");
        // SAFETY: as in `perf_stats`; the plane name is a valid NUL-terminated string that IOKit
        // only reads.
        let v = unsafe {
            IORegistryEntrySearchCFProperty(
                self.entry,
                kIOServicePlane.as_ptr() as *mut _,
                Some(&key),
                None,
                kIORegistryIterateRecursively | kIORegistryIterateParents,
            )
        }?;
        number(&v)
    }
}

// IOReport (private; prototypes as used by `powermetrics`-like tools, e.g. macmon, asitop).
type CopyChannelsInGroupFn =
    unsafe extern "C" fn(*const CFString, *const CFString, u64, u64, u64) -> *mut CFMutableDictionary;
type CreateSubscriptionFn = unsafe extern "C" fn(
    *const c_void,
    *mut CFMutableDictionary,
    *mut *mut CFMutableDictionary,
    u64,
    *const CFType,
) -> *mut CFType;
type CreateSamplesFn =
    unsafe extern "C" fn(*const CFType, *mut CFMutableDictionary, *const CFType) -> *mut CFDictionary;
type ChannelStringFn = unsafe extern "C" fn(*const CFDictionary) -> *const CFString;
type ChannelIntFn = unsafe extern "C" fn(*const CFDictionary) -> i32;
type StateNameFn = unsafe extern "C" fn(*const CFDictionary, i32) -> *const CFString;
type StateResidencyFn = unsafe extern "C" fn(*const CFDictionary, i32) -> i64;

/// `kIOReportFormatState`.
const FORMAT_STATE: i32 = 2;
const GROUP: &str = "GPU Stats";
const SUBGROUP: &str = "GPU Performance States";
const CHANNEL: &str = "GPUPH";
/// More states than any chip reports; a larger count means malformed data.
const MAX_STATES: i32 = 64;

#[derive(Debug, Clone, Copy)]
struct IoReport {
    copy_channels_in_group: CopyChannelsInGroupFn,
    create_subscription: CreateSubscriptionFn,
    create_samples: CreateSamplesFn,
    channel_group: ChannelStringFn,
    channel_subgroup: ChannelStringFn,
    channel_name: ChannelStringFn,
    channel_format: ChannelIntFn,
    state_count: ChannelIntFn,
    state_name: StateNameFn,
    state_residency: StateResidencyFn,
}

impl IoReport {
    /// The library, loaded once per process (never unloaded); `None` if it or a symbol is missing.
    fn get() -> Option<IoReport> {
        static LIB: OnceLock<Option<IoReport>> = OnceLock::new();
        *LIB.get_or_init(IoReport::load)
    }

    fn load() -> Option<IoReport> {
        // SAFETY: valid NUL-terminated path; a system library from the dyld shared cache whose
        // initialisers are those of any IOKit client.
        let lib = unsafe {
            libc::dlopen(
                c"/usr/lib/libIOReport.dylib".as_ptr(),
                libc::RTLD_NOW | libc::RTLD_LOCAL,
            )
        };
        if lib.is_null() {
            return None;
        }
        let sym = |name: &CStr| -> Option<NonNull<c_void>> {
            // SAFETY: `lib` is a live handle (never closed), `name` is NUL-terminated.
            NonNull::new(unsafe { libc::dlsym(lib, name.as_ptr()) })
        };
        // SAFETY (each transmute): the symbol is the IOReport function of that name; the function
        // pointer types above match its C prototype.
        unsafe {
            Some(IoReport {
                copy_channels_in_group: std::mem::transmute::<NonNull<c_void>, CopyChannelsInGroupFn>(sym(c"IOReportCopyChannelsInGroup")?),
                create_subscription: std::mem::transmute::<NonNull<c_void>, CreateSubscriptionFn>(sym(c"IOReportCreateSubscription")?),
                create_samples: std::mem::transmute::<NonNull<c_void>, CreateSamplesFn>(sym(c"IOReportCreateSamples")?),
                channel_group: std::mem::transmute::<NonNull<c_void>, ChannelStringFn>(sym(c"IOReportChannelGetGroup")?),
                channel_subgroup: std::mem::transmute::<NonNull<c_void>, ChannelStringFn>(sym(c"IOReportChannelGetSubGroup")?),
                channel_name: std::mem::transmute::<NonNull<c_void>, ChannelStringFn>(sym(c"IOReportChannelGetChannelName")?),
                channel_format: std::mem::transmute::<NonNull<c_void>, ChannelIntFn>(sym(c"IOReportChannelGetFormat")?),
                state_count: std::mem::transmute::<NonNull<c_void>, ChannelIntFn>(sym(c"IOReportStateGetCount")?),
                state_name: std::mem::transmute::<NonNull<c_void>, StateNameFn>(sym(c"IOReportStateGetNameForIndex")?),
                state_residency: std::mem::transmute::<NonNull<c_void>, StateResidencyFn>(sym(c"IOReportStateGetResidency")?),
            })
        }
    }
}

/// A "Get"-rule (+0) CF string owned by a container that outlives the call → `String`.
///
/// # Safety
///
/// `p` is null or points to a live `CFString`.
unsafe fn borrowed_string(p: *const CFString) -> Option<String> {
    // SAFETY: guaranteed by the caller.
    unsafe { p.as_ref() }.map(|s| s.to_string())
}

/// IOReport subscription to the GPU power-state residency channel (`GPUPH`).
#[derive(Debug)]
pub(super) struct GpuResidency {
    lib: IoReport,
    subscription: CFRetained<CFType>,
    channels: CFRetained<CFMutableDictionary>,
}

// SAFETY: CF objects are reference counted atomically and may be used from any thread; the
// subscription and its channel dictionary are only used through `&mut self`, one thread at a time.
unsafe impl Send for GpuResidency {}

impl GpuResidency {
    /// Subscribes; `None` if IOReport or the channel is not available.
    pub(super) fn open() -> Option<GpuResidency> {
        let lib = IoReport::get()?;
        let group = CFString::from_static_str(GROUP);
        let subgroup = CFString::from_static_str(SUBGROUP);
        // SAFETY: valid CF strings; returns a +1 dictionary (Copy rule) or null.
        let wanted = NonNull::new(unsafe {
            (lib.copy_channels_in_group)(&*group, &*subgroup, 0, 0, 0)
        })?;
        // SAFETY: +1 reference, now owned.
        let wanted = unsafe { CFRetained::from_raw(wanted) };
        let mut channels: *mut CFMutableDictionary = ptr::null_mut();
        // SAFETY: `wanted` is a channel dictionary from IOReport; `channels` is a valid out
        // pointer that receives a +1 dictionary; the subscription is returned +1 or null.
        let sub = unsafe {
            (lib.create_subscription)(
                ptr::null(),
                CFRetained::as_ptr(&wanted).as_ptr(),
                &mut channels,
                0,
                ptr::null(),
            )
        };
        // SAFETY: both are +1 references (Create rule) when non-null, now owned.
        let channels = NonNull::new(channels).map(|p| unsafe { CFRetained::from_raw(p) });
        let subscription = NonNull::new(sub).map(|p| unsafe { CFRetained::from_raw(p) })?;
        let mut me = GpuResidency {
            lib,
            subscription,
            channels: channels?,
        };
        me.sample()?;
        Some(me)
    }

    /// The `GPUPH` channel's cumulative residencies; `None` if the sample or channel is missing
    /// or malformed.
    pub(super) fn sample(&mut self) -> Option<Residencies> {
        // SAFETY: subscription and channel dictionary from `IOReportCreateSubscription`; returns
        // a +1 dictionary or null.
        let raw = NonNull::new(unsafe {
            (self.lib.create_samples)(
                CFRetained::as_ptr(&self.subscription).as_ptr(),
                CFRetained::as_ptr(&self.channels).as_ptr(),
                ptr::null(),
            )
        })?;
        // SAFETY: +1 reference, now owned (released on return).
        let samples: CFRetained<CFDictionary> = unsafe { CFRetained::from_raw(raw) };
        // SAFETY: an IOReport sample is a dictionary of CF objects keyed by CF strings.
        let samples = unsafe { samples.cast_unchecked::<CFString, CFType>() };
        let items = samples.get(&CFString::from_static_str("IOReportChannels"))?;
        let items = items.downcast_ref::<CFArray>()?;
        // SAFETY: the array holds CF objects; each is type-checked below.
        let items = unsafe { items.cast_unchecked::<CFType>() };
        items.iter().find_map(|item| {
            let item = item.downcast_ref::<CFDictionary>()?;
            self.gpuph_states(item)
        })
    }

    fn gpuph_states(&self, item: &CFDictionary) -> Option<Residencies> {
        let l = self.lib;
        // SAFETY (all calls below): `item` is a live channel dictionary of the sample we hold;
        // the string getters follow the Get rule (+0, owned by `item`) and are copied at once.
        unsafe {
            if borrowed_string((l.channel_group)(item))? != GROUP
                || borrowed_string((l.channel_subgroup)(item))? != SUBGROUP
                || borrowed_string((l.channel_name)(item))? != CHANNEL
                || (l.channel_format)(item) != FORMAT_STATE
            {
                return None;
            }
            let n = (l.state_count)(item);
            if !(1..=MAX_STATES).contains(&n) {
                return None;
            }
            (0..n)
                .map(|i| Some((borrowed_string((l.state_name)(item, i))?, (l.state_residency)(item, i))))
                .collect()
        }
    }
}

/// Test helper: an XML property list fixture → the numeric entries of its top-level dictionary,
/// through the same conversion as live data.
#[cfg(test)]
pub(super) fn plist_numbers(xml: &[u8]) -> Option<Props> {
    use objc2_core_foundation::{CFData, CFPropertyListCreateWithData};
    let data = CFData::from_bytes(xml);
    // SAFETY: valid data object; null format/error out pointers are allowed.
    let plist = unsafe {
        CFPropertyListCreateWithData(None, Some(&data), 0, ptr::null_mut(), ptr::null_mut())
    }?;
    Some(numbers(plist.downcast_ref::<CFDictionary>()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::stats::source::gpu::perfstats::props_from_json;

    #[test]
    fn recorded_plists_convert_like_their_json() {
        for (plist, json) in [
            (
                &include_bytes!("fixtures/m1max_perfstats_idle.plist")[..],
                include_str!("fixtures/m1max_perfstats_idle.json"),
            ),
            (
                &include_bytes!("fixtures/m1max_perfstats_load.plist")[..],
                include_str!("fixtures/m1max_perfstats_load.json"),
            ),
        ] {
            let p = plist_numbers(plist).expect("plist parses");
            assert_eq!(p, props_from_json(json));
            assert!(p.contains_key("In use system memory"));
        }
    }

    #[test]
    fn malformed_plist_keeps_only_numbers() {
        let p = plist_numbers(include_bytes!("fixtures/malformed_perfstats.plist")).unwrap();
        let keys: Vec<&str> = p.keys().map(String::as_str).collect();
        // Strings, dictionaries, arrays, booleans, dates and data are dropped; numbers (even
        // nonsensical ones) are passed on for the normalisers to reject.
        for k in [
            "Device Utilization %",
            "In use system memory",
            "Alloc system memory",
            "recoveryCount",
            "lastRecoveryTime",
            "TiledSceneBytes",
        ] {
            assert!(!keys.contains(&k), "{k} kept: {p:?}");
        }
        assert_eq!(p.get("GPU Activity(%)"), Some(&-5.5));
        assert_eq!(p.get("Temperature(C)"), Some(&255.0));
        assert_eq!(p.get("vramUsedBytes"), Some(&-1.0));
        assert_eq!(p.get("Fan Speed(%)"), Some(&12.5));
        let s = super::super::perfstats::accelerator_sample(&p, None);
        assert_eq!(s, super::super::GpuSample::default(), "{p:?}");
        assert_eq!(plist_numbers(b"not a plist"), None);
        assert_eq!(plist_numbers(b"<plist><array/></plist>"), None);
    }

    #[test]
    fn live_registry_reads_never_panic() {
        for a in Accelerator::all() {
            let _ = (a.class(), a.perf_stats(), a.vram_total_mb());
        }
        if let Some(mut r) = GpuResidency::open() {
            let s = r.sample().expect("second sample");
            assert!(s.iter().any(|(n, _)| n == "OFF"), "{s:?}");
        }
    }
}
