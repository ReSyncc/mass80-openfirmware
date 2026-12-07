//! The rules of `fw.check` / `fw.start` that need no device and no file, as pure functions over facts: who the
//! keyboard is, K1–K4, I9 against the keyboard record, I11, the route, the review's notes (`fixtures/check_cases.json`),
//! the offer (`offer_cases.json`), `fw.start`'s params and their order (`start_cases.json`) and `fw.cancel`'s answer
//! by stage (`cancel_cases.json`). The port of `docs/contracts/fw-update/fixtures/gen_fixtures.py` (`check`,
//! `finish_check`, `offer`, `start`, `cancel_cases`), which is the reference model; every row of those tables runs
//! through these functions (tests below).

use std::collections::BTreeMap;

use m80_flash::image::version_key;
use m80_flash::ports::PortEntry;
use m80_flash::{normal_mac, CONSOLE_VID_PID, LINK_VID_PID};
use m80_ipc::api::fw::{Keyboard, Offer, Route, RouteChoice, Source, Stage, StartParams, Verdict};
use serde_json::Value;

/// m80fw's USB product string (K1, K2; `m80_link`'s discovery filter).
pub const M80FW_PRODUCT: &str = m80_link::transport::M80FW_USB_PRODUCT;
/// The first m80fw whose flash mode works (README "The route", `tools/hw/hw_update.py` `FLASH_MODE_FROM`).
pub const FLASH_MODE_FROM: (u64, u64, u64) = (0, 1, 1);
/// `hold_s` at most (ipc.md `fw.start`).
pub const HOLD_S_MAX: u64 = 120;

/// The link as the check sees it (HELLO and INFO).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkFacts {
    /// HELLO `device_id`, 12 lower-case hex digits.
    pub device_id: String,
    pub fw: String,
    pub fw_ver: String,
    /// INFO `build`.
    pub build: Option<String>,
}

/// What a keyboard record says (`fw/keyboards/<device_id>.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordFacts {
    pub fw_ver: Option<String>,
    pub build: Option<String>,
    /// The chip revision recorded after a session with its ROM downloader (103 = v1.3).
    pub revision: Option<u16>,
}

/// The image's own facts, for I9 and I11 (None where it did not parse far enough to tell).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageFacts {
    pub version: Option<String>,
    pub build: Option<String>,
    pub rev_min: u16,
    pub rev_max: u16,
}

/// A refusal before it is a `Reason`: its kind, the technical detail and the placeholders' values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub kind: &'static str,
    pub detail: Option<String>,
    pub vals: Vec<(&'static str, String)>,
}

impl Refusal {
    pub fn new(kind: &'static str) -> Refusal {
        Refusal {
            kind,
            detail: None,
            vals: vec![],
        }
    }
    pub fn detail(mut self, d: impl Into<String>) -> Refusal {
        self.detail = Some(d.into());
        self
    }
    pub fn val(mut self, name: &'static str, v: impl Into<String>) -> Refusal {
        self.vals.push((name, v.into()));
        self
    }
    /// The `Reason` (texts filled in).
    pub fn reason(&self) -> m80_ipc::api::fw::Reason {
        super::texts::reason(self.kind, self.detail.as_deref(), &self.vals)
    }
}

/// The source's image for the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageCheck {
    /// The source has none (`no_bundled_image`, `no_recovery`, `no_previous`).
    Missing,
    /// I1–I8 refused it (`facts` when it parsed far enough for I9 and I11).
    Refused {
        facts: Option<ImageFacts>,
        refusals: Vec<Refusal>,
    },
    /// I1–I8 passed.
    Accepted(ImageFacts),
}

/// Everything `fw.check` looks at but the image's bytes.
#[derive(Debug, Clone)]
pub struct CheckInput<'a> {
    pub source: &'a Source,
    pub image: ImageCheck,
    pub link: Option<&'a LinkFacts>,
    pub ports: &'a [PortEntry],
    pub records: &'a BTreeMap<String, RecordFacts>,
    /// The keyboard of a pending recovery (an unresolved journal).
    pub recovery: Option<&'a str>,
}

/// What `fw.check` answers (before the texts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckOutput {
    pub verdict: Verdict,
    pub route: Option<Route>,
    pub refusals: Vec<Refusal>,
    pub notes: Vec<&'static str>,
    pub keyboard: Option<Keyboard>,
}

/// A version of three numbers (README I5, I11); None for anything else.
pub fn vt(v: Option<&str>) -> Option<(u64, u64, u64)> {
    v.and_then(version_key)
}

pub fn is_console(p: &PortEntry) -> bool {
    p.vid == Some(CONSOLE_VID_PID.0) && p.pid == Some(CONSOLE_VID_PID.1)
}

fn product(p: &PortEntry) -> &str {
    p.product.as_deref().unwrap_or("").trim_end_matches(['\0', ' '])
}

fn is_link_id(p: &PortEntry) -> bool {
    p.vid == Some(LINK_VID_PID.0) && p.pid == Some(LINK_VID_PID.1)
}

/// m80fw's link port (303a:4001, its product string).
pub fn is_m80fw_port(p: &PortEntry) -> bool {
    is_link_id(p) && product(p) == M80FW_PRODUCT
}

/// The stock firmware's CDC port (303a:4001 with another product string; K2).
pub fn is_stock_port(p: &PortEntry) -> bool {
    is_link_id(p) && !product(p).trim().is_empty() && product(p) != M80FW_PRODUCT
}

pub fn consoles(ports: &[PortEntry]) -> Vec<&PortEntry> {
    ports.iter().filter(|p| is_console(p)).collect()
}

/// The keyboard as its record says (not linked).
pub fn from_record(dev: &str, records: &BTreeMap<String, RecordFacts>, console: bool) -> Keyboard {
    let r = records.get(dev);
    Keyboard {
        device_id: dev.to_string(),
        linked: false,
        fw: r.map(|_| "m80fw".to_string()),
        fw_ver: r.and_then(|r| r.fw_ver.clone()),
        build: r.and_then(|r| r.build.clone()),
        console,
        recorded: r.is_some(),
    }
}

/// The linked keyboard.
pub fn from_link(link: &LinkFacts, records: &BTreeMap<String, RecordFacts>, console: bool) -> Keyboard {
    Keyboard {
        device_id: link.device_id.clone(),
        linked: true,
        fw: Some(link.fw.clone()),
        fw_ver: Some(link.fw_ver.clone()),
        build: link.build.clone(),
        console,
        recorded: records.contains_key(&link.device_id),
    }
}

/// README "Who the keyboard is": linked; for a `recovery` source, the journal's keyboard; with no link and one
/// console on the bus, the record whose id is the console's serial when that is a MAC, else the keyboard of a pending
/// recovery, else the only record; otherwise nobody.
pub fn identify(
    recovery_source: bool,
    link: Option<&LinkFacts>,
    ports: &[PortEntry],
    records: &BTreeMap<String, RecordFacts>,
    recovery: Option<&str>,
) -> Option<Keyboard> {
    let cons = consoles(ports);
    if let Some(l) = link {
        return Some(from_link(l, records, !cons.is_empty()));
    }
    if recovery_source {
        if let Some(dev) = recovery {
            return Some(from_record(dev, records, !cons.is_empty()));
        }
    }
    if cons.len() != 1 {
        return None;
    }
    match cons[0].serial.as_deref().and_then(normal_mac) {
        Some(mac) => records
            .contains_key(&mac)
            .then(|| from_record(&mac, records, true)),
        None => match recovery {
            Some(dev) => Some(from_record(dev, records, true)),
            None if records.len() == 1 => {
                let only = records.keys().next().cloned().unwrap_or_default();
                Some(from_record(&only, records, true))
            }
            None => None,
        },
    }
}

/// `v1.3` for 103.
pub fn rev_text(r: u16) -> String {
    format!("v{}.{}", r / 100, r % 100)
}

fn paths(ports: &[&PortEntry]) -> String {
    ports.iter().map(|p| p.path.as_str()).collect::<Vec<_>>().join(", ")
}

/// The source kind's refusal when it has no image.
fn missing(source: &Source) -> Refusal {
    match source {
        Source::Bundled | Source::File { .. } => Refusal::new("no_bundled_image"),
        Source::Recovery => Refusal::new("no_recovery"),
        Source::Previous => Refusal::new("no_previous"),
    }
}

/// `fw.check` (README "The keyboard" K1–K4, I9, I11, "The route"; ipc.md `FwCheck`): the refusals in ipc.md's
/// order — the source, the image (I1–I8), the keyboard (K1–K3, then `no_keyboard` / `unknown_keyboard`; with any of
/// them I9 and I11 are skipped), I9 against the record's revision, I11 — the verdict, the route and the notes.
pub fn check(inp: &CheckInput<'_>) -> CheckOutput {
    let recovery_source = matches!(inp.source, Source::Recovery);
    let kb = identify(recovery_source, inp.link, inp.ports, inp.records, inp.recovery);
    let mut refusals = vec![];
    let facts = match &inp.image {
        ImageCheck::Missing => {
            refusals.push(missing(inp.source));
            return finish(inp.source, kb, refusals, None, None);
        }
        ImageCheck::Refused { facts, refusals: r } => {
            refusals.extend(r.iter().cloned());
            facts.clone()
        }
        ImageCheck::Accepted(f) => Some(f.clone()),
    };
    let cons = consoles(inp.ports);
    let m80: Vec<&PortEntry> = inp.ports.iter().filter(|p| is_m80fw_port(p)).collect();
    let stock: Vec<&PortEntry> = inp.ports.iter().filter(|p| is_stock_port(p)).collect();
    let mut kref = vec![];
    match inp.link {
        Some(l) if l.fw != "m80fw" => kref.push(
            Refusal::new("stock_firmware").detail(format!("HELLO fw {:?} {}", l.fw, l.fw_ver)),
        ),
        _ if !stock.is_empty() => kref.push(Refusal::new("stock_firmware").detail(
            stock
                .iter()
                .map(|p| format!("{} 303a:4001 {:?}", p.path, product(p)))
                .collect::<Vec<_>>()
                .join(", "),
        )),
        _ => {}
    }
    if m80.len() > 1 {
        kref.push(Refusal::new("two_keyboards").detail(paths(&m80)));
    }
    if cons.len() > 1 || (inp.link.is_some() && !cons.is_empty()) {
        kref.push(Refusal::new("two_consoles").detail(paths(&cons)));
    }
    if kref.is_empty() && kb.is_none() {
        if cons.is_empty() && inp.link.is_none() {
            kref.push(Refusal::new("no_keyboard"));
        } else {
            let d = match cons.first().and_then(|c| c.serial.as_deref()) {
                Some(s) => format!("console serial {s}: no record"),
                None => "no link, and the console names no keyboard this computer knows".into(),
            };
            kref.push(Refusal::new("unknown_keyboard").detail(d));
        }
    }
    let kref_empty = kref.is_empty();
    refusals.extend(kref);
    let mut verdict = None;
    if kref_empty {
        if let (Some(kb), Some(img)) = (&kb, &facts) {
            // I9 against the record
            if let Some(rev) = inp.records.get(&kb.device_id).and_then(|r| r.revision) {
                if !(img.rev_min..=img.rev_max).contains(&rev) {
                    refusals.push(
                        Refusal::new("image_revision")
                            .val("revision", rev_text(rev))
                            .detail(format!(
                                "the image runs on {}..{}, the keyboard record says {}",
                                rev_text(img.rev_min),
                                rev_text(img.rev_max),
                                rev_text(rev)
                            )),
                    );
                }
            }
            // I11
            if recovery_source {
                verdict = Some(Verdict::Reinstall);
            } else {
                let iv = vt(kb.fw_ver.as_deref());
                let nv = vt(img.version.as_deref());
                match (iv, nv) {
                    (None, _) => verdict = Some(Verdict::Reinstall),
                    (Some(_), None) => {}
                    (Some(i), Some(n)) if n > i => verdict = Some(Verdict::Update),
                    (Some(i), Some(n)) if n == i => {
                        if kb.build.is_some() && kb.build == img.build {
                            // amended 2026-11-15 (FU-DC5): without a link an equal build is written again
                            if inp.link.is_none() {
                                verdict = Some(Verdict::Reinstall);
                            } else {
                                refusals.push(Refusal::new("same_build"));
                            }
                        } else {
                            verdict = Some(Verdict::SameVersion);
                        }
                    }
                    (Some(_), Some(_)) => {
                        let vals = |r: Refusal| {
                            r.val("version", img.version.clone().unwrap_or_default())
                                .val("installed", kb.fw_ver.clone().unwrap_or_default())
                        };
                        if matches!(inp.source, Source::Bundled) {
                            refusals.push(vals(Refusal::new("bundled_older")));
                        } else {
                            verdict = Some(Verdict::Older);
                        }
                    }
                }
            }
        }
    }
    let route = if refusals.is_empty() {
        Some(route_for(inp.link, cons.len()))
    } else {
        None
    };
    finish(inp.source, kb, refusals, verdict, route)
}

/// The route the service expects (README "The route"): `command` while m80fw 0.1.1 or later is linked (a version
/// that does not parse takes the catch), `console` with one console on the bus and no link, else `catch`.
pub fn route_for(link: Option<&LinkFacts>, consoles: usize) -> Route {
    match link {
        Some(l) => {
            if vt(Some(&l.fw_ver)).unwrap_or((0, 0, 0)) >= FLASH_MODE_FROM {
                Route::Command
            } else {
                Route::Catch
            }
        }
        None if consoles == 1 => Route::Console,
        None => Route::Catch,
    }
}

fn finish(
    source: &Source,
    kb: Option<Keyboard>,
    refusals: Vec<Refusal>,
    verdict: Option<Verdict>,
    route: Option<Route>,
) -> CheckOutput {
    let mut notes = vec![];
    if refusals.is_empty() {
        if matches!(source, Source::File { .. }) {
            notes.push("file_source");
        }
        if verdict == Some(Verdict::Older) {
            notes.extend(["older", "settings_may_reset"]);
        }
        if verdict == Some(Verdict::SameVersion) {
            notes.push("same_version");
        }
        if route == Some(Route::Catch) {
            notes.push("catch_route");
        }
    }
    CheckOutput {
        verdict: if refusals.is_empty() {
            verdict.unwrap_or(Verdict::Reinstall)
        } else {
            Verdict::Refused
        },
        route,
        refusals,
        notes,
        keyboard: kb,
    }
}

/// `FwStatus.offer` (`fixtures/offer_cases.json`): `none` without a bundled image or a linked m80fw keyboard whose
/// version parses; then by version; equal versions are `up_to_date` when the builds are equal, else `same_version`.
pub fn offer(bundled: Option<(&str, &str)>, kb: Option<&Keyboard>) -> Offer {
    let (Some((bv, bb)), Some(kb)) = (bundled, kb) else {
        return Offer::None;
    };
    if !kb.linked || kb.fw.as_deref() != Some("m80fw") {
        return Offer::None;
    }
    let (Some(i), Some(b)) = (vt(kb.fw_ver.as_deref()), vt(Some(bv))) else {
        return Offer::None;
    };
    if b > i {
        Offer::Update
    } else if b < i {
        Offer::Older
    } else if kb.build.as_deref() == Some(bb) {
        Offer::UpToDate
    } else {
        Offer::SameVersion
    }
}

/// `-32602`: the param that is wrong (`data.key`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadParam(pub &'static str);

fn is_hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A `Source` from its JSON: `-32602` `source` for anything but the four kinds, `path` for a `file` whose path is not
/// an absolute path.
pub fn source_param(v: Option<&Value>) -> Result<Source, BadParam> {
    let v = v.ok_or(BadParam("source"))?;
    if v.get("kind").and_then(Value::as_str) == Some("file") {
        let path = v.get("path").and_then(Value::as_str).ok_or(BadParam("path"))?;
        if !std::path::Path::new(path).is_absolute() {
            return Err(BadParam("path"));
        }
    }
    serde_json::from_value(v.clone()).map_err(|_| BadParam("source"))
}

/// `fw.start`'s params in the order of `fixtures/start_cases.json`: `route` and `hold_s` only with `dry_run`,
/// `hold_s` 0–120, `confirm.sha256` 64 lower-case hex (an 8-digit prefix is not a confirmation), `confirm.device_id`
/// 12 lower-case hex, a `file` path absolute.
pub fn start_params(p: Option<&Value>) -> Result<StartParams, BadParam> {
    let empty = Value::Object(Default::default());
    let p = match p {
        None | Some(Value::Null) => &empty,
        Some(v @ Value::Object(_)) => v,
        Some(_) => return Err(BadParam("source")),
    };
    let dry_run = match p.get("dry_run") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(BadParam("dry_run")),
    };
    if p.get("route").is_some() && !dry_run {
        return Err(BadParam("route"));
    }
    if p.get("hold_s").is_some() && !dry_run {
        return Err(BadParam("hold_s"));
    }
    let route: RouteChoice = match p.get("route") {
        None => RouteChoice::Auto,
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| BadParam("route"))?,
    };
    let hold_s = match p.get("hold_s") {
        None => 0,
        Some(v) => match v.as_u64() {
            Some(n) if n <= HOLD_S_MAX => n as u32,
            _ => return Err(BadParam("hold_s")),
        },
    };
    let confirm = p.get("confirm").filter(|c| c.is_object()).ok_or(BadParam("confirm"))?;
    let sha256 = confirm.get("sha256").and_then(Value::as_str).ok_or(BadParam("sha256"))?;
    if !is_hex(sha256, 64) {
        return Err(BadParam("sha256"));
    }
    let device_id = confirm.get("device_id").and_then(Value::as_str).ok_or(BadParam("device_id"))?;
    if !is_hex(device_id, 12) {
        return Err(BadParam("device_id"));
    }
    let allow_older = match confirm.get("allow_older") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(BadParam("confirm")),
    };
    let source = source_param(p.get("source"))?;
    Ok(StartParams {
        source,
        confirm: m80_ipc::api::fw::Confirm {
            sha256: sha256.to_string(),
            device_id: device_id.to_string(),
            allow_older,
        },
        dry_run,
        route,
        hold_s,
    })
}

/// `{"job_id": uint}` (`fw.cancel`, `fw.retry`, `fw.dismiss`).
pub fn job_param(p: Option<&Value>) -> Result<u64, BadParam> {
    p.and_then(|p| p.get("job_id"))
        .and_then(Value::as_u64)
        .ok_or(BadParam("job_id"))
}

/// README "Cancel" (`fixtures/cancel_cases.json`): the result kind a cancel ends the job with, or the `-32010`
/// kind refusing it.
pub fn cancel_answer(stage: Stage) -> Result<&'static str, &'static str> {
    match stage {
        Stage::Preparing | Stage::Catch | Stage::Connecting | Stage::Checking => Ok("cancelled"),
        Stage::Entering => Ok("cancelled_in_flash_mode"),
        Stage::Writing | Stage::Verifying | Stage::Restarting | Stage::Confirming => Err("not_cancellable"),
        Stage::Finished => Err("bad_state"),
    }
}

/// `FwJob.cancellable` (README "Cancel": `preparing` to `checking`).
pub fn cancellable(stage: Stage) -> bool {
    matches!(
        stage,
        Stage::Preparing | Stage::Entering | Stage::Catch | Stage::Connecting | Stage::Checking
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/fw-update/fixtures")
            .join(name);
        serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
    }

    fn ports(v: &Value) -> Vec<PortEntry> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|p| PortEntry {
                path: p["path"].as_str().unwrap_or("").to_string(),
                vid: p["vid"].as_u64().map(|x| x as u16),
                pid: p["pid"].as_u64().map(|x| x as u16),
                serial: p["serial"].as_str().map(Into::into),
                product: p["product"].as_str().map(Into::into),
            })
            .collect()
    }

    fn records(v: &Value) -> BTreeMap<String, RecordFacts> {
        v.as_object()
            .unwrap()
            .iter()
            .map(|(k, r)| {
                (
                    k.clone(),
                    RecordFacts {
                        fw_ver: r["fw_ver"].as_str().map(Into::into),
                        build: r["build"].as_str().map(Into::into),
                        revision: r["revision"].as_u64().map(|x| x as u16),
                    },
                )
            })
            .collect()
    }

    fn link(v: &Value) -> Option<LinkFacts> {
        (!v.is_null()).then(|| LinkFacts {
            device_id: v["device_id"].as_str().unwrap().into(),
            fw: v["fw"].as_str().unwrap().into(),
            fw_ver: v["fw_ver"].as_str().unwrap().into(),
            build: v["build"].as_str().map(Into::into),
        })
    }

    fn image(v: &Value) -> ImageCheck {
        if v.is_null() {
            return ImageCheck::Missing;
        }
        let facts = ImageFacts {
            version: v["version"].as_str().map(Into::into),
            build: v["build"].as_str().map(Into::into),
            rev_min: v["rev_min"].as_u64().unwrap() as u16,
            rev_max: v["rev_max"].as_u64().unwrap() as u16,
        };
        let refusals: Vec<Refusal> = v["refusals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| {
                let kind = super::super::texts::KINDS
                    .iter()
                    .find(|x| x.kind == k.as_str().unwrap())
                    .unwrap()
                    .kind;
                match kind {
                    "manifest_missing" => Refusal::new(kind).val("name", "m80fw.bin"),
                    _ => Refusal::new(kind),
                }
            })
            .collect();
        if refusals.is_empty() {
            ImageCheck::Accepted(facts)
        } else {
            ImageCheck::Refused {
                facts: Some(facts),
                refusals,
            }
        }
    }

    /// Runs one `check_cases.json` input.
    pub(crate) fn run_check(inp: &Value) -> CheckOutput {
        let source: Source = serde_json::from_value(inp["source"].clone()).unwrap();
        let ports = ports(&inp["ports"]);
        let records = records(&inp["records"]);
        let link = link(&inp["link"]);
        check(&CheckInput {
            source: &source,
            image: image(&inp["image"]),
            link: link.as_ref(),
            ports: &ports,
            records: &records,
            recovery: inp["recovery"].as_str(),
        })
    }

    /// Every row of `check_cases.json`: verdict, route, refusals (kinds, in order), notes, keyboard.
    #[test]
    fn every_check_case() {
        let f = fixture("check_cases.json");
        let cases = f["cases"].as_array().unwrap();
        assert!(cases.len() >= 30, "{}", cases.len());
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let out = run_check(&c["input"]);
            let e = &c["expected"];
            assert_eq!(serde_json::to_value(out.verdict).unwrap(), e["verdict"], "{name}: verdict");
            assert_eq!(serde_json::to_value(out.route).unwrap(), e["route"], "{name}: route");
            let kinds: Vec<&str> = out.refusals.iter().map(|r| r.kind).collect();
            let want: Vec<&str> = e["refusals"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            assert_eq!(kinds, want, "{name}: refusals");
            let notes: Vec<&str> = e["notes"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            assert_eq!(out.notes, notes, "{name}: notes");
            assert_eq!(serde_json::to_value(&out.keyboard).unwrap(), e["keyboard"], "{name}: keyboard");
            for r in &out.refusals {
                let reason = r.reason();
                assert!(!reason.text.contains('{') && !reason.next.contains('{'), "{name}: {}", r.kind);
            }
        }
    }

    /// The amended I11 (FU-DC5) by name: without a link an equal build is `reinstall`; linked it is `same_build`.
    #[test]
    fn without_a_link_the_same_build_is_reinstall_and_linked_it_is_refused() {
        let f = fixture("check_cases.json");
        let case = |n: &str| f["cases"].as_array().unwrap().iter().find(|c| c["name"] == n).unwrap().clone();
        for n in ["safe_mode_same_build", "safe_mode_same_build_file"] {
            let out = run_check(&case(n)["input"]);
            assert_eq!(out.verdict, Verdict::Reinstall, "{n}");
            assert!(out.refusals.is_empty(), "{n}");
        }
        let out = run_check(&case("linked_same_build")["input"]);
        assert_eq!(out.verdict, Verdict::Refused);
        assert_eq!(out.refusals[0].kind, "same_build");
    }

    #[test]
    fn every_offer_case() {
        let f = fixture("offer_cases.json");
        for c in f["cases"].as_array().unwrap() {
            let b = &c["bundled"];
            let bundled = (!b.is_null()).then(|| (b["version"].as_str().unwrap(), b["build"].as_str().unwrap()));
            let kb: Option<Keyboard> = serde_json::from_value(c["keyboard"].clone()).unwrap();
            assert_eq!(
                serde_json::to_value(offer(bundled, kb.as_ref())).unwrap(),
                c["offer"],
                "{}",
                c["name"]
            );
        }
    }

    /// `start_cases.json`'s params rows (`-32602`): the key, in the table's order.
    #[test]
    fn start_params_in_order() {
        let f = fixture("start_cases.json");
        for c in f["cases"].as_array().unwrap() {
            let name = c["name"].as_str().unwrap();
            let got = start_params(Some(&c["params"]));
            let e = &c["expected"]["error"];
            if e["code"] == -32602 {
                assert_eq!(got.err().map(|b| b.0), e["data"]["key"].as_str(), "{name}");
                assert_eq!(e["message"], format!("invalid params: {}", e["data"]["key"].as_str().unwrap()));
            } else {
                assert!(got.is_ok(), "{name}: {got:?}");
            }
        }
        // malformed: a missing source, an unknown kind, a missing confirm
        let ok_confirm = serde_json::json!({"sha256": "a".repeat(64), "device_id": "a1b2c3d4e5f6"});
        assert_eq!(start_params(Some(&serde_json::json!({"confirm": ok_confirm}))), Err(BadParam("source")));
        assert_eq!(
            start_params(Some(&serde_json::json!({"source": {"kind": "feed"}, "confirm": ok_confirm}))),
            Err(BadParam("source"))
        );
        assert_eq!(start_params(Some(&serde_json::json!({"source": {"kind": "bundled"}}))), Err(BadParam("confirm")));
        assert_eq!(
            start_params(Some(&serde_json::json!({"source": {"kind": "bundled"}, "confirm": ok_confirm, "dry_run": true, "route": "x"}))),
            Err(BadParam("route"))
        );
    }

    #[test]
    fn every_cancel_case() {
        let f = fixture("cancel_cases.json");
        for c in f["cases"].as_array().unwrap() {
            if c.get("job_id").is_some() {
                continue; // `no_job`: the feature's (tests in host/tests/fw_ipc.rs)
            }
            let stage: Stage = serde_json::from_value(c["stage"].clone()).unwrap();
            assert_eq!(cancellable(stage), c["cancellable"].as_bool().unwrap(), "{stage:?}");
            match cancel_answer(stage) {
                Ok(kind) => assert_eq!(c["expected"]["result"]["kind"], kind, "{stage:?}"),
                Err(kind) => assert_eq!(c["expected"]["error"]["data"]["kind"], kind, "{stage:?}"),
            }
        }
    }

    #[test]
    fn constants_are_the_contracts() {
        let f = fixture("constants.json");
        assert_eq!(f["m80fw_product"], M80FW_PRODUCT);
        assert_eq!(f["hold_s_max"], HOLD_S_MAX);
        assert_eq!(f["flash_mode_from"], "0.1.1");
        let cancellable_stages: Vec<Stage> = serde_json::from_value(f["cancellable_stages"].clone()).unwrap();
        let stages: Vec<Stage> = serde_json::from_value(f["stages"].clone()).unwrap();
        for s in stages {
            assert_eq!(cancellable(s), cancellable_stages.contains(&s), "{s:?}");
        }
    }
}
