//! Where the launcher keeps everything on disk.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    /// Uses `CORECLIENT_HOME` (or the old `GARGCLIENT_HOME`) if set, otherwise the OS data
    /// directory (e.g. `%APPDATA%\coreclient\CoreClient\data` on Windows).
    pub fn discover() -> Result<Self> {
        for var in ["CORECLIENT_HOME", "GARGCLIENT_HOME"] {
            if let Ok(home) = std::env::var(var) {
                return Self::at(PathBuf::from(home));
            }
        }
        let dirs = directories::ProjectDirs::from("dev", "coreclient", "CoreClient")
            .context("could not find a data directory for this OS")?;
        let root = dirs.data_dir().to_path_buf();
        // The client used to be called GargClient: move its data (accounts, settings, worlds,
        // game files) over once so nothing has to be set up or downloaded again.
        if !root.exists() {
            if let Some(old) = directories::ProjectDirs::from("dev", "gargclient", "GargClient") {
                let old = old.data_dir();
                if old.is_dir() {
                    if let Some(parent) = root.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if std::fs::rename(old, &root).is_err() {
                        // Couldn't move it (e.g. a file is open): keep using the old folder.
                        return Self::at(old.to_path_buf());
                    }
                }
            }
        }
        Self::at(root)
    }

    pub fn at(root: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&root)
            .with_context(|| format!("creating {}", root.display()))?;
        Ok(Self { root })
    }

    pub fn config_file(&self) -> PathBuf {
        self.root.join("config.json")
    }
    pub fn accounts_file(&self) -> PathBuf {
        self.root.join("accounts.json")
    }
    pub fn versions(&self) -> PathBuf {
        self.root.join("versions")
    }
    pub fn version_dir(&self, id: &str) -> PathBuf {
        self.versions().join(id)
    }
    pub fn libraries(&self) -> PathBuf {
        self.root.join("libraries")
    }
    pub fn assets(&self) -> PathBuf {
        self.root.join("assets")
    }
    pub fn runtimes(&self) -> PathBuf {
        self.root.join("runtime")
    }
    pub fn instance(&self, name: &str) -> PathBuf {
        self.root.join("instances").join(name)
    }
    pub fn mods_dir(&self, instance: &str) -> PathBuf {
        self.instance(instance).join("mods")
    }
    pub fn natives_dir(&self, version_id: &str) -> PathBuf {
        self.version_dir(version_id).join("natives")
    }
}

pub fn ensure_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    Ok(())
}
