//! Windows calls of the lifecycle code: leaving a console this process alone owns
//! (`docs/contracts/lifecycle/` README "Windows"). The only module of the lifecycle feature with
//! `unsafe` on Windows (FFI through `windows-sys`, `Win32_System_Console`). **Compile-checked
//! only** (developed on macOS, never run on Windows).
#![allow(unsafe_code)]

use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};

/// `m80d run --log-file …` started from the Run value at login gets a console window of its own:
/// when this process is the only one attached to its console (`GetConsoleProcessList` = 1), it
/// frees it (`FreeConsole`), so the window closes. A console shared with a shell is kept. Returns
/// whether a console was freed.
pub fn detach_console() -> bool {
    let mut pids = [0u32; 2];
    // SAFETY: the buffer holds 2 entries and its length is passed; the call writes at most that many.
    let n = unsafe { GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) };
    if n != 1 {
        return false;
    }
    // SAFETY: no preconditions; afterwards the standard handles of the console are invalid, and
    // the log goes to the file of `--log-file`.
    unsafe { FreeConsole() != 0 }
}
