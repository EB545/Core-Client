//! Garg Rust is powered by Horizon (https://github.com/horizon-rust/horizon), an independent,
//! open-source rewrite of Minecraft: Java Edition in Rust (LGPL-3.0, not affiliated with Mojang
//! or with GargClient). GargClient downloads Horizon's official portable launcher from its GitHub
//! releases and drives it through its command line: install the game, prepare its files from
//! Mojang, sign in, and play. Nothing of Horizon is bundled with GargClient.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;

use crate::net;
use crate::paths::Paths;
use crate::progress::{Event, Reporter};

const RELEASES: &str = "https://api.github.com/repos/horizon-rust/horizon/releases?per_page=60";

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// Name of the portable launcher archive for this computer.
fn asset_name() -> Result<&'static str> {
    Ok(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "horizon-launcher-windows-x64.zip",
        ("windows", "aarch64") => "horizon-launcher-windows-arm64.zip",
        ("macos", "aarch64") => "horizon-launcher-macos-arm64.zip",
        ("macos", _) => "horizon-launcher-macos-x64.zip",
        ("linux", "x86_64") => "horizon-launcher-linux-x86_64.tar.gz",
        (os, arch) => bail!("Horizon has no build for {os}/{arch}"),
    })
}

fn exe_name() -> &'static str {
    if cfg!(windows) { "horizon-launcher.exe" } else { "horizon-launcher" }
}

fn root(paths: &Paths) -> PathBuf {
    paths.root.join("horizon")
}

fn find_exe(dir: &Path) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut subdirs = vec![];
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            subdirs.push(p);
        } else if p.file_name().and_then(|n| n.to_str()) == Some(exe_name()) {
            return Some(p);
        }
    }
    subdirs.into_iter().find_map(|d| find_exe(&d))
}

fn extract(archive: &Path, into: &Path) -> Result<()> {
    std::fs::create_dir_all(into)?;
    let name = archive.to_string_lossy();
    if name.ends_with(".zip") {
        let f = std::fs::File::open(archive)?;
        let mut zip = zip::ZipArchive::new(f)?;
        zip.extract(into)?;
    } else {
        let f = std::fs::File::open(archive)?;
        tar::Archive::new(flate2::read::GzDecoder::new(f)).unpack(into)?;
    }
    Ok(())
}

/// Make sure Horizon's portable launcher is installed; returns its executable.
/// Picks the newest `launcher@…` release that has a build for this computer.
pub fn ensure_launcher(paths: &Paths, report: &Reporter) -> Result<PathBuf> {
    let base = root(paths).join("launcher");
    let cached = || -> Option<PathBuf> {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(&base).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        dirs.into_iter().rev().find_map(|d| find_exe(&d))
    };
    report(Event::Stage("Checking Horizon".into()));
    let http = net::client()?;
    let releases: Vec<GhRelease> = match net::get_json(&http, RELEASES) {
        Ok(r) => r,
        Err(e) => {
            return cached().ok_or_else(|| anyhow!("couldn't reach GitHub to get Horizon: {e:#}"));
        }
    };
    let want = asset_name()?;
    let pick = releases
        .iter()
        .filter(|r| !r.draft && r.tag_name.starts_with("launcher@"))
        .filter(|r| r.assets.iter().any(|a| a.name == want))
        .min_by_key(|r| r.prerelease); // stable first, list is newest-first
    let Some(rel) = pick else {
        return cached().ok_or_else(|| anyhow!("no Horizon launcher release for this computer"));
    };
    let folder = base.join(rel.tag_name.replace(['@', '/'], "-"));
    if let Some(exe) = find_exe(&folder) {
        return Ok(exe);
    }
    let asset = rel.assets.iter().find(|a| a.name == want).unwrap();
    report(Event::Stage(format!("Downloading Horizon launcher ({})", rel.tag_name)));
    let archive = root(paths).join(&asset.name);
    net::download_all(
        &http,
        vec![net::Download { url: asset.browser_download_url.clone(), path: archive.clone(), sha1: None, size: None, executable: false }],
        1,
        report,
    )?;
    let tmp = folder.with_extension("part");
    let _ = std::fs::remove_dir_all(&tmp);
    extract(&archive, &tmp).context("unpacking Horizon")?;
    std::fs::rename(&tmp, &folder)?;
    let _ = std::fs::remove_file(&archive);
    let exe = find_exe(&folder).ok_or_else(|| anyhow!("{} wasn't in the Horizon download", exe_name()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(exe)
}

/// Run a Horizon launcher command, streaming its output to the log.
/// Returns (success, all output). The sign-in code line is turned into a DeviceCode event.
pub fn run(exe: &Path, args: &[String], report: &Reporter, stop: Option<&AtomicBool>) -> Result<(bool, String)> {
    report(Event::Log(format!("[horizon] horizon-launcher {}", args.join(" "))));
    let mut child = Command::new(exe)
        .args(args)
        // GargClient keeps Horizon's launcher up to date itself.
        .env("HORIZON_LAUNCHER_NO_SELF_UPDATE", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {}", exe.display()))?;
    let out = std::sync::Arc::new(parking_lot_free::Buf::default());
    let mut threads = vec![];
    for pipe in [child.stdout.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>)]
        .into_iter()
        .flatten()
    {
        let r = report.clone();
        let out = out.clone();
        threads.push(std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if let Some((url, code)) = parse_sign_in(&line) {
                    r(Event::DeviceCode { url, code });
                }
                r(Event::Log(format!("[horizon] {line}")));
                out.push(line);
            }
        }));
    }
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        if stop.is_some_and(|s| s.load(Ordering::Relaxed)) {
            let _ = child.kill();
            break child.wait()?;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    for t in threads {
        let _ = t.join();
    }
    Ok((status.success(), out.text()))
}

/// "To sign in, open URL in a browser and enter the code CODE"
fn parse_sign_in(line: &str) -> Option<(String, String)> {
    let rest = line.split("open ").nth(1)?;
    let url = rest.split_whitespace().next()?.to_string();
    let code = line.split("enter the code ").nth(1)?.split_whitespace().next()?.trim_end_matches('.').to_string();
    if url.starts_with("http") && !code.is_empty() {
        Some((url, code))
    } else {
        None
    }
}

/// Newest installed Horizon game version, e.g. "v2026.12.10".
fn installed_version(exe: &Path, report: &Reporter) -> Result<Option<String>> {
    let (_, out) = run(exe, &["versions".into(), "--installed".into()], report, None)?;
    Ok(out
        .split(|c: char| c.is_whitespace() || c == ',' || c == '"')
        .find(|w| w.starts_with('v') && w[1..].chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(str::to_string))
}

pub struct PlayOptions {
    pub world: Option<String>,
    pub creative: bool,
    pub seed: Option<String>,
    pub server: Option<String>,
}

/// Install (first time), prepare, sign in if needed, then play. Blocks until the game closes.
pub fn play(paths: &Paths, opts: &PlayOptions, report: &Reporter, stop: &AtomicBool) -> Result<String> {
    let exe = ensure_launcher(paths, report)?;

    // Install the game the first time.
    let mut version = installed_version(&exe, report)?;
    if version.is_none() {
        report(Event::Stage("Installing Horizon (first time)".into()));
        let (ok, out) = run(&exe, &["install".into(), "latest".into()], report, Some(stop))?;
        if !ok {
            bail!("Horizon couldn't install: {}", last_line(&out));
        }
        version = installed_version(&exe, report)?;
    }
    let version = version.ok_or_else(|| anyhow!("Horizon didn't report an installed version"))?;

    // Prepare the game's files from Mojang (once per version).
    let marker = root(paths).join(format!("prepared-{version}"));
    if !marker.exists() {
        report(Event::Stage("Preparing Minecraft files for Horizon (first time, a few minutes)".into()));
        let (ok, out) = run(&exe, &["prepare".into(), "--download".into(), "--version".into(), version.clone()], report, Some(stop))?;
        if !ok {
            bail!("Horizon couldn't prepare the game files: {}", last_line(&out));
        }
        std::fs::create_dir_all(root(paths))?;
        std::fs::write(&marker, b"ok")?;
    }

    let mut args = vec!["play".to_string(), "--version".into(), version.clone(), "--allow-jar-downloads".into()];
    if let Some(server) = &opts.server {
        args.push("--server".into());
        args.push(server.clone());
    } else if let Some(world) = &opts.world {
        args.push("--world".into());
        args.push(world.clone());
        if opts.creative {
            args.push("--creative".into());
        }
        if let Some(seed) = opts.seed.as_ref().filter(|s| !s.trim().is_empty()) {
            args.push("--arg=--seed".into());
            args.push(format!("--arg={}", seed.trim()));
        }
    }

    for attempt in 0..2 {
        report(Event::Stage(format!("Starting Horizon {version}")));
        report(Event::Running(true));
        let (ok, out) = run(&exe, &args, report, Some(stop))?;
        report(Event::Running(false));
        if ok || stop.load(Ordering::Relaxed) {
            return Ok("Horizon closed".into());
        }
        let lower = out.to_lowercase();
        let needs_sign_in = lower.contains("sign in") || lower.contains("signed-in") || lower.contains("sign-in");
        if attempt == 0 && needs_sign_in {
            report(Event::Stage("Sign in to Horizon with your Microsoft account".into()));
            let (ok, out) = run(&exe, &["account".into(), "sign-in".into()], report, Some(stop))?;
            if !ok {
                bail!("Horizon sign-in didn't finish: {}", last_line(&out));
            }
            continue;
        }
        bail!("Horizon stopped: {}", last_line(&out));
    }
    unreachable!()
}

/// Settings → Horizon: update the game to the newest release.
pub fn update(paths: &Paths, report: &Reporter) -> Result<String> {
    let exe = ensure_launcher(paths, report)?;
    report(Event::Stage("Updating Horizon".into()));
    let (ok, out) = run(&exe, &["install".into(), "latest".into()], report, None)?;
    if !ok {
        bail!("{}", last_line(&out));
    }
    Ok(last_line(&out))
}

/// Settings → Horizon: sign in (or switch) the Microsoft account Horizon plays with.
pub fn sign_in(paths: &Paths, report: &Reporter) -> Result<String> {
    let exe = ensure_launcher(paths, report)?;
    let (ok, out) = run(&exe, &["account".into(), "sign-in".into()], report, None)?;
    if !ok {
        bail!("{}", last_line(&out));
    }
    Ok(last_line(&out))
}

fn last_line(s: &str) -> String {
    s.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no details").trim().to_string()
}

/// A tiny thread-safe line buffer (std only).
mod parking_lot_free {
    #[derive(Default)]
    pub struct Buf(std::sync::Mutex<Vec<String>>);
    impl Buf {
        pub fn push(&self, l: String) {
            if let Ok(mut v) = self.0.lock() {
                v.push(l);
            }
        }
        pub fn text(&self) -> String {
            self.0.lock().map(|v| v.join("\n")).unwrap_or_default()
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_sign_in_line() {
        let (u, c) = super::parse_sign_in(
            "To sign in, open https://www.microsoft.com/link in a browser and enter the code ABCD1234",
        )
        .unwrap();
        assert_eq!(u, "https://www.microsoft.com/link");
        assert_eq!(c, "ABCD1234");
        assert!(super::parse_sign_in("Signed in as Steve.").is_none());
    }
}

#[cfg(test)]
mod flow_test {
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    /// Runs the install → prepare → play (needs sign-in) → sign-in → play flow against a
    /// stand-in `horizon-launcher` script placed in the cache folder ($GARG_HZ_HOME).
    #[test]
    #[ignore]
    fn full_flow_with_stub() {
        let home = std::env::var("GARG_HZ_HOME").expect("set GARG_HZ_HOME");
        let paths = crate::paths::Paths::at(home.into()).unwrap();
        let log = Arc::new(Mutex::new(Vec::<String>::new()));
        let codes = Arc::new(Mutex::new(Vec::<String>::new()));
        let (l2, c2) = (log.clone(), codes.clone());
        let report: crate::progress::Reporter = Arc::new(move |e| match e {
            crate::progress::Event::Log(s) => l2.lock().unwrap().push(s),
            crate::progress::Event::DeviceCode { code, .. } => c2.lock().unwrap().push(code),
            _ => {}
        });
        let opts = super::PlayOptions { world: Some("My World".into()), creative: true, seed: Some("42".into()), server: None };
        let res = super::play(&paths, &opts, &report, &AtomicBool::new(false));
        let log = log.lock().unwrap().join("\n");
        println!("{log}");
        assert!(res.is_ok(), "{res:?}");
        assert!(log.contains("horizon-launcher install latest"));
        assert!(log.contains("horizon-launcher prepare --download --version v2026.12.10"));
        assert!(log.contains("horizon-launcher account sign-in"));
        assert!(log.contains("--world My World --creative --arg=--seed --arg=42"));
        assert_eq!(codes.lock().unwrap().as_slice(), ["WXYZ9876"]);
    }
}
