//! `m80ctl theme list | get [ID | --slot S] | set [ID] [--scope S | --slot S] | import PATH [--replace] |
//! save PATH [--replace] | export ID PATH | delete ID | validate PATH` (`host/docs/ipc/theme.md`),
//! one-to-one onto the `theme.*` methods.

use std::path::{Path, PathBuf};

use m80_ipc::api::theme::{
    method, Problem, ThemeGet, ThemeImportResult, ThemeList, ThemeSaveResult, ThemeSetResult,
    ThemeSlots, ThemeValidateResult,
};
use serde_json::{json, Map, Value};

use super::{absolute, err, print_json, Ctx};

/// The `theme` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Themes: list, pick, scope, import, export, delete, validate.
    Theme {
        #[command(subcommand)]
        cmd: ThemeCmd,
    },
}

/// `m80ctl theme` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum ThemeCmd {
    /// Every theme: built-ins first, then user themes; the active one marked.
    List,
    /// One theme (default: the active one, or with --slot the one that slot puts in effect), the
    /// theme in effect and the slots.
    Get {
        /// Theme id.
        #[arg(conflicts_with = "slot")]
        id: Option<String>,
        /// global | this_computer: that slot's theme; the scope does not change.
        #[arg(long)]
        slot: Option<String>,
    },
    /// Pick a theme for the active scope (or --scope); --scope alone switches scope; with --slot,
    /// set that slot's theme and leave the scope as it is.
    Set {
        /// Theme id.
        id: Option<String>,
        /// global | this_computer.
        #[arg(long, conflicts_with = "slot")]
        scope: Option<String>,
        /// global | this_computer (needs an id).
        #[arg(long, requires = "id")]
        slot: Option<String>,
    },
    /// Check and store a theme source file (not activated).
    Import {
        /// The theme source (JSON).
        path: PathBuf,
        /// Replace a user theme with the same id.
        #[arg(long)]
        replace: bool,
    },
    /// Store a theme from its source as `theme.import` does, sending the file's JSON inline
    /// (`theme.save`; not activated).
    Save {
        /// The theme source (JSON).
        path: PathBuf,
        /// Replace a user theme with the same id.
        #[arg(long)]
        replace: bool,
    },
    /// Write a theme's source to a file.
    Export {
        /// Theme id.
        id: String,
        /// The file to write.
        path: PathBuf,
    },
    /// Delete a user theme.
    Delete {
        /// Theme id.
        id: String,
    },
    /// Check a theme source file without storing it.
    Validate {
        /// The theme source (JSON).
        path: PathBuf,
    },
}

/// An absolute path for a file that may not exist yet (the service's working directory is
/// unrelated to ours).
fn absolute_new(p: &Path) -> Result<String, String> {
    if p.is_absolute() {
        return Ok(p.display().to_string());
    }
    std::env::current_dir()
        .map(|d| d.join(p).display().to_string())
        .map_err(|e| format!("{}: {e}", p.display()))
}

/// A theme source file's JSON (`validate`, `save`).
fn read_source(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: not valid JSON: {e}", path.display()))
}

/// `theme.set`'s params.
fn set_params(
    id: Option<String>,
    scope: Option<String>,
    slot: Option<String>,
) -> Result<Map<String, Value>, String> {
    let mut p = Map::new();
    if let Some(id) = id {
        p.insert("id".into(), Value::String(id));
    }
    if let Some(s) = scope {
        p.insert("scope".into(), Value::String(s));
    }
    if let Some(s) = slot {
        p.insert("slot".into(), Value::String(s));
    }
    if p.is_empty() {
        return Err("give a theme id and/or --scope global|this_computer".into());
    }
    Ok(p)
}

/// `theme.save`'s params.
fn save_params(source: Value, replace: bool) -> Value {
    if replace {
        json!({"source": source, "replace": true})
    } else {
        json!({"source": source})
    }
}

fn print_slots(s: &ThemeSlots) {
    match &s.this_computer {
        Some(id) => println!("slots: global {}, this computer {id}", s.global),
        None => println!(
            "slots: global {}, this computer never set (follows global)",
            s.global
        ),
    }
}

fn print_problems(errors: &[Problem]) {
    for p in errors {
        if p.keys.is_empty() {
            println!("  {}", p.message);
        } else {
            println!("  {}  [{}]", p.message, p.keys.join(", "));
        }
    }
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Theme { cmd } = self;
        let c = &ctx.client;
        match cmd {
            ThemeCmd::List => {
                let l: ThemeList = c.call(method::THEME_LIST, &json!({})).await.map_err(err)?;
                if ctx.json {
                    print_json(&l);
                    return Ok(());
                }
                let g: ThemeGet = c.call(method::THEME_GET, &json!({})).await.map_err(err)?;
                for t in l.themes {
                    println!(
                        "{} {:<32} {:<24} {:<5} {}{}{}",
                        if t.id == g.active.id { "*" } else { " " },
                        t.id,
                        t.name,
                        t.scheme,
                        if t.builtin { "built-in" } else { "user" },
                        if t.on_keyboard { "" } else { ", not on the keyboard" },
                        if t.errors.is_empty() { "" } else { ", needs fixing" },
                    );
                }
            }
            ThemeCmd::Get { id, slot } => {
                let mut p = Map::new();
                if let Some(id) = id {
                    p.insert("id".into(), Value::String(id));
                }
                if let Some(slot) = slot {
                    p.insert("slot".into(), Value::String(slot));
                }
                let g: ThemeGet = c.call(method::THEME_GET, &p).await.map_err(err)?;
                if ctx.json {
                    print_json(&g);
                } else {
                    println!(
                        "{} ({}){}",
                        g.id,
                        if g.builtin { "built-in" } else { "user" },
                        if g.errors.is_empty() { "" } else { ": needs fixing" }
                    );
                    print_problems(&g.errors);
                    println!("active: {} (scope {})", g.active.id, scope_name(&g.active.scope));
                    if let Some(s) = &g.slots {
                        print_slots(s);
                    }
                }
            }
            ThemeCmd::Set { id, scope, slot } => {
                let p = set_params(id, scope, slot)?;
                let r: ThemeSetResult = c.call(method::THEME_SET, &p).await.map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    println!("active: {} (scope {})", r.active.id, scope_name(&r.active.scope));
                }
            }
            ThemeCmd::Import { path, replace } => {
                let p = json!({"path": absolute(&path)?, "replace": replace});
                let r: ThemeImportResult = c.call(method::THEME_IMPORT, &p).await.map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    println!("imported {}", r.id);
                }
            }
            ThemeCmd::Save { path, replace } => {
                let p = save_params(read_source(&path)?, replace);
                let r: ThemeSaveResult = c.call(method::THEME_SAVE, &p).await.map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    println!("saved {}", r.id);
                }
            }
            ThemeCmd::Export { id, path } => {
                let p = json!({"id": id, "path": absolute_new(&path)?});
                let r: Value = c.call(method::THEME_EXPORT, &p).await.map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    println!("ok");
                }
            }
            ThemeCmd::Delete { id } => {
                let r: Value = c
                    .call(method::THEME_DELETE, &json!({"id": id}))
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    println!("ok");
                }
            }
            ThemeCmd::Validate { path } => {
                let source = read_source(&path)?;
                let r: ThemeValidateResult = c
                    .call(method::THEME_VALIDATE, &json!({"source": source}))
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else if r.valid {
                    println!("valid");
                } else {
                    println!("not valid:");
                    print_problems(&r.errors);
                    return Err(format!("{}: not a valid theme", path.display()));
                }
            }
        }
        Ok(())
    }
}

fn scope_name(s: &m80_ipc::api::theme::Scope) -> &'static str {
    match s {
        m80_ipc::api::theme::Scope::Global => "global",
        m80_ipc::api::theme::Scope::ThisComputer => "this computer",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Debug, clap::Parser)]
    struct Cli {
        #[command(subcommand)]
        cmd: ThemeCmd,
    }

    #[test]
    fn slot_is_parsed_and_refused_with_scope_or_an_id_to_get() {
        let c = Cli::try_parse_from(["x", "set", "paper", "--slot", "global"]).unwrap();
        assert!(matches!(c.cmd, ThemeCmd::Set { slot: Some(_), scope: None, id: Some(_) }));
        assert!(Cli::try_parse_from(["x", "set", "paper", "--scope", "global", "--slot", "global"]).is_err());
        assert!(Cli::try_parse_from(["x", "set", "--slot", "global"]).is_err(), "--slot needs an id");
        let c = Cli::try_parse_from(["x", "get", "--slot", "this_computer"]).unwrap();
        assert!(matches!(c.cmd, ThemeCmd::Get { id: None, slot: Some(_) }));
        assert!(Cli::try_parse_from(["x", "get", "paper", "--slot", "global"]).is_err());
        let c = Cli::try_parse_from(["x", "save", "/t/tide.json", "--replace"]).unwrap();
        assert!(matches!(c.cmd, ThemeCmd::Save { replace: true, .. }));
    }

    #[test]
    fn params_as_the_methods_take_them() {
        assert_eq!(
            Value::Object(set_params(Some("paper".into()), None, Some("global".into())).unwrap()),
            json!({"id": "paper", "slot": "global"})
        );
        assert_eq!(
            Value::Object(set_params(None, Some("this_computer".into()), None).unwrap()),
            json!({"scope": "this_computer"})
        );
        assert!(set_params(None, None, None).is_err());
        assert_eq!(save_params(json!({"id": "tide"}), false), json!({"source": {"id": "tide"}}));
        assert_eq!(
            save_params(json!({"id": "tide"}), true),
            json!({"source": {"id": "tide"}, "replace": true})
        );
    }

    #[test]
    fn a_source_file_is_read_as_json() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("t.json");
        std::fs::write(&p, "{\"id\": \"tide\"}").unwrap();
        assert_eq!(read_source(&p).unwrap(), json!({"id": "tide"}));
        std::fs::write(&p, "{").unwrap();
        assert!(read_source(&p).unwrap_err().contains("not valid JSON"));
        assert!(read_source(&t.path().join("none.json")).is_err());
    }
}
