//! Launcher settings, saved as JSON next to the game files.

use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::paths::{ensure_parent, Paths};

pub const DEFAULT_MC_VERSION: &str = "26.1.2";
pub const DEFAULT_FABRIC_LOADER: &str = "0.19.5";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Minecraft version to launch.
    pub minecraft_version: String,
    /// Fabric Loader version. Empty = newest stable loader.
    pub fabric_loader: String,
    /// Instance (game directory) name under `instances/`.
    pub instance: String,
    /// Max heap in MB.
    pub memory_mb: u32,
    /// Extra JVM args appended after the tuned defaults.
    pub extra_jvm_args: Vec<String>,
    /// Use this Java instead of downloading Mojang's runtime.
    pub java_path: Option<PathBuf>,
    /// Azure app (client) id used for Microsoft sign-in.
    pub msa_client_id: String,
    /// Modrinth project slugs to install for this version (fabric-api is always added).
    pub modrinth_mods: Vec<String>,
    /// Local mod jars (e.g. your own build of gargclient) copied into the mods folder on launch.
    pub local_mods: Vec<PathBuf>,
    /// Window size; None = game default.
    pub resolution: Option<(u32, u32)>,
    /// Max parallel downloads.
    pub download_threads: usize,
    /// GitHub repo (`owner/name`) whose releases provide launcher + mod updates.
    pub update_repo: String,
    /// Check for and install updates when the launcher starts.
    pub auto_update: bool,
    /// "normal" = Minecraft (Java) + GargClient mod, "rust" = the Garg Rust client.
    pub edition: String,
    /// Server Garg Rust connects to.
    pub server_address: String,
    /// Garg Rust: "server" (join an address) or "singleplayer" (local world).
    pub rust_mode: String,
    /// Garg Rust singleplayer world to open.
    pub selected_world: String,
    /// The player accepted the Minecraft EULA (needed to run a local world).
    pub eula_accepted: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            minecraft_version: DEFAULT_MC_VERSION.into(),
            fabric_loader: DEFAULT_FABRIC_LOADER.into(),
            instance: "default".into(),
            memory_mb: 4096,
            extra_jvm_args: vec![],
            java_path: None,
            msa_client_id: String::new(),
            modrinth_mods: vec!["sodium".into(), "lithium".into()],
            local_mods: vec![],
            resolution: None,
            download_threads: 16,
            update_repo: String::new(),
            auto_update: true,
            edition: "normal".into(),
            server_address: String::new(),
            rust_mode: "server".into(),
            selected_world: String::new(),
            eula_accepted: false,
        }
    }
}

impl Config {
    pub fn is_rust(&self) -> bool {
        self.edition == "rust"
    }

    pub fn load(paths: &Paths) -> Result<Self> {
        let file = paths.config_file();
        if !file.exists() {
            let cfg = Self::default();
            cfg.save(paths)?;
            return Ok(cfg);
        }
        let text = std::fs::read_to_string(&file)
            .with_context(|| format!("reading {}", file.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parsing {}", file.display()))
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        let file = paths.config_file();
        ensure_parent(&file)?;
        std::fs::write(&file, serde_json::to_string_pretty(self)?)
            .with_context(|| format!("writing {}", file.display()))
    }

    /// Client id from the config, or the `GARGCLIENT_MSA_CLIENT_ID` environment variable.
    pub fn client_id(&self) -> Option<String> {
        if !self.msa_client_id.trim().is_empty() {
            return Some(self.msa_client_id.trim().to_string());
        }
        std::env::var("GARGCLIENT_MSA_CLIENT_ID").ok().filter(|s| !s.trim().is_empty())
    }
}
