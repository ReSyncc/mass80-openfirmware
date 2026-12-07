//! macOS FFI, the only `unsafe` in the prototype: MediaRemote (private) loaded at run time with `dlopen`,
//! and two calls that work from an ordinary (unentitled, ad-hoc or Developer ID signed) process on
//! macOS 27.2, as observed on the development machine:
//!
//! * `MRMediaRemoteSendCommand(command, options)`: transport for the now-playing app (play, pause,
//!   toggle, next, previous). Asynchronous: returns at once, delivery follows over XPC, so the caller must
//!   stay alive for a moment (m80d does).
//! * `+[MRNowPlayingRequest localNowPlayingPlayerPath].client.bundleIdentifier`: which app owns
//!   now-playing. Reading metadata is denied to such a process, but this still answers, which is
//!   enough for the widget's "transport only" form and for detecting that the read helper is being
//!   denied (the helper sees nothing while this sees an app).
//!
//! Every selector is checked with `class_respondsToSelector` first, so a renamed or removed private
//! method yields `None`, never a crash.

use std::ffi::{c_char, c_void, CStr};
use std::sync::OnceLock;

const MR_PATH: &CStr = c"/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote";

type SendCommandFn = unsafe extern "C" fn(u32, *const c_void) -> u8;

struct MediaRemote {
    send: Option<SendCommandFn>,
}

// SAFETY: plain function pointers into a system framework that stays loaded for the process lifetime.
unsafe impl Send for MediaRemote {}
unsafe impl Sync for MediaRemote {}

static MR: OnceLock<Option<MediaRemote>> = OnceLock::new();

fn mr() -> Option<&'static MediaRemote> {
    MR.get_or_init(|| {
        // SAFETY: dlopen/dlsym with valid C strings; a missing symbol is a null pointer we check.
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

/// MRCommand values (stable since iOS 3 / macOS 10.12 era headers).
pub(crate) const MR_PLAY: u32 = 0;
pub(crate) const MR_PAUSE: u32 = 1;
pub(crate) const MR_TOGGLE: u32 = 2;
pub(crate) const MR_NEXT: u32 = 4;
pub(crate) const MR_PREVIOUS: u32 = 5;

/// `Some(accepted)`, or `None` when MediaRemote or the symbol is missing.
pub(crate) fn send_command(code: u32) -> Option<bool> {
    let f = mr()?.send?;
    // SAFETY: signature as exported by MediaRemote: (MRCommand, CFDictionaryRef options or NULL) -> Boolean.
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

/// `[obj sel]` for an object-returning, argument-less method, if `obj` responds to it.
unsafe fn send_id(obj: *mut c_void, sel: &CStr) -> Option<*mut c_void> {
    if obj.is_null() {
        return None;
    }
    let s = sel_registerName(sel.as_ptr());
    if !class_respondsToSelector(object_getClass(obj), s) {
        return None;
    }
    let f: MsgId = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
    let r = f(obj, s);
    (!r.is_null()).then_some(r)
}

/// Bundle id of the app that owns now-playing, or `None` (nothing playing, or API gone).
pub(crate) fn now_playing_bundle_id() -> Option<String> {
    mr()?; // the class lives in MediaRemote
           // SAFETY: Objective-C runtime calls on objects we just obtained, inside our own autorelease pool;
           // every message is guarded by class_respondsToSelector.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let r = (|| {
            let cls = objc_getClass(c"MRNowPlayingRequest".as_ptr());
            let path = send_id(cls, c"localNowPlayingPlayerPath")?;
            let client = send_id(path, c"client")?;
            let bid = send_id(client, c"bundleIdentifier")?;
            let s = sel_registerName(c"UTF8String".as_ptr());
            let f: MsgCStr = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let p = f(bid, s);
            (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
        })();
        objc_autoreleasePoolPop(pool);
        r
    }
}
