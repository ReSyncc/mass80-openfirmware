//! macOS idle source. The only module of the power feature with `unsafe` (FFI to CoreGraphics,
//! CoreFoundation and IOKit); everything outside it uses the safe wrappers below.
//!
//! * idle time: `CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateHIDSystemState,
//!   kCGAnyInputEventType)` — the HID system's time since the last input event;
//! * display asleep: every online display reports `CGDisplayIsAsleep`;
//! * locked: `CGSessionCopyCurrentDictionary()` has `CGSSessionScreenIsLocked = true`, or
//!   `kCGSSessionOnConsoleKey = false` (fast user switching: another user is on the console);
//! * suspend/resume: `IORegisterForSystemPower` on one background thread per process with its own
//!   CFRunLoop (started by the first [`IdleSource::events`] call, lives as long as the process).
//!   `kIOMessageSystemWillSleep` is broadcast as [`SystemEvent::Suspending`] to every subscriber
//!   and sleep is allowed (`IOAllowPowerChange`) once all have acknowledged, at most
//!   [`SUSPEND_ACK_TIMEOUT`] later; `kIOMessageCanSystemSleep` (idle sleep query) is always
//!   allowed; `kIOMessageSystemHasPoweredOn` is [`SystemEvent::Resumed`].
//!
//! Sampling is one call into the window server for the idle time (~0.1 ms); display sleep and
//! lock (~0.4 ms more) are re-read when there was input since their last read, else every
//! [`STATE_REFRESH`]. No allocation besides two short-lived CFStrings, no subprocess. Display
//! sleep and lock are polled (no push), so [`SourceCaps`] reports only suspend events.
#![allow(unsafe_code)]

use std::ffi::{c_char, c_void, CStr};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant as StdInstant};

use tokio::sync::mpsc;

use super::{IdleSample, IdleSource, SourceCaps, SuspendAck, SystemEvent};

/// Longest the system's sleep is held back waiting for the feature to tell the device.
pub const SUSPEND_ACK_TIMEOUT: Duration = Duration::from_secs(2);

// ---- FFI ------------------------------------------------------------------------------------

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFRunLoopRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFTypeID = usize;
type IONotificationPortRef = *mut c_void;
type IoObject = u32;
type IoConnect = u32;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE: i32 = 1;
const K_CG_ANY_INPUT_EVENT_TYPE: u32 = u32::MAX;

// iokit_common_msg(x) = sys_iokit | sub_iokit_common | x
const K_IO_MESSAGE_CAN_SYSTEM_SLEEP: u32 = 0xE000_0270;
const K_IO_MESSAGE_SYSTEM_WILL_SLEEP: u32 = 0xE000_0280;
const K_IO_MESSAGE_SYSTEM_HAS_POWERED_ON: u32 = 0xE000_0300;

type IOServiceInterestCallback =
    extern "C" fn(refcon: *mut c_void, service: IoObject, message_type: u32, arg: *mut c_void);

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopDefaultMode: CFStringRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;
    fn CFBooleanGetTypeID() -> CFTypeID;
    fn CFBooleanGetValue(b: CFTypeRef) -> u8;
    fn CFStringCreateWithCString(
        alloc: *const c_void,
        s: *const c_char,
        encoding: u32,
    ) -> CFStringRef;
    fn CFDictionaryGetValue(d: CFDictionaryRef, key: *const c_void) -> *const c_void;
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
    fn CFRunLoopRun();
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    fn CGGetOnlineDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayIsAsleep(display: u32) -> u32;
    fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IORegisterForSystemPower(
        refcon: *mut c_void,
        notify_port: *mut IONotificationPortRef,
        callback: IOServiceInterestCallback,
        notifier: *mut IoObject,
    ) -> IoConnect;
    fn IONotificationPortGetRunLoopSource(notify: IONotificationPortRef) -> CFRunLoopSourceRef;
    fn IOAllowPowerChange(kernel_port: IoConnect, notification_id: isize) -> i32;
}

// ---- safe wrappers --------------------------------------------------------------------------

/// Seconds since the last HID input event (0 when unknown).
pub fn hid_idle() -> Duration {
    // SAFETY: plain C function taking two integers.
    let s = unsafe {
        CGEventSourceSecondsSinceLastEventType(
            K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE,
            K_CG_ANY_INPUT_EVENT_TYPE,
        )
    };
    if s.is_finite() && s > 0.0 {
        Duration::from_secs_f64(s.min(1e9))
    } else {
        Duration::ZERO
    }
}

/// True if there is at least one online display and every one of them is asleep.
pub fn displays_asleep() -> bool {
    let mut ids = [0u32; 16];
    let mut n = 0u32;
    // SAFETY: the buffer holds `ids.len()` entries and `n` is a valid out pointer.
    let err = unsafe { CGGetOnlineDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut n) };
    if err != 0 || n == 0 {
        return false;
    }
    ids[..(n as usize).min(ids.len())]
        .iter()
        // SAFETY: display ids from CGGetOnlineDisplayList.
        .all(|d| unsafe { CGDisplayIsAsleep(*d) } != 0)
}

/// An owned CF object, released on drop.
struct Cf(CFTypeRef);

impl Cf {
    fn string(s: &CStr) -> Option<Cf> {
        // SAFETY: NUL-terminated input; returns a +1 reference or NULL.
        let r = unsafe {
            CFStringCreateWithCString(std::ptr::null(), s.as_ptr(), K_CF_STRING_ENCODING_UTF8)
        };
        (!r.is_null()).then_some(Cf(r))
    }
}

impl Drop for Cf {
    fn drop(&mut self) {
        // SAFETY: we own one reference.
        unsafe { CFRelease(self.0) }
    }
}

/// A CFBoolean value of `dict[key]`, if present and boolean.
fn dict_bool(dict: &Cf, key: &CStr) -> Option<bool> {
    let k = Cf::string(key)?;
    // SAFETY: dict is a CFDictionary we own, k a CFString we own; the value is borrowed (get rule)
    // and only inspected while `dict` is alive.
    unsafe {
        let v = CFDictionaryGetValue(dict.0, k.0);
        if v.is_null() || CFGetTypeID(v) != CFBooleanGetTypeID() {
            return None;
        }
        Some(CFBooleanGetValue(v) != 0)
    }
}

/// True if the screen is locked or this session is not on the console. False when there is no
/// window-server session (e.g. ssh).
pub fn session_locked() -> bool {
    // SAFETY: returns a +1 CFDictionary or NULL.
    let d = unsafe { CGSessionCopyCurrentDictionary() };
    if d.is_null() {
        return false;
    }
    let d = Cf(d);
    let locked = dict_bool(&d, c"CGSSessionScreenIsLocked").unwrap_or(false);
    let on_console = dict_bool(&d, c"kCGSSessionOnConsoleKey").unwrap_or(true);
    locked || !on_console
}

// ---- system power notifications (one thread per process) ------------------------------------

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
                .spawn(run_loop)
            {
                tracing::warn!(error = %e, "power: no sleep/wake notifications");
            }
            Notifier::default()
        })
    }

    fn subscribe(&self) -> mpsc::UnboundedReceiver<SystemEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.subs().push(tx);
        rx
    }

    fn subs(&self) -> std::sync::MutexGuard<'_, Vec<mpsc::UnboundedSender<SystemEvent>>> {
        self.subscribers.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn broadcast_resumed(&self) {
        self.subs()
            .retain(|tx| tx.send(SystemEvent::Resumed).is_ok());
    }

    /// Tells every subscriber and waits (bounded) until all acknowledged.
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
            let left = deadline.saturating_duration_since(StdInstant::now());
            // Ok, Disconnected (ack dropped) or Timeout: all mean "go on".
            let _ = rx.recv_timeout(left);
        }
    }
}

/// Context handed to the IOKit callback.
struct PowerCtx {
    root_port: IoConnect,
}

extern "C" fn power_callback(refcon: *mut c_void, _service: IoObject, msg: u32, arg: *mut c_void) {
    // SAFETY: refcon is the leaked `PowerCtx` registered below (lives forever).
    let ctx = unsafe { &*(refcon as *const PowerCtx) };
    let allow = || {
        // SAFETY: root port from IORegisterForSystemPower, notification id from the message.
        unsafe { IOAllowPowerChange(ctx.root_port, arg as isize) };
    };
    match msg {
        K_IO_MESSAGE_CAN_SYSTEM_SLEEP => allow(),
        K_IO_MESSAGE_SYSTEM_WILL_SLEEP => {
            if let Some(n) = NOTIFIER.get() {
                n.broadcast_suspending(SUSPEND_ACK_TIMEOUT);
            }
            allow();
        }
        K_IO_MESSAGE_SYSTEM_HAS_POWERED_ON => {
            if let Some(n) = NOTIFIER.get() {
                n.broadcast_resumed();
            }
        }
        _ => {}
    }
}

fn run_loop() {
    let ctx = Box::into_raw(Box::new(PowerCtx { root_port: 0 }));
    let mut port: IONotificationPortRef = std::ptr::null_mut();
    let mut notifier: IoObject = 0;
    // SAFETY: valid out pointers; the callback only runs inside CFRunLoopRun below, after
    // root_port is set; ctx is leaked on purpose (the registration lives as long as the process).
    unsafe {
        let root = IORegisterForSystemPower(ctx.cast(), &mut port, power_callback, &mut notifier);
        if root == 0 || port.is_null() {
            tracing::warn!("power: IORegisterForSystemPower failed; no sleep/wake notifications");
            return;
        }
        (*ctx).root_port = root;
        let src = IONotificationPortGetRunLoopSource(port);
        CFRunLoopAddSource(CFRunLoopGetCurrent(), src, kCFRunLoopDefaultMode);
        CFRunLoopRun();
    }
}

// ---- the source -----------------------------------------------------------------------------

/// Display and lock state are re-read at least this often without input (with input since the
/// last read: at once).
pub const STATE_REFRESH: Duration = Duration::from_secs(5);

/// The macOS [`IdleSource`].
#[derive(Debug, Default)]
pub struct MacIdle {
    taken: bool,
    /// Last display/lock read: when, the idle time then, display asleep, locked.
    state: Option<(StdInstant, Duration, bool, bool)>,
}

impl MacIdle {
    /// A source (sampling needs no setup; the notification thread starts on [`IdleSource::events`]).
    pub fn new() -> MacIdle {
        MacIdle::default()
    }
}

impl IdleSource for MacIdle {
    fn name(&self) -> &'static str {
        "macos"
    }

    fn caps(&self) -> SourceCaps {
        SourceCaps {
            suspend_events: true,
            display_events: false,
            lock_events: false,
        }
    }

    fn sample(&mut self) -> IdleSample {
        let idle = hid_idle();
        let now = StdInstant::now();
        // Display sleep and locking without input only happen on the system's idle timers, so
        // while there is no input they are re-read every STATE_REFRESH; any input (a hot key,
        // a hot corner, the unlock) makes the next sample re-read them.
        let cached = self.state.and_then(|(at, idle_then, asleep, locked)| {
            let since = now.saturating_duration_since(at);
            let input = idle + Duration::from_millis(500) < idle_then + since;
            (!input && since < STATE_REFRESH).then_some((asleep, locked))
        });
        let (display_asleep, locked) = cached.unwrap_or_else(|| {
            let v = (displays_asleep(), session_locked());
            self.state = Some((now, idle, v.0, v.1));
            v
        });
        IdleSample {
            idle,
            display_asleep,
            locked,
        }
    }

    fn events(&mut self) -> Option<mpsc::UnboundedReceiver<SystemEvent>> {
        if std::mem::replace(&mut self.taken, true) {
            return None;
        }
        Some(Notifier::get().subscribe())
    }
}
