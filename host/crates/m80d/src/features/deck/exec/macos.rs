//! The macOS executor's FFI (contract README "Executor"): key events with `CGEventCreateKeyboardEvent`
//! and `CGEventPost`, text with `CGEventKeyboardSetUnicodeString`, media keys as system-defined events
//! (`NSEvent otherEventWithType:` subtype 8, AppKit loaded on first use), each after checking
//! `AXIsProcessTrusted()` (else "needs Accessibility permission"). The lock probe is the power
//! feature's (`features::power::idle::macos::session_locked`). The only module of the deck feature
//! with `unsafe`; everything outside it uses the safe functions below.
//!
//! **Never run by the tests** (they never post key events): only the key-code tables are unit
//! tested. Compiled on macOS; behaviour verified by hand only.
#![allow(unsafe_code)]

use std::ffi::{c_char, c_void};
use std::sync::OnceLock;
use std::time::Duration;

use super::keys::{Hotkey, Modifier};
use super::{ExecError, MediaKey, NEEDS_ACCESSIBILITY, NOT_SUPPORTED};

type CGEventRef = *mut c_void;
type CGEventSourceRef = *mut c_void;
type Id = *mut c_void;
type Sel = *mut c_void;

/// `kCGHIDEventTap`.
const HID_EVENT_TAP: u32 = 0;
/// `NSEventTypeSystemDefined`.
const NS_SYSTEM_DEFINED: u64 = 14;
/// The media-key subtype of system-defined events (`NX_SUBTYPE_AUX_CONTROL_BUTTONS`).
const AUX_CONTROL_BUTTONS: i16 = 8;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreateKeyboardEvent(
        source: CGEventSourceRef,
        keycode: u16,
        key_down: bool,
    ) -> CGEventRef;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventPost(tap: u32, event: CGEventRef);
    fn CGEventKeyboardSetUnicodeString(event: CGEventRef, len: usize, s: *const u16);
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const c_void);
}

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

/// The process may post events to other applications (System Settings → Privacy & Security →
/// Accessibility).
fn trusted() -> Result<(), ExecError> {
    // SAFETY: no arguments, returns a Boolean.
    if unsafe { AXIsProcessTrusted() } != 0 {
        Ok(())
    } else {
        Err(ExecError(NEEDS_ACCESSIBILITY.into()))
    }
}

fn post_key(code: u16, down: bool, flags: u64, text: Option<&[u16]>) -> Result<(), ExecError> {
    // SAFETY: a NULL source is allowed; the returned event is +1 and released below; `text` lives
    // for the call.
    unsafe {
        let e = CGEventCreateKeyboardEvent(std::ptr::null_mut(), code, down);
        if e.is_null() {
            return Err(ExecError("the key event could not be created".into()));
        }
        CGEventSetFlags(e, flags);
        if let Some(t) = text {
            CGEventKeyboardSetUnicodeString(e, t.len(), t.as_ptr());
        }
        CGEventPost(HID_EVENT_TAP, e);
        CFRelease(e as *const c_void);
    }
    Ok(())
}

/// `kCGEventFlagMask*`.
fn flag(m: Modifier) -> u64 {
    match m {
        Modifier::Shift => 0x0002_0000,
        Modifier::Ctrl => 0x0004_0000,
        Modifier::Alt => 0x0008_0000,
        Modifier::Meta => 0x0010_0000,
    }
}

/// The modifier keys' virtual key codes (left side).
fn modifier_code(m: Modifier) -> u16 {
    match m {
        Modifier::Meta => 0x37,
        Modifier::Shift => 0x38,
        Modifier::Alt => 0x3A,
        Modifier::Ctrl => 0x3B,
    }
}

/// The virtual key code of a key name (US layout positions, `kVK_ANSI_*` and friends).
pub fn key_code(name: &str) -> Option<u16> {
    const LETTERS: [u16; 26] = [
        0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E, 0x2D, 0x1F,
        0x23, 0x0C, 0x0F, 0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10, 0x06,
    ];
    const DIGITS: [u16; 10] = [0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19];
    const F: [u16; 20] = [
        0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F, 0x69, 0x6B, 0x71,
        0x6A, 0x40, 0x4F, 0x50, 0x5A,
    ];
    let b = name.as_bytes();
    if b.len() == 1 {
        return match b[0] {
            c @ b'a'..=b'z' => Some(LETTERS[usize::from(c - b'a')]),
            c @ b'0'..=b'9' => Some(DIGITS[usize::from(c - b'0')]),
            _ => None,
        };
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<usize>().ok()) {
        return (1..=20).contains(&n).then(|| F[n - 1]);
    }
    Some(match name {
        "space" => 0x31,
        "tab" => 0x30,
        "enter" => 0x24,
        "esc" => 0x35,
        "backspace" => 0x33,
        "delete" => 0x75,
        "insert" => 0x72, // Help: the Insert position of a PC keyboard
        "home" => 0x73,
        "end" => 0x77,
        "pageup" => 0x74,
        "pagedown" => 0x79,
        "up" => 0x7E,
        "down" => 0x7D,
        "left" => 0x7B,
        "right" => 0x7C,
        "minus" => 0x1B,
        "equal" => 0x18,
        "bracketleft" => 0x21,
        "bracketright" => 0x1E,
        "backslash" => 0x2A,
        "semicolon" => 0x29,
        "quote" => 0x27,
        "comma" => 0x2B,
        "period" => 0x2F,
        "slash" => 0x2C,
        "grave" => 0x32,
        _ => return None,
    })
}

/// Presses the modifiers in the order ctrl, alt, shift, meta, the key, then releases in reverse.
pub fn hotkey(h: &Hotkey) -> Result<(), ExecError> {
    trusted()?;
    let code = key_code(&h.key).ok_or_else(|| ExecError(NOT_SUPPORTED.into()))?;
    let mut flags = 0;
    for &m in &h.modifiers {
        flags |= flag(m);
        post_key(modifier_code(m), true, flags, None)?;
    }
    post_key(code, true, flags, None)?;
    post_key(code, false, flags, None)?;
    for &m in h.modifiers.iter().rev() {
        flags &= !flag(m);
        post_key(modifier_code(m), false, flags, None)?;
    }
    Ok(())
}

/// Types `text`: one Unicode key event pair per character, `\n` as Return.
pub fn type_text(text: &str) -> Result<(), ExecError> {
    trusted()?;
    let mut buf = [0u16; 2];
    for c in text.chars() {
        if c == '\n' {
            post_key(0x24, true, 0, None)?;
            post_key(0x24, false, 0, None)?;
        } else {
            let units = c.encode_utf16(&mut buf);
            post_key(0, true, 0, Some(units))?;
            post_key(0, false, 0, Some(units))?;
        }
        // applications drop events that arrive faster than they read them
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

/// `NX_KEYTYPE_*` of a media key; None: no such key on macOS (`stop`).
pub fn media_code(key: MediaKey) -> Option<i64> {
    Some(match key {
        MediaKey::VolumeUp => 0,
        MediaKey::VolumeDown => 1,
        MediaKey::Mute => 7,
        MediaKey::PlayPause => 16,
        MediaKey::Next => 17,
        MediaKey::Previous => 18,
        MediaKey::Stop => return None,
    })
}

/// Loads AppKit (for `NSEvent`) once; false if it cannot be loaded.
fn appkit() -> bool {
    static LOADED: OnceLock<bool> = OnceLock::new();
    *LOADED.get_or_init(|| {
        // SAFETY: a NUL-terminated path; the handle is kept for the life of the process.
        let h = unsafe {
            libc::dlopen(
                c"/System/Library/Frameworks/AppKit.framework/AppKit".as_ptr(),
                libc::RTLD_LAZY | libc::RTLD_GLOBAL,
            )
        };
        !h.is_null()
    })
}

type OtherEvent = unsafe extern "C" fn(
    Id,
    Sel,
    u64,
    CGPoint,
    u64,
    f64,
    i64,
    Id,
    i16,
    i64,
    i64,
) -> Id;
type ToCgEvent = unsafe extern "C" fn(Id, Sel) -> CGEventRef;

/// One media key press (down, then up) as a system-defined event.
pub fn media(key: MediaKey) -> Result<(), ExecError> {
    let code = media_code(key).ok_or_else(|| ExecError(NOT_SUPPORTED.into()))?;
    trusted()?;
    if !appkit() {
        return Err(ExecError(NOT_SUPPORTED.into()));
    }
    // SAFETY: the class and selectors are looked up by NUL-terminated names; objc_msgSend is called
    // through the exact signature of each method (arm64 and x86_64 need the cast); the NSEvent is
    // autoreleased into the pool around it, and its CGEvent is owned by it (not released here).
    unsafe {
        let class = objc_getClass(c"NSEvent".as_ptr());
        if class.is_null() {
            return Err(ExecError(NOT_SUPPORTED.into()));
        }
        let make = sel_registerName(
            c"otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:"
                .as_ptr(),
        );
        let to_cg = sel_registerName(c"CGEvent".as_ptr());
        let send = objc_msgSend as unsafe extern "C" fn();
        let other: OtherEvent = std::mem::transmute::<unsafe extern "C" fn(), OtherEvent>(send);
        let cg: ToCgEvent = std::mem::transmute::<unsafe extern "C" fn(), ToCgEvent>(send);
        let pool = objc_autoreleasePoolPush();
        let mut result = Ok(());
        for down in [true, false] {
            let state: i64 = if down { 0xA } else { 0xB };
            let flags = (state as u64) << 8;
            let data1 = (code << 16) | (state << 8);
            let ev = other(
                class,
                make,
                NS_SYSTEM_DEFINED,
                CGPoint { x: 0.0, y: 0.0 },
                flags,
                0.0,
                0,
                std::ptr::null_mut(),
                AUX_CONTROL_BUTTONS,
                data1,
                -1,
            );
            if ev.is_null() {
                result = Err(ExecError("the media key event could not be created".into()));
                break;
            }
            let e = cg(ev, to_cg);
            if e.is_null() {
                result = Err(ExecError("the media key event could not be created".into()));
                break;
            }
            CGEventPost(HID_EVENT_TAP, e);
        }
        objc_autoreleasePoolPop(pool);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_name_has_a_key_code() {
        let mut names: Vec<String> = ('a'..='z').chain('0'..='9').map(String::from).collect();
        names.extend((1..=20).map(|n| format!("f{n}")));
        names.extend(super::super::keys::NAMED_KEYS.iter().map(|s| s.to_string()));
        let mut codes = Vec::new();
        for n in &names {
            assert!(super::super::keys::is_key(n), "{n}");
            codes.push(key_code(n).unwrap_or_else(|| panic!("{n}")));
        }
        let mut unique = codes.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), codes.len(), "one code per key");
        assert_eq!((key_code("a"), key_code("m"), key_code("q")), (Some(0), Some(0x2E), Some(0x0C)));
        assert_eq!(key_code("f21"), None);
    }

    #[test]
    fn media_codes_and_flags() {
        assert_eq!(media_code(MediaKey::PlayPause), Some(16));
        assert_eq!(media_code(MediaKey::Stop), None, "no stop key on macOS");
        let all = Modifier::ALL.iter().fold(0, |f, &m| f | flag(m));
        assert_eq!(all, 0x001E_0000);
    }
}
