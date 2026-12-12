//! Downloads Mojang's own Java runtime, so players don't have to install Java 25 themselves.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;

use crate::net::{self, Download};
use crate::paths::Paths;
use crate::progress::{Event, Reporter};
use crate::version::JavaVersion;

pub const RUNTIME_INDEX: &str = "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";

#[derive(Deserialize)]
struct RuntimeEntry {
    manifest: ManifestRef,
}

#[derive(Deserialize)]
struct ManifestRef {
    url: String,
}

#[derive(Deserialize)]
struct RuntimeManifest {
    files: HashMap<String, RuntimeFile>,
}

#[derive(Deserialize)]
struct RuntimeFile {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    executable: bool,
    #[serde(default)]
    downloads: Option<RuntimeDownloads>,
    #[serde(default)]
    target: Option<String>,
}

#[derive(Deserialize)]
struct RuntimeDownloads {
    raw: RawDownload,
}

#[derive(Deserialize)]
struct RawDownload {
    url: String,
    sha1: String,
    size: u64,
}

pub fn platform_key() -> Result<&'static str> {
    Ok(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows-x64",
        ("windows", "x86") => "windows-x86",
        ("windows", "aarch64") => "windows-arm64",
        ("macos", "aarch64") => "mac-os-arm64",
        ("macos", _) => "mac-os",
        ("linux", "x86") => "linux-i386",
        ("linux", "x86_64") => "linux",
        (os, arch) => bail!(
            "Mojang has no Java runtime for {os}/{arch}; set java_path in the config to your own Java 25"
        ),
    })
}

fn java_binary(home: &Path) -> PathBuf {
    if cfg!(target_os = "windows") {
        // javaw.exe has no console window.
        home.join("bin").join("javaw.exe")
    } else if cfg!(target_os = "macos") {
        home.join("jre.bundle/Contents/Home/bin/java")
    } else {
        home.join("bin").join("java")
    }
}

/// Make sure the runtime for `want` is installed and return the java executable.
pub fn ensure_runtime(
    http: &reqwest::blocking::Client,
    paths: &Paths,
    want: &JavaVersion,
    threads: usize,
    report: &Reporter,
) -> Result<PathBuf> {
    let platform = platform_key()?;
    let home = paths.runtimes().join(&want.component).join(platform);
    let java = java_binary(&home);
    let marker = home.join(".gargclient-complete");
    if java.exists() && marker.exists() {
        return Ok(java);
    }

    report(Event::Stage(format!("Downloading Java {} runtime", want.major_version)));
    let all: HashMap<String, HashMap<String, Vec<RuntimeEntry>>> =
        net::get_json(http, RUNTIME_INDEX).context("fetching Java runtime list")?;
    let entry = all
        .get(platform)
        .and_then(|p| p.get(&want.component))
        .and_then(|v| v.first())
        .ok_or_else(|| {
            anyhow!(
                "Mojang has no '{}' runtime for {platform}; set java_path to a Java {} install",
                want.component,
                want.major_version
            )
        })?;
    let manifest: RuntimeManifest = net::get_json(http, &entry.manifest.url)?;

    let mut downloads = vec![];
    let mut links = vec![];
    for (rel, f) in &manifest.files {
        let path = home.join(rel);
        match f.kind.as_str() {
            "directory" => std::fs::create_dir_all(&path)?,
            "file" => {
                let raw = &f.downloads.as_ref().context("runtime file without download")?.raw;
                downloads.push(Download {
                    url: raw.url.clone(),
                    path,
                    sha1: Some(raw.sha1.clone()),
                    size: Some(raw.size),
                    executable: f.executable,
                });
            }
            "link" => {
                if let Some(t) = &f.target {
                    links.push((path, t.clone()));
                }
            }
            _ => {}
        }
    }
    net::download_all(http, downloads, threads, report)?;

    #[cfg(unix)]
    for (path, target) in links {
        let _ = std::fs::remove_file(&path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::os::unix::fs::symlink(&target, &path)
            .with_context(|| format!("linking {}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = links;

    if !java.exists() {
        bail!("runtime installed but {} is missing", java.display());
    }
    std::fs::write(marker, b"ok")?;
    Ok(java)
}
