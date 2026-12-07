//! The Windows source (`docs/contracts/sound/README.md` "Windows"): the documented endpoint and
//! session APIs through the `windows` crate 0.62 (features listed in `host/crates/m80d/Cargo.toml`).
//!
//! **Compile-checked only where a Windows target is available; never run in this wave** (no Windows
//! machine, and no Windows target on the development Mac): what must be verified on one is the
//! study's §3 list, copied into `host/docs/ipc/sound.md`. The mappings ([`transport_for`],
//! [`bus_of`], [`in_use`]) are pure and unit-tested on every OS.
//!
//! COM (MTA) runs on the source's own thread: an `IMMDeviceEnumerator` with an
//! `IMMNotificationClient` (default device, state, added, removed), `IAudioEndpointVolume` on the
//! default render and capture endpoints with an `IAudioEndpointVolumeCallback`, and
//! `IAudioSessionManager2` on every active capture endpoint with an `IAudioSessionNotification`
//! and per-session `IAudioSessionEvents` (in use = a session in `AudioSessionStateActive` whose
//! process is not m80d). Every callback only wakes the thread, which registers everything again,
//! re-reads and reports a changed snapshot. `read` and `apply` use COM on the calling thread.

use super::source::Transport;

/// `EndpointFormFactor` (mmdeviceapi.h).
pub mod form {
    /// `RemoteNetworkDevice`.
    pub const REMOTE_NETWORK_DEVICE: u32 = 0;
    /// `Speakers`.
    pub const SPEAKERS: u32 = 1;
    /// `LineLevel`.
    pub const LINE_LEVEL: u32 = 2;
    /// `Headphones`.
    pub const HEADPHONES: u32 = 3;
    /// `Microphone`.
    pub const MICROPHONE: u32 = 4;
    /// `Headset`.
    pub const HEADSET: u32 = 5;
    /// `Handset`.
    pub const HANDSET: u32 = 6;
    /// `UnknownDigitalPassthrough`.
    pub const UNKNOWN_DIGITAL_PASSTHROUGH: u32 = 7;
    /// `SPDIF`.
    pub const SPDIF: u32 = 8;
    /// `DigitalAudioDisplayDevice` (HDMI, DisplayPort audio).
    pub const DIGITAL_AUDIO_DISPLAY_DEVICE: u32 = 9;
    /// `UnknownFormFactor`.
    pub const UNKNOWN: u32 = 10;
}

/// The bus an endpoint's device hangs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    /// A USB device.
    Usb,
    /// A Bluetooth device.
    Bluetooth,
    /// The computer's own audio (HD Audio, the SoC's codec).
    Internal,
}

/// The bus for a device enumerator name (`DEVPKEY_Device_EnumeratorName`: `USB`, `BTHENUM`,
/// `HDAUDIO`, ...); None when it says nothing about the bus.
pub fn bus_of(enumerator: &str) -> Option<Bus> {
    let e = enumerator.to_ascii_uppercase();
    match e.as_str() {
        "USB" => Some(Bus::Usb),
        "BTHENUM" | "BTHHFENUM" | "BTHLEDEVICE" | "BTHLE" => Some(Bus::Bluetooth),
        "HDAUDIO" | "INTELAUDIO" | "ACPI" | "PCI" => Some(Bus::Internal),
        _ => None,
    }
}

/// The transport (README "Windows"): headphones, speakers, headset → built-in or USB (or Bluetooth)
/// by the endpoint's bus where known, else other; a digital display → HDMI.
pub fn transport_for(form_factor: Option<u32>, bus: Option<Bus>) -> Transport {
    let by_bus = |internal: Transport| match bus {
        Some(Bus::Usb) => Transport::Usb,
        Some(Bus::Bluetooth) => Transport::Bluetooth,
        Some(Bus::Internal) => internal,
        None => Transport::Other,
    };
    match form_factor {
        Some(form::DIGITAL_AUDIO_DISPLAY_DEVICE) => Transport::Hdmi,
        Some(
            form::SPEAKERS | form::HEADPHONES | form::HEADSET | form::HANDSET | form::LINE_LEVEL,
        ) => by_bus(Transport::BuiltIn),
        _ => by_bus(Transport::Other),
    }
}

/// README "Microphone in use": some session is active and is not `own_pid`'s.
pub fn in_use(sessions: &[(bool, u32)], own_pid: u32) -> bool {
    sessions
        .iter()
        .any(|&(active, pid)| active && pid != own_pid)
}

#[cfg(windows)]
pub use wasapi::WinSource;

#[cfg(windows)]
#[allow(unsafe_code)]
mod wasapi {
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::thread::JoinHandle;

    use tokio::sync::mpsc::UnboundedSender;
    use windows::core::{implement, Interface, Ref, Result as WinResult, BOOL, GUID, PCWSTR};
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::Endpoints::{
        IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
    };
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, eRender, AudioSessionDisconnectReason, AudioSessionState,
        AudioSessionStateActive, EDataFlow, ERole, IAudioSessionControl, IAudioSessionControl2,
        IAudioSessionEvents, IAudioSessionEvents_Impl, IAudioSessionManager2,
        IAudioSessionNotification, IAudioSessionNotification_Impl, IMMDevice,
        IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
        MMDeviceEnumerator, PKEY_AudioEndpoint_FormFactor, AUDIO_VOLUME_NOTIFICATION_DATA,
        DEVICE_STATE, DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
        STGM_READ,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

    use super::super::macos::Wake;
    use super::super::source::{
        reason, scalar, Capability, Input, Output, Request, Snapshot, SoundSource, SourceError,
        SourceEvent,
    };
    use super::{bus_of, in_use, transport_for};

    /// `DEVPKEY_Device_EnumeratorName` ({a45c254e-df1c-4efd-8020-67d146a850e0}, 24), read from the
    /// endpoint's store where Windows exposes it (to be verified).
    const PKEY_ENUMERATOR_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 24,
    };

    /// The event context passed with this service's own changes.
    const CONTEXT: GUID = GUID::from_u128(0x6d38_3073_6f75_6e64_0000_0000_0000_0001);

    /// COM for the current thread (MTA), undone when dropped if this call initialised it.
    struct Com(bool);

    impl Com {
        fn init() -> Com {
            // SAFETY: plain COM initialisation of the calling thread; S_FALSE (already) counts.
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            Com(hr.is_ok())
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: balances the successful CoInitializeEx of this thread.
                unsafe { CoUninitialize() };
            }
        }
    }

    fn enumerator() -> WinResult<IMMDeviceEnumerator> {
        // SAFETY: COM is initialised on this thread (Com::init).
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
    }

    fn default_endpoint(e: &IMMDeviceEnumerator, flow: EDataFlow) -> Option<IMMDevice> {
        // SAFETY: a valid enumerator; E_NOTFOUND (no such device) is an error, mapped to None.
        unsafe { e.GetDefaultAudioEndpoint(flow, eConsole) }.ok()
    }

    fn store(d: &IMMDevice) -> Option<IPropertyStore> {
        // SAFETY: a valid device.
        unsafe { d.OpenPropertyStore(STGM_READ) }.ok()
    }

    fn prop_string(s: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
        // SAFETY: a valid store and key.
        let v = unsafe { s.GetValue(key) }.ok()?;
        let t = v.to_string();
        (!t.is_empty()).then_some(t)
    }

    fn prop_u32(s: &IPropertyStore, key: &PROPERTYKEY) -> Option<u32> {
        // SAFETY: a valid store and key.
        let v = unsafe { s.GetValue(key) }.ok()?;
        u32::try_from(&v).ok()
    }

    fn volume(d: &IMMDevice) -> Option<IAudioEndpointVolume> {
        // SAFETY: a valid device; the interface "activates" when the endpoint has a volume.
        unsafe { d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }.ok()
    }

    fn output_of(d: &IMMDevice) -> Output {
        let st = store(d);
        let name = st
            .as_ref()
            .and_then(|s| prop_string(s, &PKEY_Device_FriendlyName))
            .unwrap_or_default();
        let transport = transport_for(
            st.as_ref()
                .and_then(|s| prop_u32(s, &PKEY_AudioEndpoint_FormFactor)),
            st.as_ref()
                .and_then(|s| prop_string(s, &PKEY_ENUMERATOR_NAME))
                .and_then(|e| bus_of(&e)),
        );
        let ev = volume(d);
        // SAFETY: valid interface pointers.
        let level = ev
            .as_ref()
            .and_then(|v| unsafe { v.GetMasterVolumeLevelScalar() }.ok());
        // SAFETY: as above.
        let muted = ev
            .as_ref()
            .and_then(|v| unsafe { v.GetMute() }.ok())
            .map(|b| b.as_bool());
        Output {
            name,
            transport,
            volume: level,
            volume_settable: level.is_some(),
            muted,
            mute_settable: muted.is_some(),
        }
    }

    fn input_of(d: &IMMDevice) -> Input {
        let name = store(d)
            .and_then(|s| prop_string(&s, &PKEY_Device_FriendlyName))
            .unwrap_or_default();
        // SAFETY: a valid interface pointer.
        let muted = volume(d)
            .and_then(|v| unsafe { v.GetMute() }.ok())
            .map(|b| b.as_bool());
        Input {
            name,
            muted,
            mute_settable: muted.is_some(),
        }
    }

    /// The active capture endpoints' session managers.
    fn capture_managers(e: &IMMDeviceEnumerator) -> Vec<IAudioSessionManager2> {
        let mut out = Vec::new();
        // SAFETY: a valid enumerator; every returned interface is checked.
        unsafe {
            let Ok(c) = e.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else {
                return out;
            };
            let n = c.GetCount().unwrap_or(0);
            for i in 0..n {
                if let Ok(d) = c.Item(i) {
                    if let Ok(m) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                        out.push(m);
                    }
                }
            }
        }
        out
    }

    /// Every capture session: (active, process id).
    fn sessions(m: &IAudioSessionManager2) -> Option<Vec<(bool, u32, IAudioSessionControl)>> {
        // SAFETY: a valid manager; every returned interface is checked.
        unsafe {
            let en = m.GetSessionEnumerator().ok()?;
            let n = en.GetCount().ok()?;
            let mut v = Vec::new();
            for i in 0..n {
                let Ok(s) = en.GetSession(i) else { continue };
                let active = s.GetState().ok() == Some(AudioSessionStateActive);
                let pid = s
                    .cast::<IAudioSessionControl2>()
                    .ok()
                    .and_then(|s2| s2.GetProcessId().ok())
                    .unwrap_or(0);
                v.push((active, pid, s));
            }
            Some(v)
        }
    }

    /// One read of the current devices.
    fn snapshot(e: &IMMDeviceEnumerator, own_pid: u32) -> Snapshot {
        let output = default_endpoint(e, eRender).map(|d| output_of(&d));
        let input = default_endpoint(e, eCapture).map(|d| input_of(&d));
        let mut all = Vec::new();
        let mut readable = true;
        for m in capture_managers(e) {
            match sessions(&m) {
                Some(s) => all.extend(s.into_iter().map(|(a, p, _)| (a, p))),
                None => readable = false,
            }
        }
        let used = in_use(&all, own_pid);
        Snapshot {
            output,
            input,
            // README: true when some app runs input; absent when a capture endpoint's sessions
            // cannot be read and none is seen in use
            mic_in_use: if used || readable { Some(used) } else { None },
        }
    }

    // ---- callbacks: every one only wakes the source's thread ------------------------------

    #[implement(IMMNotificationClient)]
    struct DeviceEvents(Arc<Wake>);

    impl IMMNotificationClient_Impl for DeviceEvents_Impl {
        fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> WinResult<()> {
            self.0.notify(false);
            Ok(())
        }
        fn OnDeviceAdded(&self, _id: &PCWSTR) -> WinResult<()> {
            self.0.notify(false);
            Ok(())
        }
        fn OnDeviceRemoved(&self, _id: &PCWSTR) -> WinResult<()> {
            self.0.notify(false);
            Ok(())
        }
        fn OnDefaultDeviceChanged(
            &self,
            _flow: EDataFlow,
            _role: ERole,
            _id: &PCWSTR,
        ) -> WinResult<()> {
            self.0.notify(false);
            Ok(())
        }
        fn OnPropertyValueChanged(&self, _id: &PCWSTR, _key: &PROPERTYKEY) -> WinResult<()> {
            Ok(())
        }
    }

    #[implement(IAudioEndpointVolumeCallback)]
    struct VolumeEvents(Arc<Wake>);

    impl IAudioEndpointVolumeCallback_Impl for VolumeEvents_Impl {
        fn OnNotify(&self, _data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> WinResult<()> {
            self.0.notify(false);
            Ok(())
        }
    }

    #[implement(IAudioSessionNotification)]
    struct NewSessions(Arc<Wake>);

    impl IAudioSessionNotification_Impl for NewSessions_Impl {
        fn OnSessionCreated(&self, _session: Ref<'_, IAudioSessionControl>) -> WinResult<()> {
            self.0.notify(false);
            Ok(())
        }
    }

    #[implement(IAudioSessionEvents)]
    struct SessionEvents(Arc<Wake>);

    impl IAudioSessionEvents_Impl for SessionEvents_Impl {
        fn OnDisplayNameChanged(&self, _n: &PCWSTR, _c: *const GUID) -> WinResult<()> {
            Ok(())
        }
        fn OnIconPathChanged(&self, _p: &PCWSTR, _c: *const GUID) -> WinResult<()> {
            Ok(())
        }
        fn OnSimpleVolumeChanged(&self, _v: f32, _m: BOOL, _c: *const GUID) -> WinResult<()> {
            Ok(())
        }
        fn OnChannelVolumeChanged(
            &self,
            _n: u32,
            _v: *const f32,
            _ch: u32,
            _c: *const GUID,
        ) -> WinResult<()> {
            Ok(())
        }
        fn OnGroupingParamChanged(&self, _g: *const GUID, _c: *const GUID) -> WinResult<()> {
            Ok(())
        }
        fn OnStateChanged(&self, _s: AudioSessionState) -> WinResult<()> {
            self.0.notify(false);
            Ok(())
        }
        fn OnSessionDisconnected(&self, _r: AudioSessionDisconnectReason) -> WinResult<()> {
            self.0.notify(false);
            Ok(())
        }
    }

    /// Everything registered for one round; dropping it unregisters everything.
    struct Watch {
        enumerator: IMMDeviceEnumerator,
        devices: IMMNotificationClient,
        volumes: Vec<(IAudioEndpointVolume, IAudioEndpointVolumeCallback)>,
        managers: Vec<(IAudioSessionManager2, IAudioSessionNotification)>,
        sessions: Vec<(IAudioSessionControl, IAudioSessionEvents)>,
    }

    impl Watch {
        fn new(e: &IMMDeviceEnumerator, wake: &Arc<Wake>) -> WinResult<Watch> {
            let devices: IMMNotificationClient = DeviceEvents(wake.clone()).into();
            // SAFETY: valid interfaces; each registration is undone in Drop.
            unsafe { e.RegisterEndpointNotificationCallback(&devices)? };
            let mut w = Watch {
                enumerator: e.clone(),
                devices,
                volumes: Vec::new(),
                managers: Vec::new(),
                sessions: Vec::new(),
            };
            for flow in [eRender, eCapture] {
                if let Some(v) = default_endpoint(e, flow).and_then(|d| volume(&d)) {
                    let cb: IAudioEndpointVolumeCallback = VolumeEvents(wake.clone()).into();
                    // SAFETY: as above.
                    if unsafe { v.RegisterControlChangeNotify(&cb) }.is_ok() {
                        w.volumes.push((v, cb));
                    }
                }
            }
            for m in capture_managers(e) {
                let n: IAudioSessionNotification = NewSessions(wake.clone()).into();
                // SAFETY: as above.
                if unsafe { m.RegisterSessionNotification(&n) }.is_err() {
                    continue;
                }
                // the enumerator must be taken once for the notification to be delivered
                for (_, _, s) in sessions(&m).unwrap_or_default() {
                    let ev: IAudioSessionEvents = SessionEvents(wake.clone()).into();
                    // SAFETY: as above.
                    if unsafe { s.RegisterAudioSessionNotification(&ev) }.is_ok() {
                        w.sessions.push((s, ev));
                    }
                }
                w.managers.push((m, n));
            }
            Ok(w)
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            // SAFETY: each pair was registered in Watch::new.
            unsafe {
                for (s, ev) in &self.sessions {
                    let _ = s.UnregisterAudioSessionNotification(ev);
                }
                for (m, n) in &self.managers {
                    let _ = m.UnregisterSessionNotification(n);
                }
                for (v, cb) in &self.volumes {
                    let _ = v.UnregisterControlChangeNotify(cb);
                }
                let _ = self
                    .enumerator
                    .UnregisterEndpointNotificationCallback(&self.devices);
            }
        }
    }

    #[derive(Default)]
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

    struct Shared {
        io: Mutex<Io>,
        wake: Arc<Wake>,
        own_pid: u32,
    }

    impl Shared {
        fn io(&self) -> MutexGuard<'_, Io> {
            self.io.lock().unwrap_or_else(|e| e.into_inner())
        }
    }

    struct Running {
        thread: JoinHandle<()>,
    }

    /// The Windows source.
    pub struct WinSource {
        shared: Arc<Shared>,
        running: Mutex<Option<Running>>,
    }

    impl std::fmt::Debug for WinSource {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("WinSource").finish()
        }
    }

    impl WinSource {
        /// The source (nothing runs until `start`).
        pub fn new() -> WinSource {
            WinSource {
                shared: Arc::new(Shared {
                    io: Mutex::new(Io::default()),
                    wake: Arc::new(Wake::default()),
                    own_pid: std::process::id(),
                }),
                running: Mutex::new(None),
            }
        }
    }

    impl Default for WinSource {
        fn default() -> Self {
            WinSource::new()
        }
    }

    fn run(sh: &Shared, e: IMMDeviceEnumerator) {
        loop {
            // register first, then read: a change after the read wakes the next round
            let watch = Watch::new(&e, &sh.wake);
            {
                let mut io = sh.io();
                io.report(&snapshot(&e, sh.own_pid));
            }
            let (stopped, _) = sh.wake.wait();
            drop(watch);
            if stopped {
                break;
            }
        }
    }

    impl SoundSource for WinSource {
        fn start(&self, events: UnboundedSender<SourceEvent>) -> Result<(), SourceError> {
            self.stop();
            {
                let mut io = self.shared.io();
                io.events = Some(events.clone());
                io.last = None;
            }
            let sh = self.shared.clone();
            sh.wake.reset();
            // COM and the enumerator are made on the source's own thread: start returns at once
            let thread = std::thread::Builder::new()
                .name("sound-wasapi".into())
                .spawn(move || {
                    let _com = Com::init();
                    match enumerator() {
                        Ok(e) => {
                            let _ = events.send(SourceEvent::Capability(Capability::full()));
                            run(&sh, e);
                        }
                        Err(err) => {
                            tracing::debug!(error = %err, "sound: no IMMDeviceEnumerator");
                            sh.io().events = None;
                            let _ = events.send(SourceEvent::Capability(
                                Capability::unavailable(reason::WASAPI_FAILED),
                            ));
                        }
                    }
                })
                .map_err(|e| SourceError::Refused(e.to_string()))?;
            *self.running.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running { thread });
            Ok(())
        }

        fn stop(&self) {
            let r = self
                .running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            if let Some(r) = r {
                self.shared.wake.stop();
                let _ = r.thread.join();
            }
            self.shared.io().events = None;
        }

        fn read(&self) -> Result<Snapshot, SourceError> {
            let _com = Com::init();
            let e = enumerator().map_err(|e| SourceError::Refused(e.to_string()))?;
            let _io = self.shared.io();
            Ok(snapshot(&e, self.shared.own_pid))
        }

        fn apply(&self, req: Request) -> Result<Snapshot, SourceError> {
            let _com = Com::init();
            let e = enumerator().map_err(|e| SourceError::Refused(e.to_string()))?;
            let mut io = self.shared.io();
            let refused = |err: windows::core::Error| {
                tracing::debug!(error = %err, "sound: the endpoint refused a write");
                SourceError::Refused("refused".into())
            };
            match req {
                Request::Volume(p) => {
                    let d = default_endpoint(&e, eRender).ok_or(SourceError::NoOutput)?;
                    let v = volume(&d).ok_or(SourceError::NoVolumeControl)?;
                    // SAFETY: a valid interface; the context GUID outlives the call.
                    unsafe { v.SetMasterVolumeLevelScalar(scalar(p), &CONTEXT) }
                        .map_err(refused)?;
                    // SAFETY: as above.
                    if unsafe { v.GetMute() }.is_ok_and(|b| b.as_bool()) {
                        unsafe { v.SetMute(false, &CONTEXT) }.map_err(refused)?;
                    }
                }
                Request::Mute(m) => {
                    let d = default_endpoint(&e, eRender).ok_or(SourceError::NoOutput)?;
                    let v = volume(&d).ok_or(SourceError::NoMuteControl)?;
                    // SAFETY: as above.
                    unsafe { v.SetMute(m, &CONTEXT) }.map_err(refused)?;
                }
                Request::MicMute(m) => {
                    let d = default_endpoint(&e, eCapture).ok_or(SourceError::NoMicrophone)?;
                    let v = volume(&d).ok_or(SourceError::NoMuteControl)?;
                    // SAFETY: as above.
                    unsafe { v.SetMute(m, &CONTEXT) }.map_err(refused)?;
                }
            }
            let s = snapshot(&e, self.shared.own_pid);
            io.report(&s);
            Ok(s)
        }
    }

    impl Drop for WinSource {
        fn drop(&mut self) {
            self.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_factors_and_buses_give_the_transport() {
        assert_eq!(
            transport_for(Some(form::DIGITAL_AUDIO_DISPLAY_DEVICE), Some(Bus::Internal)),
            Transport::Hdmi
        );
        assert_eq!(
            transport_for(Some(form::SPEAKERS), Some(Bus::Internal)),
            Transport::BuiltIn
        );
        assert_eq!(
            transport_for(Some(form::HEADPHONES), Some(Bus::Usb)),
            Transport::Usb
        );
        assert_eq!(
            transport_for(Some(form::HEADSET), Some(Bus::Bluetooth)),
            Transport::Bluetooth
        );
        assert_eq!(transport_for(Some(form::SPEAKERS), None), Transport::Other);
        assert_eq!(
            transport_for(Some(form::SPDIF), Some(Bus::Internal)),
            Transport::Other
        );
        assert_eq!(transport_for(None, Some(Bus::Usb)), Transport::Usb);
        assert_eq!(transport_for(Some(form::UNKNOWN), None), Transport::Other);
        assert_eq!(bus_of("USB"), Some(Bus::Usb));
        assert_eq!(bus_of("BTHENUM"), Some(Bus::Bluetooth));
        assert_eq!(bus_of("hdaudio"), Some(Bus::Internal));
        assert_eq!(bus_of("SWD"), None);
        let _ = (
            form::REMOTE_NETWORK_DEVICE,
            form::MICROPHONE,
            form::UNKNOWN_DIGITAL_PASSTHROUGH,
        );
    }

    #[test]
    fn a_session_of_another_process_in_the_active_state_is_in_use() {
        assert!(!in_use(&[], 10));
        assert!(!in_use(&[(false, 20), (true, 10)], 10), "m80d's own session");
        assert!(in_use(&[(false, 20), (true, 30)], 10));
    }
}
