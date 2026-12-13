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
    /// Mods kept in a version's list but switched off, by Minecraft version.
    pub disabled_mods: std::collections::BTreeMap<String, Vec<String>>,
    /// Modrinth version ids the player picked instead of "newest", by Minecraft version then slug.
    pub pinned_mods: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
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
            disabled_mods: Default::default(),
            pinned_mods: Default::default(),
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

    fn mc_key(&self) -> String {
        let mc = self.minecraft_version.trim();
        if mc.is_empty() { DEFAULT_MC_VERSION.into() } else { mc.into() }
    }

    pub fn mod_enabled(&self, slug: &str) -> bool {
        !self.disabled_mods.get(&self.mc_key()).is_some_and(|l| l.iter().any(|s| s == slug))
    }

    pub fn set_mod_enabled(&mut self, slug: &str, on: bool) {
        let key = self.mc_key();
        let list = self.disabled_mods.entry(key.clone()).or_default();
        list.retain(|s| s != slug);
        if !on {
            list.push(slug.to_string());
        }
        if list.is_empty() {
            self.disabled_mods.remove(&key);
        }
    }

    /// The chosen version's mods that are switched on.
    pub fn enabled_mods_for_version(&self) -> Vec<String> {
        self.mods_for_version().into_iter().filter(|m| self.mod_enabled(m)).collect()
    }

    /// Take a mod out of this version's list entirely (also forgets its switch and pinned build).
    pub fn remove_mod(&mut self, slug: &str) {
        self.mods_for_version_mut().retain(|m| m != slug);
        self.set_mod_enabled(slug, true);
        self.set_pin(slug, None);
    }

    pub fn pins_for_version(&self) -> std::collections::BTreeMap<String, String> {
        self.pinned_mods.get(&self.mc_key()).cloned().unwrap_or_default()
    }

    pub fn set_pin(&mut self, slug: &str, version_id: Option<String>) {
        let key = self.mc_key();
        let pins = self.pinned_mods.entry(key.clone()).or_default();
        match version_id {
            Some(id) => {
                pins.insert(slug.to_string(), id);
            }
            None => {
                pins.remove(slug);
            }
        }
        if pins.is_empty() {
            self.pinned_mods.remove(&key);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_mods_off_and_pinning_is_per_version() {
        let mut c = Config::default();
        c.set_mod_enabled("sodium", false);
        c.set_pin("lithium", Some("abc".into()));
        assert_eq!(c.enabled_mods_for_version(), vec!["lithium".to_string()]);
        assert_eq!(c.pins_for_version().get("lithium").map(|s| s.as_str()), Some("abc"));

        c.minecraft_version = "1.21.4".into();
        assert!(c.mod_enabled("sodium"));
        assert!(c.pins_for_version().is_empty());

        c.minecraft_version = DEFAULT_MC_VERSION.into();
        c.remove_mod("sodium");
        c.remove_mod("lithium");
        assert!(c.disabled_mods.is_empty() && c.pinned_mods.is_empty());
        assert!(c.mods_for_version().is_empty());
    }
}
