//! The Windows executor's FFI (contract README "Executor"): `SendInput` (virtual keys,
//! `KEYEVENTF_UNICODE` for text, `VK_MEDIA_*`, `VK_VOLUME_*`), `ShellExecuteW` "open", and the lock
//! probe `WTSQuerySessionInformationW(WTSSessionInfoEx)` (`WTS_SESSIONSTATE_LOCK`). Processes are
//! started by `CreateProcessW` through Rust std ([`super::spawn_command`]), which refuses arguments it
//! cannot pass to a `.bat` / `.cmd` program safely ("argument cannot be passed safely").
//!
//! **Unverified**: written to the contract and the `windows-sys` 0.61 API, but neither compiled nor
//! run on the machine this lane was built on (macOS), like the power feature's Windows idle source.
#![allow(unsafe_code)]

use windows_sys::Win32::System::RemoteDesktop::{
    WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW,
    WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::keys::{Hotkey, Modifier};
use super::{cannot_open, ExecError, MediaKey, NOT_SUPPORTED};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `ShellExecuteW(NULL, "open", target, NULL, NULL, SW_SHOWNORMAL)`.
pub fn open(target: &str) -> Result<(), ExecError> {
    let verb = wide("open");
    let file = wide(target);
    // SAFETY: NUL-terminated wide strings that outlive the call; NULL window, parameters, directory.
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // values above 32 are success (the documented HINSTANCE convention)
    if (r as isize) > 32 {
        Ok(())
    } else {
        Err(cannot_open(target))
    }
}

fn key_input(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) -> Result<(), ExecError> {
    // SAFETY: a valid slice of INPUT structures and their size.
    let n = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if n as usize == inputs.len() {
        Ok(())
    } else {
        Err(ExecError(NOT_SUPPORTED.into()))
    }
}

fn modifier_vk(m: Modifier) -> u16 {
    match m {
        Modifier::Ctrl => 0x11,  // VK_CONTROL
        Modifier::Alt => 0x12,   // VK_MENU
        Modifier::Shift => 0x10, // VK_SHIFT
        Modifier::Meta => 0x5B,  // VK_LWIN
    }
}

/// The virtual key of a key name (US layout positions); the bool: an extended key.
pub fn key_vk(name: &str) -> Option<(u16, bool)> {
    let b = name.as_bytes();
    if b.len() == 1 {
        return match b[0] {
            c @ b'a'..=b'z' => Some((u16::from(c.to_ascii_uppercase()), false)),
            c @ b'0'..=b'9' => Some((u16::from(c), false)),
            _ => None,
        };
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=20).contains(&n).then_some((0x70 + n - 1, false));
    }
    Some(match name {
        "space" => (0x20, false),
        "tab" => (0x09, false),
        "enter" => (0x0D, false),
        "esc" => (0x1B, false),
        "backspace" => (0x08, false),
        "delete" => (0x2E, true),
        "insert" => (0x2D, true),
        "home" => (0x24, true),
        "end" => (0x23, true),
        "pageup" => (0x21, true),
        "pagedown" => (0x22, true),
        "up" => (0x26, true),
        "down" => (0x28, true),
        "left" => (0x25, true),
        "right" => (0x27, true),
        "minus" => (0xBD, false),
        "equal" => (0xBB, false),
        "bracketleft" => (0xDB, false),
        "bracketright" => (0xDD, false),
        "backslash" => (0xDC, false),
        "semicolon" => (0xBA, false),
        "quote" => (0xDE, false),
        "comma" => (0xBC, false),
        "period" => (0xBE, false),
        "slash" => (0xBF, false),
        "grave" => (0xC0, false),
        _ => return None,
    })
}

/// Modifiers down (ctrl, alt, shift, meta), the key down and up, modifiers up in reverse: one
/// `SendInput`.
pub fn hotkey(h: &Hotkey) -> Result<(), ExecError> {
    let (vk, ext) = key_vk(&h.key).ok_or_else(|| ExecError(NOT_SUPPORTED.into()))?;
    let ext = if ext { KEYEVENTF_EXTENDEDKEY } else { 0 };
    let mut v: Vec<INPUT> = h
        .modifiers
        .iter()
        .map(|&m| key_input(modifier_vk(m), 0, 0))
        .collect();
    v.push(key_input(vk, 0, ext));
    v.push(key_input(vk, 0, ext | KEYEVENTF_KEYUP));
    v.extend(
        h.modifiers
            .iter()
            .rev()
            .map(|&m| key_input(modifier_vk(m), 0, KEYEVENTF_KEYUP)),
    );
    send(&v)
}

/// `VK_MEDIA_*` / `VK_VOLUME_*`.
pub fn media_vk(key: MediaKey) -> u16 {
    match key {
        MediaKey::PlayPause => 0xB3,
        MediaKey::Next => 0xB0,
        MediaKey::Previous => 0xB1,
        MediaKey::Stop => 0xB2,
        MediaKey::VolumeUp => 0xAF,
        MediaKey::VolumeDown => 0xAE,
        MediaKey::Mute => 0xAD,
    }
}

/// One media key press.
pub fn media(key: MediaKey) -> Result<(), ExecError> {
    let vk = media_vk(key);
    send(&[
        key_input(vk, 0, KEYEVENTF_EXTENDEDKEY),
        key_input(vk, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
    ])
}

/// Types `text` as `KEYEVENTF_UNICODE` events (UTF-16 units), `\n` as Return.
pub fn type_text(text: &str) -> Result<(), ExecError> {
    let mut v = Vec::new();
    for c in text.chars() {
        if c == '\n' {
            v.push(key_input(0x0D, 0, 0));
            v.push(key_input(0x0D, 0, KEYEVENTF_KEYUP));
            continue;
        }
        let mut buf = [0u16; 2];
        for &u in c.encode_utf16(&mut buf).iter() {
            v.push(key_input(0, u, KEYEVENTF_UNICODE));
            v.push(key_input(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
        }
    }
    send(&v)
}

/// The current session is locked (`WTSSessionInfoEx`, `SessionFlags == WTS_SESSIONSTATE_LOCK`).
/// Unknown (the query fails): not locked.
pub fn session_locked() -> bool {
    let mut buf: *mut u16 = std::ptr::null_mut();
    let mut bytes: u32 = 0;
    // SAFETY: out-pointers to locals; the buffer is freed with WTSFreeMemory below.
    let ok = unsafe {
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buf,
            &mut bytes,
        )
    };
    if ok == 0 || buf.is_null() {
        return false;
    }
    let locked = if (bytes as usize) >= std::mem::size_of::<WTSINFOEXW>() {
        // SAFETY: the buffer holds a WTSINFOEXW (checked size); level 1 is the only level.
        unsafe {
            let info = &*(buf as *const WTSINFOEXW);
            info.Level == 1 && info.Data.WTSInfoExLevel1.SessionFlags as u32 == WTS_SESSIONSTATE_LOCK
        }
    } else {
        false
    };
    // SAFETY: allocated by WTSQuerySessionInformationW.
    unsafe { WTSFreeMemory(buf as *mut core::ffi::c_void) };
    locked
}
