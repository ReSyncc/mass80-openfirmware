//! The macOS source (`docs/contracts/sound/README.md` "macOS"): public CoreAudio only, observed with
//! property listeners, never polled.
//!
//! The logic here is written against [`Hal`], the few property calls it needs, so it compiles and is
//! unit-tested on every OS with an injected fake (no real CoreAudio in any test). The real layer is
//! `macos_sys::SysHal` (the only `unsafe`), used by [`MacSource::system`], which only `main.rs`
//! reaches through `platform_source()`.
//!
//! * **read** ([`scan`]): the default output (`dOut`: name, transport, `vmvc` level and `mute` on the
//!   output scope, each with its settable flag) and the default input (`dIn `: name, input `mute`);
//!   "microphone in use" = some HAL client but m80d runs input (`prs#`, per process `piri`, `ppid`),
//!   or without the process list any input-only device running somewhere (`gone`); neither
//!   readable: None.
//! * **apply** ([`apply`]): has-property and settable checked first (else `NoVolumeControl` /
//!   `NoMuteControl`, nothing written), the write, `Volume` also clears a settable mute that reads 1,
//!   then everything read back. A failed write is `Refused("refused")` (its status at debug).
//! * **listeners** ([`wanted`], [`Listeners`]): on the system object the defaults, the device list,
//!   the process list and `srst`; on the default output its level, mute, alive and has-changed; on the
//!   default input its mute and alive; on every process object its `piri`. A callback only wakes the
//!   source's thread ([`Wake`]), which re-reads the snapshot, moves the listeners and sends `Changed`
//!   if the snapshot differs; `srst` (the audio service restarted) adds every listener again.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;

use tokio::sync::mpsc::UnboundedSender;

use super::source::{
    reason, scalar, Capability, Input, Output, Request, Snapshot, SoundSource, SourceError,
    SourceEvent, Transport,
};

/// A CoreAudio object id.
pub type ObjectId = u32;
/// `kAudioObjectSystemObject`.
pub const SYSTEM: ObjectId = 1;

const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

/// Property selectors (macOS SDK `CoreAudio/AudioHardware*.h`, `AudioToolbox/AudioHardwareService.h`).
pub mod sel {
    use super::fourcc;
    /// `kAudioHardwarePropertyDefaultOutputDevice`.
    pub const DEFAULT_OUTPUT: u32 = fourcc(b"dOut");
    /// `kAudioHardwarePropertyDefaultInputDevice`.
    pub const DEFAULT_INPUT: u32 = fourcc(b"dIn ");
    /// `kAudioHardwarePropertyDevices`.
    pub const DEVICES: u32 = fourcc(b"dev#");
    /// `kAudioHardwarePropertyProcessObjectList`.
    pub const PROCESS_OBJECT_LIST: u32 = fourcc(b"prs#");
    /// `kAudioHardwarePropertyServiceRestarted`.
    pub const SERVICE_RESTARTED: u32 = fourcc(b"srst");
    /// `kAudioHardwarePropertyUserSessionIsActiveOrHeadless`.
    pub const USER_SESSION_ACTIVE: u32 = fourcc(b"user");
    /// `kAudioObjectPropertyName` (a CFString).
    pub const NAME: u32 = fourcc(b"lnam");
    /// `kAudioDevicePropertyTransportType`.
    pub const TRANSPORT: u32 = fourcc(b"tran");
    /// `kAudioDevicePropertyDeviceIsAlive`.
    pub const IS_ALIVE: u32 = fourcc(b"livn");
    /// `kAudioDevicePropertyDeviceHasChanged`.
    pub const HAS_CHANGED: u32 = fourcc(b"diff");
    /// `kAudioDevicePropertyDeviceIsRunningSomewhere`.
    pub const RUNNING_SOMEWHERE: u32 = fourcc(b"gone");
    /// `kAudioDevicePropertyMute` (UInt32).
    pub const MUTE: u32 = fourcc(b"mute");
    /// `kAudioDevicePropertyStreams`.
    pub const STREAMS: u32 = fourcc(b"stm#");
    /// `kAudioHardwareServiceDeviceProperty_VirtualMainVolume` (Float32).
    pub const VIRTUAL_MAIN_VOLUME: u32 = fourcc(b"vmvc");
    /// `kAudioProcessPropertyPID` (pid_t).
    pub const PROCESS_PID: u32 = fourcc(b"ppid");
    /// `kAudioProcessPropertyIsRunningInput` (UInt32).
    pub const PROCESS_RUNNING_INPUT: u32 = fourcc(b"piri");
}

/// Property scopes.
pub mod scope {
    use super::fourcc;
    /// `kAudioObjectPropertyScopeGlobal`.
    pub const GLOBAL: u32 = fourcc(b"glob");
    /// `kAudioObjectPropertyScopeInput`.
    pub const INPUT: u32 = fourcc(b"inpt");
    /// `kAudioObjectPropertyScopeOutput`.
    pub const OUTPUT: u32 = fourcc(b"outp");
}

/// A property address on the main element (`kAudioObjectPropertyElementMain`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Addr {
    /// The selector ([`sel`]).
    pub sel: u32,
    /// The scope ([`scope`]).
    pub scope: u32,
}

const fn global(sel: u32) -> Addr {
    Addr {
        sel,
        scope: scope::GLOBAL,
    }
}

/// The output's level.
pub const OUT_VOLUME: Addr = Addr {
    sel: sel::VIRTUAL_MAIN_VOLUME,
    scope: scope::OUTPUT,
};
/// The output's mute.
pub const OUT_MUTE: Addr = Addr {
    sel: sel::MUTE,
    scope: scope::OUTPUT,
};
/// The microphone's mute.
pub const IN_MUTE: Addr = Addr {
    sel: sel::MUTE,
    scope: scope::INPUT,
};

/// The transport for a `kAudioDevicePropertyTransportType` code (README "macOS").
pub fn transport_of(code: u32) -> Transport {
    match &code.to_be_bytes() {
        b"bltn" => Transport::BuiltIn,
        b"usb " => Transport::Usb,
        b"blue" | b"blea" => Transport::Bluetooth,
        b"hdmi" => Transport::Hdmi,
        b"dprt" => Transport::DisplayPort,
        b"airp" => Transport::Airplay,
        b"virt" => Transport::Virtual,
        b"grup" => Transport::Aggregate,
        _ => Transport::Other,
    }
}

/// Wakes the source's thread from the listener callbacks.
#[derive(Debug, Default)]
pub struct Wake {
    st: Mutex<WakeState>,
    cv: Condvar,
}

#[derive(Debug, Default)]
struct WakeState {
    pending: bool,
    restarted: bool,
    stop: bool,
}

impl Wake {
    fn lock(&self) -> MutexGuard<'_, WakeState> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A listener fired (`restarted`: one of its properties was `srst`). Never blocks for long and
    /// never panics (it runs on a HAL thread, inside a C callback).
    pub fn notify(&self, restarted: bool) {
        let mut s = self.lock();
        s.pending = true;
        s.restarted |= restarted;
        self.cv.notify_all();
    }

    /// Asks the waiting thread to end.
    pub fn stop(&self) {
        self.lock().stop = true;
        self.cv.notify_all();
    }

    /// Clears everything (before a thread starts waiting).
    pub fn reset(&self) {
        *self.lock() = WakeState::default();
    }

    /// Waits for a notification or the stop; returns `(stop, restarted)` and clears them.
    pub fn wait(&self) -> (bool, bool) {
        let mut s = self.lock();
        while !s.pending && !s.stop {
            s = self.cv.wait(s).unwrap_or_else(|e| e.into_inner());
        }
        s.pending = false;
        (s.stop, std::mem::take(&mut s.restarted))
    }
}

/// The property access the source needs (the FFI in `macos_sys`; tests inject a fake). Failures are
/// the `OSStatus`.
pub trait Hal: Send + Sync + 'static {
    /// `AudioObjectHasProperty`.
    fn has(&self, obj: ObjectId, a: Addr) -> bool;
    /// `AudioObjectIsPropertySettable` (false when it fails).
    fn settable(&self, obj: ObjectId, a: Addr) -> bool;
    /// A UInt32 property.
    fn get_u32(&self, obj: ObjectId, a: Addr) -> Result<u32, i32>;
    /// A SInt32 property (`ppid`).
    fn get_i32(&self, obj: ObjectId, a: Addr) -> Result<i32, i32>;
    /// A Float32 property.
    fn get_f32(&self, obj: ObjectId, a: Addr) -> Result<f32, i32>;
    /// A CFString property, as UTF-8.
    fn get_string(&self, obj: ObjectId, a: Addr) -> Result<String, i32>;
    /// An AudioObjectID array property.
    fn get_objects(&self, obj: ObjectId, a: Addr) -> Result<Vec<ObjectId>, i32>;
    /// Writes a UInt32 property.
    fn set_u32(&self, obj: ObjectId, a: Addr, v: u32) -> Result<(), i32>;
    /// Writes a Float32 property.
    fn set_f32(&self, obj: ObjectId, a: Addr, v: f32) -> Result<(), i32>;
    /// `AudioObjectAddPropertyListener` with the layer's callback, which notifies [`Hal::wake`].
    fn add_listener(&self, obj: ObjectId, a: Addr) -> Result<(), i32>;
    /// `AudioObjectRemovePropertyListener` of the same callback.
    fn remove_listener(&self, obj: ObjectId, a: Addr);
    /// What the callbacks notify.
    fn wake(&self) -> &Wake;
}

fn refused(what: &str, status: i32) -> SourceError {
    tracing::debug!(status, what, "sound: CoreAudio refused a write");
    SourceError::Refused("refused".into())
}

/// The default device of `selector`; `Err` when the system object cannot be read.
fn default_device<H: Hal>(h: &H, selector: u32) -> Result<Option<ObjectId>, SourceError> {
    match h.get_u32(SYSTEM, global(selector)) {
        Ok(0) => Ok(None),
        Ok(d) => Ok(Some(d)),
        Err(st) => Err(SourceError::Refused(format!(
            "the system object cannot be read ({st})"
        ))),
    }
}

fn output_of<H: Hal>(h: &H, dev: ObjectId) -> Output {
    let volume = h
        .has(dev, OUT_VOLUME)
        .then(|| h.get_f32(dev, OUT_VOLUME).ok())
        .flatten();
    let muted = h
        .has(dev, OUT_MUTE)
        .then(|| h.get_u32(dev, OUT_MUTE).ok().map(|v| v != 0))
        .flatten();
    Output {
        name: h.get_string(dev, global(sel::NAME)).unwrap_or_default(),
        transport: h
            .get_u32(dev, global(sel::TRANSPORT))
            .map_or(Transport::Other, transport_of),
        volume,
        volume_settable: volume.is_some() && h.settable(dev, OUT_VOLUME),
        muted,
        mute_settable: muted.is_some() && h.settable(dev, OUT_MUTE),
    }
}

fn input_of<H: Hal>(h: &H, dev: ObjectId) -> Input {
    let muted = h
        .has(dev, IN_MUTE)
        .then(|| h.get_u32(dev, IN_MUTE).ok().map(|v| v != 0))
        .flatten();
    Input {
        name: h.get_string(dev, global(sel::NAME)).unwrap_or_default(),
        muted,
        mute_settable: muted.is_some() && h.settable(dev, IN_MUTE),
    }
}

fn streams<H: Hal>(h: &H, dev: ObjectId, sc: u32) -> usize {
    h.get_objects(
        dev,
        Addr {
            sel: sel::STREAMS,
            scope: sc,
        },
    )
    .map_or(0, |v| v.len())
}

/// The HAL's client processes, when the system has the process list (macOS 14 and later).
fn processes<H: Hal>(h: &H) -> Option<Vec<ObjectId>> {
    let a = global(sel::PROCESS_OBJECT_LIST);
    if !h.has(SYSTEM, a) {
        return None;
    }
    h.get_objects(SYSTEM, a).ok()
}

/// README "Microphone in use": some HAL client but `own_pid` runs input; without the process list,
/// some device with input streams and no output streams is running somewhere; neither: None.
pub fn mic_in_use<H: Hal>(h: &H, procs: Option<&[ObjectId]>, own_pid: i32) -> Option<bool> {
    if let Some(procs) = procs {
        return Some(procs.iter().any(|&p| {
            h.get_i32(p, global(sel::PROCESS_PID)).ok() != Some(own_pid)
                && h
                    .get_u32(p, global(sel::PROCESS_RUNNING_INPUT))
                    .is_ok_and(|v| v != 0)
        }));
    }
    let devs = h.get_objects(SYSTEM, global(sel::DEVICES)).ok()?;
    let mut readable = false;
    for d in devs {
        if streams(h, d, scope::INPUT) == 0 || streams(h, d, scope::OUTPUT) > 0 {
            continue;
        }
        if let Ok(v) = h.get_u32(d, global(sel::RUNNING_SOMEWHERE)) {
            if v != 0 {
                return Some(true);
            }
            readable = true;
        }
    }
    readable.then_some(false)
}

/// What one read sees: the snapshot and the objects the listeners follow.
#[derive(Debug, Clone, PartialEq)]
pub struct Scan {
    /// The snapshot.
    pub snapshot: Snapshot,
    /// The default output device.
    pub output: Option<ObjectId>,
    /// The default input device.
    pub input: Option<ObjectId>,
    /// The process objects (empty without the list).
    pub processes: Vec<ObjectId>,
}

/// One read of the current devices.
pub fn scan<H: Hal>(h: &H, own_pid: i32) -> Result<Scan, SourceError> {
    let out = default_device(h, sel::DEFAULT_OUTPUT)?;
    let inp = default_device(h, sel::DEFAULT_INPUT)?;
    let procs = processes(h);
    Ok(Scan {
        snapshot: Snapshot {
            output: out.map(|d| output_of(h, d)),
            input: inp.map(|d| input_of(h, d)),
            mic_in_use: mic_in_use(h, procs.as_deref(), own_pid),
        },
        output: out,
        input: inp,
        processes: procs.unwrap_or_default(),
    })
}

/// Applies `req` to the current default device (README "macOS" apply) and reads everything back.
pub fn apply<H: Hal>(h: &H, req: Request, own_pid: i32) -> Result<Snapshot, SourceError> {
    match req {
        Request::Volume(p) => {
            let dev = default_device(h, sel::DEFAULT_OUTPUT)?.ok_or(SourceError::NoOutput)?;
            if !h.has(dev, OUT_VOLUME) || !h.settable(dev, OUT_VOLUME) {
                return Err(SourceError::NoVolumeControl);
            }
            h.set_f32(dev, OUT_VOLUME, scalar(p))
                .map_err(|st| refused("volume", st))?;
            if h.has(dev, OUT_MUTE)
                && h.settable(dev, OUT_MUTE)
                && h.get_u32(dev, OUT_MUTE).is_ok_and(|v| v != 0)
            {
                h.set_u32(dev, OUT_MUTE, 0)
                    .map_err(|st| refused("unmute", st))?;
            }
        }
        Request::Mute(m) => {
            let dev = default_device(h, sel::DEFAULT_OUTPUT)?.ok_or(SourceError::NoOutput)?;
            if !h.has(dev, OUT_MUTE) || !h.settable(dev, OUT_MUTE) {
                return Err(SourceError::NoMuteControl);
            }
            h.set_u32(dev, OUT_MUTE, u32::from(m))
                .map_err(|st| refused("mute", st))?;
        }
        Request::MicMute(m) => {
            let dev = default_device(h, sel::DEFAULT_INPUT)?.ok_or(SourceError::NoMicrophone)?;
            if !h.has(dev, IN_MUTE) || !h.settable(dev, IN_MUTE) {
                return Err(SourceError::NoMuteControl);
            }
            h.set_u32(dev, IN_MUTE, u32::from(m))
                .map_err(|st| refused("mic mute", st))?;
        }
    }
    scan(h, own_pid).map(|s| s.snapshot)
}

/// The listeners for these devices and processes.
pub fn wanted(
    output: Option<ObjectId>,
    input: Option<ObjectId>,
    processes: &[ObjectId],
) -> BTreeSet<(ObjectId, Addr)> {
    let mut w: BTreeSet<(ObjectId, Addr)> = [
        sel::DEFAULT_OUTPUT,
        sel::DEFAULT_INPUT,
        sel::DEVICES,
        sel::PROCESS_OBJECT_LIST,
        sel::SERVICE_RESTARTED,
    ]
    .into_iter()
    .map(|s| (SYSTEM, global(s)))
    .collect();
    if let Some(d) = output {
        for a in [
            OUT_VOLUME,
            OUT_MUTE,
            global(sel::IS_ALIVE),
            global(sel::HAS_CHANGED),
        ] {
            w.insert((d, a));
        }
    }
    if let Some(d) = input {
        w.insert((d, IN_MUTE));
        w.insert((d, global(sel::IS_ALIVE)));
    }
    for &p in processes {
        w.insert((p, global(sel::PROCESS_RUNNING_INPUT)));
    }
    w
}

/// The listeners installed now.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Listeners {
    added: BTreeSet<(ObjectId, Addr)>,
}

impl Listeners {
    /// Installs `want` and removes what is no longer wanted (a property an object lacks is not
    /// added, and tried again at the next sync). True when a listener was added.
    pub fn sync<H: Hal>(&mut self, h: &H, want: &BTreeSet<(ObjectId, Addr)>) -> bool {
        let gone: Vec<_> = self.added.difference(want).copied().collect();
        for (o, a) in gone {
            h.remove_listener(o, a);
            self.added.remove(&(o, a));
        }
        let new: Vec<_> = want.difference(&self.added).copied().collect();
        let mut added = false;
        for (o, a) in new {
            if h.has(o, a) && h.add_listener(o, a).is_ok() {
                self.added.insert((o, a));
                added = true;
            }
        }
        added
    }

    /// Removes every listener.
    pub fn clear<H: Hal>(&mut self, h: &H) {
        for (o, a) in std::mem::take(&mut self.added) {
            h.remove_listener(o, a);
        }
    }

    /// The listeners installed now.
    pub fn installed(&self) -> &BTreeSet<(ObjectId, Addr)> {
        &self.added
    }
}

/// What a read and a send are done under, so a request's read-back and the thread's reports keep
/// their order.
#[derive(Debug, Default)]
struct Io {
    events: Option<UnboundedSender<SourceEvent>>,
    last: Option<Snapshot>,
}

impl Io {
    fn report(&mut self, s: &Snapshot) {
        if self.last.as_ref() == Some(s) {
            return;
        }
        if let Some(tx) = &self.events {
            self.last = Some(s.clone());
            let _ = tx.send(SourceEvent::Changed(s.clone()));
        }
    }
}

struct Shared<H: Hal> {
    hal: H,
    io: Mutex<Io>,
    own_pid: i32,
}

impl<H: Hal> Shared<H> {
    fn io(&self) -> MutexGuard<'_, Io> {
        self.io.lock().unwrap_or_else(|e| e.into_inner())
    }
}

struct Running {
    thread: JoinHandle<()>,
    alive: Arc<AtomicBool>,
}

/// The macOS source over a property layer.
pub struct MacSource<H: Hal> {
    shared: Arc<Shared<H>>,
    running: Mutex<Option<Running>>,
}

impl<H: Hal> std::fmt::Debug for MacSource<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MacSource").finish()
    }
}

#[cfg(target_os = "macos")]
impl MacSource<super::macos_sys::SysHal> {
    /// The real source (CoreAudio).
    pub fn system() -> Self {
        MacSource::new(super::macos_sys::SysHal::new())
    }
}

impl<H: Hal> MacSource<H> {
    /// A source over `hal`, excluding this process from "microphone in use".
    pub fn new(hal: H) -> Self {
        Self::with_pid(hal, std::process::id() as i32)
    }

    /// A source over `hal` excluding `own_pid`.
    pub fn with_pid(hal: H, own_pid: i32) -> Self {
        MacSource {
            shared: Arc::new(Shared {
                hal,
                io: Mutex::new(Io::default()),
                own_pid,
            }),
            running: Mutex::new(None),
        }
    }

    /// The property layer (tests).
    pub fn hal(&self) -> &H {
        &self.shared.hal
    }
}

/// The source's thread: the system object checked first (unreadable: `unavailable` /
/// `coreaudio_failed`, and the thread ends), then read, listen, wait, until stopped.
fn run<H: Hal>(sh: &Shared<H>, alive: &AtomicBool, events: &UnboundedSender<SourceEvent>) {
    let h = &sh.hal;
    if let Err(st) = h.get_u32(SYSTEM, global(sel::DEFAULT_OUTPUT)) {
        tracing::debug!(status = st, "sound: CoreAudio's system object cannot be read");
        sh.io().events = None;
        let _ = events.send(SourceEvent::Capability(Capability::unavailable(
            reason::COREAUDIO_FAILED,
        )));
        alive.store(false, Ordering::SeqCst);
        return;
    }
    tracing::debug!(
        active = ?h.get_u32(SYSTEM, global(sel::USER_SESSION_ACTIVE)).ok(),
        "sound: this user's audio session is active (or headless)"
    );
    let _ = events.send(SourceEvent::Capability(Capability::full()));
    let mut listeners = Listeners::default();
    let mut stop = false;
    while !stop {
        {
            let mut io = sh.io();
            match scan(h, sh.own_pid) {
                Ok(s) => {
                    // a change between the read and a new listener is not missed: read again
                    let s = if listeners.sync(h, &wanted(s.output, s.input, &s.processes)) {
                        scan(h, sh.own_pid).unwrap_or(s)
                    } else {
                        s
                    };
                    io.report(&s.snapshot);
                }
                Err(e) => {
                    tracing::debug!(error = %e, "sound: CoreAudio read failed");
                    let _ = listeners.sync(h, &wanted(None, None, &[]));
                }
            }
        }
        let (stopped, restarted) = h.wake().wait();
        stop = stopped;
        if restarted && !stop {
            tracing::info!("sound: the audio service restarted; listening again");
            listeners.clear(h);
        }
    }
    listeners.clear(h);
    alive.store(false, Ordering::SeqCst);
}

impl<H: Hal> SoundSource for MacSource<H> {
    /// Returns at once: every CoreAudio call, the first included, runs on the source's thread.
    fn start(&self, events: UnboundedSender<SourceEvent>) -> Result<(), SourceError> {
        self.stop();
        {
            let mut io = self.shared.io();
            io.events = Some(events.clone());
            io.last = None;
        }
        self.shared.hal.wake().reset();
        let alive = Arc::new(AtomicBool::new(true));
        let (sh, a2) = (self.shared.clone(), alive.clone());
        let thread = std::thread::Builder::new()
            .name("sound-coreaudio".into())
            .spawn(move || run(&sh, &a2, &events))
            .map_err(|e| SourceError::Refused(e.to_string()))?;
        *self.running.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running { thread, alive });
        Ok(())
    }

    fn stop(&self) {
        let r = self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(r) = r {
            self.shared.hal.wake().stop();
            let _ = r.thread.join();
            debug_assert!(!r.alive.load(Ordering::SeqCst));
        }
        self.shared.io().events = None;
    }

    fn read(&self) -> Result<Snapshot, SourceError> {
        let _io = self.shared.io();
        scan(&self.shared.hal, self.shared.own_pid).map(|s| s.snapshot)
    }

    fn apply(&self, req: Request) -> Result<Snapshot, SourceError> {
        let mut io = self.shared.io();
        let s = apply(&self.shared.hal, req, self.shared.own_pid)?;
        io.report(&s);
        Ok(s)
    }
}

impl<H: Hal> Drop for MacSource<H> {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};
    use std::time::Duration;

    #[derive(Debug, Clone, PartialEq)]
    enum Val {
        U32(u32),
        I32(i32),
        F32(f32),
        Str(String),
        Objs(Vec<ObjectId>),
    }

    /// A property layer in memory: values, settable flags, the writes and the listeners.
    #[derive(Debug, Default)]
    struct FakeHal {
        props: Mutex<HashMap<(ObjectId, Addr), Val>>,
        settable: Mutex<HashSet<(ObjectId, Addr)>>,
        writes: Mutex<Vec<(ObjectId, Addr, f64)>>,
        listeners: Mutex<BTreeSet<(ObjectId, Addr)>>,
        adds: Mutex<u32>,
        fail_writes: Mutex<Option<i32>>,
        broken: Mutex<bool>,
        wake: Wake,
    }

    fn l<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
        m.lock().unwrap()
    }

    impl FakeHal {
        fn put(&self, o: ObjectId, a: Addr, v: Val) {
            l(&self.props).insert((o, a), v);
        }
        fn put_settable(&self, o: ObjectId, a: Addr, v: Val) {
            self.put(o, a, v);
            l(&self.settable).insert((o, a));
        }
        fn get(&self, o: ObjectId, a: Addr) -> Result<Val, i32> {
            if *l(&self.broken) {
                return Err(-1);
            }
            l(&self.props).get(&(o, a)).cloned().ok_or(0x77686f3f) // 'who?'
        }
        fn write(&self, o: ObjectId, a: Addr, v: Val, n: f64) -> Result<(), i32> {
            if let Some(st) = *l(&self.fail_writes) {
                return Err(st);
            }
            l(&self.writes).push((o, a, n));
            self.put(o, a, v);
            Ok(())
        }
    }

    impl Hal for FakeHal {
        fn has(&self, o: ObjectId, a: Addr) -> bool {
            l(&self.props).contains_key(&(o, a))
        }
        fn settable(&self, o: ObjectId, a: Addr) -> bool {
            l(&self.settable).contains(&(o, a))
        }
        fn get_u32(&self, o: ObjectId, a: Addr) -> Result<u32, i32> {
            match self.get(o, a)? {
                Val::U32(v) => Ok(v),
                _ => Err(1),
            }
        }
        fn get_i32(&self, o: ObjectId, a: Addr) -> Result<i32, i32> {
            match self.get(o, a)? {
                Val::I32(v) => Ok(v),
                _ => Err(1),
            }
        }
        fn get_f32(&self, o: ObjectId, a: Addr) -> Result<f32, i32> {
            match self.get(o, a)? {
                Val::F32(v) => Ok(v),
                _ => Err(1),
            }
        }
        fn get_string(&self, o: ObjectId, a: Addr) -> Result<String, i32> {
            match self.get(o, a)? {
                Val::Str(v) => Ok(v),
                _ => Err(1),
            }
        }
        fn get_objects(&self, o: ObjectId, a: Addr) -> Result<Vec<ObjectId>, i32> {
            match self.get(o, a)? {
                Val::Objs(v) => Ok(v),
                _ => Err(1),
            }
        }
        fn set_u32(&self, o: ObjectId, a: Addr, v: u32) -> Result<(), i32> {
            self.write(o, a, Val::U32(v), f64::from(v))
        }
        fn set_f32(&self, o: ObjectId, a: Addr, v: f32) -> Result<(), i32> {
            self.write(o, a, Val::F32(v), f64::from(v))
        }
        fn add_listener(&self, o: ObjectId, a: Addr) -> Result<(), i32> {
            *l(&self.adds) += 1;
            assert!(l(&self.listeners).insert((o, a)), "added twice: {o} {a:?}");
            Ok(())
        }
        fn remove_listener(&self, o: ObjectId, a: Addr) {
            assert!(l(&self.listeners).remove(&(o, a)), "not added: {o} {a:?}");
        }
        fn wake(&self) -> &Wake {
            &self.wake
        }
    }

    const SPEAKERS: ObjectId = 70;
    const MIC: ObjectId = 80;
    const HDMI: ObjectId = 90;
    const OWN: i32 = 4242;

    /// Built-in speakers at 0.5 (settable volume and mute) and the built-in microphone, with the
    /// process list: m80d itself (running input, excluded) and one other client.
    fn mac() -> FakeHal {
        let h = FakeHal::default();
        h.put(SYSTEM, global(sel::DEFAULT_OUTPUT), Val::U32(SPEAKERS));
        h.put(SYSTEM, global(sel::DEFAULT_INPUT), Val::U32(MIC));
        h.put(SYSTEM, global(sel::DEVICES), Val::Objs(vec![SPEAKERS, MIC]));
        h.put(SYSTEM, global(sel::PROCESS_OBJECT_LIST), Val::Objs(vec![500, 501]));
        h.put(SYSTEM, global(sel::SERVICE_RESTARTED), Val::U32(0));
        h.put(SPEAKERS, global(sel::NAME), Val::Str("MacBook Pro Speakers".into()));
        h.put(SPEAKERS, global(sel::TRANSPORT), Val::U32(fourcc(b"bltn")));
        h.put(SPEAKERS, global(sel::IS_ALIVE), Val::U32(1));
        h.put(SPEAKERS, global(sel::HAS_CHANGED), Val::U32(0));
        h.put_settable(SPEAKERS, OUT_VOLUME, Val::F32(0.5));
        h.put_settable(SPEAKERS, OUT_MUTE, Val::U32(0));
        h.put(MIC, global(sel::NAME), Val::Str("MacBook Pro Microphone".into()));
        h.put(MIC, global(sel::IS_ALIVE), Val::U32(1));
        h.put_settable(MIC, IN_MUTE, Val::U32(0));
        h.put(500, global(sel::PROCESS_PID), Val::I32(OWN));
        h.put(500, global(sel::PROCESS_RUNNING_INPUT), Val::U32(1));
        h.put(501, global(sel::PROCESS_PID), Val::I32(77));
        h.put(501, global(sel::PROCESS_RUNNING_INPUT), Val::U32(0));
        h
    }

    #[test]
    fn the_transport_table() {
        for (code, t) in [
            (b"bltn", Transport::BuiltIn),
            (b"usb ", Transport::Usb),
            (b"blue", Transport::Bluetooth),
            (b"blea", Transport::Bluetooth),
            (b"hdmi", Transport::Hdmi),
            (b"dprt", Transport::DisplayPort),
            (b"airp", Transport::Airplay),
            (b"virt", Transport::Virtual),
            (b"grup", Transport::Aggregate),
            (b"thun", Transport::Other),
            (b"pci ", Transport::Other),
        ] {
            assert_eq!(transport_of(fourcc(code)), t, "{}", String::from_utf8_lossy(code));
        }
        assert_eq!(sel::DEFAULT_INPUT, 0x6449_6e20);
        assert_eq!(scope::OUTPUT, 0x6f75_7470);
    }

    #[test]
    fn a_scan_reads_the_defaults_with_their_settable_flags() {
        let h = mac();
        let s = scan(&h, OWN).unwrap();
        let o = s.snapshot.output.as_ref().unwrap();
        assert_eq!(o.name, "MacBook Pro Speakers");
        assert_eq!(o.transport, Transport::BuiltIn);
        assert_eq!((o.volume, o.volume_settable), (Some(0.5), true));
        assert_eq!((o.muted, o.mute_settable), (Some(false), true));
        let i = s.snapshot.input.as_ref().unwrap();
        assert_eq!((i.muted, i.mute_settable), (Some(false), true));
        assert_eq!(s.snapshot.mic_in_use, Some(false), "m80d's own pid is excluded");
        assert_eq!((s.output, s.input), (Some(SPEAKERS), Some(MIC)));
        assert_eq!(s.processes, [500, 501]);
        // readable but not settable: not a control
        l(&h.settable).remove(&(SPEAKERS, OUT_VOLUME));
        let o = scan(&h, OWN).unwrap().snapshot.output.unwrap();
        assert_eq!((o.volume, o.volume_settable), (Some(0.5), false));
        // no default devices
        h.put(SYSTEM, global(sel::DEFAULT_OUTPUT), Val::U32(0));
        h.put(SYSTEM, global(sel::DEFAULT_INPUT), Val::U32(0));
        let s = scan(&h, OWN).unwrap();
        assert_eq!((s.snapshot.output, s.snapshot.input), (None, None));
        // the system object cannot be read
        *l(&h.broken) = true;
        assert!(matches!(scan(&h, OWN), Err(SourceError::Refused(_))));
    }

    #[test]
    fn an_hdmi_output_has_no_controls_and_refuses_without_writing() {
        let h = mac();
        h.put(SYSTEM, global(sel::DEFAULT_OUTPUT), Val::U32(HDMI));
        h.put(HDMI, global(sel::NAME), Val::Str("LG HDR 4K".into()));
        h.put(HDMI, global(sel::TRANSPORT), Val::U32(fourcc(b"hdmi")));
        let o = scan(&h, OWN).unwrap().snapshot.output.unwrap();
        assert_eq!(o.transport, Transport::Hdmi);
        assert_eq!((o.volume, o.muted), (None, None));
        assert!(!o.volume_settable && !o.mute_settable);
        assert_eq!(apply(&h, Request::Volume(60), OWN), Err(SourceError::NoVolumeControl));
        assert_eq!(apply(&h, Request::Mute(false), OWN), Err(SourceError::NoMuteControl));
        // a mute that exists but cannot be set
        h.put(HDMI, OUT_MUTE, Val::U32(0));
        assert_eq!(apply(&h, Request::Mute(true), OWN), Err(SourceError::NoMuteControl));
        assert!(l(&h.writes).is_empty(), "nothing written");
    }

    #[test]
    fn volume_unmutes_only_a_settable_muted_output() {
        let h = mac();
        // not muted: one write, the level
        let s = apply(&h, Request::Volume(35), OWN).unwrap();
        assert_eq!(*l(&h.writes), [(SPEAKERS, OUT_VOLUME, f64::from(0.35f32))]);
        assert_eq!(s.output.unwrap().volume, Some(0.35));
        // muted: the level, then the mute cleared
        l(&h.writes).clear();
        h.put(SPEAKERS, OUT_MUTE, Val::U32(1));
        let s = apply(&h, Request::Volume(40), OWN).unwrap();
        assert_eq!(
            *l(&h.writes),
            [
                (SPEAKERS, OUT_VOLUME, f64::from(0.4f32)),
                (SPEAKERS, OUT_MUTE, 0.0)
            ]
        );
        assert_eq!(s.output.unwrap().muted, Some(false));
        // muted, the mute not settable: only the level
        l(&h.writes).clear();
        h.put(SPEAKERS, OUT_MUTE, Val::U32(1));
        l(&h.settable).remove(&(SPEAKERS, OUT_MUTE));
        let s = apply(&h, Request::Volume(45), OWN).unwrap();
        assert_eq!(l(&h.writes).len(), 1);
        assert_eq!(s.output.unwrap().muted, Some(true));
    }

    #[test]
    fn mutes_write_their_device_and_missing_devices_are_errors() {
        let h = mac();
        apply(&h, Request::Mute(true), OWN).unwrap();
        let s = apply(&h, Request::MicMute(true), OWN).unwrap();
        assert_eq!(
            *l(&h.writes),
            [(SPEAKERS, OUT_MUTE, 1.0), (MIC, IN_MUTE, 1.0)]
        );
        assert_eq!(s.input.unwrap().muted, Some(true));
        assert_eq!(s.output.unwrap().muted, Some(true));
        // a failed write
        *l(&h.fail_writes) = Some(-50);
        assert_eq!(
            apply(&h, Request::Mute(false), OWN),
            Err(SourceError::Refused("refused".into()))
        );
        *l(&h.fail_writes) = None;
        h.put(SYSTEM, global(sel::DEFAULT_INPUT), Val::U32(0));
        assert_eq!(apply(&h, Request::MicMute(false), OWN), Err(SourceError::NoMicrophone));
        h.put(SYSTEM, global(sel::DEFAULT_OUTPUT), Val::U32(0));
        assert_eq!(apply(&h, Request::Volume(1), OWN), Err(SourceError::NoOutput));
        assert_eq!(apply(&h, Request::Mute(true), OWN), Err(SourceError::NoOutput));
    }

    #[test]
    fn in_use_from_the_process_list_excluding_m80d() {
        let h = mac();
        let procs = [500, 501];
        assert_eq!(mic_in_use(&h, Some(&procs), OWN), Some(false));
        h.put(501, global(sel::PROCESS_RUNNING_INPUT), Val::U32(1));
        assert_eq!(mic_in_use(&h, Some(&procs), OWN), Some(true));
        // m80d itself is not counted however it reads
        assert_eq!(mic_in_use(&h, Some(&[500]), OWN), Some(false));
        assert_eq!(mic_in_use(&h, Some(&[500]), 1), Some(true), "another pid would be");
        assert_eq!(mic_in_use(&h, Some(&[]), OWN), Some(false));
    }

    #[test]
    fn in_use_falls_back_to_input_only_devices() {
        let h = mac();
        l(&h.props).remove(&(SYSTEM, global(sel::PROCESS_OBJECT_LIST)));
        let st = |_dev: ObjectId, sc: u32| Addr {
            sel: sel::STREAMS,
            scope: sc,
        };
        let headset = 95;
        h.put(SYSTEM, global(sel::DEVICES), Val::Objs(vec![SPEAKERS, MIC, headset]));
        h.put(SPEAKERS, st(SPEAKERS, scope::OUTPUT), Val::Objs(vec![1]));
        h.put(MIC, st(MIC, scope::INPUT), Val::Objs(vec![2]));
        h.put(headset, st(headset, scope::INPUT), Val::Objs(vec![3]));
        h.put(headset, st(headset, scope::OUTPUT), Val::Objs(vec![4]));
        // a combined device running (it may only be playing) does not count
        h.put(headset, global(sel::RUNNING_SOMEWHERE), Val::U32(1));
        h.put(SPEAKERS, global(sel::RUNNING_SOMEWHERE), Val::U32(1));
        h.put(MIC, global(sel::RUNNING_SOMEWHERE), Val::U32(0));
        let s = scan(&h, OWN).unwrap();
        assert_eq!(s.snapshot.mic_in_use, Some(false));
        assert!(s.processes.is_empty());
        h.put(MIC, global(sel::RUNNING_SOMEWHERE), Val::U32(1));
        assert_eq!(mic_in_use(&h, None, OWN), Some(true));
        // no input-only device readable: cannot tell
        l(&h.props).remove(&(MIC, global(sel::RUNNING_SOMEWHERE)));
        assert_eq!(mic_in_use(&h, None, OWN), None);
        l(&h.props).remove(&(MIC, st(MIC, scope::INPUT)));
        h.put(MIC, global(sel::RUNNING_SOMEWHERE), Val::U32(1));
        assert_eq!(mic_in_use(&h, None, OWN), None);
    }

    #[test]
    fn listeners_move_with_the_default_devices_and_processes() {
        let h = mac();
        let mut ls = Listeners::default();
        ls.sync(&h, &wanted(Some(SPEAKERS), Some(MIC), &[500, 501]));
        let added = l(&h.listeners).clone();
        assert!(added.contains(&(SYSTEM, global(sel::SERVICE_RESTARTED))));
        assert!(added.contains(&(SPEAKERS, OUT_VOLUME)));
        assert!(added.contains(&(MIC, IN_MUTE)));
        assert!(added.contains(&(501, global(sel::PROCESS_RUNNING_INPUT))));
        assert_eq!(&added, ls.installed());
        assert_eq!(added.len(), 5 + 4 + 2 + 2);
        // headphones become the default output, a client leaves
        let phones = 71;
        h.put_settable(phones, OUT_VOLUME, Val::F32(0.2));
        h.put(phones, global(sel::IS_ALIVE), Val::U32(1));
        ls.sync(&h, &wanted(Some(phones), Some(MIC), &[500]));
        let now = l(&h.listeners).clone();
        assert!(now.iter().all(|(o, _)| *o != SPEAKERS), "{now:?}");
        assert!(now.contains(&(phones, OUT_VOLUME)));
        assert!(!now.contains(&(phones, OUT_MUTE)), "a property it lacks is not added");
        assert!(!now.contains(&(501, global(sel::PROCESS_RUNNING_INPUT))));
        // the same again: nothing added or removed
        let adds = *l(&h.adds);
        ls.sync(&h, &wanted(Some(phones), Some(MIC), &[500]));
        assert_eq!(*l(&h.adds), adds);
        ls.clear(&h);
        assert!(l(&h.listeners).is_empty());
    }

    fn next(rx: &mut tokio::sync::mpsc::UnboundedReceiver<SourceEvent>) -> SourceEvent {
        let t0 = std::time::Instant::now();
        loop {
            if let Ok(e) = rx.try_recv() {
                return e;
            }
            assert!(t0.elapsed() < Duration::from_secs(30), "no event");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The source's thread over the fake layer: the first snapshot, a change reported once when a
    /// listener fires, nothing for an unchanged one, `srst` adding every listener again, a request's
    /// read-back reported, and `stop` removing every listener.
    #[test]
    fn the_thread_reports_changes_once_and_cleans_up() {
        let src = MacSource::with_pid(mac(), OWN);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        src.start(tx).unwrap();
        assert_eq!(next(&mut rx), SourceEvent::Capability(Capability::full()));
        let SourceEvent::Changed(first) = next(&mut rx) else {
            panic!()
        };
        assert_eq!(first.output.as_ref().unwrap().volume, Some(0.5));
        let h = src.hal();
        // the volume keys
        h.put(SPEAKERS, OUT_VOLUME, Val::F32(0.75));
        h.wake.notify(false);
        let SourceEvent::Changed(s) = next(&mut rx) else {
            panic!()
        };
        assert_eq!(s.output.as_ref().unwrap().volume, Some(0.75));
        // a callback with nothing changed: nothing reported
        h.wake.notify(false);
        std::thread::sleep(Duration::from_millis(50));
        assert!(rx.try_recv().is_err());
        // the audio service restarted: every listener again
        let before = *l(&h.adds);
        let n = l(&h.listeners).len();
        h.wake.notify(true);
        let t0 = std::time::Instant::now();
        while *l(&h.adds) < before + n as u32 {
            assert!(t0.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
        }
        // a request's read-back is reported (and not again by the thread)
        let after = src.apply(Request::Mute(true)).unwrap();
        assert_eq!(next(&mut rx), SourceEvent::Changed(after.clone()));
        h.wake.notify(false);
        std::thread::sleep(Duration::from_millis(50));
        assert!(rx.try_recv().is_err());
        src.stop();
        assert!(l(&h.listeners).is_empty());
        src.stop();
        // a read while stopped
        assert_eq!(src.read().unwrap(), after);
        // the system object cannot be read: unavailable, coreaudio_failed (start itself returns at
        // once; the thread reports it and ends)
        *l(&h.broken) = true;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        src.start(tx).unwrap();
        assert_eq!(
            next(&mut rx),
            SourceEvent::Capability(Capability::unavailable("coreaudio_failed"))
        );
        src.stop();
        assert!(rx.try_recv().is_err());
    }
}
