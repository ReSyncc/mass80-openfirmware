//! Pure mappings of the sound feature (`docs/contracts/sound/README.md` "Levels", "From the snapshot
//! to STATE", "Requests"): the system's level scalar to a percentage, a snapshot to the STATE the
//! keyboard gets and to the IPC's `output` / `input` / capability flags, a request's read-back to the
//! keyboard's answer. Checked against `fixtures/levels.json` and `fixtures/states.json`.

use m80_ipc::api::sound as api;
use m80_proto::chan::sound::{cut, reason as wire, Answer, State, NAME_MAX};

use super::source::{Request, Snapshot, SourceError};

/// The system's level as a percentage: `floor(f64(scalar) × 100 + 0.5)` clamped to 0–100; not a
/// number → no level.
pub fn percent(scalar: f32) -> Option<u8> {
    let s = f64::from(scalar);
    if s.is_nan() {
        return None;
    }
    Some((s * 100.0 + 0.5).floor().clamp(0.0, 100.0) as u8)
}

/// What the keyboard gets for this snapshot (README "From the snapshot to STATE"): `{"on": false}`
/// while sound is off or the capability unavailable; else `on`, `hud` when the level bar is on,
/// `name` cut to 64 bytes, `vol` and `muted` when the control exists and can be set, `mic`, and with
/// a microphone `mic_muted` (settable mute) and `mic_use` (when the source can tell).
pub fn state_for(enabled: bool, level_bar: bool, available: bool, s: &Snapshot) -> State {
    if !enabled || !available {
        return State::off();
    }
    let mut st = State {
        on: true,
        hud: level_bar.then_some(true),
        mic: Some(s.input.is_some()),
        ..State::off()
    };
    if let Some(o) = &s.output {
        st.name = Some(cut(&o.name, NAME_MAX).to_string());
        st.vol = o
            .volume
            .filter(|_| o.volume_settable)
            .and_then(percent)
            .map(u32::from);
        st.muted = o.muted.filter(|_| o.mute_settable);
    }
    if let Some(i) = &s.input {
        st.mic_muted = i.muted.filter(|_| i.mute_settable);
        st.mic_use = s.mic_in_use;
    }
    st
}

/// The keyboard's ok answer for `req`, its members read from the returned snapshot with STATE's
/// presence rules (channel.md "Answer").
pub fn answer_ok(req: Request, s: &Snapshot) -> Answer {
    let st = state_for(true, false, true, s);
    let mut a = Answer::ok();
    match req {
        Request::Volume(_) => {
            a.vol = st.vol;
            a.muted = st.muted;
        }
        Request::Mute(_) => a.muted = st.muted,
        Request::MicMute(_) => a.mic_muted = st.mic_muted,
    }
    a
}

/// The keyboard's reason for a source's error (README "Requests", amended 2026-11-15).
pub fn wire_reason(e: &SourceError) -> &'static str {
    match e {
        SourceError::NoOutput => wire::NO_OUTPUT,
        SourceError::NoVolumeControl => wire::NO_VOLUME_CONTROL,
        SourceError::NoMuteControl => wire::NO_MUTE_CONTROL,
        SourceError::NoMicrophone => wire::NO_MICROPHONE,
        SourceError::Refused(_) => wire::NOT_ACCEPTED,
        SourceError::Unsupported => wire::NOT_SUPPORTED,
    }
}

/// The IPC's `output` for a snapshot.
pub fn ipc_output(s: &Snapshot) -> Option<api::Output> {
    s.output.as_ref().map(|o| api::Output {
        name: o.name.clone(),
        transport: o.transport.as_str().into(),
        volume: o.volume.and_then(percent),
        volume_settable: o.volume_settable,
        muted: o.muted,
        mute_settable: o.mute_settable,
    })
}

/// The IPC's `input` for a snapshot.
pub fn ipc_input(s: &Snapshot) -> Option<api::Input> {
    s.input.as_ref().map(|i| api::Input {
        name: i.name.clone(),
        muted: i.muted,
        mute_settable: i.mute_settable,
        in_use: s.mic_in_use,
    })
}

/// The capability flags `volume`, `mute`, `microphone` of a snapshot: the output has a volume (a
/// mute) the computer can set, there is a microphone.
pub fn flags(s: &Snapshot) -> (bool, bool, bool) {
    let volume = s
        .output
        .as_ref()
        .is_some_and(|o| o.volume.is_some() && o.volume_settable);
    let mute = s
        .output
        .as_ref()
        .is_some_and(|o| o.muted.is_some() && o.mute_settable);
    (volume, mute, s.input.is_some())
}

#[cfg(test)]
mod tests {
    use super::super::source::{Input, Output, Transport};
    use super::*;
    use serde_json::Value;
    use std::path::Path;

    fn fixture(name: &str) -> Value {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/sound/fixtures")
            .join(name);
        serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
    }

    /// A fixture's snapshot (`states.json` cases, `fake_source.json`).
    pub(crate) fn snapshot_of(v: &Value) -> Snapshot {
        let output = v["output"].as_object().map(|o| Output {
            name: o["name"].as_str().unwrap().into(),
            transport: Transport::parse(o["transport"].as_str().unwrap()),
            volume: o["volume"].as_f64().map(|f| f as f32),
            volume_settable: o["volume_settable"].as_bool().unwrap(),
            muted: o["muted"].as_bool(),
            mute_settable: o["mute_settable"].as_bool().unwrap(),
        });
        let input = v["input"].as_object().map(|i| Input {
            name: i["name"].as_str().unwrap().into(),
            muted: i["muted"].as_bool(),
            mute_settable: i["mute_settable"].as_bool().unwrap(),
        });
        Snapshot {
            output,
            input,
            mic_in_use: v["mic_in_use"].as_bool(),
        }
    }

    /// A STATE as the fixtures write it (absent keys absent).
    fn json_of(s: &State) -> Value {
        let mut m = serde_json::Map::new();
        m.insert("on".into(), s.on.into());
        let mut put = |k: &str, v: Option<Value>| {
            if let Some(v) = v {
                m.insert(k.into(), v);
            }
        };
        put("hud", s.hud.map(Value::from));
        put("name", s.name.clone().map(Value::from));
        put("vol", s.vol.map(Value::from));
        put("muted", s.muted.map(Value::from));
        put("mic", s.mic.map(Value::from));
        put("mic_muted", s.mic_muted.map(Value::from));
        put("mic_use", s.mic_use.map(Value::from));
        Value::Object(m)
    }

    #[test]
    fn levels_match_the_fixture() {
        let f = fixture("levels.json");
        for c in f["to_percent"].as_array().unwrap() {
            let s = c["scalar"].as_f64().unwrap() as f32;
            assert_eq!(
                percent(s),
                Some(c["percent"].as_u64().unwrap() as u8),
                "{c}"
            );
        }
        for c in f["to_scalar"].as_array().unwrap() {
            let p = c["percent"].as_u64().unwrap() as u8;
            let want = c["scalar"].as_f64().unwrap();
            assert!((f64::from(super::super::source::scalar(p)) - want).abs() < 1e-6, "{c}");
        }
        for p in 0..=100u8 {
            assert_eq!(percent(super::super::source::scalar(p)), Some(p));
        }
        assert_eq!(percent(f32::NAN), None);
        assert_eq!(percent(f32::INFINITY), Some(100));
    }

    #[test]
    fn states_match_the_fixture() {
        let f = fixture("states.json");
        let cases = f["cases"].as_array().unwrap();
        assert!(cases.len() >= 16);
        for c in cases {
            let ctx = &c["context"];
            let st = state_for(
                ctx["enabled"].as_bool().unwrap(),
                ctx["level_bar"].as_bool().unwrap(),
                ctx["capability"] == "full",
                &snapshot_of(&c["snapshot"]),
            );
            assert_eq!(json_of(&st), c["state"], "{}", c["name"]);
        }
    }

    #[test]
    fn answers_carry_the_read_back_with_the_presence_rules() {
        let f = fixture("fake_source.json");
        let s = snapshot_of(&f);
        let a = answer_ok(Request::Volume(50), &s);
        assert_eq!((a.ok, a.vol, a.muted, a.mic_muted), (true, Some(50), Some(false), None));
        assert_eq!(answer_ok(Request::Mute(false), &s).muted, Some(false));
        assert_eq!(answer_ok(Request::MicMute(false), &s).mic_muted, Some(false));
        let mut fixed = s.clone();
        fixed.output.as_mut().unwrap().mute_settable = false;
        assert_eq!(answer_ok(Request::Volume(50), &fixed).muted, None);
        assert_eq!(wire_reason(&SourceError::Refused("x".into())), "not accepted");
        assert_eq!(wire_reason(&SourceError::Unsupported), "not supported");
        assert_eq!(flags(&s), (true, true, true));
        assert_eq!(flags(&Snapshot::default()), (false, false, false));
    }
}
