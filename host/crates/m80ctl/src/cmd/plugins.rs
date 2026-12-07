//! `m80ctl plugins list | install DIR [--no-enable] | enable ID | disable ID | uninstall ID`.

use std::path::PathBuf;

use super::{absolute, err, print_json, Ctx};

/// Plugin subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Plugin management.
    Plugins {
        #[command(subcommand)]
        cmd: PluginCmd,
    },
}

/// `plugins` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum PluginCmd {
    /// List plugins on the device.
    List,
    /// Install a plugin package directory.
    Install {
        /// Package directory containing manifest.json.
        dir: PathBuf,
        /// Do not enable after installing.
        #[arg(long)]
        no_enable: bool,
    },
    /// Enable a plugin.
    Enable {
        /// Plugin id.
        id: String,
    },
    /// Disable a plugin.
    Disable {
        /// Plugin id.
        id: String,
    },
    /// Uninstall a plugin.
    Uninstall {
        /// Plugin id.
        id: String,
    },
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Plugins { cmd } = self;
        let c = &ctx.client;
        match cmd {
            PluginCmd::List => {
                let l = c.plugins_list().await.map_err(err)?;
                if ctx.json {
                    print_json(&l);
                } else if l.plugins.is_empty() {
                    println!("no plugins installed");
                } else {
                    for p in l.plugins {
                        println!(
                            "{:<24} {:<10} {} {}{}{}",
                            p.id,
                            p.version,
                            if p.enabled { "enabled " } else { "disabled" },
                            if p.running { "running " } else { "" },
                            if p.has_device { "[device]" } else { "" },
                            if p.has_host { "[host]" } else { "" },
                        );
                        if let Some(d) = &p.description {
                            println!("    {d}");
                        }
                    }
                }
            }
            PluginCmd::Install { dir, no_enable } => {
                let r = c
                    .plugins_install(&absolute(&dir)?, !no_enable)
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r)
                } else {
                    println!(
                        "installed {} {} ({} files, {} bytes){}",
                        r.id,
                        r.version,
                        r.files,
                        r.bytes,
                        if r.enabled { ", enabled" } else { "" }
                    );
                }
            }
            PluginCmd::Enable { id } => {
                c.plugins_enable(&id).await.map_err(err)?;
                println!("ok");
            }
            PluginCmd::Disable { id } => {
                c.plugins_disable(&id).await.map_err(err)?;
                println!("ok");
            }
            PluginCmd::Uninstall { id } => {
                c.plugins_uninstall(&id).await.map_err(err)?;
                println!("ok");
            }
        }
        Ok(())
    }
}
