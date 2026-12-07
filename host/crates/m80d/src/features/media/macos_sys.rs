//! macOS FFI of the media feature, the only `unsafe` in it (`docs/contracts/media/README.md`
//! "macOS", tiers 2 and 3): MediaRemote (private) loaded at run time with `dlopen`, and two calls
//! that work from an ordinary, unentitled process (observed in the study on macOS 27.2,
//! `research/media/rust-proto/src/macos_sys.rs`):
//!
//! * `MRMediaRemoteSendCommand(command, options)`: transport for the now-playing app (toggle, next,
//!   previous); asynchronous (delivery follows over XPC).
//! * `+[MRNowPlayingRequest localNowPlayingPlayerPath].client.bundleIdentifier`: which app owns now
//!   playing (presence). Reading metadata is denied to such a process; this still answers.
//!
//! Every private symbol is `dlsym`'d and every selector checked with `class_respondsToSelector`
//! first: a renamed or removed one degrades (None), never crashes.
#![allow(unsafe_code)]

use std::ffi::{c_char, c_void, CStr};
use std::sync::OnceLock;

const MR_PATH: &CStr = c"/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote";

type SendCommandFn = unsafe extern "C" fn(u32, *const c_void) -> u8;

struct MediaRemote {
    send: Option<SendCommandFn>,
}

// SAFETY: a plain function pointer into a system framework that stays loaded for the process's life.
unsafe impl Send for MediaRemote {}
// SAFETY: as above; the pointer is never written after initialisation.
unsafe impl Sync for MediaRemote {}

static MR: OnceLock<Option<MediaRemote>> = OnceLock::new();

fn mr() -> Option<&'static MediaRemote> {
    MR.get_or_init(|| {
        // SAFETY: dlopen / dlsym with valid NUL-terminated strings; a missing library or symbol is a
        // null pointer, checked before use; the transmute is to the documented C signature.
        unsafe {
            let h = libc::dlopen(MR_PATH.as_ptr(), libc::RTLD_NOW);
            if h.is_null() {
                return None;
            }
            let s = libc::dlsym(h, c"MRMediaRemoteSendCommand".as_ptr());
            Some(MediaRemote {
                send: (!s.is_null()).then(|| std::mem::transmute::<*mut c_void, SendCommandFn>(s)),
            })
        }
    })
    .as_ref()
}

/// MRCommand values.
pub const MR_TOGGLE: u32 = 2;
/// Next track.
pub const MR_NEXT: u32 = 4;
/// Previous track.
pub const MR_PREVIOUS: u32 = 5;

/// MediaRemote and its command symbol are there (else tier 3, `no_media_remote`).
pub fn available() -> bool {
    mr().is_some_and(|m| m.send.is_some())
}

/// `Some(accepted)`, or None when MediaRemote or the symbol is missing.
pub fn send_command(code: u32) -> Option<bool> {
    let f = mr()?.send?;
    // SAFETY: MediaRemote's exported signature: (MRCommand, CFDictionaryRef options or NULL) -> Boolean.
    Some(unsafe { f(code, std::ptr::null()) } != 0)
}

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn object_getClass(obj: *mut c_void) -> *mut c_void;
    fn class_respondsToSelector(cls: *mut c_void, sel: *mut c_void) -> bool;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

type MsgId = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
type MsgCStr = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *const c_char;

/// `[obj sel]` for an object-returning method without arguments, if `obj` responds to it.
///
/// # Safety
/// `obj` is null or a valid Objective-C object (or class).
unsafe fn send_id(obj: *mut c_void, sel: &CStr) -> Option<*mut c_void> {
    if obj.is_null() {
        return None;
    }
    // SAFETY: the caller's object; selectors from valid C strings; objc_msgSend cast to the
    // method's signature, after class_respondsToSelector confirmed the method exists.
    unsafe {
        let s = sel_registerName(sel.as_ptr());
        if !class_respondsToSelector(object_getClass(obj), s) {
            return None;
        }
        let f: MsgId = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        let r = f(obj, s);
        (!r.is_null()).then_some(r)
    }
}

/// The bundle id of the app that owns now playing, or None (nothing plays, or the API is gone).
pub fn now_playing_bundle_id() -> Option<String> {
    mr()?; // the class lives in MediaRemote
    // SAFETY: Objective-C runtime calls on objects just obtained, inside our own autorelease pool;
    // every message is guarded by class_respondsToSelector; the C string is copied before the pool
    // is popped.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let r = (|| {
            let cls = objc_getClass(c"MRNowPlayingRequest".as_ptr());
            let path = send_id(cls, c"localNowPlayingPlayerPath")?;
            let client = send_id(path, c"client")?;
            let bid = send_id(client, c"bundleIdentifier")?;
            let s = sel_registerName(c"UTF8String".as_ptr());
            if !class_respondsToSelector(object_getClass(bid), s) {
                return None;
            }
            let f: MsgCStr = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let p = f(bid, s);
            (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
        })();
        objc_autoreleasePoolPop(pool);
        r.filter(|s| !s.is_empty())
    }
}
