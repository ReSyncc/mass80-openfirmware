//! The "Copy details" text (`ipc.md` §3 `service_details`, `fixtures/app_service_details.json`): plain
//! lines, in a fixed order; nothing else (no environment, no config contents beyond the service's own
//! error message).

use std::fmt::Write as _;

use super::types::{Diagnosis, ExitDesc, ServiceLifecycle};

fn exit_words(e: &ExitDesc) -> String {
    match e {
        ExitDesc::Signal { signal, name } => format!("signal {signal} ({name})"),
        ExitDesc::Code {
            code,
            name: Some(n),
        } => format!("code {code} ({n})"),
        ExitDesc::Code { code, name: None } => format!("code {code}"),
    }
}

fn snake<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The text for `lc` and the app's latest `m80d diagnose` (`None` when the app has no m80d).
pub fn details_text(lc: &ServiceLifecycle, diag: Option<&Diagnosis>) -> String {
    let mut out = String::new();
    let mut line = |s: String| {
        out.push_str(&s);
        out.push('\n');
    };
    line(format!(
        "MASS80 Manager {} (app protocol {}) on {}",
        lc.app.version,
        lc.app.api_major,
        snake(&lc.app.platform)
    ));
    line(format!(
        "Service state: {} since {}",
        lc.state.as_str(),
        lc.since_ms
    ));
    if let Some(r) = &lc.reason {
        line(format!("Reason: {}", r.text));
        if let Some(e) = &r.exit {
            line(format!("Exit: {}", exit_words(e)));
        }
        if let Some(d) = r.detail.as_deref().filter(|d| !d.is_empty()) {
            line("Service message:".to_owned());
            for l in d.lines() {
                line(format!("  {l}"));
            }
        }
    }
    match (&lc.app.m80d, &lc.app.m80d_version) {
        (Some(p), v) => line(format!(
            "App's m80d: {p} ({})",
            v.as_deref().unwrap_or("version unknown")
        )),
        (None, _) => line("App's m80d: not found".to_owned()),
    }
    if let Some(s) = &lc.service {
        line(format!(
            "Last seen service: {} {}, protocol {}, pid {}, started by {}",
            s.exe.as_deref().unwrap_or("unknown"),
            s.version,
            s.api_major,
            s.pid,
            snake(&s.started_by)
        ));
    }
    match diag {
        Some(d) => {
            let li = &d.login_item;
            line(format!(
                "Start at login: {} ({} -> {})",
                snake(&li.health),
                li.path.as_deref().unwrap_or("none"),
                li.program.as_deref().unwrap_or("none")
            ));
            line(format!(
                "Config: {} ({})",
                d.config.path,
                if d.config.ok { "ok" } else { "invalid" }
            ));
            let mut s = String::new();
            let _ = write!(s, "Log: {}, last {} lines:", d.log.path, d.log.lines.len());
            line(s);
            for l in &d.log.lines {
                line(format!("  {l}"));
            }
        }
        None => {
            line("Start at login: unknown".to_owned());
            line("Config: unknown".to_owned());
            line("Log: unknown".to_owned());
        }
    }
    out
}
