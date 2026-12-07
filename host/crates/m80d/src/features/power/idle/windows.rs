//! Windows idle source — **compiled, untested** (no Windows machine in the test setup). The only
//! module of the power feature with `unsafe` on Windows (FFI through `windows-sys`); everything
//! outside it uses the safe wrappers below.
//!
//! * idle time: `GetLastInputInfo` against `GetTickCount` (both 32-bit ms tick counts; the
//!   difference is taken with wrapping arithmetic);
//! * display asleep: `RegisterPowerSettingNotification(GUID_CONSOLE_DISPLAY_STATE)` — Windows
//!   sends the current value right after registering, then every change (0 off, 1 on, 2 dimmed;
//!   dimmed counts as on);
//! * locked: `WTSRegisterSessionNotification` → `WM_WTSSESSION_CHANGE` `WTS_SESSION_LOCK` /
//!   `WTS_SESSION_UNLOCK` (assumed unlocked at start: the service starts at login);
//! * suspend/resume: `WM_POWERBROADCAST` `PBT_APMSUSPEND` (broadcast as
//!   [`SystemEvent::Suspending`]; the window procedure waits for the acknowledgements at most
//!   [`SUSPEND_ACK_TIMEOUT`], within Windows' ~2 s allowance) and `PBT_APMRESUMEAUTOMATIC` /
//!   `PBT_APMRESUMESUSPEND` ([`SystemEvent::Resumed`]).
//!
//! The notifications arrive on one hidden top-level window (message-only windows do not receive
//! broadcasts) owned by a background thread per process, started by the first
//! [`IdleSource::events`] call. Display and lock changes are pushed ([`SystemEvent::Changed`]), so
//! the feature polls only while the user is idle (to catch the first input).
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant as StdInstant};

use tokio::sync::mpsc;
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{RegisterPowerSettingNotification, POWERBROADCAST_SETTING};
use windows_sys::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    TranslateMessage, DEVICE_NOTIFY_WINDOW_HANDLE, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND,
    PBT_POWERSETTINGCHANGE, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_OVERLAPPED,
    WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

use super::{IdleSample, IdleSource, SourceCaps, SuspendAck, SystemEvent};

/// Longest `PBT_APMSUSPEND` handling waits for the feature to tell the device.
pub const SUSPEND_ACK_TIMEOUT: Duration = Duration::from_millis(1500);

const PBT_APMRESUMESUSPEND: u32 = 7;
/// `GUID_CONSOLE_DISPLAY_STATE` {6FE69556-704A-47A0-8F24-C28D936FDA47}.
const GUID_CONSOLE_DISPLAY_STATE: GUID = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);

fn same_guid(a: &GUID, b: &GUID) -> bool {
    (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
}

static DISPLAY_OFF: AtomicBool = AtomicBool::new(false);
static LOCKED: AtomicBool = AtomicBool::new(false);

// ---- safe wrappers --------------------------------------------------------------------------

/// Time since the last keyboard/mouse input of this session.
pub fn last_input_idle() -> Duration {
    let mut lii = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `lii` is a valid LASTINPUTINFO with cbSize set.
    if unsafe { GetLastInputInfo(&mut lii) } == 0 {
        return Duration::ZERO;
    }
    // SAFETY: no arguments.
    let now = unsafe { GetTickCount() };
    Duration::from_millis(u64::from(now.wrapping_sub(lii.dwTime)))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ---- notifications (one window thread per process) ------------------------------------------

#[derive(Default)]
struct Notifier {
    subscribers: Mutex<Vec<mpsc::UnboundedSender<SystemEvent>>>,
}

static NOTIFIER: OnceLock<Notifier> = OnceLock::new();

impl Notifier {
    fn get() -> &'static Notifier {
        NOTIFIER.get_or_init(|| {
            if let Err(e) = std::thread::Builder::new()
                .name("m80d-power-notify".into())
                .spawn(window_thread)
            {
                tracing::warn!(error = %e, "power: no system notifications");
            }
            Notifier::default()
        })
    }

    fn subs(&self) -> std::sync::MutexGuard<'_, Vec<mpsc::UnboundedSender<SystemEvent>>> {
        self.subscribers.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn subscribe(&self) -> mpsc::UnboundedReceiver<SystemEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.subs().push(tx);
        rx
    }

    fn broadcast(&self, make: impl Fn() -> SystemEvent) {
        self.subs().retain(|tx| tx.send(make()).is_ok());
    }

    fn broadcast_suspending(&self, timeout: Duration) {
        let mut waits = vec![];
        self.subs().retain(|tx| {
            let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
            let ack = SuspendAck::new(move || {
                let _ = done_tx.send(());
            });
            let alive = tx.send(SystemEvent::Suspending(ack)).is_ok();
            if alive {
                waits.push(done_rx);
            }
            alive
        });
        let deadline = StdInstant::now() + timeout;
        for rx in waits {
            let _ = rx.recv_timeout(deadline.saturating_duration_since(StdInstant::now()));
        }
    }
}

fn notify(make: impl Fn() -> SystemEvent) {
    if let Some(n) = NOTIFIER.get() {
        n.broadcast(make);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_POWERBROADCAST => {
            match wparam as u32 {
                PBT_APMSUSPEND => {
                    if let Some(n) = NOTIFIER.get() {
                        n.broadcast_suspending(SUSPEND_ACK_TIMEOUT);
                    }
                }
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => notify(|| SystemEvent::Resumed),
                PBT_POWERSETTINGCHANGE if lparam != 0 => {
                    // SAFETY: for PBT_POWERSETTINGCHANGE, lparam points to a
                    // POWERBROADCAST_SETTING followed by DataLength bytes of data.
                    let s = unsafe { &*(lparam as *const POWERBROADCAST_SETTING) };
                    if same_guid(&s.PowerSetting, &GUID_CONSOLE_DISPLAY_STATE) && s.DataLength >= 1 {
                        // 0 off, 1 on, 2 dimmed (a DWORD; the low byte carries the value).
                        let off = s.Data[0] == 0;
                        DISPLAY_OFF.store(off, Ordering::SeqCst);
                        notify(|| SystemEvent::Changed);
                    }
                }
                _ => {}
            }
            1 // TRUE: grant
        }
        WM_WTSSESSION_CHANGE => {
            match wparam as u32 {
                WTS_SESSION_LOCK => LOCKED.store(true, Ordering::SeqCst),
                WTS_SESSION_UNLOCK => LOCKED.store(false, Ordering::SeqCst),
                _ => return 0,
            }
            notify(|| SystemEvent::Changed);
            0
        }
        // SAFETY: forwarding the message we were given.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn window_thread() {
    let class = wide("m80d-power");
    // SAFETY: plain Win32 calls with valid, NUL-terminated strings that outlive the window; the
    // window and its registrations live as long as the process.
    unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            tracing::warn!("power: RegisterClassW failed; no system notifications");
            return;
        }
        // A hidden top-level window (never shown): it receives WM_POWERBROADCAST broadcasts.
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            tracing::warn!("power: CreateWindowExW failed; no system notifications");
            return;
        }
        if RegisterPowerSettingNotification(
            hwnd,
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        ) == 0
        {
            tracing::warn!("power: no display power notifications");
        }
        if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) == 0 {
            tracing::warn!("power: no session lock notifications");
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

// ---- the source -----------------------------------------------------------------------------

/// The Windows [`IdleSource`] (untested).
#[derive(Debug, Default)]
pub struct WinIdle {
    taken: bool,
}

impl WinIdle {
    /// A source (the notification thread starts on [`IdleSource::events`]).
    pub fn new() -> WinIdle {
        WinIdle::default()
    }
}

impl IdleSource for WinIdle {
    fn name(&self) -> &'static str {
        "windows"
    }

    fn caps(&self) -> SourceCaps {
        SourceCaps {
            suspend_events: true,
            display_events: true,
            lock_events: true,
        }
    }

    fn sample(&mut self) -> IdleSample {
        IdleSample {
            idle: last_input_idle(),
            display_asleep: DISPLAY_OFF.load(Ordering::SeqCst),
            locked: LOCKED.load(Ordering::SeqCst),
        }
    }

    fn events(&mut self) -> Option<mpsc::UnboundedReceiver<SystemEvent>> {
        if std::mem::replace(&mut self.taken, true) {
            return None;
        }
        Some(Notifier::get().subscribe())
    }
}
