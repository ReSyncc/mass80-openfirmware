//! macOS: the job's sleep assertion (`docs/contracts/fw-update/README.md` "macOS and Windows":
//! `IOPMAssertionCreateWithName(kIOPMAssertionTypePreventUserIdleSystemSleep)`), released when the returned value
//! is dropped. The lock probe is the power feature's (`features::power::idle::macos::session_locked`). The only module
//! of the feature with `unsafe` on macOS (FFI to IOKit and CoreFoundation).
#![allow(unsafe_code)]

use std::ffi::{c_char, c_void, CString};

type CFStringRef = *const c_void;
type IOPMAssertionID = u32;
type IOReturn = i32;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
/// `kIOPMAssertionLevelOn`.
const K_IOPM_ASSERTION_LEVEL_ON: u32 = 255;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringCreateWithCString(alloc: *const c_void, cstr: *const c_char, encoding: u32) -> CFStringRef;
    fn CFRelease(cf: *const c_void);
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPMAssertionCreateWithName(
        assertion_type: CFStringRef,
        level: u32,
        name: CFStringRef,
        id: *mut IOPMAssertionID,
    ) -> IOReturn;
    fn IOPMAssertionRelease(id: IOPMAssertionID) -> IOReturn;
}

/// A CFString we own.
struct CfString(CFStringRef);

impl CfString {
    fn new(s: &str) -> Option<CfString> {
        let c = CString::new(s.replace('\0', " ")).ok()?;
        // SAFETY: a valid NUL-terminated C string; returns a +1 CFString or NULL.
        let r = unsafe { CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), K_CF_STRING_ENCODING_UTF8) };
        (!r.is_null()).then_some(CfString(r))
    }
}

impl Drop for CfString {
    fn drop(&mut self) {
        // SAFETY: we own this +1 reference.
        unsafe { CFRelease(self.0) }
    }
}

/// The assertion; released on drop.
struct Assertion(IOPMAssertionID);

impl Drop for Assertion {
    fn drop(&mut self) {
        // SAFETY: an id IOPMAssertionCreateWithName returned and that was not released yet.
        let r = unsafe { IOPMAssertionRelease(self.0) };
        if r != 0 {
            tracing::warn!(code = r, "fw: the sleep assertion could not be released");
        } else {
            tracing::info!("fw: sleep assertion released");
        }
    }
}

/// Holds idle sleep off (`PreventUserIdleSystemSleep`) until the returned value is dropped; on failure (logged) the
/// value holds nothing (the update still runs; a sleep would interrupt it like a pulled cable).
pub fn prevent_idle_sleep(why: &str) -> Box<dyn Send> {
    let (Some(kind), Some(name)) = (
        CfString::new("PreventUserIdleSystemSleep"),
        CfString::new(&format!("MASS80: {why}")),
    ) else {
        tracing::warn!("fw: no sleep assertion (CFString)");
        return Box::new(());
    };
    let mut id: IOPMAssertionID = 0;
    // SAFETY: two valid CFStrings that live past the call, and an out pointer to a local.
    let r = unsafe { IOPMAssertionCreateWithName(kind.0, K_IOPM_ASSERTION_LEVEL_ON, name.0, &mut id) };
    if r != 0 {
        tracing::warn!(code = r, "fw: no sleep assertion");
        return Box::new(());
    }
    tracing::info!(id, "fw: sleep assertion taken (PreventUserIdleSystemSleep)");
    Box::new(Assertion(id))
}

#[cfg(test)]
mod tests {
    /// Taking and releasing the assertion works on this machine (it only keeps idle sleep off while the test runs).
    #[test]
    fn the_assertion_is_taken_and_released() {
        let a = super::prevent_idle_sleep("fw unit test");
        drop(a);
    }
}
