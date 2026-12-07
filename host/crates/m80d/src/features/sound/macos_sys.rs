//! macOS FFI of the sound feature, the only `unsafe` in it (`docs/contracts/sound/README.md`
//! "macOS"): the public CoreAudio property calls behind [`super::macos::Hal`] and one C listener
//! callback, which only wakes the source's thread.
//!
//! Frameworks: CoreAudio and CoreFoundation (the CFString of a device's name), and AudioToolbox,
//! where `kAudioHardwareServiceDeviceProperty_VirtualMainVolume` is declared (the study's probe,
//! `research/sound/coreaudio/sound_probe.c`, read and wrote that property linked the same way).
//!
//! Never run by a test: `MacSource::system()` is reached only through `platform_source()`, whose
//! only caller is `main.rs`.
#![allow(unsafe_code)]

use std::ffi::{c_char, c_void};

use super::macos::{Addr, Hal, ObjectId, Wake};

/// `AudioObjectPropertyAddress`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct PropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

impl From<Addr> for PropertyAddress {
    fn from(a: Addr) -> Self {
        PropertyAddress {
            selector: a.sel,
            scope: a.scope,
            // kAudioObjectPropertyElementMain
            element: 0,
        }
    }
}

type OsStatus = i32;
type CfStringRef = *const c_void;
type ListenerProc = extern "C" fn(ObjectId, u32, *const PropertyAddress, *mut c_void) -> OsStatus;

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectHasProperty(obj: ObjectId, addr: *const PropertyAddress) -> u8;
    fn AudioObjectIsPropertySettable(
        obj: ObjectId,
        addr: *const PropertyAddress,
        out: *mut u8,
    ) -> OsStatus;
    fn AudioObjectGetPropertyDataSize(
        obj: ObjectId,
        addr: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        out_size: *mut u32,
    ) -> OsStatus;
    fn AudioObjectGetPropertyData(
        obj: ObjectId,
        addr: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        io_size: *mut u32,
        out: *mut c_void,
    ) -> OsStatus;
    fn AudioObjectSetPropertyData(
        obj: ObjectId,
        addr: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: u32,
        data: *const c_void,
    ) -> OsStatus;
    fn AudioObjectAddPropertyListener(
        obj: ObjectId,
        addr: *const PropertyAddress,
        listener: ListenerProc,
        client: *mut c_void,
    ) -> OsStatus;
    fn AudioObjectRemovePropertyListener(
        obj: ObjectId,
        addr: *const PropertyAddress,
        listener: ListenerProc,
        client: *mut c_void,
    ) -> OsStatus;
}

#[link(name = "AudioToolbox", kind = "framework")]
extern "C" {}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringGetLength(s: CfStringRef) -> isize;
    fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    fn CFStringGetCString(s: CfStringRef, buf: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFRelease(cf: *const c_void);
}

/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;

/// The listener: wakes the source's thread (and says whether the audio service restarted). Runs
/// on a HAL thread; never panics, never blocks for long.
extern "C" fn listener(
    _obj: ObjectId,
    n: u32,
    addrs: *const PropertyAddress,
    client: *mut c_void,
) -> OsStatus {
    if client.is_null() {
        return 0;
    }
    // SAFETY: `client` is the `&'static Wake` this layer registered (never freed); `addrs` points
    // to `n` addresses for the duration of the call (CoreAudio's contract), checked for null.
    let (wake, restarted) = unsafe {
        let wake = &*(client as *const Wake);
        let restarted = !addrs.is_null()
            && (0..n as usize)
                .any(|i| (*addrs.add(i)).selector == super::macos::sel::SERVICE_RESTARTED);
        (wake, restarted)
    };
    wake.notify(restarted);
    0
}

/// The real property layer. Its [`Wake`] lives for the whole process (one per source; a callback
/// may still be running while a listener is removed, so it is never freed).
#[derive(Debug)]
pub struct SysHal {
    wake: &'static Wake,
}

impl SysHal {
    /// A layer with its own wake.
    pub fn new() -> SysHal {
        SysHal {
            wake: Box::leak(Box::new(Wake::default())),
        }
    }

    fn client(&self) -> *mut c_void {
        self.wake as *const Wake as *mut c_void
    }

    /// Reads a fixed-size property into `T`.
    fn get<T: Copy + Default>(&self, obj: ObjectId, a: Addr) -> Result<T, i32> {
        let addr = PropertyAddress::from(a);
        let mut v = T::default();
        let mut size = std::mem::size_of::<T>() as u32;
        // SAFETY: `v` is a valid, writable `T` of `size` bytes; CoreAudio writes at most `size`
        // bytes and reports how many.
        let st = unsafe {
            AudioObjectGetPropertyData(
                obj,
                &addr,
                0,
                std::ptr::null(),
                &mut size,
                (&mut v as *mut T).cast(),
            )
        };
        if st != 0 {
            return Err(st);
        }
        if size as usize != std::mem::size_of::<T>() {
            return Err(-1);
        }
        Ok(v)
    }

    fn set<T: Copy>(&self, obj: ObjectId, a: Addr, v: T) -> Result<(), i32> {
        let addr = PropertyAddress::from(a);
        // SAFETY: `v` is a valid `T` of the size passed; CoreAudio only reads it.
        let st = unsafe {
            AudioObjectSetPropertyData(
                obj,
                &addr,
                0,
                std::ptr::null(),
                std::mem::size_of::<T>() as u32,
                (&v as *const T).cast(),
            )
        };
        if st == 0 {
            Ok(())
        } else {
            Err(st)
        }
    }
}

impl Default for SysHal {
    fn default() -> Self {
        SysHal::new()
    }
}

impl Hal for SysHal {
    fn has(&self, obj: ObjectId, a: Addr) -> bool {
        let addr = PropertyAddress::from(a);
        // SAFETY: a valid address struct; CoreAudio only reads it.
        unsafe { AudioObjectHasProperty(obj, &addr) != 0 }
    }

    fn settable(&self, obj: ObjectId, a: Addr) -> bool {
        let addr = PropertyAddress::from(a);
        let mut out = 0u8;
        // SAFETY: a valid address struct and a writable Boolean.
        let st = unsafe { AudioObjectIsPropertySettable(obj, &addr, &mut out) };
        st == 0 && out != 0
    }

    fn get_u32(&self, obj: ObjectId, a: Addr) -> Result<u32, i32> {
        self.get::<u32>(obj, a)
    }

    fn get_i32(&self, obj: ObjectId, a: Addr) -> Result<i32, i32> {
        self.get::<i32>(obj, a)
    }

    fn get_f32(&self, obj: ObjectId, a: Addr) -> Result<f32, i32> {
        self.get::<f32>(obj, a)
    }

    fn get_string(&self, obj: ObjectId, a: Addr) -> Result<String, i32> {
        let s: usize = self.get::<usize>(obj, a)?;
        let s = s as CfStringRef;
        if s.is_null() {
            return Err(-1);
        }
        // SAFETY: CoreAudio returned a retained CFString (the caller releases it, done below); the
        // buffer is sized from CFStringGetMaximumSizeForEncoding plus the terminating NUL.
        unsafe {
            let len = CFStringGetLength(s);
            let max = CFStringGetMaximumSizeForEncoding(len, UTF8).max(0) + 1;
            let mut buf = vec![0u8; max as usize];
            let ok = CFStringGetCString(s, buf.as_mut_ptr().cast(), max, UTF8) != 0;
            CFRelease(s);
            if !ok {
                return Err(-1);
            }
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            buf.truncate(end);
            Ok(String::from_utf8_lossy(&buf).into_owned())
        }
    }

    fn get_objects(&self, obj: ObjectId, a: Addr) -> Result<Vec<ObjectId>, i32> {
        let addr = PropertyAddress::from(a);
        let mut size = 0u32;
        // SAFETY: a valid address and a writable size.
        let st = unsafe {
            AudioObjectGetPropertyDataSize(obj, &addr, 0, std::ptr::null(), &mut size)
        };
        if st != 0 {
            return Err(st);
        }
        let n = size as usize / std::mem::size_of::<ObjectId>();
        let mut v = vec![0 as ObjectId; n];
        if n == 0 {
            return Ok(v);
        }
        let mut size = (n * std::mem::size_of::<ObjectId>()) as u32;
        // SAFETY: `v` holds `size` writable bytes; CoreAudio reports how many it wrote.
        let st = unsafe {
            AudioObjectGetPropertyData(
                obj,
                &addr,
                0,
                std::ptr::null(),
                &mut size,
                v.as_mut_ptr().cast(),
            )
        };
        if st != 0 {
            return Err(st);
        }
        v.truncate(size as usize / std::mem::size_of::<ObjectId>());
        Ok(v)
    }

    fn set_u32(&self, obj: ObjectId, a: Addr, v: u32) -> Result<(), i32> {
        self.set(obj, a, v)
    }

    fn set_f32(&self, obj: ObjectId, a: Addr, v: f32) -> Result<(), i32> {
        self.set(obj, a, v)
    }

    fn add_listener(&self, obj: ObjectId, a: Addr) -> Result<(), i32> {
        let addr = PropertyAddress::from(a);
        // SAFETY: a valid address; the callback is a plain `extern "C"` function and the client
        // pointer a `&'static Wake`, both valid for as long as CoreAudio may call them.
        let st = unsafe { AudioObjectAddPropertyListener(obj, &addr, listener, self.client()) };
        if st == 0 {
            Ok(())
        } else {
            Err(st)
        }
    }

    fn remove_listener(&self, obj: ObjectId, a: Addr) {
        let addr = PropertyAddress::from(a);
        // SAFETY: the same (callback, client) pair that was added; a pair never added only gets an
        // error status back.
        let st = unsafe { AudioObjectRemovePropertyListener(obj, &addr, listener, self.client()) };
        if st != 0 {
            tracing::debug!(status = st, "sound: a listener could not be removed");
        }
    }

    fn wake(&self) -> &Wake {
        self.wake
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ABI shapes only (no CoreAudio call is made in any test).
    #[test]
    fn the_address_struct_is_three_u32() {
        assert_eq!(std::mem::size_of::<PropertyAddress>(), 12);
        let a = PropertyAddress::from(super::super::macos::OUT_VOLUME);
        assert_eq!(a.selector, u32::from_be_bytes(*b"vmvc"));
        assert_eq!(a.scope, u32::from_be_bytes(*b"outp"));
        assert_eq!(a.element, 0);
    }

    /// The callback wakes the thread and recognises `srst`, without CoreAudio.
    #[test]
    fn the_callback_only_wakes() {
        let hal = SysHal::new();
        let addrs = [
            PropertyAddress::from(super::super::macos::OUT_MUTE),
            PropertyAddress {
                selector: super::super::macos::sel::SERVICE_RESTARTED,
                scope: u32::from_be_bytes(*b"glob"),
                element: 0,
            },
        ];
        assert_eq!(listener(1, 2, addrs.as_ptr(), hal.client()), 0);
        assert_eq!(listener(1, 0, std::ptr::null(), std::ptr::null_mut()), 0);
        let _ = hal.wake();
    }
}
