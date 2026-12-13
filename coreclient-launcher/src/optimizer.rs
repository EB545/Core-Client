//! One-click game optimizer: performance mods, faster video settings, JVM tuning and process priority.
//!
//! Video settings are only changed when the player presses "Apply" (never silently on launch), and the
//! previous options.txt is backed up first so "Restore" can put it back.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Performance mods added on top of the player's own list while the optimizer is on.
/// Versions without a build of one of these simply skip it.
pub const PERF_MODS: &[(&str, &str, &str)] = &[
    ("sodium", "Sodium", "Rewrites rendering; the biggest FPS gain"),
    ("lithium", "Lithium", "Faster game logic and physics"),
    ("ferrite-core", "FerriteCore", "Uses much less memory"),
    ("entityculling", "Entity Culling", "Skips drawing mobs and chests you can't see"),
    ("immediatelyfast", "ImmediatelyFast", "Faster HUD, text and item rendering"),
    ("modernfix", "ModernFix", "Faster startup and lower memory use"),
    ("dynamic-fps", "Dynamic FPS", "Lowers FPS while the game is in the background"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    Off,
    Balanced,
    MaxFps,
}

impl Preset {
    pub fn from_config(s: &str) -> Self {
        match s {
            "balanced" => Self::Balanced,
            "max" => Self::MaxFps,
            _ => Self::Off,
        }
    }

    pub fn as_config(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Balanced => "balanced",
            Self::MaxFps => "max",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Balanced => "Balanced",
            Self::MaxFps => "Max FPS",
        }
    }
}

/// options.txt values for a preset. Keys the game version doesn't know are ignored by the game.
pub fn video_settings(preset: Preset) -> Vec<(&'static str, &'static str)> {
    match preset {
        Preset::Off => vec![],
        Preset::Balanced => vec![
            ("renderDistance", "12"),
            ("simulationDistance", "8"),
            ("particles", "1"),
            ("entityShadows", "false"),
            ("biomeBlendRadius", "1"),
            ("maxFps", "260"),
            ("enableVsync", "false"),
            ("renderClouds", "\"fast\""),
        ],
        Preset::MaxFps => vec![
            ("renderDistance", "8"),
            ("simulationDistance", "6"),
            ("graphicsMode", "0"),
            ("fancyGraphics", "false"),
            ("particles", "2"),
            ("entityShadows", "false"),
            ("biomeBlendRadius", "0"),
            ("maxFps", "260"),
            ("enableVsync", "false"),
            ("renderClouds", "\"false\""),
            ("ao", "false"),
            ("mipmapLevels", "0"),
            ("entityDistanceScaling", "0.75"),
        ],
    }
}

/// Extra JVM flags while the optimizer is on (safe on Java 8 through 25).
pub fn jvm_flags(preset: Preset) -> Vec<String> {
    if preset == Preset::Off {
        return vec![];
    }
    vec![
        "-XX:+ParallelRefProcEnabled".into(),
        "-XX:+UseStringDeduplication".into(),
        "-XX:+PerfDisableSharedMem".into(),
    ]
}

fn backup_path(game_dir: &Path) -> PathBuf {
    game_dir.join("options.txt.coreclient-backup")
}

/// Write the preset's settings into the instance's options.txt, keeping every other line.
/// The first apply backs up the original file. Returns how many settings were written.
pub fn apply(game_dir: &Path, preset: Preset) -> Result<usize> {
    let file = game_dir.join("options.txt");
    std::fs::create_dir_all(game_dir)?;
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    let backup = backup_path(game_dir);
    if !old.is_empty() && !backup.exists() {
        std::fs::write(&backup, &old).context("backing up options.txt")?;
    }
    let settings = video_settings(preset);
    let new = set_options(&old, &settings);
    std::fs::write(&file, new).context("writing options.txt")?;
    Ok(settings.len())
}

/// Put back the options.txt from before the first apply. Returns false if there is no backup.
pub fn restore(game_dir: &Path) -> Result<bool> {
    let backup = backup_path(game_dir);
    if !backup.exists() {
        return Ok(false);
    }
    std::fs::copy(&backup, game_dir.join("options.txt")).context("restoring options.txt")?;
    std::fs::remove_file(&backup)?;
    Ok(true)
}

pub fn has_backup(game_dir: &Path) -> bool {
    backup_path(game_dir).exists()
}

/// Replace `key:value` lines (adding missing ones at the end), leaving everything else as it was.
pub fn set_options(text: &str, settings: &[(&str, &str)]) -> String {
    let mut done = vec![false; settings.len()];
    let mut out: Vec<String> = text
        .lines()
        .map(|line| {
            let key = line.split(':').next().unwrap_or("");
            match settings.iter().position(|(k, _)| *k == key) {
                Some(i) => {
                    done[i] = true;
                    format!("{}:{}", settings[i].0, settings[i].1)
                }
                None => line.to_string(),
            }
        })
        .collect();
    for (i, (k, v)) in settings.iter().enumerate() {
        if !done[i] {
            out.push(format!("{k}:{v}"));
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_replaced_and_added() {
        let text = "version:4325\nrenderDistance:32\nfov:0.5\nkey_key.jump:key.keyboard.space\n";
        let out = set_options(text, &[("renderDistance", "8"), ("maxFps", "260")]);
        assert_eq!(out, "version:4325\nrenderDistance:8\nfov:0.5\nkey_key.jump:key.keyboard.space\nmaxFps:260\n");
    }

    #[test]
    fn apply_backs_up_once_and_restores() {
        let dir = std::env::temp_dir().join(format!("cc-opt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("options.txt"), "renderDistance:32\nfov:0.5\n").unwrap();
        apply(&dir, Preset::MaxFps).unwrap();
        apply(&dir, Preset::Balanced).unwrap(); // second apply keeps the first backup
        let now = std::fs::read_to_string(dir.join("options.txt")).unwrap();
        assert!(now.contains("renderDistance:12") && now.contains("fov:0.5"));
        assert!(restore(&dir).unwrap());
        assert_eq!(std::fs::read_to_string(dir.join("options.txt")).unwrap(), "renderDistance:32\nfov:0.5\n");
        assert!(!has_backup(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
