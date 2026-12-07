//! Windows: the job's sleep assertion and the lock probe (`docs/contracts/fw-update/README.md` "macOS and Windows").
//! **Unverified**: this project's build machine has no Windows target, so this file has never been compiled or run
//! (FU-H13 on the owner's checklist). The calls are the documented ones:
//! * sleep: `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)` on a thread of its own that lives as long
//!   as the job (the execution state belongs to the thread that set it), `ES_CONTINUOUS` again before it ends;
//! * locked: `WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTSSessionInfoEx)`,
//!   `WTSINFOEX_LEVEL1_W.SessionFlags == WTS_SESSIONSTATE_LOCK` (Windows 10/11; Windows 7 reports it inverted and is
//!   out of scope), or this session is not the console's (`WTSGetActiveConsoleSessionId`).
#![allow(unsafe_code)]

use std::sync::mpsc;

use windows_sys::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
};
use windows_sys::Win32::System::RemoteDesktop::{
    ProcessIdToSessionId, WTSFreeMemory, WTSGetActiveConsoleSessionId, WTSQuerySessionInformationW,
    WTSSessionInfoEx, WTSINFOEXW, WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION,
    WTS_SESSIONSTATE_LOCK,
};

/// The sleep assertion: a thread that keeps `ES_SYSTEM_REQUIRED` set until the returned value is dropped.
pub fn prevent_idle_sleep(why: &str) -> Box<dyn Send> {
    let (tx, rx) = mpsc::channel::<()>();
    let why = why.to_string();
    let spawned = std::thread::Builder::new()
        .name("m80d-fw-awake".into())
        .spawn(move || {
            // SAFETY: plain flags; the state is this thread's.
            let prev = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
            if prev == 0 {
                tracing::warn!(why, "fw: no sleep assertion (SetThreadExecutionState failed)");
            } else {
                tracing::info!(why, "fw: sleep assertion taken (ES_SYSTEM_REQUIRED)");
            }
            // until the guard is dropped (the sender goes away)
            let _ = rx.recv();
            // SAFETY: as above.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
            tracing::info!("fw: sleep assertion released");
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "fw: no sleep assertion (no thread)");
    }
    Box::new(tx)
}

/// True when this session is locked or not on the console.
pub fn session_locked() -> bool {
    let mut ours: u32 = 0;
    // SAFETY: an out pointer to a local.
    let ok = unsafe { ProcessIdToSessionId(std::process::id(), &mut ours) };
    // SAFETY: no arguments.
    let console = unsafe { WTSGetActiveConsoleSessionId() };
    if ok != 0 && console != u32::MAX && console != ours {
        return true;
    }
    let mut buf: *mut u16 = std::ptr::null_mut();
    let mut bytes: u32 = 0;
    // SAFETY: out pointers to locals; the buffer is freed with WTSFreeMemory below.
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
        // SAFETY: the API returned a WTSINFOEXW of at least its size; level 1 is the only level.
        let info = unsafe { &*(buf as *const WTSINFOEXW) };
        info.Level == 1 && unsafe { info.Data.WTSInfoExLevel1.SessionFlags } == WTS_SESSIONSTATE_LOCK as i32
    } else {
        false
    };
    // SAFETY: the buffer WTSQuerySessionInformationW allocated.
    unsafe { WTSFreeMemory(buf as *mut core::ffi::c_void) };
    locked
}
