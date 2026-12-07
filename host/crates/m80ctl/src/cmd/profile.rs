//! `m80ctl profile get | rename <name> | export <path> | import <path> | forget <host_id hex> |
//! watch` (`host/docs/ipc/profile.md`): one-to-one onto the `profile.*` methods (`import` always
//! sends `"replace": true`).

use std::path::{Path, PathBuf};

use m80_ipc::api::profile::{method, ExportResult, ImportResult, Profile, RenameResult};
use m80_ipc::api::Topic;
use serde_json::{json, Value};

use super::{absolute, err, print_json, Ctx};

/// The `profile` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// This computer's profile: name, sync state, the profiles on the keyboard.
    Profile {
        #[command(subcommand)]
        cmd: ProfileCmd,
    },
}

/// `m80ctl profile` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum ProfileCmd {
    /// Show this computer's profile, its sync state and the profiles on the keyboard.
    Get,
    /// Set this computer's profile name (1-48 bytes, surrounding whitespace trimmed).
    Rename {
        /// The new name.
        name: String,
    },
    /// Write this computer's profile to an archive file (.m80profile).
    Export {
        /// Where to write it.
        path: PathBuf,
    },
    /// Replace this computer's per-computer configuration with an archive's.
    Import {
        /// The archive.
        path: PathBuf,
    },
    /// Delete another computer's profile from the keyboard.
    Forget {
        /// That computer's host id (32 hex digits, as `profile get` lists it).
        host_id: String,
    },
    /// Print `profile` notifications until interrupted.
    Watch,
}

/// An absolute path for a file that may not exist yet (the service's working directory is
/// unrelated to ours).
fn absolute_new(p: &Path) -> Result<String, String> {
    std::path::absolute(p)
        .map(|p| p.display().to_string())
        .map_err(|e| format!("{}: {e}", p.display()))
}

/// "4f3a 9c21 ..." (groups of four, as the desktop shows a profile id).
fn grouped(hex: &str) -> String {
    hex.as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

fn print_profile(p: &Profile) {
    println!("name      {}", p.name);
    println!("profile   {}", grouped(&p.host_id));
    let state = match (p.syncing, p.synced) {
        (true, _) => "syncing",
        (false, true) => "synced",
        (false, false) => "not synced",
    };
    println!("rev       {} ({state})", p.rev);
    if let Some(t) = p.last_sync_ms {
        println!("synced at {t} (ms)");
    }
    if let Some(e) = &p.error {
        println!("error     {}: {}", e.code, e.message);
    }
    for s in &p.sections {
        let size = s.bytes.map_or("none".to_string(), |b| format!("{b} bytes"));
        match &s.error {
            Some(e) => println!("section   {:<10} {size} (error: {e})", s.name),
            None => println!("section   {:<10} {size}", s.name),
        }
    }
    match &p.active_on_device {
        Some(a) => println!(
            "keyboard  active: {} ({})",
            a.host_id.as_deref().map_or("neutral".to_string(), grouped),
            a.source
        ),
        None => println!("keyboard  not linked"),
    }
    for d in &p.device_profiles {
        let own = if d.host_id == p.host_id { " (this computer)" } else { "" };
        println!(
            "  {}  {:<20} {} bytes, last used {}{own}",
            d.host_id, d.name, d.bytes, d.last_used
        );
    }
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Profile { cmd } = self;
        let c = &ctx.client;
        match cmd {
            ProfileCmd::Get => {
                let p: Profile = c.call(method::PROFILE_GET, &json!({})).await.map_err(err)?;
                if ctx.json {
                    print_json(&p)
                } else {
                    print_profile(&p)
                }
            }
            ProfileCmd::Rename { name } => {
                let r: RenameResult = c
                    .call(method::PROFILE_RENAME, &json!({ "name": name }))
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r)
                } else {
                    println!("{}", r.name);
                }
            }
            ProfileCmd::Export { path } => {
                let r: ExportResult = c
                    .call(method::PROFILE_EXPORT, &json!({ "path": absolute_new(&path)? }))
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r)
                } else {
                    println!("{} ({} bytes)", r.path, r.bytes);
                }
            }
            ProfileCmd::Import { path } => {
                let params = json!({ "path": absolute(&path)?, "replace": true });
                let r: ImportResult = c
                    .call(method::PROFILE_IMPORT, &params)
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r)
                } else if r.parts.is_empty() {
                    println!("imported (no parts: every section reset to its defaults)");
                } else {
                    println!("imported: {}", r.parts.join(", "));
                }
            }
            ProfileCmd::Forget { host_id } => {
                let _: Value = c
                    .call(
                        method::PROFILE_FORGET_ON_DEVICE,
                        &json!({ "host_id": host_id.replace(' ', "") }),
                    )
                    .await
                    .map_err(err)?;
                println!("ok");
            }
            ProfileCmd::Watch => {
                let topic = Topic::named("profile").ok_or("topic `profile` is not registered")?;
                let mut notes = ctx
                    .client
                    .take_notifications()
                    .ok_or("notifications unavailable")?;
                ctx.client.subscribe(&[topic]).await.map_err(err)?;
                loop {
                    tokio::select! {
                        _ = tokio::signal::ctrl_c() => break,
                        n = notes.recv() => match n {
                            Some(n) if n.method == "profile" => println!("{}", n.params),
                            Some(_) => {}
                            None => return Err("connection closed by m80d".into()),
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_ids_are_grouped_by_four() {
        assert_eq!(
            grouped("000102030405060708090a0b0c0d0e0f"),
            "0001 0203 0405 0607 0809 0a0b 0c0d 0e0f"
        );
        assert_eq!(grouped(""), "");
        assert!(absolute_new(Path::new("x.m80profile"))
            .unwrap()
            .ends_with("x.m80profile"));
    }
}
