//! Linux: systemd user unit. **Untested** on a real systemd host (generation is unit-tested).

use std::path::{Path, PathBuf};

use super::Plan;

/// Unit name.
pub const UNIT: &str = "m80d.service";

fn quote(a: &str) -> String {
    if a.chars()
        .all(|c| c.is_ascii_alphanumeric() || "/-_.:=@+".contains(c))
        && !a.is_empty()
    {
        a.to_owned()
    } else {
        format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// Unit file contents.
pub fn unit(args: &[String]) -> String {
    let exec = args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ");
    format!(
        "[Unit]\nDescription=MASS80 screen module service\n\n[Service]\nExecStart={exec}\nRestart=on-failure\nRestartSec=10\nNice=5\n\n[Install]\nWantedBy=default.target\n"
    )
}

/// `~/.config/systemd/user/m80d.service`.
pub fn unit_path(home: &Path) -> PathBuf {
    home.join(".config/systemd/user").join(UNIT)
}

/// Install plan.
pub fn install_plan(home: &Path, args: &[String]) -> Plan {
    Plan {
        write: vec![(unit_path(home), unit(args))],
        remove: vec![],
        commands: vec![
            (
                vec!["systemctl".into(), "--user".into(), "daemon-reload".into()],
                false,
            ),
            (
                vec![
                    "systemctl".into(),
                    "--user".into(),
                    "enable".into(),
                    "--now".into(),
                    UNIT.into(),
                ],
                false,
            ),
        ],
    }
}

/// Uninstall plan.
pub fn uninstall_plan(home: &Path) -> Plan {
    Plan {
        write: vec![],
        remove: vec![unit_path(home)],
        commands: vec![(
            vec![
                "systemctl".into(),
                "--user".into(),
                "disable".into(),
                "--now".into(),
                UNIT.into(),
            ],
            true,
        )],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_file() {
        let u = unit(&["/opt/m 80/m80d".into(), "run".into()]);
        assert!(u.contains("ExecStart=\"/opt/m 80/m80d\" run\n"));
        assert!(u.contains("Restart=on-failure"));
        assert!(u.contains("WantedBy=default.target"));
        let p = install_plan(
            Path::new("/home/me"),
            &["/usr/bin/m80d".into(), "run".into()],
        );
        assert_eq!(
            p.write[0].0,
            PathBuf::from("/home/me/.config/systemd/user/m80d.service")
        );
    }
}
