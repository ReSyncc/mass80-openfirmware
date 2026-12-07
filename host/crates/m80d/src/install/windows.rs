//! Windows: per-user autostart through the `HKCU\...\Run` registry value. **Untested** on Windows
//! (developed on macOS; the text handling here is unit-tested everywhere).
//!
//! The Run key needs no administrator rights (unlike an ONLOGON scheduled task). The binary is a
//! console application: started with `--log-file`, m80d frees a console it alone owns
//! (`features/lifecycle/windows.rs`), so a login start shows a console window for a moment only
//! (`docs/contracts/lifecycle/` README "Windows").

use super::Plan;

/// Registry key holding per-user autostart entries.
pub const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's per-entry switch for the Run values (first byte `03`: disabled by the user;
/// observed, not documented).
pub const APPROVED_KEY: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Value name.
pub const VALUE: &str = "m80d";

/// Splits a command line into arguments (CommandLineToArgvW rules, the inverse of [`quote_arg`]):
/// the first argument (the program) ends at the first space outside quotes and takes backslashes
/// literally; the others follow the backslash / quote rules.
pub fn split_command_line(line: &str) -> Vec<String> {
    let mut args = vec![];
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    // the program name
    while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
        i += 1;
    }
    if i >= chars.len() {
        return args;
    }
    let mut prog = String::new();
    if chars[i] == '"' {
        i += 1;
        while i < chars.len() && chars[i] != '"' {
            prog.push(chars[i]);
            i += 1;
        }
        i += 1;
    } else {
        while i < chars.len() && chars[i] != ' ' && chars[i] != '\t' {
            prog.push(chars[i]);
            i += 1;
        }
    }
    args.push(prog);
    // the arguments
    loop {
        while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let mut arg = String::new();
        let mut quoted = false;
        while i < chars.len() {
            let c = chars[i];
            if c == '\\' {
                let mut n = 0;
                while i < chars.len() && chars[i] == '\\' {
                    n += 1;
                    i += 1;
                }
                if i < chars.len() && chars[i] == '"' {
                    arg.push_str(&"\\".repeat(n / 2));
                    if n % 2 == 1 {
                        arg.push('"');
                        i += 1;
                    }
                } else {
                    arg.push_str(&"\\".repeat(n));
                }
                continue;
            }
            if c == '"' {
                if quoted && chars.get(i + 1) == Some(&'"') {
                    arg.push('"');
                    i += 2;
                    continue;
                }
                quoted = !quoted;
                i += 1;
                continue;
            }
            if !quoted && (c == ' ' || c == '\t') {
                break;
            }
            arg.push(c);
            i += 1;
        }
        args.push(arg);
    }
    args
}

/// The data of the value `name` in `reg query <key> /v <name>`'s output (`    name    REG_SZ
/// data`): `(type, data)`, None when the output has no such line.
pub fn reg_query_value(stdout: &str, name: &str) -> Option<(String, String)> {
    for line in stdout.lines() {
        let t = line.trim_start();
        let Some(rest) = t.strip_prefix(name) else {
            continue;
        };
        // the separator is four spaces (or a tab) between the columns
        if !(rest.starts_with("    ") || rest.starts_with('\t')) {
            continue;
        }
        let rest = rest.trim_start();
        let (ty, data) = match rest.find([' ', '\t']) {
            Some(i) => (&rest[..i], rest[i..].trim_start()),
            None => (rest, ""),
        };
        if ty.starts_with("REG_") {
            return Some((
                ty.to_owned(),
                data.trim_end_matches(['\r', '\n']).to_owned(),
            ));
        }
    }
    None
}

/// Task Manager's `StartupApproved` data (`REG_BINARY` hex): disabled when its first byte is `03`
/// (`02` is enabled; anything else counts as enabled).
pub fn startup_disabled(hex: &str) -> bool {
    hex.trim().get(..2).is_some_and(|b| b == "03")
}

/// `reg add <RUN_KEY> /v m80d /t REG_SZ /d <command line> /f`.
pub fn reg_add_argv(args: &[String]) -> Vec<String> {
    vec![
        "reg".into(),
        "add".into(),
        RUN_KEY.into(),
        "/v".into(),
        VALUE.into(),
        "/t".into(),
        "REG_SZ".into(),
        "/d".into(),
        command_line(args),
        "/f".into(),
    ]
}

/// `reg query <key> /v m80d`.
pub fn reg_query_argv(key: &str) -> Vec<String> {
    vec![
        "reg".into(),
        "query".into(),
        key.into(),
        "/v".into(),
        VALUE.into(),
    ]
}

/// `reg delete <RUN_KEY> /v m80d /f`.
pub fn reg_delete_argv() -> Vec<String> {
    vec![
        "reg".into(),
        "delete".into(),
        RUN_KEY.into(),
        "/v".into(),
        VALUE.into(),
        "/f".into(),
    ]
}

/// Quotes one argument for the Windows command line (CommandLineToArgvW rules).
pub fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"']) {
        return a.to_owned();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for c in a.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            c => {
                out.push_str(&"\\".repeat(backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// The command line stored in the Run value.
pub fn command_line(args: &[String]) -> String {
    args.iter()
        .map(|a| quote_arg(a))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Install: add the Run value (takes effect at next logon) and start the service now.
pub fn install_plan(args: &[String]) -> Plan {
    let mut start = vec![
        "cmd".to_string(),
        "/C".into(),
        "start".into(),
        "\"\"".into(),
        "/B".into(),
    ];
    start.extend(args.iter().cloned());
    Plan {
        write: vec![],
        remove: vec![],
        commands: vec![(reg_add_argv(args), false), (start, true)],
    }
}

/// Uninstall: remove the Run value (a running instance keeps running until logoff).
pub fn uninstall_plan() -> Plan {
    Plan {
        write: vec![],
        remove: vec![],
        commands: vec![(reg_delete_argv(), true)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(quote_arg("run"), "run");
        assert_eq!(
            quote_arg(r"C:\Program Files\m80\m80d.exe"),
            r#""C:\Program Files\m80\m80d.exe""#
        );
        assert_eq!(quote_arg(r#"a"b"#), r#""a\"b""#);
        assert_eq!(quote_arg(r"C:\dir with space\"), r#""C:\dir with space\\""#);
        assert_eq!(quote_arg(""), r#""""#);
    }

    #[test]
    fn split_inverts_quote() {
        let cases: Vec<Vec<String>> = vec![
            vec![
                r"C:\Users\me\AppData\Local\MASS80 Manager\m80d.exe".into(),
                "run".into(),
            ],
            vec![
                r"C:\m80d.exe".into(),
                "run".into(),
                "--endpoint".into(),
                "tcp://127.0.0.1:7880".into(),
            ],
            vec![
                r"C:\a b\m80d.exe".into(),
                r#"a"b"#.into(),
                r"C:\dir with space\".into(),
                String::new(),
                r"x\\y".into(),
            ],
        ];
        for args in cases {
            assert_eq!(split_command_line(&command_line(&args)), args);
        }
        assert_eq!(split_command_line("   "), Vec::<String>::new());
        assert_eq!(
            split_command_line(r#"m80d.exe "a ""b"" c""#),
            vec!["m80d.exe", r#"a "b" c"#]
        );
    }

    #[test]
    fn reg_output() {
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\r\n    \
                   m80d    REG_SZ    \"C:\\Program Files\\m80\\m80d.exe\" run --log-file default\r\n\r\n";
        assert_eq!(
            reg_query_value(out, VALUE),
            Some((
                "REG_SZ".into(),
                r#""C:\Program Files\m80\m80d.exe" run --log-file default"#.into()
            ))
        );
        assert_eq!(
            reg_query_value(out, "m80"),
            None,
            "a prefix is not the name"
        );
        assert_eq!(reg_query_value("ERROR: not found\r\n", VALUE), None);
        let bin = "    m80d    REG_BINARY    030000000000000000000000\r\n";
        let (ty, data) = reg_query_value(bin, VALUE).unwrap();
        assert_eq!(ty, "REG_BINARY");
        assert!(startup_disabled(&data));
        assert!(!startup_disabled("020000000000000000000000"));
        assert!(!startup_disabled(""));
    }

    #[test]
    fn plan() {
        let args = vec![r"C:\Program Files\m80\m80d.exe".to_string(), "run".into()];
        let p = install_plan(&args);
        let reg = &p.commands[0].0;
        assert_eq!(&reg[..3], &["reg", "add", RUN_KEY]);
        assert_eq!(reg[8], r#""C:\Program Files\m80\m80d.exe" run"#);
        let u = uninstall_plan();
        assert_eq!(&u.commands[0].0[..2], &["reg", "delete"]);
    }
}
