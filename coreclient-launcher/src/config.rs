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
    /// Local mod jars (e.g. your own build of the CoreClient mod) copied into the mods folder on launch.
    pub local_mods: Vec<PathBuf>,
    /// Window size; None = game default.
    pub resolution: Option<(u32, u32)>,
    /// Max parallel downloads.
    pub download_threads: usize,
    /// GitHub repo (`owner/name`) whose releases provide launcher + mod updates.
    pub update_repo: String,
    /// Check for and install updates when the launcher starts.
    pub auto_update: bool,
    /// Launch plain Minecraft without Fabric or mods. Versions Fabric doesn't support (before 1.14)
    /// always launch this way.
    pub vanilla: bool,
    /// Modrinth mods for versions other than the main one (`modrinth_mods` is the main one's list).
    pub version_mods: std::collections::BTreeMap<String, Vec<String>>,
    /// Game optimizer: "off", "balanced" or "max".
    pub optimizer: String,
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
            vanilla: false,
            version_mods: Default::default(),
            optimizer: "off".into(),
        }
    }
}

fn default_mods() -> Vec<String> {
    vec!["sodium".into(), "lithium".into()]
}

impl Config {
    /// Game folder for the chosen version. The main version keeps the plain instance name so
    /// existing worlds and settings stay put; every other version gets its own folder so their
    /// mods never mix.
    pub fn instance_for_version(&self) -> String {
        let mc = self.minecraft_version.trim();
        if mc == DEFAULT_MC_VERSION || mc.is_empty() {
            self.instance.clone()
        } else {
            format!("{}-{}", self.instance, mc)
        }
    }

    /// Modrinth mods for the chosen version. New versions start with Sodium and Lithium.
    pub fn mods_for_version(&self) -> Vec<String> {
        let mc = self.minecraft_version.trim();
        if mc == DEFAULT_MC_VERSION || mc.is_empty() {
            return self.modrinth_mods.clone();
        }
        self.version_mods.get(mc).cloned().unwrap_or_else(default_mods)
    }

    pub fn mods_for_version_mut(&mut self) -> &mut Vec<String> {
        let mc = self.minecraft_version.trim().to_string();
        if mc == DEFAULT_MC_VERSION || mc.is_empty() {
            return &mut self.modrinth_mods;
        }
        self.version_mods.entry(mc).or_insert_with(default_mods)
    }

    /// The CoreClient HUD mod is only built for 26.1.x.
    pub fn has_coreclient_mod(&self) -> bool {
        self.minecraft_version.trim().starts_with("26.1")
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

    /// Client id from the config, or the `CORECLIENT_MSA_CLIENT_ID` environment variable.
    pub fn client_id(&self) -> Option<String> {
        if !self.msa_client_id.trim().is_empty() {
            return Some(self.msa_client_id.trim().to_string());
        }
        std::env::var("CORECLIENT_MSA_CLIENT_ID").ok().filter(|s| !s.trim().is_empty())
    }
}
