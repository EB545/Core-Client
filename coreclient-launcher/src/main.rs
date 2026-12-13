// No black console window behind the launcher on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod assets;
mod auth;
mod config;
mod gui;
mod java;
mod launch;
mod importer;
mod mods;
mod optimizer;
mod net;
mod paths;
mod progress;
mod sysinfo;
mod updater;
mod version;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};

use crate::auth::AccountStore;
use crate::config::Config;
use crate::paths::Paths;
use crate::progress::stdout_reporter;

#[derive(Parser)]
#[command(name = "CoreClient", version, about = "CoreClient — a fast Minecraft + Fabric launcher")]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Open the launcher window (default).
    Gui,
    /// Sign in with Microsoft, or add an offline account with --offline NAME.
    Login {
        #[arg(long)]
        offline: Option<String>,
    },
    /// Remove the selected account.
    Logout,
    /// List saved accounts.
    Accounts,
    /// Download/verify everything without starting the game.
    Install,
    /// Install if needed, then start the game.
    Launch,
    /// Print where files and settings are kept.
    Where,
    /// Check GitHub for a newer CoreClient and install it.
    Update,
}

/// When started from a terminal with arguments, print to that terminal (Windows GUI apps
/// have no console of their own).
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    if std::env::args().len() > 1 {
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn main() -> Result<()> {
    #[cfg(windows)]
    attach_console();
    let cli = Cli::parse();
    let paths = Paths::discover()?;
    let cfg = Config::load(&paths)?;
    let report = stdout_reporter();

    match cli.cmd.unwrap_or(Cmd::Gui) {
        Cmd::Gui => gui::run(paths, cfg),
        Cmd::Update => {
            if cfg.update_repo.trim().is_empty() {
                bail!("set update_repo in the config (e.g. yourname/CoreClient)");
            }
            let http = net::client()?;
            let rel = updater::latest(&http, &cfg.update_repo)?;
            if !updater::is_newer(&rel.version, updater::CURRENT) {
                println!("CoreClient {} is up to date.", updater::CURRENT);
                return Ok(());
            }
            println!("Updating {} -> {}...", updater::CURRENT, rel.version);
            updater::install_launcher(&http, &rel)?;
            println!("Updated. Start CoreClient again.");
            Ok(())
        }
        Cmd::Where => {
            println!("data:   {}", paths.root.display());
            println!("config: {}", paths.config_file().display());
            println!("game:   {}", paths.instance(&cfg.instance).display());
            Ok(())
        }
        Cmd::Login { offline } => {
            let mut store = AccountStore::load(&paths)?;
            let acc = match offline {
                Some(name) => auth::offline(&name)?,
                None => {
                    let id = cfg.client_id().context(
                        "no Microsoft client id: set msa_client_id in the config (see README)",
                    )?;
                    auth::login_microsoft(&net::client()?, &id, &report)?
                }
            };
            println!("Signed in as {}", acc.name);
            store.upsert(acc);
            store.save(&paths)
        }
        Cmd::Logout => {
            let mut store = AccountStore::load(&paths)?;
            let Some(id) = store.selected.clone() else { bail!("no account selected") };
            store.remove(&id);
            store.save(&paths)
        }
        Cmd::Accounts => {
            let store = AccountStore::load(&paths)?;
            for a in &store.accounts {
                let mark = if store.selected.as_deref() == Some(a.uuid.as_str()) { "*" } else { " " };
                let kind = if a.offline { "offline" } else { "microsoft" };
                println!("{mark} {} ({kind}) {}", a.name, a.uuid);
            }
            Ok(())
        }
        Cmd::Install => {
            launch::prepare(&paths, &cfg, &report)?;
            println!("Ready.");
            Ok(())
        }
        Cmd::Launch => {
            let mut store = AccountStore::load(&paths)?;
            let acc = store
                .selected()
                .cloned()
                .context("no account: run `CoreClient login` (or `CoreClient login --offline NAME`) first")?;
            let acc = auth::ensure_fresh(&net::client()?, cfg.client_id().as_deref(), &acc)?;
            store.upsert(acc.clone());
            store.save(&paths)?;
            let prepared = launch::prepare(&paths, &cfg, &report)?;
            let stop = std::sync::atomic::AtomicBool::new(false);
            let code = launch::run(&prepared, &cfg, &paths, &acc, &report, &stop)?;
            std::process::exit(code);
        }
    }
}
