//! Garg Rust singleplayer worlds: the list shown in the launcher. The worlds themselves are
//! created and played by Horizon (see horizon.rs).

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::paths::Paths;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorldInfo {
    pub name: String,
    pub gamemode: String, // survival | creative | adventure
    pub difficulty: String,
    pub cheats: bool,
    #[serde(default)]
    pub seed: String,
}

pub fn worlds_dir(paths: &Paths) -> PathBuf {
    paths.root.join("worlds")
}

/// Folder-safe version of a world name.
pub fn folder_name(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
        .collect();
    let s = s.trim().to_string();
    if s.is_empty() { "World".into() } else { s }
}

pub fn list_worlds(paths: &Paths) -> Vec<WorldInfo> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(worlds_dir(paths)) {
        for e in rd.flatten() {
            let meta = e.path().join("garg-world.json");
            if let Ok(t) = std::fs::read_to_string(meta) {
                if let Ok(w) = serde_json::from_str::<WorldInfo>(&t) {
                    out.push(w);
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn create_world(paths: &Paths, info: &WorldInfo) -> Result<()> {
    let dir = worlds_dir(paths).join(folder_name(&info.name));
    if dir.join("garg-world.json").exists() {
        bail!("a world called '{}' already exists", info.name);
    }
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("garg-world.json"), serde_json::to_string_pretty(info)?)?;
    Ok(())
}

pub fn delete_world(paths: &Paths, name: &str) -> Result<()> {
    let dir = worlds_dir(paths).join(folder_name(name));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).with_context(|| format!("deleting {}", dir.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn folder_names() {
        assert_eq!(super::folder_name("My World!"), "My World_");
        assert_eq!(super::folder_name("  "), "World");
        assert_eq!(super::folder_name("../evil"), "___evil");
    }
}

