//! fw-bridge (`docs/contracts/fw-update/README.md` "Who may start an update"): the `fw_*` commands are granted to the
//! main window only. Checked on the access control list exactly as the app embeds it: the build script's resolved
//! inputs (`$OUT_DIR/acl-manifests.json`, `capabilities.json`, written by `tauri-build` from `capabilities/` and
//! `permissions/`) resolved with Tauri's own resolver, then asked the question Tauri asks at every call
//! (`RuntimeAuthority::resolve_access`: the command, the window, the webview, the origin). And since an app
//! permission makes Tauri check every app command, every command `lib.rs` registers must be granted to the main
//! window, or the app would lose it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use tauri_utils::acl::capability::Capability;
use tauri_utils::acl::manifest::Manifest;
use tauri_utils::acl::resolved::Resolved;
use tauri_utils::acl::{ExecutionContext, APP_ACL_KEY};
use tauri_utils::platform::Target;

const FW_COMMANDS: [&str; 6] = [
    "fw_status",
    "fw_check",
    "fw_start",
    "fw_cancel",
    "fw_retry",
    "fw_dismiss",
];

fn out_dir() -> PathBuf {
    PathBuf::from(env!("OUT_DIR"))
}

fn read<T: serde::de::DeserializeOwned>(name: &str) -> T {
    let p = out_dir().join(name);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn resolved(target: Target) -> Resolved {
    let manifests: BTreeMap<String, Manifest> = read("acl-manifests.json");
    let capabilities: BTreeMap<String, Capability> = read("capabilities.json");
    Resolved::resolve(&manifests, capabilities, target).expect("the ACL resolves")
}

/// What Tauri's `resolve_access` answers for a call from local content (the app's own pages) or a remote URL.
fn allowed(acl: &Resolved, command: &str, window: &str, webview: &str, local: bool) -> bool {
    let denied = acl.denied_commands.get(command).is_some_and(|d| {
        d.iter()
            .any(|c| !local || c.context == ExecutionContext::Local)
    });
    !denied
        && acl.allowed_commands.get(command).is_some_and(|cmds| {
            cmds.iter().any(|c| {
                (if local {
                    c.context == ExecutionContext::Local
                } else {
                    c.context != ExecutionContext::Local
                }) && (c.webviews.iter().any(|w| w.matches(webview))
                    || c.windows.iter().any(|w| w.matches(window)))
            })
        })
}

/// The commands `lib.rs` registers (`tauri::generate_handler![...]`), module paths dropped.
fn registered() -> Vec<String> {
    let lib =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let list = lib
        .split("generate_handler![")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("lib.rs registers its commands with generate_handler!");
    list.split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.rsplit("::").next().unwrap().to_owned())
        .collect()
}

#[test]
fn fw_commands_are_granted_to_the_main_window_only() {
    for target in [Target::MacOS, Target::Windows, Target::Linux] {
        let acl = resolved(target);
        // Tauri checks app commands at all only when the app defines its permissions.
        assert!(
            acl.has_app_acl,
            "{target:?}: no app ACL, so every window could call every command"
        );
        for cmd in FW_COMMANDS {
            assert!(
                allowed(&acl, cmd, "main", "main", true),
                "{target:?}: {cmd} not granted to main"
            );
            for (window, webview) in [
                ("other", "other"),
                ("settings", "settings"),
                ("main-2", "main-2"),
            ] {
                assert!(
                    !allowed(&acl, cmd, window, webview, true),
                    "{target:?}: {cmd} granted to the window {window}"
                );
            }
            // Never to remote content, not even in the main window.
            assert!(
                !allowed(&acl, cmd, "main", "main", false),
                "{target:?}: {cmd} granted to remote content"
            );
            // Granted by window, never by a webview label another window could carry.
            assert!(
                acl.allowed_commands[cmd]
                    .iter()
                    .all(|c| c.webviews.is_empty()),
                "{target:?}: {cmd} granted by webview label"
            );
        }
    }
}

#[test]
fn every_registered_command_is_granted_to_the_main_window() {
    let commands = registered();
    assert!(commands.len() > FW_COMMANDS.len(), "{commands:?}");
    for f in FW_COMMANDS {
        assert!(
            commands.contains(&f.to_owned()),
            "{f} is not registered: {commands:?}"
        );
    }
    for target in [Target::MacOS, Target::Windows, Target::Linux] {
        let acl = resolved(target);
        for cmd in &commands {
            assert!(
                allowed(&acl, cmd, "main", "main", true),
                "{target:?}: {cmd} is not granted to main"
            );
        }
    }
}

#[test]
fn the_app_permissions_name_exactly_the_registered_commands() {
    let manifests: BTreeMap<String, Manifest> = read("acl-manifests.json");
    let app = &manifests[APP_ACL_KEY];
    let of = |id: &str| -> BTreeSet<String> {
        app.permissions[id].commands.allow.iter().cloned().collect()
    };
    let fw = of("allow-fw-commands");
    let rest = of("allow-app-commands");
    assert_eq!(fw, FW_COMMANDS.iter().map(|s| s.to_string()).collect());
    assert!(fw.is_disjoint(&rest));
    let all: BTreeSet<String> = fw.union(&rest).cloned().collect();
    assert_eq!(
        all,
        registered().into_iter().collect::<BTreeSet<_>>(),
        "permissions/commands.toml vs lib.rs"
    );

    // Only capabilities scoped to the main window, local content, grant the fw commands.
    let capabilities: BTreeMap<String, Capability> = read("capabilities.json");
    let granting: Vec<&Capability> = capabilities
        .values()
        .filter(|c| {
            c.permissions
                .iter()
                .any(|p| p.identifier().get() == "allow-fw-commands")
        })
        .collect();
    assert_eq!(granting.len(), 1);
    let c = granting[0];
    assert_eq!(c.identifier, "fw");
    assert_eq!(c.windows, ["main"]);
    assert!(c.webviews.is_empty() && c.local && c.remote.is_none());
}
