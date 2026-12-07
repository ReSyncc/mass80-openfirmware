//! macOS per-user launchd agent: the login item `~/Library/LaunchAgents/dev.m80.m80d.plist` and the
//! app's session job (the same plist with `--started-by app`, outside `LaunchAgents`;
//! `docs/contracts/lifecycle/` README "The plist").

use std::path::{Path, PathBuf};

use super::Plan;

/// launchd label (also the plist file stem).
pub const LABEL: &str = "dev.m80.m80d";

/// The desktop app's bundle identifier (`AssociatedBundleIdentifiers`: macOS 13+ names the app in
/// System Settings → Login Items when it and m80d are signed by the same team).
pub const APP_BUNDLE_ID: &str = "dev.m80.manager";

fn xml_unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        o.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find(';') else {
            o.push_str(tail);
            return o;
        };
        let ent = &tail[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => o.push(c),
            None => o.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    o.push_str(rest);
    o
}

/// The `ProgramArguments` of a plist's XML text (what [`plist`] writes, or a plist an older
/// `m80d install` wrote): None when the text has no such array of strings.
pub fn program_arguments(text: &str) -> Option<Vec<String>> {
    let after_key = &text[text.find("<key>ProgramArguments</key>")? + 27..];
    let body = after_key.trim_start();
    let body = body.strip_prefix("<array>")?;
    let body = &body[..body.find("</array>")?];
    let mut args = vec![];
    let mut rest = body;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if let Some(r) = rest.strip_prefix("<string/>") {
            args.push(String::new());
            rest = r;
            continue;
        }
        let r = rest.strip_prefix("<string>")?;
        let end = r.find("</string>")?;
        args.push(xml_unescape(&r[..end]));
        rest = &r[end + 9..];
    }
    Some(args)
}

fn xml_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            c => o.push(c),
        }
    }
    o
}

/// Agent plist. `args[0]` is the absolute path of the binary. The agent starts at login (when the
/// plist is in `LaunchAgents`), is restarted if it crashes (but not after a clean exit: `m80d stop`,
/// `service.stop`, SIGTERM), is throttled to one restart per 10 s, and logs to `log_path` (what is
/// written before m80d opens its own log file). Byte-exact: `docs/contracts/lifecycle/fixtures/
/// login_item_files.json`.
pub fn plist(args: &[String], log_path: &Path) -> String {
    let mut a = String::new();
    for arg in args {
        a.push_str(&format!("\t\t<string>{}</string>\n", xml_escape(arg)));
    }
    let log = xml_escape(&log_path.display().to_string());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LABEL}</string>
	<key>AssociatedBundleIdentifiers</key>
	<array>
		<string>{APP_BUNDLE_ID}</string>
	</array>
	<key>ProgramArguments</key>
	<array>
{a}	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<dict>
		<key>SuccessfulExit</key>
		<false/>
	</dict>
	<key>ThrottleInterval</key>
	<integer>10</integer>
	<key>ProcessType</key>
	<string>Background</string>
	<key>StandardOutPath</key>
	<string>{log}</string>
	<key>StandardErrorPath</key>
	<string>{log}</string>
</dict>
</plist>
"#
    )
}

/// `~/Library/LaunchAgents/dev.m80.m80d.plist`.
pub fn plist_path(home: &Path) -> PathBuf {
    home.join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist"))
}

/// `~/Library/Logs/m80d.log`.
pub fn log_path(home: &Path) -> PathBuf {
    home.join("Library/Logs/m80d.log")
}

/// The app's session job: `<data dir>/launchd/dev.m80.m80d.plist` (not a login item: it is not in
/// a `LaunchAgents` directory).
pub fn session_plist_path(data_dir: &Path) -> PathBuf {
    data_dir.join("launchd").join(format!("{LABEL}.plist"))
}

/// Install: write the plist, unload any previous copy, bootstrap into the GUI domain.
pub fn install_plan(home: &Path, uid: u32, args: &[String]) -> Plan {
    let path = plist_path(home);
    let domain = format!("gui/{uid}");
    Plan {
        write: vec![(path.clone(), plist(args, &log_path(home)))],
        remove: vec![],
        commands: vec![
            (
                vec![
                    "launchctl".into(),
                    "bootout".into(),
                    format!("{domain}/{LABEL}"),
                ],
                true,
            ),
            (
                vec![
                    "launchctl".into(),
                    "bootstrap".into(),
                    domain,
                    path.display().to_string(),
                ],
                false,
            ),
        ],
    }
}

/// Uninstall: unload and remove the plist.
pub fn uninstall_plan(home: &Path, uid: u32) -> Plan {
    Plan {
        write: vec![],
        remove: vec![plist_path(home)],
        commands: vec![(
            vec![
                "launchctl".into(),
                "bootout".into(),
                format!("gui/{uid}/{LABEL}"),
            ],
            true,
        )],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args() -> Vec<String> {
        vec![
            "/Applications/M80 & Co/m80d".into(),
            "run".into(),
            "--endpoint".into(),
            "tcp://127.0.0.1:7880".into(),
        ]
    }

    #[test]
    fn program_arguments_read_back() {
        let p = plist(&args(), Path::new("/Users/me/Library/Logs/m80d.log"));
        assert_eq!(program_arguments(&p), Some(args()));
        // a plist an older `m80d install` wrote (no AssociatedBundleIdentifiers), other spacing
        let old = "<plist version=\"1.0\">\n<dict>\n<key>Label</key><string>dev.m80.m80d</string>\n\
                   <key>ProgramArguments</key>\n  <array>\n    <string>/opt/m80d</string>\n    \
                   <string>run</string><string/>\n  <string>a&lt;b&#x26;c&#38;d</string>\n  </array>\n</dict>\n</plist>\n";
        assert_eq!(
            program_arguments(old),
            Some(vec![
                "/opt/m80d".into(),
                "run".into(),
                String::new(),
                "a<b&c&d".into()
            ])
        );
        assert_eq!(program_arguments("<plist><dict></dict></plist>"), None);
        assert_eq!(
            program_arguments("<key>ProgramArguments</key><array><integer>1</integer></array>"),
            None
        );
        assert_eq!(xml_unescape("&bogus; &amp"), "&bogus; &amp");
    }

    #[test]
    fn plist_contents() {
        let p = plist(&args(), Path::new("/Users/me/Library/Logs/m80d.log"));
        assert!(p.contains("<string>dev.m80.m80d</string>"));
        assert!(p.contains(
            "<key>Label</key>\n\t<string>dev.m80.m80d</string>\n\t<key>AssociatedBundleIdentifiers</key>\n\t<array>\n\t\t<string>dev.m80.manager</string>\n\t</array>\n"
        ));
        assert!(p.contains("<string>/Applications/M80 &amp; Co/m80d</string>"));
        assert!(p.contains("<string>run</string>"));
        assert!(p.contains("<key>RunAtLoad</key>\n\t<true/>"));
        assert!(p.contains("<key>SuccessfulExit</key>\n\t\t<false/>"));
        assert!(p.contains("<string>/Users/me/Library/Logs/m80d.log</string>"));
        assert!(!p.contains("& "), "unescaped ampersand");
        // ProgramArguments preserve order.
        let i_exe = p.find("m80d</string>").unwrap();
        let i_run = p.find("<string>run</string>").unwrap();
        let i_ep = p.find("<string>--endpoint</string>").unwrap();
        assert!(i_exe < i_run && i_run < i_ep);
    }

    #[test]
    fn escaping() {
        assert_eq!(
            xml_escape(r#"<a href="x">'&'</a>"#),
            "&lt;a href=&quot;x&quot;&gt;&apos;&amp;&apos;&lt;/a&gt;"
        );
    }

    #[test]
    fn plans() {
        let home = Path::new("/Users/me");
        let p = install_plan(home, 501, &args());
        assert_eq!(
            p.write[0].0,
            PathBuf::from("/Users/me/Library/LaunchAgents/dev.m80.m80d.plist")
        );
        assert_eq!(
            p.commands[0].0,
            vec!["launchctl", "bootout", "gui/501/dev.m80.m80d"]
        );
        assert!(p.commands[0].1, "bootout of a missing agent is ignored");
        assert_eq!(
            p.commands[1].0,
            vec![
                "launchctl",
                "bootstrap",
                "gui/501",
                "/Users/me/Library/LaunchAgents/dev.m80.m80d.plist"
            ]
        );
        let u = uninstall_plan(home, 501);
        assert_eq!(u.remove, vec![plist_path(home)]);
        assert!(u
            .describe()
            .contains("launchctl bootout gui/501/dev.m80.m80d"));
    }

    /// Validates the generated plist with Apple's own linter when available (no system changes).
    #[cfg(target_os = "macos")]
    #[test]
    fn plutil_accepts_plist() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("a.plist");
        std::fs::write(&f, plist(&args(), &t.path().join("log"))).unwrap();
        match std::process::Command::new("plutil")
            .arg("-lint")
            .arg(&f)
            .output()
        {
            Ok(o) => assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout)),
            Err(_) => eprintln!("plutil not available; skipped"),
        }
    }
}
