//! Import game settings from other launchers and clients: options (keybinds, video, sensitivity),
//! the server list, resource packs and shader packs.
//!
//! Client-specific HUD layouts (Lunar, Feather, Badlion mods) are stored in their own private formats
//! and are not imported.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

/// A game folder found on this computer that has settings worth importing.
#[derive(Clone, Debug)]
pub struct Source {
    pub label: String,
    pub dir: PathBuf,
    pub has_options: bool,
    pub has_servers: bool,
    pub resource_packs: usize,
    pub shader_packs: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct What {
    pub options: bool,
    pub servers: bool,
    pub resource_packs: bool,
    pub shader_packs: bool,
}

fn count_entries(dir: &Path) -> usize {
    std::fs::read_dir(dir).map(|r| r.filter_map(|e| e.ok()).count()).unwrap_or(0)
}

/// Look at one folder; returns None if it has neither options nor a server list.
pub fn inspect(label: &str, dir: &Path) -> Option<Source> {
    let has_options = dir.join("options.txt").is_file();
    let has_servers = dir.join("servers.dat").is_file();
    if !has_options && !has_servers {
        return None;
    }
    Some(Source {
        label: label.to_string(),
        dir: dir.to_path_buf(),
        has_options,
        has_servers,
        resource_packs: count_entries(&dir.join("resourcepacks")),
        shader_packs: count_entries(&dir.join("shaderpacks")),
    })
}

/// Game folders inside `root` up to `depth` levels down (e.g. launcher instance folders).
fn game_dirs_under(root: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if !root.is_dir() {
        return;
    }
    if root.join("options.txt").is_file() || root.join("servers.dat").is_file() {
        out.push(root.to_path_buf());
        return;
    }
    if depth == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(root) else { return };
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.is_dir() {
            game_dirs_under(&p, depth - 1, out);
        }
    }
}

/// Instance name for a game folder inside a launcher's instances folder.
fn instance_name(dir: &Path, root: &Path) -> String {
    let rel = dir.strip_prefix(root).unwrap_or(dir);
    let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned());
    first.unwrap_or_default()
}

/// Every game folder from known launchers on this computer. `skip` is CoreClient's own data folder.
pub fn find_sources(skip: &Path) -> Vec<Source> {
    let Some(base) = directories::BaseDirs::new() else { return vec![] };
    let home = base.home_dir().to_path_buf();
    let roaming = base.data_dir().to_path_buf(); // %APPDATA% on Windows

    // (launcher name, folder, how deep instances can be)
    let mut places: Vec<(&str, PathBuf, usize)> = vec![
        ("Minecraft Launcher", roaming.join(".minecraft"), 0),
        ("Minecraft Launcher", home.join(".minecraft"), 0),
        ("Minecraft Launcher", home.join("Library/Application Support/minecraft"), 0),
        ("Lunar Client", home.join(".lunarclient"), 4),
        ("Feather", roaming.join(".feather"), 4),
        ("Badlion", roaming.join("Badlion Client"), 3),
        ("Prism Launcher", roaming.join("PrismLauncher").join("instances"), 2),
        ("Prism Launcher", home.join(".local/share/PrismLauncher/instances"), 2),
        ("MultiMC", home.join("MultiMC").join("instances"), 2),
        ("CurseForge", home.join("curseforge").join("minecraft").join("Instances"), 1),
        ("Modrinth App", roaming.join("ModrinthApp").join("profiles"), 1),
        ("Modrinth App", roaming.join("com.modrinth.theseus").join("profiles"), 1),
        ("ATLauncher", roaming.join("ATLauncher").join("instances"), 1),
    ];
    places.dedup_by(|a, b| a.1 == b.1);

    let mut out: Vec<Source> = vec![];
    for (name, root, depth) in places {
        let mut dirs = vec![];
        game_dirs_under(&root, depth, &mut dirs);
        for dir in dirs {
            if dir.starts_with(skip) || out.iter().any(|s| s.dir == dir) {
                continue;
            }
            let inst = instance_name(&dir, &root);
            let label = if depth > 0 && !inst.is_empty() && inst != ".minecraft" && inst != "minecraft" {
                format!("{name} · {inst}")
            } else {
                name.to_string()
            };
            if let Some(s) = inspect(&label, &dir) {
                out.push(s);
            }
        }
    }
    out
}

fn copy_dir_new_only(from: &Path, to: &Path) -> Result<usize> {
    let mut n = 0;
    if !from.is_dir() {
        return Ok(0);
    }
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.filter_map(|e| e.ok()) {
        let src = e.path();
        let dst = to.join(e.file_name());
        if dst.exists() {
            continue; // never overwrite packs that are already there
        }
        if src.is_dir() {
            copy_dir_new_only(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst).with_context(|| format!("copying {}", src.display()))?;
        }
        n += 1;
    }
    Ok(n)
}

/// Copy the chosen things from `from` into the game folder `to`. Existing options.txt and
/// servers.dat are backed up first. Returns a short summary.
pub fn import(from: &Path, to: &Path, what: What) -> Result<String> {
    if from == to {
        bail!("that is this version's own folder");
    }
    std::fs::create_dir_all(to)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut done = vec![];
    for (wanted, file, label) in [(what.options, "options.txt", "settings"), (what.servers, "servers.dat", "server list")] {
        let src = from.join(file);
        if !wanted || !src.is_file() {
            continue;
        }
        let dst = to.join(file);
        if dst.exists() {
            std::fs::copy(&dst, to.join(format!("{file}.before-import-{stamp}")))?;
        }
        std::fs::copy(&src, &dst).with_context(|| format!("copying {file}"))?;
        done.push(label.to_string());
    }
    if what.resource_packs {
        let n = copy_dir_new_only(&from.join("resourcepacks"), &to.join("resourcepacks"))?;
        if n > 0 {
            done.push(format!("{n} resource pack{}", if n == 1 { "" } else { "s" }));
        }
    }
    if what.shader_packs {
        let n = copy_dir_new_only(&from.join("shaderpacks"), &to.join("shaderpacks"))?;
        if n > 0 {
            done.push(format!("{n} shader pack{}", if n == 1 { "" } else { "s" }));
        }
    }
    if done.is_empty() {
        bail!("nothing to import there");
    }
    Ok(format!("Imported {}", done.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_and_backs_up() {
        let root = std::env::temp_dir().join(format!("cc-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let from = root.join("lunar");
        let to = root.join("core");
        std::fs::create_dir_all(from.join("resourcepacks")).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(from.join("options.txt"), "fov:0.8\n").unwrap();
        std::fs::write(from.join("servers.dat"), b"srv").unwrap();
        std::fs::write(from.join("resourcepacks/pvp.zip"), b"zip").unwrap();
        std::fs::write(to.join("options.txt"), "fov:0.5\n").unwrap();

        let src = inspect("Test", &from).unwrap();
        assert!(src.has_options && src.has_servers);
        assert_eq!(src.resource_packs, 1);

        let what = What { options: true, servers: true, resource_packs: true, shader_packs: true };
        let msg = import(&from, &to, what).unwrap();
        assert_eq!(msg, "Imported settings, server list, 1 resource pack");
        assert_eq!(std::fs::read_to_string(to.join("options.txt")).unwrap(), "fov:0.8\n");
        assert!(std::fs::read_dir(&to).unwrap().filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().starts_with("options.txt.before-import-")));
        assert!(to.join("resourcepacks/pvp.zip").is_file());

        // finding instances one level down
        let mut dirs = vec![];
        game_dirs_under(&root, 1, &mut dirs);
        assert!(dirs.contains(&from) && dirs.contains(&to));
        let _ = std::fs::remove_dir_all(&root);
    }
}
