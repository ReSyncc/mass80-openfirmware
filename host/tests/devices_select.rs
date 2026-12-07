//! devices: port roles (`docs/contracts/gaps1/README.md` "Row 32"), choosing between keyboards ("Row 36":
//! `devices.select`, `[devices] device_id`, `selected`, the session to another keyboard ended, the
//! connector's cell) and the problem `devices.safe_mode` (`docs/contracts/lifecycle/README.md` "Problem
//! ids"), against m80-sim with fake port lists (`StaticLister`): no real port is ever enumerated or
//! opened (the `auto` connector is built but never asked to connect).

mod common;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use common::Harness;
use m80_ipc::api::DevicesList;
use m80_link::{Endpoint, PortInfo, UsbFilter};
use m80_sim::{Sim, SimConfig};
use m80d::config::Config;
use m80d::features::devices::{connector, DeviceChoice};
use m80d::features::lifecycle::problems;
use m80d::stats::SyntheticSource;
use m80d::{Extensions, ServiceOptions, StaticLister};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::time::timeout;

const S: fn(u64) -> Duration = Duration::from_secs;

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/gaps1/fixtures")
        .join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// The ports of `ipc_devices_list.json` as enumeration would report them (two keyboards, the chip's
/// port in safe mode or flash mode, a port that is not USB).
fn fixture_ports() -> Vec<PortInfo> {
    let f = UsbFilter::default();
    let usb = |path: &str, pid, product: &str, serial: &str| {
        PortInfo::usb(
            path.into(),
            0x303A,
            pid,
            Some(serial.into()),
            Some("Espressif".into()),
            Some(product.into()),
            &f,
        )
    };
    vec![
        usb(
            "/dev/cu.usbmodem1101",
            0x4001,
            m80_link::transport::M80FW_USB_PRODUCT,
            "M80-A1B2C3D4E5F6",
        ),
        usb(
            "/dev/cu.usbmodem2101",
            0x4001,
            m80_link::transport::M80FW_USB_PRODUCT,
            "M80-0A0B0C0D0E0F",
        ),
        usb(
            "/dev/cu.usbmodem3101",
            0x1001,
            "USB JTAG/serial debug unit",
            "60:55:F9:00:00:01",
        ),
        PortInfo::other("/dev/cu.Bluetooth-Incoming-Port".into()),
    ]
}

fn chip_port_only() -> Vec<PortInfo> {
    vec![
        fixture_ports()[2].clone(),
        PortInfo::other("/dev/cu.Bluetooth-Incoming-Port".into()),
    ]
}

/// A service against a sim with `ports` as the bus, `config` as its configuration (config file in the
/// private directory) and `ext` for the features; `online`: the keyboard is there from the start.
fn service(
    ports: Vec<PortInfo>,
    config: Config,
    ext: Extensions,
    online: bool,
) -> (Harness, TempDir) {
    let sd = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    sim.set_online(online);
    let private = common::Private::new();
    let mut config = config;
    config.plugins.store_dir = store.path().display().to_string();
    let svc = common::service(
        ServiceOptions {
            config,
            config_path: private.config_path(),
            connector: sim.connector(),
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(ports)),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions: ext,
        },
        &private,
    );
    let h = svc.handle();
    (
        Harness {
            sim,
            service: Some(svc),
            h,
            sd,
            store,
            private,
        },
        tempfile::tempdir().unwrap(),
    )
}

async fn call(
    t: &Harness,
    method: &str,
    params: Value,
) -> Result<Value, m80_ipc::rpc::ErrorObject> {
    m80d::ipc::dispatch(&t.h, method, Some(params)).await
}

fn config_text(t: &Harness) -> String {
    std::fs::read_to_string(t.private.config_path()).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// devices.list

/// The fixture's bus gives the fixture's result: roles, device ids, `selected` from `[devices]`.
#[tokio::test]
async fn devices_list_reports_roles_and_the_choice() {
    let fx = fixture("ipc_devices_list.json");
    let config = Config::parse("[devices]\ndevice_id = \"a1b2c3d4e5f6\"\n", "test").unwrap();
    let (t, _d) = service(fixture_ports(), config, Extensions::default(), false);
    let r = call(&t, "devices.list", json!({})).await.unwrap();
    assert_eq!(r, fx["result"]);
    let typed: DevicesList = serde_json::from_value(r).unwrap();
    assert_eq!(typed.selected.as_deref(), Some("a1b2c3d4e5f6"));
    // an older service's list (no role, no selected) still decodes
    let mut old = fx["result"].clone();
    old.as_object_mut().unwrap().remove("selected");
    for p in old["ports"].as_array_mut().unwrap() {
        p.as_object_mut().unwrap().remove("role");
    }
    let old: DevicesList = serde_json::from_value(old).unwrap();
    assert!(old.selected.is_none() && old.ports.iter().all(|p| p.role.is_none()));
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// devices.select

/// `[devices] device_id` is written (and removed for null), other sections stay, `selected` follows.
#[tokio::test]
async fn devices_select_persists_the_devices_section() {
    let (t, _d) = service(
        fixture_ports(),
        Config::default(),
        Extensions::default(),
        false,
    );
    std::fs::create_dir_all(t.private.config_path().parent().unwrap()).unwrap();
    std::fs::write(t.private.config_path(), "# mine\n[log]\nlevel = \"info\"\n").unwrap();
    let fx = fixture("ipc_devices_select.json");
    let r = call(&t, "devices.select", fx["params"].clone())
        .await
        .unwrap();
    assert_eq!(r, fx["result"]);
    let text = config_text(&t);
    assert!(
        text.contains("[devices]\ndevice_id = \"0a0b0c0d0e0f\""),
        "{text}"
    );
    assert!(
        text.starts_with("# mine\n[log]\nlevel = \"info\"\n"),
        "{text}"
    );
    let back = Config::parse(&text, "test").unwrap();
    assert_eq!(
        back.features["devices"]["device_id"].as_str(),
        Some("0a0b0c0d0e0f")
    );
    let l = call(&t, "devices.list", json!({})).await.unwrap();
    assert_eq!(l["selected"], json!("0a0b0c0d0e0f"));

    let any = fixture("ipc_devices_select_any.json");
    assert_eq!(
        call(&t, "devices.select", any["params"].clone())
            .await
            .unwrap(),
        any["result"]
    );
    let text = config_text(&t);
    assert!(!text.contains("[devices]"), "absent = any keyboard: {text}");
    assert!(text.contains("[log]"));
    assert_eq!(
        call(&t, "devices.list", json!({})).await.unwrap()["selected"],
        Value::Null
    );
    t.shutdown().await;
}

/// Refused: an endpoint other than `auto` (the fixture's message and data), a bad id (the fixture), a
/// missing or non-text id; nothing is written then. A config that cannot be written is -32004.
#[tokio::test]
async fn devices_select_refuses_other_endpoints_and_bad_ids() {
    let mut tcp = Config::default();
    tcp.link.endpoint = "tcp://127.0.0.1:7880".into();
    let (t, _d) = service(fixture_ports(), tcp, Extensions::default(), false);
    let fx = fixture("ipc_devices_select_endpoint_error.json");
    let e = call(&t, "devices.select", fx["params"].clone())
        .await
        .unwrap_err();
    assert_eq!(serde_json::to_value(&e).unwrap(), fx["error"]);
    let e = call(&t, "devices.select", json!({"device_id": null}))
        .await
        .unwrap_err();
    assert_eq!(
        e.data,
        Some(json!({"key": "device_id", "reason": "endpoint"}))
    );
    assert!(!t.private.config_path().exists(), "nothing written");
    // `selected` is reported also when the endpoint is not auto (it has no effect there)
    assert_eq!(
        call(&t, "devices.list", json!({})).await.unwrap()["selected"],
        Value::Null
    );
    t.shutdown().await;

    let (t, _d) = service(
        fixture_ports(),
        Config::default(),
        Extensions::default(),
        false,
    );
    let fx = fixture("ipc_devices_select_bad_id_error.json");
    let e = call(&t, "devices.select", fx["params"].clone())
        .await
        .unwrap_err();
    assert_eq!(serde_json::to_value(&e).unwrap(), fx["error"]);
    for bad in [
        json!({}),
        json!({"device_id": 7}),
        json!({"device_id": "A1B2C3D4E5F6"}),
        json!({"device_id": "a1b2c3d4e5f"}),
    ] {
        let e = call(&t, "devices.select", bad.clone()).await.unwrap_err();
        assert_eq!(
            (e.code, e.data.clone()),
            (-32602, Some(json!({"key": "device_id"}))),
            "{bad}"
        );
    }
    assert!(!t.private.config_path().exists(), "nothing written");
    // a config directory that is a file: the configuration cannot be written
    std::fs::create_dir_all(t.private.root()).unwrap();
    std::fs::write(t.private.root().join("config"), b"not a directory").unwrap();
    let e = call(&t, "devices.select", json!({"device_id": "0a0b0c0d0e0f"}))
        .await
        .unwrap_err();
    assert_eq!(e.code, -32004);
    assert_eq!(
        call(&t, "devices.list", json!({})).await.unwrap()["selected"],
        Value::Null,
        "nothing changed"
    );
    t.shutdown().await;
}

/// A choice other than the linked keyboard ends that session and the next attempt starts at once; the
/// linked keyboard's own id, or null, changes no session.
#[tokio::test]
async fn devices_select_reconnects_only_for_another_keyboard() {
    let (t, _d) = service(
        fixture_ports(),
        Config::default(),
        Extensions::default(),
        true,
    );
    let info = t.linked(1).await;
    let linked_id = m80_proto::to_hex(&info.device.device_id);

    // the keyboard already linked: no new session
    call(&t, "devices.select", json!({"device_id": linked_id}))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(t.h.link_status().generation, 1);
    // null while linked: no new session
    call(&t, "devices.select", json!({"device_id": null}))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(t.h.link_status().generation, 1);

    // another keyboard: the session ends and the next attempt follows at the minimum back-off (the
    // simulator's connector ignores the choice, so it links again)
    let asked = std::time::Instant::now();
    call(&t, "devices.select", json!({"device_id": "0a0b0c0d0e0f"}))
        .await
        .unwrap();
    t.linked(2).await;
    assert!(asked.elapsed() < S(10), "{:?}", asked.elapsed());
    // the same choice again changes nothing
    call(&t, "devices.select", json!({"device_id": "0a0b0c0d0e0f"}))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(t.h.link_status().generation, 2);
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// the connector (lifecycle L7's hook)

/// `features::devices::connector`: the cell from `[devices] device_id`, the `auto` connector for `auto`,
/// the plain one otherwise (the cell kept); a service given that cell writes it on `devices.select`.
#[tokio::test]
async fn the_connector_and_its_cell_from_the_devices_section() {
    let cfg = Config::parse("[devices]\ndevice_id = \"a1b2c3d4e5f6\"\n", "test").unwrap();
    let (c, choice) = connector(&cfg, &Endpoint::Auto).unwrap();
    assert_eq!(
        c.describe(),
        "auto (usb 303a:4001 \"MASS80 Screen (m80fw)\")"
    );
    assert_eq!(choice.get().as_deref(), Some("a1b2c3d4e5f6"));
    let (c, choice2) = connector(&cfg, &Endpoint::Tcp("127.0.0.1:7880".into())).unwrap();
    assert_eq!(c.describe(), "tcp://127.0.0.1:7880");
    assert_eq!(
        choice2.get().as_deref(),
        Some("a1b2c3d4e5f6"),
        "kept, without effect"
    );
    let (_, none) = connector(&Config::default(), &Endpoint::Auto).unwrap();
    assert_eq!(none.get(), None, "absent: any keyboard");
    // an id that is not one is refused in the file (and is no choice: the unit tests)
    assert!(Config::parse("[devices]\ndevice_id = \"XYZ\"\n", "test").is_err());
    assert_eq!(DeviceChoice::from_config(&Config::default()).get(), None);

    // main.rs puts the cell into the extensions: devices.select writes the one the connector reads
    let mut ext = Extensions::default();
    ext.insert(choice.clone());
    let (t, _d) = service(fixture_ports(), cfg, ext, false);
    assert_eq!(
        call(&t, "devices.list", json!({})).await.unwrap()["selected"],
        json!("a1b2c3d4e5f6")
    );
    call(&t, "devices.select", json!({"device_id": "0a0b0c0d0e0f"}))
        .await
        .unwrap();
    assert_eq!(choice.get().as_deref(), Some("0a0b0c0d0e0f"));
    call(&t, "devices.select", json!({"device_id": null}))
        .await
        .unwrap();
    assert_eq!(choice.get(), None);
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// devices.safe_mode

fn safe_mode(t: &Harness) -> Option<m80_ipc::api::service::Problem> {
    problems(&t.h)
        .list()
        .into_iter()
        .find(|p| p.id == "devices.safe_mode")
}

async fn until(what: &str, f: impl Fn() -> bool) {
    timeout(S(60), async {
        while !f() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

/// While not linked, the chip's port and no keyboard: the problem (the lifecycle contract's example,
/// `since_ms` aside); cleared when the keyboard links.
#[tokio::test]
async fn safe_mode_is_set_while_only_the_chip_port_is_listed_and_cleared_when_linked() {
    let (t, _d) = service(
        chip_port_only(),
        Config::default(),
        Extensions::default(),
        false,
    );
    until("devices.safe_mode", || safe_mode(&t).is_some()).await;
    let p = safe_mode(&t).unwrap();
    let mut want = {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../docs/contracts/lifecycle/fixtures/problems_examples.json");
        let all: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        all["devices.safe_mode"].clone()
    };
    want["since_ms"] = json!(p.since_ms);
    assert_eq!(serde_json::to_value(&p).unwrap(), want);
    t.sim.set_online(true);
    t.linked(1).await;
    until("cleared when linked", || safe_mode(&t).is_none()).await;
    t.shutdown().await;
}

/// No problem with a keyboard port listed, none without the chip's port, none while a firmware update
/// holds the link (fw-update R-G1), and none watched with a `tcp://` endpoint.
#[tokio::test]
async fn safe_mode_is_not_set_otherwise() {
    // the whole fixture bus: the chip's port, but keyboards too
    let (t, _d) = service(
        fixture_ports(),
        Config::default(),
        Extensions::default(),
        false,
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(safe_mode(&t).is_none());
    t.shutdown().await;
    // nothing of the keyboard on the bus
    let (t, _d) = service(
        vec![PortInfo::other("/dev/cu.x".into())],
        Config::default(),
        Extensions::default(),
        false,
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(safe_mode(&t).is_none());
    t.shutdown().await;
    // the emulator / simulator endpoint: not watched
    let mut tcp = Config::default();
    tcp.link.endpoint = "tcp://127.0.0.1:7880".into();
    let (t, _d) = service(chip_port_only(), tcp, Extensions::default(), false);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(safe_mode(&t).is_none());
    t.shutdown().await;
}

/// While a firmware update holds the link (`WaitCause::Held`) the chip's port is the update's own: the
/// problem is cleared and not set again until the hold ends.
#[tokio::test]
async fn safe_mode_is_not_set_while_the_link_is_held() {
    let (t, _d) = service(
        chip_port_only(),
        Config::default(),
        Extensions::default(),
        false,
    );
    until("devices.safe_mode", || safe_mode(&t).is_some()).await;
    let hold = t.h.link().hold("test: a firmware update");
    until("held", || {
        matches!(
            t.h.link().wait_cause(),
            Some(m80_link::supervisor::WaitCause::Held)
        )
    })
    .await;
    until("cleared while held", || safe_mode(&t).is_none()).await;
    // the 5 s enumeration passes while held: still none
    tokio::time::sleep(S(6)).await;
    assert!(safe_mode(&t).is_none());
    drop(hold);
    until("set again after the hold", || safe_mode(&t).is_some()).await;
    t.shutdown().await;
}
