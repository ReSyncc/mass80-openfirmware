//! Windows FFI for the GPU source — the only `unsafe` code it uses. Safe wrappers over:
//!
//! * D3DKMT (`gdi32.dll`, WDDM 1.2+ / Windows 8+; no privileges needed for adapter-wide
//!   statistics): [`Adapter`] enumerates the GPUs (`D3DKMTEnumAdapters2`) and reads per-node
//!   running times and per-segment memory (`D3DKMTQueryStatistics`), plus vendor id and PCI address
//!   (`D3DKMTQueryAdapterInfo`).
//! * NVML (`nvml.dll`, installed with the NVIDIA driver), loaded at run time with
//!   `LoadLibraryExW` — no link-time dependency; absent on machines without an NVIDIA driver.
//!   [`Nvml`] reads GPU temperatures and PCI addresses.
//!
//! Compile-checked for `x86_64-pc-windows-msvc`; not run on Windows yet.

use std::ffi::{c_char, c_void, CStr};
use std::mem::size_of;
use std::ptr;

use ::windows::core::{PCSTR, PCWSTR};
use ::windows::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo, D3DKMTQueryStatistics,
    D3DKMT_ADAPTERADDRESS, D3DKMT_ADAPTERINFO, D3DKMT_ADAPTERTYPE, D3DKMT_CLOSEADAPTER,
    D3DKMT_ENUMADAPTERS2, D3DKMT_QUERYADAPTERINFO, D3DKMT_QUERYSTATISTICS,
    D3DKMT_QUERYSTATISTICS_ADAPTER, D3DKMT_QUERYSTATISTICS_NODE, D3DKMT_QUERYSTATISTICS_QUERY_NODE,
    D3DKMT_QUERYSTATISTICS_QUERY_SEGMENT, D3DKMT_QUERYSTATISTICS_SEGMENT,
    D3DKMT_QUERYSTATISTICS_TYPE, D3DKMT_QUERY_DEVICE_IDS, KMTQAITYPE_ADAPTERADDRESS,
    KMTQAITYPE_ADAPTERTYPE, KMTQAITYPE_PHYSICALADAPTERDEVICEIDS, KMTQUERYADAPTERINFOTYPE,
};
use ::windows::Win32::Foundation::{FreeLibrary, HMODULE, LUID, NTSTATUS};
use ::windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

use super::d3dkmt::{NvmlTemp, Segment};

/// Bounds on counts reported by the OS; more means malformed data.
const MAX_ADAPTERS: u32 = 32;
const MAX_NODES: u32 = 64;
const MAX_SEGMENTS: u32 = 64;
/// `D3DKMT_ADAPTERTYPE.SoftwareDevice` (bit 2): the Microsoft Basic Render Driver.
const ADAPTERTYPE_SOFTWARE: u32 = 1 << 2;

fn ok(st: NTSTATUS) -> bool {
    st.0 >= 0
}

/// A WDDM adapter (one GPU) opened by `D3DKMTEnumAdapters2`; closed on drop.
#[derive(Debug)]
pub(super) struct Adapter {
    handle: u32,
    luid: LUID,
    nodes: u32,
    segments: u32,
    /// PCI vendor id (0x10DE NVIDIA, 0x1002 AMD, 0x8086 Intel), if the driver reports it.
    pub(super) vendor_id: Option<u32>,
    /// PCI (bus, device) number, if the adapter is on PCI.
    pub(super) pci: Option<(u32, u32)>,
}

impl Drop for Adapter {
    fn drop(&mut self) {
        let close = D3DKMT_CLOSEADAPTER {
            hAdapter: self.handle,
        };
        // SAFETY: `handle` was opened by `D3DKMTEnumAdapters2` and is closed exactly once.
        let _ = unsafe { D3DKMTCloseAdapter(&close) };
    }
}

/// Every hardware adapter (software renderers skipped) that has engines; empty on any failure.
pub(super) fn adapters() -> Vec<Adapter> {
    let mut e = D3DKMT_ENUMADAPTERS2::default();
    // SAFETY: with a null `pAdapters` the call only writes the adapter count.
    if !ok(unsafe { D3DKMTEnumAdapters2(&mut e) }) {
        return Vec::new();
    }
    let n = e.NumAdapters.min(MAX_ADAPTERS);
    if n == 0 {
        return Vec::new();
    }
    let mut infos = vec![D3DKMT_ADAPTERINFO::default(); n as usize];
    e.NumAdapters = n;
    e.pAdapters = infos.as_mut_ptr();
    // SAFETY: `pAdapters` points to `NumAdapters` writable elements.
    if !ok(unsafe { D3DKMTEnumAdapters2(&mut e) }) {
        return Vec::new();
    }
    infos.truncate(e.NumAdapters.min(n) as usize);
    // Every handle is wrapped first, so all of them get closed, kept or not.
    let all: Vec<Adapter> = infos
        .iter()
        .map(|i| Adapter {
            handle: i.hAdapter,
            luid: i.AdapterLuid,
            nodes: 0,
            segments: 0,
            vendor_id: None,
            pci: None,
        })
        .collect();
    all.into_iter()
        .filter_map(|mut a| {
            if a.is_software() {
                return None;
            }
            let (nodes, segments) = a.statistics(D3DKMT_QUERYSTATISTICS_ADAPTER, |_| {}, |q| {
                // SAFETY: an ADAPTER query fills `AdapterInformation`.
                let info = unsafe { &q.QueryResult.AdapterInformation };
                (info.NodeCount, info.NbSegments)
            })?;
            a.nodes = nodes.min(MAX_NODES);
            a.segments = segments.min(MAX_SEGMENTS);
            a.vendor_id = a.device_vendor_id();
            a.pci = a.pci_address();
            (a.nodes > 0).then_some(a)
        })
        .collect()
}

impl Adapter {
    /// Packed LUID (identifies the adapter across re-enumerations).
    pub(super) fn luid(&self) -> u64 {
        (u64::from(self.luid.HighPart as u32) << 32) | u64::from(self.luid.LowPart)
    }

    /// Cumulative running time of each node, 100 ns units (`None` where the query failed).
    pub(super) fn node_running_times(&self) -> Vec<Option<i64>> {
        (0..self.nodes)
            .map(|id| {
                self.statistics(
                    D3DKMT_QUERYSTATISTICS_NODE,
                    |q| q.Anonymous.QueryNode = D3DKMT_QUERYSTATISTICS_QUERY_NODE { NodeId: id },
                    // SAFETY: a NODE query fills `NodeInformation`.
                    |q| unsafe { q.QueryResult.NodeInformation.GlobalInformation.RunningTime },
                )
            })
            .collect()
    }

    /// Memory segments (failed queries are skipped).
    pub(super) fn segments(&self) -> Vec<Segment> {
        (0..self.segments)
            .filter_map(|id| {
                self.statistics(
                    D3DKMT_QUERYSTATISTICS_SEGMENT,
                    |q| {
                        q.Anonymous.QuerySegment =
                            D3DKMT_QUERYSTATISTICS_QUERY_SEGMENT { SegmentId: id }
                    },
                    |q| {
                        // SAFETY: a SEGMENT query fills `SegmentInformation`.
                        let s = unsafe { &q.QueryResult.SegmentInformation };
                        Segment {
                            commit_limit: s.CommitLimit,
                            bytes_resident: s.BytesResident,
                            aperture: s.Aperture != 0,
                        }
                    },
                )
            })
            .collect()
    }

    /// One `D3DKMTQueryStatistics` call for this adapter: `fill` sets the query's id fields,
    /// `read` extracts the result.
    fn statistics<R>(
        &self,
        ty: D3DKMT_QUERYSTATISTICS_TYPE,
        fill: impl FnOnce(&mut D3DKMT_QUERYSTATISTICS),
        read: impl FnOnce(&D3DKMT_QUERYSTATISTICS) -> R,
    ) -> Option<R> {
        let mut q = D3DKMT_QUERYSTATISTICS {
            Type: ty,
            AdapterLuid: self.luid,
            ..Default::default()
        };
        fill(&mut q);
        let p: *mut D3DKMT_QUERYSTATISTICS = &mut q;
        // SAFETY: `p` points to a valid, writable query structure; the API writes its result
        // into `QueryResult` (its prototype says `const` but it is an in/out parameter).
        ok(unsafe { D3DKMTQueryStatistics(p.cast_const()) }).then(|| read(&q))
    }

    /// `D3DKMTQueryAdapterInfo` into a `T`.
    fn adapter_info<T>(&self, ty: KMTQUERYADAPTERINFOTYPE, init: T) -> Option<T> {
        let mut out = init;
        let mut q = D3DKMT_QUERYADAPTERINFO {
            hAdapter: self.handle,
            Type: ty,
            pPrivateDriverData: ptr::addr_of_mut!(out).cast::<c_void>(),
            PrivateDriverDataSize: size_of::<T>() as u32,
        };
        // SAFETY: the buffer is a live `T` of the size given, matching `ty`'s result type.
        ok(unsafe { D3DKMTQueryAdapterInfo(&mut q) }).then_some(out)
    }

    fn is_software(&self) -> bool {
        self.adapter_info(KMTQAITYPE_ADAPTERTYPE, D3DKMT_ADAPTERTYPE::default())
            // SAFETY: `Value` is the whole bitfield union as a plain integer.
            .is_some_and(|t| unsafe { t.Anonymous.Value } & ADAPTERTYPE_SOFTWARE != 0)
    }

    fn device_vendor_id(&self) -> Option<u32> {
        let ids = self.adapter_info(
            KMTQAITYPE_PHYSICALADAPTERDEVICEIDS,
            D3DKMT_QUERY_DEVICE_IDS::default(),
        )?;
        Some(ids.DeviceIds.VendorID).filter(|v| *v != 0)
    }

    fn pci_address(&self) -> Option<(u32, u32)> {
        let a = self.adapter_info(KMTQAITYPE_ADAPTERADDRESS, D3DKMT_ADAPTERADDRESS::default())?;
        // Non-PCI adapters report 0xFFFFFFFF.
        (a.BusNumber != u32::MAX).then_some((a.BusNumber, a.DeviceNumber))
    }
}

// NVML (nvml.h). Return code 0 = NVML_SUCCESS.
/// What `GetProcAddress` returns (`FARPROC` without the `Option`).
type Farproc = unsafe extern "system" fn() -> isize;
type NvmlDevice = *mut c_void;
type NvmlInitFn = unsafe extern "C" fn() -> i32;
type NvmlShutdownFn = unsafe extern "C" fn() -> i32;
type NvmlDeviceGetCountFn = unsafe extern "C" fn(*mut u32) -> i32;
type NvmlDeviceGetHandleByIndexFn = unsafe extern "C" fn(u32, *mut NvmlDevice) -> i32;
type NvmlDeviceGetTemperatureFn = unsafe extern "C" fn(NvmlDevice, u32, *mut u32) -> i32;
type NvmlDeviceGetPciInfoFn = unsafe extern "C" fn(NvmlDevice, *mut NvmlPciInfo) -> i32;

/// `nvmlPciInfo_t` (v3 layout; v2 has `bus`/`device` at the same offsets and is no larger).
#[repr(C)]
struct NvmlPciInfo {
    bus_id_legacy: [c_char; 16],
    domain: u32,
    bus: u32,
    device: u32,
    pci_device_id: u32,
    pci_sub_system_id: u32,
    bus_id: [c_char; 32],
}

/// `NVML_TEMPERATURE_GPU`.
const NVML_TEMPERATURE_GPU: u32 = 0;
const MAX_NVML_DEVICES: u32 = 64;

/// A loaded and initialised NVML; shut down and unloaded on drop.
#[derive(Debug)]
pub(super) struct Nvml {
    lib: HMODULE,
    shutdown: NvmlShutdownFn,
    get_temperature: NvmlDeviceGetTemperatureFn,
    /// Device handles (valid until shutdown) with their PCI (bus, device).
    devices: Vec<(NvmlDevice, Option<(u32, u32)>)>,
}

// SAFETY: NVML is thread-safe; the handles are only used through `&self` by one owner.
unsafe impl Send for Nvml {}

impl Drop for Nvml {
    fn drop(&mut self) {
        // SAFETY: NVML was initialised by `load`; the library stays loaded until after shutdown.
        unsafe {
            let _ = (self.shutdown)();
            let _ = FreeLibrary(self.lib);
        }
    }
}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain(std::iter::once(0)).collect()
}

impl Nvml {
    /// Loads `nvml.dll` (System32, then the NVSMI directory of older drivers) and initialises it;
    /// `None` if there is no NVIDIA driver or anything fails.
    pub(super) fn load() -> Option<Nvml> {
        let system32 = wide("nvml.dll".as_ref());
        // SAFETY: NUL-terminated wide string; System32 only (no current-directory DLL lookup).
        let lib = unsafe {
            LoadLibraryExW(PCWSTR(system32.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        }
        .ok()
        .or_else(|| {
            let dir = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))?;
            let path = std::path::Path::new(&dir).join(r"NVIDIA Corporation\NVSMI\nvml.dll");
            let path = wide(path.as_os_str());
            // SAFETY: NUL-terminated absolute path.
            unsafe {
                LoadLibraryExW(
                    PCWSTR(path.as_ptr()),
                    None,
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
            }
            .ok()
        })?;
        let nvml = Self::init(lib);
        if nvml.is_none() {
            // SAFETY: loaded above, not used any more.
            let _ = unsafe { FreeLibrary(lib) };
        }
        nvml
    }

    fn init(lib: HMODULE) -> Option<Nvml> {
        let sym = |name: &CStr| {
            // SAFETY: `lib` is loaded; `name` is NUL-terminated.
            unsafe { GetProcAddress(lib, PCSTR(name.as_ptr().cast())) }
        };
        // SAFETY (each transmute): the export of that name has the C prototype of the target
        // function pointer type (nvml.h).
        let (init, shutdown, count, by_index, temperature, pci) = unsafe {
            (
                std::mem::transmute::<Farproc, NvmlInitFn>(sym(c"nvmlInit_v2")?),
                std::mem::transmute::<Farproc, NvmlShutdownFn>(sym(c"nvmlShutdown")?),
                std::mem::transmute::<Farproc, NvmlDeviceGetCountFn>(sym(c"nvmlDeviceGetCount_v2")?),
                std::mem::transmute::<Farproc, NvmlDeviceGetHandleByIndexFn>(
                    sym(c"nvmlDeviceGetHandleByIndex_v2")?,
                ),
                std::mem::transmute::<Farproc, NvmlDeviceGetTemperatureFn>(
                    sym(c"nvmlDeviceGetTemperature")?,
                ),
                sym(c"nvmlDeviceGetPciInfo_v3")
                    .or_else(|| sym(c"nvmlDeviceGetPciInfo_v2"))
                    .map(|f| std::mem::transmute::<Farproc, NvmlDeviceGetPciInfoFn>(f)),
            )
        };
        // SAFETY: plain C calls with valid out pointers; handles stay valid until `shutdown`.
        unsafe {
            if init() != 0 {
                return None;
            }
            let mut n = 0u32;
            if count(&mut n) != 0 {
                shutdown();
                return None;
            }
            let devices = (0..n.min(MAX_NVML_DEVICES))
                .filter_map(|i| {
                    let mut dev: NvmlDevice = ptr::null_mut();
                    if by_index(i, &mut dev) != 0 || dev.is_null() {
                        return None;
                    }
                    let address = pci.and_then(|f| {
                        let mut info: NvmlPciInfo = std::mem::zeroed();
                        (f(dev, &mut info) == 0).then_some((info.bus, info.device))
                    });
                    Some((dev, address))
                })
                .collect();
            Some(Nvml {
                lib,
                shutdown,
                get_temperature: temperature,
                devices,
            })
        }
    }

    /// Current GPU temperature of every device.
    pub(super) fn temperatures(&self) -> Vec<NvmlTemp> {
        self.devices
            .iter()
            .filter_map(|(dev, pci)| {
                let mut c = 0u32;
                // SAFETY: a device handle from this NVML session, valid out pointer.
                let r = unsafe { (self.get_temperature)(*dev, NVML_TEMPERATURE_GPU, &mut c) };
                (r == 0).then_some(NvmlTemp {
                    pci: *pci,
                    celsius: c,
                })
            })
            .collect()
    }
}
